//! Sub-region stack page buffer for low-RAM microcontrollers.

#[cfg(feature = "graphics")]
use embedded_graphics_core::{
    geometry::{Point, Size},
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::Rectangle,
};

/// Display rotation options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum DisplayRotation {
    /// 0 degrees (default)
    #[default]
    Rotate0,
    /// 90 degrees clockwise
    Rotate90,
    /// 180 degrees clockwise
    Rotate180,
    /// 270 degrees clockwise
    Rotate270,
}

/// A memory-constrained stack sub-region buffer for paged rendering.
pub struct PageBuffer<'a> {
    buffer: &'a mut [u8],
    width: u32,
    height: u32,
    /// Row stride in bytes, rounded up to a whole byte. Panels whose width is not a multiple of
    /// 8 (such as the 122 px GDEM0213B74 and ZJY122250) address RAM in whole bytes, so a row
    /// occupies `width.div_ceil(8)` bytes and the trailing bits are off-panel padding.
    stride: usize,
    y_offset: u32,
    rotation: DisplayRotation,
}

impl<'a> PageBuffer<'a> {
    /// Creates a new `PageBuffer` wrapping a mutable slice.
    /// `buffer` must be at least `width.div_ceil(8) * height` bytes long.
    pub fn new(buffer: &'a mut [u8], width: u32, height: u32, y_offset: u32) -> Self {
        Self {
            buffer,
            width,
            height,
            stride: width.div_ceil(8) as usize,
            y_offset,
            rotation: DisplayRotation::Rotate0,
        }
    }

    /// Returns the row stride in bytes (`width` rounded up to a whole byte).
    pub fn stride(&self) -> usize {
        self.stride
    }

    /// Sets the rotation of the display buffer.
    pub fn set_rotation(&mut self, rotation: DisplayRotation) {
        self.rotation = rotation;
    }

    /// Returns current display rotation.
    pub fn rotation(&self) -> DisplayRotation {
        self.rotation
    }

    /// Clears page buffer with raw byte value (0xFF for White, 0x00 for Black).
    pub fn clear_byte(&mut self, val: u8) {
        self.buffer.fill(val);
    }

    /// Access inner slice raw byte data.
    pub fn as_slice(&self) -> &[u8] {
        self.buffer
    }

    /// Access inner slice mutable raw byte data.
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        self.buffer
    }

    /// Returns target display width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Returns current page slice height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Returns global Y pixel offset for current page.
    pub fn y_offset(&self) -> u32 {
        self.y_offset
    }

    /// Sets a pixel bit directly in the 1-bit per pixel buffer.
    ///
    /// Coordinate (x, y) is in absolute display space.
    pub fn set_pixel(&mut self, x: u32, y: u32, black: bool) {
        let (mapped_x, mapped_y) = match self.rotation {
            DisplayRotation::Rotate0 => (x, y),
            DisplayRotation::Rotate90 => (self.width.saturating_sub(1).saturating_sub(y), x),
            DisplayRotation::Rotate180 => (
                self.width.saturating_sub(1).saturating_sub(x),
                self.height.saturating_sub(1).saturating_sub(y),
            ),
            DisplayRotation::Rotate270 => (y, self.height.saturating_sub(1).saturating_sub(x)),
        };

        if mapped_x >= self.width
            || mapped_y < self.y_offset
            || mapped_y >= self.y_offset + self.height
        {
            return;
        }

        let local_y = mapped_y - self.y_offset;
        let index = local_y as usize * self.stride + (mapped_x / 8) as usize;
        let bit = 7 - (mapped_x % 8);

        if index < self.buffer.len() {
            if black {
                self.buffer[index] &= !(1 << bit);
            } else {
                self.buffer[index] |= 1 << bit;
            }
        }
    }
}

#[cfg(feature = "graphics")]
#[cfg_attr(docsrs, doc(cfg(feature = "graphics")))]
impl Dimensions for PageBuffer<'_> {
    fn bounding_box(&self) -> Rectangle {
        Rectangle::new(
            Point::new(0, self.y_offset as i32),
            Size::new(self.width, self.height),
        )
    }
}

