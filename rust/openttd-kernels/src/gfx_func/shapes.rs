/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing rectangles, polygons and lines.

use super::screen::cur_dpi;
use crate::bitmath_func::gb;
use crate::blitter::{Blitter, Line, current_blitter};
use crate::geometry_type::{Point, Rect};
use crate::gfx_type::{DrawPixelInfo, Fill, FillRectMode, PixelColour};
use crate::math::ceil_div;
use crate::palette_func::PC_WHITE;
use crate::services::ffi_slice;
use crate::services_assert::native_assert;
use crate::sprites::PALETTE_WIDTH;
use crate::zoom_func::un_scale_by_zoom;
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;

impl Fill {
    /// The variant's member that `mode` reads. Any mode but the two others is opaque.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "GetFillColour of gfx_func.h widened the original's uint8_t palette index"
    )]
    const fn new(mode: FillRectMode, colour: u32) -> Self {
        let pixel = PixelColour { p: colour as u8 };
        match mode {
            FillRectMode::FILLRECT_CHECKER => Self::Checker(pixel),
            FillRectMode::FILLRECT_RECOLOUR => Self::Recolour(colour),
            _ => Self::Opaque(pixel),
        }
    }
}

/// `GfxFillRect`: applies a certain operation to a rectangle [left, right] x [top, bottom] on the
/// screen, whose edges are all inclusive.
pub(crate) fn gfx_fill_rect(rect: Rect, fill: Fill) {
    let blitter = current_blitter();
    let dpi = cur_dpi();
    let Rect {
        mut left,
        mut top,
        mut right,
        mut bottom,
    } = rect;

    if dpi.zoom != ZoomLevel::Min {
        return;
    }
    if left > right || top > bottom {
        return;
    }
    if right < dpi.left || left >= dpi.left.wrapping_add(dpi.width) {
        return;
    }
    if bottom < dpi.top || top >= dpi.top.wrapping_add(dpi.height) {
        return;
    }

    left = left.wrapping_sub(dpi.left).max(0);
    right = right.wrapping_sub(dpi.left).wrapping_add(1).min(dpi.width);
    right = right.wrapping_sub(left);
    native_assert!(right > 0);

    top = top.wrapping_sub(dpi.top).max(0);
    bottom = bottom.wrapping_sub(dpi.top).wrapping_add(1).min(dpi.height);
    bottom = bottom.wrapping_sub(top);
    native_assert!(bottom > 0);

    let mut dst = blitter.move_to(dpi.dst_ptr, left, top);

    match fill {
        Fill::Opaque(colour) => blitter.draw_rect(dst, right, bottom, colour),
        Fill::Recolour(pal) => {
            blitter.draw_colour_mapping_rect(dst, right, bottom, gb(pal, 0, PALETTE_WIDTH));
        }
        Fill::Checker(colour) => {
            // Whether the first pixel is an odd number of pixels from the rectangle's corner.
            let odd = rect
                .left
                .wrapping_sub(left)
                .wrapping_add(dpi.left)
                .wrapping_add(rect.top)
                .wrapping_sub(top)
                .wrapping_add(dpi.top)
                & 1;
            for row in 0..bottom {
                set_every_other_pixel(blitter, dst, (odd ^ row ^ 1) & 1, right, colour);
                dst = blitter.move_to(dst, 0, 1);
            }
        }
    }
}

/// Set every second pixel of a row, from the pixel `first` to before `end`.
fn set_every_other_pixel(
    blitter: &dyn Blitter,
    row: *mut c_void,
    first: i32,
    end: i32,
    colour: PixelColour,
) {
    let mut x = first;
    while x < end {
        blitter.set_pixel(row, x, 0, colour);
        x += 2;
    }
}

/// `LineSegment`: an undirected line, with the point of the lowest Y coordinate first.
type LineSegment = (Point, Point);

