/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Dragging a selection: where it ends for each method, its style, and the tip that measures it.

use super::highlight::{THD, get_autorail_ht};
use super::placing::tile_fract_coords;
use crate::direction_type::Direction;
use crate::geometry_type::Point;
use crate::map_func::{Map, World};
use crate::map_type::TileIndexDiffC;
use crate::math::{ceil_div, clamp, delta};
use crate::services_assert::{native_assert, not_reached, shared};
use crate::settings_type::settings_client;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{StringID, StringParameterData};
use crate::table::strings::{
    STR_MEASURE_AREA, STR_MEASURE_AREA_HEIGHTDIFF, STR_MEASURE_LENGTH,
    STR_MEASURE_LENGTH_HEIGHTDIFF,
};
use crate::tile_type::{TILE_SIZE, TILE_UNIT_MASK, TileIndex};
use crate::tilehighlight_type::{HighLightStyle as Style, ViewportPlaceMethod as Method};
use crate::viewport_func::TILE_HEIGHT_STEP;
use crate::window_func::close_window_by_id;
use crate::window_gui::{TooltipCloseCondition, gui_show_tooltips};
use crate::window_type::{WindowClass, WindowNumber};

/// `TILE_SIZE`, as the `int` the coordinates are.
const SIZE: i32 = TILE_SIZE.cast_signed();
/// `TILE_UNIT_MASK`, as the `int` the coordinates are.
const UNIT_MASK: i32 = TILE_UNIT_MASK.cast_signed();

/// `ShowMeasurementTooltips(GetEncodedString(text, ...))`: displays the measurement tooltips when
/// selecting multiple tiles.
fn show_measurement_tooltips(text: StringID, params: &[StringParameterData<'_>]) {
    if !settings_client().gui.measure_tooltip.get() {
        return;
    }
    gui_show_tooltips(
        THD.get_callback_wnd(),
        &get_encoded_string(text, params),
        TooltipCloseCondition::TCC_EXIT_VIEWPORT,
    );
}

/// `HideMeasurementTooltips`.
pub(super) fn hide_measurement_tooltips() {
    close_window_by_id(
        WindowClass::WC_TOOLTIPS,
        WindowNumber::from_base(0),
        false,
        0,
    );
}

/// An unsigned number of a tip.
fn number(value: u32) -> StringParameterData<'static> {
    StringParameterData::Integer(value.into())
}

/// A height difference of a tip, whose sign the original's conversion extends.
fn signed_number(value: i32) -> StringParameterData<'static> {
    StringParameterData::Integer(i64::from(value).cast_unsigned())
}

/// Show the length of a drag, and its height difference if there is one.
fn show_length(distance: u32, heightdiff: i32) {
    if heightdiff == 0 {
        show_measurement_tooltips(STR_MEASURE_LENGTH, &[number(distance)]);
    } else {
        show_measurement_tooltips(
            STR_MEASURE_LENGTH_HEIGHTDIFF,
            &[number(distance), signed_number(heightdiff)],
        );
    }
}

/// `TileVirtXY` of coordinates of the selection.
fn tile_at(map: Map, x: i32, y: i32) -> TileIndex {
    map.tile_virt_xy(x.cast_unsigned(), y.cast_unsigned())
}

/// `VpSetPresizeRange`: highlights all tiles between a set of two tiles. Used in dock and tunnel
/// placement. `from` is the first tile to highlight, and `to` the last.
fn vp_set_presize_range(from: TileIndex, to: TileIndex) {
    let map = shared().map();
    let distance = map.distance_manhattan(from, to).wrapping_add(1);

    let corner = |tile| Point {
        x: map.tile_x(tile).wrapping_mul(TILE_SIZE).cast_signed(),
        y: map.tile_y(tile).wrapping_mul(TILE_SIZE).cast_signed(),
    };
    THD.set_selend(corner(to));
    THD.set_selstart(corner(from));
    THD.set_next_drawstyle(Style::HT_RECT);

    // show measurement only if there is any length to speak of
    if distance > 1 {
        show_measurement_tooltips(STR_MEASURE_LENGTH, &[number(distance)]);
    } else {
        hide_measurement_tooltips();
    }
}

