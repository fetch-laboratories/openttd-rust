/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Complete waypoint command policy; shared station operations are called directly.
//! Native pointers are opaque, synchronous and serialized by the game-state mutex.
use super::{
    BaseStation, CommandCost, CommandServicesTable, Cost, Ctx, JoiningStation, RoadStopCost,
    SignSearch, TileArea, update_virt_coord,
};
use crate::base_station_base::{self, StationRectMode, Waypoint, is_in_use};
use crate::command::{PostedCommand, with_costs};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_base::CompanyInfrastructure;
use crate::company_func::current_company;
use crate::company_type::CompanyID;
use crate::direction_type::Axis;
use crate::economy_type::ROAD_STOP_TRACKBIT_FACTOR;
use crate::endian_buffer::command_args;
use crate::landscape::remap_tile_coords;
use crate::newgrf_roadstop::{RoadStopClass, RoadStopClassID};
use crate::newgrf_station::{StationClass, StationClassID};
use crate::rail_map::RailTileType;
use crate::road_type::{RoadBits, RoadTramType, RoadType};
use crate::services::{ByteSpan, Services};
use crate::settings_type::settings_game;
use crate::slope_type::Slope;
use crate::station_map::StationGfx;
use crate::station_type::{
    MAX_LENGTH_STATION_NAME_CHARS, StationFacilities, StationFacility, StationID, StationType,
};
use crate::strings_func::get_string;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_ERROR_BUOY_IS_IN_USE, STR_ERROR_FLAT_LAND_REQUIRED,
    STR_ERROR_MUST_REMOVE_RAILWAYPOINT_FIRST, STR_ERROR_MUST_REMOVE_ROADWAYPOINT_FIRST,
    STR_ERROR_NAME_MUST_BE_UNIQUE, STR_ERROR_NO_SUITABLE_RAILROAD_TRACK, STR_ERROR_SITE_UNSUITABLE,
    STR_ERROR_TOO_CLOSE_TO_ANOTHER_WAYPOINT, STR_ERROR_TOO_MANY_STATION_SPECS,
    STR_ERROR_TOO_MANY_STATIONS_LOADING, STR_ERROR_WAYPOINT_ADJOINS_MORE_THAN_ONE_EXISTING,
    STR_SV_STNAME_BUOY, STR_SV_STNAME_WAYPOINT, STR_WAYPOINT_NAME,
};
use crate::tile_type::{TileIndex, TileType};
use crate::town::make_default_name;
use crate::track_type::TrackBits;
use crate::viewport::kdtree::{self, ItemID};
use crate::viewport::mark_tile_dirty_by_tile;
use crate::waypoint_base::WaypointRef;
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};
use crate::witness as w;
use crate::zoom_type::ZOOM_BASE;

/// `InvalidateWindowData(WC_WAYPOINT_VIEW, wp->index)`.
fn waypoint_view_invalidation(wp: *mut BaseStation) {
    invalidate_window_data(
        WindowClass::WC_WAYPOINT_VIEW,
        WindowNumber::from(base_station_base::index(wp)),
        0,
        false,
    );
}

/// `Waypoint::UpdateVirtCoord`: update the virtual coords needed to draw the waypoint sign.
pub(super) fn waypoint_update_virt_coord(s: &Services, wp: *mut BaseStation) {
    let pt = remap_tile_coords(s, base_station_base::xy(wp));
    let index = base_station_base::index(wp);
    let mut sign = base_station_base::sign(wp);
    kdtree::remove(ItemID::Waypoint(index), &sign);

    let name = get_string(STR_WAYPOINT_NAME, [Integer(index.base().into())]);
    sign.update_position(pt.x, pt.y.wrapping_sub(32 * ZOOM_BASE), &name, &[]);
    base_station_base::set_sign(wp, sign);

    kdtree::insert(ItemID::Waypoint(index), &sign);

    // Recenter viewport
    waypoint_view_invalidation(wp);
}

/// `CmdRenameWaypoint`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdRenameWaypoint<T = ByteSpan> {
    /// Id of waypoint.
    pub(crate) waypoint_id: StationID,
    /// The new name, or an empty string when resetting to the default.
    pub(crate) text: T,
}

command_args!(CMD_RENAME_WAYPOINT: for<'a> CmdRenameWaypoint<&'a [u8]> { waypoint_id, text });

impl PostedCommand for CmdRenameWaypoint<&[u8]> {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let c = Ctx::of_tables();
        let call = WaypointCall {
            cost: out,
            ret: out,
            flags,
        };
        c.cmd_rename_waypoint(
            call,
            CmdRenameWaypoint {
                waypoint_id: self.waypoint_id,
                text: ByteSpan::of(self.text),
            },
        );
    }
}

/// `CmdMoveWaypointName`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdMoveWaypointName {
    /// Id of waypoint.
    pub(crate) waypoint_id: StationID,
    /// Tile to move the waypoint name to.
    pub(crate) tile: TileIndex,
}

command_args!(CMD_MOVE_WAYPOINT_NAME: CmdMoveWaypointName { waypoint_id, tile } -> (StationID,));

impl PostedCommand for CmdMoveWaypointName {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let c = Ctx::of_tables();
        (c.cmd_move_waypoint_name(
            WaypointCall {
                cost: out,
                ret: out,
                flags,
            },
            *self,
        ),)
    }
}