#[cfg(feature = "graphics")]
#[cfg_attr(docsrs, doc(cfg(feature = "graphics")))]
impl DrawTarget for PageBuffer<'_> {
    type Color = BinaryColor;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, color) in pixels {
            if point.x >= 0 && point.y >= 0 {
                let x = point.x as u32;
                let y = point.y as u32;
                let black = match color {
                    BinaryColor::On => true,
                    BinaryColor::Off => false,
                };
                self.set_pixel(x, y, black);
            }
        }
        Ok(())
    }
}

/// The three-state palette a Tri-Color panel's two RAM planes render together: Black/White plus
/// one accent ink, wired to whichever physical color the panel's second plane carries (red or
/// yellow — see [`ColorChannel::RedYellow`](crate::traits::ColorChannel::RedYellow)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum TriColor {
    /// White — no ink in either plane.
    #[default]
    White,
    /// Black ink, written to the Black/White plane.
    Black,
    /// Accent ink (red or yellow, depending on the panel), written to the second plane.
    Accent,
}

#[cfg(feature = "graphics")]
#[cfg_attr(docsrs, doc(cfg(feature = "graphics")))]
impl PixelColor for TriColor {
    type Raw = ();
}

/// Which raw RAM bit means "ink" on each of a Tri-Color panel's two planes.
///
/// Panels genuinely disagree here, which is why this is a required constructor argument rather
/// than a hardcoded assumption — the single most common porting mistake on these panels (see the
/// `epdsi` hardware examples' "ink polarity" notes) is assuming one panel's convention applies to
/// another's.
///
/// - **SSD1680 / SSD1681** (`GDEY0266Z90`, `GDEM0154Z90`): the Black/White plane is normal — a
///   *cleared* bit is black — but the accent plane is inverted: a **set** bit is red/yellow.
///   Use [`Self::SSD168X`].
/// - **UC8253** (`SE0352N14TNGA0`): *both* planes are inverted — a set bit is ink on either one.
///   Use [`Self::UC8253`].
///
/// Getting this backwards does not error; it silently paints the background in ink and the
/// intended content in background, on hardware, which is why it is worth pinning as a named
/// constant per controller rather than four bare booleans scattered through call sites.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanePolarity {
    /// `true` if a *set* bit (rather than a cleared one) means black ink on the Black/White plane.
    pub bw_ink_is_set_bit: bool,
    /// `true` if a *set* bit (rather than a cleared one) means accent ink on the second plane.
    pub accent_ink_is_set_bit: bool,
}

impl PlanePolarity {
    /// The SSD1680/SSD1681 Tri-Color convention: Black/White plane normal, accent plane inverted.
    /// Verified on hardware against `GDEY0266Z90` and `GDEM0154Z90`.
    pub const SSD168X: Self = Self {
        bw_ink_is_set_bit: false,
        accent_ink_is_set_bit: true,
    };

    /// The UC8253 convention: both planes inverted. Verified on hardware against `SE0352N14TNGA0`.
    pub const UC8253: Self = Self {
        bw_ink_is_set_bit: true,
        accent_ink_is_set_bit: true,
    };

    /// The background (non-ink) fill byte for the Black/White plane under this polarity —
    /// `0xFF` if ink is the cleared bit, `0x00` if ink is the set bit.
    pub const fn bw_background_byte(&self) -> u8 {
        if self.bw_ink_is_set_bit {
            0x00
        } else {
            0xFF
        }
    }

    /// The background (non-ink) fill byte for the accent plane under this polarity.
    pub const fn accent_background_byte(&self) -> u8 {
        if self.accent_ink_is_set_bit {
            0x00
        } else {
            0xFF
        }
    }
}

/// A pair of [`PageBuffer`]s addressing a Tri-Color panel's Black/White and accent (red/yellow)
/// RAM planes together as one `DrawTarget<Color = TriColor>`. One `embedded-graphics` draw call
/// routes each pixel to the correct plane, instead of needing two separate [`render_paged`]
/// passes with a `BinaryColor` closure apiece.
///
/// [`render_paged`]: crate::graphics::paged::render_paged
pub struct PageBufferPair<'a> {
    bw: PageBuffer<'a>,
    accent: PageBuffer<'a>,
    polarity: PlanePolarity,
}

