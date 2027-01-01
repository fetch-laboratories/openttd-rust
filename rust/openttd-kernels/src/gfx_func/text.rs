/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing and measuring text.

use super::screen::cur_dpi;
use super::shapes::gfx_fill_rect;
use super::sprites::{draw_glyph, set_colour_remap, string_colour};
use crate::fontcache::truetypefontcache::{get_draw_glyph_shadow, get_glyph};
use crate::fontcache::{SPRITE_GLYPH, get_height};
use crate::geometry_func::maxdim;
use crate::geometry_type::{Dimension, Rect};
use crate::gfx_layout::{LayoutLine, Layouter};
use crate::gfx_type::{Fill, FontSize, StringAlignment, TextColour};
use crate::language::{current_text_dir, get_ellipsis};
use crate::math::round_div_su;
use crate::services::{ByteSpan, ffi_slice};
use crate::services_assert::{native_assert, not_reached};
use crate::strings_func::get_string;
use crate::strings_type::StringID;
use crate::window_gui::widget_dimensions;
use crate::zoom_func::scale_gui_trad;
use openttd_core::strings_type::TextDirection;

crate::abi::shared_records! {
    fn abi_record;
    /// How the functions of `gfx_func.h` draw a text.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "TextStyle" ["gfx_text"] => pub struct TextStyle {
        /// Colour used for drawing the string, for details see `_string_colourmap` or
        /// `docs/ottd-colourtext-palette.png` or [`TextColour`].
        pub colour: TextColour => "TextColour",
        /// The alignment of the string when drawing left-to-right. In the case a right-to-left
        /// language is chosen this is inverted so it will be drawn in the right direction.
        pub align: StringAlignment => "StringAlignment",
        /// Whether to underline what has been drawn or not.
        pub underline: bool,
        /// The size of the initial characters.
        pub fontsize: FontSize => "FontSize",
    }
}

impl TextStyle {
    /// The default arguments of `DrawString`.
    pub const DEFAULT: Self = Self {
        colour: TextColour::TC_FROMSTRING,
        align: StringAlignment::SA_LEFT,
        underline: false,
        fontsize: FontSize::FS_NORMAL,
    };
}

/// Where the glyphs of a line go.
#[derive(Clone, Copy)]
struct GlyphArea {
    /// The left most position to draw on.
    left: i32,
    /// The top most position to draw on.
    top: i32,
    /// The positions beyond which glyphs are truncated away, if any are.
    truncation: Option<(i32, i32)>,
}

/// Draw the glyphs of a line, or their shadows. `initial_colour` is the colour of text whose
/// colour is not specified within the string. Returns the colour of the last run.
#[expect(unsafe_code, reason = "reads the header of a loaded glyph")]
fn draw_line(
    line: &LayoutLine,
    area: GlyphArea,
    do_shadow: bool,
    initial_colour: TextColour,
) -> TextColour {
    let dpi = cur_dpi();
    let dpi_left = dpi.left;
    let dpi_right = dpi.left.wrapping_add(dpi.width).wrapping_sub(1);
    let shadow_offset = if do_shadow { scale_gui_trad(1) } else { 0 };
    let mut last_colour = initial_colour;

    for run in &line.runs {
        let size = run.font.size;
        let mut colour = run.font.colour;
        if colour == TextColour::TC_INVALID || initial_colour.has_flag(TextColour::TC_FORCED) {
            colour = initial_colour;
        }
        let colour_has_shadow =
            !colour.has_flag(TextColour::TC_NO_SHADE) && colour != TextColour::TC_BLACK;
        // Update the last colour for the truncation ellipsis.
        last_colour = colour;
        if do_shadow && (!get_draw_glyph_shadow(size) || !colour_has_shadow) {
            continue;
        }
        set_colour_remap(if do_shadow {
            TextColour::TC_BLACK
        } else {
            colour
        });

        for (&glyph, position) in run.glyphs.iter().zip(&run.positions) {
            // Not a valid glyph (empty)
            if glyph == 0xFFFF {
                continue;
            }

            let begin_x = i32::from(position.left).wrapping_add(area.left);
            let end_x = i32::from(position.right).wrapping_add(area.left);
            let top = i32::from(position.top).wrapping_add(area.top);

            // Truncated away.
            if area
                .truncation
                .is_some_and(|(min_x, max_x)| begin_x < min_x || end_x > max_x)
            {
                continue;
            }

            let sprite = get_glyph(size, glyph);
            // SAFETY: The font cache returned the sprite just now, and nothing here loads another.
            let (x_offs, width) = unsafe { ((*sprite).x_offs, (*sprite).width) };
            // Check clipping (the "+ 1" is for the shadow).
            let sprite_left = begin_x.wrapping_add(x_offs.into());
            if sprite_left > dpi_right
                || sprite_left.wrapping_add(width.into()) /* - 1 + 1 */ < dpi_left
            {
                continue;
            }

            if do_shadow && glyph & SPRITE_GLYPH != 0 {
                continue;
            }

            draw_glyph(
                sprite,
                begin_x.wrapping_add(shadow_offset),
                top.wrapping_add(shadow_offset),
                &dpi,
            );
        }
    }
    last_colour
}