/// `CmdBuildRailWaypoint`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildRailWaypoint {
    /// Northern most tile where waypoint will be built.
    pub(crate) start_tile: TileIndex,
    /// Orientation (Axis).
    pub(crate) axis: Axis,
    /// Width of waypoint.
    pub(crate) width: u8,
    /// Height of waypoint.
    pub(crate) height: u8,
    /// Custom station class.
    pub(crate) spec_class: StationClassID,
    /// Custom station id.
    pub(crate) spec_index: u16,
    /// Station ID to join (`NEW_STATION` if build new one).
    pub(crate) station_to_join: StationID,
    /// Allow waypoints directly adjacent to other waypoints.
    pub(crate) adjacent: bool,
}

command_args!(CMD_BUILD_RAIL_WAYPOINT: CmdBuildRailWaypoint {
    start_tile, axis, width, height, spec_class, spec_index, station_to_join, adjacent,
});

impl PostedCommand for CmdBuildRailWaypoint {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let c = Ctx::of_tables();
        with_costs(out.1, |[ret]| {
            c.cmd_build_rail_waypoint(
                WaypointCall {
                    cost: out,
                    ret,
                    flags,
                },
                *self,
            );
        });
    }
}

/// `CmdBuildRoadWaypoint`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildRoadWaypoint {
    /// Northern most tile where waypoint will be built.
    pub(crate) start_tile: TileIndex,
    /// Orientation (Axis).
    pub(crate) axis: Axis,
    /// Width of waypoint.
    pub(crate) width: u8,
    /// Height of waypoint.
    pub(crate) height: u8,
    /// Custom road stop class.
    pub(crate) spec_class: RoadStopClassID,
    /// Custom road stop id.
    pub(crate) spec_index: u16,
    /// Station ID to join (`NEW_STATION` if build new one).
    pub(crate) station_to_join: StationID,
    /// Allow waypoints directly adjacent to other waypoints.
    pub(crate) adjacent: bool,
}

command_args!(CMD_BUILD_ROAD_WAYPOINT: CmdBuildRoadWaypoint {
    start_tile, axis, width, height, spec_class, spec_index, station_to_join, adjacent,
});

impl PostedCommand for CmdBuildRoadWaypoint {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let c = Ctx::of_tables();
        with_costs(out.1, |[ret]| {
            c.cmd_build_road_waypoint(
                WaypointCall {
                    cost: out,
                    ret,
                    flags,
                },
                *self,
            );
        });
    }
}

/// `CmdBuildBuoy`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildBuoy {
    /// Tile where to place the buoy.
    pub(crate) tile: TileIndex,
}

command_args!(CMD_BUILD_BUOY: CmdBuildBuoy { tile });

impl PostedCommand for CmdBuildBuoy {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let c = Ctx::of_tables();
        with_costs(out.1, |[ret]| {
            c.cmd_build_buoy(
                WaypointCall {
                    cost: out,
                    ret,
                    flags,
                },
                *self,
            );
        });
    }
}

/// A waypoint command's execution flags and its native result storage.
#[derive(Clone, Copy)]
struct WaypointCall<'a> {
    /// The command's resulting cost or error.
    cost: Cost<'a>,
    /// Scratch storage for the nested checks' results.
    ret: Cost<'a>,
    /// Type of operation.
    flags: DoCommandFlags,
}

