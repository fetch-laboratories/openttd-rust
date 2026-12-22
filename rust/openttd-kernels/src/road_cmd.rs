/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The road commands of `road_cmd.cpp`, with the road clear, owner, terraform and
//! build-above tile procs. Map writers without a Rust port, pools, company counters and
//! every `CommandCost` stay native. Nested commands run here under `command::nested` and
//! may reenter this module. No entry draws `Random`.
//!
//! Every entry builds one [`Ctx`] over the immutable process-lifetime tables and holds the
//! game-state mutex; Rust holds no reference to native state across a call, and every
//! `CommandCost` pointer is a distinct live native object for the synchronous call.
#![allow(clippy::too_many_lines, reason = "the original's long command bodies")]
use crate::bitmath_func::{has_bit, has_exactly_one_bit, kill_first_bit};
use crate::command_func::cmd_error;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_base::CompanyInfrastructure;
use crate::company_type::{CompanyID, MAX_COMPANIES, Owner};
use crate::container_func::include;
use crate::depot_base::{DEPOT_POOL, DepotRef};
use crate::depot_func::can_build_depot_by_tileh;
use crate::direction_func::{
    axis_to_diag_dir, diag_dir_to_axis, is_valid_axis, is_valid_diag_direction, other_axis,
    reverse_diag_dir,
};
use crate::direction_type::{Axis, DiagDirection};
use crate::economy_type::TUNNELBRIDGE_TRACKBIT_FACTOR;
use crate::economy_type::{
    LEVELCROSSING_TRACKBIT_FACTOR, Price, ROAD_DEPOT_TRACKBIT_FACTOR, ROAD_STOP_TRACKBIT_FACTOR,
};
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::house::HouseZone;
use crate::landscape_cmd::clear_command;
use crate::map_func::{Map, World};
use crate::movement::get_road_foundation;
use crate::openttd::GameMode;
use crate::rail::rail_no_level_crossings;
use crate::rail_cmd::{CmdRemoveSingleRail, CrossingRoad, RailCommandServices};
use crate::rail_map::RailTileType;
use crate::rail_yapf::yapf_notify_track_layout_change;
use crate::road::{
    get_road_tram_type, has_power_on_road, other_road_tram_type, road_build_cost, road_clear_cost,
    road_convert_cost, road_no_level_crossing, val_param_road_type,
};
use crate::road_func::{
    axis_to_road_bits, complement_road_bits, diag_dir_to_road_bits, is_straight_road,
    is_valid_road_bits, mirror_road_bits,
};
use crate::road_map::{RoadTileType, get_any_road_bits, is_valid_disallowed_road_directions};
use crate::road_type::{DisallowedRoadDirections, ROADTRAMTYPES, RoadBits, RoadTramType, RoadType};
use crate::script_object::PackCommand;
use crate::services::{
    CommandCost, CommandCostServices, CommandServices, Cost, RailMapServices, Services,
};
use crate::services_assert::native_assert;
use crate::slope_func::{
    get_highest_slope_corner, get_slope_max_z, is_slope_with_one_corner_raised, is_steep_slope,
    slope_with_one_corner_raised,
};
use crate::slope_type::{Foundation, Slope, VALID_LEVEL_CROSSING_SLOPES};
use crate::table::strings::{
    STR_ERROR_ALREADY_BUILT, STR_ERROR_BUILDING_MUST_BE_DEMOLISHED,
    STR_ERROR_CROSSING_DISALLOWED_RAIL, STR_ERROR_CROSSING_DISALLOWED_ROAD,
    STR_ERROR_FLAT_LAND_REQUIRED, STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION,
    STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS, STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST,
    STR_ERROR_MUST_REMOVE_ROAD_FIRST, STR_ERROR_NO_SUITABLE_ROAD, STR_ERROR_NO_SUITABLE_TRAMWAY,
    STR_ERROR_ONEWAY_ROADS_CAN_T_HAVE_JUNCTION, STR_ERROR_OWNED_BY,
    STR_ERROR_ROAD_WORKS_IN_PROGRESS, STR_ERROR_THERE_IS_NO_ROAD, STR_ERROR_THERE_IS_NO_TRAMWAY,
};
use crate::tile_type::{TileIndex, TileType};
use crate::tilearea::{DiagonalTileArea, OrthogonalTileArea, TileIterator};
use crate::town::{RatedTown, RatingChange, TownRatingCheckType, make_default_name};
use crate::town_type::TownHandle;
use crate::town_type::{
    RATING_ROAD_DOWN_STEP_EDGE, RATING_ROAD_DOWN_STEP_INNER, RATING_ROAD_MINIMUM, TownID,
};
use crate::track_func::axis_to_track;
use crate::track_type::TrackBits;
use crate::transport_type::TransportType;
use crate::tunnelbridge::get_tunnel_bridge_length;
use crate::vehicle::VehicleRef;
use crate::vehicle_func::vehicles_on_tile;
use crate::vehicle_type::VehicleType;
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};
use crate::witness as w;

/// Caller-owned native slot that holds a context only once a road vehicle builds.
#[repr(C)]
pub struct CommandSlot {
    _private: [u8; 0],
}

/// Borrowed native stack context supplied by the outer command or controller frame: the
/// road command table and the two results of one `CmdBuildRoad` call.
#[repr(C)]
pub struct CommandContext {
    pub services: *const RoadCommandServices,
    pub cost: *mut CommandCost,
    pub ret: *mut CommandCost,
}
#[allow(
    unsafe_code,
    reason = "the context's native table and stack results, live for the synchronous call"
)]
impl CommandContext {
    /// `Command<CMD_BUILD_ROAD>::Do(flags, tile, pieces, rt, toggle_drd, town_id)` into this
    /// context's native stack results.
    ///
    /// # Safety
    /// All context pointers denote live exclusive caller-owned stack storage.
    pub(crate) unsafe fn do_build(
        &self,
        flags: DoCommandFlags,
        tile: TileIndex,
        pieces: RoadBits,
        rt: RoadType,
        toggle_drd: DisallowedRoadDirections,
        town_id: TownID,
    ) {
        // SAFETY: immutable native tables and exclusive stack slots outlive the call.
        let x = unsafe { Ctx::new(&*self.services) };
        x.build_road_into(
            x.c(self.cost),
            x.c(self.ret),
            flags,
            CmdBuildRoad {
                tile,
                pieces,
                rt,
                toggle_drd,
                town_id,
            },
        );
    }
    /// `CommandCost::Succeeded` of the cost `do_build` returned.
    ///
    /// # Safety
    /// As `do_build`.
    pub(crate) unsafe fn succeeded(&self) -> bool {
        // SAFETY: As this function's contract.
        let costs = unsafe { &*(*(*self.services).rail_commands).cost };
        (costs.success)(self.cost)
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// Immutable native service table: the native callees of the road commands that have no
    /// Rust port.
    "OpenTTDRoadCommandServices" ["road_command"] => pub struct RoadCommandServices {
        /// The local authority table.
        pub authority: *const crate::town::AuthorityServices,
        /// `SetRoadDepotExitDirection`.
        pub depot_exit: extern "C" fn(u32, u8),
        /// `_settings_game.construction.extra_dynamite`.
        pub extra_dynamite: extern "C" fn() -> bool,
        /// `MakeRoadDepot(tile, owner, depot, dir, rt)`.
        pub make_depot: extern "C" fn(u32, u8, u16, u8, u8),
        /// The ground vehicle table, for `CargoChanged` and `delete v`.
        pub physics: &'static crate::ground_vehicle::Services = &crate::test_tables::GROUND_VEHICLE,
        /// The rail command table, shared with the road commands.
        pub rail_commands: *const RailCommandServices,
        /// `SetTownIndex`.
        pub set_town: extern "C" fn(u32, u16),
        /// The town table.
        pub town: *const crate::town::Leaves,
        /// `Town::IsValidID`.
        pub town_valid: extern "C" fn(u16) -> bool,
    }
}

/// `_invalid_tileh_slopes_road`: invalid `RoadBits` on slopes.
pub(crate) const INVALID_TILEH_SLOPES_ROAD: [[RoadBits; 15]; 2] = [
    /* The inverse of the mixable RoadBits on a leveled slope */
    [
        RoadBits::ROAD_NONE,                        // SLOPE_FLAT
        RoadBits::ROAD_NE.union(RoadBits::ROAD_SE), // SLOPE_W
        RoadBits::ROAD_NE.union(RoadBits::ROAD_NW), // SLOPE_S
        RoadBits::ROAD_NE,                          // SLOPE_SW
        RoadBits::ROAD_NW.union(RoadBits::ROAD_SW), // SLOPE_E
        RoadBits::ROAD_NONE,                        // SLOPE_EW
        RoadBits::ROAD_NW,                          // SLOPE_SE
        RoadBits::ROAD_NONE,                        // SLOPE_WSE
        RoadBits::ROAD_SE.union(RoadBits::ROAD_SW), // SLOPE_N
        RoadBits::ROAD_SE,                          // SLOPE_NW
        RoadBits::ROAD_NONE,                        // SLOPE_NS
        RoadBits::ROAD_NONE,                        // SLOPE_ENW
        RoadBits::ROAD_SW,                          // SLOPE_NE
        RoadBits::ROAD_NONE,                        // SLOPE_SEN
        RoadBits::ROAD_NONE,                        // SLOPE_NWS
    ],
    /* The inverse of the allowed straight roads on a slope
     * (with and without a foundation). */
    [
        RoadBits::ROAD_NONE, // SLOPE_FLAT
        RoadBits::ROAD_NONE, // SLOPE_W    Foundation
        RoadBits::ROAD_NONE, // SLOPE_S    Foundation
        RoadBits::ROAD_Y,    // SLOPE_SW
        RoadBits::ROAD_NONE, // SLOPE_E    Foundation
        RoadBits::ROAD_ALL,  // SLOPE_EW
        RoadBits::ROAD_X,    // SLOPE_SE
        RoadBits::ROAD_ALL,  // SLOPE_WSE
        RoadBits::ROAD_NONE, // SLOPE_N    Foundation
        RoadBits::ROAD_X,    // SLOPE_NW
        RoadBits::ROAD_ALL,  // SLOPE_NS
        RoadBits::ROAD_ALL,  // SLOPE_ENW
        RoadBits::ROAD_Y,    // SLOPE_NE
        RoadBits::ROAD_ALL,  // SLOPE_SEN
        RoadBits::ROAD_ALL,  // SLOPE_NW
    ],
];

/// `CmdBuildRoad`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildRoad {
    /// Tile where to build road.
    pub tile: TileIndex,
    /// Road pieces to build (`RoadBits`).
    pub pieces: RoadBits,
    /// Road type.
    pub rt: RoadType,
    /// Disallowed directions to toggle.
    pub toggle_drd: DisallowedRoadDirections,
    /// The town that is building the road (`TownID::Invalid()` if not applicable).
    pub town_id: TownID,
}

impl PackCommand for CmdBuildRoad {
    const PACKED_SIZE: usize = 9;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u8(self.pieces.to_underlying())
            .write_u8(self.rt.to_underlying())
            .write_u8(self.toggle_drd.to_underlying())
            .write_u16(self.town_id.base());
    }
}

/// `CmdBuildLongRoad`'s parameters.
#[derive(Clone, Copy)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "CmdBuildLongRoad's three bool parameters"
)]
pub(crate) struct CmdBuildLongRoad {
    /// End tile of drag.
    pub(crate) end_tile: TileIndex,
    /// Start tile of drag.
    pub(crate) start_tile: TileIndex,
    /// Road type.
    pub(crate) rt: RoadType,
    /// Direction.
    pub(crate) axis: Axis,
    /// Set road direction.
    pub(crate) drd: DisallowedRoadDirections,
    /// Start tile starts in the 2nd half of tile (p2 & 1). Only used if `is_ai` is set or if
    /// we are building a single tile.
    pub(crate) start_half: bool,
    /// End tile starts in the 2nd half of tile (p2 & 2). Only used if `is_ai` is set or if
    /// we are building a single tile.
    pub(crate) end_half: bool,
    /// Defines two different behaviors for this command:
    /// - false = Build up to an obstacle. Do not build the first and last roadbits unless
    ///   they can be connected to something, or if we are building a single tile
    /// - true = Fail if an obstacle is found. Always take into account `start_half` and
    ///   `end_half`. This behavior is used for scripts
    pub(crate) is_ai: bool,
}

impl PackCommand for CmdBuildLongRoad {
    const PACKED_SIZE: usize = 14;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.end_tile.base())
            .write_u32(self.start_tile.base())
            .write_u8(self.rt.to_underlying())
            .write_u8(self.axis.to_underlying())
            .write_u8(self.drd.to_underlying())
            .write_bool(self.start_half)
            .write_bool(self.end_half)
            .write_bool(self.is_ai);
    }
}

/// `CmdRemoveLongRoad`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdRemoveLongRoad {
    /// End tile of drag.
    pub(crate) end_tile: TileIndex,
    /// Start tile of drag.
    pub(crate) start_tile: TileIndex,
    /// Road type.
    pub(crate) rt: RoadType,
    /// Direction.
    pub(crate) axis: Axis,
    /// Start tile starts in the 2nd half of tile.
    pub(crate) start_half: bool,
    /// End tile starts in the 2nd half of tile (p2 & 2).
    pub(crate) end_half: bool,
}

impl PackCommand for CmdRemoveLongRoad {
    const PACKED_SIZE: usize = 12;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.end_tile.base())
            .write_u32(self.start_tile.base())
            .write_u8(self.rt.to_underlying())
            .write_u8(self.axis.to_underlying())
            .write_bool(self.start_half)
            .write_bool(self.end_half);
    }
}

/// `CmdBuildRoadDepot`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildRoadDepot {
    /// Tile where to build the depot.
    pub(crate) tile: TileIndex,
    /// Road type.
    pub(crate) rt: RoadType,
    /// Entrance direction.
    pub(crate) dir: DiagDirection,
}

impl PackCommand for CmdBuildRoadDepot {
    const PACKED_SIZE: usize = 6;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u8(self.rt.to_underlying())
            .write_u8(self.dir.to_underlying());
    }
}