/// `Check2x1AutoRail`: returns information about the 2x1 piece to be build. The lower bits (0-3)
/// are the track type.
fn check_2x1_autorail(mode: i32) -> Style {
    let (fract, selend) = (tile_fract_coords(), THD.selend());
    let (sx, sy) = (selend.x & UNIT_MASK, selend.y & UNIT_MASK);
    let fxpy = fract.x + fract.y;
    let sxpy = sx + sy;
    let fxmy = fract.x - fract.y;
    let sxmy = sx - sy;

    match mode {
        0 if fxpy >= 20 && sxpy <= 12 => Style::HT_DIR_HL, // end piece is lower right
        0 if fxmy < -3 && sxmy > 3 => Style::HT_DIR_VR,
        1 if fxmy > 3 && sxmy < -3 => Style::HT_DIR_VL,
        1 if fxpy <= 12 && sxpy >= 20 => Style::HT_DIR_HU,
        0 | 1 => Style::HT_DIR_Y,

        2 if fxmy > 3 && sxmy < -3 => Style::HT_DIR_VL,
        2 if fxpy >= 20 && sxpy <= 12 => Style::HT_DIR_HL,
        3 if fxmy < -3 && sxmy > 3 => Style::HT_DIR_VR,
        3 if fxpy <= 12 && sxpy >= 20 => Style::HT_DIR_HU,
        2 | 3 => Style::HT_DIR_X,
        _ => not_reached(),
    }
}

/// `SwapDirection`: check if the direction of start and end tile should be swapped based on the
/// dragging-style. Default directions are:
/// in the case of a line (`HT_RAIL`, `HT_LINE`):  `DIR_NE`, `DIR_NW`, `DIR_N`, `DIR_E`
/// in the case of a rect (`HT_RECT`, `HT_POINT`): `DIR_S`, `DIR_E`
/// For example dragging a rectangle area from south to north should be swapped to north-south
/// (`DIR_S`) to obtain the same results with less code. This is what the return value signifies.
fn swap_direction(map: Map, style: Style, start_tile: TileIndex, end_tile: TileIndex) -> bool {
    let (start_x, start_y) = (map.tile_x(start_tile), map.tile_y(start_tile));
    let (end_x, end_y) = (map.tile_x(end_tile), map.tile_y(end_tile));

    match style & Style::HT_DRAG_MASK {
        Style::HT_RAIL | Style::HT_LINE => end_x > start_x || (end_x == start_x && end_y > start_y),
        Style::HT_RECT | Style::HT_POINT => end_x != start_x && end_y < start_y,
        _ => not_reached(),
    }
}

/// The offsets of two corners of a tile.
type Corners = [TileIndexDiffC; 2];
/// `flip_style_direction`.
const FLIP_STYLE_DIRECTION: [Style; 6] = [
    Style::HT_DIR_X,
    Style::HT_DIR_Y,
    Style::HT_DIR_HL,
    Style::HT_DIR_HU,
    Style::HT_DIR_VR,
    Style::HT_DIR_VL,
];
/// The northern, western, eastern and southern corner of a tile.
const N: TileIndexDiffC = TileIndexDiffC { x: 0, y: 0 };
const W: TileIndexDiffC = TileIndexDiffC { x: 1, y: 0 };
const E: TileIndexDiffC = TileIndexDiffC { x: 0, y: 1 };
const S: TileIndexDiffC = TileIndexDiffC { x: 1, y: 1 };
/// `start_heightdiff_line_by_dir`.
const START_HEIGHTDIFF_LINE_BY_DIR: [Corners; 6] = [
    [W, S], // HT_DIR_X
    [E, S], // HT_DIR_Y
    [W, N], // HT_DIR_HU
    [W, S], // HT_DIR_HL
    [W, S], // HT_DIR_VL
    [E, S], // HT_DIR_VR
];
/// `end_heightdiff_line_by_dir`.
const END_HEIGHTDIFF_LINE_BY_DIR: [Corners; 6] = [
    [E, N], // HT_DIR_X
    [W, N], // HT_DIR_Y
    [E, N], // HT_DIR_HU
    [S, E], // HT_DIR_HL
    [W, N], // HT_DIR_VL
    [N, E], // HT_DIR_VR
];

