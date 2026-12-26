/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing the selection of tiles: the tiles under a tool, the coverage of a station or a town,
//! and the zones of local authorities.

use super::sprites::{FoundationPart, ViewportDrawer};
use super::with_drawer;
use crate::base_station_base::BaseStation;
use crate::company_func::current_company;
use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::gfx_type::{PaletteID, SpriteID};
use crate::map_func::World;
use crate::math::{delta, is_inside_bs};
use crate::raw_field::read_field;
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::settings_game;
use crate::slope_func::{
    get_halftile_slope_corner, is_halftile_slope, is_steep_slope, opposite_corner,
    remove_halftile_slope, slope_to_sprite_offset, slope_with_one_corner_raised,
    slope_with_three_corners_raised,
};
use crate::slope_type::{Corner, Slope};
use crate::sprites::{
    PAL_NONE, PALETTE_CRASH, PALETTE_SEL_TILE_BLUE, PALETTE_SEL_TILE_RED,
    PALETTE_TILE_RED_PULSATING, SPR_AUTORAIL_BASE, SPR_DOT, SPR_HALFTILE_SELECTION_DOWN,
    SPR_HALFTILE_SELECTION_FLAT, SPR_HALFTILE_SELECTION_UP, SPR_SELECT_TILE,
};
use crate::station::tile_is_in_catchment;
use crate::table::autorail::AUTORAIL_TILEH_SPRITE;
use crate::tile_cmd::TileInfo;
use crate::tile_type::{TILE_HEIGHT, TileIndex, TileType};
use crate::tilehighlight_type::{HighLightStyle, TileHighlightData};
use crate::town::spatial::{closest_town_from_tile_in, nearest_shown_town, shows_local_authority};
use crate::town::{Town, record, stations_near};

/// `_thd`. The windows and the tools of `viewport.cpp` read and write it in place.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_thd")]
static THD: GameState<TileHighlightData> = GameState::new(TileHighlightData::new());

