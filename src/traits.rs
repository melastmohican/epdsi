//! Core trait definitions for E-Paper Display Serial Interface (`epdsi`).
//!
//! Decouples the physical display panel specs (`EpdPanel`) from the driver IC logic (`EpdController`).

#[cfg(feature = "blocking")]
use embedded_hal::delay::DelayNs;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::delay::DelayNs;

use crate::bus::ValidationError;

/// Color operation modes supported by E-Paper displays.
///
/// This enum is `#[non_exhaustive]`: a new variant can arrive in a patch release, so a `match` outside this crate needs a wildcard arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum ColorMode {
    /// Monochrome (1-bit Black and White)
    BlackWhite,
    /// Tri-Color (Black, White, and Red or Yellow)
    TriColor,
    /// Quad-Color (Black, White, Red, and Yellow)
    QuadColor,
    /// 4 bits-per-pixel palette used by ACeP and E Ink Spectra panels.
    ///
    /// Named for the seven-colour ACeP generation; Spectra 6 panels share the same
    /// encoding but render six colours. See [`SevenColor`].
    SevenColor,
}

/// The 4 bits-per-pixel colour palette shared by ACeP and E Ink Spectra panels
/// (driven here by [`Ed2208Controller`](crate::controllers::Ed2208Controller)).
///
/// The discriminants are the panel's *native* codes, so they can be written to
/// display RAM directly — no translation layer, unlike GxEPD2, which maps ACeP
/// indices onto native codes at transfer time.
///
/// # Not every variant works on every panel
///
/// This palette spans two panel generations:
///
/// - **ACeP 7-colour** panels render all seven colours, [`Orange`](Self::Orange) included.
/// - **Spectra 6 (E6)** panels render six: black, white, red, yellow, blue, green.
///   [`Orange`](Self::Orange) is **not** in their palette and produces an undefined
///   colour rather than orange.
///
/// The only panel using this palette that `epdsi` currently supports,
/// [`GDEP073E01`](crate::panels::GDEP073E01), is **Spectra 6** — so avoid
/// [`Orange`](Self::Orange) with it.
///
/// [`Clean`](Self::Clean) is the clear/blank code and renders as white.
///
/// This enum is `#[non_exhaustive]`: a new variant can arrive in a patch release, so a `match` outside this crate needs a wildcard arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum SevenColor {
    /// Black color (0x0)
    Black = 0x00,
    /// White color (0x1)
    White = 0x01,
    /// Yellow color (0x2)
    Yellow = 0x02,
    /// Red color (0x3)
    Red = 0x03,
    /// Orange color (0x4).
    ///
    /// **ACeP 7-colour panels only.** Not in the Spectra 6 palette — including
    /// [`GDEP073E01`](crate::panels::GDEP073E01), the only panel using this palette
    /// that `epdsi` currently supports — where it yields an undefined colour.
    Orange = 0x04,
    /// Blue color (0x5)
    Blue = 0x05,
    /// Green color (0x6)
    Green = 0x06,
    /// Clean / clear code (0x7). Renders as white.
    Clean = 0x07,
}

impl SevenColor {
    /// Packs two 4-bit `SevenColor` pixels into a single 8-bit byte (`[high_pixel, low_pixel]`).
    pub const fn pack(pixel_high: Self, pixel_low: Self) -> u8 {
        ((pixel_high as u8) << 4) | (pixel_low as u8)
    }
}

/// Identifies the frame buffer/RAM color channel being targeted.
///
/// This enum is `#[non_exhaustive]`: a new variant can arrive in a patch release, so a `match` outside this crate needs a wildcard arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum ColorChannel {
    /// Primary Black/White image channel
    BlackWhite,
    /// Secondary Red/Yellow image channel (for Tri-Color panels)
    RedYellow,
    /// Secondary Red image channel (for Quad-Color panels)
    Red,
    /// Secondary Yellow image channel (for Quad-Color panels)
    Yellow,
    /// Multi-color channel indexing for 7-color displays
    Color7(u8),
}

