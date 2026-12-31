/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The selection of tiles and its drawing: the tiles under a tool, the coverage of a station or a
//! town, and the zones of local authorities.

use super::sprites::{FoundationPart, ViewportDrawer};
use super::{mark_tile_dirty_in, with_drawer};
use crate::base_station_base::{self, BaseStation, Station, Waypoint};
use crate::company_func::current_company;
use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::gfx_func::screen::{ctrl_pressed, left_button_down, mark_whole_screen_dirty};
use crate::gfx_type::{PaletteID, SpriteID};
use crate::map_func::World;
use crate::math::{delta, is_inside_bs};
use crate::raw_field::record_accessors;
use crate::services_assert::{native_assert, not_reached, shared};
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
use crate::station::{catchment_is_empty, for_each_catchment_tile, tile_is_in_catchment};
use crate::station_ref::StationRef;
use crate::station_type::StationID;
use crate::table::autorail::{AUTORAIL_PIECE, AUTORAIL_TILEH_SPRITE};
use crate::tile_cmd::TileInfo;
use crate::tile_type::{TILE_HEIGHT, TILE_UNIT_MASK, TileIndex, TileType};
use crate::tilehighlight_type::{
    HighLightStyle, TileHighlightData, ViewportDragDropSelectionProcess, ViewportPlaceMethod,
};
use crate::town::spatial::{closest_town_from_tile_in, nearest_shown_town, shows_local_authority};
use crate::town::{Town, record, stations_near};
use crate::waypoint_base::WaypointRef;
use crate::window_func::{find_window_by_id, set_window_dirty};
use crate::window_gui::WindowRef;
use crate::window_type::{WindowClass, WindowNumber};

/// `_thd`. The windows read it in place, and store its `redsq`, `freeze`, `dirty`,
/// `window_number` and `selend.x`.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_thd")]
static STORAGE: GameState<TileHighlightData> = GameState::new(TileHighlightData::new());

/// `_thd`, whose members are loaded and stored one at a time: no reference to it is ever formed,
/// as C++ and the callbacks of windows change it too.
#[derive(Clone, Copy, Debug)]
pub struct Thd(());
/// `_thd`.
pub const THD: Thd = Thd(());

impl Thd {
    record_accessors! {
        self => STORAGE.get();
        /// Location, in tile "units", of the northern tile of the selected area.
        @public both pos, set_pos: Point;
        /// Size, in tile "units", of the white/red selection area.
        @public both size, set_size: Point;
        /// Offset, in tile "units", for the blue coverage area from the selected area's northern
        /// tile.
        both offs, set_offs: Point;
        /// Size, in tile "units", of the blue coverage area excluding the side of the selected
        /// area.
        both outersize, set_outersize: Point;
        /// Whether the dragged area is a 45 degrees rotated rectangle.
        both diagonal, set_diagonal: bool;
        /// Freeze highlight in place.
        get freeze: bool;
        /// New value for `pos`; used to determine whether to redraw the selection.
        both new_pos, set_new_pos: Point;
        /// New value for `size`; used to determine whether to redraw the selection.
        both new_size, set_new_size: Point;
        /// New value for `outersize`; used to determine whether to redraw the selection.
        both new_outersize, set_new_outersize: Point;
        set dirty, set_dirty: u8;
        /// The location where the dragging started.
        @public both selstart, set_selstart: Point;
        /// The location where the drag currently ends.
        @public both selend, set_selend: Point;
        /// Whether the selection is limited in length, and what the maximum length is.
        both sizelimit, set_sizelimit: u8;
        /// Lower bits 0-3 are reserved for detailed highlight information.
        @public both drawstyle, set_drawstyle: HighLightStyle;
        /// Queued, but not yet drawn style.
        both next_drawstyle, set_next_drawstyle: HighLightStyle;
        /// Method which is used to place the selection.
        both place_mode, set_place_mode: HighLightStyle;
        /// The `WindowClass` of the window that is responsible for the selection mode.
        both window_class, set_window_class: WindowClass;
        /// The `WindowNumber` of the window that is responsible for the selection mode.
        both window_number, set_window_number: WindowNumber;
        /// Whether to give a tile a red selection.
        both make_square_red, set_make_square_red: bool;
        /// The tile that has to get a red selection.
        both redsq, set_redsq: TileIndex;
        /// The method which governs how tiles are selected.
        both select_method, set_select_method: ViewportPlaceMethod;
        /// The procedure that has to be called when the selection is done.
        both select_proc, set_select_proc: ViewportDragDropSelectionProcess;
    }