/// `CalcHeightdiff`: calculates height difference between one tile and another. Multiplies the
/// result to suit the standard given by [`TILE_HEIGHT_STEP`].
///
/// To correctly get the height difference we need the direction we are dragging in, as well as
/// with what kind of tool we are dragging. For example a horizontal autorail tool that starts in
/// bottom and ends at the top of a tile will need the maximum of SW, S and SE, N corners
/// respectively. This is handled by the lookup tables above. See `_tileoffs_by_dir` in `map.cpp`
/// for the direction enums if you can't figure out the values yourself.
///
/// `style` is the highlighting style of the drag. This includes direction and style (autorail,
/// rect, etc.). `distance` is the number of tiles dragged, important for horizontal/vertical
/// drags, ignored for others. Returns the height difference between two tiles. The tile
/// measurement tool utilizes this value in its tooltip.
fn calc_heightdiff(
    world: &World<'_>,
    style: Style,
    distance: u32,
    mut start_tile: TileIndex,
    mut end_tile: TileIndex,
) -> i32 {
    let map = world.dimensions;
    let swap = swap_direction(map, style, start_tile, end_tile);

    if start_tile == end_tile {
        return 0;
    }
    if swap {
        (start_tile, end_tile) = (end_tile, start_tile);
    }

    // Start height and end height.
    let (mut h0, mut h1) = match style & Style::HT_DRAG_MASK {
        kind @ (Style::HT_RECT | Style::HT_POINT) => {
            if kind == Style::HT_RECT {
                // In the case of an area we can determine whether we were dragging south or east
                // by checking the X-coordinates of the tiles
                if map.tile_x(end_tile) > map.tile_x(start_tile) {
                    // Dragging south does not need to change the start tile.
                    end_tile = map.tile_add_by_dir(end_tile, Direction::DIR_S);
                } else {
                    // Dragging east.
                    start_tile = map.tile_add_by_dir(start_tile, Direction::DIR_SW);
                    end_tile = map.tile_add_by_dir(end_tile, Direction::DIR_SE);
                }
            }
            (world.tile_height(start_tile), world.tile_height(end_tile))
        }
        _ => {
            // All other types, this is mostly only line/autorail
            let odd = !distance.is_multiple_of(2); // we're only interested if the distance is even or uneven
            let mut style = style & Style::HT_DIR_MASK;
            native_assert!(style.to_underlying() < Style::HT_DIR_END.to_underlying());

            // To handle autorail, we do some magic to be able to use a lookup table.
            // Firstly if we drag the other way around, we switch start&end, and if needed also
            // flip the drag-position. Eg if it was on the left, and the distance is even that
            // means the end, which is now the start is on the right
            if swap && !odd {
                style = FLIP_STYLE_DIRECTION[usize::from(style.to_underlying())];
            }

            // Helps calculating the height at one side of the line.
            let get_height = |tile, heightdiffs: Corners| {
                let [first, second] = heightdiffs.map(|diff| {
                    world.tile_height(map.tile_add(tile, map.to_tile_index_diff(diff)))
                });
                first.max(second)
            };

            // Use lookup table for start-tile based on HighLightStyle direction
            let line = START_HEIGHTDIFF_LINE_BY_DIR[usize::from(style.to_underlying())];
            let start = get_height(start_tile, line);

            // Use lookup table for end-tile based on HighLightStyle direction
            // flip around side (lower/upper, left/right) based on distance
            if !odd {
                style = FLIP_STYLE_DIRECTION[usize::from(style.to_underlying())];
            }
            let line = END_HEIGHTDIFF_LINE_BY_DIR[usize::from(style.to_underlying())];
            (start, get_height(end_tile, line))
        }
    };

    if swap {
        (h0, h1) = (h1, h0);
    }
    (h1 - h0) * TILE_HEIGHT_STEP
}

/// `CheckUnderflow`: check for underflowing the map. `test` is the variable to test for
/// underflowing, `other` the other variable to update to keep the line, and `mult` the constant to
/// multiply the difference by for `other`.
const fn check_underflow(test: &mut i32, other: &mut i32, mult: i32) {
    if *test >= 0 {
        return;
    }

    *other += mult * *test;
    *test = 0;
}

/// `CheckOverflow`: check for overflowing the map. `test` is the variable to test for
/// overflowing, `other` the other variable to update to keep the line, `max` the maximum value
/// for the `test` variable, and `mult` the constant to multiply the difference by for `other`.
const fn check_overflow(test: &mut i32, other: &mut i32, max: i32, mult: i32) {
    if *test <= max {
        return;
    }

    *other += mult * (*test - max);
    *test = max;
}

/// Bring the end of a line back to the map, along the line.
fn keep_on_map(world: &World<'_>, x: &mut i32, y: &mut i32, mult: i32) {
    let max_x = world.dimensions.max_x().cast_signed();
    let max_y = Map::max_y(world.size_y()).cast_signed();

    // Make sure we do not overflow the map!
    check_underflow(x, y, mult);
    check_underflow(y, x, mult);
    check_overflow(x, y, (max_x - 1) * SIZE, mult);
    check_overflow(y, x, (max_y - 1) * SIZE, mult);
    native_assert!(*x >= 0 && *y >= 0 && *x <= max_x * SIZE && *y <= max_y * SIZE);
}

/// The lower half of a tile's rail along the screen's X axis where a place is there, else the
/// upper.
const fn horizontal_half(x: i32, y: i32) -> Style {
    if (x & UNIT_MASK) + (y & UNIT_MASK) >= SIZE {
        Style::HT_DIR_HL
    } else {
        Style::HT_DIR_HU
    }
}

/// The left half of a tile's rail along the screen's Y axis where a place is there, else the
/// right.
const fn vertical_half(x: i32, y: i32) -> Style {
    if (x & UNIT_MASK) > (y & UNIT_MASK) {
        Style::HT_DIR_VL
    } else {
        Style::HT_DIR_VR
    }
}

