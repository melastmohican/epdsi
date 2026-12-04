//! Pervasive Displays BWRY (Black/White/Red/Yellow, Spectra-4) E-Paper Display Controller implementation.
//!
//! Unlike [`crate::controllers::pervasive_bw::PervasiveBwController`] (DriverC/DriverF, BWR family),
//! the BWRY COG family sources nearly all of its init-time register values (PSR, booster, PLL, CDI/VCOM,
//! resolution) from the panel's on-chip OTP memory. Reading that OTP data requires the panel's
//! bit-banged 3-wire handshake (see [`crate::bus3::Spi3Bus`]) — [`PervasiveBwryController::read_otp`]
//! must be called once, using raw GPIO pins (not the hardware SPI peripheral), before
//! [`crate::traits::EpdController::init_sequence`] is invoked through the normal `SpiBusWrapper`.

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
use crate::bus3::{DynamicPin, Spi3Bus, Spi3BusError};
use crate::traits::{ColorChannel, EpdController};

/// Pervasive Displays BWRY Command Register Definitions
pub mod cmd {
    /// Panel Setting Register (PSR)
    pub const PSR: u8 = 0x00;
    /// Power Off command
    pub const POWER_OFF: u8 = 0x02;
    /// Power On command
    pub const POWER_ON: u8 = 0x04;
    /// Write image data (single packed 2bpp BWRY plane)
    pub const WRITE_DATA: u8 = 0x10;
    /// Display Refresh command (DRF)
    pub const DISPLAY_REFRESH: u8 = 0x12;
    /// VCOM and Data Interval Setting (CDI)
    pub const CDI: u8 = 0x50;
    /// Active/state select register
    pub const ACTIVE_STATE: u8 = 0xE0;
    /// Input Temperature value selection (BWRY uses 0xE6, not the BWR family's 0xE5)
    pub const INPUT_TEMP: u8 = 0xE6;
    /// OTP read chip-ID command
    pub const READ_CHIP_ID: u8 = 0x70;
}

/// Pervasive BWRY COG driver IC variant family.
///
/// This enum is `#[non_exhaustive]`: a new COG driver family is added in a patch release, so a `match` outside
/// this crate needs a wildcard arm. Constructing a variant is unaffected.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum PervasiveBwryVariant {
    /// Driver F (e.g. `E2154QS0F1` / `EPD_154_QS_0F`, shared with `213_QS_0F`/`266_QS_0F`).
    /// 48-byte OTP read, chip ID `0x0302` (raw `0x8302` is normalized to `0x0302`).
    #[default]
    DriverF,
    /// Driver A (e.g. `E2417QS0A3` / `EPD_417_QS_0A`). 112-byte OTP read (with bank-2 fallback), chip ID `0x0605`.
    DriverA,
}

impl PervasiveBwryVariant {
    /// Expected OTP chip-ID handshake value for this variant.
    fn expected_chip_id(self) -> u16 {
        match self {
            Self::DriverF => 0x0302,
            Self::DriverA => 0x0605,
        }
    }

    /// Number of OTP bytes to read for this variant.
    fn otp_len(self) -> usize {
        match self {
            Self::DriverF => 48,
            Self::DriverA => 112,
        }
    }
}

/// Error type for [`PervasiveBwryController::read_otp`], extending bit-banged bus errors with OTP
/// handshake failures.
///
/// This enum is `#[non_exhaustive]`: a new failure mode can arrive in a patch release, so a `match` outside this crate needs a wildcard arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum PervasiveBwryOtpError<CSE, SCKE, DATAE, DCE, RSTE, BUSYE> {
    /// Underlying bit-banged bus/GPIO error.
    Bus(Spi3BusError<CSE, SCKE, DATAE, DCE, RSTE, BUSYE>),
    /// OTP chip-ID handshake returned an unexpected value.
    UnexpectedChipId(u16),
    /// OTP bank-start marker (`0xA5`) was not found at either the primary or bank-2 fallback offset.
    InvalidOtpMarker,
}

impl<CSE, SCKE, DATAE, DCE, RSTE, BUSYE> core::fmt::Display
    for PervasiveBwryOtpError<CSE, SCKE, DATAE, DCE, RSTE, BUSYE>
