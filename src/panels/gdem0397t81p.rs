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
//!   renders this panel mirrored on the Waveshare board.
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
//! - **Gate direction**: the Good Display demo writes RAM with data entry mode `0x03` (Y counts up
//!   from 0). This panel sets `GATE_SCAN_REVERSED = true` instead: Y-decrement entry mode `0x01`
//!   and a Y range of 479 down to 0, which is what Waveshare's `EPD_3in97` init writes. Benched on
//!   the Waveshare ESP32-S3-ePaper-3.97 on 6 Dec 2026: with `false` the picture came out mirrored,
//!   with `true` the text reads correctly and the layout matches the demo. The `0x03` direction
//!   has not been benched on a bare Good Display module.
//! - **Booster soft-start**: the controller writes `0x40` as the last byte of `0x0C`, the crate-wide
//!   SSD1677 choice. Both demos write `0x80`. The datasheet lists both as valid inrush levels.
//! - **Partial refresh**: `PARTIAL_KEEPS_POWER = true` follows GxEPD2's flow (one `0xE0` power-up,
//!   then `0xFC`, no reset) instead of the demo's reset plus `0xFF`. Benched on the Waveshare board
//!   on 6 Dec 2026: the demo flow made every stroke blink, this one did not. Run `init()` before a
//!   full refresh that follows partials. Slow fading of the ink over many partial steps remains
//!   and shows with every Arduino driver too.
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

    /// Waveshare's init counts RAM Y downward (entry mode `0x01`). Benched on the board.
    const GATE_SCAN_REVERSED: bool = true;

    /// GxEPD2's partial flow. The Good Display demo flow (reset, then `0xFF`) made drawn strokes
    /// blink on every step on the Waveshare board; powering up once and using `0xFC` did not.
    const PARTIAL_KEEPS_POWER: bool = true;
}
