//! UC8179 E-Paper Display Controller implementation.
//!
//! The UC8179 (also sold as GD7965) is UltraChip's 800 x 480 monochrome controller. It shares a
//! command core with the UC8151D and UC8253, but its init, CDI value, partial window and fast
//! cascade all differ, so it has its own controller, like [`Uc8151dController`](super::uc8151d::Uc8151dController).
//!
//! ## Provenance
//!
//! The bytes come from Good Display's ESP32 sample for the `GDEY075T7`
//! (`A32-GDEY075T7-FP4G-20241217`, `Display_EPD_W21.cpp`), checked against the UltraChip UC8179c
//! datasheet (C0.6, "for TFT module use only") and the SeekInk `T075A04` specification (rev A0).
//! The datasheet confirms the register meanings; the vendor demo supplies every value.
//!
//! ## Four init profiles, selected before `init`
//!
//! The vendor demo uses a different init for each refresh profile, so
//! [`Uc8179RefreshMode`] is read by `init_sequence`. Changing it afterwards has no effect until
//! the display is initialised again.
//!
//! - **Full**: `01`, `06 17 17 28 17`, `04`, then PSR, TRES, `15`, CDI `10 07` and TCON. Runs the
//!   panel's OTP waveform.
//! - **Fast**: PSR, CDI `10 07`, `04`, `06 27 27 18 17`, then `E0 02` and `E5 5A`. `E0 02` sets
//!   `TSFIX`, which takes the temperature from `TS_SET`, and `E5 5A` writes it. That the value
//!   selects a shorter waveform is an inference, the datasheet only calls it a forced temperature.
//! - **Partial**: PSR, `04`, `E0 02`, `E5 6E`. Each update then enters partial mode with CDI
//!   `A9 07`, `PARTIAL_IN` and `PARTIAL_WINDOW`, and writes only the new plane.
//! - **Gray4**: the Fast init with `E5 5F`, Good Display's `EPD_Init_4G()`. The demo's own comment
//!   reads "0x5A, 1.5 s; 0x5F, 4 Gray", so the forced temperature selects the chip's built-in
//!   4-gray waveform. No LUT is uploaded.
//!
//! ## Orientation
//!
//! [`Uc8179Orientation`]: PSR `13` instead of `1F` turns the panel 180 degrees in hardware, in
//! every profile. Good Display's `EPD_Init_180()` is the source for `Full`.
//!
//! ## Tried and left out
//!
//! Two options were built and benched on 5 Dec 2026 on a `HINK-T075A04-A0`, then dropped because
//! neither changed the result. ESPHome's two-pass fast full (CDI `A9 07`, old plane written as the
//! inverse of the new frame) drew the same picture as the vendor `Fast` and took 1577 ms against
//! 1521 ms. GxEPD2's extra power writes (a fifth POWER SETTING byte `09` and PWS `E3 22`) gave a
//! picture identical to the baseline at the same 3788 ms.
//!
//! ## Things to know
//!
//! - **BUSY is active-LOW** (idle high). Pass a pull-up input. The SeekInk specification text says
//!   the opposite, but the vendor demo and four other drivers wait for HIGH.
//! - **Pixel polarity**: white is `1` for callers in every refresh mode, as on the other epdsi
//!   panels. The chip does not agree. Its CDI register's `DDX[0]` bit sets the polarity: the
//!   `10 07` that `Full` and `Fast` send (`DDX` 00) makes `1` black, and the `A9 07` that
//!   `Partial` sends (`DDX` 01) makes `1` white (datasheet CDI table). So `Full`,
//!   `Fast` and `Gray4` invert every data byte on the way out and the other two send it as given. Bench 5 Dec 2026 on a
//!   `HINK-T075A04-A0`: without the inversion a full refresh drew white on black.
//! - **RAM planes**: `ColorChannel::BlackWhite` writes `0x13` (new data) and
//!   `ColorChannel::RedYellow` writes `0x10` (old data), both with the polarity above. The vendor
//!   demo writes `0x00` to the old plane before each full or fast frame, which is white on the
//!   chip, so pass `0xFF` here. Before the first frame of a partial sequence (its base map) the
//!   vendor writes `0xFF`, which is black on the chip, so pass `0x00`.
//! - **Partial window**: x is a multiple of 8. The chip fixes the low three bits of both x bounds,
//!   so the start rounds down and the end rounds up to the bank's last pixel. In
//!   [`Uc8179RefreshMode::Partial`] a refresh with no window uses the whole panel, as the vendor
//!   demo's whole-frame partial does.
//! - **Partial out**: every windowed refresh is followed by `PARTIAL_OUT` (`0x92`), as the vendor's
//!   `EPD_Dis_Part_Time` does. The vendor's CDI `A9 07` sets `N2OCP`, which copies the new plane to
//!   the old plane after a refresh, and the bench showed each update drawing over the last without
//!   the `0x92`.
//! - **Sleep** sends CDI `F7`, power off, waits for BUSY, then deep sleep `07 A5`.
//! - **Gray4 planes**: the two planes carry the 2-bit pixel code. The chip's old plane `0x10` takes
//!   epdsi's `ColorChannel::BlackWhite` plane and the new plane `0x13` takes `ColorChannel::RedYellow`,
//!   the reverse of every other mode. Use `Gray4Polarity::ADAFRUIT_SSD1677` (both planes white is 1),
//!   the same as the SSD1683 Gray4 examples. The controller inverts both planes like it does in
//!   `Full`. Derived from the vendor's `EPD_WhiteScreen_ALL_4G()`: the new plane holds the pixel's
//!   high bit and the old plane its low bit, both inverted before sending.

