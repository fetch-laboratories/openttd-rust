/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing sprites, and the remap of their colours.

use super::get_character_width;
use super::screen::{cur_dpi, gui_zoom};
use crate::bitmath_func::{gb, has_bit};
use crate::blitter::{BlitterMode, BlitterParams, current_blitter};
use crate::fontcache::get_height;
use crate::fontcache::truetypefontcache::{get_glyph, map_char_to_glyph};
use crate::game_state::GameState;
use crate::geometry_type::{Dimension, Point, Rect, centre_bounds};
use crate::gfx_type::{
    DrawPixelInfo, FontSize, PaletteID, PixelColour, SpriteID, SpriteType, StringAlignment,
    SubSprite, TextColour,
};
use crate::language::current_text_dir;
use crate::newgrf_debug::{pick_sprite, picks_sprites};
use crate::services_assert::{native_assert, not_reached};
use crate::spritecache::{get_non_sprite, get_sprite};
use crate::spritecache_type::Sprite;
use crate::sprites::{
    PAL_NONE, PALETTE_ALL_BLACK, PALETTE_CRASH, PALETTE_MODIFIER_TRANSPARENT,
    PALETTE_TEXT_RECOLOUR, PALETTE_TO_TRANSPARENT, PALETTE_WIDTH, SPR_CURSOR_MOUSE, SPRITE_WIDTH,
};
use crate::table::string_colours::STRING_COLOURMAP;
use crate::zoom_func::{scale_by_zoom, un_scale_by_zoom, un_scale_by_zoom_lower};
use crate::zoom_type::{ZOOM_BASE, ZoomLevel};
use openttd_core::strings_type::TextDirection;

/// `_colour_remap_ptr`: the remap of the last sprite that had one. Every sprite passes it to the
/// blitter, which reads it only in the modes that remap.
static COLOUR_REMAP: GameState<*mut u8> = GameState::new(std::ptr::null_mut());

/// `_string_colourremap`: recoloursprite for stringdrawing. The grf loader ensures that
/// `SpriteType::Font` sprites only use colours 0 to 2.
static STRING_COLOURREMAP: GameState<[u8; 3]> = GameState::new([0; 3]);

/// Set `_colour_remap_ptr`.
#[expect(unsafe_code, reason = "a store to the module's static")]
fn set_colour_remap_ptr(remap: *mut u8) {
    // SAFETY: The contract of `gfx_func`; one store.
    unsafe { COLOUR_REMAP.get().write(remap) };
}

/// `SetColourRemap`: set the colour remap to be for the given colour.
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    reason = "stores to the module's static; the original cuts a palette colour to `uint8_t`"
)]
pub(super) fn set_colour_remap(colour: TextColour) {
    if colour == TextColour::TC_INVALID {
        return;
    }

    // Black strings have no shading ever; the shading is black, so it
    // would be invisible at best, but it actually makes it illegible.
    let no_shade = colour.has_flag(TextColour::TC_NO_SHADE) || colour == TextColour::TC_BLACK;
    let raw_colour = colour.has_flag(TextColour::TC_IS_PALETTE_COLOUR);
    let colour = colour.without_flags().to_underlying();

    let remap = STRING_COLOURREMAP.get().cast::<u8>();
    // SAFETY: The contract of `gfx_func`; two stores within the array.
    unsafe {
        remap.add(1).write(if raw_colour {
            colour as u8
        } else {
            STRING_COLOURMAP[usize::from(colour)].p
        });
        remap.add(2).write(u8::from(!no_shade));
    }
    set_colour_remap_ptr(remap);
}

/// `_string_colourremap[1]`: the colour that [`set_colour_remap`] set last.
#[expect(unsafe_code, reason = "a load of the module's static")]
pub(super) fn string_colour() -> PixelColour {
    // SAFETY: The contract of `gfx_func`; one load within the array.
    let p = unsafe { (*STRING_COLOURREMAP.get())[1] };
    PixelColour { p }
}

/// Set the remap to a recolour sprite, whose colours follow its first byte.
fn set_recolour_sprite(pal: PaletteID) {
    set_colour_remap_ptr(
        get_non_sprite(pal, SpriteType::Recolour)
            .wrapping_add(1)
            .cast_mut(),
    );
}

