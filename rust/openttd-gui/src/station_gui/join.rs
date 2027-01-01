/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Station coverage texts, highlight redraw checks, and the station/waypoint join window
//! (`station_gui.cpp`, `station_gui.h`).

use openttd_kernels::cargo_type::{CargoType, CargoTypes};
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::direction_type::Direction;
use openttd_kernels::gfx_type::{Colours, FontSize};
use openttd_kernels::gui_api::{
    CargoClass, CargoClasses, GameState, HighLightStyle, Map, NWidgetPart, Point, Rect,
    RustWindowDesc, StationRef, THD, TextStyle, TileArea, WaypointRef, WidgetID, WidgetSize,
    WidgetType, WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, World, close_window_by_id, ctrl_pressed, draw_string_in,
    draw_string_multi_line, find_window_by_id, get_acceptance_around_tiles,
    get_production_around_tiles, get_string, get_string_bounding_box, get_string_id_bounding_box,
    is_cargo_in_class, is_inside_bs, local_company, maxdim, new_window, reset_object_to_place,
    set_viewport_catchment_station, set_viewport_catchment_waypoint, settings_client,
    settings_game, spiral_tile_sequence_hole, tile_virt_xy, update_tile_selection,
    widget_dimensions,
};
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::station_type::StationID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_JOIN_STATION_CAPTION, STR_JOIN_STATION_CREATE_SPLIT_STATION, STR_JOIN_WAYPOINT_CAPTION,
    STR_JOIN_WAYPOINT_CREATE_SPLIT_WAYPOINT, STR_STATION_BUILD_ACCEPTS_CARGO,
    STR_STATION_BUILD_SUPPLIES_CARGO, STR_STATION_LIST_STATION, STR_STATION_LIST_WAYPOINT,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::{TILE_SIZE, TileIndex, TileType};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_resize, set_scrollbar, set_string_tip,
};
use openttd_kernels::widgets::{WID_JS_CAPTION, WID_JS_PANEL, WID_JS_SCROLLBAR};

/// `StationCoverageType`: types of cargo to display for station coverage.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StationCoverageType(u8);
impl StationCoverageType {
    /// Draw only passenger class cargoes.
    pub(crate) const SCT_PASSENGERS_ONLY: Self = Self(0);
    /// Draw all non-passenger class cargoes.
    pub(crate) const SCT_NON_PASSENGERS_ONLY: Self = Self(1);
    /// Draw all cargoes.
    pub(crate) const SCT_ALL: Self = Self(2);
}

/// `StationPickerCmdProc`: a command that builds a station or a waypoint. Its members are what the
/// original's lambda captures.
///
/// The window that asks what to join keeps a copy until a click.
pub(crate) trait StationPickerCmd: Copy + 'static {
    /// The original's call of the function: with `test`, whether the command would succeed;
    /// otherwise post it, to join the station `to_join`.
    fn call(self, test: bool, to_join: StationID) -> bool;
}

/// Filter distinguishing stations, rail waypoints, and road waypoints (`StationTypeFilter`,
/// `RailWaypointTypeFilter`, `RoadWaypointTypeFilter`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JoinKind {
    /// Regular stations (`StationTypeFilter`).
    Station,
    /// Rail waypoints (`RailWaypointTypeFilter`).
    RailWaypoint,
    /// Road waypoints (`RoadWaypointTypeFilter`).
    RoadWaypoint,
}

/// Resolved live handle for a station or waypoint passed straight to viewport catchment setters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MatchedBaseStation {
    /// A live regular station.
    Station(StationRef),
    /// A live rail or road waypoint.
    Waypoint(WaypointRef),
}

impl JoinKind {
    /// `T::IsWaypoint()`.
    const fn is_waypoint(self) -> bool {
        matches!(self, Self::RailWaypoint | Self::RoadWaypoint)
    }

    /// `ROAD` template argument of `GenericWaypointTypeFilter`.
    const fn is_road_waypoint(self) -> bool {
        matches!(self, Self::RoadWaypoint)
    }

    /// Index into [`LAST_CTRL_PRESSED`] for each check function's own static `_last_ctrl_pressed`.
    const fn ctrl_slot(self) -> usize {
        match self {
            Self::Station => 0,
            Self::RailWaypoint => 1,
            Self::RoadWaypoint => 2,
        }
    }

