//! SSD1677 E-Paper Display Controller implementation.
//!
//! Register set extends `Ssd1681Controller`'s (`0x01`/`0x11`/`0x3C`/`0x44`/`0x45`/`0x4E`/`0x4F`/`0x22`/`0x20`
//! window/refresh conventions) with a wider booster soft-start command and an explicit Display Update
//! Control 1 register. It also **widens the RAM X address**: the SSD1677 drives up to 960 source lines,
//! so `SET_RAMXPOS` takes four bytes (start and end as little-endian 16-bit values) and `SET_RAMXCNT`
//! two, and both are expressed in *pixels* rather than the byte indices SSD1680/SSD1681 use.
//! The target panel's gates are physically wired in reverse with no hardware gate-scan-direction bit,
//! so `set_window`/`set_cursor` flip the Y axis in software (Y-decrement data entry mode) rather than
//! relying on a register bit like other controllers in this crate. A panel whose gates are not
//! reversed sets [`EpdPanel::GATE_SCAN_REVERSED`] to `false` and gets Y-increment instead.

#[cfg(feature = "blocking")]
use embedded_hal::delay::DelayNs;
#[cfg(feature = "blocking")]
use embedded_hal::spi::SpiDevice;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::delay::DelayNs;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::spi::SpiDevice;

#[cfg(feature = "blocking")]
use embedded_hal::digital::InputPin as Wait;
use embedded_hal::digital::{InputPin, OutputPin};
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::digital::Wait;

use crate::bus::{EpdBusError, SpiBusWrapper, ValidationError};
use crate::traits::{ColorChannel, EpdController, EpdPanel, Gray4Registers};

/// SSD1677 Command Definitions
pub mod cmd {
    /// Driver output control
    pub const DRIVER_CONTROL: u8 = 0x01;
    /// Gate driving voltage control
    pub const GATE_VOLTAGE: u8 = 0x03;
    /// Source driving voltage control. Only used by Gray4 mode today — part of the same
    /// waveform-setting block as [`WRITE_LUT_REGISTER`], [`GATE_VOLTAGE`] and
    /// [`WRITE_VCOM_REGISTER`].
    pub const SOURCE_VOLTAGE: u8 = 0x04;
    /// Booster soft-start control
    pub const BOOSTER_SOFT_START: u8 = 0x0C;
    /// Deep sleep mode entry
    pub const DEEP_SLEEP_MODE: u8 = 0x10;
    /// Data entry mode setting
    pub const DATA_ENTRY_MODE: u8 = 0x11;
    /// Software reset command
    pub const SW_RESET: u8 = 0x12;
    /// Temperature sensor control
    pub const TEMP_CONTROL: u8 = 0x18;
    /// Write to temperature register (direct override, used for fast-update waveform selection)
    pub const WRITE_TEMP_REG: u8 = 0x1A;
    /// Master activation command
    pub const MASTER_ACTIVATE: u8 = 0x20;
    /// Display update control 1 (RED bypass / single-chip selection)
    pub const DISPLAY_UPDATE_CTRL1: u8 = 0x21;
    /// Display update control 2
    pub const UPDATE_DISPLAY_CTRL2: u8 = 0x22;
    /// Write Black/White RAM data
    pub const WRITE_BW_DATA: u8 = 0x24;
    /// Write Red/Yellow RAM data
    pub const WRITE_RED_DATA: u8 = 0x26;
    /// Write VCOM register
    pub const WRITE_VCOM_REGISTER: u8 = 0x2C;
    /// Write LUT register (custom waveform upload)
    pub const WRITE_LUT_REGISTER: u8 = 0x32;
    /// Exact byte length [`WRITE_LUT_REGISTER`]'s payload must be, per the SSD1677 datasheet's
    /// Waveform Setting (WS) block: "WS byte 0~104, the content of `VS[n-XY]`, `TP[n#]`,
    /// `RP[n]` and frame rate are defined by Register 0x32" (104 - 0 + 1 = 105). WS byte 105
    /// (gate level) is
    /// [`GATE_VOLTAGE`], 106~108 (source level) is [`SOURCE_VOLTAGE`], 109 (VCOM level) is
    /// [`WRITE_VCOM_REGISTER`]. Unlike SSD1680/1681, this chip has no `LUT_END_OPTION`-style
    /// register and no separate longer Gray4 format; `GDEQ0426T82::GRAY4`'s 105-byte LUT already
    /// uses this exact length.
    pub const WRITE_LUT_LEN: usize = 105;
    /// Border waveform control
    pub const BORDER_WAVEFORM_CONTROL: u8 = 0x3C;
    /// Auto write RED RAM for a regular pattern
    pub const AUTO_WRITE_RED_RAM: u8 = 0x46;
    /// Auto write Black/White RAM for a regular pattern
    pub const AUTO_WRITE_BW_RAM: u8 = 0x47;
    /// Set RAM X address start/end position
    pub const SET_RAMXPOS: u8 = 0x44;
    /// Set RAM Y address start/end position
    pub const SET_RAMYPOS: u8 = 0x45;
    /// Set RAM X address counter
    pub const SET_RAMXCNT: u8 = 0x4E;
    /// Set RAM Y address counter
    pub const SET_RAMYCNT: u8 = 0x4F;
}

