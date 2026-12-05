//! Panel specification for GDEY029F51H (2.9" 168x384 Quad-Color e-Paper display).
//!
//! ### Hardware Notes:
//! - **Panel Model**: `GDEY029F51H` ([Product Page](https://www.good-display.com/product/464.html)),
//!   rear sticker `029SW-F51H-B2`. Good Display lists the raster as 384 x 168. The IC sees it as
//!   168 pixels per RAM row and 384 rows, which is what `WIDTH` and `HEIGHT` hold here.
//! - **Not the `GDEY029F52`**: that product is a JD79661 at 128 x 296. Check the rear sticker
//!   before choosing a panel type, because a unit ordered as an F51H once arrived as an F52.
//! - **Controller IC**: JD79667. Use [`Jd79667Controller`](crate::controllers::Jd79667Controller).
//!   The controller never sees the panel type, so pairing this panel with another variant
//!   gives a wrong or blank picture, not a compile error.
//! - **Observed `R70H` revision bytes**: `85 02 01` on a Good Display unit (lot `N9B8401`).
//!   The JD79667AA datasheet lists `05 02 01`, so the value matches once the top bit is cleared.
//! - **Init**: follows Good Display's demo `AU-GDEY029F51H-20230712`: PSR `0F 29`, TRES
//!   `00 A8 01 80`, then the same vendor registers as the JD79661.
//! - **Native Resolution**: 168 x 384 pixels
//! - **RAM Alignment**: 168 pixels (42 bytes per row), 16,128 bytes per 2bpp Quad-Color frame.
//! - **Flex tail**: this unit's FPC (`FPC-H016`) has its contacts on the rear face. Top-contact
//!   only 24-pin sockets, such as the Adafruit Feather RP2040 ThinkInk, need a Type-D
//!   (opposite-side) FFC cable.
//! - **Colour codes**: black `00`, white `01`, yellow `10`, red `11`.

use crate::traits::{ColorMode, EpdPanel};

/// Physical panel specification for Good Display `GDEY029F51H` (JD79667).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GDEY029F51H;

impl EpdPanel for GDEY029F51H {
    /// Panel physical width in pixels (RAM row length).
    const WIDTH: u32 = 168;

    /// Panel physical height in pixels (number of RAM rows).
    const HEIGHT: u32 = 384;

    /// Panel color operating mode (Quad-Color: Black, White, Red, Yellow).
    const COLOR_MODE: ColorMode = ColorMode::QuadColor;
}