#[cfg(feature = "blocking")]
use embedded_hal::delay::DelayNs;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::delay::DelayNs;
#[cfg(feature = "blocking")]
use embedded_hal::spi::SpiDevice;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::spi::SpiDevice;

use embedded_hal::digital::{InputPin, OutputPin};
#[cfg(feature = "blocking")]
use embedded_hal::digital::InputPin as Wait;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::digital::Wait;

use crate::bus::{EpdBusError, SpiBusWrapper};
use crate::traits::{ColorChannel, EpdController};

/// UC8179 command definitions.
pub mod cmd {
    /// Panel Setting
    pub const PANEL_SETTING: u8 = 0x00;
    /// Power Setting
    pub const POWER_SETTING: u8 = 0x01;
    /// Power OFF
    pub const POWER_OFF: u8 = 0x02;
    /// Power ON
    pub const POWER_ON: u8 = 0x04;
    /// Booster Soft Start
    pub const BOOSTER_SOFT_START: u8 = 0x06;
    /// Deep Sleep
    pub const DEEP_SLEEP: u8 = 0x07;
    /// Write the "old" (previous image) data plane
    pub const WRITE_OLD_DATA: u8 = 0x10;
    /// Display Refresh
    pub const DISPLAY_REFRESH: u8 = 0x12;
    /// Write the "new" (current image) data plane
    pub const WRITE_NEW_DATA: u8 = 0x13;
    /// Dual SPI mode
    pub const DUAL_SPI: u8 = 0x15;
    /// VCOM and Data Interval Setting (CDI)
    pub const CDI: u8 = 0x50;
    /// TCON setting
    pub const TCON: u8 = 0x60;
    /// Resolution Setting (TRES): HRES then VRES, each high byte first
    pub const RESOLUTION: u8 = 0x61;
    /// Partial Window
    pub const PARTIAL_WINDOW: u8 = 0x90;
    /// Partial In
    pub const PARTIAL_IN: u8 = 0x91;
    /// Partial Out
    pub const PARTIAL_OUT: u8 = 0x92;
    /// Cascade Setting (`TSFIX` and `CCEN`)
    pub const CASCADE: u8 = 0xE0;
    /// Force Temperature (`TS_SET`)
    pub const FORCE_TEMPERATURE: u8 = 0xE5;
}

/// How long to wait for BUSY to assert after `DISPLAY_REFRESH`, before waiting for it to clear
/// anyway. BUSY goes active a short while after the command, so polling at once can read idle.
const BUSY_ASSERT_TIMEOUT_MS: u32 = 500;