    /// `T::IsAcceptableWaypointTile(tile)`.
    fn is_acceptable_waypoint_tile(self, world: &World<'_>, tile: TileIndex) -> bool {
        match self {
            Self::Station => false,
            Self::RailWaypoint => world.is_tile_type(tile, TileType::MP_RAILWAY),
            Self::RoadWaypoint => world.is_tile_type(tile, TileType::MP_ROAD),
        }
    }

    /// `T::StationType::Get(id)`.
    fn get_by_id(self, id: StationID) -> MatchedBaseStation {
        match self {
            Self::Station => MatchedBaseStation::Station(StationRef::get(id)),
            Self::RailWaypoint | Self::RoadWaypoint => {
                MatchedBaseStation::Waypoint(WaypointRef::get(id))
            }
        }
    }

    /// `T::StationType::GetByTile(tile)` filtered by `T::IsValidBaseStation(st)`.
    fn get_matching_by_tile(
        self,
        world: &World<'_>,
        tile: TileIndex,
    ) -> Option<MatchedBaseStation> {
        match self {
            Self::Station => StationRef::get_by_tile(world, tile).map(MatchedBaseStation::Station),
            Self::RailWaypoint => WaypointRef::get_by_tile(world, tile)
                .filter(|wp| !wp.is_road())
                .map(MatchedBaseStation::Waypoint),
            Self::RoadWaypoint => WaypointRef::get_by_tile(world, tile)
                .filter(|wp| wp.is_road())
                .map(MatchedBaseStation::Waypoint),
        }
    }

    /// `SetViewportCatchmentSpecializedStation<T::StationType>(st, sel)`.
    fn set_catchment(self, matched: Option<MatchedBaseStation>, sel: bool) {
        match (self, matched) {
            (Self::Station, Some(MatchedBaseStation::Station(st))) => {
                set_viewport_catchment_station(Some(st), sel);
            }
            (Self::Station, None) => set_viewport_catchment_station(None, sel),
            (Self::RailWaypoint | Self::RoadWaypoint, Some(MatchedBaseStation::Waypoint(wp))) => {
                set_viewport_catchment_waypoint(Some(wp), sel);
            }
            (Self::RailWaypoint | Self::RoadWaypoint, None) => {
                set_viewport_catchment_waypoint(None, sel);
            }
            _ => not_reached(),
        }
    }
}

/// Struct containing `TileIndex` and `StationID` (`TileAndStation`).
#[derive(Clone, Copy, Debug)]
struct TileAndStation {
    /// Tile of the deleted station's sign.
    tile: TileIndex,
    /// Pool ID of the deleted station.
    station: StationID,
}

/// `_last_ctrl_pressed` statics of `CheckRedrawStationCoverage`, `CheckRedrawWaypointCoverage<Rail>`,
/// and `CheckRedrawWaypointCoverage<Road>`.
static LAST_CTRL_PRESSED: GameState<[bool; 3]> = GameState::new([false; 3]);
/// `_deleted_stations_nearby`.
static DELETED_STATIONS_NEARBY: GameState<Vec<TileAndStation>> = GameState::new(Vec::new());
/// `_stations_nearby_list`.
static STATIONS_NEARBY_LIST: GameState<Vec<StationID>> = GameState::new(Vec::new());