/// Declare the selected station, waypoint or town of a highlight under its C++ name. C++ sets
/// each to a live record or null, and clears it before the record goes.
macro_rules! highlighted {
    ($($(#[$doc:meta])* $name:ident ($cpp:literal): $record:ty;)+) => {$(
        $(#[$doc])*
        #[expect(unsafe_code, reason = "exports the storage under its C++ name")]
        #[unsafe(export_name = $cpp)]
        static $name: GameState<*mut $record> = GameState::new(std::ptr::null_mut());
    )+};
}
highlighted! {
    /// Currently selected station for coverage area highlight
    HIGHLIGHT_STATION ("_viewport_highlight_station"): BaseStation;
    /// Currently selected station for rectangle highlight
    HIGHLIGHT_STATION_RECT ("_viewport_highlight_station_rect"): BaseStation;
    /// Currently selected waypoint for coverage area highlight
    HIGHLIGHT_WAYPOINT ("_viewport_highlight_waypoint"): BaseStation;
    /// Currently selected waypoint for rectangle highlight
    HIGHLIGHT_WAYPOINT_RECT ("_viewport_highlight_waypoint_rect"): BaseStation;
    /// Currently selected town for coverage area highlight
    HIGHLIGHT_TOWN ("_viewport_highlight_town"): Town;
}

/// The selected record of a highlight, or `None`.
#[expect(unsafe_code, reason = "loads one of the module's statics")]
fn selected<T>(highlight: &GameState<*mut T>) -> Option<*mut T> {
    // SAFETY: The contract of `viewport`; one load.
    let record = unsafe { highlight.get().read() };
    (!record.is_null()).then_some(record)
}

/// `IsInsideBS`, whose signed arguments the original converts to `size_t`.
#[expect(clippy::cast_sign_loss, reason = "the original's conversion")]
const fn is_inside(x: i32, base: i32, size: i32) -> bool {
    is_inside_bs(x as usize, base as usize, size as usize)
}

/// `IsInRangeInclusive`: check if the parameter "check" is inside the interval between begin and
/// end, including both begin and end.
///
/// Whether `begin` or `end` is the biggest does not matter.
/// This method will account for that.
const fn is_in_range_inclusive(mut begin: i32, mut end: i32, check: i32) -> bool {
    if begin > end {
        (begin, end) = (end, begin);
    }
    begin <= check && check <= end
}

/// `IsInsideRotatedRectangle`: checks whether a point is inside the selected a diagonal rectangle
/// given by `_thd.size` and `_thd.pos`.
#[expect(unsafe_code, reason = "field-sized loads of the module's static")]
fn is_inside_rotated_rectangle(x: i32, y: i32) -> bool {
    let (size, pos): (Point, Point) = (read_field!(THD.get(), size), read_field!(THD.get(), pos));
    let dist_a = size.x.wrapping_add(size.y); // Rotated coordinate system for selected rectangle.
    let dist_b = size.x.wrapping_sub(size.y); // We don't have to divide by 2. It's all relative!
    // Rotated coordinate system for the point under scrutiny.
    let (dx, dy) = (x.wrapping_sub(pos.x), y.wrapping_sub(pos.y));
    let a = dx.wrapping_add(dy);
    let b = dx.wrapping_sub(dy);

    // Check if a and b are between 0 and dist_a or dist_b respectively.
    is_in_range_inclusive(dist_a, 0, a) && is_in_range_inclusive(dist_b, 0, b)
}

/// `IsPartOfAutoLine`.
#[expect(unsafe_code, reason = "field-sized loads of the module's static")]
fn is_part_of_auto_line(px: i32, py: i32) -> bool {
    let selstart: Point = read_field!(THD.get(), selstart);
    let drawstyle = read_field!(THD.get(), drawstyle);
    let px = px.wrapping_sub(selstart.x);
    let py = py.wrapping_sub(selstart.y);

    if drawstyle & HighLightStyle::HT_DRAG_MASK != HighLightStyle::HT_LINE {
        return false;
    }

    let across = py.wrapping_neg();
    match drawstyle & HighLightStyle::HT_DIR_MASK {
        HighLightStyle::HT_DIR_X => py == 0, // x direction
        HighLightStyle::HT_DIR_Y => px == 0, // y direction
        HighLightStyle::HT_DIR_HU => px == across || px == across.wrapping_sub(16), // horizontal upper
        HighLightStyle::HT_DIR_HL => px == across || px == across.wrapping_add(16), // horizontal lower
        HighLightStyle::HT_DIR_VL => px == py || px == py.wrapping_add(16),         // vertical left
        HighLightStyle::HT_DIR_VR => px == py || px == py.wrapping_sub(16), // vertical right
        _ => not_reached(),
    }
}

/// `_autorail_type`: `[direction][side]`
const AUTORAIL_TYPE: [[HighLightStyle; 2]; 6] = [
    [HighLightStyle::HT_DIR_X, HighLightStyle::HT_DIR_X],
    [HighLightStyle::HT_DIR_Y, HighLightStyle::HT_DIR_Y],
    [HighLightStyle::HT_DIR_HU, HighLightStyle::HT_DIR_HL],
    [HighLightStyle::HT_DIR_HL, HighLightStyle::HT_DIR_HU],
    [HighLightStyle::HT_DIR_VL, HighLightStyle::HT_DIR_VR],
    [HighLightStyle::HT_DIR_VR, HighLightStyle::HT_DIR_VL],
];

/// `TileHighlightType`: the highlight of a tile in a coverage area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TileHighlightType {
    /// `THT_NONE`.
    None,
    /// `THT_WHITE`.
    White,
    /// `THT_BLUE`.
    Blue,
    /// `THT_RED`.
    Red,
}

/// `TILE_HEIGHT`, as the `int` the sums with it are stored to.
const HEIGHT: i32 = TILE_HEIGHT.cast_signed();

impl ViewportDrawer {
    /// `DrawTileSelectionRect`: draws a selection rectangle on a tile.
    fn draw_tile_selection_rect(&mut self, world: &World<'_>, ti: &TileInfo, pal: PaletteID) {
        if !world.is_valid_tile(ti.tile) {
            return;
        }

        let sel;
        if is_halftile_slope(ti.tileh) {
            let halftile_corner = get_halftile_slope_corner(ti.tileh);
            let sel2 =
                SPR_HALFTILE_SELECTION_FLAT + SpriteID::from(halftile_corner.to_underlying());
            self.draw_selection_sprite(
                sel2,
                pal,
                ti.position(),
                7 + HEIGHT,
                FoundationPart::FOUNDATION_PART_HALFTILE,
            );

            let opposite_corner = opposite_corner(halftile_corner);
            let base = if is_steep_slope(ti.tileh) {
                SPR_HALFTILE_SELECTION_DOWN
            } else if ti.tileh & slope_with_one_corner_raised(opposite_corner) != Slope::SLOPE_FLAT
            {
                SPR_HALFTILE_SELECTION_UP
            } else {
                SPR_HALFTILE_SELECTION_FLAT
            };
            sel = base + SpriteID::from(opposite_corner.to_underlying());
        } else {
            sel = SPR_SELECT_TILE + slope_to_sprite_offset(ti.tileh);
        }
        self.draw_selection_sprite(
            sel,
            pal,
            ti.position(),
            7,
            FoundationPart::FOUNDATION_PART_NORMAL,
        );
    }

    /// `DrawAutorailSelection`: draws autorail highlights. `autorail_type` is the offset into
    /// `_AutorailTilehSprite[][]`.
    #[expect(unsafe_code, reason = "a field-sized load of the module's static")]
    fn draw_autorail_selection(&mut self, ti: &TileInfo, autorail_type: HighLightStyle) {
        /// The direction that is on the lower half of a tile with each corner's half leveled.
        const LOWER_RAIL: [HighLightStyle; 4] = [
            HighLightStyle::HT_DIR_VR,
            HighLightStyle::HT_DIR_HU,
            HighLightStyle::HT_DIR_VL,
            HighLightStyle::HT_DIR_HL,
        ];

        let mut foundation_part = FoundationPart::FOUNDATION_PART_NORMAL;
        let mut autorail_tileh = remove_halftile_slope(ti.tileh);
        if is_halftile_slope(ti.tileh) {
            let halftile_corner = get_halftile_slope_corner(ti.tileh);
            if autorail_type != LOWER_RAIL[usize::from(halftile_corner.to_underlying())] {
                foundation_part = FoundationPart::FOUNDATION_PART_HALFTILE;
                // Here we draw the highlights of the "three-corners-raised"-slope. That looks ok
                // to me.
                autorail_tileh = slope_with_three_corners_raised(opposite_corner(halftile_corner));
            }
        }

        let offset = AUTORAIL_TILEH_SPRITE[usize::from(autorail_tileh.to_underlying())]
            [usize::from(autorail_type.to_underlying())];
        let image = SPR_AUTORAIL_BASE + offset.unsigned_abs();
        let pal = if offset < 0 || read_field!(THD.get(), make_square_red) {
            PALETTE_SEL_TILE_RED
        } else {
            PAL_NONE
        };

        self.draw_selection_sprite(image, pal, ti.position(), 7, foundation_part);
    }

    /// Draw the single dot of a point tool.
    fn draw_dot(&mut self, ti: &TileInfo) {
        // Figure out the Z coordinate for the single dot.
        let mut z = 0;
        let mut foundation_part = FoundationPart::FOUNDATION_PART_NORMAL;
        if ti.tileh & Slope::SLOPE_N != Slope::SLOPE_FLAT {
            z += HEIGHT;
            if remove_halftile_slope(ti.tileh) == Slope::SLOPE_STEEP_N {
                z += HEIGHT;
            }
        }
        if is_halftile_slope(ti.tileh) {
            let halftile_corner = get_halftile_slope_corner(ti.tileh);
            if halftile_corner == Corner::CORNER_W || halftile_corner == Corner::CORNER_E {
                z += HEIGHT;
            }
            if halftile_corner != Corner::CORNER_S {
                foundation_part = FoundationPart::FOUNDATION_PART_HALFTILE;
                if is_steep_slope(ti.tileh) {
                    z -= HEIGHT;
                }
            }
        }
        self.draw_selection_sprite(SPR_DOT, PAL_NONE, ti.position(), z, foundation_part);
    }

    /// `HighlightTownLocalAuthorityTiles`: highlights tiles inside local authority of selected
    /// towns.
    fn highlight_town_local_authority_tiles(&mut self, world: &World<'_>, ti: &TileInfo) {
        // Going through cases in order of computational time.

        if !shows_local_authority() {
            return;
        }

        // Tile belongs to town regardless of distance from town.
        if world.kind(ti.tile) == TileType::MP_HOUSE {
            if record::show_zone(record::get_by_tile(world, ti.tile)) {
                self.draw_tile_selection_rect(world, ti, PALETTE_CRASH);
            }
            return;
        }

        // If the closest town in the highlighted list is far, we can stop searching.
        let map = world.dimensions;
        let dist_local_authority = settings_game().economy.dist_local_authority.get().into();
        let closest_highlighted_town = nearest_shown_town(map, ti.tile);
        if map.distance_manhattan(ti.tile, closest_highlighted_town) >= dist_local_authority {
            return;
        }

        /* Tile is inside of the local autrhority distance of a highlighted town,
        but it is possible that a non-highlighted town is even closer. */
        let closest_town = closest_town_from_tile_in(world, ti.tile, dist_local_authority);
        if record::show_zone(closest_town) {
            self.draw_tile_selection_rect(world, ti, PALETTE_CRASH);
        }
    }

    /// `DrawTileSelection`: checks if the specified tile is selected and if so draws selection
    /// using correct selectionstyle.
    #[expect(unsafe_code, reason = "field-sized loads of the module's static")]
    fn draw_tile_selection(&mut self, world: &World<'_>, ti: &TileInfo) {
        // Highlight tiles inside local authority of selected towns.
        self.highlight_town_local_authority_tiles(world, ti);

        let thd = THD.get();

        // Draw a red error square?
        let is_redsq = read_field!(thd, redsq) == ti.tile;
        if is_redsq {
            self.draw_tile_selection_rect(world, ti, PALETTE_TILE_RED_PULSATING);
        }

        let tht = get_tile_highlight_type(world, ti.tile);
        // `DrawTileHighlightType`: draw tile highlight for coverage area highlight.
        match tht {
            TileHighlightType::None => {}
            TileHighlightType::White => self.draw_tile_selection_rect(world, ti, PAL_NONE),
            TileHighlightType::Blue => {
                self.draw_tile_selection_rect(world, ti, PALETTE_SEL_TILE_BLUE);
            }
            TileHighlightType::Red => {
                self.draw_tile_selection_rect(world, ti, PALETTE_SEL_TILE_RED);
            }
        }

        // No tile selection active?
        let drawstyle = read_field!(thd, drawstyle);
        if drawstyle & HighLightStyle::HT_DRAG_MASK == HighLightStyle::HT_NONE {
            return;
        }

        // Inside the inner area?
        let diagonal = read_field!(thd, diagonal);
        let (pos, size): (Point, Point) = (read_field!(thd, pos), read_field!(thd, size));
        let inside = if diagonal {
            // We're drawing a 45 degrees rotated (diagonal) rectangle
            is_inside_rotated_rectangle(ti.x, ti.y)
        } else {
            is_inside(ti.x, pos.x, size.x) && is_inside(ti.y, pos.y, size.y)
        };
        if inside {
            if drawstyle.any(HighLightStyle::HT_RECT) {
                if !is_redsq {
                    let red = read_field!(thd, make_square_red);
                    let pal = if red { PALETTE_SEL_TILE_RED } else { PAL_NONE };
                    self.draw_tile_selection_rect(world, ti, pal);
                }
            } else if drawstyle.any(HighLightStyle::HT_POINT) {
                self.draw_dot(ti);
            } else if drawstyle.any(HighLightStyle::HT_RAIL) {
                // autorail highlight piece under cursor
                let direction = drawstyle & HighLightStyle::HT_DIR_MASK;
                native_assert!(
                    direction.to_underlying() < HighLightStyle::HT_DIR_END.to_underlying()
                );
                let direction = usize::from(direction.to_underlying());
                self.draw_autorail_selection(ti, AUTORAIL_TYPE[direction][0]);
            } else if is_part_of_auto_line(ti.x, ti.y) {
                // autorail highlighting long line
                let dir = drawstyle & HighLightStyle::HT_DIR_MASK;
                let side = if dir == HighLightStyle::HT_DIR_X || dir == HighLightStyle::HT_DIR_Y {
                    0
                } else {
                    let map = world.dimensions;
                    let selstart: Point = read_field!(thd, selstart);
                    let start =
                        map.tile_virt_xy(selstart.x.cast_unsigned(), selstart.y.cast_unsigned());
                    delta(
                        delta(map.tile_x(start), map.tile_x(ti.tile)),
                        delta(map.tile_y(start), map.tile_y(ti.tile)),
                    )
                };

                let direction = usize::from(dir.to_underlying());
                self.draw_autorail_selection(ti, AUTORAIL_TYPE[direction][side as usize]);
            }
            return;
        }
        if diagonal {
            return;
        }

        // Check if it's inside the outer area?
        let outersize: Point = read_field!(thd, outersize);
        if !is_redsq
            && matches!(tht, TileHighlightType::None | TileHighlightType::Red)
            && outersize.x > 0
        {
            let offs: Point = read_field!(thd, offs);
            if is_inside(
                ti.x,
                pos.x.wrapping_add(offs.x),
                size.x.wrapping_add(outersize.x),
            ) && is_inside(
                ti.y,
                pos.y.wrapping_add(offs.y),
                size.y.wrapping_add(outersize.y),
            ) {
                // Draw a blue rect.
                self.draw_tile_selection_rect(world, ti, PALETTE_SEL_TILE_BLUE);
            }
        }
    }
}

/// `TileIsInCatchment` of a live station.
#[expect(unsafe_code, reason = "a call that takes a live station")]
fn is_in_catchment(world: &World<'_>, st: *mut BaseStation, tile: TileIndex) -> bool {
    // SAFETY: The selected records and those near a town are live.
    unsafe { tile_is_in_catchment(st, tile, world.dimensions) }
}

/// `rect.PtInExtendedRect` of a live station or waypoint, with no distance.
#[expect(
    unsafe_code,
    clippy::cast_possible_wrap,
    reason = "borrows the live record's rectangle; the original's conversion of a coordinate"
)]
fn is_in_rect(world: &World<'_>, st: *mut BaseStation, tile: TileIndex) -> bool {
    let map = world.dimensions;
    // SAFETY: The selected records are live, and the borrow ends here.
    unsafe { &(*st).members.rect }.pt_in_extended_rect(
        map.tile_x(tile) as i32,
        map.tile_y(tile) as i32,
        0,
    )
}