/// `DrawCharCentered`: draw single character horizontally centered around (x,y). `c` is the
/// character (glyph) to draw and `r` the rectangle to draw it within.
pub(crate) fn draw_char_centered(c: u32, r: Rect, colour: TextColour) {
    set_colour_remap(colour);
    let glyph = map_char_to_glyph(FontSize::FS_NORMAL, c, true);
    draw_glyph(
        get_glyph(FontSize::FS_NORMAL, glyph),
        centre_bounds(
            r.left,
            r.right,
            get_character_width(FontSize::FS_NORMAL, c).into(),
        ),
        centre_bounds(r.top, r.bottom, get_height(FontSize::FS_NORMAL)),
        &cur_dpi(),
    );
}

/// `GfxMainBlitter` of the sprite of a glyph to `dpi`, in the colours that [`set_colour_remap`]
/// set.
pub(super) fn draw_glyph(sprite: *const Sprite, x: i32, y: i32, dpi: &DrawPixelInfo) {
    let image = Image {
        sprite,
        sprite_id: SPR_CURSOR_MOUSE,
        x,
        y,
        mode: BlitterMode::ColourRemap,
        sub: None,
    };
    gfx_blitter::<1, true>(&image, ZoomLevel::Min, dpi);
}

/// `GetSpriteSize`: get the size of a sprite at a zoom level, in pixels, and the sprite position
/// offset.
///
/// Note: The size assumes (0, 0) as top-left coordinate and ignores any part of the sprite drawn
/// at the left or above that position.
#[expect(unsafe_code, reason = "reads the header of a loaded sprite")]
#[must_use]
pub fn get_sprite_size(sprid: SpriteID, zoom: ZoomLevel) -> (Dimension, Point) {
    // SAFETY: The sprite cache returned the sprite just now, and the borrow makes no call to it.
    let sprite = unsafe { &*get_sprite(sprid, SpriteType::Normal) };
    let (x_offs, y_offs) = (i32::from(sprite.x_offs), i32::from(sprite.y_offs));

    let extent = |offs: i32, size: u16| {
        un_scale_by_zoom(offs + i32::from(size), zoom)
            .max(0)
            .cast_unsigned()
    };
    (
        Dimension {
            width: extent(x_offs, sprite.width),
            height: extent(y_offs, sprite.height),
        },
        Point {
            x: un_scale_by_zoom(x_offs, zoom),
            y: un_scale_by_zoom(y_offs, zoom),
        },
    )
}

/// `GetBlitterMode`: helper function to get the blitter mode for different types of palettes.
const fn get_blitter_mode(pal: PaletteID) -> BlitterMode {
    match pal {
        PAL_NONE => BlitterMode::Normal,
        PALETTE_CRASH => BlitterMode::CrashRemap,
        PALETTE_ALL_BLACK => BlitterMode::BlackRemap,
        _ => BlitterMode::ColourRemap,
    }
}

/// Set the remap that an image and its palette ask for, and return the mode to draw it in.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's cast of the palette's number to `TextColour`"
)]
fn set_image_remap(img: SpriteID, pal: PaletteID) -> BlitterMode {
    let number = gb(pal, 0, PALETTE_WIDTH);
    if has_bit(img, PALETTE_MODIFIER_TRANSPARENT) {
        set_recolour_sprite(number);
        if number == PALETTE_TO_TRANSPARENT {
            BlitterMode::Transparent
        } else {
            BlitterMode::TransparentRemap
        }
    } else if pal != PAL_NONE {
        if has_bit(pal, PALETTE_TEXT_RECOLOUR) {
            set_colour_remap(TextColour::from_underlying(number as u16));
        } else {
            set_recolour_sprite(number);
        }
        get_blitter_mode(pal)
    } else {
        BlitterMode::Normal
    }
}

/// The image of a sprite in the given palette, whose remap it sets first.
fn image(img: SpriteID, pal: PaletteID, x: i32, y: i32, sub: Option<SubSprite>) -> Image {
    let sprite_id = gb(img, 0, SPRITE_WIDTH);
    let mode = set_image_remap(img, pal);
    Image {
        sprite: get_sprite(sprite_id, SpriteType::Normal).cast_const(),
        sprite_id,
        x,
        y,
        mode,
        sub,
    }
}

/// `DrawSpriteViewport`: draw a sprite in a viewport. `x` and `y` are the left and top coordinate
/// of image in viewport, scaled by zoom. If `sub` is available, draw only specified part of the
/// sprite.
pub(crate) fn draw_sprite_viewport(
    img: SpriteID,
    pal: PaletteID,
    x: i32,
    y: i32,
    sub: Option<SubSprite>,
) {
    let image = image(img, pal, x, y, sub);
    let dpi = cur_dpi();
    gfx_blitter::<ZOOM_BASE, false>(&image, dpi.zoom, &dpi);
}