/// `DrawStationCoverageAreaText`: calculates and draws the accepted or supplied cargo around the
/// selected tile(s).
///
/// `r` is where the string is to be drawn, `sct` which type of cargo is to be displayed
/// (passengers/non-passengers), and `rad` the radius around selected tile(s) to be searched. If
/// supplied cargoes should be drawn, `supplies` is set, else accepted cargoes are. Returns the y
/// value below the string that was drawn.
#[must_use]
pub(crate) fn draw_station_coverage_area_text(
    r: Rect,
    sct: StationCoverageType,
    rad: i32,
    supplies: bool,
) -> i32 {
    let tile = tile_virt_xy(THD.pos());
    let mut cargo_mask = CargoTypes::from_base(0);
    let world = World::new(shared());
    if THD.drawstyle() == HighLightStyle::HT_RECT && tile < world.map_size() {
        let size = THD.size();
        let tile_size = TILE_SIZE.cast_signed();
        let w = size.x / tile_size;
        let h = size.y / tile_size;
        let cargoes = if supplies {
            get_production_around_tiles(&world, tile, w, h, rad)
        } else {
            get_acceptance_around_tiles(&world, tile, w, h, rad)
        };

        /* Convert cargo counts to a set of cargo bits, and draw the result. */
        let passengers = CargoClasses::from_element(CargoClass::Passengers);
        let threshold = if supplies { 1 } else { 8 };
        for cargo in 0..CargoType::NUM_CARGO.base() {
            let cargo_type = CargoType::from_base(cargo);
            match sct {
                StationCoverageType::SCT_PASSENGERS_ONLY => {
                    if !is_cargo_in_class(cargo_type, passengers) {
                        continue;
                    }
                }
                StationCoverageType::SCT_NON_PASSENGERS_ONLY => {
                    if is_cargo_in_class(cargo_type, passengers) {
                        continue;
                    }
                }
                StationCoverageType::SCT_ALL => {}
                _ => not_reached(),
            }
            if cargoes[usize::from(cargo)] >= threshold {
                cargo_mask.set_bit(cargo_type);
            }
        }
    }
    let text = get_string(
        if supplies {
            STR_STATION_BUILD_SUPPLIES_CARGO
        } else {
            STR_STATION_BUILD_ACCEPTS_CARGO
        },
        [Integer(cargo_mask.base())],
    );
    draw_string_multi_line(r, &text, TextStyle::DEFAULT)
}

/// `FindStationsAroundSelection`: find stations adjacent to the current tile highlight area, so
/// that existing coverage area can be drawn.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "preserves original TileArea(_thd.size / TILE_SIZE - 1) narrowing to uint16_t"
)]
fn find_stations_around_selection(kind: JoinKind) {
    /* With distant join we don't know which station will be selected, so don't show any */
    if ctrl_pressed() {
        kind.set_catchment(None, true);
        return;
    }

    /* Tile area for TileHighlightData */
    let size = THD.size();
    let tile_size = TILE_SIZE.cast_signed();
    let location = TileArea::new(
        tile_virt_xy(THD.pos()),
        (size.x / tile_size).wrapping_sub(1) as u16,
        (size.y / tile_size).wrapping_sub(1) as u16,
    );

    let world = World::new(shared());
    let local = local_company(shared());

    /* If the current tile is already a station, then it must be the nearest station. */
    if world.is_tile_type(location.tile, TileType::MP_STATION)
        && world.owner(location.tile) == local
        && let Some(st) = kind.get_matching_by_tile(&world, location.tile)
    {
        kind.set_catchment(Some(st), true);
        return;
    }

    /* Extended area by one tile */
    let map = world.dimensions;
    let x = map.tile_x(location.tile);
    let y = map.tile_y(location.tile);

    /* Waypoints can only be built on existing rail/road tiles, so don't extend area if not highlighting a rail tile. */
    let max_c =
        i32::from(!kind.is_waypoint() || kind.is_acceptable_waypoint_tile(&world, location.tile));
    let min_x = (x.cast_signed() - max_c).max(0).cast_unsigned();
    let min_y = (y.cast_signed() - max_c).max(0).cast_unsigned();
    let max_x = (x.cast_signed() + i32::from(location.w) + max_c)
        .min(map.max_x().cast_signed())
        .cast_unsigned();
    let max_y = (y.cast_signed() + i32::from(location.h) + max_c)
        .min(Map::max_y(world.size_y()).cast_signed())
        .cast_unsigned();
    let ta = TileArea::from_corners(
        map,
        world.map_size(),
        map.tile_xy(min_x, min_y),
        map.tile_xy(max_x, max_y),
    );

    let mut adjacent: Option<MatchedBaseStation> = None;

    /* Direct loop instead of ForAllStationsAroundTiles as we are not interested in catchment area */
    for tile in ta.tiles(map) {
        if world.is_tile_type(tile, TileType::MP_STATION) && world.owner(tile) == local {
            let Some(st) = kind.get_matching_by_tile(&world, tile) else {
                continue;
            };
            if adjacent.is_some_and(|prev| prev != st) {
                /* Multiple nearby, distant join is required. */
                adjacent = None;
                break;
            }
            adjacent = Some(st);
        }
    }
    kind.set_catchment(adjacent, true);
}