impl<'a> PageBufferPair<'a> {
    /// Creates a new `PageBufferPair` wrapping the Black/White and accent plane buffers for one
    /// page. Both buffers must be at least `width.div_ceil(8) * height` bytes long.
    ///
    /// `polarity` must match the panel's actual RAM plane behavior — see [`PlanePolarity`]'s
    /// docs for the two conventions `epdsi` ships panels for.
    pub fn new(
        bw_buffer: &'a mut [u8],
        accent_buffer: &'a mut [u8],
        width: u32,
        height: u32,
        y_offset: u32,
        polarity: PlanePolarity,
    ) -> Self {
        Self {
            bw: PageBuffer::new(bw_buffer, width, height, y_offset),
            accent: PageBuffer::new(accent_buffer, width, height, y_offset),
            polarity,
        }
    }

    /// Resets both planes to their background fill, per this pair's `polarity` — the
    /// `PageBufferPair` equivalent of [`PageBuffer::clear_byte`], with no fill byte to get
    /// wrong since each plane's is derived from `polarity` rather than passed in.
    pub fn clear(&mut self) {
        self.bw.clear_byte(self.polarity.bw_background_byte());
        self.accent
            .clear_byte(self.polarity.accent_background_byte());
    }

    /// Sets the rotation on both planes together.
    pub fn set_rotation(&mut self, rotation: DisplayRotation) {
        self.bw.set_rotation(rotation);
        self.accent.set_rotation(rotation);
    }

    /// Returns the current rotation.
    pub fn rotation(&self) -> DisplayRotation {
        self.bw.rotation()
    }

    /// Access the Black/White plane buffer.
    pub fn bw(&self) -> &PageBuffer<'a> {
        &self.bw
    }

    /// Access the accent (red/yellow) plane buffer.
    pub fn accent(&self) -> &PageBuffer<'a> {
        &self.accent
    }

    /// Sets one pixel to `color`, clearing the plane `color` does not use so a pixel redrawn
    /// with a different color does not leave a stale bit behind on the other plane.
    ///
    /// Coordinate (x, y) is in absolute display space, same as [`PageBuffer::set_pixel`]. The
    /// raw bit written on each plane is derived from `color` together with the `polarity` this
    /// pair was constructed with — [`PageBuffer::set_pixel`]'s own `black` argument means
    /// "clear the bit," so it is only equal to "this plane's ink" when that plane's ink is *not*
    /// the set bit; the `!=` below is exactly that XOR.
    pub fn set_pixel(&mut self, x: u32, y: u32, color: TriColor) {
        let (bw_ink, accent_ink) = match color {
            TriColor::White => (false, false),
            TriColor::Black => (true, false),
            TriColor::Accent => (false, true),
        };
        self.bw
            .set_pixel(x, y, bw_ink != self.polarity.bw_ink_is_set_bit);
        self.accent
            .set_pixel(x, y, accent_ink != self.polarity.accent_ink_is_set_bit);
    }
}

#[cfg(feature = "graphics")]
#[cfg_attr(docsrs, doc(cfg(feature = "graphics")))]
impl Dimensions for PageBufferPair<'_> {
    fn bounding_box(&self) -> Rectangle {
        self.bw.bounding_box()
    }
}

#[cfg(feature = "graphics")]
#[cfg_attr(docsrs, doc(cfg(feature = "graphics")))]
impl DrawTarget for PageBufferPair<'_> {
    type Color = TriColor;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, color) in pixels {
            if point.x >= 0 && point.y >= 0 {
                self.set_pixel(point.x as u32, point.y as u32, color);
            }
        }
        Ok(())
    }
}

/// The four-level grayscale palette an SSD168x panel's two RAM planes render together when
/// configured for Adafruit_EPD-style Gray4 mode (see
/// [`Gray4Registers`](crate::traits::Gray4Registers)/[`EpdPanel::GRAY4`](crate::traits::EpdPanel::GRAY4)).
///
/// Named and ordered after Adafruit_EPD's own `layer_colors` (`Adafruit_EPD.cpp`):
/// `WHITE=0b00, LIGHT=0b01, DARK=0b10, BLACK=0b11`, where the low bit is the Black/White plane and
/// the high bit is the Red/Yellow plane, reused here as two independent grayscale bit-planes
/// rather than two colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Gray4Color {
    /// White — both planes clear (`0b00`).
    #[default]
    White,
    /// Light gray — Black/White plane set, Red/Yellow plane clear (`0b01`).
    Light,
    /// Dark gray — Black/White plane clear, Red/Yellow plane set (`0b10`).
    Dark,
    /// Black — both planes set (`0b11`).
    Black,
}