/// The end of a rail or signal drag, and the style of its line.
struct Line {
    end: Point,
    style: Style,
}

/// The line of one of the first four rail buttons, which 'force' a selection direction.
fn forced_line(world: &World<'_>, method: Method, mut end: Point) -> Line {
    let (selstart, selend) = (THD.selstart(), THD.selend());
    let dx = selstart.x - (selend.x & !UNIT_MASK);
    let dy = selstart.y - (selend.y & !UNIT_MASK);
    let raw_dx = selstart.x - selend.x;
    let raw_dy = selstart.y - selend.y;

    let direction = match method {
        Method::VPM_FIX_X => {
            end.x = selstart.x;
            Style::HT_DIR_Y
        }
        Method::VPM_FIX_Y => {
            end.y = selstart.y;
            Style::HT_DIR_X
        }
        // We are on a straight horizontal line. Determine the 'rail' to build based the sub tile
        // location.
        Method::VPM_FIX_HORIZONTAL if dx == -dy => horizontal_half(end.x, end.y),
        Method::VPM_FIX_HORIZONTAL => {
            // We are not on a straight line. Determine the rail to build based on whether we are
            // above or below it.
            let above = dx + dy >= SIZE;

            // Calculate where a horizontal line through the start point and a vertical line from
            // the selected end point intersect and use that point as the end point.
            let offset = (raw_dx - raw_dy) / 2;
            end.x = selstart.x - (offset & !UNIT_MASK);
            end.y = selstart.y + (offset & !UNIT_MASK);

            // 'Build' the last half rail tile if needed
            if (offset & UNIT_MASK) > SIZE / 2 {
                if above {
                    end.x -= SIZE;
                } else {
                    end.y += SIZE;
                }
            }

            keep_on_map(world, &mut end.x, &mut end.y, 1);
            if above {
                Style::HT_DIR_HU
            } else {
                Style::HT_DIR_HL
            }
        }
        // We are on a straight vertical line. Determine the 'rail' to build based the sub tile
        // location.
        Method::VPM_FIX_VERTICAL if dx == dy => vertical_half(end.x, end.y),
        Method::VPM_FIX_VERTICAL => {
            // We are not on a straight line. Determine the rail to build based on whether we are
            // left or right from it.
            let left = dx < dy;

            // Calculate where a vertical line through the start point and a horizontal line from
            // the selected end point intersect and use that point as the end point.
            let offset = (raw_dx + raw_dy + SIZE) / 2;
            end.x = selstart.x - (offset & !UNIT_MASK);
            end.y = selstart.y - (offset & !UNIT_MASK);

            // 'Build' the last half rail tile if needed
            if (offset & UNIT_MASK) > SIZE / 2 {
                if left {
                    end.y -= SIZE;
                } else {
                    end.x -= SIZE;
                }
            }

            keep_on_map(world, &mut end.x, &mut end.y, -1);
            if left {
                Style::HT_DIR_VL
            } else {
                Style::HT_DIR_VR
            }
        }
        _ => not_reached(),
    };
    Line {
        end,
        style: Style::HT_LINE.with(direction),
    }
}

/// The line of a drag that is neither along an axis nor within one tile. `w` and `h` are the
/// extent of the drag on the axes, in units of a tile's size.
fn complicated_direction(mut end: Point, w: i32, h: i32) -> Line {
    let d = w - h;
    let selend = THD.selend();
    THD.set_selend(Point {
        x: selend.x & !UNIT_MASK,
        y: selend.y & !UNIT_MASK,
    });
    let selstart = THD.selstart();

    // four cases.
    let direction = match (end.x > selstart.x, end.y > selstart.y) {
        // south
        (true, true) if d == 0 => vertical_half(end.x, end.y),
        (true, true) if d >= 0 => {
            end.x = selstart.x + h;
            Style::HT_DIR_VL
        }
        (true, true) => {
            end.y = selstart.y + w;
            Style::HT_DIR_VR
        }
        // west
        (true, false) if d == 0 => horizontal_half(end.x, end.y),
        (true, false) if d >= 0 => {
            end.x = selstart.x + h;
            Style::HT_DIR_HL
        }
        (true, false) => {
            end.y = selstart.y - w;
            Style::HT_DIR_HU
        }
        // east
        (false, true) if d == 0 => horizontal_half(end.x, end.y),
        (false, true) if d >= 0 => {
            end.x = selstart.x - h;
            Style::HT_DIR_HU
        }
        (false, true) => {
            end.y = selstart.y + w;
            Style::HT_DIR_HL
        }
        // north
        (false, false) if d == 0 => vertical_half(end.x, end.y),
        (false, false) if d >= 0 => {
            end.x = selstart.x - h;
            Style::HT_DIR_VR
        }
        (false, false) => {
            end.y = selstart.y - w;
            Style::HT_DIR_VL
        }
    };
    Line {
        end,
        style: Style::HT_LINE.with(direction),
    }
}