/// Test if ctrl state changed for `kind`'s coverage redraw check, marking `_thd.dirty = 0xff`.
fn update_last_ctrl_pressed(kind: JoinKind) {
    let mut last = LAST_CTRL_PRESSED.take();
    let ctrl = ctrl_pressed();
    let slot = kind.ctrl_slot();
    if ctrl != last[slot] {
        THD.set_dirty(0xff);
        last[slot] = ctrl;
    }
    LAST_CTRL_PRESSED.put(last);
}

/// `CheckRedrawStationCoverage`: check whether we need to redraw the station coverage text. If it
/// is needed actually mark the window `w` for redrawing.
pub(crate) fn check_redraw_station_coverage(w: WindowRef) {
    /* Test if ctrl state changed */
    update_last_ctrl_pressed(JoinKind::Station);

    let dirty = THD.dirty();
    if (dirty & 1) != 0 {
        THD.set_dirty(dirty & !1);
        w.set_dirty();

        if settings_client().gui.station_show_coverage.get()
            && THD.drawstyle() == HighLightStyle::HT_RECT
        {
            find_stations_around_selection(JoinKind::Station);
        }
    }
}

/// `CheckRedrawWaypointCoverage`: check whether we need to redraw the waypoint coverage highlight.
fn check_redraw_waypoint_coverage(kind: JoinKind) {
    /* Test if ctrl state changed */
    update_last_ctrl_pressed(kind);

    let dirty = THD.dirty();
    if (dirty & 1) != 0 {
        THD.set_dirty(dirty & !1);

        if THD.drawstyle() == HighLightStyle::HT_RECT {
            find_stations_around_selection(kind);
        }
    }
}

/// `CheckRedrawRailWaypointCoverage`: check whether we need to redraw the rail waypoint coverage.
pub(crate) fn check_redraw_rail_waypoint_coverage(_w: WindowRef) {
    check_redraw_waypoint_coverage(JoinKind::RailWaypoint);
}

/// `CheckRedrawRoadWaypointCoverage`: check whether we need to redraw the road waypoint coverage.
pub(crate) fn check_redraw_road_waypoint_coverage(_w: WindowRef) {
    check_redraw_waypoint_coverage(JoinKind::RoadWaypoint);
}

/// Shared search state carried across `FindStationsNearby` and `AddNearbyStation`.
struct NearbySearch<'a> {
    world: &'a World<'a>,
    kind: JoinKind,
    ctx: TileArea,
    local: CompanyID,
    nearby: Vec<StationID>,
    deleted: Vec<TileAndStation>,
}

impl NearbySearch<'_> {
    /// `AddNearbyStation`: add station on `tile` to `_stations_nearby_list` if it's fully within
    /// the station spread.
    fn add_nearby_station(&mut self, tile: TileIndex) {
        /* First check if there were deleted stations here */
        self.deleted.retain(|entry| {
            if entry.tile == tile {
                self.nearby.push(entry.station);
                false
            } else {
                /* Keep unmatched entries in place for later tiles */
                true
            }
        });

        /* Check if own station and if we stay within station spread */
        if !self.world.is_tile_type(tile, TileType::MP_STATION) {
            return;
        }

        let sid = self.world.get_station_index(tile);

        /* This station is (likely) a waypoint */
        match self.kind {
            JoinKind::Station => {
                let Some(st) = StationRef::get_if_valid(sid) else {
                    return;
                };
                if st.owner() != self.local || self.nearby.contains(&sid) {
                    return;
                }
                if st.can_add_rect(
                    self.world,
                    self.ctx.tile,
                    i32::from(self.ctx.w),
                    i32::from(self.ctx.h),
                ) {
                    self.nearby.push(sid);
                }
            }
            JoinKind::RailWaypoint | JoinKind::RoadWaypoint => {
                let Some(wp) = WaypointRef::get_if_valid(sid) else {
                    return;
                };
                if wp.is_road() != self.kind.is_road_waypoint()
                    || wp.owner() != self.local
                    || self.nearby.contains(&sid)
                {
                    return;
                }
                if wp.can_add_rect(
                    self.world,
                    self.ctx.tile,
                    i32::from(self.ctx.w),
                    i32::from(self.ctx.h),
                ) {
                    self.nearby.push(sid);
                }
            }
        }
    }

    /// Record a deleted candidate if within station spread, and add it immediately when its sign
    /// lies inside the proposed footprint.
    fn check_deleted(&mut self, xy: TileIndex, id: StationID, spread: u32) {
        let map = self.world.dimensions;
        let far_corner = map.tile_add_xy(
            self.ctx.tile,
            i32::from(self.ctx.w) - 1,
            i32::from(self.ctx.h) - 1,
        );
        /* Include only within station spread (yes, it is strictly less than) */
        if map
            .distance_max(self.ctx.tile, xy)
            .max(map.distance_max(far_corner, xy))
            < spread
        {
            self.deleted.push(TileAndStation {
                tile: xy,
                station: id,
            });

            /* Add the station when it's within where we're going to build */
            if is_inside_bs(
                map.tile_x(xy) as usize,
                map.tile_x(self.ctx.tile) as usize,
                usize::from(self.ctx.w),
            ) && is_inside_bs(
                map.tile_y(xy) as usize,
                map.tile_y(self.ctx.tile) as usize,
                usize::from(self.ctx.h),
            ) {
                self.add_nearby_station(xy);
            }
        }
    }
}