impl Gray4Color {
    /// Splits this color into its (Black/White plane bit, Red/Yellow plane bit) code, matching
    /// Adafruit_EPD's `layer_colors` bit layout.
    const fn plane_bits(self) -> (bool, bool) {
        match self {
            Gray4Color::White => (false, false),
            Gray4Color::Light => (true, false),
            Gray4Color::Dark => (false, true),
            Gray4Color::Black => (true, true),
        }
    }
}

#[cfg(feature = "graphics")]
#[cfg_attr(docsrs, doc(cfg(feature = "graphics")))]
impl PixelColor for Gray4Color {
    type Raw = ();
}

/// Which raw RAM bit means "set" on each of a Gray4 panel's two planes, same role as
/// [`PlanePolarity`] plays for [`TriColor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gray4Polarity {
    /// `true` if a *set* bit (rather than a cleared one) means the Black/White plane's code bit
    /// is 1.
    pub plane_a_ink_is_set_bit: bool,
    /// `true` if a *set* bit (rather than a cleared one) means the Red/Yellow plane's code bit
    /// is 1.
    pub plane_b_ink_is_set_bit: bool,
}

impl Gray4Polarity {
    /// Adafruit's SSD1680 Gray4 convention: neither plane inverted, so the raw RAM bit equals
    /// the code bit directly (`WHITE=00, LIGHT=01, DARK=10, BLACK=11`).
    pub const ADAFRUIT_SSD1680: Self = Self {
        plane_a_ink_is_set_bit: true,
        plane_b_ink_is_set_bit: true,
    };

    /// Adafruit's SSD1677 Gray4 convention (`GDEQ0426T82`): **both** planes inverted, unlike
    /// [`Self::ADAFRUIT_SSD1680`]. Derived directly from `ThinkInk_426_Grayscale4_GDEQ.h`'s
    /// `setBlackBuffer(0, true)` / `setColorBuffer(1, true)` (both planes marked inverted) and its
    /// `layer_colors` table — `WHITE=0b00, BLACK=0b11, LIGHT=0b10, DARK=0b01`, note `LIGHT` and
    /// `DARK` land on *swapped* bit patterns relative to [`Self::ADAFRUIT_SSD1680`]'s numbering,
    /// which this crate's fixed [`Gray4Color`] plane-bit ordering already accounts for once both
    /// planes are inverted.
    pub const ADAFRUIT_SSD1677: Self = Self {
        plane_a_ink_is_set_bit: false,
        plane_b_ink_is_set_bit: false,
    };

    /// Good Display's and Waveshare's SSD1677 OTP 4-gray convention (`GDEM0397T81P`): neither
    /// plane inverted. Black sets both RAM bits, white clears both, [`Gray4Color::Light`] sets only
    /// the `0x24` bit and [`Gray4Color::Dark`] only the `0x26` bit. Derived from
    /// `EPD_WhiteScreen_ALL_4G` in the Good Display demo, whose source codes are black `00`,
    /// dark `01`, light `10`, white `11`, and which writes the complement of "code is `11` or
    /// `01`" to `0x24` and of "code is `11` or `10`" to `0x26`. Waveshare's
    /// `EPD_3IN97_Display_4Gray` writes the same bits. Use it with
    /// [`Ssd1677RefreshMode::Gray4Otp`](crate::controllers::Ssd1677RefreshMode::Gray4Otp). Benched
    /// on a `GDEM0397T81P` on 6 Dec 2026: black, dark, light, white render in that order.
    pub const GOOD_DISPLAY_SSD1677: Self = Self {
        plane_a_ink_is_set_bit: true,
        plane_b_ink_is_set_bit: true,
    };