where
    CSE: core::fmt::Debug,
    SCKE: core::fmt::Debug,
    DATAE: core::fmt::Debug,
    DCE: core::fmt::Debug,
    RSTE: core::fmt::Debug,
    BUSYE: core::fmt::Debug,
{
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            PervasiveBwryOtpError::Bus(e) => write!(f, "OTP read failed on the bus: {e}"),
            PervasiveBwryOtpError::UnexpectedChipId(id) => {
                write!(f, "unexpected OTP chip ID {id:#06x}")
            }
            PervasiveBwryOtpError::InvalidOtpMarker => {
                f.write_str("OTP bank-start marker 0xA5 not found")
            }
        }
    }
}

impl<CSE, SCKE, DATAE, DCE, RSTE, BUSYE> core::error::Error
    for PervasiveBwryOtpError<CSE, SCKE, DATAE, DCE, RSTE, BUSYE>
where
    CSE: core::fmt::Debug,
    SCKE: core::fmt::Debug,
    DATAE: core::fmt::Debug,
    DCE: core::fmt::Debug,
    RSTE: core::fmt::Debug,
    BUSYE: core::fmt::Debug,
{
}

impl<CSE, SCKE, DATAE, DCE, RSTE, BUSYE> From<Spi3BusError<CSE, SCKE, DATAE, DCE, RSTE, BUSYE>>
    for PervasiveBwryOtpError<CSE, SCKE, DATAE, DCE, RSTE, BUSYE>
{
    fn from(e: Spi3BusError<CSE, SCKE, DATAE, DCE, RSTE, BUSYE>) -> Self {
        Self::Bus(e)
    }
}

/// Pervasive Displays BWRY (Black/White/Red/Yellow) COG Controller IC driver implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PervasiveBwryController {
    width: u32,
    height: u32,
    temperature_c: i8,
    variant: PervasiveBwryVariant,
    /// OTP-derived register data, sized for DriverA's larger case (112 bytes); DriverF only populates `[0..48]`.
    /// Populated by [`Self::read_otp`], which must be called before `init_sequence`.
    otp_data: [u8; 112],
}