/// Register bundle for Adafruit_EPD-style 4-level grayscale mode on SSD168x-family panels.
///
/// Unlike [`VCOM`](EpdPanel::VCOM), [`GATE_VOLTAGE`](EpdPanel::GATE_VOLTAGE) and
/// [`CUSTOM_LUT`](EpdPanel::CUSTOM_LUT), which each layer a single optional tweak onto a panel's
/// otherwise-standard monochrome init, Gray4 mode is a wholly different, mutually exclusive
/// analog/waveform configuration — bundled as one struct so a panel can't declare some of these
/// registers and silently leave the rest on OTP defaults.
///
/// **Provenance**: this is not vendor (Good Display/Waveshare) material. It is transcribed from
/// Adafruit_EPD's `ThinkInk_266_Grayscale4_MFGN` reference driver, confirmed working on real
/// hardware. See each panel's `GRAY4` doc comment for the specific citation.
#[derive(Debug, Clone, Copy)]
pub struct Gray4Registers {
    /// VCOM register override (`0x2C`), part of the same waveform-setting block as [`Self::lut`].
    pub vcom: u8,
    /// Gate driving voltage override (`0x03`), part of the same waveform-setting block as
    /// [`Self::lut`].
    pub gate_voltage: u8,
    /// Source driving voltage override (`0x04` — `SOURCE_VOLTAGE`, otherwise unused by `epdsi`),
    /// part of the same waveform-setting block as [`Self::lut`].
    pub source_voltage: [u8; 3],
    /// Border waveform control override (`0x3C`), replacing the baseline mono value.
    pub border_waveform: u8,
    /// SSD1680 datasheet's "Option for LUT end" (register `0x3F`, WS byte 153 of the unified
    /// 159-byte waveform-setting block that also covers [`Self::lut`], [`Self::gate_voltage`],
    /// [`Self::source_voltage`] and [`Self::vcom`]) — a real, datasheet-named register, not a
    /// magic number, even though Adafruit's own source leaves it commented `// ???`.
    pub lut_end_option: u8,
    /// Custom waveform LUT uploaded to `0x32`, sized for 4-level grayscale rather than plain
    /// monochrome (longer than a standard mono LUT — see the panel's `GRAY4` doc for specifics).
    pub lut: &'static [u8],
}

/// Trait representing physical display panel parameters and configuration overrides.
pub trait EpdPanel {
    /// Physical width of the panel in pixels.
    const WIDTH: u32;

    /// Physical height of the panel in pixels.
    const HEIGHT: u32;

    /// Color capability mode of the panel.
    const COLOR_MODE: ColorMode = ColorMode::BlackWhite;

    /// Optional VCOM voltage override, written to the controller's VCOM register
    /// (`0x2C` on SSD168x-family parts) during initialisation.
    ///
    /// `None` leaves the panel on its OTP VCOM, which is what most panels want. Only
    /// declare a value a vendor reference driver actually writes for *this* panel —
    /// a VCOM copied from a neighbouring panel's driver is a mis-port, not a default.
    const VCOM: Option<u8> = None;

    /// Optional custom waveform Look-Up Table, written to the controller's LUT register
    /// (`0x32` on SSD168x-family parts) during initialisation.
    ///
    /// `None` leaves the panel on its OTP waveform.
    const CUSTOM_LUT: Option<&'static [u8]> = None;

    /// Optional Gate Driving Voltage override (`0x03` on SSD168x-family parts).
    ///
    /// `None` leaves the panel on its OTP gate voltage.
    const GATE_VOLTAGE: Option<u8> = None;

    /// Temperature-register value an SSD1677 `FastFull` refresh writes before triggering
    /// (`0x1A`), which picks the faster waveform.
    ///
    /// `None` keeps the controller's own `0x5A`, the value `GDEQ0426T82` has been verified
    /// with. A panel whose vendor demo writes a different fast value declares it here.
    const FAST_TEMP: Option<u8> = None;

    /// Whether the panel's gates are wired in reverse relative to RAM Y addressing (SSD1677 only).
    ///
    /// `true` (the default) keeps the Y-decrement data entry mode `GDEQ0426T82` needs. A panel
    /// whose vendor demo writes RAM with Y counting up from row 0 sets this to `false`.
    const GATE_SCAN_REVERSED: bool = true;

