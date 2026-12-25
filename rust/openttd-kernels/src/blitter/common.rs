/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Common functionality for all blitter implementations (`blitter/common.hpp`).
//!
//! Coordinates and fractions wrap where the original's signed arithmetic could overflow:
//! `GfxDoDrawLine` bounds neither the line nor its width.

use super::{Line, ScrollArea};
use crate::gfx_type::SpriteType;
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;

/// The number of items that `std::fill_n` or `std::copy_n` handles for a count of `n`.
pub(super) fn count(n: i32) -> usize {
    usize::try_from(n).unwrap_or(0)
}

/// Copy `height` rows of `width` bytes. Each side is its first row and the bytes from row to
/// row; no row needs an alignment.
#[expect(unsafe_code, reason = "copies pixels between the screen and a buffer")]
pub(super) fn copy_rows(
    (mut src, src_pitch): (*const u8, isize),
    (mut dst, dst_pitch): (*mut u8, isize),
    width: usize,
    height: i32,
) {
    for _ in 0..height {
        // SAFETY: The contract of `blitter`: both rows are live, and a buffer is not part of
        // the screen.
        unsafe { std::ptr::copy_nonoverlapping(src, dst, width) };
        src = src.wrapping_offset(src_pitch);
        dst = dst.wrapping_offset(dst_pitch);
    }
}

/// The pixel `(x, y)` from `video` of a screen of `T` whose rows are `pitch` pixels apart.
pub(super) fn pixel<T>(video: *mut c_void, x: i32, y: i32, pitch: i32) -> *mut T {
    video
        .cast::<T>()
        .wrapping_offset(x as isize)
        .wrapping_offset(y.wrapping_mul(pitch) as isize)
}

/// Call `pixel` for each pixel of a rectangle, row by row, with its offset in pixels from the
/// first one. As in the original's `do ... while (--height)`, there is at least one row.
#[inline]
pub(super) fn for_each_pixel(width: i32, height: i32, pitch: i32, mut pixel: impl FnMut(isize)) {
    let mut row = 0isize;
    let mut height = height;
    loop {
        for x in 0..width as isize {
            pixel(row.wrapping_add(x));
        }
        row = row.wrapping_add(pitch as isize);
        height = height.wrapping_sub(1);
        if height == 0 {
            break;
        }
    }
}

/// `Blitter_8bppBase::ScrollBuffer` and `Blitter_32bppBase::ScrollBuffer`, which differ in the
/// type of a pixel. An animation buffer scrolls alike, with its own `pitch`.
#[expect(unsafe_code, reason = "moves the screen's pixels")]
#[expect(
    clippy::cast_sign_loss,
    reason = "`MovePixels` takes the `int` sizes as `size_t`"
)]
pub(super) fn scroll_buffer<T>(
    video: *mut c_void,
    area: &mut ScrollArea,
    (scroll_x, scroll_y): (i32, i32),
    pitch: i32,
) {
    let (mut dst, row_pitch) = if scroll_y > 0 {
        // Calculate pointers
        let bottom = area.top.wrapping_add(area.height).wrapping_sub(1);
        let dst = pixel::<T>(video, area.left, bottom, pitch);

        // Decrease height and increase top
        area.top = area.top.wrapping_add(scroll_y);
        area.height = area.height.wrapping_sub(scroll_y);
        (dst, pitch.wrapping_neg())
    } else {
        // Calculate pointers
        let dst = pixel::<T>(video, area.left, area.top, pitch);

        // Decrease height. (scroll_y is <=0).
        area.height = area.height.wrapping_add(scroll_y);
        (dst, pitch)
    };
    let mut src = dst.wrapping_offset(scroll_y.wrapping_mul(pitch).wrapping_neg() as isize);
    let height = area.height;
    native_assert!(height > 0);

    // Adjust left & width
    if scroll_x >= 0 {
        dst = dst.wrapping_offset(scroll_x as isize);
        area.left = area.left.wrapping_add(scroll_x);
        area.width = area.width.wrapping_sub(scroll_x);
    } else {
        src = src.wrapping_offset((scroll_x as isize).wrapping_neg());
        area.width = area.width.wrapping_add(scroll_x);
    }

    // SAFETY: The contract of `blitter`: the area is on the screen, and so is what is left
    // of it after the scroll.
    unsafe {
        move_pixels(
            src,
            dst,
            area.width as usize,
            height as usize,
            row_pitch as isize,
        );
    }
}