/// `MakePolygonSegments`: make line segments from a polygon defined by points, translated by an
/// offset, which is subtracted from all coordinates in the shape.
///
/// Entirely horizontal lines (start and end at same Y coordinate) are skipped, as they are
/// irrelevant to scanline conversion algorithms. Generated line segments always have the lowest Y
/// coordinate point first, i.e. original direction is lost.
fn make_polygon_segments(shape: &[Point], offset: Point) -> Vec<LineSegment> {
    if shape.len() < 3 {
        return Vec::new(); // fewer than 3 will always result in an empty polygon
    }
    let mut segments = Vec::with_capacity(shape.len());
    let translated = |pt: Point| Point {
        x: pt.x.wrapping_sub(offset.x),
        y: pt.y.wrapping_sub(offset.y),
    };

    // Connect first and last point by having initial previous point be the last
    let mut prev = translated(shape[shape.len() - 1]);
    for &pt in shape {
        let pt = translated(pt);
        // Create segments for all non-horizontal lines in the polygon.
        // The segments always have lowest Y coordinate first.
        match prev.y.cmp(&pt.y) {
            std::cmp::Ordering::Greater => segments.push((pt, prev)),
            std::cmp::Ordering::Less => segments.push((prev, pt)),
            std::cmp::Ordering::Equal => {}
        }
        prev = pt;
    }

    segments
}

/// `GfxFillPolygon`: fill a polygon with colour.
/// The odd-even winding rule is used, i.e. self-intersecting polygons will have holes in them.
/// Left and top edges are inclusive, right and bottom edges are exclusive.
///
/// Note: For rectangles the [`gfx_fill_rect`] function will be faster.
pub(crate) fn gfx_fill_polygon(shape: &[Point], fill: Fill) {
    let blitter = current_blitter();
    let dpi = cur_dpi();
    if dpi.zoom != ZoomLevel::Min {
        return;
    }

    let offset = Point {
        x: dpi.left,
        y: dpi.top,
    };
    let mut segments = make_polygon_segments(shape, offset);

    // Remove segments appearing entirely above or below the clipping area.
    segments.retain(|(first, second)| second.y > 0 && first.y < dpi.height);

    // Check that this wasn't an empty shape (all points on a horizontal line or outside clipping.)
    if segments.is_empty() {
        return;
    }

    // Sort the segments by first point Y coordinate.
    segments.sort_unstable_by_key(|(first, _)| first.y);

    // Segments intersecting current scanline.
    // Normal, reasonable polygons don't have many intersections per scanline.
    let mut active: Vec<LineSegment> = Vec::with_capacity(4);
    // Intersection points with a scanline.
    // Kept outside loop to avoid repeated re-allocations.
    let mut intersections: Vec<i32> = Vec::with_capacity(4);

    // Scan through the segments and paint each scanline.
    let mut y = segments[0].0.y;
    let mut nextseg = segments.into_iter().peekable();
    while !active.is_empty() || nextseg.peek().is_some() {
        // Clean up segments that have ended.
        active.retain(|(_, second)| second.y != y);

        // Activate all segments starting on this scanline.
        while let Some(segment) = nextseg.next_if(|(first, _)| first.y == y) {
            active.push(segment);
        }

        // Check clipping.
        if y < 0 {
            y += 1;
            continue;
        }
        if y >= dpi.height {
            return;
        }

        // Intersect scanline with all active segments.
        intersections.clear();
        intersections.extend(active.iter().map(|(first, second)| {
            let sdx = second.x.wrapping_sub(first.x);
            let sdy = second.y.wrapping_sub(first.y);
            let ldy = y.wrapping_sub(first.y);
            first
                .x
                .wrapping_add(sdx.wrapping_mul(ldy).wrapping_div(sdy))
        }));

        // Fill between pairs of intersections.
        intersections.sort_unstable();
        for &[from, to] in intersections.as_chunks::<2>().0 {
            // Check clipping.
            let x1 = from.max(0);
            let x2 = to.min(dpi.width);
            if x2 < 0 || x1 >= dpi.width {
                continue;
            }

            // Fill line y from x1 to x2.
            let dst = blitter.move_to(dpi.dst_ptr, x1, y);
            match fill {
                Fill::Opaque(colour) => blitter.draw_rect(dst, x2 - x1, 1, colour),
                Fill::Recolour(pal) => {
                    blitter.draw_colour_mapping_rect(dst, x2 - x1, 1, gb(pal, 0, PALETTE_WIDTH));
                }
                Fill::Checker(colour) => {
                    // Fill every other pixel, offset such that the sum of filled pixels' X and Y
                    // coordinates is odd.
                    // This creates a checkerboard effect.
                    set_every_other_pixel(blitter, dst, (x1 + y) & 1, x2 - x1, colour);
                }
            }
        }

        // Next line
        y += 1;
    }
}