    /// The background (`Gray4Color::White`) fill byte for the Black/White plane under this
    /// polarity.
    pub const fn plane_a_background_byte(&self) -> u8 {
        if self.plane_a_ink_is_set_bit {
            0x00
        } else {
            0xFF
        }
    }

    /// The background (`Gray4Color::White`) fill byte for the Red/Yellow plane under this
    /// polarity.
    pub const fn plane_b_background_byte(&self) -> u8 {
        if self.plane_b_ink_is_set_bit {
            0x00
        } else {
            0xFF
        }
    }
}

/// A pair of [`PageBuffer`]s addressing an SSD168x panel's Black/White and Red/Yellow RAM planes
/// together as one `DrawTarget<Color = Gray4Color>`, for panels configured with Adafruit_EPD-style
/// Gray4 mode. Structurally identical to [`PageBufferPair`], but with four colors mapped onto the
/// two planes as a genuine 2-bit code rather than three colors with one "unused" combination.
pub struct GrayBufferPair<'a> {
    plane_a: PageBuffer<'a>,
    plane_b: PageBuffer<'a>,
    polarity: Gray4Polarity,
}

impl<'a> GrayBufferPair<'a> {
    /// Creates a new `GrayBufferPair` wrapping the Black/White and Red/Yellow plane buffers for
    /// one page. Both buffers must be at least `width.div_ceil(8) * height` bytes long.
    pub fn new(
        plane_a_buffer: &'a mut [u8],
        plane_b_buffer: &'a mut [u8],
        width: u32,
        height: u32,
        y_offset: u32,
        polarity: Gray4Polarity,
    ) -> Self {
        Self {
            plane_a: PageBuffer::new(plane_a_buffer, width, height, y_offset),
            plane_b: PageBuffer::new(plane_b_buffer, width, height, y_offset),
            polarity,
        }
    }

    /// Resets both planes to `Gray4Color::White`, per this pair's `polarity`.
    pub fn clear(&mut self) {
        self.plane_a
            .clear_byte(self.polarity.plane_a_background_byte());
        self.plane_b
            .clear_byte(self.polarity.plane_b_background_byte());
    }

    /// Sets the rotation on both planes together.
    pub fn set_rotation(&mut self, rotation: DisplayRotation) {
        self.plane_a.set_rotation(rotation);
        self.plane_b.set_rotation(rotation);
    }

    /// Returns the current rotation.
    pub fn rotation(&self) -> DisplayRotation {
        self.plane_a.rotation()
    }

    /// Access the Black/White plane buffer.
    pub fn plane_a(&self) -> &PageBuffer<'a> {
        &self.plane_a
    }

    /// Access the Red/Yellow plane buffer.
    pub fn plane_b(&self) -> &PageBuffer<'a> {
        &self.plane_b
    }

    /// Sets one pixel to `color`, writing both planes' code bits together so a pixel redrawn
    /// with a different color does not leave a stale bit behind on either plane.
    ///
    /// Coordinate (x, y) is in absolute display space, same as [`PageBuffer::set_pixel`]. See
    /// [`PageBufferPair::set_pixel`]'s doc for why the `!=` below is the right polarity XOR.
    pub fn set_pixel(&mut self, x: u32, y: u32, color: Gray4Color) {
        let (plane_a_bit, plane_b_bit) = color.plane_bits();
        self.plane_a
            .set_pixel(x, y, plane_a_bit != self.polarity.plane_a_ink_is_set_bit);
        self.plane_b
            .set_pixel(x, y, plane_b_bit != self.polarity.plane_b_ink_is_set_bit);
    }
}

#[cfg(feature = "graphics")]
#[cfg_attr(docsrs, doc(cfg(feature = "graphics")))]
impl Dimensions for GrayBufferPair<'_> {
    fn bounding_box(&self) -> Rectangle {
        self.plane_a.bounding_box()
    }
}

#[cfg(feature = "graphics")]
#[cfg_attr(docsrs, doc(cfg(feature = "graphics")))]
impl DrawTarget for GrayBufferPair<'_> {
    type Color = Gray4Color;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, color) in pixels {
            if point.x >= 0 && point.y >= 0 {
                self.set_pixel(point.x as u32, point.y as u32, color);
            }
        }
        Ok(())
    }
}