/// `DrawLayoutLine`: drawing routine for drawing a laid out line of text.
///
/// `y` is the top most position to draw on, `left` the left most and `right` the right most.
/// `truncation` tells whether to perform string truncation or not.
///
/// Returns in case of left or center alignment the right most pixel we have drawn to, and in case
/// of right alignment the left most pixel we have drawn to.
#[expect(unsafe_code, reason = "borrows the ellipsis of the loaded pack")]
fn draw_layout_line(
    line: &LayoutLine,
    y: i32,
    mut left: i32,
    mut right: i32,
    style: TextStyle,
    truncation: bool,
) -> i32 {
    let Some(first_run) = line.runs.first() else {
        return 0;
    };

    let mut w = line.width;
    let h = line.leading;
    let is_rtl = current_text_dir() == TextDirection::TD_RTL;

    // The following is needed for truncation.
    // Depending on the text direction, we either remove bits at the rear
    // or the front. For this we shift the entire area to draw so it fits
    // within the left/right bounds and the side we do not truncate it on.
    // Then we determine the truncation location, i.e. glyphs that fall
    // outside of the range min_x - max_x will not be drawn; they are thus
    // the truncated glyphs.
    //
    // At a later step we insert the dots.

    let max_w = right.wrapping_sub(left).wrapping_add(1); // The maximum width.

    let mut offset_x = 0; // The offset we need for positioning the glyphs
    let mut min_x = left; // The minimum x position to draw normal glyphs on.
    let mut max_x = right; // The maximum x position to draw normal glyphs on.

    // Whether we need to do truncation.
    let truncation = (truncation && max_w < w).then(|| {
        // Assumption may be made that all fonts of a run are of the same size.
        // In any case, we'll use these dots for the abbreviation, so even if
        // another size would be chosen it won't have truncated too little for
        // the truncation dots.
        // SAFETY: The borrow ends with the next line: laying out a text copies it and reads no pack.
        let ellipsis = unsafe { get_ellipsis() };
        let layout = Layouter::new(ellipsis, i32::MAX, first_run.font.size); // Layout for truncation ellipsis.
        let width = layout.get_bounds().0.cast_signed(); // Width of the ellipsis string.
        (layout, width)
    });
    if let Some((_, truncation_width)) = truncation {
        // Is there enough space even for an ellipsis?
        if max_w < truncation_width {
            return if is_rtl { left } else { right };
        }

        if is_rtl {
            min_x = min_x.wrapping_add(truncation_width);
            offset_x = w.wrapping_sub(max_w);
        } else {
            max_x = max_x.wrapping_sub(truncation_width);
        }

        w = max_w;
    }

    // In case we have a RTL language we swap the alignment.
    let mut align = style.align;
    if !align.has_flag(StringAlignment::SA_FORCE)
        && is_rtl
        && align.horizontal() != StringAlignment::SA_HOR_CENTER
    {
        align = align.toggled(StringAlignment::SA_RIGHT);
    }

    // right is the right most position to draw on. In this case we want to do
    // calculations with the width of the string. In comparison right can be
    // seen as lastof(todraw) and width as lengthof(todraw). They differ by 1.
    // So most +1/-1 additions are to move from lengthof to 'indices'.
    match align.horizontal() {
        StringAlignment::SA_LEFT => {
            // right + 1 = left + w
            right = left.wrapping_add(w).wrapping_sub(1);
        }
        StringAlignment::SA_HOR_CENTER => {
            let sum = right.wrapping_add(1).wrapping_add(left).wrapping_sub(w);
            left = round_div_su(sum, 2);
            // right + 1 = left + w
            right = left.wrapping_add(w).wrapping_sub(1);
        }
        StringAlignment::SA_RIGHT => left = right.wrapping_add(1).wrapping_sub(w),
        _ => not_reached(),
    }

    // Draw shadow, then foreground
    for do_shadow in [true, false] {
        let area = GlyphArea {
            left: left.wrapping_sub(offset_x),
            top: y,
            truncation: truncation.is_some().then_some((min_x, max_x)),
        };
        let colour = draw_line(line, area, do_shadow, style.colour);

        if let Some((layout, truncation_width)) = &truncation {
            let area = GlyphArea {
                left: if is_rtl {
                    left
                } else {
                    right.wrapping_sub(*truncation_width)
                },
                top: y,
                truncation: None,
            };
            let ellipsis = layout
                .lines()
                .next()
                .expect("a text of unlimited width has a line");
            draw_line(ellipsis, area, do_shadow, colour);
        }
    }

    if style.underline {
        let bevel_top = i32::from(widget_dimensions().bevel.top);
        let top = y.wrapping_add(h);
        gfx_fill_rect(
            Rect {
                left,
                top,
                right,
                bottom: top.wrapping_add(bevel_top).wrapping_sub(1),
            },
            Fill::Opaque(string_colour()),
        );
    }

    if align.horizontal() == StringAlignment::SA_RIGHT {
        left
    } else {
        right
    }
}