/// `FindStationsNearby`: circulate around the to-be-built station `ta` to find stations we could
/// join. Make sure that only stations are returned where joining wouldn't exceed station spread
/// and are our own station.
///
/// With `distant_join` false, search for adjacent stations; with true, search for stations fully
/// within station spread.
fn find_stations_nearby(kind: JoinKind, ta: TileArea, distant_join: bool) {
    let world = World::new(shared());
    let map = world.dimensions;
    let local = local_company(shared());
    let spread = u32::from(settings_game().station.station_spread.get());

    let mut nearby = STATIONS_NEARBY_LIST.take();
    nearby.clear();
    nearby.push(StationID::NEW_STATION);
    let mut deleted = DELETED_STATIONS_NEARBY.take();
    deleted.clear();

    let mut search = NearbySearch {
        world: &world,
        kind,
        ctx: ta,
        local,
        nearby,
        deleted,
    };

    /* Look for deleted stations */
    match kind {
        JoinKind::Station => {
            for st in StationRef::iterate() {
                if !st.is_in_use() && st.owner() == local {
                    search.check_deleted(st.xy(), st.index(), spread);
                }
            }
        }
        JoinKind::RailWaypoint | JoinKind::RoadWaypoint => {
            let is_road = kind.is_road_waypoint();
            for wp in WaypointRef::iterate() {
                if wp.is_road() == is_road && !wp.is_in_use() && wp.owner() == local {
                    search.check_deleted(wp.sign_tile(), wp.index(), spread);
                }
            }
        }
    }

    /* Add stations that are within station tile area. Stations do not have to occupy all tiles */
    for t in ta.tiles(map) {
        search.add_nearby_station(t);
    }

    /* Only search tiles where we have a chance to stay within the station spread.
     * The complete check needs to be done in the callback as we don't know the
     * extent of the found station, yet. */
    let min_dim = u32::from(ta.w.min(ta.h));
    if !(distant_join && min_dim >= spread) {
        let max_dist = if distant_join { spread - min_dim } else { 1 };

        for tile in spiral_tile_sequence_hole(
            &world,
            map.tile_add_by_dir(ta.tile, Direction::DIR_N),
            max_dist,
            u32::from(ta.w),
            u32::from(ta.h),
        ) {
            search.add_nearby_station(tile);
        }
    }

    STATIONS_NEARBY_LIST.put(search.nearby);
    DELETED_STATIONS_NEARBY.put(search.deleted);
}

#[rustfmt::skip]
const NESTED_SELECT_STATION_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_JS_CAPTION), set_string_tip(STR_JOIN_STATION_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_JS_PANEL), set_resize(1, 0), set_scrollbar(WID_JS_SCROLLBAR), end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_DARK_GREEN, WID_JS_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_DARK_GREEN),
        end_container(),
    end_container(),
];

/// `_select_station_desc`: the description of `SelectStationWindow`.
pub(crate) static SELECT_STATION_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_station_join",
    (200, 180),
    WindowClass::WC_SELECT_STATION,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_SELECT_STATION_WIDGETS,
);