/// The line of autorail, or of signals.
fn free_line(map: Map, method: Method, mut end: Point) -> Line {
    let (selstart, selend) = (THD.selstart(), THD.selend());
    let dx = selstart.x - (selend.x & !UNIT_MASK);
    let dy = selstart.y - (selend.y & !UNIT_MASK);
    let w = dx.abs() + SIZE;
    let h = dy.abs() + SIZE;

    let direction = if tile_at(map, selstart.x, selstart.y) == tile_at(map, end.x, end.y) {
        // check if we're only within one tile
        let style = if method.any(Method::VPM_RAILDIRS) {
            get_autorail_ht(end.x, end.y)
        } else {
            // rect for autosignals on one tile
            Style::HT_RECT
        };
        return Line { end, style };
    } else if h == SIZE {
        // Is this in X direction?
        end.y = selstart.y;
        if dx == SIZE {
            check_2x1_autorail(3) // 2x1 special handling
        } else if dx == -SIZE {
            check_2x1_autorail(2)
        } else {
            Style::HT_DIR_X
        }
    } else if w == SIZE {
        // Or Y direction?
        end.x = selstart.x;
        if dy == SIZE {
            check_2x1_autorail(1) // 2x1 special handling
        } else if dy == -SIZE {
            check_2x1_autorail(0) // 2x1 other direction
        } else {
            Style::HT_DIR_Y
        }
    } else if w > h * 2 {
        // still count as x dir?
        end.y = selstart.y;
        Style::HT_DIR_X
    } else if h > w * 2 {
        // still count as y dir?
        end.x = selstart.x;
        Style::HT_DIR_Y
    } else {
        return complicated_direction(end, w, h);
    };
    Line {
        end,
        style: Style::HT_LINE.with(direction),
    }
}

/// `CalcRaildirsDrawstyle`: while dragging
fn calc_raildirs_drawstyle(x: i32, y: i32, method: Method) {
    const DIRS: Method = Method::VPM_RAILDIRS.with(Method::VPM_SIGNALDIRS);
    let world = World::new(shared());
    let map = world.dimensions;

    let forced = method.without(DIRS);
    let Line { end, style } = if forced == Method::VPM_X_OR_Y {
        // complicated direction
        free_line(map, method, Point { x, y })
    } else {
        // We 'force' a selection direction; first four rail buttons.
        forced_line(&world, forced, Point { x, y })
    };

    if settings_client().gui.measure_tooltip.get() {
        let selstart = THD.selstart();
        let t0 = tile_at(map, selstart.x, selstart.y);
        let t1 = tile_at(map, end.x, end.y);
        let mut distance = map.distance_manhattan(t0, t1).wrapping_add(1);

        if distance == 1 {
            hide_measurement_tooltips();
        } else {
            let heightdiff = calc_heightdiff(&world, style, distance, t0, t1);
            // If we are showing a tooltip for horizontal or vertical drags, 2 tiles have a length
            // of 1. To bias towards the ceiling we add one before division. It feels more natural
            // to count 3 lengths as 2
            let direction = style & Style::HT_DIR_MASK;
            if direction != Style::HT_DIR_X && direction != Style::HT_DIR_Y {
                distance = ceil_div(distance, 2);
            }

            show_length(distance, heightdiff);
        }
    }

    THD.set_selend(end);
    THD.set_next_drawstyle(style);
}

/// `(_thd.sizelimit - 1) * TILE_SIZE`, which the original stores as `int`.
fn size_limit() -> i32 {
    (i32::from(THD.sizelimit()) - 1) * SIZE
}

/// Show the length of a drag along one axis, whose style is `style`.
fn measure_single_direction(style: Style, start: Point, end: Point) {
    if !settings_client().gui.measure_tooltip.get() {
        return;
    }
    let world = World::new(shared());
    let map = world.dimensions;
    let t0 = tile_at(map, start.x, start.y);
    let t1 = tile_at(map, end.x, end.y);
    let distance = map.distance_manhattan(t0, t1).wrapping_add(1);

    if distance == 1 {
        hide_measurement_tooltips();
    } else {
        /* With current code passing a HT_LINE style to calculate the height
         * difference is enough. However if/when a point-tool is created
         * with this method, function should be called with new_style (below)
         * instead of HT_LINE | style case HT_POINT is handled specially
         * new_style := (_thd.next_drawstyle & HT_RECT) ? HT_LINE | style : _thd.next_drawstyle; */
        let heightdiff = calc_heightdiff(&world, Style::HT_LINE.with(style), 0, t0, t1);
        show_length(distance, heightdiff);
    }
}