impl Ctx<'_> {
    /// `GetAxisForNewRailWaypoint`: the axis for a new rail waypoint. If it is a
    /// valid tile to build a waypoint on it returns a valid `Axis`, otherwise an
    /// invalid one.
    fn get_axis_for_new_rail_waypoint(&self, tile: TileIndex) -> Axis {
        w::hit(w::WAYPOINT_AXIS_RAIL);
        /* The axis for rail waypoints is easy. */
        let world = crate::map_func::World::new(self.shared);
        if world.is_rail_waypoint_tile(tile) {
            return world.get_rail_station_axis(tile);
        }
        /* Non-plain rail type, no valid axis for waypoints. */
        if !world.is_tile_type(tile, TileType::MP_RAILWAY)
            || world.get_rail_tile_type(tile) != RailTileType::Normal
        {
            return Axis::INVALID_AXIS;
        }
        match world.get_track_bits(tile) {
            TrackBits::TRACK_BIT_X => Axis::AXIS_X,
            TrackBits::TRACK_BIT_Y => Axis::AXIS_Y,
            _ => Axis::INVALID_AXIS,
        }
    }
    /// `GetAxisForNewRoadWaypoint`: the axis for a new road waypoint. If it is a
    /// valid tile to build a waypoint on it returns a valid `Axis`, otherwise an
    /// invalid one.
    fn get_axis_for_new_road_waypoint(&self, tile: TileIndex) -> Axis {
        w::hit(w::WAYPOINT_AXIS_ROAD);
        let world = crate::map_func::World::new(self.shared);
        /* The axis for existing road waypoints is easy. */
        if world.is_road_waypoint_tile(tile) {
            return world.get_drive_through_stop_axis(tile);
        }
        /* Non-plain road type, no valid axis for waypoints. */
        if !world.is_normal_road_tile(tile) {
            return Axis::INVALID_AXIS;
        }
        let bits = world.get_all_road_bits(tile);
        if bits & RoadBits::ROAD_Y == RoadBits::ROAD_NONE {
            Axis::AXIS_X
        } else if bits & RoadBits::ROAD_X == RoadBits::ROAD_NONE {
            Axis::AXIS_Y
        } else {
            Axis::INVALID_AXIS
        }
    }
    /// `CmdRenameWaypoint`: rename a waypoint.
    fn cmd_rename_waypoint(&self, call: WaypointCall<'_>, args: CmdRenameWaypoint) {
        w::hit(w::WAYPOINT_RENAME);
        let (out, flags) = (call.cost, call.flags);
        let wp = Waypoint::get_if_valid(self.shared, args.waypoint_id);
        if wp.is_null() {
            return crate::command_func::cmd_error(out);
        }
        let owner = base_station_base::owner(wp);
        if owner != CompanyID::OWNER_NONE {
            unsafe {
                self.command
                    .ownership(out.0, owner, TileIndex::from_base(0));
            }
            if out.failed() {
                return;
            }
        }
        let text = args.text;
        let reset = text.size == 0;
        if !reset {
            if (self.shared.utf8_length)(text.data, text.size) >= MAX_LENGTH_STATION_NAME_CHARS {
                return crate::command_func::cmd_error(out);
            }
            // `IsUniqueWaypointName`: check whether the name is unique amongst the waypoints.
            for candidate in Waypoint::iterate(self.shared) {
                if base_station_base::name_equals(candidate, text) {
                    return out.error(STR_ERROR_NAME_MUST_BE_UNIQUE);
                }
            }
        }
        if flags.test(DoCommandFlag::Execute) {
            if reset {
                base_station_base::clear_name(wp);
            } else {
                base_station_base::set_name(wp, text);
            }
            update_virt_coord(self.shared, wp);
        }
        out.zero();
    }
    /// `CmdMoveWaypointName`: move a waypoint name; returns the waypoint ID.
    fn cmd_move_waypoint_name(
        &self,
        call: WaypointCall<'_>,
        args: CmdMoveWaypointName,
    ) -> StationID {
        w::hit(w::WAYPOINT_MOVE_NAME);
        let (out, flags) = (call.cost, call.flags);
        let tile = args.tile;
        let wp = Waypoint::get_if_valid(self.shared, args.waypoint_id);
        if wp.is_null() {
            crate::command_func::cmd_error(out);
            return StationID::Invalid;
        }
        let owner = base_station_base::owner(wp);
        if owner != CompanyID::OWNER_NONE {
            unsafe {
                self.command
                    .ownership(out.0, owner, TileIndex::from_base(0));
            }
            if out.failed() {
                return StationID::Invalid;
            }
        }
        if !self.rect_contains(wp, tile) {
            out.error(STR_ERROR_SITE_UNSUITABLE);
            return StationID::Invalid;
        }
        /* Check if the tile is the base tile of another station */
        let mut search = SignSearch {
            station: wp,
            tile,
            other: false,
        };
        crate::station::spatial::for_all_stations_radius(self.shared, tile, 0, |st| {
            search.visit(st);
        });
        if search.other {
            out.error(STR_ERROR_SITE_UNSUITABLE);
            return StationID::Invalid;
        }
        if flags.test(DoCommandFlag::Execute) {
            crate::station::spatial::station_move_sign(self.shared, wp, tile);
            update_virt_coord(self.shared, wp);
        }
        out.zero();
        args.waypoint_id
    }
}
/// # Safety
/// The immutable native services and serialized map remain live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_waypoint_rail_axis(
    s: *const CommandServicesTable,
    tile: u32,
) -> u8 {
    unsafe { Ctx::new(s) }
        .get_axis_for_new_rail_waypoint(TileIndex::from_base(tile))
        .to_underlying()
}
/// # Safety
/// The immutable native services and serialized map remain live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_waypoint_road_axis(
    s: *const CommandServicesTable,
    tile: u32,
) -> u8 {
    unsafe { Ctx::new(s) }
        .get_axis_for_new_road_waypoint(TileIndex::from_base(tile))
        .to_underlying()
}
/// # Safety
/// Services, native output, pool and borrowed string bytes remain live for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_waypoint_rename(
    s: *const CommandServicesTable,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
    text: *const u8,
    length: usize,
) {
    let c = unsafe { Ctx::new(s) };
    // Renaming needs no scratch result; `ret` aliases the output.
    c.cmd_rename_waypoint(
        WaypointCall {
            cost: c.c(out),
            ret: c.c(out),
            flags: DoCommandFlags::from_base(flags),
        },
        CmdRenameWaypoint {
            waypoint_id: StationID::from_base(id),
            text: ByteSpan {
                data: text,
                size: length,
            },
        },
    );
}
/// # Safety
/// Services, native output and pool remain live for the synchronous entry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_waypoint_move_name(
    s: *const CommandServicesTable,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
    tile: u32,
) -> u16 {
    let c = unsafe { Ctx::new(s) };
    // Moving the name needs no scratch result; `ret` aliases the output.
    c.cmd_move_waypoint_name(
        WaypointCall {
            cost: c.c(out),
            ret: c.c(out),
            flags: DoCommandFlags::from_base(flags),
        },
        CmdMoveWaypointName {
            waypoint_id: StationID::from_base(id),
            tile: TileIndex::from_base(tile),
        },
    )
    .base()
}

