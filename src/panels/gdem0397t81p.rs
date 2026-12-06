//! Panel specification for GDEM0397T81P (3.97" 800 x 480 Monochrome e-Paper display).
//!
//! ### Hardware Notes:
//! - **Vendor Hardware**: Good Display `GDEM0397T81P`, 24-pin FPC. Waveshare's
//!   `ESP32-S3-ePaper-3.97` board uses a 3.97" 800 x 480 panel whose init matches this glass; the
//!   exact part on that board is read from its schematic and rear label, so treat the pairing as
//!   unconfirmed until the panel is checked.
//! - **Controller IC**: SSD1677 command set, driven through [`Ssd1677Controller`](crate::controllers::Ssd1677Controller).
//!   Build it with `Ssd1677Controller::for_panel::<GDEM0397T81P>()`: that call picks up this
//!   panel's [`FAST_TEMP`](EpdPanel::FAST_TEMP) and [`GATE_SCAN_REVERSED`](EpdPanel::GATE_SCAN_REVERSED)
//!   values. `Ssd1677Controller::new(...)` alone leaves both at the `GDEQ0426T82` defaults, which
//!   renders this panel flipped.
//! - **Native Resolution**: 800 x 480 pixels. The vendor demo names it 480 x 800 (`EPD_WIDTH` is
//!   the gate count there); it is the same raster, with 800 sources and 480 gates.
//! - **Busy Polarity**: Active-**HIGH** (busy while HIGH), per the vendor demo's `Epaper_READBUSY`.
//! - **Refresh**: `0xF7` full, `0xD7` with temperature register `0x1A = 0x6A` for fast (vendor
//!   comment: about 1.5 s), `0xFF` partial.
//! - **Reference sources**: Good Display `A8266-GDEM0397T81P-FP4G-20241127` demo and the
//!   `GDEM0397T81P` specification sheet (rev 1.0, 28 Nov 2024), plus Waveshare's `EPD_3in97`
//!   driver as a second source.
//!
//! ### Deliberate departures from the vendor demo
//! - **Gate direction**: the demo writes RAM with data entry mode `0x03` (Y counts up from 0).
//!   This panel therefore sets `GATE_SCAN_REVERSED = false`, which is the opposite of
//!   `GDEQ0426T82`. Waveshare's full-refresh init uses `0x01`, but its partial path resets to
//!   the power-on default (`0x03`), so it does not contradict the vendor demo.
//! - **Booster soft-start**: the controller writes `0x40` as the last byte of `0x0C`, the crate-wide
//!   SSD1677 choice. Both demos write `0x80`. The datasheet lists both as valid inrush levels.
//! - **Display update control 1**: epdsi writes `0x21` before every trigger, which neither demo does.
//! - **Not wired yet**: Gray4. Waveshare ships a 4-gray init for this panel, but nothing here has
//!   been benched against it.

use crate::traits::{ColorMode, EpdPanel};

/// Physical panel specification for the Good Display GDEM0397T81P (SSD1677, 800 x 480).
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GDEM0397T81P;

impl EpdPanel for GDEM0397T81P {
    /// Panel physical width in pixels.
    const WIDTH: u32 = 800;

    /// Panel physical height in pixels.
    const HEIGHT: u32 = 480;

    /// Panel color operating mode (Monochrome Black and White).
    const COLOR_MODE: ColorMode = ColorMode::BlackWhite;

    /// Fast refresh temperature register value from the vendor demo's `EPD_HW_Init_Fast`.
    const FAST_TEMP: Option<u8> = Some(0x6A);

    /// The vendor demo counts RAM Y upward from the first row.
    const GATE_SCAN_REVERSED: bool = false;
}