/// The size of the "area" of the diagonal dragged selection, or none for one that is shown as a
/// straight one.
///
/// We assume the area is the number of tiles along the X edge and the number of tiles along the Y
/// edge. However, multiplying these two numbers does not give the exact number of tiles; basically
/// we are counting the black squares on a chess board and ignore the white ones to make the tile
/// counts at the edges match up. There is no other way to make a proper count though.
fn diagonal_area(map: Map, t0: TileIndex, t1: TileIndex) -> Option<(u32, u32)> {
    // First convert to the rotated coordinate system.
    let dist_x = map.tile_x(t0).cast_signed() - map.tile_x(t1).cast_signed();
    let dist_y = map.tile_y(t0).cast_signed() - map.tile_y(t1).cast_signed();

    // Now determine the size along the edge, but due to the chess board principle this counts
    // double.
    let along = |max: i32| ((max + if max > 0 { 2 } else { -2 }).abs() / 2).cast_unsigned();
    let a_max = along(dist_x + dist_y);
    let b_max = along(dist_y - dist_x);

    // We get a 1x1 on normal 2x1 rectangles, due to it being a seen as two sides. As the result
    // for actual building will be the same as non-diagonal dragging revert to that behaviour to
    // give it a more normally looking size.
    (a_max != 1 || b_max != 1).then_some((a_max, b_max))
}

/// Show the size of an area.
fn measure_area(start: Point, end: Point) {
    if !settings_client().gui.measure_tooltip.get() {
        return;
    }
    let world = World::new(shared());
    let map = world.dimensions;
    let t0 = tile_at(map, start.x, start.y);
    let t1 = tile_at(map, end.x, end.y);
    let mut dx = delta(map.tile_x(t0), map.tile_x(t1)) + 1;
    let mut dy = delta(map.tile_y(t0), map.tile_y(t1)) + 1;

    // If dragging an area (eg dynamite tool) and it is actually a single row/column, change the
    // type to 'line' to get proper calculation for height
    let mut style = THD.next_drawstyle();
    if THD.is_dragging_diagonal() {
        if let Some(area) = diagonal_area(map, t0, t1) {
            (dx, dy) = area;
        }
    } else if style.any(Style::HT_RECT) {
        if dx == 1 {
            style = Style::HT_LINE.with(Style::HT_DIR_Y);
        } else if dy == 1 {
            style = Style::HT_LINE.with(Style::HT_DIR_X);
        }
    }

    if dx != 1 || dy != 1 {
        let heightdiff = calc_heightdiff(&world, style, 0, t0, t1);

        let corners = u32::from(style.any(Style::HT_POINT));
        dx -= corners;
        dy -= corners;

        if heightdiff == 0 {
            show_measurement_tooltips(STR_MEASURE_AREA, &[number(dx), number(dy)]);
        } else {
            show_measurement_tooltips(
                STR_MEASURE_AREA_HEIGHTDIFF,
                &[number(dx), number(dy), signed_number(heightdiff)],
            );
        }
    }
}

/// `VpSelectTilesWithMethod`: selects tiles while dragging. `x` and `y` are the coordinates of the
/// end of the selection, and `method` modifies the way tiles are selected.
#[inline(never)] // Callgrind names it.
fn vp_select_tiles_with_method(mut x: i32, mut y: i32, method: Method) {
    if x == -1 {
        THD.set_selend(Point {
            x: -1,
            y: THD.selend().y,
        });
        return;
    }

    // Special handling of drag in any (8-way) direction
    if method.any(Method::VPM_RAILDIRS.with(Method::VPM_SIGNALDIRS)) {
        THD.set_selend(Point { x, y });
        calc_raildirs_drawstyle(x, y, method);
        return;
    }

    // Needed so level-land is placed correctly
    if THD.next_drawstyle() & Style::HT_DRAG_MASK == Style::HT_POINT {
        x += SIZE / 2;
        y += SIZE / 2;
    }

    let start = THD.selstart();
    let limited = |end: Point, limit: i32| Point {
        x: start.x + clamp(end.x - start.x, -limit, limit),
        y: start.y + clamp(end.y - start.y, -limit, limit),
    };
    // Along one axis, no farther than a limit that is not 0.
    let single_direction = |style: Style, end: Point, limit: i32| {
        let end = if limit > 0 { limited(end, limit) } else { end };
        measure_single_direction(style, start, end);
        end
    };
    let along_x = Point { x, y: start.y };
    let along_y = Point { x: start.x, y };

    let end = match method {
        // drag in X or Y direction
        Method::VPM_X_OR_Y if (start.y - y).abs() < (start.x - x).abs() => {
            single_direction(Style::HT_DIR_X, along_x, 0)
        }
        // drag in Y direction
        Method::VPM_X_OR_Y | Method::VPM_FIX_X => single_direction(Style::HT_DIR_Y, along_y, 0),
        // Drag in X direction (limited size).
        Method::VPM_X_LIMITED => single_direction(Style::HT_DIR_Y, along_y, size_limit()),
        // Drag in Y direction (limited size).
        Method::VPM_Y_LIMITED => single_direction(Style::HT_DIR_X, along_x, size_limit()),
        // drag in X direction
        Method::VPM_FIX_Y => single_direction(Style::HT_DIR_X, along_x, 0),
        // Drag an X by Y constrained rect area.
        Method::VPM_X_AND_Y_LIMITED => {
            let end = limited(Point { x, y }, size_limit());
            measure_area(start, end);
            end
        }
        // drag an X by Y area
        Method::VPM_X_AND_Y => {
            let end = Point { x, y };
            measure_area(start, end);
            end
        }
        _ => not_reached(),
    };

    THD.set_selend(end);
}