/// `GetTileHighlightType`: get tile highlight type of coverage area for a given tile.
#[expect(unsafe_code, reason = "field-sized loads of live records")]
fn get_tile_highlight_type(world: &World<'_>, t: TileIndex) -> TileHighlightType {
    let is_tile_of = |st: *mut BaseStation| {
        world.is_tile_type(t, TileType::MP_STATION)
            && world.get_station_index(t) == read_field!(st, members.index)
    };

    if let Some(st) = selected(&HIGHLIGHT_STATION) {
        if is_tile_of(st) {
            return TileHighlightType::White;
        }
        if is_in_catchment(world, st, t) {
            return TileHighlightType::Blue;
        }
    }

    if let Some(st) = selected(&HIGHLIGHT_STATION_RECT) {
        if is_tile_of(st) {
            return TileHighlightType::White;
        }
        if is_in_rect(world, st, t) {
            return TileHighlightType::Blue;
        }
    }

    if let Some(wp) = selected(&HIGHLIGHT_WAYPOINT)
        && is_tile_of(wp)
    {
        return TileHighlightType::Blue;
    }

    if let Some(wp) = selected(&HIGHLIGHT_WAYPOINT_RECT) {
        if is_tile_of(wp) {
            return TileHighlightType::White;
        }
        if is_in_rect(world, wp, t) {
            return TileHighlightType::Blue;
        }
    }

    if let Some(town) = selected(&HIGHLIGHT_TOWN) {
        // SAFETY: The selected town is live, and nothing below changes its list.
        let near = unsafe { &*stations_near(town) }.entries();
        let mut own = near
            .iter()
            .map(|entry| entry.station)
            .filter(|&st| read_field!(st, members.owner) == current_company());
        if world.is_tile_type(t, TileType::MP_HOUSE) {
            if world.get_town_index(t) == record::index(town) {
                if own.any(|st| is_in_catchment(world, st, t)) {
                    return TileHighlightType::Blue;
                }
                return TileHighlightType::Red;
            }
        } else if world.is_tile_type(t, TileType::MP_STATION)
            && own.any(|st| world.get_station_index(t) == read_field!(st, members.index))
        {
            return TileHighlightType::White;
        }
    }

    TileHighlightType::None
}

/// `DrawTileSelection`, for a tile whose procedure has drawn it.
pub(super) fn draw_tile_selection(world: &World<'_>, ti: &TileInfo) {
    with_drawer(|vd| vd.draw_tile_selection(world, ti));
}