/// The zoom levels for which an encoder that stores several makes data, from the first to the
/// last.
pub(super) fn encoded_zoom_levels(sprite_type: SpriteType) -> (ZoomLevel, ZoomLevel) {
    if sprite_type == SpriteType::Font {
        return (ZoomLevel::Min, ZoomLevel::Min);
    }
    let (zoom_min, zoom_max) = (
        settings_client().gui.zoom_min.get(),
        settings_client().gui.zoom_max.get(),
    );
    if zoom_max == zoom_min {
        (zoom_min, ZoomLevel::Max)
    } else {
        (zoom_min, zoom_max)
    }
}

/// The start of a line that begins before the screen: the fraction and the bound `bound` of the
/// drawn range after `skipped` steps along the line.
///
/// `short` and `long` are the doubled lengths of the line along its two axes; `step` is the
/// direction of `bound`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`adjust_frac` computes in `int64_t` and cuts to `int`"
)]
fn adjust_frac(
    frac: i32,
    bound: &mut i32,
    (short, long, step): (i32, i32, i32),
    skipped: i32,
) -> i32 {
    let mut frac =
        i64::from(frac).wrapping_sub(i64::from(short) * i64::from(skipped.wrapping_add(1)));
    if frac >= 0 {
        let quotient = (frac / i64::from(long)) as i32;
        let remainder = (frac % i64::from(long)) as i32;
        *bound = bound.wrapping_add(1i32.wrapping_add(quotient).wrapping_mul(step));
        frac = i64::from(remainder.wrapping_sub(long));
    }
    frac += i64::from(short);
    frac as i32
}

/// `width * sqrt(dx*dx + dy*dy)`, searched from below.
fn scaled_length(width: i32, dx: i32, dy: i32) -> i32 {
    let square = |value: i32| i64::from(value).wrapping_mul(i64::from(value));
    let mut frac_diff = width.wrapping_mul(dx.max(dy));
    if width > 1 {
        // compute frac_diff = width * sqrt(dx*dx + dy*dy)
        // Start interval:
        //    max(dx, dy) <= sqrt(dx*dx + dy*dy) <= sqrt(2) * max(dx, dy) <= 3/2 * max(dx, dy)
        let frac_sq = square(width).wrapping_mul(square(dx).wrapping_add(square(dy)));
        let mut frac_max = 3i32.wrapping_mul(frac_diff) / 2;
        while frac_diff < frac_max {
            let frac_test = frac_diff.wrapping_add(frac_max) / 2;
            if square(frac_test) < frac_sq {
                frac_diff = frac_test.wrapping_add(1);
            } else {
                frac_max = frac_test.wrapping_sub(1);
            }
        }
    }
    frac_diff
}

/// `Blitter::DrawLineGeneric`: call `set_pixel(x, y)` for each pixel of the line on the screen.
///
/// The original writes the walk along the x axis and the one along the y axis out in full.
/// They are the same with the axes exchanged, so [`draw_along`] is both.
pub(super) fn draw_line_generic(line: &Line, mut set_pixel: impl FnMut(i32, i32)) {
    let (x1, y1) = (line.x, line.y);
    let (screen_width, screen_height) = (line.screen_width, line.screen_height);

    // The doubled length along an axis, and the direction.
    let extent = |from: i32, to: i32| {
        let length = to.wrapping_sub(from).wrapping_mul(2);
        let step = if length < 0 { -1 } else { 1 };
        (length.wrapping_mul(step), step)
    };
    let (dy, y_step) = extent(y1, line.y2);
    let (dx, x_step) = extent(x1, line.x2);

    if dx == 0 && dy == 0 {
        // The algorithm below cannot handle this special case; make it work at least for line width 1
        if x1 >= 0 && x1 < screen_width && y1 >= 0 && y1 < screen_height {
            set_pixel(x1, y1);
        }
        return;
    }

    let frac_diff = scaled_length(line.width, dx, dy);
    if dx > dy {
        let along = Along {
            from: (x1, y1),
            to: (line.x2, line.y2),
            long: (dx, x_step, screen_width),
            short: (dy, y_step, screen_height),
        };
        draw_along(&along, frac_diff, line.dash, set_pixel);
    } else {
        let along = Along {
            from: (y1, x1),
            to: (line.y2, line.x2),
            long: (dy, y_step, screen_height),
            short: (dx, x_step, screen_width),
        };
        draw_along(&along, frac_diff, line.dash, |y, x| set_pixel(x, y));
    }
}