/// `CmdConvertRoad`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdConvertRoad {
    /// End tile of road conversion drag.
    pub(crate) tile: TileIndex,
    /// Start tile of drag.
    pub(crate) area_start: TileIndex,
    /// New roadtype to convert to.
    pub(crate) to_type: RoadType,
    /// Build diagonally or not.
    pub(crate) diagonal: bool,
}

impl PackCommand for CmdConvertRoad {
    const PACKED_SIZE: usize = 10;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u32(self.area_start.base())
            .write_u8(self.to_type.to_underlying())
            .write_bool(self.diagonal);
    }
}

/// `CheckAllowRemoveRoad`'s parameters, less its command flags.
#[derive(Clone, Copy)]
pub(crate) struct CheckAllowRemoveRoad {
    /// The tile to remove the road from.
    pub tile: TileIndex,
    /// The roadbits that are going to be removed.
    pub remove: RoadBits,
    /// The actual owner of the roadbits of the tile.
    pub owner: Owner,
    /// The road type to remove the bits from.
    pub rtt: RoadTramType,
    /// Shall the town rating checked/affected.
    pub town_check: bool,
}

/// `RemoveRoad`'s parameters, less its command flags.
#[derive(Clone, Copy)]
pub(crate) struct RemoveRoad {
    /// Tile where to remove road from.
    pub tile: TileIndex,
    /// Roadbits to remove.
    pub pieces: RoadBits,
    /// Roadtype to remove.
    pub rtt: RoadTramType,
    /// Should we check if the town allows removal?
    pub town_check: bool,
}

/// `Company::Get(id)`, resolved at its first access in the entry.
struct CompanyRef {
    id: CompanyID,
    infrastructure: std::cell::Cell<*mut CompanyInfrastructure>,
}
impl CompanyRef {
    fn new(id: CompanyID) -> Self {
        Self {
            id,
            infrastructure: std::cell::Cell::new(std::ptr::null_mut()),
        }
    }
}

/// A town's owner, resolved at its first access in the entry.
type TownOwner = std::cell::OnceCell<*mut crate::town::State>;

/// `CanConvertUnownedRoadType`: checks the tile and returns whether the current player is
/// allowed to convert the roadtype to another roadtype without taking ownership.
fn can_convert_unowned_road_type(owner: Owner, rtt: RoadTramType) -> bool {
    owner == Owner::OWNER_NONE || (owner == Owner::OWNER_TOWN && rtt == RoadTramType::RTT_ROAD)
}

/// One synchronous road command entry: its tables and map descriptor.
struct Ctx<'a> {
    s: &'a RoadCommandServices,
    r: &'a RailCommandServices,
    shared: &'a Services,
    rail: &'a RailMapServices,
    cost: &'a CommandCostServices,
    command: &'a CommandServices,
    town: &'a crate::town::Leaves,
    authority: &'a crate::town::AuthorityServices,
    train: &'a crate::train::Leaves,
    world: World<'a>,
}

/// The entry's tables, and the operations whose native contracts hold for the synchronous
/// entry: company counters, scratch results, the town owner and the nested rail command.
#[allow(
    unsafe_code,
    reason = "the native tables, company infrastructure, town owners and scratch results of the synchronous entry"
)]
impl<'a> Ctx<'a> {
    /// The entry's context over the road command table and the tables it names.
    fn new(s: &'a RoadCommandServices) -> Self {
        // SAFETY: native immutable process-lifetime tables.
        let r = unsafe { &*s.rail_commands };
        let shared = unsafe { &*r.shared };
        Self {
            s,
            r,
            shared,
            rail: unsafe { &*r.rail },
            cost: unsafe { &*r.cost },
            command: unsafe { &*r.command },
            town: unsafe { &*s.town },
            authority: unsafe { &*s.authority },
            train: unsafe { &*r.train },
            world: World::new(shared),
        }
    }
    /// A native `CommandCost` local to the call of `body`.
    fn with_cost<T>(&self, body: impl for<'c> FnOnce(Cost<'c>) -> T) -> T {
        // SAFETY: the result lives only for the synchronous body.
        unsafe { crate::command::with_cost(self.cost, body) }
    }
    /// `c->infrastructure.road[rt] += delta` of the live company `c`.
    fn add_road_infrastructure(&self, c: &CompanyRef, rt: RoadType, delta: u32) {
        // SAFETY: the company is live and serialized; the road type indexes its array.
        unsafe { CompanyInfrastructure::add_road(self.company_get(c), rt, delta) };
    }
    /// `c->infrastructure.rail[rt] += delta` of the live company `c`.
    fn add_rail_infrastructure(&self, c: &CompanyRef, rt: crate::rail_type::RailType, delta: u32) {
        // SAFETY: the company is live and serialized; the rail type indexes its array.
        unsafe { CompanyInfrastructure::add_rail(self.company_get(c), rt, delta) };
    }
    /// The vehicle resolver table, for `Vehicle::index`.
    fn vehicle_resolver(&self) -> &crate::newgrf_vehicle::Services {
        // SAFETY: the vehicle table lends the immutable process-lifetime resolver table.
        unsafe { &*(self.s.physics.vehicle.newgrf)() }
    }
    /// The company table.
    fn company(&self) -> &crate::company::Services {
        // SAFETY: the command table lends the immutable process-lifetime company table.
        unsafe { &*(self.command.company)() }
    }
    /// `CheckforTownRating(flags, t, type)` into `out`; `owner` holds `t`'s owner once it
    /// resolves.
    fn check_for_town_rating(
        &self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        t: *const TownHandle,
        kind: TownRatingCheckType,
        owner: &TownOwner,
    ) {
        // SAFETY: `t` is a live native town or null; the tables and `out` are live.
        unsafe {
            crate::town::check_for_town_rating_resolving(
                self.authority,
                self.shared,
                self.cost,
                out.0,
                flags,
                crate::town::ResolvingTown { town: t, owner },
                kind,
            );
        }
    }
    /// `ChangeTownRating(t, add, max, flags)` of the live town `t`, whose owner resolves at
    /// its first access in the entry.
    fn change_town_rating(
        &self,
        t: *const TownHandle,
        owner: &TownOwner,
        add: i32,
        max: i32,
        flags: DoCommandFlags,
    ) {
        // SAFETY: the owner's access ends before the dirty-window service.
        unsafe {
            crate::town::change_town_rating(
                self.town,
                self.shared,
                RatedTown {
                    state: *owner.get_or_init(|| (self.shared.town_owner)(t)),
                    id: self.authority.index(t),
                    shell: t,
                },
                RatingChange {
                    company: self.current_company(),
                    add,
                    maximum: max,
                    flags,
                    bulldozer: crate::cheat::magic_bulldozer(),
                },
            );
        }
    }
    /// `DistanceSquare(tile, town->xy) > town->cache.squared_town_zone_radius[to_underlying(HouseZone::TownEdge)]`
    /// of the live town `town`, whose owner resolves here.
    fn is_beyond_town_edge(&self, tile: TileIndex, town: *const TownHandle) -> bool {
        let owner = (self.shared.town_owner)(town);
        // SAFETY: the live town's owner; the two field reads end here.
        let (xy, radius) = unsafe {
            (
                crate::town::position(owner),
                crate::town::squared_town_zone_radius(owner, HouseZone::TownEdge),
            )
        };
        self.map().distance_square(tile, xy) > radius
    }
    /// `Command<CMD_REMOVE_SINGLE_RAIL>::Do(flags, ...)` into `out`.
    fn remove_single_rail_command(
        &self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdRemoveSingleRail,
    ) {
        // SAFETY: the rail command table is live for the synchronous call.
        unsafe { crate::rail_cmd::remove_single_rail_command(self.r, out, flags, args) };
    }
}