/// `DrawSprite`: draw a sprite, not in a viewport. `x` and `y` are the left and top coordinate of
/// image in pixels. If `sub` is available, draw only specified part of the sprite. `zoom` is the
/// zoom level of sprite.
pub(crate) fn draw_sprite(
    img: SpriteID,
    pal: PaletteID,
    x: i32,
    y: i32,
    sub: Option<SubSprite>,
    zoom: ZoomLevel,
) {
    gfx_blitter::<1, true>(&image(img, pal, x, y, sub), zoom, &cur_dpi());
}

/// `GetAlignedPosition`: calculate x and y coordinates for an aligned object of dimension `d` within
/// a window. `r` is the rectangle of the widget to be drawn in.
pub(crate) fn get_aligned_position(r: Rect, d: Dimension, mut align: StringAlignment) -> Point {
    // In case we have a RTL language we swap the alignment.
    if !align.has_flag(StringAlignment::SA_FORCE)
        && current_text_dir() == TextDirection::TD_RTL
        && align.horizontal() != StringAlignment::SA_HOR_CENTER
    {
        align = align.toggled(StringAlignment::SA_RIGHT);
    }
    let (width, height) = (d.width.cast_signed(), d.height.cast_signed());
    Point {
        x: match align.horizontal() {
            StringAlignment::SA_LEFT => r.left,
            StringAlignment::SA_HOR_CENTER => centre_bounds(r.left, r.right, width),
            StringAlignment::SA_RIGHT => r.right.wrapping_add(1).wrapping_sub(width),
            _ => not_reached(),
        },
        y: match align.vertical() {
            StringAlignment::SA_TOP => r.top,
            StringAlignment::SA_VERT_CENTER => centre_bounds(r.top, r.bottom, height),
            StringAlignment::SA_BOTTOM => r.bottom.wrapping_add(1).wrapping_sub(height),
            _ => not_reached(),
        },
    }
}

/// The size of a sprite at the zoom level of the interface without its offset, and that offset.
pub(crate) fn get_sprite_size_without_offset(img: SpriteID) -> (Dimension, Point) {
    let (d, offset) = get_sprite_size(img, gui_zoom());
    let size = Dimension {
        width: d.width.wrapping_sub(offset.x.cast_unsigned()),
        height: d.height.wrapping_sub(offset.y.cast_unsigned()),
    };
    (size, offset)
}

/// `DrawSpriteIgnorePadding`: draw a sprite aligned in a rectangle, without the empty space of its
/// offset.
pub(crate) fn draw_sprite_ignore_padding(
    img: SpriteID,
    pal: PaletteID,
    r: Rect,
    align: StringAlignment,
) {
    let (d, offset) = get_sprite_size_without_offset(img);
    let Point { x, y } = get_aligned_position(r, d, align);
    draw_sprite(
        img,
        pal,
        x.wrapping_sub(offset.x),
        y.wrapping_sub(offset.y),
        None,
        gui_zoom(),
    );
}

/// A sprite, and how and where to draw it.
struct Image {
    /// The sprite to draw.
    sprite: *const Sprite,
    /// Its number, or `SPR_CURSOR_MOUSE` for a glyph.
    sprite_id: SpriteID,
    /// The X location to draw.
    x: i32,
    /// The Y location to draw.
    y: i32,
    /// The settings for the blitter to pass.
    mode: BlitterMode,
    /// Whether to only draw a sub set of the sprite.
    sub: Option<SubSprite>,
}