impl PervasiveBwryController {
    /// Creates a new Pervasive BWRY controller instance with target resolution.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            temperature_c: 25,
            variant: PervasiveBwryVariant::default(),
            otp_data: [0u8; 112],
        }
    }

    /// Sets operating ambient temperature in Celsius (builder method).
    pub fn with_temperature(mut self, temperature_c: i8) -> Self {
        self.temperature_c = temperature_c;
        self
    }

    /// Sets ambient temperature in Celsius.
    pub fn set_temperature(&mut self, temperature_c: i8) {
        self.temperature_c = temperature_c;
    }

    /// Returns current operating ambient temperature in Celsius.
    pub fn temperature(&self) -> i8 {
        self.temperature_c
    }

    /// Sets driver IC variant (builder method).
    pub fn with_variant(mut self, variant: PervasiveBwryVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Sets driver IC variant.
    pub fn set_variant(&mut self, variant: PervasiveBwryVariant) {
        self.variant = variant;
    }

    /// Returns current driver IC variant.
    pub fn variant(&self) -> PervasiveBwryVariant {
        self.variant
    }

}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
impl PervasiveBwryController {
    /// Performs the panel reset and OTP chip-ID/register read handshake over the bit-banged
    /// 3-wire bus, populating the register data later consumed by `init_sequence`. Must be called
    /// once, using raw GPIO pins (not the hardware SPI peripheral / `SpiBusWrapper`), before
    /// building the driver's normal `SpiBusWrapper`-based bus and calling `EpdDriver::init`.
    #[allow(clippy::type_complexity)]
    pub async fn read_otp<CS, SCK, DATA, DC, RST, BUSY, DELAY>(
        &mut self,
        bus: &mut Spi3Bus<CS, SCK, DATA, DC, RST, BUSY>,
        delay: &mut DELAY,
    ) -> Result<
        (),
        PervasiveBwryOtpError<
            CS::Error,
            SCK::Error,
            DATA::Error,
            DC::Error,
            RST::Error,
            BUSY::Error,
        >,
    >
    where
        CS: OutputPin,
        SCK: OutputPin,
        DATA: DynamicPin,
        DC: OutputPin,
        RST: OutputPin,
        BUSY: InputPin,
        DELAY: DelayNs,
    {
        bus.reset(delay).await?;

        // Chip-ID handshake (shared preamble for both variants)
        bus.write_cmd(delay, cmd::READ_CHIP_ID).await?;
        delay.delay_ms(8).await;
        let hi = bus.read_data_byte(delay).await?;
        let lo = bus.read_data_byte(delay).await?;
        let raw = ((hi as u16) << 8) | (lo as u16);
        let id = if raw == 0x8302 { 0x0302 } else { raw };
        if id != self.variant.expected_chip_id() {
            return Err(PervasiveBwryOtpError::UnexpectedChipId(id));
        }

        let otp_len = self.variant.otp_len();

        match self.variant {
            PervasiveBwryVariant::DriverF => {
                bus.write_cmd(delay, 0xa4).await?;
                bus.write_data(delay, 0x15).await?;
                bus.write_data(delay, 0x00).await?;
                bus.write_data(delay, 0x01).await?;
                bus.wait_busy(delay).await?;
                bus.write_cmd(delay, 0xa1).await?;
                let _dummy = bus.read_data_byte(delay).await?;
                self.otp_data[0] = bus.read_byte_no_dc(delay).await?;
                if self.otp_data[0] != 0xa5 {
                    return Err(PervasiveBwryOtpError::InvalidOtpMarker);
                }
            }
            PervasiveBwryVariant::DriverA => {
                bus.write_cmd(delay, 0xa2).await?;
                bus.write_data(delay, 0x00).await?;
                bus.write_data(delay, 0x15).await?;
                bus.write_data(delay, 0x00).await?;
                bus.write_cmd(delay, 0xa0).await?;
                bus.write_cmd(delay, 0x92).await?;
                let _dummy = bus.read_data_byte(delay).await?;
                self.otp_data[0] = bus.read_byte_no_dc(delay).await?;
                if self.otp_data[0] != 0xa5 {
                    // Bank-2 fallback: discard 111 bytes, then re-check the marker.
                    for _ in 1..0x70 {
                        bus.read_byte_no_dc(delay).await?;
                    }
                    self.otp_data[0] = bus.read_byte_no_dc(delay).await?;
                    if self.otp_data[0] != 0xa5 {
                        return Err(PervasiveBwryOtpError::InvalidOtpMarker);
                    }
                }
            }
        }

        for byte in &mut self.otp_data[1..otp_len] {
            *byte = bus.read_byte_no_dc(delay).await?;
        }

        Ok(())
    }
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
impl<SPI, DC, RST, BUSY> EpdController<SpiBusWrapper<SPI, DC, RST, BUSY>>
    for PervasiveBwryController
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
        // Hardware reset sequence (matches the reference's per-`updateNormal()`-call COG_reset();
        // `read_otp` already performed the initial reset once as part of `begin()`).
        bus.hard_reset(delay, 20).await?;

        // Pervasive BWRY busy pin is active-low (busy when LOW)
        bus.wait_busy_with_delay(delay, false).await?;

        // Common preamble
        bus.send_command_with_data(cmd::ACTIVE_STATE, &[0x02])
            .await?;
        bus.send_command_with_data(cmd::INPUT_TEMP, &[self.temperature_c as u8])
            .await?;