/// Shared readers and the native callees, each in the original's vocabulary.
impl<'a> Ctx<'a> {
    fn map(&self) -> Map {
        self.world.dimensions
    }
    fn c(&self, cost: *mut CommandCost) -> Cost<'a> {
        Cost(cost, self.cost)
    }
    /// `Company::Get(c)`, resolved at its first access.
    fn company_get(&self, c: &CompanyRef) -> *mut CompanyInfrastructure {
        if c.infrastructure.get().is_null() {
            c.infrastructure
                .set(CompanyInfrastructure::get(self.shared, c.id));
        }
        c.infrastructure.get()
    }
    /// `_current_company`.
    fn current_company(&self) -> CompanyID {
        CompanyID::from_base((self.shared.current_company)())
    }
    /// `Company::IsValidID(c)`.
    fn company_is_valid_id(&self, c: CompanyID) -> bool {
        crate::company_base::is_valid_id(self.shared, c)
    }
    /// `Map::Size()`.
    fn map_size(&self) -> u32 {
        self.shared.map_size()
    }
    /// `MayHaveRoad`.
    fn may_have_road(&self, tile: TileIndex) -> bool {
        let present = self.world.may_have_road(tile);
        if !present {
            w::hit(w::ROAD_COMMANDS_NON_ROAD);
        }
        present
    }
    /// `MarkBridgeDirty`.
    fn mark_bridge_dirty(&self, tile: TileIndex) {
        crate::tunnelbridge::mark_bridge_dirty(self.shared, tile);
    }
    /// `MarkTileDirtyByTile`.
    fn mark_tile_dirty_by_tile(&self, tile: TileIndex) {
        (self.shared.mark_dirty)(tile.base());
    }
    /// `SetRoadBits`.
    fn set_road_bits(&self, tile: TileIndex, r: RoadBits, rtt: RoadTramType) {
        (self.shared.set_road_bits)(
            tile.base(),
            r.to_underlying(),
            u8::from(rtt.to_underlying()),
        );
    }
    /// `SetDisallowedRoadDirections`.
    fn set_disallowed_road_directions(&self, tile: TileIndex, drd: DisallowedRoadDirections) {
        (self.shared.set_road_directions)(tile.base(), drd.to_underlying());
    }
    /// `SetTownIndex`.
    fn set_town_index(&self, tile: TileIndex, index: TownID) {
        (self.s.set_town)(tile.base(), index.base());
    }
    /// `DirtyCompanyInfrastructureWindows`.
    fn dirty_company_infrastructure_windows(&self, company: CompanyID) {
        (self.command.infrastructure_dirty)(company.base());
    }
    /// `CheckOwnership(owner, tile)` into `out`.
    fn check_ownership(&self, out: Cost<'_>, owner: Owner, tile: TileIndex) {
        crate::company::check_ownership(self.company(), out, owner, tile);
    }
    /// `CheckTileOwnership(tile)` into `out`.
    fn check_tile_ownership(&self, out: Cost<'_>, tile: TileIndex) {
        crate::company::check_tile_ownership(self.company(), out, tile);
    }
    /// `EnsureNoVehicleOnGround(tile)` into `out`.
    fn ensure_no_vehicle_on_ground(&self, out: Cost<'_>, tile: TileIndex) {
        self.command.no_vehicle(out.0, tile);
    }
    /// `TunnelBridgeIsFree(tile, endtile)` into `out`.
    fn tunnel_bridge_is_free(&self, out: Cost<'_>, tile: TileIndex, endtile: TileIndex) {
        self.command.wormhole_free(out.0, tile, endtile, None);
    }
    /// `Command<CMD_LANDSCAPE_CLEAR>::Do(flags, tile)` into `out`.
    fn landscape_clear(&self, out: Cost<'_>, flags: DoCommandFlags, tile: TileIndex) {
        clear_command(self.command, out.0, tile, flags);
    }
    /// `CommandCost((rtt == RTT_TRAM) ? STR_ERROR_THERE_IS_NO_TRAMWAY : STR_ERROR_THERE_IS_NO_ROAD)`.
    fn no_road(out: Cost<'_>, rtt: RoadTramType) {
        out.error(if rtt == RoadTramType::RTT_TRAM {
            STR_ERROR_THERE_IS_NO_TRAMWAY
        } else {
            STR_ERROR_THERE_IS_NO_ROAD
        });
    }
    /// A nested `Command<...>::Do(flags, tile, ...)` running `body` with the nested
    /// command's flags.
    fn nested<T: Default>(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        mut body: impl FnMut(DoCommandFlags) -> T,
    ) -> T {
        crate::command::command_do(self.command, out, tile, flags, |flags| {
            // Each run of a nested body is a command entry, as the native dispatch's was.
            w::hit(w::ROAD_COMMANDS_ENTRIES);
            body(flags)
        })
    }
    /// `Command<CMD_BUILD_ROAD>::Do(flags, ...)` into `out`, with `ret` as the command's
    /// scratch result.
    fn build_road_into(
        &self,
        out: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdBuildRoad,
    ) {
        self.nested(out, args.tile, flags, |flags| {
            self.cmd_build_road(out, ret, flags, args);
        });
    }
    /// `Command<CMD_REMOVE_LONG_ROAD>::Do(flags, ...)` into `out`.
    fn remove_long_road_command(
        &self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdRemoveLongRoad,
    ) {
        self.with_cost(|last_error| {
            self.with_cost(|ret| {
                self.with_cost(|scratch| {
                    self.nested(out, args.end_tile, flags, |flags| {
                        self.cmd_remove_long_road(out, last_error, ret, scratch, flags, args)
                    });
                });
            });
        });
    }
    /// `Command<CMD_CONVERT_ROAD>::Do(flags, ...)` into `out`.
    fn convert_road_command(&self, out: Cost<'_>, flags: DoCommandFlags, args: CmdConvertRoad) {
        self.with_cost(|error| {
            self.with_cost(|ret| {
                self.nested(out, args.tile, flags, |flags| {
                    self.cmd_convert_road(out, error, ret, flags, args);
                });
            });
        });
    }

    /// `UpdateCompanyRoadInfrastructure`: update road infrastructure counts for a company.
    fn update_company_road_infrastructure(&self, rt: RoadType, o: Owner, count: i32) {
        if rt == RoadType::INVALID_ROADTYPE {
            return;
        }

        if !self.company_is_valid_id(o) {
            return;
        }
        let c = CompanyRef::new(o);

        self.add_road_infrastructure(&c, rt, count.cast_unsigned());
        self.dirty_company_infrastructure_windows(c.id);
    }

    /// `CheckAllowRemoveRoad`: is it allowed to remove the given road bits from the given
    /// tile? Writes a succeeded command when it is allowed to remove the road bits, a failed
    /// command otherwise.
    fn check_allow_remove_road(
        &self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        args: CheckAllowRemoveRoad,
    ) {
        let CheckAllowRemoveRoad {
            tile,
            remove,
            owner,
            rtt,
            town_check,
        } = args;
        if crate::session::game_mode() == GameMode::GM_EDITOR || remove == RoadBits::ROAD_NONE {
            return out.zero();
        }

        /* Water can always flood and towns can always remove "normal" road pieces.
         * Towns are not be allowed to remove non "normal" road pieces, like tram
         * tracks as that would result in trams that cannot turn. */
        if self.current_company() == Owner::OWNER_WATER
            || (rtt == RoadTramType::RTT_ROAD && !self.company_is_valid_id(self.current_company()))
        {
            return out.zero();
        }

        /* Only do the special processing if the road is owned
         * by a town */
        if owner != Owner::OWNER_TOWN {
            if owner == Owner::OWNER_NONE {
                return out.zero();
            }
            return self.check_ownership(out, owner, TileIndex::from_base(0));
        }

        if !town_check {
            return out.zero();
        }

        if crate::cheat::magic_bulldozer() {
            return out.zero();
        }

        let t = crate::town::spatial::closest_town_from_tile(self.shared, tile, u32::MAX);
        if t.is_null() {
            return out.zero();
        }
        w::hit(w::ROAD_COMMANDS_TOWN_REMOVE);

        /* check if you're allowed to remove the street owned by a town
         * removal allowance depends on difficulty setting */
        let owner = TownOwner::new();
        self.check_for_town_rating(out, flags, t, TownRatingCheckType::RoadRemove, &owner);
        if out.failed() {
            return;
        }

        /* Get a bitmask of which neighbouring roads has a tile */
        let mut n = RoadBits::ROAD_NONE;
        let present = get_any_road_bits(self.shared, tile, rtt, false);
        let map = self.map();
        if (present & RoadBits::ROAD_NE) != RoadBits::ROAD_NONE
            && (get_any_road_bits(self.shared, map.tile_add_xy(tile, -1, 0), rtt, false)
                & RoadBits::ROAD_SW)
                != RoadBits::ROAD_NONE
        {
            n |= RoadBits::ROAD_NE;
        }
        if (present & RoadBits::ROAD_SE) != RoadBits::ROAD_NONE
            && (get_any_road_bits(self.shared, map.tile_add_xy(tile, 0, 1), rtt, false)
                & RoadBits::ROAD_NW)
                != RoadBits::ROAD_NONE
        {
            n |= RoadBits::ROAD_SE;
        }
        if (present & RoadBits::ROAD_SW) != RoadBits::ROAD_NONE
            && (get_any_road_bits(self.shared, map.tile_add_xy(tile, 1, 0), rtt, false)
                & RoadBits::ROAD_NE)
                != RoadBits::ROAD_NONE
        {
            n |= RoadBits::ROAD_SW;
        }
        if (present & RoadBits::ROAD_NW) != RoadBits::ROAD_NONE
            && (get_any_road_bits(self.shared, map.tile_add_xy(tile, 0, -1), rtt, false)
                & RoadBits::ROAD_SE)
                != RoadBits::ROAD_NONE
        {
            n |= RoadBits::ROAD_NW;
        }

        let mut rating_decrease = RATING_ROAD_DOWN_STEP_EDGE;
        /* If 0 or 1 bits are set in n, or if no bits that match the bits to remove,
         * then allow it */
        if RoadBits::from_underlying(kill_first_bit(n.to_underlying())) != RoadBits::ROAD_NONE
            && (n & remove) != RoadBits::ROAD_NONE
        {
            /* you can remove all kind of roads with extra dynamite */
            if !(self.s.extra_dynamite)() {
                return (self.cost.error_param)(
                    out.0,
                    STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS.base(),
                    u64::from(self.authority.index(t).base()),
                );
            }
            rating_decrease = RATING_ROAD_DOWN_STEP_INNER;
        }
        self.change_town_rating(t, &owner, rating_decrease, RATING_ROAD_MINIMUM, flags);

        out.zero();
    }

    /// `RemoveRoad`: delete a piece of road.
    fn remove_road(&self, cost: Cost<'_>, flags: DoCommandFlags, args: RemoveRoad) {
        let RemoveRoad {
            tile,
            mut pieces,
            rtt,
            town_check,
        } = args;
        native_assert!(self.world.assertions() => pieces != RoadBits::ROAD_NONE);
        w::hit(w::ROAD_COMMANDS_REMOVE);

        let existing_rt = if self.may_have_road(tile) {
            self.world.get_road_type(tile, rtt)
        } else {
            RoadType::INVALID_ROADTYPE
        };
        /* The tile doesn't have the given road type */
        if existing_rt == RoadType::INVALID_ROADTYPE {
            return Self::no_road(cost, rtt);
        }

        match self.world.kind(tile) {
            TileType::MP_ROAD => {
                self.ensure_no_vehicle_on_ground(cost, tile);
                if cost.failed() {
                    return;
                }
            }

            TileType::MP_STATION => {
                if !self.world.is_drive_through_stop_tile(tile) {
                    return cmd_error(cost);
                }

                self.ensure_no_vehicle_on_ground(cost, tile);
                if cost.failed() {
                    return;
                }
            }

            TileType::MP_TUNNELBRIDGE => {
                if self.world.get_tunnel_bridge_transport_type(tile)
                    != TransportType::TRANSPORT_ROAD
                {
                    return cmd_error(cost);
                }
                self.tunnel_bridge_is_free(
                    cost,
                    tile,
                    self.world.get_other_tunnel_bridge_end(tile),
                );
                if cost.failed() {
                    return;
                }
            }

            _ => return cmd_error(cost),
        }

        self.check_allow_remove_road(
            cost,
            flags,
            CheckAllowRemoveRoad {
                tile,
                remove: pieces,
                owner: self.world.get_road_owner(tile, rtt),
                rtt,
                town_check,
            },
        );
        if cost.failed() {
            return;
        }

        if !self.world.is_tile_type(tile, TileType::MP_ROAD) {
            /* If it's the last roadtype, just clear the whole tile */
            if self.world.get_road_type(tile, other_road_tram_type(rtt))
                == RoadType::INVALID_ROADTYPE
            {
                return self.landscape_clear(cost, flags, tile);
            }

            cost.set(0);
            if self.world.is_tile_type(tile, TileType::MP_TUNNELBRIDGE) {
                w::hit(w::ROAD_COMMANDS_REMOVE_WORMHOLE);
                /* Removing any roadbit in the bridge axis removes the roadtype (that's the behaviour remove-long-roads needs) */
                if (axis_to_road_bits(diag_dir_to_axis(
                    self.world.get_tunnel_bridge_direction(tile),
                )) & pieces)
                    == RoadBits::ROAD_NONE
                {
                    return Self::no_road(cost, rtt);
                }

                let other_end = self.world.get_other_tunnel_bridge_end(tile);
                /* Pay for *every* tile of the bridge or tunnel */
                let len = get_tunnel_bridge_length(self.map(), other_end, tile).wrapping_add(2);
                cost.add_cost(
                    road_clear_cost(self.shared, existing_rt)
                        .saturating_mul(i64::from(len.wrapping_mul(2))),
                );
                if flags.test(DoCommandFlag::Execute) {
                    /* A full diagonal road tile has two road bits. */
                    self.update_company_road_infrastructure(
                        existing_rt,
                        self.world.get_road_owner(tile, rtt),
                        len.wrapping_mul(2)
                            .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR)
                            .cast_signed()
                            .wrapping_neg(),
                    );

                    self.world
                        .set_road_type(other_end, rtt, RoadType::INVALID_ROADTYPE);
                    self.world
                        .set_road_type(tile, rtt, RoadType::INVALID_ROADTYPE);

                    /* If the owner of the bridge sells all its road, also move the ownership
                     * to the owner of the other roadtype, unless the bridge owner is a town. */
                    let other_owner = self.world.get_road_owner(tile, other_road_tram_type(rtt));
                    if !self.world.is_tile_owner(tile, other_owner)
                        && !self.world.is_tile_owner(tile, Owner::OWNER_TOWN)
                    {
                        self.world.set_tile_owner(tile, other_owner);
                        self.world.set_tile_owner(other_end, other_owner);
                    }

                    /* Mark tiles dirty that have been repaved */
                    if self.world.is_bridge(tile) {
                        self.mark_bridge_dirty(tile);
                    } else {
                        self.mark_tile_dirty_by_tile(tile);
                        self.mark_tile_dirty_by_tile(other_end);
                    }
                }
            } else {
                w::hit(w::ROAD_COMMANDS_REMOVE_STOP);
                native_assert!(self.world.assertions() => self.world.is_drive_through_stop_tile(tile));
                cost.add_cost(road_clear_cost(self.shared, existing_rt).saturating_mul(2));
                if flags.test(DoCommandFlag::Execute) {
                    /* A full diagonal road tile has two road bits. */
                    self.update_company_road_infrastructure(
                        existing_rt,
                        self.world.get_road_owner(tile, rtt),
                        -2,
                    );
                    self.world
                        .set_road_type(tile, rtt, RoadType::INVALID_ROADTYPE);
                    self.mark_tile_dirty_by_tile(tile);
                }
            }
            return;
        }

        match self.world.get_road_tile_type(tile) {
            RoadTileType::Normal => {
                let mut tileh = self.world.tile_slope(tile);

                /* Steep slopes behave the same as slopes with one corner raised. */
                if is_steep_slope(tileh) {
                    tileh = slope_with_one_corner_raised(get_highest_slope_corner(tileh, || {
                        crate::services_assert::not_reached()
                    }));
                }

                let mut present = self.world.get_road_bits(tile, rtt);
                let other = self.world.get_road_bits(tile, other_road_tram_type(rtt));
                let f = get_road_foundation(tileh, present);

                if self.world.has_road_works(tile) && self.current_company() != Owner::OWNER_WATER {
                    return cost.error(STR_ERROR_ROAD_WORKS_IN_PROGRESS);
                }

                /* Autocomplete to a straight road
                 * @li if the bits of the other roadtypes result in another foundation
                 * @li if build on slopes is disabled */
                if (is_straight_road(other)
                    && (other
                        & INVALID_TILEH_SLOPES_ROAD[0]
                            [usize::from((tileh & Slope::SLOPE_ELEVATED).to_underlying())])
                        != RoadBits::ROAD_NONE)
                    || (tileh != Slope::SLOPE_FLAT && !self.shared.settings().build_on_slopes())
                {
                    pieces |= mirror_road_bits(pieces);
                }

                /* limit the bits to delete to the existing bits. */
                pieces &= present;
                if pieces == RoadBits::ROAD_NONE {
                    return Self::no_road(cost, rtt);
                }

                /* Now set present what it will be after the remove */
                present ^= pieces;

                /* Check for invalid RoadBit combinations on slopes */
                if tileh != Slope::SLOPE_FLAT
                    && present != RoadBits::ROAD_NONE
                    && (present
                        & INVALID_TILEH_SLOPES_ROAD[0]
                            [usize::from((tileh & Slope::SLOPE_ELEVATED).to_underlying())])
                        == present
                {
                    return cmd_error(cost);
                }

                if flags.test(DoCommandFlag::Execute) {
                    if self.world.has_road_works(tile) {
                        /* flooding tile with road works, don't forget to remove the effect vehicle too */
                        native_assert!(self.world.assertions() => self.current_company() == Owner::OWNER_WATER);
                        w::hit(w::ROAD_COMMANDS_FLOOD_WORKS);
                        self.delete_effect_vehicles_on(tile);
                    }

                    self.update_company_road_infrastructure(
                        existing_rt,
                        self.world.get_road_owner(tile, rtt),
                        pieces
                            .to_underlying()
                            .count_ones()
                            .cast_signed()
                            .wrapping_neg(),
                    );

                    if present == RoadBits::ROAD_NONE {
                        /* No other road type, just clear tile. */
                        if self.world.get_road_type(tile, other_road_tram_type(rtt))
                            == RoadType::INVALID_ROADTYPE
                        {
                            /* Includes MarkTileDirtyByTile() */
                            crate::ground::do_clear_square(tile, self.shared);
                        } else {
                            if rtt == RoadTramType::RTT_ROAD
                                && self.world.is_road_owner(tile, rtt, Owner::OWNER_TOWN)
                            {
                                /* Update nearest-town index */
                                let town = crate::town::spatial::calc_closest_town_from_tile(
                                    self.shared,
                                    tile,
                                    u32::MAX,
                                );
                                self.set_town_index(
                                    tile,
                                    if town.is_null() {
                                        TownID::Invalid
                                    } else {
                                        self.authority.index(town)
                                    },
                                );
                            }
                            if rtt == RoadTramType::RTT_ROAD {
                                self.set_disallowed_road_directions(
                                    tile,
                                    DisallowedRoadDirections::DRD_NONE,
                                );
                            }
                            self.set_road_bits(tile, RoadBits::ROAD_NONE, rtt);
                            self.world
                                .set_road_type(tile, rtt, RoadType::INVALID_ROADTYPE);
                            self.mark_tile_dirty_by_tile(tile);
                        }
                    } else {
                        /* When bits are removed, you *always* end up with something that
                         * is not a complete straight road tile. However, trams do not have
                         * onewayness, so they cannot remove it either. */
                        if rtt == RoadTramType::RTT_ROAD {
                            self.set_disallowed_road_directions(
                                tile,
                                DisallowedRoadDirections::DRD_NONE,
                            );
                        }
                        self.set_road_bits(tile, present, rtt);
                        self.mark_tile_dirty_by_tile(tile);
                    }
                }

                cost.set(
                    road_clear_cost(self.shared, existing_rt)
                        .saturating_mul(i64::from(pieces.to_underlying().count_ones())),
                );
                /* If we build a foundation we have to pay for it. */
                if f == Foundation::FOUNDATION_NONE
                    && get_road_foundation(tileh, present) != Foundation::FOUNDATION_NONE
                {
                    cost.add_cost(crate::company::price(Price::PR_BUILD_FOUNDATION));
                }
            }

            RoadTileType::Crossing => {
                w::hit(w::ROAD_COMMANDS_REMOVE_CROSSING);
                if (pieces & complement_road_bits(self.world.get_crossing_road_bits(tile)))
                    != RoadBits::ROAD_NONE
                {
                    return cmd_error(cost);
                }

                if flags.test(DoCommandFlag::Execute) {
                    crate::train::update_adjacent_level_crossing_tiles_on_level_crossing_removal(
                        self.train,
                        self.shared,
                        tile,
                        self.world.get_crossing_road_axis(tile),
                    );

                    /* A full diagonal road tile has two road bits. */
                    self.update_company_road_infrastructure(
                        existing_rt,
                        self.world.get_road_owner(tile, rtt),
                        -2,
                    );

                    let railtrack = self.world.get_crossing_rail_track(tile);
                    if self.world.get_road_type(tile, other_road_tram_type(rtt))
                        == RoadType::INVALID_ROADTYPE
                    {
                        let tracks = self.world.get_crossing_rail_bits(tile);
                        let reserved = self.world.has_crossing_reservation(tile);
                        (self.rail.make_rail_normal)(
                            tile.base(),
                            self.world.owner(tile).base(),
                            tracks.to_underlying(),
                            self.world.get_rail_type(tile).to_underlying(),
                        );
                        if reserved {
                            self.world.set_track_reservation(tile, tracks);
                        }

                        /* Update rail count for level crossings. The plain track should still be accounted
                         * for, so only subtract the difference to the level crossing cost. */
                        let owner = self.world.owner(tile);
                        if self.company_is_valid_id(owner) {
                            let c = CompanyRef::new(owner);
                            self.add_rail_infrastructure(
                                &c,
                                self.world.get_rail_type(tile),
                                (LEVELCROSSING_TRACKBIT_FACTOR - 1).wrapping_neg(),
                            );
                            self.dirty_company_infrastructure_windows(c.id);
                        }
                    } else {
                        self.world
                            .set_road_type(tile, rtt, RoadType::INVALID_ROADTYPE);
                    }
                    self.mark_tile_dirty_by_tile(tile);
                    yapf_notify_track_layout_change(tile, railtrack);
                }
                cost.set(road_clear_cost(self.shared, existing_rt).saturating_mul(2));
            }

            _ => cmd_error(cost),
        }
    }

    /// The flooding branch of `RemoveRoad`: delete each effect vehicle on `tile`, in
    /// `EffectVehicle::Iterate()` order. The iterator keeps the current index through the
    /// deletion and only then looks up the next live entry from it.
    fn delete_effect_vehicles_on(&self, tile: TileIndex) {
        let resolver = self.vehicle_resolver();
        let mut from = 0_u32;
        while let Some(v) = (self.shared.vehicle_next)(from) {
            let index = v.index(resolver).base();
            if v.r#type() == VehicleType::VEH_EFFECT
                && self
                    .map()
                    .tile_virt_xy(v.x_pos().cast_unsigned(), v.y_pos().cast_unsigned())
                    == tile
            {
                (self.s.physics.vehicle.destroy)(v);
            }
            from = index.wrapping_add(1);
        }
    }

    /// `CheckRoadSlope`: calculate the costs for roads on slopes into `out`. Aside modify the
    /// `RoadBits` to fit on the slopes.
    ///
    /// The `RoadBits` in `pieces` are modified too!
    fn check_road_slope(
        &self,
        out: Cost<'_>,
        mut tileh: Slope,
        pieces: &mut RoadBits,
        existing: RoadBits,
        other: RoadBits,
    ) {
        /* Remove already build pieces */
        *pieces &= !existing;

        /* If we can't build anything stop here */
        if *pieces == RoadBits::ROAD_NONE {
            return cmd_error(out);
        }

        /* All RoadBit combos are valid on flat land */
        if tileh == Slope::SLOPE_FLAT {
            return out.zero();
        }
        w::hit(w::ROAD_COMMANDS_SLOPE);

        /* Steep slopes behave the same as slopes with one corner raised. */
        if is_steep_slope(tileh) {
            tileh = slope_with_one_corner_raised(get_highest_slope_corner(tileh, || {
                crate::services_assert::not_reached()
            }));
        }

        /* Save the merge of all bits of the current type */
        let mut type_bits = existing | *pieces;

        /* Roads on slopes */
        if self.shared.settings().build_on_slopes()
            && (INVALID_TILEH_SLOPES_ROAD[0][usize::from(tileh.to_underlying())]
                & (other | type_bits))
                == RoadBits::ROAD_NONE
        {
            /* If we add leveling we've got to pay for it */
            if (other | existing) == RoadBits::ROAD_NONE {
                return out.set(crate::company::price(Price::PR_BUILD_FOUNDATION));
            }

            return out.zero();
        }

        /* Autocomplete uphill roads */
        *pieces |= mirror_road_bits(*pieces);
        type_bits = existing | *pieces;

        /* Uphill roads */
        if is_straight_road(type_bits)
            && (other == type_bits || other == RoadBits::ROAD_NONE)
            && (INVALID_TILEH_SLOPES_ROAD[1][usize::from(tileh.to_underlying())]
                & (other | type_bits))
                == RoadBits::ROAD_NONE
        {
            /* Slopes with foundation ? */
            if is_slope_with_one_corner_raised(tileh) {
                /* Prevent build on slopes if it isn't allowed */
                if self.shared.settings().build_on_slopes() {
                    /* If we add foundation we've got to pay for it */
                    if (other | existing) == RoadBits::ROAD_NONE {
                        return out.set(crate::company::price(Price::PR_BUILD_FOUNDATION));
                    }

                    return out.zero();
                }
            } else {
                if has_exactly_one_bit(existing.to_underlying())
                    && get_road_foundation(tileh, existing) == Foundation::FOUNDATION_NONE
                {
                    return out.set(crate::company::price(Price::PR_BUILD_FOUNDATION));
                }
                return out.zero();
            }
        }
        cmd_error(out);
    }

    /// `CmdBuildRoad`: build a piece of road.
    fn cmd_build_road(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdBuildRoad,
    ) {
        let CmdBuildRoad {
            tile,
            mut pieces,
            mut rt,
            toggle_drd,
            mut town_id,
        } = args;
        w::hit(w::ROAD_COMMANDS_BUILD);
        let mut company = self.current_company();
        cost.set(0);

        let mut existing = RoadBits::ROAD_NONE;
        let mut other_bits = RoadBits::ROAD_NONE;

        /* Road pieces are max 4 bitset values (NE, NW, SE, SW) and town can only be non-zero
         * if a non-company is building the road */
        if (self.company_is_valid_id(company) && town_id != TownID::Invalid)
            || (company == Owner::OWNER_TOWN && !(self.s.town_valid)(town_id.base()))
            || (company == Owner::OWNER_DEITY && town_id != TownID::Invalid)
        {
            return cmd_error(cost);
        }
        if company != Owner::OWNER_TOWN {
            let town =
                crate::town::spatial::calc_closest_town_from_tile(self.shared, tile, u32::MAX);
            town_id = if town.is_null() {
                TownID::Invalid
            } else {
                self.authority.index(town)
            };

            if company == Owner::OWNER_DEITY {
                company = Owner::OWNER_TOWN;

                /* If we are not within a town, we are not owned by the town */
                if town.is_null() || self.is_beyond_town_edge(tile, town) {
                    company = Owner::OWNER_NONE;
                }
            }
        }

        /* do not allow building 'zero' road bits, code wouldn't handle it */
        if pieces == RoadBits::ROAD_NONE
            || !is_valid_road_bits(pieces)
            || !is_valid_disallowed_road_directions(toggle_drd)
        {
            return cmd_error(cost);
        }
        if !val_param_road_type(self.shared, rt) {
            return cmd_error(cost);
        }

        let tileh = self.world.tile_slope(tile);
        let rtt = get_road_tram_type(rt);

        let mut need_to_clear = false;
        'do_clear: {
            match self.world.kind(tile) {
                TileType::MP_ROAD => match self.world.get_road_tile_type(tile) {
                    RoadTileType::Normal => {
                        if self.world.has_road_works(tile) {
                            return cost.error(STR_ERROR_ROAD_WORKS_IN_PROGRESS);
                        }

                        other_bits = self.world.get_road_bits(tile, other_road_tram_type(rtt));
                        if !self.world.has_tile_road_type(tile, rtt) {
                            break 'do_clear;
                        }

                        existing = self.world.get_road_bits(tile, rtt);
                        let crossing = !is_straight_road(existing | pieces);
                        if rtt == RoadTramType::RTT_ROAD
                            && (self.world.get_disallowed_road_directions(tile)
                                != DisallowedRoadDirections::DRD_NONE
                                || toggle_drd != DisallowedRoadDirections::DRD_NONE)
                            && crossing
                        {
                            /* Junctions cannot be one-way */
                            return cost.error(STR_ERROR_ONEWAY_ROADS_CAN_T_HAVE_JUNCTION);
                        }
                        if (existing & pieces) == pieces {
                            /* We only want to set the (dis)allowed road directions */
                            if toggle_drd != DisallowedRoadDirections::DRD_NONE
                                && rtt == RoadTramType::RTT_ROAD
                            {
                                w::hit(w::ROAD_COMMANDS_ONEWAY);
                                let owner = self.world.get_road_owner(tile, rtt);
                                if owner != Owner::OWNER_NONE {
                                    self.check_ownership(ret, owner, tile);
                                    if ret.failed() {
                                        return cost.take(ret);
                                    }
                                }

                                let dis_existing = self.world.get_disallowed_road_directions(tile);
                                let dis_new = dis_existing ^ toggle_drd;

                                /* We allow removing disallowed directions to break up
                                 * deadlocks, but adding them can break articulated
                                 * vehicles. As such, only when less is disallowed,
                                 * i.e. bits are removed, we skip the vehicle check. */
                                if dis_existing.to_underlying().count_ones()
                                    <= dis_new.to_underlying().count_ones()
                                {
                                    self.ensure_no_vehicle_on_ground(ret, tile);
                                    if ret.failed() {
                                        return cost.take(ret);
                                    }
                                }

                                /* Ignore half built tiles */
                                if flags.test(DoCommandFlag::Execute) && is_straight_road(existing)
                                {
                                    self.set_disallowed_road_directions(tile, dis_new);
                                    self.mark_tile_dirty_by_tile(tile);
                                }
                                return cost.zero();
                            }
                            return cost.error(STR_ERROR_ALREADY_BUILT);
                        }
                        /* Disallow breaking end-of-line of someone else
                         * so trams can still reverse on this tile. */
                        if rtt == RoadTramType::RTT_TRAM
                            && has_exactly_one_bit(existing.to_underlying())
                        {
                            let owner = self.world.get_road_owner(tile, rtt);
                            if self.company_is_valid_id(owner) {
                                self.check_ownership(ret, owner, TileIndex::from_base(0));
                                if ret.failed() {
                                    return cost.take(ret);
                                }
                            }
                        }
                    }

                    RoadTileType::Crossing => {
                        if road_no_level_crossing(self.shared, rt) {
                            return cost.error(STR_ERROR_CROSSING_DISALLOWED_ROAD);
                        }

                        other_bits = self.world.get_crossing_road_bits(tile);
                        if (pieces & complement_road_bits(other_bits)) != RoadBits::ROAD_NONE {
                            need_to_clear = true;
                            break 'do_clear;
                        }
                        pieces = other_bits; // we need to pay for both roadbits

                        if self.world.has_tile_road_type(tile, rtt) {
                            return cost.error(STR_ERROR_ALREADY_BUILT);
                        }
                    }

                    RoadTileType::Depot => {
                        if (get_any_road_bits(self.shared, tile, rtt, false) & pieces) == pieces {
                            return cost.error(STR_ERROR_ALREADY_BUILT);
                        }
                        need_to_clear = true;
                    }

                    _ => crate::services_assert::not_reached(),
                },

                TileType::MP_RAILWAY => {
                    if is_steep_slope(tileh) {
                        return cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION);
                    }

                    /* Level crossings may only be built on these slopes */
                    if !has_bit(VALID_LEVEL_CROSSING_SLOPES, tileh.to_underlying()) {
                        return cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION);
                    }

                    if !(self.r.crossing_with_competitor)()
                        && company != Owner::OWNER_TOWN
                        && company != Owner::OWNER_DEITY
                    {
                        self.check_tile_ownership(ret, tile);
                        if ret.failed() {
                            return cost.take(ret);
                        }
                    }

                    if self.world.get_rail_tile_type(tile) != RailTileType::Normal {
                        need_to_clear = true;
                        break 'do_clear;
                    }

                    if road_no_level_crossing(self.shared, rt) {
                        return cost.error(STR_ERROR_CROSSING_DISALLOWED_ROAD);
                    }

                    if rail_no_level_crossings(self.shared, self.world.get_rail_type(tile)) {
                        return cost.error(STR_ERROR_CROSSING_DISALLOWED_RAIL);
                    }

                    let roaddir = match self.world.get_track_bits(tile) {
                        TrackBits::TRACK_BIT_X => {
                            if (pieces & RoadBits::ROAD_X) != RoadBits::ROAD_NONE {
                                need_to_clear = true;
                                break 'do_clear;
                            }
                            Axis::AXIS_Y
                        }

                        TrackBits::TRACK_BIT_Y => {
                            if (pieces & RoadBits::ROAD_Y) != RoadBits::ROAD_NONE {
                                need_to_clear = true;
                                break 'do_clear;
                            }
                            Axis::AXIS_X
                        }

                        _ => {
                            need_to_clear = true;
                            break 'do_clear;
                        }
                    };

                    self.ensure_no_vehicle_on_ground(ret, tile);
                    if ret.failed() {
                        return cost.take(ret);
                    }
                    w::hit(w::ROAD_COMMANDS_BUILD_CROSSING);

                    if flags.test(DoCommandFlag::Execute) {
                        let railtrack = axis_to_track(other_axis(roaddir));
                        yapf_notify_track_layout_change(tile, railtrack);
                        /* Update company infrastructure counts. A level crossing has two road bits. */
                        self.update_company_road_infrastructure(rt, company, 2);

                        /* Update rail count for level crossings. The plain track is already
                         * counted, so only add the difference to the level crossing cost. */
                        let owner = self.world.owner(tile);
                        if self.company_is_valid_id(owner) {
                            let c = CompanyRef::new(owner);
                            self.add_rail_infrastructure(
                                &c,
                                self.world.get_rail_type(tile),
                                LEVELCROSSING_TRACKBIT_FACTOR - 1,
                            );
                            self.dirty_company_infrastructure_windows(c.id);
                        }

                        /* Always add road to the roadtypes (can't draw without it) */
                        let reserved = has_bit(
                            (self.rail.rail_reservation)(tile.base()).to_underlying(),
                            railtrack.to_underlying(),
                        );
                        (self.r.make_crossing)(
                            tile.base(),
                            company.base(),
                            company.base(),
                            self.world.owner(tile).base(),
                            roaddir.to_underlying(),
                            self.world.get_rail_type(tile).to_underlying(),
                            if rtt == RoadTramType::RTT_ROAD {
                                rt.to_underlying()
                            } else {
                                RoadType::INVALID_ROADTYPE.to_underlying()
                            },
                            if rtt == RoadTramType::RTT_TRAM {
                                rt.to_underlying()
                            } else {
                                RoadType::INVALID_ROADTYPE.to_underlying()
                            },
                            town_id.base(),
                        );
                        self.world.set_crossing_reservation(tile, reserved);
                        crate::train::update_level_crossing(
                            self.train,
                            self.shared,
                            tile,
                            false,
                            false,
                        );
                        crate::train::mark_dirty_adjacent_level_crossing_tiles(
                            self.train,
                            self.shared,
                            tile,
                            self.world.get_crossing_road_axis(tile),
                        );
                        self.mark_tile_dirty_by_tile(tile);
                    }
                    return cost.set(road_build_cost(self.shared, rt).saturating_mul(2));
                }

                TileType::MP_STATION => {
                    if (get_any_road_bits(self.shared, tile, rtt, false) & pieces) == pieces {
                        return cost.error(STR_ERROR_ALREADY_BUILT);
                    }
                    if !self.world.is_drive_through_stop_tile(tile) {
                        need_to_clear = true;
                        break 'do_clear;
                    }

                    let curbits = axis_to_road_bits(self.world.get_drive_through_stop_axis(tile));
                    if (pieces & !curbits) != RoadBits::ROAD_NONE {
                        need_to_clear = true;
                        break 'do_clear;
                    }
                    pieces = curbits; // we need to pay for both roadbits

                    if self.world.has_tile_road_type(tile, rtt) {
                        return cost.error(STR_ERROR_ALREADY_BUILT);
                    }
                }

                TileType::MP_TUNNELBRIDGE => {
                    if self.world.get_tunnel_bridge_transport_type(tile)
                        != TransportType::TRANSPORT_ROAD
                    {
                        need_to_clear = true;
                        break 'do_clear;
                    }
                    /* Only allow building the outer roadbit, so building long roads stops at existing bridges */
                    if mirror_road_bits(diag_dir_to_road_bits(
                        self.world.get_tunnel_bridge_direction(tile),
                    )) != pieces
                    {
                        need_to_clear = true;
                        break 'do_clear;
                    }
                    if self.world.has_tile_road_type(tile, rtt) {
                        return cost.error(STR_ERROR_ALREADY_BUILT);
                    }
                    /* Don't allow adding roadtype to the bridge/tunnel when vehicles are already driving on it */
                    self.tunnel_bridge_is_free(
                        ret,
                        tile,
                        self.world.get_other_tunnel_bridge_end(tile),
                    );
                    if ret.failed() {
                        return cost.take(ret);
                    }
                }

                _ => need_to_clear = true,
            }
        }

        if need_to_clear {
            w::hit(w::ROAD_COMMANDS_BUILD_CLEAR);
            self.landscape_clear(ret, flags, tile);
            if ret.failed() {
                return cost.take(ret);
            }
            cost.add_cost(ret.get_cost());
        }

        if other_bits != pieces {
            /* Check the foundation/slopes when adding road/tram bits */
            self.check_road_slope(ret, tileh, &mut pieces, existing, other_bits);
            /* Return an error if we need to build a foundation (ret != 0) but the
             * current setting is turned off */
            if ret.failed() || (ret.get_cost() != 0 && !self.shared.settings().build_on_slopes()) {
                return cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION);
            }
            cost.add_cost(ret.get_cost());
        }

        if !need_to_clear {
            if self.world.is_tile_type(tile, TileType::MP_ROAD) {
                /* Don't put the pieces that already exist */
                pieces &= complement_road_bits(existing);

                /* Check if new road bits will have the same foundation as other existing road types */
                if self.world.is_normal_road(tile) {
                    let slope = self.world.tile_slope(tile);
                    let found_new = get_road_foundation(slope, pieces | existing);

                    let bits = self.world.get_road_bits(tile, other_road_tram_type(rtt));
                    /* do not check if there are not road bits of given type */
                    if bits != RoadBits::ROAD_NONE && get_road_foundation(slope, bits) != found_new
                    {
                        return cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION);
                    }
                }
            }

            self.ensure_no_vehicle_on_ground(ret, tile);
            if ret.failed() {
                return cost.take(ret);
            }

            if self.world.is_normal_road_tile(tile) {
                /* If the road types don't match, try to convert only if vehicles of
                 * the new road type are not powered on the present road type and vehicles of
                 * the present road type are powered on the new road type. */
                let existing_rt = self.world.get_road_type(tile, rtt);
                if existing_rt != RoadType::INVALID_ROADTYPE && existing_rt != rt {
                    if has_power_on_road(self.shared, rt, existing_rt) {
                        rt = existing_rt;
                    } else if has_power_on_road(self.shared, existing_rt, rt) {
                        self.convert_road_command(
                            ret,
                            flags,
                            CmdConvertRoad {
                                tile,
                                area_start: tile,
                                to_type: rt,
                                diagonal: false,
                            },
                        );
                        if ret.failed() {
                            return cost.take(ret);
                        }
                        cost.add_cost(ret.get_cost());
                    } else {
                        return cmd_error(cost);
                    }
                }
            }
        }

        let mut num_pieces =
            if !need_to_clear && self.world.is_tile_type(tile, TileType::MP_TUNNELBRIDGE) {
                /* There are 2 pieces on *every* tile of the bridge or tunnel */
                get_tunnel_bridge_length(
                    self.map(),
                    self.world.get_other_tunnel_bridge_end(tile),
                    tile,
                )
                .wrapping_add(2)
                .wrapping_mul(2)
            } else {
                /* Count pieces */
                pieces.to_underlying().count_ones()
            };

        cost.add_cost(road_build_cost(self.shared, rt).saturating_mul(i64::from(num_pieces)));

        if flags.test(DoCommandFlag::Execute) {
            match self.world.kind(tile) {
                TileType::MP_ROAD => {
                    let rttype = self.world.get_road_tile_type(tile);
                    if existing == RoadBits::ROAD_NONE || rttype == RoadTileType::Crossing {
                        self.world.set_road_type(tile, rtt, rt);
                        self.world.set_road_owner(tile, rtt, company);
                        if rtt == RoadTramType::RTT_ROAD {
                            self.set_town_index(tile, town_id);
                        }
                    }
                    if rttype != RoadTileType::Crossing {
                        self.set_road_bits(tile, existing | pieces, rtt);
                    }
                }

                TileType::MP_TUNNELBRIDGE => {
                    w::hit(w::ROAD_COMMANDS_BUILD_WORMHOLE);
                    let other_end = self.world.get_other_tunnel_bridge_end(tile);

                    self.world.set_road_type(other_end, rtt, rt);
                    self.world.set_road_type(tile, rtt, rt);
                    self.world.set_road_owner(other_end, rtt, company);
                    self.world.set_road_owner(tile, rtt, company);

                    /* Mark tiles dirty that have been repaved */
                    if self.world.is_bridge(tile) {
                        self.mark_bridge_dirty(tile);
                    } else {
                        self.mark_tile_dirty_by_tile(other_end);
                        self.mark_tile_dirty_by_tile(tile);
                    }
                }

                TileType::MP_STATION => {
                    w::hit(w::ROAD_COMMANDS_BUILD_STOP);
                    native_assert!(self.world.assertions() => self.world.is_drive_through_stop_tile(tile));
                    self.world.set_road_type(tile, rtt, rt);
                    self.world.set_road_owner(tile, rtt, company);
                }

                _ => (self.r.make_road)(
                    tile.base(),
                    CrossingRoad {
                        bits: pieces,
                        road_type: if rtt == RoadTramType::RTT_ROAD {
                            rt
                        } else {
                            RoadType::INVALID_ROADTYPE
                        },
                        tram_type: if rtt == RoadTramType::RTT_TRAM {
                            rt
                        } else {
                            RoadType::INVALID_ROADTYPE
                        },
                        town: town_id.base(),
                        road_owner: company.base(),
                        tram_owner: company.base(),
                    },
                ),
            }

            /* Update company infrastructure count. */
            if self.world.is_tile_type(tile, TileType::MP_TUNNELBRIDGE) {
                num_pieces = num_pieces.wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR);
            }
            self.update_company_road_infrastructure(
                rt,
                self.world.get_road_owner(tile, rtt),
                num_pieces.cast_signed(),
            );

            if rtt == RoadTramType::RTT_ROAD && self.world.is_normal_road_tile(tile) {
                existing |= pieces;
                self.set_disallowed_road_directions(
                    tile,
                    if is_straight_road(existing) {
                        self.world.get_disallowed_road_directions(tile) ^ toggle_drd
                    } else {
                        DisallowedRoadDirections::DRD_NONE
                    },
                );
            }

            self.mark_tile_dirty_by_tile(tile);
        }
    }

    /// `CanConnectToRoad`: checks whether a road or tram connection can be found when
    /// building a new road or tram: true if the next tile at `dir` direction is suitable for
    /// being connected directly by a second roadbit at the end of the road being built.
    fn can_connect_to_road(&self, mut tile: TileIndex, rt: RoadType, dir: DiagDirection) -> bool {
        tile += self.map().tile_offs_by_diag_dir(dir);
        if !self.world.is_valid_tile(tile) || !self.may_have_road(tile) {
            return false;
        }

        let rtt = get_road_tram_type(rt);
        let existing = self.world.get_road_type(tile, rtt);
        if existing == RoadType::INVALID_ROADTYPE {
            return false;
        }
        if !has_power_on_road(self.shared, existing, rt)
            && !has_power_on_road(self.shared, rt, existing)
        {
            return false;
        }

        let bits = get_any_road_bits(self.shared, tile, rtt, false);
        (bits & diag_dir_to_road_bits(reverse_diag_dir(dir))) != RoadBits::ROAD_NONE
    }

    /// `CmdBuildLongRoad`: build a long piece of road.
    #[allow(
        clippy::if_not_else,
        reason = "CmdBuildLongRoad's if (ret.Failed()) branch order"
    )]
    fn cmd_build_long_road(
        &self,
        cost: Cost<'_>,
        last_error: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdBuildLongRoad,
    ) {
        let CmdBuildLongRoad {
            end_tile,
            start_tile,
            rt,
            axis,
            mut drd,
            mut start_half,
            mut end_half,
            is_ai,
        } = args;
        w::hit(w::ROAD_COMMANDS_BUILD_LONG);
        if start_tile >= self.map_size() {
            return cmd_error(cost);
        }

        if !val_param_road_type(self.shared, rt)
            || !is_valid_axis(axis)
            || !is_valid_disallowed_road_directions(drd)
        {
            return cmd_error(cost);
        }

        /* Only drag in X or Y direction dictated by the direction variable */
        let map = self.map();
        if axis == Axis::AXIS_X && map.tile_y(start_tile) != map.tile_y(end_tile) {
            return cmd_error(cost); // x-axis
        }
        if axis == Axis::AXIS_Y && map.tile_x(start_tile) != map.tile_x(end_tile) {
            return cmd_error(cost); // y-axis
        }

        let mut dir = axis_to_diag_dir(axis);

        /* Swap direction, also the half-tile drag vars. */
        if start_tile > end_tile || (start_tile == end_tile && start_half) {
            dir = reverse_diag_dir(dir);
            start_half = !start_half;
            end_half = !end_half;
            if drd == DisallowedRoadDirections::DRD_NORTHBOUND
                || drd == DisallowedRoadDirections::DRD_SOUTHBOUND
            {
                drd ^= DisallowedRoadDirections::DRD_BOTH;
            }
        }

        /* On the X-axis, we have to swap the initial bits, so they
         * will be interpreted correctly in the GTTS. Furthermore
         * when you just 'click' on one tile to build them. */
        if (drd == DisallowedRoadDirections::DRD_NORTHBOUND
            || drd == DisallowedRoadDirections::DRD_SOUTHBOUND)
            && (axis == Axis::AXIS_Y) == (start_tile == end_tile && start_half == end_half)
        {
            drd ^= DisallowedRoadDirections::DRD_BOTH;
        }

        cost.set(0);
        cmd_error(last_error);
        let mut tile = start_tile;
        let mut had_bridge = false;
        let mut had_tunnel = false;
        let mut had_success = false;

        self.with_cost(|build_ret| {
            /* Start tile is the first tile clicked by the user. */
            loop {
                let mut bits = axis_to_road_bits(axis);

                /* Determine which road parts should be built. */
                if !is_ai && start_tile != end_tile {
                    /* Only build the first and last roadbit if they can connect to something. */
                    if tile == end_tile && !self.can_connect_to_road(tile, rt, dir) {
                        bits = diag_dir_to_road_bits(reverse_diag_dir(dir));
                    } else if tile == start_tile
                        && !self.can_connect_to_road(tile, rt, reverse_diag_dir(dir))
                    {
                        bits = diag_dir_to_road_bits(dir);
                    }
                } else {
                    /* Road parts only have to be built at the start tile or at the end tile. */
                    if tile == end_tile && !end_half {
                        bits &= diag_dir_to_road_bits(reverse_diag_dir(dir));
                    }
                    if tile == start_tile && start_half {
                        bits &= diag_dir_to_road_bits(dir);
                    }
                }

                self.build_road_into(
                    ret,
                    build_ret,
                    flags,
                    CmdBuildRoad {
                        tile,
                        pieces: bits,
                        rt,
                        toggle_drd: drd,
                        town_id: TownID::Invalid,
                    },
                );
                if !is_ai && ret.get_error_message() == STR_ERROR_ALREADY_BUILT {
                    had_success = true;
                }
                if ret.failed() {
                    last_error.take(ret);
                    if last_error.get_error_message() != STR_ERROR_ALREADY_BUILT {
                        if is_ai {
                            return cost.take(last_error);
                        }
                        if had_success {
                            w::hit(w::ROAD_COMMANDS_DRAG_OBSTACLE);
                            break; // Keep going if we haven't constructed any road yet, skipping the start of the drag
                        }
                    }
                } else {
                    had_success = true;
                    /* Only pay for the upgrade on one side of the bridges and tunnels */
                    if self.world.is_tile_type(tile, TileType::MP_TUNNELBRIDGE) {
                        if self.world.is_bridge(tile) {
                            if !had_bridge || self.world.get_tunnel_bridge_direction(tile) == dir {
                                cost.add_cost(ret.get_cost());
                            }
                            had_bridge = true;
                        } else {
                            // IsTunnel(tile)
                            if !had_tunnel || self.world.get_tunnel_bridge_direction(tile) == dir {
                                cost.add_cost(ret.get_cost());
                            }
                            had_tunnel = true;
                        }
                    } else {
                        cost.add_cost(ret.get_cost());
                    }
                }

                if tile == end_tile {
                    break;
                }

                tile += self.map().tile_offs_by_diag_dir(dir);
            }

            if !had_success {
                cost.take(last_error);
            }
        });
    }

    /// `CmdRemoveLongRoad`: remove a long piece of road. Returns the tuple's `Money`.
    fn cmd_remove_long_road(
        &self,
        cost: Cost<'_>,
        last_error: Cost<'_>,
        ret: Cost<'_>,
        scratch: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdRemoveLongRoad,
    ) -> i64 {
        let CmdRemoveLongRoad {
            mut end_tile,
            mut start_tile,
            rt,
            axis,
            mut start_half,
            mut end_half,
        } = args;
        w::hit(w::ROAD_COMMANDS_REMOVE_LONG);
        cost.set(0);

        if start_tile >= self.map_size() {
            cmd_error(cost);
            return 0;
        }
        if !val_param_road_type(self.shared, rt) || !is_valid_axis(axis) {
            cmd_error(cost);
            return 0;
        }

        /* Only drag in X or Y direction dictated by the direction variable */
        let map = self.map();
        if axis == Axis::AXIS_X && map.tile_y(start_tile) != map.tile_y(end_tile) {
            cmd_error(cost); // x-axis
            return 0;
        }
        if axis == Axis::AXIS_Y && map.tile_x(start_tile) != map.tile_x(end_tile) {
            cmd_error(cost); // y-axis
            return 0;
        }

        /* Swap start and ending tile, also the half-tile drag vars. */
        if start_tile > end_tile || (start_tile == end_tile && start_half) {
            std::mem::swap(&mut start_tile, &mut end_tile);
            std::mem::swap(&mut start_half, &mut end_half);
        }

        let money_available = crate::company::get_available_money_for_command(
            self.command.shared,
            self.command.finance,
        );
        let mut money_spent = 0_i64;
        let mut tile = start_tile;
        cmd_error(last_error);
        let mut had_success = false;
        /* Start tile is the small number. */
        loop {
            let mut bits = axis_to_road_bits(axis);

            if tile == end_tile && !end_half {
                bits &= RoadBits::ROAD_NW | RoadBits::ROAD_NE;
            }
            if tile == start_tile && start_half {
                bits &= RoadBits::ROAD_SE | RoadBits::ROAD_SW;
            }

            /* try to remove the halves. */
            if bits != RoadBits::ROAD_NONE {
                let rtt = get_road_tram_type(rt);
                let test_flags = flags.reset(DoCommandFlag::Execute);
                self.remove_road(
                    ret,
                    test_flags,
                    RemoveRoad {
                        tile,
                        pieces: bits,
                        rtt,
                        town_check: true,
                    },
                );
                if ret.succeeded() {
                    if flags.test(DoCommandFlag::Execute) {
                        money_spent = money_spent.saturating_add(ret.get_cost());
                        if money_spent > 0 && money_spent > money_available {
                            w::hit(w::ROAD_COMMANDS_REMOVE_MONEY);
                            self.remove_long_road_command(
                                ret,
                                test_flags,
                                CmdRemoveLongRoad {
                                    end_tile,
                                    start_tile,
                                    rt,
                                    axis,
                                    start_half,
                                    end_half,
                                },
                            );
                            return ret.get_cost();
                        }
                        self.remove_road(
                            scratch,
                            flags,
                            RemoveRoad {
                                tile,
                                pieces: bits,
                                rtt,
                                town_check: false,
                            },
                        );
                    }
                    cost.add_cost(ret.get_cost());
                    had_success = true;
                } else {
                    /* Some errors are more equal than others. */
                    let message = last_error.get_error_message();
                    if message != STR_ERROR_OWNED_BY
                        && message != STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS
                    {
                        last_error.take(ret);
                    }
                }
            }

            if tile == end_tile {
                break;
            }

            tile += map.offs_by_axis(axis);
        }

        if !had_success {
            cost.take(last_error);
        }
        0
    }

    /// `CmdBuildRoadDepot`: build a road depot.
    ///
    /// @todo When checking for the tile slope,
    /// distinguish between "Flat land required" and "land sloped in wrong direction"
    fn cmd_build_road_depot(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdBuildRoadDepot,
    ) {
        let CmdBuildRoadDepot { tile, rt, dir } = args;
        w::hit(w::ROAD_COMMANDS_DEPOT_BUILD);
        if !val_param_road_type(self.shared, rt) || !is_valid_diag_direction(dir) {
            return cmd_error(cost);
        }

        cost.set(0);

        let tileh = self.world.tile_slope(tile);
        if tileh != Slope::SLOPE_FLAT {
            if !self.shared.settings().build_on_slopes() || !can_build_depot_by_tileh(dir, tileh) {
                return cost.error(STR_ERROR_FLAT_LAND_REQUIRED);
            }
            cost.add_cost(crate::company::price(Price::PR_BUILD_FOUNDATION));
        }

        /* Allow the user to rotate the depot instead of having to destroy it and build it again */
        let mut rotate_existing_depot = false;
        if self.world.is_road_depot_tile(tile)
            && (if self.world.has_road_type_tram(tile) {
                rt == self.world.get_road_type_tram(tile)
            } else {
                rt == self.world.get_road_type_road(tile)
            })
        {
            self.check_tile_ownership(ret, tile);
            if ret.failed() {
                return cost.take(ret);
            }

            if dir == self.world.get_road_depot_direction(tile) {
                return cost.zero();
            }

            self.ensure_no_vehicle_on_ground(ret, tile);
            if ret.failed() {
                return cost.take(ret);
            }

            rotate_existing_depot = true;
        }

        if !rotate_existing_depot {
            self.landscape_clear(ret, flags, tile);
            cost.add_cost_from(ret);
            if cost.failed() {
                return;
            }

            if self.world.is_bridge_above(tile) {
                return cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
            }

            if !DEPOT_POOL.can_allocate(1) {
                return cmd_error(cost);
            }
        }

        if flags.test(DoCommandFlag::Execute) {
            if rotate_existing_depot {
                w::hit(w::ROAD_COMMANDS_DEPOT_ROTATE);
                (self.s.depot_exit)(tile.base(), dir.to_underlying());
            } else {
                let dep = DepotRef::allocate(self.shared, tile);
                (self.s.make_depot)(
                    tile.base(),
                    self.current_company().base(),
                    dep.index().base(),
                    dir.to_underlying(),
                    rt.to_underlying(),
                );
                make_default_name(&self.world, dep);

                /* A road depot has two road bits. */
                self.update_company_road_infrastructure(
                    rt,
                    self.current_company(),
                    ROAD_DEPOT_TRACKBIT_FACTOR.cast_signed(),
                );
            }

            self.mark_tile_dirty_by_tile(tile);
        }

        cost.add_cost(crate::company::price(Price::PR_BUILD_DEPOT_ROAD));
    }

    /// `RemoveRoadDepot`.
    fn remove_road_depot(&self, cost: Cost<'_>, tile: TileIndex, flags: DoCommandFlags) {
        w::hit(w::ROAD_COMMANDS_DEPOT_REMOVE);
        if self.current_company() != Owner::OWNER_WATER {
            self.check_tile_ownership(cost, tile);
            if cost.failed() {
                return;
            }
        }

        self.ensure_no_vehicle_on_ground(cost, tile);
        if cost.failed() {
            return;
        }

        if flags.test(DoCommandFlag::Execute) {
            let owner = self.world.owner(tile);
            if self.company_is_valid_id(owner) {
                let c = CompanyRef::new(owner);
                /* A road depot has two road bits. */
                let mut rt = self.world.get_road_type_road(tile);
                if rt == RoadType::INVALID_ROADTYPE {
                    rt = self.world.get_road_type_tram(tile);
                }
                self.add_road_infrastructure(&c, rt, ROAD_DEPOT_TRACKBIT_FACTOR.wrapping_neg());
                self.dirty_company_infrastructure_windows(c.id);
            }

            DepotRef::get_by_tile(self.shared, tile).delete(self.r.orders());
            crate::ground::do_clear_square(tile, self.shared);
        }

        cost.set(crate::company::price(Price::PR_CLEAR_DEPOT_ROAD));
    }

    /// `ClearTile_Road`.
    fn clear_tile_road(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
    ) {
        w::hit(w::ROAD_COMMANDS_CLEAR);
        match self.world.get_road_tile_type(tile) {
            RoadTileType::Normal => {
                let b = self.world.get_all_road_bits(tile);

                /* Clear the road if only one piece is on the tile OR we are not using the DoCommandFlag::Auto flag */
                if (has_exactly_one_bit(b.to_underlying())
                    && self.world.get_road_bits(tile, RoadTramType::RTT_TRAM)
                        == RoadBits::ROAD_NONE)
                    || !flags.test(DoCommandFlag::Auto)
                {
                    cost.set(0);
                    for rtt in ROADTRAMTYPES {
                        if !self.may_have_road(tile)
                            || self.world.get_road_type(tile, rtt) == RoadType::INVALID_ROADTYPE
                        {
                            continue;
                        }

                        self.remove_road(
                            ret,
                            flags,
                            RemoveRoad {
                                tile,
                                pieces: self.world.get_road_bits(tile, rtt),
                                rtt,
                                town_check: true,
                            },
                        );
                        if ret.failed() {
                            return cost.take(ret);
                        }
                        cost.add_cost(ret.get_cost());
                    }
                    return;
                }
                cost.error(STR_ERROR_MUST_REMOVE_ROAD_FIRST);
            }

            RoadTileType::Crossing => {
                cost.set(0);

                if flags.test(DoCommandFlag::Auto) {
                    return cost.error(STR_ERROR_MUST_REMOVE_ROAD_FIRST);
                }

                /* Must iterate over the roadtypes in a reverse manner because
                 * tram tracks must be removed before the road bits. */
                for rtt in [RoadTramType::RTT_TRAM, RoadTramType::RTT_ROAD] {
                    if !self.may_have_road(tile)
                        || self.world.get_road_type(tile, rtt) == RoadType::INVALID_ROADTYPE
                    {
                        continue;
                    }

                    self.remove_road(
                        ret,
                        flags,
                        RemoveRoad {
                            tile,
                            pieces: self.world.get_crossing_road_bits(tile),
                            rtt,
                            town_check: true,
                        },
                    );
                    if ret.failed() {
                        return cost.take(ret);
                    }
                    cost.add_cost(ret.get_cost());
                }

                if flags.test(DoCommandFlag::Execute) {
                    self.landscape_clear(ret, flags, tile);
                }
            }

            _ => {
                if flags.test(DoCommandFlag::Auto) {
                    return cost.error(STR_ERROR_BUILDING_MUST_BE_DEMOLISHED);
                }
                self.remove_road_depot(cost, tile, flags);
            }
        }
    }

    /// `UpdateNearestTownForRoadTiles`: updates cached nearest town for all road tiles.
    /// `invalidate`: are we just invalidating cached data?
    /// Pre: `invalidate == true` implies `_generating_world == true`.
    fn update_nearest_town_for_road_tiles(&self, invalidate: bool) {
        native_assert!(self.world.assertions() => !invalidate || crate::genworld::generating());

        for t in Map::iterate(self.map_size()) {
            if self.world.is_tile_type(t, TileType::MP_ROAD)
                && !self.world.is_road_depot(t)
                && !self.world.has_town_owned_road(t)
            {
                let mut tid = TownID::Invalid;
                if !invalidate {
                    let town =
                        crate::town::spatial::calc_closest_town_from_tile(self.shared, t, u32::MAX);
                    if !town.is_null() {
                        tid = self.authority.index(town);
                    }
                }
                self.set_town_index(t, tid);
            }
        }
    }

    /// `ChangeTileOwner_Road`; `ret` receives the discarded command results.
    fn change_tile_owner_road(
        &self,
        ret: Cost<'_>,
        tile: TileIndex,
        old_owner: Owner,
        new_owner: Owner,
    ) {
        w::hit(w::ROAD_COMMANDS_OWNER);
        let old_company = CompanyRef::new(old_owner);
        let new_company = CompanyRef::new(new_owner);
        if self.world.is_road_depot(tile) {
            if self.world.owner(tile) == old_owner {
                if new_owner == Owner::INVALID_OWNER {
                    self.landscape_clear(
                        ret,
                        DoCommandFlags::from_element(DoCommandFlag::Execute)
                            .with(DoCommandFlags::from_element(DoCommandFlag::Bankrupt)),
                        tile,
                    );
                } else {
                    /* A road depot has two road bits. No need to dirty windows here, we'll redraw the whole screen anyway. */
                    let mut rt = self.world.get_road_type_road(tile);
                    if rt == RoadType::INVALID_ROADTYPE {
                        rt = self.world.get_road_type_tram(tile);
                    }
                    self.add_road_infrastructure(&old_company, rt, 2_u32.wrapping_neg());
                    self.add_road_infrastructure(&new_company, rt, 2);

                    self.world.set_tile_owner(tile, new_owner);
                    for rtt in ROADTRAMTYPES {
                        if self.world.get_road_owner(tile, rtt) == old_owner {
                            self.world.set_road_owner(tile, rtt, new_owner);
                        }
                    }
                }
            }
            return;
        }

        for rtt in ROADTRAMTYPES {
            /* Update all roadtypes, no matter if they are present */
            if self.world.get_road_owner(tile, rtt) == old_owner {
                let rt = self.world.get_road_type(tile, rtt);
                if rt != RoadType::INVALID_ROADTYPE {
                    /* A level crossing has two road bits. No need to dirty windows here, we'll redraw the whole screen anyway. */
                    let num_bits = if self.world.is_level_crossing(tile) {
                        2
                    } else {
                        self.world
                            .get_road_bits(tile, rtt)
                            .to_underlying()
                            .count_ones()
                    };
                    self.add_road_infrastructure(&old_company, rt, num_bits.wrapping_neg());
                    if new_owner != Owner::INVALID_OWNER {
                        self.add_road_infrastructure(&new_company, rt, num_bits);
                    }
                }

                self.world.set_road_owner(
                    tile,
                    rtt,
                    if new_owner == Owner::INVALID_OWNER {
                        Owner::OWNER_NONE
                    } else {
                        new_owner
                    },
                );
            }
        }

        if self.world.is_level_crossing(tile) && self.world.owner(tile) == old_owner {
            if new_owner == Owner::INVALID_OWNER {
                self.remove_single_rail_command(
                    ret,
                    DoCommandFlags::from_element(DoCommandFlag::Execute)
                        .with(DoCommandFlags::from_element(DoCommandFlag::Bankrupt)),
                    CmdRemoveSingleRail {
                        tile,
                        track: self.world.get_crossing_rail_track(tile),
                    },
                );
            } else {
                /* Update infrastructure counts. No need to dirty windows here, we'll redraw the whole screen anyway. */
                self.add_rail_infrastructure(
                    &old_company,
                    self.world.get_rail_type(tile),
                    LEVELCROSSING_TRACKBIT_FACTOR.wrapping_neg(),
                );
                self.add_rail_infrastructure(
                    &new_company,
                    self.world.get_rail_type(tile),
                    LEVELCROSSING_TRACKBIT_FACTOR,
                );

                self.world.set_tile_owner(tile, new_owner);
            }
        }
    }

    /// `TerraformTile_Road`; `scratch` receives `CheckRoadSlope`'s result.
    fn terraform_tile_road(
        &self,
        cost: Cost<'_>,
        scratch: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        mut z_new: i32,
        mut tileh_new: Slope,
    ) {
        w::hit(w::ROAD_COMMANDS_TERRAFORM);
        if self.shared.settings().build_on_slopes()
            && crate::autoslope::autoslope_enabled(self.shared)
        {
            match self.world.get_road_tile_type(tile) {
                RoadTileType::Crossing => {
                    if !is_steep_slope(tileh_new)
                        && self.world.tile_max_z(tile)
                            == z_new.wrapping_add(get_slope_max_z(tileh_new))
                        && has_bit(VALID_LEVEL_CROSSING_SLOPES, tileh_new.to_underlying())
                    {
                        w::hit(w::ROAD_COMMANDS_AUTOSLOPE);
                        return cost.set(crate::company::price(Price::PR_BUILD_FOUNDATION));
                    }
                }

                RoadTileType::Depot => {
                    if crate::autoslope::autoslope_check_for_entrance_edge(
                        &self.world,
                        tile,
                        z_new,
                        tileh_new,
                        self.world.get_road_depot_direction(tile),
                    ) {
                        w::hit(w::ROAD_COMMANDS_AUTOSLOPE);
                        return cost.set(crate::company::price(Price::PR_BUILD_FOUNDATION));
                    }
                }

                RoadTileType::Normal => {
                    let bits = self.world.get_all_road_bits(tile);
                    let mut bits_copy = bits;
                    /* Check if the slope-road_bits combination is valid at all, i.e. it is safe to call GetRoadFoundation(). */
                    self.check_road_slope(
                        scratch,
                        tileh_new,
                        &mut bits_copy,
                        RoadBits::ROAD_NONE,
                        RoadBits::ROAD_NONE,
                    );
                    if scratch.succeeded() {
                        /* CheckRoadSlope() sometimes changes the road_bits, if it does not agree with them. */
                        if bits == bits_copy {
                            let (mut tileh_old, mut z_old) = self.world.tile_slope_z(tile);

                            /* Get the slope on top of the foundation */
                            let old = (self.shared.apply_foundation)(
                                get_road_foundation(tileh_old, bits),
                                tileh_old,
                            );
                            z_old = z_old.wrapping_add(old.z);
                            tileh_old = old.slope;
                            let new = (self.shared.apply_foundation)(
                                get_road_foundation(tileh_new, bits),
                                tileh_new,
                            );
                            z_new = z_new.wrapping_add(new.z);
                            tileh_new = new.slope;

                            /* The surface slope must not be changed */
                            if z_old == z_new && tileh_old == tileh_new {
                                w::hit(w::ROAD_COMMANDS_AUTOSLOPE);
                                return cost.set(crate::company::price(Price::PR_BUILD_FOUNDATION));
                            }
                        }
                    }
                }

                _ => crate::services_assert::not_reached(),
            }
        }

        self.landscape_clear(cost, flags, tile);
    }

    /// `ConvertRoadTypeOwner`: convert the ownership of the `RoadType` of the tile if
    /// applicable.
    fn convert_road_type_owner(
        &self,
        tile: TileIndex,
        num_pieces: u32,
        owner: Owner,
        from_type: RoadType,
        to_type: RoadType,
    ) {
        /* Scenario editor, maybe? Don't touch the owners when converting roadtypes... */
        if self.current_company() >= MAX_COMPANIES {
            return;
        }

        /* We can't get a company from invalid owners but we can get ownership of roads without an owner */
        if owner >= MAX_COMPANIES && owner != Owner::OWNER_NONE {
            return;
        }

        if owner == Owner::OWNER_NONE {
            self.world
                .set_road_owner(tile, get_road_tram_type(to_type), self.current_company());
            self.update_company_road_infrastructure(
                to_type,
                self.current_company(),
                num_pieces.cast_signed(),
            );
        } else {
            let c = CompanyRef::new(owner);
            self.add_road_infrastructure(&c, from_type, num_pieces.wrapping_neg());
            self.add_road_infrastructure(&c, to_type, num_pieces);
            self.dirty_company_infrastructure_windows(c.id);
        }
    }

    /// `error.MakeError(STR_ERROR_OWNED_BY)` with the town's owned-by parameters for the
    /// local company, as `CmdConvertRoad` writes it.
    fn owned_by_town(&self, error: Cost<'_>, tile: TileIndex) {
        error.make_error(STR_ERROR_OWNED_BY);
        if crate::company::is_local_company(self.command.shared) {
            (self.cost.encode_owned_by)(error.0, Owner::OWNER_TOWN, tile);
        }
    }

    /// `include(affected_rvs, RoadVehicle::From(v)->First())` of each road vehicle on `tile`.
    fn include_road_vehicles_on(&self, affected_rvs: &mut Vec<VehicleRef>, tile: TileIndex) {
        vehicles_on_tile(self.map(), tile, |v| {
            if v.r#type() == VehicleType::VEH_ROAD {
                include(affected_rvs, &v.first());
            }
        });
    }

    /// `CmdConvertRoad`: convert one road subtype to another. Not meant to convert from road
    /// to tram.
    #[allow(
        clippy::if_not_else,
        reason = "CmdConvertRoad's if (tt != MP_TUNNELBRIDGE) branch order"
    )]
    fn cmd_convert_road(
        &self,
        cost: Cost<'_>,
        error: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdConvertRoad,
    ) {
        let CmdConvertRoad {
            tile: area_end,
            area_start,
            to_type,
            diagonal,
        } = args;
        w::hit(w::ROAD_COMMANDS_CONVERT);

        if !val_param_road_type(self.shared, to_type) {
            return cmd_error(cost);
        }
        if area_start >= self.map_size() {
            return cmd_error(cost);
        }

        let mut affected_rvs: Vec<VehicleRef> = Vec::new();
        let rtt = get_road_tram_type(to_type);

        cost.set(0);
        // by default, there is no road to convert.
        error.error(if rtt == RoadTramType::RTT_TRAM {
            STR_ERROR_NO_SUITABLE_TRAMWAY
        } else {
            STR_ERROR_NO_SUITABLE_ROAD
        });
        let mut found_convertible_road = false; // whether we actually did convert any road/tram (see bug #7633)

        let size = self.map_size();
        let mut iter = TileIterator::create(self.map(), size, area_start, area_end, diagonal);
        loop {
            let tile = iter.tile();
            if tile == TileIndex::INVALID_TILE {
                break;
            }
            'next: {
                /* Is road present on tile? */
                if !self.may_have_road(tile) {
                    break 'next;
                }

                /* Converting to the same subtype? */
                let from_type = self.world.get_road_type(tile, rtt);
                if from_type == RoadType::INVALID_ROADTYPE || from_type == to_type {
                    break 'next;
                }

                /* Check if there is any infrastructure on tile */
                let tt = self.world.kind(tile);
                match tt {
                    TileType::MP_STATION => {
                        if !self
                            .world
                            .asserted(move |m| crate::station_map::is_any_road_stop(m, tile))
                        {
                            break 'next;
                        }
                    }
                    TileType::MP_ROAD => {
                        if self.world.is_level_crossing(tile)
                            && road_no_level_crossing(self.shared, to_type)
                        {
                            error.make_error(STR_ERROR_CROSSING_DISALLOWED_ROAD);
                            break 'next;
                        }
                    }
                    TileType::MP_TUNNELBRIDGE => {
                        if self.world.get_tunnel_bridge_transport_type(tile)
                            != TransportType::TRANSPORT_ROAD
                        {
                            break 'next;
                        }
                    }
                    _ => break 'next,
                }

                /* Trying to convert other's road */
                let owner = self.world.get_road_owner(tile, rtt);
                if !can_convert_unowned_road_type(owner, rtt) {
                    self.check_ownership(ret, owner, tile);
                    if ret.failed() {
                        error.take(ret);
                        break 'next;
                    }
                }

                /* Base the ability to replace town roads and bridges on the town's
                 * acceptance of destructive actions. */
                if owner == Owner::OWNER_TOWN {
                    let t = crate::town::spatial::closest_town_from_tile(
                        self.shared,
                        tile,
                        u32::from(crate::town::authority_distance(self.shared)),
                    );
                    self.check_for_town_rating(
                        ret,
                        DoCommandFlags::EMPTY,
                        t,
                        if tt == TileType::MP_TUNNELBRIDGE {
                            TownRatingCheckType::TunnelBridgeRemove
                        } else {
                            TownRatingCheckType::RoadRemove
                        },
                        &TownOwner::new(),
                    );
                    if ret.failed() {
                        error.take(ret);
                        break 'next;
                    }
                }

                /* Vehicle on the tile when not converting normal <-> powered
                 * Tunnels and bridges have special check later */
                if tt != TileType::MP_TUNNELBRIDGE {
                    if !has_power_on_road(self.shared, from_type, to_type) {
                        self.ensure_no_vehicle_on_ground(ret, tile);
                        if ret.failed() {
                            error.take(ret);
                            break 'next;
                        }

                        if rtt == RoadTramType::RTT_ROAD && owner == Owner::OWNER_TOWN {
                            self.owned_by_town(error, tile);
                            break 'next;
                        }
                    }

                    let mut num_pieces = get_any_road_bits(self.shared, tile, rtt, false)
                        .to_underlying()
                        .count_ones();
                    if tt == TileType::MP_STATION && self.world.is_bay_road_stop_tile(tile) {
                        num_pieces = num_pieces.wrapping_mul(ROAD_STOP_TRACKBIT_FACTOR);
                    } else if tt == TileType::MP_ROAD && self.world.is_road_depot(tile) {
                        num_pieces = num_pieces.wrapping_mul(ROAD_DEPOT_TRACKBIT_FACTOR);
                    }

                    found_convertible_road = true;
                    cost.add_cost(
                        road_convert_cost(self.shared, from_type, to_type)
                            .saturating_mul(i64::from(num_pieces)),
                    );

                    if flags.test(DoCommandFlag::Execute) {
                        // we can safely convert, too
                        w::hit(w::ROAD_COMMANDS_CONVERT_TILE);
                        /* Call ConvertRoadTypeOwner() to update the company infrastructure counters. */
                        if owner == self.current_company() {
                            self.convert_road_type_owner(
                                tile, num_pieces, owner, from_type, to_type,
                            );
                        }

                        /* Perform the conversion */
                        self.world.set_road_type(tile, rtt, to_type);
                        self.mark_tile_dirty_by_tile(tile);

                        /* update power of train on this tile */
                        self.include_road_vehicles_on(&mut affected_rvs, tile);

                        if self.world.is_road_depot_tile(tile) {
                            /* Update build vehicle window related to this depot */
                            invalidate_window_data(
                                WindowClass::WC_VEHICLE_DEPOT,
                                WindowNumber::from(tile),
                                0,
                                false,
                            );
                            invalidate_window_data(
                                WindowClass::WC_BUILD_VEHICLE,
                                WindowNumber::from(tile),
                                0,
                                false,
                            );
                        }
                    }
                } else {
                    let endtile = self.world.get_other_tunnel_bridge_end(tile);

                    /* If both ends of tunnel/bridge are in the range, do not try to convert twice -
                     * it would cause assert because of different test and exec runs */
                    if endtile < tile {
                        if diagonal {
                            if DiagonalTileArea::from_corners(
                                self.map(),
                                size,
                                area_start,
                                area_end,
                            )
                            .contains(endtile, self.map())
                            {
                                break 'next;
                            }
                        } else if OrthogonalTileArea::from_corners(
                            self.map(),
                            size,
                            area_start,
                            area_end,
                        )
                        .contains(endtile, self.map())
                        {
                            break 'next;
                        }
                    }

                    /* When not converting rail <-> el. rail, any vehicle cannot be in tunnel/bridge */
                    if !has_power_on_road(self.shared, from_type, to_type) {
                        self.tunnel_bridge_is_free(ret, tile, endtile);
                        if ret.failed() {
                            error.take(ret);
                            break 'next;
                        }

                        if rtt == RoadTramType::RTT_ROAD && owner == Owner::OWNER_TOWN {
                            self.owned_by_town(error, tile);
                            break 'next;
                        }
                    }

                    /* There are 2 pieces on *every* tile of the bridge or tunnel */
                    let num_pieces = get_tunnel_bridge_length(self.map(), tile, endtile)
                        .wrapping_add(2)
                        .wrapping_mul(2);
                    found_convertible_road = true;
                    cost.add_cost(
                        road_convert_cost(self.shared, from_type, to_type)
                            .saturating_mul(i64::from(num_pieces)),
                    );

                    if flags.test(DoCommandFlag::Execute) {
                        w::hit(w::ROAD_COMMANDS_CONVERT_WORMHOLE);
                        /* Update the company infrastructure counters. */
                        if owner == self.current_company() {
                            /* Each piece should be counted TUNNELBRIDGE_TRACKBIT_FACTOR times
                             * for the infrastructure counters (cause of #8297). */
                            self.convert_road_type_owner(
                                tile,
                                num_pieces.wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR),
                                owner,
                                from_type,
                                to_type,
                            );
                            crate::tunnelbridge::set_tunnel_bridge_owner(
                                &self.world,
                                tile,
                                endtile,
                                self.current_company(),
                            );
                        }

                        /* Perform the conversion */
                        self.world.set_road_type(tile, rtt, to_type);
                        self.world.set_road_type(endtile, rtt, to_type);

                        self.include_road_vehicles_on(&mut affected_rvs, tile);
                        self.include_road_vehicles_on(&mut affected_rvs, endtile);

                        if self.world.is_bridge(tile) {
                            self.mark_bridge_dirty(tile);
                        } else {
                            self.mark_tile_dirty_by_tile(tile);
                            self.mark_tile_dirty_by_tile(endtile);
                        }
                    }
                }
            }
            iter.advance(self.map(), size);
        }

        if flags.test(DoCommandFlag::Execute) {
            /* Roadtype changed, update roadvehicles as when entering different track */
            for v in affected_rvs {
                crate::ground_vehicle::cargo_changed(self.s.physics, v);
            }
        }

        if !found_convertible_road {
            cost.take(error);
        }
    }

    /// `CheckBuildAbove_Road`.
    fn check_build_above_road(&self, cost: Cost<'_>, tile: TileIndex, flags: DoCommandFlags) {
        if !self.world.is_road_depot(tile) {
            return cost.zero();
        }
        w::hit(w::ROAD_COMMANDS_BUILD_ABOVE);
        self.landscape_clear(cost, flags, tile);
    }
}