/// `SelectStationWindow`: window for selecting stations/waypoints to (distant) join to.
struct SelectStationWindow<C: StationPickerCmd> {
    /// Stored command to build and join the chosen station or waypoint.
    select_station_proc: C,
    /// Location of new station.
    area: TileArea,
    /// Station vs rail/road waypoint filter.
    kind: JoinKind,
}

impl<C: StationPickerCmd> SelectStationWindow<C> {
    /// Format one station or waypoint row of `SelectStationWindow`.
    fn format_station_row(&self, station: StationID) -> Vec<u8> {
        if self.kind.is_waypoint() {
            get_string(STR_STATION_LIST_WAYPOINT, [Integer(station.base().into())])
        } else {
            let st = StationRef::get(station);
            get_string(
                STR_STATION_LIST_STATION,
                [
                    Integer(station.base().into()),
                    Integer(st.facilities().base().into()),
                ],
            )
        }
    }
}

impl<C: StationPickerCmd> WindowHandler for SelectStationWindow<C> {
    fn close(&self, w: WindowRef, _data: i32) {
        self.kind.set_catchment(None, true);

        THD.set_freeze(false);
        w.base_close();
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_JS_PANEL {
            return;
        }

        /* Determine the widest string */
        let mut d = get_string_id_bounding_box(
            if self.kind.is_waypoint() {
                STR_JOIN_WAYPOINT_CREATE_SPLIT_WAYPOINT
            } else {
                STR_JOIN_STATION_CREATE_SPLIT_STATION
            },
            FontSize::FS_NORMAL,
        );
        let nearby = STATIONS_NEARBY_LIST.take();
        for &station in &nearby {
            if station == StationID::NEW_STATION {
                continue;
            }
            let text = self.format_station_row(station);
            d = maxdim(d, get_string_bounding_box(&text, FontSize::FS_NORMAL));
        }
        STATIONS_NEARBY_LIST.put(nearby);

        size.fill.height = d.height;
        size.resize.height = d.height;
        d.height *= 5;
        d.width += size.padding.width;
        d.height += size.padding.height;
        size.size = d;
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_JS_PANEL {
            return;
        }

        let mut tr = r.shrink(widget_dimensions().framerect);
        let step_height = w.resize().step_height.cast_signed();
        let nearby = STATIONS_NEARBY_LIST.take();
        let range = w.scrollbar(WID_JS_SCROLLBAR).visible_range(nearby.len());
        for &station in &nearby[range] {
            if station == StationID::NEW_STATION {
                let text = get_string(
                    if self.kind.is_waypoint() {
                        STR_JOIN_WAYPOINT_CREATE_SPLIT_WAYPOINT
                    } else {
                        STR_JOIN_STATION_CREATE_SPLIT_STATION
                    },
                    [],
                );
                draw_string_in(tr, &text, TextStyle::DEFAULT);
            } else {
                let text = self.format_station_row(station);
                draw_string_in(tr, &text, TextStyle::DEFAULT);
            }
            tr.top += step_height;
        }
        STATIONS_NEARBY_LIST.put(nearby);
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        if widget != WID_JS_PANEL {
            return;
        }

        let nearby = STATIONS_NEARBY_LIST.take();
        let clicked = w
            .scrollbar(WID_JS_SCROLLBAR)
            .scrolled_item(
                nearby.len(),
                pt.y,
                w,
                WID_JS_PANEL,
                widget_dimensions().framerect.top.into(),
                -1,
            )
            .map(|index| nearby[index]);
        STATIONS_NEARBY_LIST.put(nearby);

        let Some(station) = clicked else {
            return;
        };

        let proc = self.select_station_proc;
        /* Execute stored Command */
        proc.call(false, station);

        /* Close Window; this might cause double frees! */
        close_window_by_id(
            WindowClass::WC_SELECT_STATION,
            WindowNumber::from_base(0),
            true,
            0,
        );
    }