/// Display refresh operating mode for the SSD1677 controller.
///
/// This enum is `#[non_exhaustive]`: a new mode is added in a patch release, so a `match` outside this crate needs a wildcard arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Ssd1677RefreshMode {
    /// Full display update using the panel's OTP/full waveform LUT (`UPDATE_DISPLAY_CTRL2 = 0xF7`).
    #[default]
    Full,
    /// Full display update forced to a faster waveform via a direct temperature-register override
    /// (`WRITE_TEMP_REG = 0x5A` unless the panel declares [`EpdPanel::FAST_TEMP`],
    /// `UPDATE_DISPLAY_CTRL2 = 0xD7`).
    FastFull,
    /// Partial display update using the controller's built-in fast LUT (`UPDATE_DISPLAY_CTRL2 = 0xFF`).
    ///
    /// The trigger is preceded by a hard reset plus `TEMP_CONTROL = 0x80` and
    /// `BORDER_WAVEFORM_CONTROL = 0x80`, matching Good Display's own `EPD_Dis_Part` reference for
    /// `GDEQ0426T82`. A panel that sets [`EpdPanel::PARTIAL_KEEPS_POWER`] instead powers the analog
    /// block up once (`0xE0`) and triggers with `0xFC`, with no reset (GxEPD2's flow). In that flow a
    /// full refresh that follows partial steps needs [`EpdDriver::init`](crate::driver::EpdDriver::init)
    /// first, as GxEPD2 and Waveshare's own demo do; benched on the Waveshare ESP32-S3-ePaper-3.97,
    /// where skipping it (even after powering the block off with `0x83`) left the old picture.
    Partial,
    /// First pass of the two-pass Gray4 sequence (see [`EpdPanel::GRAY4`]): a full refresh using
    /// the OTP LUT with the Red/Yellow RAM plane bypassed (`DISPLAY_UPDATE_CTRL1 = [0x40, 0x00]`,
    /// `UPDATE_DISPLAY_CTRL2 = 0xF7`). Ported from `Adafruit_SSD1677::update()`'s grayscale
    /// branch, which needs a known monochrome baseline on the glass before the custom LUT's
    /// differential waveform can render intermediate gray levels correctly — unlike
    /// [`Ssd168xRefreshMode::Gray4`](crate::controllers::Ssd168xRefreshMode::Gray4), which fires
    /// its custom-LUT trigger bare because `Adafruit_SSD1680::update()` has no such preclear step.
    ///
    /// Before triggering this, write the same Black/White plane content to *both* the
    /// `BlackWhite` and `RedYellow` channels. Afterward, call
    /// [`Ssd1677Controller::reload_gray4_lut`] before writing the real data and refreshing again
    /// with [`Self::Gray4`] — the OTP LUT load this mode performs overwrites the custom LUT
    /// uploaded during `init_sequence`. [`render_paged_gray4_preclear`](crate::graphics::paged::render_paged_gray4_preclear)
    /// drives this whole sequence.
    Gray4Preclear,
    /// Second (final) pass of the two-pass Gray4 sequence: `DISPLAY_UPDATE_CTRL1 = [0x00, 0x00]`
    /// (NORMAL — use both Black/White and Red/Yellow planes), `UPDATE_DISPLAY_CTRL2 = 0xCF`
    /// (custom LUT, full power cycle). Must follow a [`Self::Gray4Preclear`] refresh and a
    /// [`Ssd1677Controller::reload_gray4_lut`] call, with the real Black/White (LSB) and
    /// Red/Yellow (MSB) planes already written.
    Gray4,
    /// Single-pass 4-level grayscale on the controller's OTP gray waveform, with no custom LUT
    /// (`WRITE_TEMP_REG = 0x5A`, `DISPLAY_UPDATE_CTRL1 = [0x00, 0x00]`, `UPDATE_DISPLAY_CTRL2 =
    /// 0xD7`). This is what both Good Display's `GDEM0397T81P` demo (`EPD_HW_Init_4G`) and
    /// Waveshare's `EPD_3in97` (`EPD_3IN97_Init_4GRAY`) do, so it needs no
    /// [`Gray4Registers`](crate::traits::Gray4Registers) and no preclear pass.
    ///
    /// Write the Black/White plane (`0x24`) and the Red/Yellow plane (`0x26`) first, with
    /// [`Gray4Polarity::GOOD_DISPLAY_SSD1677`](crate::graphics::buffer::Gray4Polarity::GOOD_DISPLAY_SSD1677),
    /// then refresh once. [`render_paged_gray4`](crate::graphics::paged::render_paged_gray4) drives
    /// it. Run `init()` before it if partial updates came first.
    Gray4Otp,
}