        match self.variant {
            PervasiveBwryVariant::DriverF => {
                bus.send_command(0xa5).await?;
                bus.wait_busy_with_delay(delay, false).await?;
                bus.send_command_with_data(0x01, &self.otp_data[16..17])
                    .await?;
                bus.send_command_with_data(cmd::PSR, &self.otp_data[17..19])
                    .await?;
                bus.send_command_with_data(0x03, &self.otp_data[30..33])
                    .await?;
                bus.send_command_with_data(0x06, &self.otp_data[23..30])
                    .await?;
                bus.send_command_with_data(cmd::CDI, &self.otp_data[39..40])
                    .await?;
                bus.send_command_with_data(0x60, &self.otp_data[40..42])
                    .await?;
                bus.send_command_with_data(0x61, &self.otp_data[19..23])
                    .await?;
                bus.send_command_with_data(0xe7, &self.otp_data[33..34])
                    .await?;
                bus.send_command_with_data(0xe3, &self.otp_data[42..43])
                    .await?;
                bus.send_command_with_data(0x4d, &self.otp_data[43..44])
                    .await?;
                bus.send_command_with_data(0xb4, &self.otp_data[44..45])
                    .await?;
                bus.send_command_with_data(0xb5, &self.otp_data[45..46])
                    .await?;
                bus.send_command_with_data(0xe9, &[0x01]).await?;
                bus.send_command_with_data(0x30, &[0x08]).await?; // PLL (fixed, not OTP-derived for this variant)
            }
            PervasiveBwryVariant::DriverA => {
                bus.send_command_with_data(0x01, &self.otp_data[16..17])
                    .await?;
                bus.send_command_with_data(cmd::PSR, &self.otp_data[17..19])
                    .await?;
                bus.send_command_with_data(0x03, &self.otp_data[30..33])
                    .await?;
                bus.send_command_with_data(0x06, &self.otp_data[23..26])
                    .await?;
                bus.send_command_with_data(cmd::CDI, &self.otp_data[39..40])
                    .await?;
                bus.send_command_with_data(0x60, &self.otp_data[40..42])
                    .await?;
                bus.send_command_with_data(0x61, &self.otp_data[19..23])
                    .await?;
                bus.send_command_with_data(0xe3, &self.otp_data[42..43])
                    .await?;
                bus.send_command_with_data(0xe7, &self.otp_data[33..34])
                    .await?;
                bus.send_command_with_data(0x65, &self.otp_data[34..38])
                    .await?;
                bus.send_command_with_data(0x30, &self.otp_data[38..39])
                    .await?;
                bus.send_command_with_data(0xe9, &[0x01]).await?;
                bus.send_command(cmd::POWER_ON).await?;
                bus.wait_busy_with_delay(delay, false).await?;
            }
        }

        Ok(())
    }

    async fn set_window(
        &mut self,
        _bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        _x_start: u32,
        _y_start: u32,
        _x_end: u32,
        _y_end: u32,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn set_cursor(
        &mut self,
        _bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        _x: u32,
        _y: u32,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn write_frame(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        _channel: ColorChannel,
        data: &[u8],
    ) -> Result<(), Self::Error> {
        bus.send_command_with_data(cmd::WRITE_DATA, data).await
    }

    async fn write_frame_pattern(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        _channel: ColorChannel,
        byte: u8,
        count: usize,
    ) -> Result<(), Self::Error> {
        bus.send_command(cmd::WRITE_DATA).await?;
        bus.send_data_repeated(byte, count).await
    }

    async fn trigger_refresh<DELAY: DelayNs>(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        delay: &mut DELAY,
    ) -> Result<(), Self::Error> {
        if self.variant == PervasiveBwryVariant::DriverF {
            bus.send_command(cmd::POWER_ON).await?;
            bus.wait_busy_with_delay(delay, false).await?;
        }
        bus.send_command_with_data(cmd::DISPLAY_REFRESH, &[0x00])
            .await?;
        bus.wait_busy_with_delay(delay, false).await
    }

    async fn sleep<DELAY: DelayNs>(
        &mut self,
        bus: &mut SpiBusWrapper<SPI, DC, RST, BUSY>,
        delay: &mut DELAY,
    ) -> Result<(), Self::Error> {
        bus.send_command_with_data(cmd::POWER_OFF, &[0x00]).await?;
        bus.wait_busy_with_delay(delay, false).await?;
        // DriverF has no additional shutdown command (falls to the reference's `default:` case);
        // DriverA re-sends the PSR from OTP-derived data before the long power-down delay. The
        // leading 5-second delay matches `Pervasive_BWRY_Small::COG_stopDCDC()`'s
        // `eScreen_EPD_417_QS_0A` case exactly; omitting it was a real gap, not a rounding
        // choice, confirmed directly against that C++ source rather than assumed.
        if self.variant == PervasiveBwryVariant::DriverA {
            delay.delay_ms(5000).await;
            bus.send_command_with_data(cmd::PSR, &self.otp_data[26..28])
                .await?;
            delay.delay_ms(100).await;
        }
        Ok(())
    }
}