/// `GfxBlitter`: the code for setting up the blitter mode and sprite information before finally
/// drawing the sprite to `dpi`, at the zoom level `zoom`.
///
/// `ZOOM_BASE` is the factor required to get the sub sprite information into the right size, and
/// `SCALED_XY` whether the X and Y are scaled or unscaled.
#[expect(
    unsafe_code,
    reason = "reads the header of a loaded sprite and the module's static"
)]
#[inline]
fn gfx_blitter<const ZOOM_BASE: i32, const SCALED_XY: bool>(
    image: &Image,
    zoom: ZoomLevel,
    dpi: &DrawPixelInfo,
) {
    let mut x = image.x;
    let mut y = image.y;
    if SCALED_XY {
        // Scale it
        x = scale_by_zoom(x, zoom);
        y = scale_by_zoom(y, zoom);
    }

    // SAFETY: The caller got the sprite from its cache just now, and nothing here loads another.
    let (width, height, x_offs, y_offs) = unsafe {
        let sprite = &*image.sprite;
        (
            i32::from(sprite.width),
            i32::from(sprite.height),
            i32::from(sprite.x_offs),
            i32::from(sprite.y_offs),
        )
    };
    // Move to the correct offset
    x = x.wrapping_add(x_offs);
    y = y.wrapping_add(y_offs);

    let mut bp = BlitterParams {
        // Copy the main data directly from the sprite
        sprite: Sprite::data(image.sprite.cast_mut()).cast_const().cast(),
        // SAFETY: The contract of `gfx_func`; one load.
        remap: unsafe { COLOUR_REMAP.get().read() },
        skip_left: 0,
        skip_top: 0,
        width: 0,
        height: 0,
        sprite_width: width,
        sprite_height: height,
        left: 0,
        top: 0,
        dst: dpi.dst_ptr,
        pitch: dpi.pitch,
    };

    if let Some(sub) = image.sub {
        // Amount of pixels to clip from the source sprite
        let before = |edge: i32, offs: i32| edge.wrapping_mul(ZOOM_BASE).wrapping_sub(offs).max(0);
        let after = |edge: i32, offs: i32, size: i32| {
            let end = edge.wrapping_add(1).wrapping_mul(ZOOM_BASE);
            size.wrapping_sub(end.wrapping_sub(offs)).max(0)
        };
        let clip_left = before(sub.left, x_offs);
        let clip_top = before(sub.top, y_offs);
        let clip_right = after(sub.right, x_offs, width);
        let clip_bottom = after(sub.bottom, y_offs, height);

        if clip_left.wrapping_add(clip_right) >= width {
            return;
        }
        if clip_top.wrapping_add(clip_bottom) >= height {
            return;
        }

        bp.skip_left = un_scale_by_zoom_lower(clip_left, zoom);
        bp.skip_top = un_scale_by_zoom_lower(clip_top, zoom);
        bp.width = un_scale_by_zoom(width - clip_left - clip_right, zoom);
        bp.height = un_scale_by_zoom(height - clip_top - clip_bottom, zoom);

        x = x.wrapping_add(scale_by_zoom(bp.skip_left, zoom));
        y = y.wrapping_add(scale_by_zoom(bp.skip_top, zoom));
    } else {
        // No clipping.
        bp.width = un_scale_by_zoom(width, zoom);
        bp.height = un_scale_by_zoom(height, zoom);
    }

    native_assert!(width > 0);
    native_assert!(height > 0);

    if bp.width <= 0 || bp.height <= 0 {
        return;
    }

    let vertical = Clip::<SCALED_XY> {
        start: y,
        size: bp.height,
        area_start: dpi.top,
        area_size: dpi.height,
    };
    let Some((top, skip_top, new_height)) = vertical.clip(zoom) else {
        return;
    };
    bp.top = top;
    bp.skip_top = bp.skip_top.wrapping_add(skip_top);
    bp.height = new_height;

    let horizontal = Clip::<SCALED_XY> {
        start: x,
        size: bp.width,
        area_start: dpi.left,
        area_size: dpi.width,
    };
    let Some((left, skip_left, new_width)) = horizontal.clip(zoom) else {
        return;
    };
    bp.left = left;
    bp.skip_left = bp.skip_left.wrapping_add(skip_left);
    bp.width = new_width;

    native_assert!(bp.skip_left.wrapping_add(bp.width) <= un_scale_by_zoom(width, zoom));
    native_assert!(bp.skip_top.wrapping_add(bp.height) <= un_scale_by_zoom(height, zoom));

    // We do not want to catch the mouse. However we also use that spritenumber for unknown (text)
    // sprites.
    if picks_sprites() && image.sprite_id != SPR_CURSOR_MOUSE {
        pick_sprite(image.sprite_id, &bp);
    }

    current_blitter().draw(&bp, image.mode, zoom);
}

/// One axis of a sprite and of the area it is drawn to.
struct Clip<const SCALED_XY: bool> {
    /// Where the sprite starts, scaled by zoom.
    start: i32,
    /// The pixels of the sprite that are to be drawn.
    size: i32,
    /// Where the area starts.
    area_start: i32,
    /// The size of the area.
    area_size: i32,
}