/// `UpdateCompanyRoadInfrastructure`: update road infrastructure counts for a company.
pub(crate) fn update_company_road_infrastructure(
    s: &RoadCommandServices,
    rt: RoadType,
    o: Owner,
    count: i32,
) {
    Ctx::new(s).update_company_road_infrastructure(rt, o, count);
}
/// `CheckAllowRemoveRoad` into `out`.
pub(crate) fn check_allow_remove_road(
    s: &RoadCommandServices,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    args: CheckAllowRemoveRoad,
) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.check_allow_remove_road(x.c(out), flags, args);
}
/// `RemoveRoad` into `cost`.
pub(crate) fn remove_road(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    flags: DoCommandFlags,
    args: RemoveRoad,
) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.remove_road(x.c(cost), flags, args);
}
/// `ClearTile_Road` into `cost`; `ret` is its scratch result.
pub(crate) fn clear_tile_road(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.clear_tile_road(x.c(cost), x.c(ret), tile, flags);
}
/// `UpdateNearestTownForRoadTiles`.
pub(crate) fn update_nearest_town_for_road_tiles(s: &RoadCommandServices, invalidate: bool) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.update_nearest_town_for_road_tiles(invalidate);
}
/// `ChangeTileOwner_Road`; `ret` receives the discarded command results.
pub(crate) fn change_tile_owner_road(
    s: &RoadCommandServices,
    ret: *mut CommandCost,
    tile: TileIndex,
    old_owner: Owner,
    new_owner: Owner,
) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.change_tile_owner_road(x.c(ret), tile, old_owner, new_owner);
}
/// `TerraformTile_Road` into `cost`; `scratch` is its scratch result.
pub(crate) fn terraform_tile_road(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    scratch: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    z_new: i32,
    tileh_new: Slope,
) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.terraform_tile_road(x.c(cost), x.c(scratch), tile, flags, z_new, tileh_new);
}
/// `CheckBuildAbove_Road` into `cost`.
pub(crate) fn check_build_above_road(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.check_build_above_road(x.c(cost), tile, flags);
}

