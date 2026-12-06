//! Panel specification for HINK-T075A04 (7.5" 800x480 Monochrome e-Paper display).
//!
//! ### Hardware Notes:
//! - **Panel Model**: `HINK-T075A04-A0`, a SeekInk / JiangXi XingTai Technology module (specification
//!   `T075A04`, rev A0, 2025-07-29, P/N `9000512133`). Seeed Studio sells it as SKU `104990861`
//!   ("7.5" Monochrome ePaper Display with 800x480 Pixels"). The flex tail carries a QR sticker
//!   starting `HT075A04`. The TFT is a BOE `FL075WVQ-N70`.
//! - **Good Display Equivalent**: `GDEY075T7` ([Product Page](https://www.good-display.com/product/396.html)),
//!   exposed as the [`GDEY075T7`] alias. Same controller, raster and 170.2 x 111.2 mm outline, and the
//!   same init bytes. It is an alias and not a separate type because the vendor demo for the
//!   `GDEY075T7` ran unchanged on the HINK unit. **Only a HINK unit has been tested.** Genuine Good
//!   Display glass carries a different flex (`FPC-C001`) and its OTP waveform has not been
//!   compared.
//! - **GxEPD2 name**: `GxEPD2_750_GDEY075T7`, exposed as an alias.
//! - **Controller IC**: UC8179 (also marketed as GD7965). Use
//!   [`Uc8179Controller`](crate::controllers::Uc8179Controller). The controller never sees the
//!   panel type, so pairing this panel with another controller gives a wrong or blank picture,
//!   not a compile error.
//! - **Native Resolution**: 800 x 480 pixels, 48,000 bytes per frame, 1 bit per pixel, white is `1`.
//! - **Busy polarity**: Active-**LOW** (busy while LOW). The SeekInk specification text says
//!   "when Busy is High", but it names the pin `BUSY_N` and the vendor demo waits for HIGH.
//! - **Refresh**: Good Display quotes about 3 s full, 1.5 s fast and 0.3 s partial. It also lists a
//!   4-gray mode, available as `Uc8179RefreshMode::Gray4` (two planes, see the controller docs).

use crate::traits::{ColorMode, EpdPanel};

/// Physical panel specification for the SeekInk `HINK-T075A04-A0` 7.5" Monochrome ePaper (UC8179).
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HINK_T075A04;

/// Type alias for Good Display part number `GDEY075T7`.
pub type GDEY075T7 = HINK_T075A04;

/// GxEPD2 reference alias for this panel (`GxEPD2_750_GDEY075T7`).
#[allow(non_camel_case_types)]
pub type GxEPD2_750_GDEY075T7 = HINK_T075A04;

impl EpdPanel for HINK_T075A04 {
    /// Panel physical width in pixels.
    const WIDTH: u32 = 800;

    /// Panel physical height in pixels.
    const HEIGHT: u32 = 480;

    /// Panel color operating mode (Monochrome Black and White).
    const COLOR_MODE: ColorMode = ColorMode::BlackWhite;
}