/// Refresh profile for the UC8179 controller.
///
/// The profile is chosen at `init`, because each one programs different registers. See the module
/// documentation.
///
/// This enum is `#[non_exhaustive]`: a new profile is added in a patch release, so a `match`
/// outside this crate needs a wildcard arm. Constructing a variant is unaffected.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Uc8179RefreshMode {
    /// Full update on the panel's OTP waveform. Good Display quotes about 3 s.
    #[default]
    Full,
    /// Fast full update: Good Display's `EPD_Init_Fast()`, a forced-temperature waveform. Good
    /// Display quotes about 1.5 s.
    Fast,
    /// Partial update of a window, or of the whole panel: Good Display's `EPD_Init_Part()`. Good
    /// Display quotes about 0.3 s.
    Partial,
    /// 4-level grayscale on the chip's built-in waveform: Good Display's `EPD_Init_4G()`, which is
    /// the fast init with a forced temperature of `0x5F`. See the module documentation for how the
    /// two planes carry the pixel code.
    Gray4,
}

/// Scan orientation of the panel, set through the PSR register's `UD` and `SHL` bits.
///
/// The chip flips the frame in hardware, so no data is rearranged. The vendor demo ships it as
/// `EPD_Init_180()` (PSR `13`). That demo only does it for its full-refresh init. The other
/// profiles use the same PSR byte, and Seeed's `Driver_UC8179` flips the same bits in all of its
/// profiles, so this controller applies the orientation to every profile.
///
/// This enum is `#[non_exhaustive]`: a new orientation is added in a patch release, so a `match`
/// outside this crate needs a wildcard arm. Constructing a variant is unaffected.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Uc8179Orientation {
    /// PSR `1F`: scan up, shift right. The datasheet default.
    #[default]
    Normal,
    /// PSR `13`: scan down, shift left, a 180 degree turn. Good Display's `EPD_Init_180()`.
    Rotate180,
}

/// UC8179 controller IC driver configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uc8179Controller {
    width: u32,
    height: u32,
    refresh_mode: Uc8179RefreshMode,
    orientation: Uc8179Orientation,
    /// Window requested through `set_window`, applied lazily around RAM writes and refreshes.
    window: Option<(u32, u32, u32, u32)>,
    /// Window currently programmed into the chip, `Some` while it is in partial mode.
    open: Option<(u32, u32, u32, u32)>,
}