// The exports below are the native facades' shims: each takes the command's parameters as
// base integers, with the facade's scratch results, and builds the command's argument
// struct. Every entry shares the module's contract.

/// `CmdBuildRoad`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_build(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    pieces: u8,
    rt: u8,
    toggle_drd: u8,
    town_id: u16,
) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.cmd_build_road(
        x.c(cost),
        x.c(ret),
        DoCommandFlags::from_base(flags),
        CmdBuildRoad {
            tile: TileIndex::from_base(tile),
            pieces: RoadBits::from_underlying(pieces),
            rt: RoadType::from_underlying(rt),
            toggle_drd: DisallowedRoadDirections::from_underlying(toggle_drd),
            town_id: TownID::from_base(town_id),
        },
    );
}

/// `Command<CMD_BUILD_ROAD>::Do(flags, tile, pieces, rt, toggle_drd, town_id)`, for the road
/// simulation console.
#[allow(unsafe_code, reason = "the native fixture's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_do_build(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    pieces: u8,
    rt: u8,
    toggle_drd: u8,
    town_id: u16,
) {
    let x = Ctx::new(s);
    x.build_road_into(
        x.c(cost),
        x.c(ret),
        DoCommandFlags::from_base(flags),
        CmdBuildRoad {
            tile: TileIndex::from_base(tile),
            pieces: RoadBits::from_underlying(pieces),
            rt: RoadType::from_underlying(rt),
            toggle_drd: DisallowedRoadDirections::from_underlying(toggle_drd),
            town_id: TownID::from_base(town_id),
        },
    );
}