/// `VpSelectTilesWithMethod`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vp_select_tiles_with_method(x: i32, y: i32, method: u8) {
    vp_select_tiles_with_method(x, y, Method::from_underlying(method));
}

/// `VpSetPresizeRange`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vp_set_presize_range(from: u32, to: u32) {
    vp_set_presize_range(TileIndex::from_base(from), TileIndex::from_base(to));
}

#[cfg(test)]
mod tests {
    use super::super::highlight::THD;
    use super::super::placing::set_tile_fract_coords;
    use super::super::testing::{bind_window_openers, install_map, take_tip};
    use super::{Method, SIZE, Style, UNIT_MASK, vp_select_tiles_with_method};
    use crate::geometry_type::Point;
    use crate::gfx_func::screen::set_ctrl_and_left_button;
    use crate::math::clamp;
    use crate::oracle;
    use crate::services_assert::isolate_test;
    use crate::settings_type::settings_client;
    use crate::table::strings::{
        STR_MEASURE_AREA, STR_MEASURE_AREA_HEIGHTDIFF, STR_MEASURE_LENGTH,
        STR_MEASURE_LENGTH_HEIGHTDIFF,
    };
    use crate::window_func::testing::{Effect, take};

    /// A drag of `tools/oracle-recipes/viewport_drag.patch`.
    struct Kind {
        name: &'static str,
        method: Method,
        next_drawstyle: Style,
        sizelimit: u8,
        diagonal: bool,
    }
    const fn kind(name: &'static str, method: Method, next_drawstyle: Style) -> Kind {
        Kind {
            name,
            method,
            next_drawstyle,
            sizelimit: 0,
            diagonal: false,
        }
    }
    const fn rail(name: &'static str, method: Method) -> Kind {
        kind(name, method.with(Method::VPM_RAILDIRS), Style::HT_LINE)
    }
    const KINDS: [Kind; 16] = [
        kind("x_or_y", Method::VPM_X_OR_Y, Style::HT_RECT),
        kind("fix_x", Method::VPM_FIX_X, Style::HT_RECT),
        kind("fix_y", Method::VPM_FIX_Y, Style::HT_RECT),
        kind("area", Method::VPM_X_AND_Y, Style::HT_RECT),
        kind("area_of_corners", Method::VPM_X_AND_Y, Style::HT_POINT),
        Kind {
            diagonal: true,
            ..kind("diagonal_area", Method::VPM_X_AND_Y, Style::HT_RECT)
        },
        Kind {
            diagonal: true,
            ..kind(
                "diagonal_area_of_corners",
                Method::VPM_X_AND_Y,
                Style::HT_POINT,
            )
        },
        Kind {
            sizelimit: 4,
            ..kind("limited_area", Method::VPM_X_AND_Y_LIMITED, Style::HT_RECT)
        },
        Kind {
            sizelimit: 5,
            ..kind("x_limited", Method::VPM_X_LIMITED, Style::HT_RECT)
        },
        Kind {
            sizelimit: 255,
            ..kind("y_unlimited", Method::VPM_Y_LIMITED, Style::HT_RECT)
        },
        rail("rail_along_y", Method::VPM_FIX_X),
        rail("rail_along_x", Method::VPM_FIX_Y),
        rail("rail_horizontal", Method::VPM_FIX_HORIZONTAL),
        rail("rail_vertical", Method::VPM_FIX_VERTICAL),
        kind("autorail", Method::VPM_RAILDIRS, Style::HT_RAIL),
        kind("signals", Method::VPM_SIGNALDIRS, Style::HT_RECT),
    ];
    const STARTS: [Point; 6] = [
        Point { x: 500, y: 500 },
        Point { x: 507, y: 505 },
        Point { x: 21, y: 27 },
        Point { x: 24, y: 1003 },
        Point { x: 1003, y: 40 },
        Point { x: 1007, y: 1000 },
    ];