/// A line by its longer and its shorter axis: the coordinates of its ends, and for each axis the
/// doubled length, the direction and the size of the screen.
struct Along {
    from: (i32, i32),
    to: (i32, i32),
    long: (i32, i32, i32),
    short: (i32, i32, i32),
}

/// Walk along the longer axis, and draw at each step the range of the shorter one that the
/// line's width covers.
fn draw_along(line: &Along, frac_diff: i32, dash: i32, mut set_pixel: impl FnMut(i32, i32)) {
    let (long, long_step, long_screen) = line.long;
    let (short, mut step, short_screen) = line.short;
    let ((mut at, start), (mut end, _)) = if long_step < 0 {
        step = -step;
        (line.to, line.from)
    } else {
        (line.from, line.to)
    };
    if end < 0 || at >= long_screen {
        return;
    }

    let gap = dash;
    let dash = if dash == 0 { 1 } else { dash };
    let period = dash.wrapping_add(gap);
    let mut dash_count = 0i32;

    let mut low = start;
    let mut high = start;
    let mut frac_low = short.wrapping_sub(frac_diff / 2);
    let mut frac_high = short.wrapping_add(frac_diff / 2);

    while frac_low < long.wrapping_neg() {
        frac_low = frac_low.wrapping_add(long);
        low = low.wrapping_sub(step);
    }
    while frac_high >= short {
        frac_high = frac_high.wrapping_sub(long);
        high = high.wrapping_add(step);
    }

    if at < 0 {
        dash_count = at.wrapping_neg().wrapping_rem(period);
        frac_low = adjust_frac(frac_low, &mut low, (short, long, step), at);
        frac_high = adjust_frac(frac_high, &mut high, (short, long, step), at);
        at = 0;
    }
    end = end.wrapping_add(1);
    if end > long_screen {
        end = long_screen;
    }

    while at != end {
        if dash_count < dash {
            let mut across = low;
            while across != high {
                if across >= 0 && across < short_screen {
                    set_pixel(at, across);
                }
                across = across.wrapping_add(step);
            }
        }
        if frac_low >= 0 {
            low = low.wrapping_add(step);
            frac_low = frac_low.wrapping_sub(long);
        }
        if frac_high >= 0 {
            high = high.wrapping_add(step);
            frac_high = frac_high.wrapping_sub(long);
        }
        at = at.wrapping_add(1);
        frac_low = frac_low.wrapping_add(short);
        frac_high = frac_high.wrapping_add(short);
        dash_count = dash_count.wrapping_add(1);
        if dash_count >= period {
            dash_count = 0;
        }
    }
}

/// `Blitter::MovePixels`: move `height` rows of `width` pixels from `src` to `dst`, where the
/// rows may overlap. The caller orders the rows by the sign of `pitch`, so that none is
/// overwritten before it has moved.
///
/// # Safety
/// Each row of both rectangles lies in one live buffer.
#[expect(unsafe_code, reason = "moves pixels of the screen")]
pub(super) unsafe fn move_pixels<T>(
    mut src: *const T,
    mut dst: *mut T,
    width: usize,
    height: usize,
    pitch: isize,
) {
    if std::ptr::eq(src, dst) {
        return;
    }

    for _ in 0..height {
        // SAFETY: This function's contract.
        unsafe { std::ptr::copy(src, dst, width) };
        src = src.wrapping_offset(pitch);
        dst = dst.wrapping_offset(pitch);
    }
}