/// `CmdBuildLongRoad`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_build_long(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    last_error: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    end_tile: u32,
    start_tile: u32,
    rt: u8,
    axis: u8,
    drd: u8,
    start_half: bool,
    end_half: bool,
    is_ai: bool,
) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.cmd_build_long_road(
        x.c(cost),
        x.c(last_error),
        x.c(ret),
        DoCommandFlags::from_base(flags),
        CmdBuildLongRoad {
            end_tile: TileIndex::from_base(end_tile),
            start_tile: TileIndex::from_base(start_tile),
            rt: RoadType::from_underlying(rt),
            axis: Axis::from_underlying(axis),
            drd: DisallowedRoadDirections::from_underlying(drd),
            start_half,
            end_half,
            is_ai,
        },
    );
}

/// `CmdRemoveLongRoad`; returns the tuple's `Money`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_remove_long(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    last_error: *mut CommandCost,
    ret: *mut CommandCost,
    scratch: *mut CommandCost,
    flags: u16,
    end_tile: u32,
    start_tile: u32,
    rt: u8,
    axis: u8,
    start_half: bool,
    end_half: bool,
) -> i64 {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.cmd_remove_long_road(
        x.c(cost),
        x.c(last_error),
        x.c(ret),
        x.c(scratch),
        DoCommandFlags::from_base(flags),
        CmdRemoveLongRoad {
            end_tile: TileIndex::from_base(end_tile),
            start_tile: TileIndex::from_base(start_tile),
            rt: RoadType::from_underlying(rt),
            axis: Axis::from_underlying(axis),
            start_half,
            end_half,
        },
    )
}