/// SSD1677 Controller IC driver configuration.
#[derive(Debug, Clone, Copy)]
pub struct Ssd1677Controller {
    width: u32,
    height: u32,
    refresh_mode: Ssd1677RefreshMode,
    vcom: Option<u8>,
    gate_voltage: Option<u8>,
    custom_lut: Option<&'static [u8]>,
    gray4: Option<Gray4Registers>,
    fast_temp: Option<u8>,
    gates_reversed: bool,
    ram_auto_fill: bool,
    partial_keeps_power: bool,
    /// True while the analog block is powered up by a keep-power partial trigger or `0xE0`.
    analog_on: bool,
    /// Visible-space origin of the last window set, so the RAM address counter can be restored
    /// after a hardware fill sweep leaves it wherever it finished.
    window_origin: (u32, u32),
}

impl Ssd1677Controller {
    /// Creates a new SSD1677 controller configured for target dimensions.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            refresh_mode: Ssd1677RefreshMode::default(),
            vcom: None,
            gate_voltage: None,
            custom_lut: None,
            gray4: None,
            fast_temp: None,
            gates_reversed: true,
            ram_auto_fill: true,
            partial_keeps_power: false,
            analog_on: false,
            window_origin: (0, 0),
        }
    }

    /// Sets display refresh operating mode (builder method).
    pub fn with_refresh_mode(mut self, mode: Ssd1677RefreshMode) -> Self {
        self.refresh_mode = mode;
        self
    }

    /// Sets display refresh operating mode.
    pub fn set_refresh_mode(&mut self, mode: Ssd1677RefreshMode) {
        self.refresh_mode = mode;
    }

    /// Returns current display refresh mode.
    pub fn refresh_mode(&self) -> Ssd1677RefreshMode {
        self.refresh_mode
    }

    /// Builds a controller from a panel type, reading its dimensions and register
    /// configuration off [`EpdPanel`].
    ///
    /// A panel declaring no [`VCOM`](EpdPanel::VCOM),
    /// [`GATE_VOLTAGE`](EpdPanel::GATE_VOLTAGE) or [`CUSTOM_LUT`](EpdPanel::CUSTOM_LUT) —
    /// which includes [`GDEQ0426T82`](crate::panels::GDEQ0426T82), the only panel this
    /// controller drives — produces a byte-identical init to [`new`](Self::new).
    ///
    /// ```
    /// use epdsi::prelude::*;
    ///
    /// let controller = Ssd1677Controller::for_panel::<GDEQ0426T82>();
    /// ```
    pub fn for_panel<P: EpdPanel>() -> Self {
        Self::new(P::WIDTH, P::HEIGHT)
            .with_vcom(P::VCOM)
            .with_gate_voltage(P::GATE_VOLTAGE)
            .with_lut(P::CUSTOM_LUT)
            .with_fast_temp(P::FAST_TEMP)
            .with_gates_reversed(P::GATE_SCAN_REVERSED)
            .with_partial_keeps_power(P::PARTIAL_KEEPS_POWER)
    }

    /// Sets the VCOM register (`0x2C`) written during init (builder method).
    ///
    /// `None` — the default — omits the write, leaving the panel on its OTP VCOM.
    ///
    /// **Do not wire a VCOM to `GDEQ0426T82`.** `GxEPD2_426_GDEQ0426T82.cpp` writes no `0x2C`
    /// anywhere; the panel runs on OTP. Ruled 1 Sep 2026 — supplying one here would be a new
    /// divergence, not a fix. The hook exists for a future SSD1677 panel whose vendor
    /// reference does write it.
    pub fn with_vcom(mut self, vcom: Option<u8>) -> Self {
        self.vcom = vcom;
        self
    }

    /// Returns the configured VCOM override, if any.
    pub fn vcom(&self) -> Option<u8> {
        self.vcom
    }

    /// Sets the gate driving voltage register (`0x03`) written during init (builder method).
    ///
    /// `None` — the default — omits the write, leaving the panel on its OTP gate voltage.
    pub fn with_gate_voltage(mut self, gate_voltage: Option<u8>) -> Self {
        self.gate_voltage = gate_voltage;
        self
    }

    /// Returns the configured gate voltage override, if any.
    pub fn gate_voltage(&self) -> Option<u8> {
        self.gate_voltage
    }

    /// Sets the custom waveform LUT uploaded to `0x32` at the end of init (builder method).
    ///
    /// `None` — the default — omits the upload, leaving the panel on its OTP waveform. A `Some`
    /// slice must be exactly [`cmd::WRITE_LUT_LEN`] (105) bytes. Anything else makes `init()`
    /// return [`ValidationError::InvalidLutLength`]
    /// rather than sending a malformed payload to the panel.
    pub fn with_lut(mut self, lut: Option<&'static [u8]>) -> Self {
        self.custom_lut = lut;
        self
    }

    /// Returns the configured custom LUT, if any.
    pub fn custom_lut(&self) -> Option<&'static [u8]> {
        self.custom_lut
    }

    /// Sets the 4-level grayscale register bundle written during init (builder method).
    ///
    /// `None` — the default — leaves the panel on plain monochrome. Not read automatically by
    /// [`for_panel`](Self::for_panel); pass `P::GRAY4` explicitly, since Gray4 is a wholly
    /// different, mutually exclusive waveform configuration rather than an additive tweak — same
    /// convention as [`Ssd168xController::with_gray4`](crate::controllers::Ssd168xController::with_gray4).
    ///
    /// Unlike the SSD168x family, this controller's Gray4 sequence is two-pass (see
    /// [`Ssd1677RefreshMode::Gray4Preclear`]/[`Gray4`](Ssd1677RefreshMode::Gray4)) — drive it with
    /// [`render_paged_gray4_preclear`](crate::graphics::paged::render_paged_gray4_preclear)
    /// rather than the generic `render_paged_gray4`.
    pub fn with_gray4(mut self, gray4: Option<Gray4Registers>) -> Self {
        self.gray4 = gray4;
        self
    }

    /// Sets the temperature-register value a [`Ssd1677RefreshMode::FastFull`] refresh writes
    /// (builder method). `None` keeps the default `0x5A`.
    pub fn with_fast_temp(mut self, fast_temp: Option<u8>) -> Self {
        self.fast_temp = fast_temp;
        self
    }

    /// Sets whether the panel's gates are wired in reverse relative to RAM Y addressing (builder
    /// method). `true` is the default and uses the Y-decrement data entry mode; `false` uses
    /// Y-increment (`DATA_ENTRY_MODE = 0x03`) with plain Y addresses.
    pub fn with_gates_reversed(mut self, reversed: bool) -> Self {
        self.gates_reversed = reversed;
        self
    }

    /// Selects the GxEPD2-style partial flow (builder method): power the analog block up once
    /// (`0x22 = 0xE0`, `0x20`), then trigger each [`Ssd1677RefreshMode::Partial`] step with
    /// `0x21 = [0x00, 0x00]`, `0x22 = 0xFC`, `0x20`, with no hard reset or register rewrite
    /// between steps. `false` is the default and keeps the Good Display demo flow.
    pub fn with_partial_keeps_power(mut self, keeps_power: bool) -> Self {
        self.partial_keeps_power = keeps_power;
        self
    }

    /// Returns the configured Gray4 register bundle, if any.
    pub fn gray4(&self) -> Option<Gray4Registers> {
        self.gray4
    }

    /// Enables or disables the RAM auto-fill fast path for uniform frame fills (builder method).
    ///
    /// Enabled by default. Where it applies, a full-plane clear costs one command and one data
    /// byte instead of streaming every RAM byte — two bytes in place of 48,000 on an 800 × 480
    /// [`GDEQ0426T82`](crate::panels::GDEQ0426T82), per plane.
    ///
    /// # When the fast path is taken
    ///
    /// `0x46` / `0x47` drive a *regular pattern* generator, not a memset, so `epdsi` uses it only
    /// where the pattern is provably uniform. All four conditions must hold, and the byte stream
    /// is used whenever one does not:
    ///
    /// 1. the fill byte is `0x00` or `0xFF` — `A[7]` sets one step's value, so nothing else is
    ///    expressible;
    /// 2. the byte count covers a whole colour plane — the generator paints the RAM area
    ///    regardless of any count, so a partial fill would overwrite more than was asked;
    /// 3. the panel is no wider than 960 sources and no taller than 680 gates, the largest steps
    ///    `A[2:0]` and `A[6:4]` encode — beyond that the pattern alternates part-way across;
    /// 4. this flag is set.
    ///
    /// # Why it is worth knowing about
    ///
    /// **No vendor reference driver uses these registers on this panel.** Neither
    /// `GxEPD2_426_GDEQ0426T82` nor Good Display's own `GDEY0426T82` sample streams anything but
    /// bytes, and `GxEPD2_370_TC1` carries both commands commented out and marked
    /// "DON'T USE WITH GxEPD2" — a note about GxEPD2's own buffer bookkeeping, which a full-RAM
    /// sweep desynchronises, rather than a defect in the controller. `epdsi` tracks no such
    /// shadow buffer, so the objection does not carry over; the semantics implemented here come
    /// from the SSD1677 datasheet (Rev 1.0, Nov 2018) directly.
    ///
    /// That leaves this the one part of the driver with no reference implementation behind it.
    /// If a cleared panel ever comes up banded or half-inverted, switching this off restores the
    /// byte-for-byte 0.1.6 behaviour and is the first thing to try.
    ///
    /// # Ordering
    ///
    /// The sweep runs in hardware and holds BUSY high while it does; `write_frame_pattern` waits
    /// for it to clear before returning. It also leaves the RAM address counter where the sweep
    /// finished, so set the cursor before writing image data afterwards — as `render_paged`
    /// already does for every page.
    pub fn with_ram_auto_fill(mut self, enabled: bool) -> Self {
        self.ram_auto_fill = enabled;
        self
    }

    /// Returns whether the RAM auto-fill fast path is enabled.
    pub fn ram_auto_fill(&self) -> bool {
        self.ram_auto_fill
    }

    /// Number of RAM bytes one full colour plane occupies.
    fn plane_bytes(&self) -> usize {
        self.width.div_ceil(8) as usize * self.height as usize
    }

    /// Encodes the `0x46` / `0x47` parameter byte for a uniform fill, or `None` when the
    /// hardware pattern generator cannot express this fill and the caller must stream instead.
    ///
    /// The register paints a *regular alternating pattern*, not an arbitrary fill: `A[7]` is the
    /// first step's value, `A[6:4]` the step height in gates and `A[2:0]` the step width in
    /// sources. It reproduces a uniform frame only when both step sizes span the whole panel, so
    /// the value never alternates inside it. That bounds this path to panels no larger than the
    /// maximum steps — 960 sources by 680 gates — and to fills of all-ones or all-zeroes.
    fn auto_fill_pattern(&self, byte: u8, count: usize) -> Option<u8> {
        if !self.ram_auto_fill {
            return None;
        }

        // A[7]: the first step value. Only a solid 0x00 or 0xFF frame is a "pattern" with no
        // alternation; anything else has to be streamed.
        let first_step = match byte {
            0x00 => 0x00,
            0xFF => 0x80,
            _ => return None,
        };

        // The generator fills the whole RAM area, ignoring any byte count. Partial fills, and
        // callers that narrowed the window first, must keep the streaming path.
        if count != self.plane_bytes() {
            return None;
        }

        // Largest steps the register encodes: A[6:4] = 111 is 680 gates, A[2:0] = 111 is 960
        // sources. A panel exceeding either would alternate part-way across and clear to a
        // half-inverted frame rather than failing.
        const MAX_STEP_HEIGHT: u32 = 680;
        const MAX_STEP_WIDTH: u32 = 960;
        if self.height > MAX_STEP_HEIGHT || self.width > MAX_STEP_WIDTH {
            return None;
        }

        // 0xF7 for a white frame, 0x77 for a black one — 0xF7 being the byte Good Display's
        // SSD1677-family sample code uses.
        Some(first_step | (0b111 << 4) | 0b111)
    }
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
impl<SPI, DC, RST, BUSY> EpdController<SpiBusWrapper<SPI, DC, RST, BUSY>> for Ssd1677Controller
where
    SPI: SpiDevice,
    DC: OutputPin,
    RST: OutputPin,
    BUSY: InputPin + Wait,
{
    type Error = EpdBusError<SPI::Error, DC::Error, RST::Error, BUSY::Error>;

    async fn init_sequence<DELAY: DelayNs>(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        delay: &mut DELAY,
    ) -> Result<(), Self::Error> {
        self.analog_on = false;
        bus.hard_reset(delay, 10).await?;
        bus.send_command(cmd::SW_RESET).await?;
        // Datasheet (Rev 1.0, command 0x12): BUSY is high while the reset runs, and the operation
        // flow in section 9.1 says "SW Reset, then wait 10 ms". Do both: the settle first, so BUSY
        // has risen before it is polled, then the BUSY wait. Good Display's GDEQ0426T82 demo,
        // Adafruit and Seeed wait on BUSY alone.
        delay.delay_ms(10).await;
        bus.wait_busy_with_delay(delay, true).await?;

        // Internal Temperature Sensor Selection
        bus.send_command_with_data(cmd::TEMP_CONTROL, &[0x80])
            .await?;

        // Booster Soft-Start Control (wider payload than SSD1680/SSD1681). The datasheet (Rev
        // 1.0, Nov 2018, p.24, command 0x0C) names the last byte's two values as "Level 1"
        // (0x40) and "Level 2" (0x80): both are legitimate, selectable inrush-current strengths,
        // not a correctness question. Which one suits a given board depends on its external
        // booster circuit, something no public source settles for this exact panel. Decided on
        // 0x40 for both the plain-mono and Gray4 paths (unifying what was previously two
        // different bytes on the same physical panel depending only on refresh mode): Adafruit's
        // own board (both its C++ and independent CircuitPython drivers), MoveCall's OnePage
        // reader, and the `xteink-display` Rust crate for a different SSD1677 board all agree on
        // 0x40, against GxEPD2/GxEPD2_4G and Good Display's own mono-only demo on 0x80. A
        // MicroPython driver for that same Xteink board uses 0x80 with no apparent ill effect,
        // the clearest sign this register tolerates either value. See `.agents/notes/backlog.md`
        // item 0d for the full source-by-source tally.
        bus.send_command_with_data(cmd::BOOSTER_SOFT_START, &[0xAE, 0xC7, 0xC3, 0xC0, 0x40])
            .await?;

        // Driver output control: setting display height
        let h_low = ((self.height - 1) & 0xFF) as u8;
        let h_high = (((self.height - 1) >> 8) & 0xFF) as u8;
        bus.send_command_with_data(cmd::DRIVER_CONTROL, &[h_low, h_high, 0x02])
            .await?;

        // Border Waveform Control
        bus.send_command_with_data(cmd::BORDER_WAVEFORM_CONTROL, &[0x01])
            .await?;

        // Panel-declared analog overrides, in the order GxEPD2's SSD168x-family drivers write
        // them. Both absent by default — `GxEPD2_426_GDEQ0426T82` writes neither, so the only
        // panel this controller drives today emits nothing here. Skipped entirely when Gray4 is
        // active: its own VCOM/gate-voltage values are reloaded after the LUT below instead (see
        // `reload_gray4_lut`), not written here.
        if self.gray4.is_none() {
            if let Some(vcom) = self.vcom {
                bus.send_command_with_data(cmd::WRITE_VCOM_REGISTER, &[vcom])
                    .await?;
            }
            if let Some(gate_voltage) = self.gate_voltage {
                bus.send_command_with_data(cmd::GATE_VOLTAGE, &[gate_voltage])
                    .await?;
            }
        }

        // Set RAM Area to full display frame. `set_window` also asserts the Increment-X /
        // Decrement-Y data entry mode the reversed gates require. Gray4 mode reuses this
        // unchanged — the physical Y-reversal workaround is orthogonal to which waveform LUT is
        // active.
        self.set_window(bus, 0, 0, self.width - 1, self.height - 1)
            .await?;
        self.set_cursor(bus, 0, 0).await?;

        if self.gray4.is_some() {
            // Gray4's LUT + voltage-register bundle, loaded once here and reloaded again
            // mid-refresh by `reload_gray4_lut` (see `Ssd1677RefreshMode::Gray4Preclear`'s doc for
            // why). Matches `Adafruit_SSD1677::powerUp()`, which runs `_epd_init_code` then
            // `_epd_lut_code` unconditionally.
            self.reload_gray4_lut(bus).await?;
        } else if let Some(lut) = self.custom_lut {
            if lut.len() != cmd::WRITE_LUT_LEN {
                return Err(ValidationError::InvalidLutLength {
                    expected: cmd::WRITE_LUT_LEN,
                    provided: lut.len(),
                }
                .into());
            }
            // Custom waveform upload goes last, matching `GxEPD2_213_B72::_Init_Full()`.
            bus.send_command_with_data(cmd::WRITE_LUT_REGISTER, lut)
                .await?;
        }

        Ok(())
    }

    async fn set_window(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        x_start: u32,
        y_start: u32,
        x_end: u32,
        y_end: u32,
    ) -> Result<(), Self::Error> {
        // Unlike SSD1680/SSD1681, which address RAM X by *byte index* in a single register byte,
        // the SSD1677 drives up to 960 source lines and takes a 2-byte, *pixel*-valued X address
        // for both the start and the end of the window. Round the span out to whole bytes.
        let xs = x_start & !7;
        let xe = x_end | 7;

        // Y is reversed in RAM: the panel gates are physically wired in reverse, so the visible-space
        // window (y_start..=y_end) maps to a decrementing RAM Y range starting at the "high" end.
        let h = y_end - y_start + 1;
        // A non-reversed panel counts Y upward from the first row (entry mode 0x03), so the
        // window is the visible range as given.
        // `(first, second)` is the start/end pair in the order `SET_RAMYPOS` takes it.
        let (y_first, y_second) = if self.gates_reversed {
            (self.height - y_start - 1, self.height - y_start - h)
        } else {
            (y_start, y_end)
        };
        let entry_mode = if self.gates_reversed { 0x01 } else { 0x03 };

        self.window_origin = (x_start, y_start);

        // Re-assert the data entry mode alongside every window change, matching GxEPD2.
        bus.send_command_with_data(cmd::DATA_ENTRY_MODE, &[entry_mode])
            .await?;
        bus.send_command_with_data(
            cmd::SET_RAMXPOS,
            &[
                (xs & 0xFF) as u8,
                ((xs >> 8) & 0xFF) as u8,
                (xe & 0xFF) as u8,
                ((xe >> 8) & 0xFF) as u8,
            ],
        )
        .await?;
        bus.send_command_with_data(
            cmd::SET_RAMYPOS,
            &[
                (y_first & 0xFF) as u8,
                ((y_first >> 8) & 0xFF) as u8,
                (y_second & 0xFF) as u8,
                ((y_second >> 8) & 0xFF) as u8,
            ],
        )
        .await
    }

    async fn set_cursor(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        x: u32,
        y: u32,
    ) -> Result<(), Self::Error> {
        // 2-byte, pixel-valued X counter to match `SET_RAMXPOS`; see `set_window`.
        let xx = x & !7;
        let yy_cursor = if self.gates_reversed {
            self.height - 1 - y
        } else {
            y
        };
        bus.send_command_with_data(
            cmd::SET_RAMXCNT,
            &[(xx & 0xFF) as u8, ((xx >> 8) & 0xFF) as u8],
        )
        .await?;
        bus.send_command_with_data(
            cmd::SET_RAMYCNT,
            &[(yy_cursor & 0xFF) as u8, ((yy_cursor >> 8) & 0xFF) as u8],
        )
        .await
    }

    async fn write_frame(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        channel: ColorChannel,
        data: &[u8],
    ) -> Result<(), Self::Error> {
        let cmd = match channel {
            ColorChannel::BlackWhite => cmd::WRITE_BW_DATA,
            ColorChannel::RedYellow
            | ColorChannel::Red
            | ColorChannel::Yellow
            | ColorChannel::Color7(_) => cmd::WRITE_RED_DATA,
        };
        bus.send_command_with_data(cmd, data).await
    }

    async fn write_frame_pattern(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        channel: ColorChannel,
        byte: u8,
        count: usize,
    ) -> Result<(), Self::Error> {
        let is_bw = matches!(channel, ColorChannel::BlackWhite);

        // Fast path: let the controller paint the plane itself.
        if let Some(pattern) = self.auto_fill_pattern(byte, count) {
            let auto_cmd = if is_bw {
                cmd::AUTO_WRITE_BW_RAM
            } else {
                cmd::AUTO_WRITE_RED_RAM
            };
            bus.send_command_with_data(auto_cmd, &[pattern]).await?;
            // The datasheet is explicit that BUSY is driven high for the duration; returning
            // before it clears would let the next command land mid-sweep.
            bus.wait_busy(true).await?;

            // Streaming a plane leaves the address counter wrapped back to the window origin, so
            // callers have always been able to write image data straight afterwards without
            // re-seating the cursor. A hardware sweep gives no such guarantee about where the
            // counter stops, so put it back — otherwise swapping in this path would render the
            // next frame displaced rather than faster.
            let (x, y) = self.window_origin;
            return self.set_cursor(bus, x, y).await;
        }

        let cmd = if is_bw {
            cmd::WRITE_BW_DATA
        } else {
            cmd::WRITE_RED_DATA
        };
        bus.send_command(cmd).await?;
        bus.send_data_repeated(byte, count).await
    }

    async fn trigger_refresh<DELAY: DelayNs>(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        delay: &mut DELAY,
    ) -> Result<(), Self::Error> {
        // Good Display's own vendor demo for `GDEQ0426T82` (`Display_EPD_W21.cpp::EPD_Dis_Part`)
        // precedes a partial trigger with a hard reset plus `TEMP_CONTROL = 0x80` and
        // `BORDER_WAVEFORM_CONTROL = 0x80`, matching the same preamble confirmed for the SSD1680
        // partial path in `GDEM0213B74`/`GDEY0266T90`'s own vendor packages.
        if self.refresh_mode == Ssd1677RefreshMode::Partial && self.partial_keeps_power {
            // GxEPD2 flow: power up once, then 0xFC leaves the analog block on between steps.
            if !self.analog_on {
                bus.send_command_with_data(cmd::UPDATE_DISPLAY_CTRL2, &[0xE0])
                    .await?;
                bus.send_command(cmd::MASTER_ACTIVATE).await?;
                bus.wait_busy_with_delay(delay, true).await?;
                self.analog_on = true;
            }
            bus.send_command_with_data(cmd::DISPLAY_UPDATE_CTRL1, &[0x00, 0x00])
                .await?;
            bus.send_command_with_data(cmd::UPDATE_DISPLAY_CTRL2, &[0xFC])
                .await?;
            bus.send_command(cmd::MASTER_ACTIVATE).await?;
            return bus.wait_busy_with_delay(delay, true).await;
        }
        // Every other trigger ends with the analog block powered down.
        self.analog_on = false;

        if self.refresh_mode == Ssd1677RefreshMode::Partial {
            bus.hard_reset(delay, 10).await?;
            bus.send_command_with_data(cmd::TEMP_CONTROL, &[0x80])
                .await?;
            bus.send_command_with_data(cmd::BORDER_WAVEFORM_CONTROL, &[0x80])
                .await?;
        }

        let bypass = match self.refresh_mode {
            Ssd1677RefreshMode::Full | Ssd1677RefreshMode::FastFull => [0x40, 0x00],
            Ssd1677RefreshMode::Partial
            | Ssd1677RefreshMode::Gray4
            | Ssd1677RefreshMode::Gray4Otp => [0x00, 0x00],
            Ssd1677RefreshMode::Gray4Preclear => [0x40, 0x00],
        };
        bus.send_command_with_data(cmd::DISPLAY_UPDATE_CTRL1, &bypass)
            .await?;

        if self.refresh_mode == Ssd1677RefreshMode::FastFull {
            bus.send_command_with_data(cmd::WRITE_TEMP_REG, &[self.fast_temp.unwrap_or(0x5A)])
                .await?;
        }

        if self.refresh_mode == Ssd1677RefreshMode::Gray4Otp {
            // The temperature code that selects the OTP 4-gray waveform (both vendor demos).
            bus.send_command_with_data(cmd::WRITE_TEMP_REG, &[0x5A])
                .await?;
        }

        let mode_byte = match self.refresh_mode {
            Ssd1677RefreshMode::Full => 0xF7,
            Ssd1677RefreshMode::FastFull => 0xD7,
            Ssd1677RefreshMode::Partial => 0xFF,
            Ssd1677RefreshMode::Gray4Preclear => 0xF7,
            Ssd1677RefreshMode::Gray4 => 0xCF,
            Ssd1677RefreshMode::Gray4Otp => 0xD7,
        };
        bus.send_command_with_data(cmd::UPDATE_DISPLAY_CTRL2, &[mode_byte])
            .await?;
        bus.send_command(cmd::MASTER_ACTIVATE).await?;
        bus.wait_busy_with_delay(delay, true).await
    }

    async fn sleep<DELAY: DelayNs>(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        _delay: &mut DELAY,
    ) -> Result<(), Self::Error> {
        bus.send_command_with_data(cmd::DEEP_SLEEP_MODE, &[0x01])
            .await
    }
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
impl Ssd1677Controller {
    /// Reloads the Gray4 waveform LUT and gate/source/VCOM voltage registers, in that order.
    ///
    /// Called once from `init_sequence` (matching `Adafruit_SSD1677::powerUp()`'s unconditional
    /// `_epd_lut_code` load) and again mid-refresh by
    /// [`render_paged_gray4_preclear`](crate::graphics::paged::render_paged_gray4_preclear),
    /// between a [`Ssd1677RefreshMode::Gray4Preclear`] refresh and the final
    /// [`Ssd1677RefreshMode::Gray4`] one — the preclear pass's OTP LUT load overwrites the custom
    /// LUT, so it needs re-uploading before the final pass can use it.
    ///
    /// Ported from Adafruit_EPD's `ti_426_gray4_lut_code`: the LUT goes first, then the voltage
    /// registers — reversed from [`Ssd168xController`](crate::controllers::Ssd168xController)'s
    /// Gray4 ordering, because Adafruit's own source notes the OTP LUT load can reset voltage
    /// settings, so they must be (re)written *after* it, not before.
    ///
    /// A no-op (`Ok(())`) if no [`Gray4Registers`] is configured via [`Self::with_gray4`].
    #[allow(clippy::type_complexity)]
    pub async fn reload_gray4_lut<SPI, DC, RST, BUSY>(
        &self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
    ) -> Result<(), EpdBusError<SPI::Error, DC::Error, RST::Error, BUSY::Error>>
    where
        SPI: SpiDevice,
        DC: OutputPin,
        RST: OutputPin,
        BUSY: InputPin + Wait,
    {
        let Some(gray4) = &self.gray4 else {
            return Ok(());
        };
        bus.send_command_with_data(cmd::WRITE_LUT_REGISTER, gray4.lut)
            .await?;
        bus.send_command_with_data(cmd::GATE_VOLTAGE, &[gray4.gate_voltage])
            .await?;
        bus.send_command_with_data(cmd::SOURCE_VOLTAGE, &gray4.source_voltage)
            .await?;
        bus.send_command_with_data(cmd::WRITE_VCOM_REGISTER, &[gray4.vcom])
            .await
    }
}
