//! Panel specification for GDEY0213B74 (2.13" 122x250 Monochrome e-Paper display).
//!
//! ### Hardware Notes:
//! - **Controller IC**: SSD1680Z8 (Good Display `GDEY0213B74` specification). The product page
//!   (`/product/391`) says "SSD1680Z", while the older [`GDEM0213B74`](crate::panels::GDEM0213B74)
//!   page says "SSD1680". Both specifications name SSD1680Z8, and the vendor demos send the same
//!   init registers, so this panel uses the same `Ssd1680Controller` as the GDEM.
//! - **Successor**: Good Display lists the GDEM0213B74 as EOL and recommends this part.
//! - **Native Resolution**: 122 x 250 pixels (visible), 128-pixel RAM rows (16 bytes), handled by
//!   the controller's byte-boundary window/cursor addressing.
//! - **Busy Polarity**: Active-HIGH (busy while HIGH).
//! - **RAM offset**: none. Under Zephyr's `ssd16xx` driver and Adafruit's
//!   `ThinkInk_213_Mono_GDEY0213B74` (`_xram_offset = 0`) this glass renders without the 8-pixel
//!   shift the `FPC-7528B` GDEM shows. `epdsi` needs no offset for either.
//! - **4-level grayscale (Gray4)**: Good Display's page lists it, but its demo has no Gray4 code.
//!   `GRAY4` here is the same Adafruit_EPD `ThinkInk_213_Grayscale4_MFGN` bundle the GDEM uses,
//!   and renders four distinct tones on this glass (bench, 2 Dec 2026, flex `FPC-A002`).
//!   Use it via
//!   `Ssd1680Controller::for_panel::<GDEY0213B74>().with_gray4(GDEY0213B74::GRAY4)` together with
//!   [`Ssd168xRefreshMode::Gray4`](crate::controllers::Ssd168xRefreshMode::Gray4).
//! - **Hardware-verified** (bench, 2 Dec 2026), one unit (flex `FPC-A002 20.04.08`), async on
//!   RP2350: mono Full and Partial, and Gray4. No blocking-API or other-host run yet.
//! - **Refresh**: Good Display quotes 3 s full, 1.5 s fast and 0.3 s partial. Measured on
//!   the bench unit (2 Dec 2026, Pico 2, 16 MHz SPI, full-frame, `refresh()` only): `Full`
//!   2195 ms, `FastFull` 1475 ms (about 33% faster, unlike the `GDEY0266T90H` where it is
//!   slower) and `Partial` 764 ms; each repeated identically over four updates. Ghosting
//!   across modes was not assessed. Good Display's 0.3 s partial was not reproduced.
//!
//! ### Vendor References
//! - Good Display product page: <https://www.good-display.com/product/391.html>
//! - Good Display demo: `AU-GDEY0213B74-2FP-20230712`
//! - GxEPD2: `GxEPD2_213_GDEY0213B74`

use crate::traits::{ColorMode, EpdPanel, Gray4Registers};

/// Physical panel driver specification for the Good Display GDEY0213B74 2.13" Monochrome ePaper
/// (SSD1680Z8, flex `FPC-A002`).
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GDEY0213B74;

/// GxEPD2 reference alias for this panel (`GxEPD2_213_GDEY0213B74`).
#[allow(non_camel_case_types)]
pub type GxEPD2_213_GDEY0213B74 = GDEY0213B74;

impl EpdPanel for GDEY0213B74 {
    /// Panel visible width in pixels.
    const WIDTH: u32 = 122;

    /// Panel visible height in pixels.
    const HEIGHT: u32 = 250;

    /// Panel color operating mode (Monochrome Black and White).
    const COLOR_MODE: ColorMode = ColorMode::BlackWhite;

    /// 4-level grayscale register bundle, opt-in (pass explicitly via
    /// `.with_gray4(GDEY0213B74::GRAY4)`). Same bytes as
    /// [`GDEM0213B74::GRAY4`](crate::panels::GDEM0213B74), from Adafruit_EPD, not Good Display.
    const GRAY4: Option<Gray4Registers> = Some(Gray4Registers {
        vcom: 0x28,
        gate_voltage: 0x17,
        source_voltage: [0x41, 0xAE, 0x32],
        border_waveform: 0x04,
        lut_end_option: 0x22,
        lut: &super::gdem0213b74::GRAY4_LUT,
    });
}