impl Uc8179Controller {
    /// Creates a new UC8179 controller for a panel of `width` by `height` pixels.
    ///
    /// `width` is the source axis and `height` the gate axis, as the resolution setting expects
    /// them. The default profile is [`Uc8179RefreshMode::Full`].
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            refresh_mode: Uc8179RefreshMode::default(),
            orientation: Uc8179Orientation::default(),
            window: None,
            open: None,
        }
    }

    /// Sets the refresh profile (builder method). Applies at the next `init`.
    pub fn with_refresh_mode(mut self, mode: Uc8179RefreshMode) -> Self {
        self.refresh_mode = mode;
        self
    }

    /// Sets the refresh profile. Applies at the next `init`, so initialise the display again
    /// after changing it.
    pub fn set_refresh_mode(&mut self, mode: Uc8179RefreshMode) {
        self.refresh_mode = mode;
    }

    /// Returns the configured refresh profile.
    pub fn refresh_mode(&self) -> Uc8179RefreshMode {
        self.refresh_mode
    }

    /// Sets the scan orientation (builder method). Applies at the next `init`.
    pub fn with_orientation(mut self, orientation: Uc8179Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Sets the scan orientation. Applies at the next `init`.
    pub fn set_orientation(&mut self, orientation: Uc8179Orientation) {
        self.orientation = orientation;
    }

    /// Returns the configured scan orientation.
    pub fn orientation(&self) -> Uc8179Orientation {
        self.orientation
    }

    /// The PSR byte for the configured orientation: OTP LUT, black and white, booster on.
    fn psr(&self) -> u8 {
        match self.orientation {
            Uc8179Orientation::Normal => 0x1F,
            Uc8179Orientation::Rotate180 => 0x13,
        }
    }

    /// Whether data bytes go out inverted. `Full`, `Fast` and `Gray4` run with CDI `DDX` 00, where
    /// `1` is black, so white-is-1 data is inverted. `Partial` runs with `DDX` 01.
    fn inverts(&self) -> bool {
        self.refresh_mode != Uc8179RefreshMode::Partial
    }

    /// Clears any recorded partial window, returning to full-frame addressing.
    pub fn clear_window(&mut self) {
        self.window = None;
    }

    /// Maps a colour channel onto the RAM plane command.
    ///
    /// Black/White goes to the "new" plane `0x13`, and the second channel to the "old" plane
    /// `0x10`. `Gray4` swaps them, so epdsi's two Gray4 planes land where the vendor's 4-gray
    /// data puts them.
    fn plane_command(&self, channel: ColorChannel) -> u8 {
        let black_white = matches!(channel, ColorChannel::BlackWhite);
        if black_white == (self.refresh_mode == Uc8179RefreshMode::Gray4) {
            cmd::WRITE_OLD_DATA
        } else {
            cmd::WRITE_NEW_DATA
        }
    }

    /// The window the chip should be in: in `Partial` mode a missing window means the whole
    /// panel, in the other modes a window covering the whole panel counts as no window.
    fn wanted_window(&self) -> Option<(u32, u32, u32, u32)> {
        let full = (0, 0, self.width - 1, self.height - 1);
        match self.refresh_mode {
            Uc8179RefreshMode::Partial => Some(self.window.unwrap_or(full)),
            _ => self.window.filter(|w| *w != full),
        }
    }

    /// Encodes the 9-byte Partial Window payload for `(x_start, y_start, x_end, y_end)`.
    ///
    /// The horizontal bounds are 10-bit values whose low three bits the chip fixes (start 0, end
    /// 7), so the start rounds down and the end rounds up to the bank's last pixel. The vertical
    /// bounds are inclusive 10-bit line numbers. The last byte is `PT_SCAN` `01`, as the vendor
    /// demo sends it (gates scan inside and outside the window).
    fn window_payload(window: (u32, u32, u32, u32)) -> [u8; 9] {
        let (x_start, y_start, x_end, y_end) = window;
        let xs = (x_start & !0x07) as u16;
        let xe = (x_end | 0x07) as u16;
        let ys = y_start as u16;
        let ye = y_end as u16;
        [
            (xs >> 8) as u8,
            (xs & 0xFF) as u8,
            (xe >> 8) as u8,
            (xe & 0xFF) as u8,
            (ys >> 8) as u8,
            (ys & 0xFF) as u8,
            (ye >> 8) as u8,
            (ye & 0xFF) as u8,
            0x01,
        ]
    }
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
impl Uc8179Controller {
    /// Brings the chip's partial-window state in line with the wanted window.
    ///
    /// Entering partial mode sends CDI `A9 07` (in `Partial` mode only, as the vendor demo does),
    /// then `PARTIAL_IN`. `PARTIAL_WINDOW` is re-sent when the window changed. Leaves partial mode
    /// with `PARTIAL_OUT` when the window has been cleared.
    #[allow(clippy::type_complexity)]
    async fn sync_window<SPI, DC, RST, BUSY>(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
    ) -> Result<(), EpdBusError<SPI::Error, DC::Error, RST::Error, BUSY::Error>>
    where
        SPI: SpiDevice,
        DC: OutputPin,
        RST: OutputPin,
        BUSY: InputPin,
    {
        match (self.wanted_window(), self.open) {
            (Some(wanted), Some(current)) if wanted == current => Ok(()),
            (Some(wanted), open) => {
                if open.is_none() {
                    if self.refresh_mode == Uc8179RefreshMode::Partial {
                        bus.send_command_with_data(cmd::CDI, &[0xA9, 0x07]).await?;
                    }
                    bus.send_command(cmd::PARTIAL_IN).await?;
                }
                bus.send_command_with_data(cmd::PARTIAL_WINDOW, &Self::window_payload(wanted))
                    .await?;
                self.open = Some(wanted);
                Ok(())
            }
            (None, Some(_)) => {
                bus.send_command(cmd::PARTIAL_OUT).await?;
                self.open = None;
                Ok(())
            }
            (None, None) => Ok(()),
        }
    }

    /// Sends the resolution setting: HRES then VRES, each high byte first.
    #[allow(clippy::type_complexity)]
    async fn send_resolution<SPI, DC, RST, BUSY>(
        &self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
    ) -> Result<(), EpdBusError<SPI::Error, DC::Error, RST::Error, BUSY::Error>>
    where
        SPI: SpiDevice,
        DC: OutputPin,
        RST: OutputPin,
        BUSY: InputPin,
    {
        bus.send_command_with_data(
            cmd::RESOLUTION,
            &[
                (self.width >> 8) as u8,
                (self.width & 0xFF) as u8,
                (self.height >> 8) as u8,
                (self.height & 0xFF) as u8,
            ],
        )
        .await
    }

    /// Writes one RAM plane, inverting the bytes when the active profile needs it.
    ///
    /// `Full`, `Fast` and `Gray4` run with CDI `DDX` 00, where `1` is black, so callers' white-is-1 data
    /// is inverted here, in 64-byte chunks. `Partial` runs with `DDX` 01, where `1` is white, and
    /// sends the data unchanged.
    #[allow(clippy::type_complexity)]
    async fn send_plane<SPI, DC, RST, BUSY>(
        &self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        command: u8,
        data: &[u8],
    ) -> Result<(), EpdBusError<SPI::Error, DC::Error, RST::Error, BUSY::Error>>
    where
        SPI: SpiDevice,
        DC: OutputPin,
        RST: OutputPin,
        BUSY: InputPin,
    {
        if !self.inverts() {
            return bus.send_command_with_data(command, data).await;
        }
        bus.send_command(command).await?;
        let mut chunk = [0u8; 64];
        for part in data.chunks(chunk.len()) {
            for (out, byte) in chunk.iter_mut().zip(part) {
                *out = !*byte;
            }
            bus.send_data(&chunk[..part.len()]).await?;
        }
        Ok(())
    }

    /// Power on and wait for BUSY. The vendor demo waits 100 ms before polling, or 10 ms in its
    /// 4-gray init.
    #[allow(clippy::type_complexity)]
    async fn power_on<SPI, DC, RST, BUSY, DELAY>(
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        delay: &mut DELAY,
        settle_ms: u32,
    ) -> Result<(), EpdBusError<SPI::Error, DC::Error, RST::Error, BUSY::Error>>
    where
        SPI: SpiDevice,
        DC: OutputPin,
        RST: OutputPin,
        BUSY: InputPin + Wait,
        DELAY: DelayNs,
    {
        bus.send_command(cmd::POWER_ON).await?;
        delay.delay_ms(settle_ms).await;
        bus.wait_busy_with_delay(delay, false).await
    }
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
impl<SPI, DC, RST, BUSY> EpdController<SpiBusWrapper<SPI, DC, RST, BUSY>> for Uc8179Controller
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
        // The vendor demo pulses reset once, 10 ms low and 10 ms high, and does not poll BUSY
        // before the first command. A reset leaves the chip outside partial mode.
        bus.hard_reset(delay, 10).await?;
        self.open = None;

        let psr = self.psr();

        match self.refresh_mode {
            Uc8179RefreshMode::Full => {
                bus.send_command_with_data(cmd::POWER_SETTING, &[0x07, 0x07, 0x3F, 0x3F])
                    .await?;
                bus.send_command_with_data(cmd::BOOSTER_SOFT_START, &[0x17, 0x17, 0x28, 0x17])
                    .await?;
                Self::power_on(bus, delay, 100).await?;
                // LUT from OTP, black/white mode, in the configured orientation.
                bus.send_command_with_data(cmd::PANEL_SETTING, &[psr])
                    .await?;
                self.send_resolution(bus).await?;
                bus.send_command_with_data(cmd::DUAL_SPI, &[0x00]).await?;
                bus.send_command_with_data(cmd::CDI, &[0x10, 0x07]).await?;
                bus.send_command_with_data(cmd::TCON, &[0x22]).await?;
            }
            Uc8179RefreshMode::Fast => {
                bus.send_command_with_data(cmd::PANEL_SETTING, &[psr])
                    .await?;
                bus.send_command_with_data(cmd::CDI, &[0x10, 0x07]).await?;
                Self::power_on(bus, delay, 100).await?;
                bus.send_command_with_data(cmd::BOOSTER_SOFT_START, &[0x27, 0x27, 0x18, 0x17])
                    .await?;
                bus.send_command_with_data(cmd::CASCADE, &[0x02]).await?;
                bus.send_command_with_data(cmd::FORCE_TEMPERATURE, &[0x5A])
                    .await?;
            }
            Uc8179RefreshMode::Gray4 => {
                // `EPD_Init_4G`: the fast init, a 10 ms settle after power on, and `E5 5F`.
                bus.send_command_with_data(cmd::PANEL_SETTING, &[psr])
                    .await?;
                bus.send_command_with_data(cmd::CDI, &[0x10, 0x07]).await?;
                Self::power_on(bus, delay, 10).await?;
                bus.send_command_with_data(cmd::BOOSTER_SOFT_START, &[0x27, 0x27, 0x18, 0x17])
                    .await?;
                bus.send_command_with_data(cmd::CASCADE, &[0x02]).await?;
                bus.send_command_with_data(cmd::FORCE_TEMPERATURE, &[0x5F])
                    .await?;
            }
            Uc8179RefreshMode::Partial => {
                bus.send_command_with_data(cmd::PANEL_SETTING, &[psr])
                    .await?;
                Self::power_on(bus, delay, 100).await?;
                bus.send_command_with_data(cmd::CASCADE, &[0x02]).await?;
                bus.send_command_with_data(cmd::FORCE_TEMPERATURE, &[0x6E])
                    .await?;
            }
        }
        Ok(())
    }

    /// Records the window without emitting any command.
    ///
    /// The chip is put into partial mode lazily, right before the next RAM write or refresh, so
    /// the stream matches the vendor demo's: CDI, `PARTIAL_IN`, `PARTIAL_WINDOW`, new plane,
    /// refresh. Use [`Uc8179Controller::clear_window`] to return to full-frame addressing.
    async fn set_window(
        &mut self,
        _bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        x_start: u32,
        y_start: u32,
        x_end: u32,
        y_end: u32,
    ) -> Result<(), Self::Error> {
        self.window = Some((x_start, y_start, x_end, y_end));
        Ok(())
    }

    async fn set_cursor(
        &mut self,
        _bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        _x: u32,
        _y: u32,
    ) -> Result<(), Self::Error> {
        // The UC8179 has no separate RAM cursor; the window sets where data lands.
        Ok(())
    }

    async fn write_frame(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        channel: ColorChannel,
        data: &[u8],
    ) -> Result<(), Self::Error> {
        self.sync_window(bus).await?;
        self.send_plane(bus, self.plane_command(channel), data)
            .await
    }

    async fn write_frame_pattern(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        channel: ColorChannel,
        byte: u8,
        count: usize,
    ) -> Result<(), Self::Error> {
        self.sync_window(bus).await?;
        bus.send_command(self.plane_command(channel)).await?;
        let byte = if self.inverts() { !byte } else { byte };
        bus.send_data_repeated(byte, count).await
    }

    async fn trigger_refresh<DELAY: DelayNs>(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        delay: &mut DELAY,
    ) -> Result<(), Self::Error> {
        self.sync_window(bus).await?;
        bus.send_command(cmd::DISPLAY_REFRESH).await?;
        // The vendor demo says a gap before polling BUSY is necessary, 200 us at least.
        delay.delay_ms(1).await;
        // Wait for BUSY to actually assert before waiting for it to clear. The result is not
        // checked: a panel that never asserts reads idle below and returns at once.
        bus.wait_busy_assert(delay, false, BUSY_ASSERT_TIMEOUT_MS)
            .await?;
        bus.wait_busy_with_delay(delay, false).await?;

        if self.open.is_some() {
            // The vendor's windowed update (`EPD_Dis_Part_Time`) leaves partial mode after every
            // refresh. Without it the previous frame was not kept as the old plane on the bench,
            // and each update drew over the last one.
            bus.send_command(cmd::PARTIAL_OUT).await?;
            self.open = None;
        }
        Ok(())
    }

    async fn sleep<DELAY: DelayNs>(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        delay: &mut DELAY,
    ) -> Result<(), Self::Error> {
        bus.send_command_with_data(cmd::CDI, &[0xF7]).await?;
        bus.send_command(cmd::POWER_OFF).await?;
        bus.wait_busy_with_delay(delay, false).await?;
        bus.send_command_with_data(cmd::DEEP_SLEEP, &[0xA5]).await
    }
}