/// The height of the biggest font.
fn max_character_height() -> i32 {
    [
        FontSize::FS_SMALL,
        FontSize::FS_NORMAL,
        FontSize::FS_LARGE,
        FontSize::FS_MONO,
    ]
    .into_iter()
    .fold(0, |height, size| height.max(get_height(size)))
}

/// Whether text in `r` lies outside of what is drawn to, whose clipping `extra` relaxes.
fn is_clipped(r: Rect, extra: i32) -> bool {
    let dpi = cur_dpi();
    dpi.top.wrapping_add(dpi.height).wrapping_add(extra) < r.top
        || dpi.top > r.bottom.wrapping_add(extra)
        || dpi.left.wrapping_add(dpi.width).wrapping_add(extra) < r.left
        || dpi.left > r.right.wrapping_add(extra)
}

/// `DrawString`: draw string, possibly truncated to make it fit in its allocated space.
///
/// Returns in case of left or center alignment the right most pixel we have drawn to, and in case
/// of right alignment the left most pixel we have drawn to.
#[expect(
    clippy::must_use_candidate,
    reason = "the original's callers ignore the result"
)]
pub fn draw_string(left: i32, right: i32, top: i32, str: &[u8], style: TextStyle) -> i32 {
    // The string may contain control chars to change the font, just use the biggest font for
    // clipping.
    let max_height = max_character_height();

    // Funny glyphs may extent outside the usual bounds, so relax the clipping somewhat.
    let extra = max_height / 2;

    let area = Rect {
        left,
        top,
        right,
        bottom: top.wrapping_add(max_height),
    };
    if is_clipped(area, extra) {
        return 0;
    }

    let layout = Layouter::new(str, i32::MAX, style.fontsize);
    let Some(line) = layout.lines().next() else {
        return 0;
    };

    draw_layout_line(line, top, left, right, style, true)
}

/// `DrawString(r, str, ..)`: [`draw_string`] at the top of a rectangle. No caller needs the edge that
/// the original returns.
pub fn draw_string_in(r: Rect, str: &[u8], style: TextStyle) {
    draw_string(r.left, r.right, r.top, str, style);
}

/// `GetStringHeight`: calculates height of string (in pixels). The string is changed to a
/// multiline string if needed. `maxw` is the maximum string width.
#[must_use]
pub fn get_string_height(str: &[u8], maxw: i32, fontsize: FontSize) -> i32 {
    native_assert!(maxw > 0);
    let (_, height) = Layouter::new(str, maxw, fontsize).get_bounds();
    height.cast_signed()
}