/// `GfxDoDrawLine`: check line clipping by using a linear equation and draw the visible part of
/// the line given by x/y and x2/y2.
fn gfx_do_draw_line(line: &Line) {
    let blitter = current_blitter();

    native_assert!(line.width > 0);

    if line.y2 == line.y || line.x2 == line.x {
        // Special case: horizontal/vertical line. All checks already done in GfxPreprocessLine.
        blitter.draw_line(line);
        return;
    }

    let mut grade_y = line.y2.wrapping_sub(line.y);
    let mut grade_x = line.x2.wrapping_sub(line.x);

    // Clipping rectangle. Slightly extended so we can ignore the width of the line.
    // not less then "width * sqrt(2) / 2"
    let extra = ceil_div(line.width.wrapping_mul(3).cast_unsigned(), 4).cast_signed();
    let clip = Rect {
        left: -extra,
        top: -extra,
        right: line.screen_width - 1 + extra,
        bottom: line.screen_height - 1 + extra,
    };
    let to_left = clip.left.wrapping_sub(line.x);
    let to_right = clip.right.wrapping_sub(line.x);

    // prevent integer overflows.
    let mut margin = 1i32;
    while i32::MAX / grade_y.wrapping_abs() < to_left.wrapping_abs().max(to_right.wrapping_abs()) {
        grade_y /= 2;
        grade_x /= 2;
        margin = margin.wrapping_mul(2); // account for rounding errors
    }

    // Prevent division by zero.
    if grade_x == 0 {
        grade_x = 1;
    }

    // Imagine that the line is infinitely long and it intersects with
    // infinitely long left and right edges of the clipping rectangle.
    // If both intersection points are outside the clipping rectangle
    // and both on the same side of it, we don't need to draw anything.
    let isec_y = |distance: i32| {
        line.y
            .wrapping_add(distance.wrapping_mul(grade_y).wrapping_div(grade_x))
    };
    let left_isec_y = isec_y(to_left);
    let right_isec_y = isec_y(to_right);
    let below = clip.bottom.wrapping_add(margin);
    let above = clip.top.wrapping_sub(margin);
    if (left_isec_y > below && right_isec_y > below)
        || (left_isec_y < above && right_isec_y < above)
    {
        return;
    }

    // It is possible to use the line equation to further reduce the amount of
    // work the blitter has to do by shortening the effective line segment.
    // However, in order to get that right and prevent the flickering effects
    // of rounding errors so much additional code has to be run here that in
    // the general case the effect is not noticeable.

    blitter.draw_line(line);
}

/// `GfxPreprocessLine`: align parameters of a line to the given DPI and check simple clipping.
/// True if the line is likely to be visible, false if it's certainly invisible.
fn gfx_preprocess_line(dpi: &DrawPixelInfo, line: &mut Line) -> bool {
    line.x = line.x.wrapping_sub(dpi.left);
    line.x2 = line.x2.wrapping_sub(dpi.left);
    line.y = line.y.wrapping_sub(dpi.top);
    line.y2 = line.y2.wrapping_sub(dpi.top);

    // Check simple clipping
    let half = line.width / 2;
    let before = |a: i32, b: i32| a.wrapping_add(half) < 0 && b.wrapping_add(half) < 0;
    let after = |a: i32, b: i32, size| a.wrapping_sub(half) > size && b.wrapping_sub(half) > size;
    !(before(line.x, line.x2)
        || before(line.y, line.y2)
        || after(line.x, line.x2, dpi.width)
        || after(line.y, line.y2, dpi.height))
}

/// `GfxDrawLine`: draw a line of the given `width`. `dash` is the length of dashes for dashed
/// lines; 0 means solid line.
pub(crate) fn gfx_draw_line(
    x: i32,
    y: i32,
    x2: i32,
    y2: i32,
    colour: PixelColour,
    width: i32,
    dash: i32,
) {
    let dpi = cur_dpi();
    let mut line = Line {
        video: dpi.dst_ptr,
        x,
        y,
        x2,
        y2,
        screen_width: dpi.width,
        screen_height: dpi.height,
        width,
        dash,
        colour: colour.p,
    };
    if gfx_preprocess_line(&dpi, &mut line) {
        gfx_do_draw_line(&line);
    }
}