impl<const SCALED_XY: bool> Clip<SCALED_XY> {
    /// The first pixel of the area to draw to, the pixels of the sprite to skip and those to draw,
    /// or `None` when no pixel is in the area.
    #[inline]
    fn clip(&self, zoom: ZoomLevel) -> Option<(i32, i32, i32)> {
        let mut size = self.size;
        let mut start = self.start.wrapping_sub(if SCALED_XY {
            scale_by_zoom(self.area_start, zoom)
        } else {
            self.area_start
        });
        let start_unscaled = un_scale_by_zoom(start, zoom);
        let (mut first, mut skip) = (0, 0);
        // Check for top or left overflow
        if start < 0 {
            size = size.wrapping_add(start_unscaled);
            if size <= 0 {
                return None;
            }
            skip = start_unscaled.wrapping_neg();
            start = 0;
        } else {
            first = start_unscaled;
        }

        // Check for bottom or right overflow
        let end = start.wrapping_add(if SCALED_XY {
            scale_by_zoom(size.wrapping_sub(self.area_size), zoom)
        } else {
            scale_by_zoom(size, zoom).wrapping_sub(self.area_size)
        });
        if end > 0 {
            size = size.wrapping_sub(un_scale_by_zoom(end, zoom));
            if size <= 0 {
                return None;
            }
        }
        Some((first, skip, size))
    }
}

/// `DrawCharCentered`.
///
/// # Safety
/// `r` is live for the call.
#[expect(unsafe_code, reason = "a C ABI export that reads its record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_char_centered(
    c: u32,
    r: *const Rect,
    colour: TextColour,
) {
    // SAFETY: This function's contract.
    draw_char_centered(c, unsafe { r.read() }, colour);
}

/// `DrawSprite`.
///
/// # Safety
/// `sub` is null or live for the call.
#[expect(unsafe_code, reason = "a C ABI export that reads its record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_sprite(
    img: SpriteID,
    pal: PaletteID,
    x: i32,
    y: i32,
    sub: *const SubSprite,
    zoom: ZoomLevel,
) {
    // SAFETY: This function's contract.
    draw_sprite(img, pal, x, y, unsafe { sub.as_ref() }.copied(), zoom);
}

/// `DrawSpriteIgnorePadding`.
///
/// # Safety
/// `r` is live for the call.
#[expect(unsafe_code, reason = "a C ABI export that reads its record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_sprite_ignore_padding(
    img: SpriteID,
    pal: PaletteID,
    r: *const Rect,
    align: StringAlignment,
) {
    // SAFETY: This function's contract.
    draw_sprite_ignore_padding(img, pal, unsafe { r.read() }, align);
}

/// `DrawSpriteViewport`.
///
/// # Safety
/// `sub` is null or live for the call.
#[expect(unsafe_code, reason = "a C ABI export that reads its record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_sprite_viewport(
    img: SpriteID,
    pal: PaletteID,
    x: i32,
    y: i32,
    sub: *const SubSprite,
) {
    // SAFETY: This function's contract.
    draw_sprite_viewport(img, pal, x, y, unsafe { sub.as_ref() }.copied());
}

/// `GetSpriteSize`, whose offset goes to `offset` unless that is null.
///
/// # Safety
/// `size` is writable, and `offset` null or writable.
#[expect(unsafe_code, reason = "a C ABI export that fills the caller's records")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_sprite_size(
    sprid: SpriteID,
    offset: *mut Point,
    zoom: ZoomLevel,
    size: *mut Dimension,
) {
    let (dimension, position) = get_sprite_size(sprid, zoom);
    // SAFETY: This function's contract.
    unsafe {
        size.write(dimension);
        if !offset.is_null() {
            offset.write(position);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::get_aligned_position;
    use crate::geometry_type::{Dimension, Rect};
    use crate::gfx_type::StringAlignment;
    use crate::language::testing::set_right_to_left;

    /// `GetAlignedPosition` (`widget.cpp`): a right-to-left language swaps the sides, unless the
    /// alignment is forced. Every image of the game is centred or forced, so no window shows it.
    #[test]
    fn an_image_changes_sides_in_a_right_to_left_language() {
        let r = Rect {
            left: 10,
            top: 20,
            right: 59,
            bottom: 49,
        };
        let d = Dimension {
            width: 10,
            height: 6,
        };
        let sides = || {
            [
                StringAlignment::SA_LEFT,
                StringAlignment::SA_HOR_CENTER,
                StringAlignment::SA_RIGHT,
                StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            ]
            .map(|align| get_aligned_position(r, d, align).x)
        };
        assert_eq!(sides(), [10, 30, 50, 50]);
        set_right_to_left();
        assert_eq!(sides(), [50, 30, 10, 50]);

        let heights = [
            StringAlignment::SA_TOP,
            StringAlignment::SA_VERT_CENTER,
            StringAlignment::SA_BOTTOM,
        ]
        .map(|align| get_aligned_position(r, d, align).y);
        assert_eq!(heights, [20, 32, 44]);
    }
}