/// `CmdBuildRoadDepot`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_build_depot(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    rt: u8,
    dir: u8,
) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.cmd_build_road_depot(
        x.c(cost),
        x.c(ret),
        DoCommandFlags::from_base(flags),
        CmdBuildRoadDepot {
            tile: TileIndex::from_base(tile),
            rt: RoadType::from_underlying(rt),
            dir: DiagDirection::from_underlying(dir),
        },
    );
}

/// `ClearTile_Road`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_clear(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
) {
    clear_tile_road(
        s,
        cost,
        ret,
        TileIndex::from_base(tile),
        DoCommandFlags::from_base(flags),
    );
}

/// `UpdateNearestTownForRoadTiles`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_nearest_towns(s: &RoadCommandServices, invalidate: bool) {
    update_nearest_town_for_road_tiles(s, invalidate);
}

/// `TerraformTile_Road`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_terraform(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    scratch: *mut CommandCost,
    flags: u16,
    tile: u32,
    z_new: i32,
    tileh_new: u8,
) {
    terraform_tile_road(
        s,
        cost,
        scratch,
        TileIndex::from_base(tile),
        DoCommandFlags::from_base(flags),
        z_new,
        Slope::from_underlying(tileh_new),
    );
}

/// `CmdConvertRoad`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_convert(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    error: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    area_start: u32,
    to_type: u8,
    diagonal: bool,
) {
    let x = Ctx::new(s);
    w::hit(w::ROAD_COMMANDS_ENTRIES);
    x.cmd_convert_road(
        x.c(cost),
        x.c(error),
        x.c(ret),
        DoCommandFlags::from_base(flags),
        CmdConvertRoad {
            tile: TileIndex::from_base(tile),
            area_start: TileIndex::from_base(area_start),
            to_type: RoadType::from_underlying(to_type),
            diagonal,
        },
    );
}