    /// `TileHighlightData::IsDraggingDiagonal`: is the user dragging a 'diagonal rectangle'?
    pub(super) fn is_dragging_diagonal(self) -> bool {
        self.place_mode().any(HighLightStyle::HT_DIAGONAL) && ctrl_pressed() && left_button_down()
    }

    /// `TileHighlightData::GetCallbackWnd`: get the window that started the current highlighting,
    /// if it is available.
    pub(super) fn get_callback_wnd(self) -> Option<WindowRef> {
        find_window_by_id(self.window_class(), self.window_number())
    }
}

/// `GetAutorailHT`: returns the best autorail highlight type from map coordinates
pub(super) fn get_autorail_ht(x: i32, y: i32) -> HighLightStyle {
    let within_tile = |at: i32| (at.cast_unsigned() & TILE_UNIT_MASK) as usize;
    HighLightStyle::HT_RAIL.with(AUTORAIL_PIECE[within_tile(x)][within_tile(y)])
}

/// The selected station, waypoint or town of a highlight: a live record or null, which is cleared
/// before the record goes.
type Selected<T> = GameState<*mut T>;

/// Currently selected station for coverage area highlight
static HIGHLIGHT_STATION: Selected<BaseStation> = GameState::new(std::ptr::null_mut());
/// Currently selected station for rectangle highlight
static HIGHLIGHT_STATION_RECT: Selected<BaseStation> = GameState::new(std::ptr::null_mut());
/// Currently selected waypoint for coverage area highlight
static HIGHLIGHT_WAYPOINT: Selected<BaseStation> = GameState::new(std::ptr::null_mut());
/// Currently selected waypoint for rectangle highlight
static HIGHLIGHT_WAYPOINT_RECT: Selected<BaseStation> = GameState::new(std::ptr::null_mut());
/// Currently selected town for coverage area highlight, which its window reads.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_viewport_highlight_town")]
static HIGHLIGHT_TOWN: Selected<Town> = GameState::new(std::ptr::null_mut());

/// The selected record of a highlight, or `None`.
#[expect(unsafe_code, reason = "loads one of the module's statics")]
fn selected<T>(highlight: &GameState<*mut T>) -> Option<*mut T> {
    // SAFETY: The contract of `viewport`; one load.
    let record = unsafe { highlight.get().read() };
    (!record.is_null()).then_some(record)
}