/// `GetStringMultiLineBoundingBox`: calculate string bounding box for multi-line strings.
///
/// `suggestion` is the suggested bounding box. Returns the bounding box that fits the string in the
/// width of the suggestion.
#[must_use]
pub fn get_string_multi_line_bounding_box(
    str: &[u8],
    suggestion: Dimension,
    fontsize: FontSize,
) -> Dimension {
    let height = get_string_height(str, suggestion.width.cast_signed(), fontsize);
    Dimension {
        width: suggestion.width,
        height: height.cast_unsigned(),
    }
}

/// `GetStringLineCount`: calculates number of lines of string. The string is changed to a
/// multiline string if needed. `max_w` is the maximum string width.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original's conversion of the number of lines to `uint` and `int`"
)]
#[must_use]
pub fn get_string_line_count(str: &[u8], max_w: i32) -> i32 {
    Layouter::new(str, max_w, FontSize::FS_NORMAL).lines().len() as i32
}

/// `DrawStringMultiLine`: draw string, possibly over multiple lines.
///
/// Returns the top to where we have written if the alignment is `SA_BOTTOM`, else the bottom to
/// where we have written.
#[expect(
    clippy::must_use_candidate,
    reason = "the original's callers ignore the result"
)]
pub fn draw_string_multi_line(r: Rect, str: &[u8], style: TextStyle) -> i32 {
    let Rect {
        left,
        top,
        right,
        bottom,
    } = r;
    let max_w = right.wrapping_sub(left).wrapping_add(1);
    let max_h = bottom.wrapping_sub(top).wrapping_add(1);

    // It makes no sense to even try if it can't be drawn anyway, or
    // do we really want to support fonts of 0 or less pixels high?
    if max_h <= 0 {
        return top;
    }

    let layout = Layouter::new(str, max_w, style.fontsize);
    let total_height = layout.get_bounds().1.cast_signed();
    let mut y = match style.align.vertical() {
        StringAlignment::SA_TOP => top,
        StringAlignment::SA_VERT_CENTER => {
            round_div_su(bottom.wrapping_add(top).wrapping_sub(total_height), 2)
        }
        StringAlignment::SA_BOTTOM => bottom.wrapping_sub(total_height),
        _ => not_reached(),
    };

    let mut last_line = top;
    let mut first_line = bottom;

    for line in layout.lines() {
        let line_height = line.leading;
        let next_y = y.wrapping_add(line_height);
        if y >= top && next_y.wrapping_sub(1) <= bottom {
            last_line = next_y;
            first_line = first_line.min(y);

            draw_layout_line(line, y, left, right, style, false);
        }
        y = next_y;
    }

    if style.align.vertical() == StringAlignment::SA_BOTTOM {
        first_line
    } else {
        last_line
    }
}

/// `DrawStringMultiLineWithClipping`: draw a multiline string, possibly over multiple lines, if
/// the region is within the current display clipping area. True iff the string was drawn.
///
/// Note: With clipping, it is not possible to determine how tall the rendered text will be, as
/// it's not layouted. Regular [`draw_string_multi_line`] must be used if the height needs to be
/// known.
#[must_use]
pub fn draw_string_multi_line_with_clipping(r: Rect, str: &[u8], style: TextStyle) -> bool {
    // The string may contain control chars to change the font, just use the biggest font for
    // clipping.
    let max_height = max_character_height();

    // Funny glyphs may extent outside the usual bounds, so relax the clipping somewhat.
    let extra = max_height / 2;

    if is_clipped(r, extra) {
        return false;
    }

    draw_string_multi_line(r, str, style);
    true
}

/// `GetStringBoundingBox`: return the string dimension in pixels.
///
/// The height and width are returned in a single [`Dimension`] value. TINYFONT, BIGFONT modifiers are only supported as the
/// first character of the string. The returned dimensions are therefore a rough estimation correct
/// for all the current strings but not every possible combination. `start_fontsize` is the font
/// size to start the text with.
#[must_use]
pub fn get_string_bounding_box(str: &[u8], start_fontsize: FontSize) -> Dimension {
    let (width, height) = Layouter::new(str, i32::MAX, start_fontsize).get_bounds();
    Dimension { width, height }
}