/// `CheckBuildAbove_Road`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_build_above(
    s: &RoadCommandServices,
    cost: *mut CommandCost,
    flags: u16,
    tile: u32,
) {
    check_build_above_road(
        s,
        cost,
        TileIndex::from_base(tile),
        DoCommandFlags::from_base(flags),
    );
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRoadCommandContext" ["probe"] => CommandContext {
        services,
        cost,
        ret,
    };
}

/// `RoadVehiclesAreBuilt`: whether `RoadVehicle::Iterate()` is nonempty, given the vehicle
/// pool's types in pool order.
pub(crate) fn road_vehicles_are_built(mut kinds: impl Iterator<Item = VehicleType>) -> bool {
    kinds.any(|kind| kind == VehicleType::VEH_ROAD)
}

#[cfg(test)]
mod packing_tests {
    use super::*;
    use crate::script_object::packed;

    /// Each argument struct with distinct field values packs to the little-endian bytes of
    /// its command's parameters in their order and native widths (`misc/endian_buffer.hpp`),
    /// as the network and `ScriptObject::DoPlanned` read them.
    #[test]
    fn arguments_pack_as_the_native_parameter_tuple() {
        // CmdBuildRoad(flags, TileIndex tile, RoadBits pieces, RoadType rt, DisallowedRoadDirections toggle_drd, TownID town_id)
        assert_eq!(
            packed(&CmdBuildRoad {
                tile: TileIndex::from_base(0x1413_1211),
                pieces: crate::road_type::RoadBits::from_underlying(0x15),
                rt: crate::road_type::RoadType::from_underlying(0x16),
                toggle_drd: crate::road_type::DisallowedRoadDirections::from_underlying(0x17),
                town_id: crate::town_type::TownID::from_base(0x1918),
            }),
            [0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19]
        );
        // CmdBuildLongRoad(flags, TileIndex end_tile, TileIndex start_tile, RoadType rt, Axis axis, DisallowedRoadDirections drd, bool start_half, bool end_half, bool is_ai)
        assert_eq!(
            packed(&CmdBuildLongRoad {
                end_tile: TileIndex::from_base(0x1D1C_1B1A),
                start_tile: TileIndex::from_base(0x2120_1F1E),
                rt: crate::road_type::RoadType::from_underlying(0x22),
                axis: crate::direction_type::Axis::from_underlying(0x23),
                drd: crate::road_type::DisallowedRoadDirections::from_underlying(0x24),
                start_half: false,
                end_half: true,
                is_ai: false,
            }),
            [
                0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x00, 0x01, 0x00
            ]
        );
        // The second boolean pattern tells `start_half` from `is_ai`.
        assert_eq!(
            packed(&CmdBuildLongRoad {
                end_tile: TileIndex::from_base(0x1D1C_1B1A),
                start_tile: TileIndex::from_base(0x2120_1F1E),
                rt: crate::road_type::RoadType::from_underlying(0x22),
                axis: crate::direction_type::Axis::from_underlying(0x23),
                drd: crate::road_type::DisallowedRoadDirections::from_underlying(0x24),
                start_half: true,
                end_half: true,
                is_ai: false,
            }),
            [
                0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x01, 0x01, 0x00
            ]
        );
        // CmdRemoveLongRoad(flags, TileIndex end_tile, TileIndex start_tile, RoadType rt, Axis axis, bool start_half, bool end_half)
        assert_eq!(
            packed(&CmdRemoveLongRoad {
                end_tile: TileIndex::from_base(0x2B2A_2928),
                start_tile: TileIndex::from_base(0x2F2E_2D2C),
                rt: crate::road_type::RoadType::from_underlying(0x30),
                axis: crate::direction_type::Axis::from_underlying(0x31),
                start_half: true,
                end_half: false,
            }),
            [
                0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31, 0x01, 0x00
            ]
        );
        // CmdBuildRoadDepot(flags, TileIndex tile, RoadType rt, DiagDirection dir)
        assert_eq!(
            packed(&CmdBuildRoadDepot {
                tile: TileIndex::from_base(0x3736_3534),
                rt: crate::road_type::RoadType::from_underlying(0x38),
                dir: crate::direction_type::DiagDirection::from_underlying(0x39),
            }),
            [0x34, 0x35, 0x36, 0x37, 0x38, 0x39]
        );
        // CmdConvertRoad(flags, TileIndex tile, TileIndex area_start, RoadType to_type, bool diagonal)
        assert_eq!(
            packed(&CmdConvertRoad {
                tile: TileIndex::from_base(0x3D3C_3B3A),
                area_start: TileIndex::from_base(0x4140_3F3E),
                to_type: crate::road_type::RoadType::from_underlying(0x42),
                diagonal: false,
            }),
            [0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x00]
        );
    }
}