    fn on_realtime_tick(&self, w: WindowRef, _delta_ms: u32) {
        let dirty = THD.dirty();
        if (dirty & 2) != 0 {
            THD.set_dirty(dirty & !2);
            w.set_dirty();
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_JS_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_JS_PANEL,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }

    /// Some data on this window has become invalid.
    ///
    /// When not in GUI scope, return immediately: rebuilding the nearby list and updating the
    /// scrollbar are GUI-scope work only (see `InvalidateWindowData`).
    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        find_stations_nearby(self.kind, self.area, true);
        let nearby = STATIONS_NEARBY_LIST.take();
        let count = nearby.len();
        STATIONS_NEARBY_LIST.put(nearby);
        w.scrollbar(WID_JS_SCROLLBAR).set_count(count);
        w.set_dirty();
    }

    fn on_mouse_over(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        if widget != WID_JS_PANEL {
            self.kind.set_catchment(None, true);
            return;
        }

        /* Show coverage area of station under cursor */
        let nearby = STATIONS_NEARBY_LIST.take();
        let hovered = w
            .scrollbar(WID_JS_SCROLLBAR)
            .scrolled_item(
                nearby.len(),
                pt.y,
                w,
                WID_JS_PANEL,
                widget_dimensions().framerect.top.into(),
                -1,
            )
            .map(|index| nearby[index])
            .filter(|&st| st != StationID::NEW_STATION);
        STATIONS_NEARBY_LIST.put(nearby);
        self.kind
            .set_catchment(hovered.map(|id| self.kind.get_by_id(id)), true);
    }
}

/// `StationJoinerNeeded`: check whether we need to show the station selection window.
fn station_joiner_needed<C: StationPickerCmd>(proc: C) -> bool {
    /* Only show selection if distant join is enabled in the settings */
    if !settings_game().station.distant_join_stations.get() {
        return false;
    }

    /* If a join window is already open, close it and refresh the tile selection before
     * checking Ctrl, so any pending distant-join is aborted before a new one starts. */
    if let Some(selection_window) =
        find_window_by_id(WindowClass::WC_SELECT_STATION, WindowNumber::from_base(0))
    {
        /* Abort current distant-join and start new one */
        selection_window.close(0);
        update_tile_selection();
    }

    /* only show the popup, if we press ctrl */
    if !ctrl_pressed() {
        return false;
    }

    /* Now check if we could build there */
    proc.call(true, StationID::Invalid)
}

/// `ShowSelectBaseStationIfNeeded`: show the station/waypoint selection window when needed;
/// otherwise build directly.
fn show_select_base_station_if_needed<C: StationPickerCmd>(kind: JoinKind, ta: TileArea, proc: C) {
    if station_joiner_needed(proc) {
        if !settings_client().gui.persistent_buildingtools.get() {
            reset_object_to_place();
        }
        find_stations_nearby(kind, ta, false);
        new_window(
            &SELECT_STATION_DESC,
            |_| SelectStationWindow {
                select_station_proc: proc,
                area: ta,
                kind,
            },
            |this, w| {
                w.create_nested_tree();
                w.core_widget(WID_JS_CAPTION)
                    .set_string(if kind.is_waypoint() {
                        STR_JOIN_WAYPOINT_CAPTION
                    } else {
                        STR_JOIN_STATION_CAPTION
                    });
                w.finish_init_nested(WindowNumber::from_base(0));
                this.on_invalidate_data(w, 0, true);
                THD.set_freeze(true);
            },
        );
    } else {
        proc.call(false, StationID::Invalid);
    }
}

/// `ShowSelectStationIfNeeded`: show the station selection window when needed. If not, build the
/// station.
pub(crate) fn show_select_station_if_needed<C: StationPickerCmd>(ta: TileArea, proc: C) {
    show_select_base_station_if_needed(JoinKind::Station, ta, proc);
}

/// `ShowSelectRailWaypointIfNeeded`: show the rail waypoint selection window when needed. If not,
/// build the waypoint.
pub(crate) fn show_select_rail_waypoint_if_needed<C: StationPickerCmd>(ta: TileArea, proc: C) {
    show_select_base_station_if_needed(JoinKind::RailWaypoint, ta, proc);
}

/// `ShowSelectRoadWaypointIfNeeded`: show the road waypoint selection window when needed. If not,
/// build the waypoint.
pub(crate) fn show_select_road_waypoint_if_needed<C: StationPickerCmd>(ta: TileArea, proc: C) {
    show_select_base_station_if_needed(JoinKind::RoadWaypoint, ta, proc);
}