/// `GetStringBoundingBox(StringID, FontSize)`: [`get_string_bounding_box`] of a string without
/// parameters.
#[must_use]
pub fn get_string_id_bounding_box(str: StringID, start_fontsize: FontSize) -> Dimension {
    get_string_bounding_box(&get_string(str, []), start_fontsize)
}

/// `GetStringListWidth`: get maximum width of a list of strings.
#[must_use]
pub fn get_string_list_width(list: &[StringID], fontsize: FontSize) -> u32 {
    list.iter().fold(0, |width, &str| {
        width.max(get_string_id_bounding_box(str, fontsize).width)
    })
}

/// `GetStringListBoundingBox`: get maximum dimension of a list of strings, that of the highest and
/// longest string within the list.
#[must_use]
pub fn get_string_list_bounding_box(list: &[StringID], fontsize: FontSize) -> Dimension {
    list.iter().fold(Dimension::default(), |d, &str| {
        maxdim(d, get_string_id_bounding_box(str, fontsize))
    })
}

/// `DrawString`.
///
/// # Safety
/// `str` views live bytes, and `style` is live for the call.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live objects")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_string(
    left: i32,
    right: i32,
    top: i32,
    str: ByteSpan,
    style: *const TextStyle,
) -> i32 {
    // SAFETY: This function's contract.
    let (str, style) = unsafe { (str.bytes(), style.read()) };
    draw_string(left, right, top, str, style)
}

/// `DrawStringMultiLine`.
///
/// # Safety
/// `str` views live bytes, and `r` and `style` are live for the call.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live objects")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_string_multi_line(
    r: *const Rect,
    str: ByteSpan,
    style: *const TextStyle,
) -> i32 {
    // SAFETY: This function's contract.
    let (r, str, style) = unsafe { (r.read(), str.bytes(), style.read()) };
    draw_string_multi_line(r, str, style)
}

/// `DrawStringMultiLineWithClipping`.
///
/// # Safety
/// `str` views live bytes, and `r` and `style` are live for the call.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live objects")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_string_multi_line_with_clipping(
    r: *const Rect,
    str: ByteSpan,
    style: *const TextStyle,
) -> u8 {
    // SAFETY: This function's contract.
    let (r, str, style) = unsafe { (r.read(), str.bytes(), style.read()) };
    draw_string_multi_line_with_clipping(r, str, style).into()
}

/// `GetStringBoundingBox`.
///
/// # Safety
/// `str` views live bytes, and `size` is writable.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live objects")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_string_bounding_box(
    str: ByteSpan,
    start_fontsize: FontSize,
    size: *mut Dimension,
) {
    // SAFETY: This function's contract.
    unsafe { size.write(get_string_bounding_box(str.bytes(), start_fontsize)) };
}

/// `GetStringHeight`.
///
/// # Safety
/// `str` views live bytes.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_string_height(
    str: ByteSpan,
    maxw: i32,
    fontsize: FontSize,
) -> i32 {
    // SAFETY: This function's contract.
    get_string_height(unsafe { str.bytes() }, maxw, fontsize)
}

/// `GetStringLineCount`.
///
/// # Safety
/// `str` views live bytes.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_string_line_count(str: ByteSpan, maxw: i32) -> i32 {
    // SAFETY: This function's contract.
    get_string_line_count(unsafe { str.bytes() }, maxw)
}

/// `GetStringListBoundingBox`.
///
/// # Safety
/// `list` has `count` elements that live for the call, and `size` is writable.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live objects")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_string_list_bounding_box(
    list: *const StringID,
    count: usize,
    fontsize: FontSize,
    size: *mut Dimension,
) {
    // SAFETY: This function's contract.
    unsafe {
        size.write(get_string_list_bounding_box(
            ffi_slice(list, count),
            fontsize,
        ));
    };
}

/// `GetStringListWidth`.
///
/// # Safety
/// `list` has `count` elements that live for the call.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live objects")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_string_list_width(
    list: *const StringID,
    count: usize,
    fontsize: FontSize,
) -> u32 {
    // SAFETY: This function's contract.
    get_string_list_width(unsafe { ffi_slice(list, count) }, fontsize)
}