    /// What the original shows of the tip since the drag began: 0 for no call, 1 for closing it,
    /// else 2 to 5 for the text, and its numbers.
    fn tip() -> Vec<i64> {
        let closed = !take().is_empty();
        let Some(text) = take_tip() else {
            return vec![closed.into()];
        };
        // The text's number, then each parameter's, in hexadecimal after a character that says
        // what follows.
        let mut numbers = text.split(|&byte| byte == 0x1E).map(|part| {
            let digits: String = part
                .iter()
                .filter(|byte| byte.is_ascii())
                .map(|&byte| char::from(byte))
                .collect();
            u64::from_str_radix(&digits, 16).expect("a number")
        });
        let id = numbers.next().expect("the text");
        let kind = [
            STR_MEASURE_LENGTH,
            STR_MEASURE_AREA,
            STR_MEASURE_LENGTH_HEIGHTDIFF,
            STR_MEASURE_AREA_HEIGHTDIFF,
        ]
        .iter()
        .position(|text| u64::from(text.base()) == id)
        .expect("a text of the tip");
        let kind = i64::try_from(kind + 2).expect("a small number");
        std::iter::once(kind)
            .chain(numbers.map(u64::cast_signed))
            .collect()
    }

    /// One drag, begun as `VpStartPlaceSizing` and the window begin it: where it ends, the style
    /// and the tip.
    fn drag(kind: &Kind, from: Point, to: Point) -> Vec<i64> {
        let centre = if kind.method.to_underlying() <= 2 {
            SIZE / 2
        } else {
            0
        };
        let start = Point {
            x: (from.x & !UNIT_MASK) + centre,
            y: (from.y & !UNIT_MASK) + centre,
        };
        set_tile_fract_coords(Point {
            x: from.x & UNIT_MASK,
            y: from.y & UNIT_MASK,
        });
        THD.set_selstart(start);
        THD.set_selend(start);
        THD.set_next_drawstyle(kind.next_drawstyle);
        THD.set_place_mode(if kind.diagonal {
            Style::HT_SPECIAL.with(Style::HT_DIAGONAL)
        } else {
            Style::HT_SPECIAL
        });
        THD.set_sizelimit(kind.sizelimit);
        set_ctrl_and_left_button(kind.diagonal, true);

        vp_select_tiles_with_method(to.x, to.y, kind.method);

        let selend = THD.selend();
        let style = THD.next_drawstyle().to_underlying();
        [selend.x.into(), selend.y.into(), style.into()]
            .into_iter()
            .chain(tip())
            .collect()
    }

    fn words(values: &[i64]) -> String {
        let values: Vec<String> = values.iter().map(i64::to_string).collect();
        values.join(" ")
    }

    /// Every method ends a drag where the original does, with its style and its tip: from several
    /// places in a tile, in all directions, and at the edges of the map.
    #[test]
    fn each_method_selects_as_the_original() {
        isolate_test!(isolate_test_record);
        // The heights of `Map::Allocate` in the recipe.
        install_map(|tile| {
            let height = tile * 7 + (tile >> 6) * 5 + tile * tile / 11;
            u8::try_from(height % 6).expect("a small height")
        });
        bind_window_openers();
        settings_client().gui.measure_tooltip.set(true);
        assert_eq!(take(), Vec::<Effect>::new());

        let oracle = oracle::parse(include_str!("drag-oracle.txt"));
        let mut dense = Vec::new();
        for kind in &KINDS {
            let mut rows = Vec::new();
            for from in STARTS {
                for i in [7, 16, 29, 170] {
                    let ends = [(i, i / 3), (-i, i / 3), (i, -i / 2), (-i, -i / 2)];
                    let ends = ends.map(|(x, y)| {
                        let to = Point {
                            x: clamp(from.x + x, 16, 62 * 16 + 15),
                            y: clamp(from.y + y, 16, 62 * 16 + 15),
                        };
                        words(&drag(kind, from, to))
                    });
                    rows.push((format!("{from:?} by {i}"), ends.join(" , ")));
                }
                let mut hash = 14_695_981_039_346_656_037_u64;
                for x in (16..63 * 16).step_by(13) {
                    for y in (16..63 * 16).step_by(13) {
                        for value in drag(kind, from, Point { x, y }) {
                            hash = (hash ^ value.cast_unsigned()).wrapping_mul(1_099_511_628_211);
                        }
                    }
                }
                dense.push((
                    format!("{} from {from:?}", kind.name),
                    format!("{hash:016x}"),
                ));
            }
            assert_eq!(oracle::check(&oracle, kind.name, rows), 24, "{}", kind.name);
        }
        assert_eq!(oracle::check(&oracle, "dense", dense), 96);
    }
}