/// `GfxDrawLineUnscaled`.
fn gfx_draw_line_unscaled(from: Point, to: Point, colour: PixelColour) {
    let dpi = cur_dpi();
    let mut line = Line {
        video: dpi.dst_ptr,
        x: from.x,
        y: from.y,
        x2: to.x,
        y2: to.y,
        screen_width: un_scale_by_zoom(dpi.width, dpi.zoom),
        screen_height: un_scale_by_zoom(dpi.height, dpi.zoom),
        width: 1,
        dash: 0,
        colour: colour.p,
    };
    if gfx_preprocess_line(&dpi, &mut line) {
        for coordinate in [&mut line.x, &mut line.y, &mut line.x2, &mut line.y2] {
            *coordinate = un_scale_by_zoom(*coordinate, dpi.zoom);
        }
        gfx_do_draw_line(&line);
    }
}

/// `DrawBox`: draws the projection of a parallelepiped.
/// This can be used to draw boxes in world coordinates. `corner` is the top front corner on the
/// screen and `edges` are the lengths of the three edges there.
pub(crate) fn draw_box(corner: Point, edges: &[Point; 3]) {
    /*           ....
     *         ..    ....
     *       ..          ....
     *     ..                ^
     *   <--__(dx1,dy1)    /(dx2,dy2)
     *   :    --__       /   :
     *   :        --__ /     :
     *   :            *(x,y) :
     *   :            |      :
     *   :            |     ..
     *    ....        |(dx3,dy3)
     *        ....    | ..
     *            ....V.
     */
    let along = |from: Point, edge: Point| Point {
        x: from.x.wrapping_add(edge.x),
        y: from.y.wrapping_add(edge.y),
    };
    let draw = |from, edge| gfx_draw_line_unscaled(from, along(from, edge), PC_WHITE);
    let [first, second, third] = *edges;

    draw(corner, first);
    draw(corner, second);
    draw(corner, third);

    draw(along(corner, first), second);
    draw(along(corner, first), third);
    draw(along(corner, second), first);
    draw(along(corner, second), third);
    draw(along(corner, third), first);
    draw(along(corner, third), second);
}

/// `DrawRectOutline`: draw the outline of a `Rect`, of the given `width`. `dash` is the length of
/// dashes for dashed lines; 0 means solid lines.
pub(crate) fn draw_rect_outline(r: Rect, colour: PixelColour, width: i32, dash: i32) {
    gfx_draw_line(r.left, r.top, r.right, r.top, colour, width, dash);
    gfx_draw_line(r.left, r.top, r.left, r.bottom, colour, width, dash);
    gfx_draw_line(r.right, r.top, r.right, r.bottom, colour, width, dash);
    gfx_draw_line(r.left, r.bottom, r.right, r.bottom, colour, width, dash);
}

/// `DrawBox`.
///
/// # Safety
/// `edges` is live for the call.
#[expect(unsafe_code, reason = "a C ABI export that reads its array")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_box(x: i32, y: i32, edges: *const [Point; 3]) {
    // SAFETY: This function's contract.
    draw_box(Point { x, y }, &unsafe { edges.read() });
}

/// `DrawRectOutline`.
///
/// # Safety
/// `r` is live for the call.
#[expect(unsafe_code, reason = "a C ABI export that reads its record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_rect_outline(
    r: *const Rect,
    colour: u8,
    width: i32,
    dash: i32,
) {
    // SAFETY: This function's contract.
    draw_rect_outline(unsafe { r.read() }, PixelColour { p: colour }, width, dash);
}

/// `GfxDrawLine`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gfx_draw_line(
    x: i32,
    y: i32,
    x2: i32,
    y2: i32,
    colour: u8,
    width: i32,
    dash: i32,
) {
    gfx_draw_line(x, y, x2, y2, PixelColour { p: colour }, width, dash);
}

/// `GfxFillPolygon`, with the palette index or the recolour sprite that `mode` reads.
///
/// # Safety
/// `shape` has `count` points that live for the call.
#[expect(unsafe_code, reason = "a C ABI export that borrows its points")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_gfx_fill_polygon(
    shape: *const Point,
    count: usize,
    colour: u32,
    mode: FillRectMode,
) {
    // SAFETY: This function's contract.
    gfx_fill_polygon(unsafe { ffi_slice(shape, count) }, Fill::new(mode, colour));
}

/// `GfxFillRect`, with the palette index or the recolour sprite that `mode` reads.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gfx_fill_rect(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    colour: u32,
    mode: FillRectMode,
) {
    let rect = Rect {
        left,
        top,
        right,
        bottom,
    };
    gfx_fill_rect(rect, Fill::new(mode, colour));
}