impl Ctx<'_> {
    /// `FindDeletedWaypointCloseTo`: find a deleted waypoint close to a tile, with
    /// the given string, previous owner `cid` and road kind.
    fn find_deleted_waypoint_close_to(
        &self,
        tile: TileIndex,
        str: StringID,
        cid: CompanyID,
        is_road: bool,
    ) -> *mut BaseStation {
        let mut best: *mut BaseStation = std::ptr::null_mut();
        let mut thres = 8;
        // Pool ID order is Waypoint::Iterate order. Equal distances never replace
        // the earlier candidate, including deleted waypoints outside the kdtree.
        for wp in Waypoint::iterate(self.shared) {
            if is_in_use(wp)
                || base_station_base::string_id(wp) != str
                || base_station_base::owner(wp) != cid
                || crate::waypoint_base::is_road(wp) != is_road
            {
                continue;
            }
            let xy = base_station_base::xy(wp);
            let cur_dist = self.map().distance_manhattan(tile, xy);
            if cur_dist == thres && !best.is_null() {
                w::hit(w::WAYPOINT_TIE);
            }
            if cur_dist < thres {
                thres = cur_dist;
                best = wp;
            }
        }
        if !best.is_null() {
            w::hit(w::WAYPOINT_REUSE);
        }
        best
    }
    /// `IsValidTileForWaypoint`: check whether the given tile is suitable for a
    /// waypoint along `axis`. `waypoint` is the waypoint the check is already
    /// joined to; finding another waypoint to join is an error.
    fn is_valid_tile_for_waypoint(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        axis: Axis,
        waypoint: &mut StationID,
    ) {
        w::hit(w::WAYPOINT_VALIDATE);
        /* if waypoint is set, then we have special handling to allow building on top of already existing waypoints.
         * so waypoint points to StationID::Invalid() if we can build on any waypoint.
         * Or it points to a waypoint if we're only allowed to build on exactly that waypoint. */
        let world = crate::map_func::World::new(self.shared);
        if world.is_tile_type(tile, TileType::MP_STATION) {
            if !world.is_rail_waypoint(tile) {
                return self.auto_clear(out, tile); // get error message
            }
            let wp = world.get_station_index(tile);
            if *waypoint == StationID::Invalid {
                *waypoint = wp;
            } else if *waypoint != wp {
                return out.error(STR_ERROR_WAYPOINT_ADJOINS_MORE_THAN_ONE_EXISTING);
            }
        }
        if self.get_axis_for_new_rail_waypoint(tile) != axis {
            return out.error(STR_ERROR_NO_SUITABLE_RAILROAD_TRACK);
        }
        let owner = world.owner(tile);
        unsafe {
            self.command
                .ownership(out.0, owner, TileIndex::from_base(0));
        }
        if out.succeeded() {
            self.command.no_vehicle(out.0, tile);
        }
        if out.failed() {
            return;
        }
        let tileh = world.tile_slope(tile);
        if tileh != Slope::SLOPE_FLAT
            && (!settings_game().construction.build_on_slopes.get()
                || crate::slope_func::is_steep_slope(tileh)
                || tileh.to_underlying() & (0x3 << axis.to_underlying()) == 0
                || tileh.to_underlying() & !(0x3 << axis.to_underlying()) == 0)
        {
            return out.error(STR_ERROR_FLAT_LAND_REQUIRED);
        }
        out.zero();
    }
    /// `TileOffsByAxis(OtherAxis(axis))`, as the unsigned pattern of its `TileIndexDiff`.
    fn offs_by_other_axis(&self, axis: Axis) -> u32 {
        self.map()
            .offs_by_axis(crate::direction_func::other_axis(axis))
            .cast_unsigned()
    }
    /// The common checks of `CmdBuildRailWaypoint` and `CmdBuildRoadWaypoint` after
    /// their class checks: the number of parts to build, whether a deleted
    /// waypoint may be reused, and the station to join. `None` is `CMD_ERROR`.
    fn waypoint_parts_and_join(
        &self,
        axis: Axis,
        width: u8,
        height: u8,
        station_to_join: StationID,
    ) -> Option<(u8, bool, StationID)> {
        /* The number of parts to build */
        let count = if axis == Axis::AXIS_X { height } else { width };
        if (if axis == Axis::AXIS_X { width } else { height }) != 1
            || count == 0
            || count > settings_game().station.station_spread.get()
        {
            return None;
        }
        let reuse = station_to_join != StationID::NEW_STATION;
        let mut station_to_join = station_to_join;
        if !reuse {
            station_to_join = StationID::Invalid;
        }
        let distant_join = station_to_join != StationID::Invalid;
        if distant_join
            && (!settings_game().station.distant_join_stations.get()
                || Waypoint::get_if_valid(self.shared, station_to_join).is_null())
        {
            return None;
        }
        Some((count, reuse, station_to_join))
    }
    /// `CmdBuildRailWaypoint`: convert existing rail to a waypoint, e.g. build a
    /// waypoint station over a piece of rail.
    fn cmd_build_rail_waypoint(&self, call: WaypointCall<'_>, args: CmdBuildRailWaypoint) {
        w::hit(w::WAYPOINT_BUILD_RAIL);
        let (cost, ret, flags) = (call.cost, call.ret, call.flags);
        let (start_tile, axis, width, height) =
            (args.start_tile, args.axis, args.width, args.height);
        let spec_class = args.spec_class;
        if !crate::direction_func::is_valid_axis(axis) {
            return crate::command_func::cmd_error(cost);
        }
        /* Check if the given station class is valid */
        if u32::from(spec_class.to_underlying()) >= StationClass::get_class_count() {
            return crate::command_func::cmd_error(cost);
        }
        let cls = StationClass::get(spec_class);
        if !crate::newgrf_station::is_waypoint_class(cls.global_id()) {
            return crate::command_func::cmd_error(cost);
        }
        if u32::from(args.spec_index) >= cls.get_spec_count() {
            return crate::command_func::cmd_error(cost);
        }
        let Some((count, reuse, station_to_join)) =
            self.waypoint_parts_and_join(axis, width, height, args.station_to_join)
        else {
            return crate::command_func::cmd_error(cost);
        };
        let mut new_location = TileArea {
            tile: start_tile,
            w: u16::from(width),
            h: u16::from(height),
        };
        /* only AddCost for non-existing waypoints */
        cost.set(0);
        for cur_tile in new_location.tiles(self.map()) {
            if !crate::station_map::is_rail_waypoint_tile(cur_tile, self.shared) {
                cost.add_cost(crate::company::price(
                    crate::economy_type::Price::PR_BUILD_WAYPOINT_RAIL,
                ));
            }
        }
        /* Make sure the area below consists of clear tiles. (OR tiles belonging to a certain rail station) */
        let mut est = StationID::Invalid;
        let spec = StationClass::get(spec_class).get_spec(u32::from(args.spec_index));
        let layout = super::rail_station_tile_layout(spec, count, 1);
        /* Check whether the tiles we're building on are valid rail or not. */
        let offset = self.offs_by_other_axis(axis);
        let mut tile = start_tile;
        for i in 0..count {
            let gfx = Self::rail_station_tile_layout_gfx(layout, u32::from(i), count, 1).base();
            self.is_valid_tile_for_waypoint(ret, tile, axis, &mut est);
            if ret.failed() {
                return cost.take(ret);
            }
            self.is_rail_station_bridge_above_ok(
                ret,
                tile,
                spec,
                StationType::RailWaypoint,
                StationGfx::from_base(gfx.wrapping_add(axis.to_underlying())),
            );
            if ret.failed() {
                return cost.take(ret);
            }
            tile = tile + offset;
        }
        let mut wp = self.find_joining_base_station(JoiningStation {
            out: ret,
            existing_station: est,
            station_to_join,
            adjacent: args.adjacent,
            ta: new_location,
            waypoint: true,
            road: false,
            error_message: STR_ERROR_MUST_REMOVE_RAILWAYPOINT_FIRST,
        });
        if ret.failed() {
            return cost.take(ret);
        }
        /* Check if there is an already existing, deleted, waypoint close to us that we can reuse. */
        let center_tile = start_tile + u32::from(count / 2).wrapping_mul(offset);
        if wp.is_null() && reuse {
            wp = self.find_deleted_waypoint_close_to(
                center_tile,
                STR_SV_STNAME_WAYPOINT,
                current_company(),
                false,
            );
        }
        if !wp.is_null() {
            /* Reuse an existing waypoint. */
            if base_station_base::owner(wp) != current_company() {
                return cost.error(STR_ERROR_TOO_CLOSE_TO_ANOTHER_WAYPOINT);
            }
            /* Check if we want to expand an already existing waypoint. */
            if base_station_base::train_station(wp).tile != TileIndex::INVALID_TILE {
                new_location = self.can_expand_rail_station(ret, wp, new_location);
                if ret.failed() {
                    return cost.take(ret);
                }
            }
            self.before_add_rect(
                ret,
                wp,
                TileArea {
                    tile: start_tile,
                    w: u16::from(width),
                    h: u16::from(height),
                },
                StationRectMode::ADD_TEST,
            );
            if ret.failed() {
                return cost.take(ret);
            }
        } else if !BaseStation::can_allocate_item(self.shared, 1) {
            /* Check if we can create a new waypoint. */
            return cost.error(STR_ERROR_TOO_MANY_STATIONS_LOADING);
        }
        /* Check if we can allocate a custom spec to this waypoint. */
        let specindex = crate::station_association::allocate(spec, wp);
        if !specindex.valid {
            return cost.error(STR_ERROR_TOO_MANY_STATION_SPECS);
        }
        if !flags.test(DoCommandFlag::Execute) {
            return;
        }
        if wp.is_null() {
            wp = (self.s.new_waypoint)(start_tile.base());
        } else if !is_in_use(wp) {
            /* Move existing (recently deleted) waypoint to the new location */
            base_station_base::set_xy(wp, start_tile);
        }
        let owner = crate::map_func::World::new(self.shared).owner(start_tile);
        base_station_base::set_owner(wp, owner);
        self.before_add_rect(
            ret,
            wp,
            TileArea {
                tile: start_tile,
                w: u16::from(width),
                h: u16::from(height),
            },
            StationRectMode::ADD_TRY,
        );
        crate::station_association::assign(spec, wp, specindex.value);
        base_station_base::set_delete_ctr(wp, 0);
        base_station_base::add_facilities(
            wp,
            StationFacilities::from_element(StationFacility::Train),
        );
        base_station_base::set_build_date(wp, crate::timer_game_common::calendar_date());
        base_station_base::set_string_id(wp, STR_SV_STNAME_WAYPOINT);
        base_station_base::set_train_station(wp, new_location);
        if base_station_base::town(wp).is_null() {
            make_default_name(&crate::map_func::World::new(self.shared), WaypointRef(wp));
        }
        update_virt_coord(self.shared, wp);
        let infrastructure = CompanyInfrastructure::get(self.shared, base_station_base::owner(wp));
        let id = base_station_base::index(wp);
        let world = crate::map_func::World::new(self.shared);
        let mut tile = start_tile;
        for i in 0..count {
            let gfx = Self::rail_station_tile_layout_gfx(layout, u32::from(i), count, 1).base();
            let old_specindex = if world.has_station_tile_rail(tile) {
                world.get_custom_station_spec_index(tile)
            } else {
                0
            };
            if !world.has_station_tile_rail(tile) {
                unsafe {
                    CompanyInfrastructure::add_station(infrastructure, 1);
                };
            }
            let track = crate::track_func::axis_to_track(axis);
            let reserved = if world.is_tile_type(tile, TileType::MP_RAILWAY) {
                crate::bitmath_func::has_bit(
                    world.get_rail_reservation_track_bits(tile).to_underlying(),
                    track.to_underlying(),
                )
            } else {
                world.has_station_reservation(tile)
            };
            world.make_rail_waypoint(tile, owner, id, axis, gfx, world.get_rail_type(tile));
            world.set_custom_station_spec_index(tile, specindex.value);
            self.set_rail_station_tile_flags(tile, spec);
            world.set_rail_station_reservation(tile, reserved);
            mark_tile_dirty_by_tile(self.shared, tile);
            crate::station_association::deallocate(self.shared, wp, old_specindex);
            if spec.is_null() {
                (self.s.close_station_inspect)(tile.base());
            }
            crate::rail_yapf::yapf_notify_track_layout_change(tile, track);
            tile = tile + offset;
        }
        (self.command.infrastructure_dirty)(owner.base());
    }
    /// `CmdBuildRoadWaypoint`: build a road waypoint on an existing road.
    fn cmd_build_road_waypoint(&self, call: WaypointCall<'_>, args: CmdBuildRoadWaypoint) {
        // Resolve at the first original access; the raw pointer retains no Rust borrow.
        let mut infrastructure_ptr: *mut CompanyInfrastructure = std::ptr::null_mut();
        w::hit(w::WAYPOINT_BUILD_ROAD);
        let (cost, ret, flags) = (call.cost, call.ret, call.flags);
        let (start_tile, axis, width, height) =
            (args.start_tile, args.axis, args.width, args.height);
        let spec_class = args.spec_class;
        if !crate::direction_func::is_valid_axis(axis) {
            return crate::command_func::cmd_error(cost);
        }
        /* Check if the given station class is valid */
        if u32::from(spec_class.to_underlying()) >= RoadStopClass::get_class_count() {
            return crate::command_func::cmd_error(cost);
        }
        let cls = RoadStopClass::get(spec_class);
        if !crate::newgrf_station::is_waypoint_class(cls.global_id()) {
            return crate::command_func::cmd_error(cost);
        }
        if u32::from(args.spec_index) >= cls.get_spec_count() {
            return crate::command_func::cmd_error(cost);
        }
        let roadstopspec = RoadStopClass::get(spec_class).get_spec(u32::from(args.spec_index));
        let Some((count, reuse, station_to_join)) =
            self.waypoint_parts_and_join(axis, width, height, args.station_to_join)
        else {
            return crate::command_func::cmd_error(cost);
        };
        let roadstop_area = TileArea {
            tile: start_tile,
            w: u16::from(width),
            h: u16::from(height),
        };
        /* Total road stop cost. */
        let unit_cost = if roadstopspec.is_null() {
            crate::company::price(crate::economy_type::Price::PR_BUILD_STATION_TRUCK)
        } else {
            crate::newgrf_roadstop::get_build_cost(
                roadstopspec,
                crate::economy_type::Price::PR_BUILD_STATION_TRUCK,
            )
        };
        let ddir = crate::direction_func::axis_to_diag_dir(axis);
        let mut est = StationID::Invalid;
        self.calculate_road_stop_cost(RoadStopCost {
            cost,
            ret,
            tile_area: roadstop_area,
            flags,
            is_drive_through: true,
            station_type: StationType::RoadWaypoint,
            roadstopspec,
            axis,
            ddir,
            est: &mut est,
            rt: RoadType::INVALID_ROADTYPE,
            unit_cost,
        });
        if cost.failed() {
            return;
        }
        let mut wp = self.find_joining_base_station(JoiningStation {
            out: ret,
            existing_station: est,
            station_to_join,
            adjacent: args.adjacent,
            ta: roadstop_area,
            waypoint: true,
            road: true,
            error_message: STR_ERROR_MUST_REMOVE_ROADWAYPOINT_FIRST,
        });
        if ret.failed() {
            return cost.take(ret);
        }
        /* Check if there is an already existing, deleted, waypoint close to us that we can reuse. */
        let offset = self.offs_by_other_axis(axis);
        let center_tile = start_tile + u32::from(count / 2).wrapping_mul(offset);
        if wp.is_null() && reuse {
            wp = self.find_deleted_waypoint_close_to(
                center_tile,
                STR_SV_STNAME_WAYPOINT,
                current_company(),
                true,
            );
        }
        if !wp.is_null() {
            /* Reuse an existing waypoint. */
            if !crate::waypoint_base::is_road(wp) {
                return crate::command_func::cmd_error(cost);
            }
            if base_station_base::owner(wp) != current_company() {
                return cost.error(STR_ERROR_TOO_CLOSE_TO_ANOTHER_WAYPOINT);
            }
            self.before_add_rect(ret, wp, roadstop_area, StationRectMode::ADD_TEST);
            if ret.failed() {
                return cost.take(ret);
            }
        } else if !BaseStation::can_allocate_item(self.shared, 1) {
            /* Check if we can create a new waypoint. */
            return cost.error(STR_ERROR_TOO_MANY_STATIONS_LOADING);
        }
        /* Check if we can allocate a custom spec to this waypoint. */
        let Some(specindex) = crate::newgrf_roadstop::allocate_spec_to_road_stop(roadstopspec, wp)
        else {
            return cost.error(STR_ERROR_TOO_MANY_STATION_SPECS);
        };
        if !flags.test(DoCommandFlag::Execute) {
            return;
        }
        if wp.is_null() {
            wp = (self.s.new_waypoint)(start_tile.base());
            crate::waypoint_base::set_road(wp);
        } else if !is_in_use(wp) {
            /* Move existing (recently deleted) waypoint to the new location */
            base_station_base::set_xy(wp, start_tile);
        }
        let owner = current_company();
        base_station_base::set_owner(wp, owner);
        self.before_add_rect(ret, wp, roadstop_area, StationRectMode::ADD_TRY);
        crate::newgrf_roadstop::assign_spec_to_road_stop(roadstopspec, wp, specindex);
        if !roadstopspec.is_null() {
            /* Include this road stop spec's animation trigger bitmask
             * in the station's cached copy. */
            base_station_base::set_cached_roadstop_anim_triggers(
                wp,
                base_station_base::cached_roadstop_anim_triggers(wp).with(
                    crate::raw_field::read_field!(roadstopspec, animation.triggers),
                ),
            );
        }
        base_station_base::set_delete_ctr(wp, 0);
        let facilities = StationFacilities::from_element(StationFacility::BusStop)
            .with(StationFacilities::from_element(StationFacility::TruckStop));
        base_station_base::add_facilities(wp, facilities);
        base_station_base::set_build_date(wp, crate::timer_game_common::calendar_date());
        base_station_base::set_string_id(wp, STR_SV_STNAME_WAYPOINT);
        if base_station_base::town(wp).is_null() {
            make_default_name(&crate::map_func::World::new(self.shared), WaypointRef(wp));
        }
        update_virt_coord(self.shared, wp);
        let id = base_station_base::index(wp);
        let world = crate::map_func::World::new(self.shared);
        let replacement_spec_index = i32::from(specindex);
        /* Check every tile in the area. */
        for cur_tile in roadstop_area.tiles(self.map()) {
            let tile = cur_tile;
            /* Get existing road types and owners before any tile clearing */
            let road_rt = if world.may_have_road(tile) {
                world.get_road_type(tile, RoadTramType::RTT_ROAD)
            } else {
                RoadType::INVALID_ROADTYPE
            };
            let tram_rt = if world.may_have_road(tile) {
                world.get_road_type(tile, RoadTramType::RTT_TRAM)
            } else {
                RoadType::INVALID_ROADTYPE
            };
            let road_owner = if road_rt == RoadType::INVALID_ROADTYPE {
                owner
            } else {
                world.get_road_owner(tile, RoadTramType::RTT_ROAD)
            };
            let tram_owner = if tram_rt == RoadType::INVALID_ROADTYPE {
                owner
            } else {
                world.get_road_owner(tile, RoadTramType::RTT_TRAM)
            };
            if crate::station_map::is_road_waypoint_tile(tile, self.shared) {
                self.remove_road_waypoint_stop(ret, tile, flags, replacement_spec_index);
            }
            self.area_add(base_station_base::road_waypoint_area(wp), cur_tile);
            self.before_add_tile(ret, wp, cur_tile, StationRectMode::ADD_TRY);
            /* Update company infrastructure counts. If the current tile is a normal road tile, remove the old
             * bits first. */
            if world.is_normal_road_tile(cur_tile) {
                self.update_company_road_infrastructure(
                    road_rt,
                    road_owner,
                    -(world
                        .get_road_bits(cur_tile, RoadTramType::RTT_ROAD)
                        .to_underlying()
                        .count_ones() as i32),
                );
                self.update_company_road_infrastructure(
                    tram_rt,
                    tram_owner,
                    -(world
                        .get_road_bits(cur_tile, RoadTramType::RTT_TRAM)
                        .to_underlying()
                        .count_ones() as i32),
                );
            }
            self.update_company_road_infrastructure(
                road_rt,
                road_owner,
                ROAD_STOP_TRACKBIT_FACTOR as i32,
            );
            self.update_company_road_infrastructure(
                tram_rt,
                tram_owner,
                ROAD_STOP_TRACKBIT_FACTOR as i32,
            );
            world.make_drive_through_road_stop(
                cur_tile,
                crate::station_map::MakeDriveThroughRoadStop {
                    station: owner,
                    road: road_owner,
                    tram: tram_owner,
                    sid: id,
                    rst: StationType::RoadWaypoint,
                    road_rt,
                    tram_rt,
                    a: axis,
                },
            );
            world.set_custom_road_stop_spec_index(cur_tile, specindex);
            if !roadstopspec.is_null() {
                base_station_base::set_road_stop_random_bits(wp, cur_tile, 0);
            }
            unsafe {
                CompanyInfrastructure::add_station(
                    {
                        if infrastructure_ptr.is_null() {
                            infrastructure_ptr = CompanyInfrastructure::get(self.shared, owner);
                        }
                        infrastructure_ptr
                    },
                    1,
                );
            };
            mark_tile_dirty_by_tile(self.shared, cur_tile);
        }
        (self.command.infrastructure_dirty)(owner.base());
    }
    /// `CmdBuildBuoy`: build a buoy.
    fn cmd_build_buoy(&self, call: WaypointCall<'_>, args: CmdBuildBuoy) {
        w::hit(w::WAYPOINT_BUILD_BUOY);
        let (cost, ret, flags, tile) = (call.cost, call.ret, call.flags, args.tile);
        let world = crate::map_func::World::new(self.shared);
        if tile == 0 || !world.has_tile_water_ground(tile) {
            return cost.error(STR_ERROR_SITE_UNSUITABLE);
        }
        // `IsBuoyBridgeAboveOk`.
        self.default_bridge_above_ok(ret, tile, StationType::Buoy, StationGfx::from_base(0));
        if ret.failed() {
            return cost.take(ret);
        }
        if !world.tile_flat(tile) {
            return cost.error(STR_ERROR_SITE_UNSUITABLE);
        }
        /* Check if there is an already existing, deleted, waypoint close to us that we can reuse. */
        let mut wp = self.find_deleted_waypoint_close_to(
            tile,
            STR_SV_STNAME_BUOY,
            CompanyID::OWNER_NONE,
            false,
        );
        if wp.is_null() && !BaseStation::can_allocate_item(self.shared, 1) {
            return cost.error(STR_ERROR_TOO_MANY_STATIONS_LOADING);
        }
        cost.set(crate::company::price(
            crate::economy_type::Price::PR_BUILD_WAYPOINT_BUOY,
        ));
        if !world.is_water_tile(tile) {
            crate::landscape_cmd::clear_command(
                self.command,
                ret.0,
                tile,
                flags | DoCommandFlags::from_element(DoCommandFlag::Auto),
            );
            if ret.failed() {
                return cost.take(ret);
            }
            cost.add_cost(ret.get_cost());
        }
        if !flags.test(DoCommandFlag::Execute) {
            return;
        }
        if wp.is_null() {
            wp = (self.s.new_waypoint)(tile.base());
        } else {
            /* Move existing (recently deleted) buoy to the new location */
            base_station_base::set_xy(wp, tile);
            waypoint_view_invalidation(wp);
        }
        self.before_add_tile(ret, wp, tile, StationRectMode::ADD_TRY);
        base_station_base::set_string_id(wp, STR_SV_STNAME_BUOY);
        base_station_base::add_facilities(
            wp,
            StationFacilities::from_element(StationFacility::Dock),
        );
        base_station_base::set_owner(wp, CompanyID::OWNER_NONE);
        base_station_base::set_build_date(wp, crate::timer_game_common::calendar_date());
        if base_station_base::town(wp).is_null() {
            make_default_name(&crate::map_func::World::new(self.shared), WaypointRef(wp));
        }
        world.make_buoy(
            tile,
            base_station_base::index(wp),
            world.get_water_class(tile),
        );
        self.check_for_docking_tile(tile);
        mark_tile_dirty_by_tile(self.shared, tile);
        // SAFETY: the getter lends the process-lifetime water table.
        let water = unsafe { &*(self.shared.water_services)() };
        crate::water::Flood::new(&world, water).clear_neighbour_non_flooding_states(tile);
        update_virt_coord(self.shared, wp);
        waypoint_view_invalidation(wp);
    }
    /// `RemoveBuoy`: remove a buoy. The tile is a buoy tile.
    pub(super) fn remove_buoy(&self, cost: Cost<'_>, tile: TileIndex, flags: DoCommandFlags) {
        w::hit(w::WAYPOINT_REMOVE_BUOY);
        /* XXX: strange stuff, allow clearing as invalid company when clearing landscape */
        if !crate::company_base::is_valid_id(self.shared, current_company())
            && !flags.test(DoCommandFlag::Bankrupt)
        {
            return cost.error(StringID::INVALID_STRING_ID);
        }
        let world = crate::map_func::World::new(self.shared);
        let wp = Waypoint::get_by_tile(&world, tile);
        if self.has_station_in_use(base_station_base::index(wp), false, current_company()) {
            return cost.error(STR_ERROR_BUOY_IS_IN_USE);
        }
        if flags.test(DoCommandFlag::Bankrupt) {
            w::hit(w::WAYPOINT_BANKRUPT);
        }
        /* remove the buoy if there is a ship on tile when company goes bankrupt... */
        if !flags.test(DoCommandFlag::Bankrupt) {
            self.command.no_vehicle(cost.0, tile);
            if cost.failed() {
                return;
            }
        }
        if flags.test(DoCommandFlag::Execute) {
            base_station_base::reset_facilities(
                wp,
                StationFacilities::from_element(StationFacility::Dock),
            );
            waypoint_view_invalidation(wp);
            /* We have to set the water tile's state to the same state as before the
             * buoy was placed. Otherwise one could plant a buoy on a canal edge,
             * remove it and flood the land (if the canal edge is at level 0) */
            // SAFETY: the getter lends the process-lifetime water table.
            let water = unsafe { &*(self.shared.water_services)() };
            crate::water::make_water_keeping_class(self.shared, water, tile, world.owner(tile));
            self.after_remove_tile(wp, tile);
            update_virt_coord(self.shared, wp);
            base_station_base::set_delete_ctr(wp, 0);
        }
        cost.set(crate::company::price(
            crate::economy_type::Price::PR_CLEAR_WAYPOINT_BUOY,
        ));
    }
}
/// # Safety
/// All native costs remain live; callbacks do not retain them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_waypoint_build_rail(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    start: u32,
    axis: u8,
    width: u8,
    height: u8,
    class: u16,
    index: u16,
    target: u16,
    adjacent: bool,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_build_rail_waypoint(
        WaypointCall {
            cost: c.c(cost),
            ret: c.c(ret),
            flags: DoCommandFlags::from_base(flags),
        },
        CmdBuildRailWaypoint {
            start_tile: TileIndex::from_base(start),
            axis: Axis::from_underlying(axis),
            width,
            height,
            spec_class: StationClassID::from_underlying(class),
            spec_index: index,
            station_to_join: StationID::from_base(target),
            adjacent,
        },
    );
}
/// # Safety
/// Tables, native costs, serialized map/pool and specs remain live for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_waypoint_build_road(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    start: u32,
    axis: u8,
    width: u8,
    height: u8,
    class: u16,
    index: u16,
    target: u16,
    adjacent: bool,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_build_road_waypoint(
        WaypointCall {
            cost: c.c(cost),
            ret: c.c(ret),
            flags: DoCommandFlags::from_base(flags),
        },
        CmdBuildRoadWaypoint {
            start_tile: TileIndex::from_base(start),
            axis: Axis::from_underlying(axis),
            width,
            height,
            spec_class: RoadStopClassID::from_underlying(class),
            spec_index: index,
            station_to_join: StationID::from_base(target),
            adjacent,
        },
    );
}
/// # Safety
/// Tables, native costs and serialized map/pool remain live for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_waypoint_build_buoy(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_build_buoy(
        WaypointCall {
            cost: c.c(cost),
            ret: c.c(ret),
            flags: DoCommandFlags::from_base(flags),
        },
        CmdBuildBuoy {
            tile: TileIndex::from_base(tile),
        },
    );
}