/// Select a record for a highlight, or none for null.
#[expect(unsafe_code, reason = "stores to one of the module's statics")]
fn select<T>(highlight: &GameState<*mut T>, record: *mut T) {
    // SAFETY: The contract of `viewport`; one store.
    unsafe { highlight.get().write(record) }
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
fn is_inside_rotated_rectangle(x: i32, y: i32) -> bool {
    let (size, pos) = (THD.size(), THD.pos());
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
fn is_part_of_auto_line(px: i32, py: i32) -> bool {
    let selstart = THD.selstart();
    let drawstyle = THD.drawstyle();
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

        let sel = if is_halftile_slope(ti.tileh) {
            let halftile_corner = get_halftile_slope_corner(ti.tileh);
            self.draw_selection_sprite(
                SPR_HALFTILE_SELECTION_FLAT + SpriteID::from(halftile_corner.to_underlying()),
                pal,
                ti.position(),
                7 + HEIGHT,
                FoundationPart::FOUNDATION_PART_HALFTILE,
            );

            let corner = opposite_corner(halftile_corner);
            let base = if is_steep_slope(ti.tileh) {
                SPR_HALFTILE_SELECTION_DOWN
            } else if ti.tileh & slope_with_one_corner_raised(corner) != Slope::SLOPE_FLAT {
                SPR_HALFTILE_SELECTION_UP
            } else {
                SPR_HALFTILE_SELECTION_FLAT
            };
            base + SpriteID::from(corner.to_underlying())
        } else {
            SPR_SELECT_TILE + slope_to_sprite_offset(ti.tileh)
        };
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
        let pal = if offset < 0 || THD.make_square_red() {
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
    fn draw_tile_selection(&mut self, world: &World<'_>, ti: &TileInfo) {
        // Highlight tiles inside local authority of selected towns.
        self.highlight_town_local_authority_tiles(world, ti);

        // Draw a red error square?
        let is_redsq = THD.redsq() == ti.tile;
        if is_redsq {
            self.draw_tile_selection_rect(world, ti, PALETTE_TILE_RED_PULSATING);
        }

        let coverage = get_tile_highlight_type(world, ti.tile);
        // `DrawTileHighlightType`: draw tile highlight for coverage area highlight.
        match coverage {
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
        let drawstyle = THD.drawstyle();
        if drawstyle & HighLightStyle::HT_DRAG_MASK == HighLightStyle::HT_NONE {
            return;
        }

        // Inside the inner area?
        let diagonal = THD.diagonal();
        let (pos, extent) = (THD.pos(), THD.size());
        let inside = if diagonal {
            // We're drawing a 45 degrees rotated (diagonal) rectangle
            is_inside_rotated_rectangle(ti.x, ti.y)
        } else {
            is_inside(ti.x, pos.x, extent.x) && is_inside(ti.y, pos.y, extent.y)
        };
        if inside {
            if drawstyle.any(HighLightStyle::HT_RECT) {
                if !is_redsq {
                    let red = THD.make_square_red();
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
                    let selstart = THD.selstart();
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
        let outersize = THD.outersize();
        if !is_redsq
            && matches!(coverage, TileHighlightType::None | TileHighlightType::Red)
            && outersize.x > 0
        {
            let offs = THD.offs();
            if is_inside(
                ti.x,
                pos.x.wrapping_add(offs.x),
                extent.x.wrapping_add(outersize.x),
            ) && is_inside(
                ti.y,
                pos.y.wrapping_add(offs.y),
                extent.y.wrapping_add(outersize.y),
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
    unsafe { &*base_station_base::rect(st) }.pt_in_extended_rect(
        map.tile_x(tile) as i32,
        map.tile_y(tile) as i32,
        0,
    )
}

/// `GetTileHighlightType`: get tile highlight type of coverage area for a given tile.
#[expect(unsafe_code, reason = "borrows the stations near the live town")]
fn get_tile_highlight_type(world: &World<'_>, t: TileIndex) -> TileHighlightType {
    let is_tile_of = |st: *mut BaseStation| {
        world.is_tile_type(t, TileType::MP_STATION)
            && world.get_station_index(t) == base_station_base::index(st)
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
            .filter(|&st| base_station_base::owner(st) == current_company());
        if world.is_tile_type(t, TileType::MP_HOUSE) {
            if world.get_town_index(t) == record::index(town) {
                if own.any(|st| is_in_catchment(world, st, t)) {
                    return TileHighlightType::Blue;
                }
                return TileHighlightType::Red;
            }
        } else if world.is_tile_type(t, TileType::MP_STATION)
            && own.any(|st| world.get_station_index(t) == base_station_base::index(st))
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

/// `MarkCatchmentTilesDirty`: mark what the highlight of a station, waypoint or town covers for
/// repaint. A highlight whose record is no longer in use is cleared.
#[expect(unsafe_code, reason = "calls that take a live station")]
pub(crate) fn mark_catchment_tiles_dirty() {
    if selected(&HIGHLIGHT_TOWN).is_some() {
        mark_whole_screen_dirty();
        return;
    }

    if let Some(st) = selected(&HIGHLIGHT_STATION) {
        // SAFETY: The selected station is live.
        if unsafe { catchment_is_empty(st) } {
            mark_whole_screen_dirty();
            select(&HIGHLIGHT_STATION, std::ptr::null_mut());
        } else {
            let world = World::new(shared());
            let mark = |tile| mark_tile_dirty_in(&world, tile);
            // SAFETY: As above, and a mark changes no catchment.
            unsafe { for_each_catchment_tile(st, world.dimensions, mark) };
        }
    }

    for highlight in [
        &HIGHLIGHT_STATION_RECT,
        &HIGHLIGHT_WAYPOINT,
        &HIGHLIGHT_WAYPOINT_RECT,
    ] {
        if let Some(st) = selected(highlight) {
            if !base_station_base::is_in_use(st) {
                select(highlight, std::ptr::null_mut());
            }
            mark_whole_screen_dirty();
        }
    }
}

/// `SetWindowDirty` of the window of a class that shows the station or waypoint of a highlight.
fn set_station_window_dirty(cls: WindowClass, highlight: &Selected<BaseStation>) {
    if let Some(st) = selected(highlight) {
        set_window_dirty(cls, WindowNumber::from(base_station_base::index(st)));
    }
}

/// `SetWindowDirty` of the window that shows the town of the highlight.
fn set_town_window_dirty() {
    if let Some(town) = selected(&HIGHLIGHT_TOWN) {
        set_window_dirty(
            WindowClass::WC_TOWN_VIEW,
            WindowNumber::from(record::index(town)),
        );
    }
}

/// `SetWindowDirtyForViewportCatchment`.
fn set_window_dirty_for_viewport_catchment() {
    set_station_window_dirty(WindowClass::WC_STATION_VIEW, &HIGHLIGHT_STATION);
    set_station_window_dirty(WindowClass::WC_STATION_VIEW, &HIGHLIGHT_STATION_RECT);
    set_station_window_dirty(WindowClass::WC_WAYPOINT_VIEW, &HIGHLIGHT_WAYPOINT);
    set_station_window_dirty(WindowClass::WC_WAYPOINT_VIEW, &HIGHLIGHT_WAYPOINT_RECT);
    set_town_window_dirty();
}

/// `ClearViewportCatchment`.
fn clear_viewport_catchment() {
    mark_catchment_tiles_dirty();
    for highlight in [
        &HIGHLIGHT_STATION,
        &HIGHLIGHT_STATION_RECT,
        &HIGHLIGHT_WAYPOINT,
        &HIGHLIGHT_WAYPOINT_RECT,
    ] {
        select(highlight, std::ptr::null_mut());
    }
    select(&HIGHLIGHT_TOWN, std::ptr::null_mut());
}

/// `SetViewportCatchmentStation`, `SetViewportStationRect`, `SetViewportCatchmentWaypoint` and
/// `SetViewportWaypointRect`: select or deselect a station or waypoint, or null, for one of the
/// highlights. Selecting one will deselect a town. `cls` is the class of its window.
fn set_viewport_station(
    highlight: &Selected<BaseStation>,
    cls: WindowClass,
    st: *mut BaseStation,
    sel: bool,
) {
    set_window_dirty_for_viewport_catchment();
    let is_selected = selected(highlight).unwrap_or(std::ptr::null_mut()) == st;
    if sel && !is_selected {
        // Mark tiles dirty for redrawing and update selected station if a different station is
        // already highlighted.
        clear_viewport_catchment();
        select(highlight, st);
        mark_catchment_tiles_dirty();
    } else if !sel && is_selected {
        // Mark tiles dirty for redrawing and clear station selection if deselecting highlight.
        mark_catchment_tiles_dirty();
        select(highlight, std::ptr::null_mut());
    }
    // Redraw the currently selected station window
    set_station_window_dirty(cls, highlight);
}

/// `SetViewportCatchmentTown`: select or deselect a town, or null, for coverage area highlight.
/// Selecting a town will deselect a station.
fn set_viewport_catchment_town(t: *mut Town, sel: bool) {
    set_window_dirty_for_viewport_catchment();
    let is_selected = selected(&HIGHLIGHT_TOWN).unwrap_or(std::ptr::null_mut()) == t;
    if sel && !is_selected {
        // Mark tiles dirty for redrawing and update selected town if a different town is already
        // highlighted.
        clear_viewport_catchment();
        select(&HIGHLIGHT_TOWN, t);
        mark_whole_screen_dirty();
    } else if !sel && is_selected {
        // Mark tiles dirty for redrawing and clear town selection if deselecting highlight.
        select(&HIGHLIGHT_TOWN, std::ptr::null_mut());
        mark_whole_screen_dirty();
    }
    // Redraw the currently selected town window
    set_town_window_dirty();
}

/// `TileHighlightData::Reset`: reset tile highlighting.
pub(crate) fn reset_tile_highlight() {
    THD.set_pos(Point { x: 0, y: 0 });
    THD.set_new_pos(Point { x: 0, y: 0 });
}

/// `SetViewportStationRect`: select or deselect station for rectangle area highlight.
/// Selecting a station will deselect a town.
pub fn set_viewport_station_rect(st: StationID, sel: bool) {
    let st = Station::get(shared(), st);
    set_viewport_station(
        &HIGHLIGHT_STATION_RECT,
        WindowClass::WC_STATION_VIEW,
        st,
        sel,
    );
}

/// `SetViewportWaypointRect`: select or deselect waypoint for rectangle area highlight.
/// Selecting a waypoint will deselect a town.
pub fn set_viewport_waypoint_rect(wp: StationID, sel: bool) {
    let wp = Waypoint::get(shared(), wp);
    set_viewport_station(
        &HIGHLIGHT_WAYPOINT_RECT,
        WindowClass::WC_WAYPOINT_VIEW,
        wp,
        sel,
    );
}

/// `SetViewportCatchmentStation`: select or deselect station for coverage area highlight, or clear
/// the highlight for no station. Selecting a station will deselect a town.
pub fn set_viewport_catchment_station(st: Option<StationID>, sel: bool) {
    let st = st.map_or(std::ptr::null_mut(), |st| Station::get(shared(), st));
    set_viewport_station(&HIGHLIGHT_STATION, WindowClass::WC_STATION_VIEW, st, sel);
}

/// `SetViewportCatchmentWaypoint`: select or deselect waypoint for coverage area highlight, or clear
/// the highlight for no waypoint. Selecting a waypoint will deselect a town.
pub fn set_viewport_catchment_waypoint(wp: Option<StationID>, sel: bool) {
    let wp = wp.map_or(std::ptr::null_mut(), |wp| Waypoint::get(shared(), wp));
    set_viewport_station(&HIGHLIGHT_WAYPOINT, WindowClass::WC_WAYPOINT_VIEW, wp, sel);
}

/// `_viewport_highlight_station == st`: whether a station has its coverage highlighted.
#[must_use]
pub fn is_viewport_catchment_station(st: StationRef) -> bool {
    selected(&HIGHLIGHT_STATION) == Some(st.0)
}

/// `_viewport_highlight_waypoint == wp`: whether a waypoint has its coverage
/// highlighted.
#[must_use]
pub fn is_viewport_catchment_waypoint(wp: WaypointRef) -> bool {
    selected(&HIGHLIGHT_WAYPOINT) == Some(wp.0)
}

/// Export the setter of one of the highlights of a station or waypoint.
macro_rules! station_setters {
    ($($(#[$doc:meta])* $name:ident: $highlight:ident, $cls:ident;)+) => {$(
        $(#[$doc])*
        ///
        /// # Safety
        /// `st` is a live record or null.
        #[expect(unsafe_code, reason = "a C ABI export")]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(st: *mut BaseStation, sel: bool) {
            set_viewport_station(&$highlight, WindowClass::$cls, st, sel);
        }
    )+};
}
station_setters! {
    /// `SetViewportCatchmentStation`: select or deselect station for coverage area highlight.
    openttd_rust_set_viewport_catchment_station: HIGHLIGHT_STATION, WC_STATION_VIEW;
    /// `SetViewportCatchmentWaypoint`: select or deselect waypoint for coverage area highlight.
    openttd_rust_set_viewport_catchment_waypoint: HIGHLIGHT_WAYPOINT, WC_WAYPOINT_VIEW;
    /// `SetViewportStationRect`: select or deselect station for rectangle area highlight.
    openttd_rust_set_viewport_station_rect: HIGHLIGHT_STATION_RECT, WC_STATION_VIEW;
    /// `SetViewportWaypointRect`: select or deselect waypoint for rectangle area highlight.
    openttd_rust_set_viewport_waypoint_rect: HIGHLIGHT_WAYPOINT_RECT, WC_WAYPOINT_VIEW;
}

/// `SetViewportCatchmentTown`.
///
/// # Safety
/// `t` is a live town or null.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_set_viewport_catchment_town(t: *mut Town, sel: bool) {
    set_viewport_catchment_town(t, sel);
}

#[cfg(test)]
mod tests {
    use super::{
        HIGHLIGHT_STATION, HIGHLIGHT_STATION_RECT, HIGHLIGHT_WAYPOINT, HIGHLIGHT_WAYPOINT_RECT,
        mark_catchment_tiles_dirty, select, selected,
    };
    use crate::base_station_base::openttd_rust_base_station_new;
    use crate::gfx_func::testing::{take_whole_screen_dirty, watch_screen};

    /// The highlight of a station or waypoint that lost its last facility, or its catchment, is
    /// cleared with the marks, before the record goes.
    #[test]
    fn a_highlight_that_is_no_longer_in_use_is_cleared() {
        watch_screen();
        for highlight in [
            &HIGHLIGHT_STATION,
            &HIGHLIGHT_STATION_RECT,
            &HIGHLIGHT_WAYPOINT,
            &HIGHLIGHT_WAYPOINT_RECT,
        ] {
            // A new record has neither facilities nor a catchment.
            select(highlight, openttd_rust_base_station_new());
            mark_catchment_tiles_dirty();
            assert_eq!(selected(highlight), None);
            assert!(take_whole_screen_dirty());
        }
        mark_catchment_tiles_dirty();
        assert!(!take_whole_screen_dirty());
    }
}