    /// Whether an SSD1677 `Partial` refresh follows the GxEPD2 flow instead of the Good Display
    /// demo flow (SSD1677 only).
    ///
    /// `false` (the default) keeps the demo flow `GDEQ0426T82` was benched with: a hard reset and
    /// two register writes before every `0xFF` trigger. `true` powers the analog block up once
    /// (`0x22 = 0xE0`), then triggers with `0xFC` and no reset, so the supply stays on between
    /// steps. On the Waveshare ESP32-S3-ePaper-3.97 the demo flow made a drawn stroke blink on
    /// every step, and this flow did not. Run `init()` before a full refresh that follows partials.
    const PARTIAL_KEEPS_POWER: bool = false;

    /// Optional 4-level grayscale register bundle (SSD168x-family parts only).
    ///
    /// `None` — the default — leaves the panel on plain monochrome. Opt-in only: unlike
    /// `VCOM`/`GATE_VOLTAGE`/`CUSTOM_LUT`, a controller does not read this automatically from
    /// `for_panel` — it must be passed explicitly via `.with_gray4(P::GRAY4)`, since Gray4 is a
    /// wholly different, mutually exclusive waveform configuration rather than an additive tweak.
    const GRAY4: Option<Gray4Registers> = None;

    /// Controller-internal RAM row width in pixels, if padded beyond the visible [`Self::WIDTH`]
    /// for X-window addressing granularity (e.g. a controller that pads a 122px panel to 128px
    /// RAM columns). Most panels leave this at the default. See
    /// [`ZJY122250_0213AJH_E5`](crate::panels::ZJY122250_0213AJH_E5) for the one existing panel
    /// that overrides it.
    const RAM_WIDTH: u32 = Self::WIDTH;
}

/// Trait encapsulating driver IC command sets, register sequences, and refresh triggers.
///
/// Native async-fn-in-trait (stable since Rust 1.75) makes every method here
/// `async fn` in async mode with no `async-trait` boxing needed — see the crate's `blocking`
/// feature doc for how the two variants are generated from one source.
///
/// `async_fn_in_trait` is silenced deliberately: this crate is `no_std` and targets
/// single-executor embedded runtimes (e.g. `embassy`), where a `Send` bound on the returned
/// future buys nothing and many real pin/SPI peripheral types are not `Send` in the first place.
#[allow(async_fn_in_trait)]
#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
pub trait EpdController<BUS> {
    /// Error type emitted by controller operations or underlying bus.
    ///
    /// Must be constructible from [`ValidationError`] so [`EpdDriver`](crate::driver::EpdDriver)
    /// can reject an out-of-bounds buffer or window before any byte reaches the bus, without
    /// needing to know this controller's concrete bus/pin error types.
    type Error: From<ValidationError>;

    /// Executes the hardware/software initialization sequence for the driver IC.
    async fn init_sequence<DELAY: DelayNs>(
        &mut self,
        bus: &mut BUS,
        delay: &mut DELAY,
    ) -> Result<(), Self::Error>;

    /// Sets active display RAM window coordinates.
    async fn set_window(
        &mut self,
        bus: &mut BUS,
        x_start: u32,
        y_start: u32,
        x_end: u32,
        y_end: u32,
    ) -> Result<(), Self::Error>;

    /// Sets RAM address cursor position.
    async fn set_cursor(&mut self, bus: &mut BUS, x: u32, y: u32) -> Result<(), Self::Error>;

    /// Writes raw slice data to targeted color channel RAM.
    async fn write_frame(
        &mut self,
        bus: &mut BUS,
        channel: ColorChannel,
        data: &[u8],
    ) -> Result<(), Self::Error>;

    /// Writes a repeating byte pattern to display RAM (useful for clearing frames).
    async fn write_frame_pattern(
        &mut self,
        bus: &mut BUS,
        channel: ColorChannel,
        byte: u8,
        count: usize,
    ) -> Result<(), Self::Error>;

    /// Triggers display update refresh and waits until busy signal clears.
    async fn trigger_refresh<DELAY: DelayNs>(
        &mut self,
        bus: &mut BUS,
        delay: &mut DELAY,
    ) -> Result<(), Self::Error>;

    /// Puts the controller IC into deep sleep power saving mode.
    async fn sleep<DELAY: DelayNs>(
        &mut self,
        bus: &mut BUS,
        delay: &mut DELAY,
    ) -> Result<(), Self::Error>;
}
