/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The tunnel and bridge commands of `tunnelbridge_cmd.cpp`, with the tunnel/bridge clear,
//! owner, terraform and build-above tile procs. The bridge specifications, the map writers
//! without a Rust port, pools, company counters and every `CommandCost` stay native. Nested
//! commands run through their Rust owners and may reenter this module. No entry draws
//! `Random`.
//!
//! Every entry builds one [`Ctx`] over the immutable process-lifetime tables and holds the
//! game-state mutex; Rust holds no reference to native state across a call, and every
//! `CommandCost` pointer is a distinct live native object for the synchronous call.
#![allow(clippy::too_many_lines, reason = "the original's long command bodies")]
use crate::bridge::{MAX_BRIDGES, calc_bridge_len_cost_factor, get_bridge_foundation};
use crate::bridge_type::{BridgePieces, BridgeType};
use crate::command_func::cmd_error;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::{CompanyRef, price};
use crate::company_base::CompanyInfrastructure;
use crate::company_type::{CompanyID, Owner};
use crate::direction_func::{axis_to_diag_dir, diag_dir_to_axis, reverse_diag_dir};
use crate::direction_type::{Axis, DiagDirection};
use crate::economy_type::{Price, TUNNELBRIDGE_TRACKBIT_FACTOR};
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::house::HouseZone;
use crate::map_func::{Map, World};
use crate::openttd::GameMode;
use crate::rail::{rail_build_cost, rail_clear_cost, val_param_rail_type};
use crate::rail_cmd::RailCommandServices;
use crate::rail_type::RailType;
use crate::rail_yapf::yapf_notify_track_layout_change;
use crate::road::val_param_road_type;
use crate::road::{road_build_cost, road_clear_cost, road_type_is_road, road_type_is_tram};
use crate::road_cmd::RoadCommandServices;
use crate::road_map::Roadside;
use crate::road_type::{ROADTRAMTYPES, RoadType};
use crate::script_object::PackCommand;
use crate::services::{CommandCost, CommandCostServices, CommandServices, Cost, Services};
use crate::services_assert::native_assert;
use crate::slope_func::{complement_slope, get_inclined_slope_direction};
use crate::slope_type::{Foundation, Slope};
use crate::table::strings::{
    STR_ERROR_ALREADY_BUILT, STR_ERROR_ANOTHER_TUNNEL_IN_THE_WAY,
    STR_ERROR_AREA_IS_OWNED_BY_ANOTHER, STR_ERROR_BRIDGE_THROUGH_MAP_BORDER,
    STR_ERROR_BRIDGE_TOO_HIGH_FOR_TERRAIN, STR_ERROR_BRIDGE_TOO_LONG,
    STR_ERROR_BRIDGE_TOO_LOW_FOR_TERRAIN, STR_ERROR_BRIDGEHEADS_NOT_SAME_HEIGHT,
    STR_ERROR_CAN_T_BUILD_ON_WATER, STR_ERROR_CAN_T_START_AND_END_ON,
    STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION, STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS,
    STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST, STR_ERROR_MUST_DEMOLISH_TUNNEL_FIRST,
    STR_ERROR_SITE_UNSUITABLE_FOR_TUNNEL, STR_ERROR_START_AND_END_MUST_BE_IN,
    STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP, STR_ERROR_TUNNEL_THROUGH_MAP_BORDER,
    STR_ERROR_TUNNEL_TOO_LONG, STR_ERROR_UNABLE_TO_EXCAVATE_LAND,
};
use crate::tile_type::{TileIndex, TileType};
use crate::town::{RatedTown, RatingChange, TownRatingCheckType};
use crate::town_type::TownHandle;
use crate::town_type::{
    RATING_MAXIMUM, RATING_TUNNEL_BRIDGE_DOWN_STEP, RATING_TUNNEL_BRIDGE_MINIMUM,
    RATING_TUNNEL_BRIDGE_UP_STEP, TownID,
};
use crate::track_func::{axis_to_track, diag_dir_to_diag_track};
use crate::train::Handle;
use crate::transport_type::TransportType;
use crate::tunnelbridge::get_tunnel_bridge_length;
use crate::witness as w;
use std::sync::atomic::{AtomicU32, Ordering};

/// `TUNNEL_SOUND_FRAME`: frame when the 'enter tunnel' sound should be played. This is the
/// second frame on a tile, so the sound is played shortly after entering the tunnel tile, while
/// the vehicle is still visible.
pub(crate) const TUNNEL_SOUND_FRAME: u8 = 1;

/// `_tunnel_visibility_frame`: frame when a vehicle should be hidden in a tunnel with a certain
/// direction. This differs per direction, because of visibility / bounding box issues. Note
/// that direction, in this case, is the direction leading into the tunnel. When entering a
/// tunnel, hide the vehicle when it reaches the given frame. When leaving a tunnel, show the
/// vehicle when it is one frame further to the 'outside', i.e. at (TILE_SIZE-1) - (frame) + 1
pub(crate) const TUNNEL_VISIBILITY_FRAME: [u8; crate::direction_type::DiagDirection::DIAGDIR_END
    .to_underlying() as usize] = [12, 8, 8, 12];

/// `_build_tunnel_endtile`: the end of a tunnel; as hidden return from the tunnel build
/// command for GUI purposes. The GUI thread reads it under the game-state mutex, so it is a
/// process-wide atomic.
static BUILD_TUNNEL_ENDTILE: AtomicU32 = AtomicU32::new(0);

/// `GetBridgeSpec(bridge_type)`'s availability members.
#[repr(C)]
pub struct Availability {
    /// `avail_year`.
    pub avail_year: i32,
    /// `min_length`.
    pub min_length: u8,
    /// `max_length`.
    pub max_length: u16,
}
/// The native tables and leaves of the tunnel and bridge commands.
#[repr(C)]
pub struct TunnelBridgeServices {
    /// The company table.
    pub company: *const crate::company::Services,
    /// The object table, for `CheckBuildAbove_Object`.
    pub objects: *const crate::objects::ObjectServices,
    /// The rail command table.
    pub rail: *const RailCommandServices,
    /// The road command table.
    pub road: *const RoadCommandServices,
    /// The water command table, for `CheckBuildAbove_Water`.
    pub water: *const crate::water_cmd::WaterCommandServices,

    /// `GetBridgeSpec(bridge_type)`'s availability members.
    pub availability: extern "C" fn(u32) -> Availability,
    /// `MakeAqueductBridgeRamp(t, o, d)`.
    pub make_aqueduct: extern "C" fn(u32, u8, DiagDirection),
    /// `MakeRailBridgeRamp(t, o, bridgetype, d, railtype)`.
    pub make_rail_bridge: extern "C" fn(u32, u8, u32, DiagDirection, RailType),
    /// `MakeRailTunnel(t, o, d, r)`.
    pub make_rail_tunnel: extern "C" fn(u32, u8, DiagDirection, RailType),
    /// `MakeRoadBridgeRamp(t, o, owner_road, owner_tram, bridgetype, d, road_rt, tram_rt)`.
    pub make_road_bridge: extern "C" fn(u32, u8, u8, u8, u32, DiagDirection, RoadType, RoadType),
    /// `MakeRoadTunnel(t, o, d, road_rt, tram_rt)`.
    pub make_road_tunnel: extern "C" fn(u32, u8, DiagDirection, RoadType, RoadType),
    /// `GetBridgeSpec(bridge_type)->price`.
    pub price: extern "C" fn(u32) -> u16,
    /// `SetBridgeMiddle(t, a)`.
    pub set_middle: extern "C" fn(u32, Axis),
    /// `GetBridgeSpec(bridge_type)->speed`.
    pub speed: extern "C" fn(u32) -> u16,
}

/// `CmdBuildBridge`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildBridge {
    /// End tile.
    pub tile_end: TileIndex,
    /// Start tile.
    pub tile_start: TileIndex,
    /// Transport type.
    pub transport_type: TransportType,
    /// Bridge type (hi bh).
    pub bridge_type: BridgeType,
    /// Rail type or road types.
    pub road_rail_type: u8,
}

impl PackCommand for CmdBuildBridge {
    const PACKED_SIZE: usize = 14;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile_end.base())
            .write_u32(self.tile_start.base())
            .write_u8(self.transport_type.to_underlying())
            .write_u32(self.bridge_type)
            .write_u8(self.road_rail_type);
    }
}

/// `CmdBuildTunnel`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildTunnel {
    /// Start tile of tunnel.
    pub start_tile: TileIndex,
    /// Transport type.
    pub transport_type: TransportType,
    /// Railtype or roadtype.
    pub road_rail_type: u8,
}

impl PackCommand for CmdBuildTunnel {
    const PACKED_SIZE: usize = 6;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.start_tile.base())
            .write_u8(self.transport_type.to_underlying())
            .write_u8(self.road_rail_type);
    }
}

/// `Company::Get(id)`, resolved at its first access in the entry.
struct CompanyGet {
    id: CompanyID,
    infrastructure: std::cell::Cell<*mut CompanyInfrastructure>,
}
impl CompanyGet {
    fn new(id: CompanyID) -> Self {
        Self {
            id,
            infrastructure: std::cell::Cell::new(std::ptr::null_mut()),
        }
    }
}

/// A town's owner, resolved at its first access in the entry.
type TownOwner = std::cell::OnceCell<*mut crate::town::State>;

/// One synchronous tunnel/bridge command entry: its tables and map descriptor.
struct Ctx<'a> {
    s: &'a TunnelBridgeServices,
    rail: &'a RailCommandServices,
    road: &'a RoadCommandServices,
    shared: &'a Services,
    cost: &'a CommandCostServices,
    command: &'a CommandServices,
    town: &'a crate::town::Leaves,
    authority: &'a crate::town::AuthorityServices,
    company: &'a crate::company::Services,
    world: World<'a>,
}

/// The entry's tables, and the operations whose native contracts hold for the synchronous
/// entry: company counters, scratch results, town owners and the nested commands of other
/// owners.
#[allow(
    unsafe_code,
    reason = "the native tables, company infrastructure, town owners and scratch results of the synchronous entry"
)]
impl<'a> Ctx<'a> {
    /// The entry's context over the tunnel/bridge table and the tables it names.
    fn new(s: &'a TunnelBridgeServices) -> Self {
        // SAFETY: native immutable process-lifetime tables.
        let rail = unsafe { &*s.rail };
        let road = unsafe { &*s.road };
        let shared = unsafe { &*rail.shared };
        Self {
            s,
            rail,
            road,
            shared,
            cost: unsafe { &*rail.cost },
            command: unsafe { &*rail.command },
            town: unsafe { &*road.town },
            authority: unsafe { &*road.authority },
            company: unsafe { &*s.company },
            world: World::new(shared),
        }
    }
    /// A native `CommandCost` local to the call of `body`.
    fn with_cost<T>(&self, body: impl for<'c> FnOnce(Cost<'c>) -> T) -> T {
        // SAFETY: the result lives only for the synchronous body.
        unsafe { crate::command::with_cost(self.cost, body) }
    }
    /// `c->infrastructure.rail[rt] += delta` of the live company record `c`.
    fn add_rail_infrastructure(c: *mut CompanyInfrastructure, rt: RailType, delta: u32) {
        // SAFETY: the company is live and serialized; the rail type indexes its array.
        unsafe { CompanyInfrastructure::add_rail(c, rt, delta) };
    }
    /// `c->infrastructure.road[rt] += delta` of the live company record `c`.
    fn add_road_infrastructure(c: *mut CompanyInfrastructure, rt: RoadType, delta: u32) {
        // SAFETY: the company is live and serialized; the road type indexes its array.
        unsafe { CompanyInfrastructure::add_road(c, rt, delta) };
    }
    /// `c->infrastructure.water += delta` of the live company record `c`.
    fn add_water_infrastructure(c: *mut CompanyInfrastructure, delta: u32) {
        // SAFETY: the company is live and serialized.
        unsafe { CompanyInfrastructure::add_water(c, delta) };
    }
    /// `town->xy` of the live town owner `owner`.
    fn xy(owner: *const crate::town::State) -> TileIndex {
        // SAFETY: the live town's owner; the field read ends here.
        unsafe { crate::town::position(owner) }
    }
    /// `town->cache.squared_town_zone_radius[to_underlying(zone)]` of the live town owner
    /// `owner`.
    fn squared_town_zone_radius(owner: *const crate::town::State, zone: HouseZone) -> u32 {
        // SAFETY: the live town's owner; the field read ends here.
        unsafe { crate::town::squared_town_zone_radius(owner, zone) }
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
        w::hit(w::TB_TOWN_RATING);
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
    /// `ChangeTownRating(t, add, max, flags)` of the town `t`, live or null, whose owner
    /// resolves at its first access in the entry.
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
                    state: if t.is_null() {
                        std::ptr::null_mut()
                    } else {
                        *owner.get_or_init(|| (self.shared.town_owner)(t))
                    },
                    id: if t.is_null() {
                        TownID::Invalid
                    } else {
                        self.authority.index(t)
                    },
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
    /// The train table.
    fn train(&self) -> &crate::train::Leaves {
        // SAFETY: the rail command table lends the immutable process-lifetime train table.
        unsafe { &*self.rail.train }
    }
    /// `CheckBuildAbove_Track(tile, flags, axis, height)` into `out`.
    fn check_build_above_track(&self, out: Cost<'_>, tile: TileIndex, flags: DoCommandFlags) {
        // SAFETY: the rail command table is live for the synchronous call.
        unsafe { crate::rail_cmd::check_build_above_track(self.rail, out.0, tile, flags) };
    }
    /// `CheckBuildAbove_Station(tile, flags, axis, height)` into `out`.
    fn check_build_above_station(&self, out: Cost<'_>, tile: TileIndex, height: i32) {
        // SAFETY: the station command table is live for the synchronous call.
        unsafe {
            crate::station_cmd::check_build_above_station(
                self.station_commands(),
                out.0,
                tile,
                height,
            );
        };
    }
    /// `CheckBuildAbove_Water(tile, flags, axis, height)` into `out`.
    fn check_build_above_water(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        height: i32,
    ) {
        // SAFETY: the water command table is immutable and process-lifetime.
        let water = unsafe { &*self.s.water };
        crate::water_cmd::check_build_above_water(water, out.0, tile, flags, height);
    }
    /// `CheckBuildAbove_Object(tile, flags, axis, height)` into `out`.
    fn check_build_above_object(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        height: i32,
    ) {
        // SAFETY: the object table is immutable and process-lifetime.
        let objects = unsafe { &*self.s.objects };
        crate::objects::check_build_above_object(objects, out.0, tile, flags, height);
    }
    /// `CheckForDockingTile(t)`.
    fn check_for_docking_tile(&self, t: TileIndex) {
        // SAFETY: the station command table is live for the synchronous call.
        unsafe { crate::station_cmd::check_for_docking_tile(self.station_commands(), t) };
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
    fn company_get(&self, c: &CompanyGet) -> *mut CompanyInfrastructure {
        if c.infrastructure.get().is_null() {
            c.infrastructure
                .set(CompanyInfrastructure::get(self.shared, c.id));
        }
        c.infrastructure.get()
    }
    /// The station command table.
    fn station_commands(&self) -> *const crate::station_cmd::CommandServicesTable {
        (self.shared.station_commands)()
    }
    /// `_current_company`.
    fn current_company(&self) -> CompanyID {
        CompanyID::from_base((self.shared.current_company)())
    }
    /// `_local_company`.
    fn local_company(&self) -> CompanyID {
        CompanyID::from_base((self.shared.local_company)())
    }
    /// `Company::IsValidID(c)`.
    fn company_is_valid_id(&self, c: CompanyID) -> bool {
        (self.shared.company_valid)(c.base())
    }
    /// `Company::GetIfValid(c)`.
    fn company_get_if_valid(&self, c: CompanyID) -> Option<CompanyRef> {
        CompanyRef::get_if_valid(self.company.identity, c)
    }
    /// `&c->infrastructure` of the live company `c`.
    fn infrastructure(&self, c: &CompanyRef) -> *mut CompanyInfrastructure {
        c.infrastructure(self.company.identity)
    }
    /// `c->is_ai` of the live company `c`.
    fn is_ai(&self, c: &CompanyRef) -> bool {
        (self.company.identity.is_ai)(c.company)
    }
    /// `_settings_game.construction.max_bridge_length`.
    fn max_bridge_length(&self) -> u16 {
        self.shared.settings().max_bridge_length()
    }
    /// `_settings_game.construction.max_tunnel_length`.
    fn max_tunnel_length(&self) -> u16 {
        self.shared.settings().max_tunnel_length()
    }
    /// `_settings_game.construction.max_bridge_height`.
    fn max_bridge_height(&self) -> u8 {
        self.shared.settings().max_bridge_height()
    }
    /// `DirtyCompanyInfrastructureWindows`.
    fn dirty_company_infrastructure_windows(&self, company: CompanyID) {
        (self.command.infrastructure_dirty)(company.base());
    }
    /// `MarkTileDirtyByTile(tile, bridge_level_offset)`.
    fn mark_tile_dirty_by_tile_offset(&self, tile: TileIndex, bridge_level_offset: i32) {
        (self.shared.mark_dirty_height)(tile.base(), bridge_level_offset);
    }
    /// `TileHeight(tile)`.
    fn tile_height(&self, tile: TileIndex) -> u32 {
        crate::tile_map::tile_height_in(&self.world, tile)
    }
    /// `SetRoadside`.
    fn set_roadside(&self, tile: TileIndex, s: Roadside) {
        self.world
            .asserted(move |m| crate::road_map::set_roadside(m, tile, s));
    }
    /// `CheckOwnership(owner, tile)` into `out`.
    fn check_ownership(&self, out: Cost<'_>, owner: Owner, tile: TileIndex) {
        crate::company::check_ownership(self.company, out, owner, tile);
    }
    /// `CheckTileOwnership(tile)` into `out`.
    fn check_tile_ownership(&self, out: Cost<'_>, tile: TileIndex) {
        crate::company::check_tile_ownership(self.company, out, tile);
    }
    /// `TunnelBridgeIsFree(tile, endtile)` into `out`.
    fn tunnel_bridge_is_free(&self, out: Cost<'_>, tile: TileIndex, endtile: TileIndex) {
        self.command.wormhole_free(out.0, tile, endtile, None);
    }
    /// `Command<CMD_LANDSCAPE_CLEAR>::Do(flags, tile)` into `out`.
    fn landscape_clear(&self, out: Cost<'_>, flags: DoCommandFlags, tile: TileIndex) {
        crate::landscape_cmd::clear_command(self.command, out.0, tile, flags);
    }
    /// `std::get<0>(Command<CMD_TERRAFORM_LAND>::Do(flags, tile, slope, dir_up))` into `out`.
    fn terraform_land(
        &self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        tile: TileIndex,
        slope: Slope,
        dir_up: bool,
    ) {
        crate::landscape_cmd::terraform_command(self.command, out.0, tile, slope, dir_up, flags);
    }
    /// `DoClearSquare`.
    fn do_clear_square(&self, tile: TileIndex) {
        crate::ground::do_clear_square(tile, self.shared);
    }
    /// `CommandCostWithParam(str, value)` into `out`.
    fn command_cost_with_param(
        &self,
        out: Cost<'_>,
        str: crate::strings_type::StringID,
        value: u64,
    ) {
        crate::command::command_cost_with_param(self.shared, out, str, value);
    }
    /// `AddSideToSignalBuffer`.
    fn add_side_to_signal_buffer(&self, tile: TileIndex, side: DiagDirection, owner: Owner) {
        crate::signal::Context {
            shared: self.rail.shared,
            rail: self.rail.rail,
            native: self.rail.signal,
        }
        .add_side_to_signal_buffer(tile, side, owner);
    }
    /// The path reservation context of the train table.
    fn reservation(&self) -> crate::train_reservation::Game<'_> {
        crate::train_reservation::Game::new(self.train(), self.shared)
    }
    /// `GetTrainForReservation`.
    fn get_train_for_reservation(
        &self,
        tile: TileIndex,
        track: crate::track_type::Track,
    ) -> Handle {
        crate::pbs::Pbs::acquire(self.shared).get_train_for_reservation(tile, track)
    }
    /// `FreeTrainTrackReservation`.
    fn free_train_track_reservation(&self, v: Handle) {
        crate::train_reservation::free_train_track_reservation(&self.reservation(), v);
    }
    /// `TryPathReserve`.
    fn try_path_reserve(&self, v: Handle, mark_as_stuck: bool) {
        crate::train_reservation::try_path_reserve(&self.reservation(), v, mark_as_stuck, false);
    }
    /// `UpdateCompanyRoadInfrastructure`.
    fn update_company_road_infrastructure(&self, rt: RoadType, o: Owner, count: i32) {
        crate::road_cmd::update_company_road_infrastructure(self.road, rt, o, count);
    }
    /// `CalcClosestTownFromTile(tile)`.
    fn calc_closest_town_from_tile(&self, tile: TileIndex) -> *const TownHandle {
        crate::town::spatial::calc_closest_town_from_tile(self.shared, tile, u32::MAX)
    }
    /// `ClosestTownFromTile(tile, threshold)`.
    fn closest_town_from_tile(&self, tile: TileIndex, threshold: u32) -> *const TownHandle {
        crate::town::spatial::closest_town_from_tile(self.shared, tile, threshold)
    }
    /// `ApplyFoundationToSlope(f, s)`: the height change, with `s` the slope on top of the
    /// foundation.
    fn apply_foundation_to_slope(&self, f: Foundation, s: &mut Slope) -> i32 {
        let applied = (self.shared.apply_foundation)(f, *s);
        *s = applied.slope;
        applied.z
    }

    /// `CheckBridgeSlope`: determines the foundation for the bridge head, and tests if the
    /// resulting slope is valid. `bridge_piece` is the direction of the bridge head, `axis`
    /// the axis of the bridge, `tileh` the slope of the tile under the north bridge head,
    /// which returns the slope on top of the foundation, and `z` the `TileZ` corresponding to
    /// `tileh`, which gets modified as well. Writes the error or cost for the bridge
    /// foundation into `out`.
    fn check_bridge_slope(
        &self,
        out: Cost<'_>,
        bridge_piece: BridgePieces,
        axis: Axis,
        tileh: &mut Slope,
        z: &mut i32,
    ) {
        native_assert!(self.world.assertions() => bridge_piece == BridgePieces::BRIDGE_PIECE_NORTH
                || bridge_piece == BridgePieces::BRIDGE_PIECE_SOUTH);

        let f = get_bridge_foundation(*tileh, axis);
        *z = z.wrapping_add(self.apply_foundation_to_slope(f, tileh));

        let valid_inclined = if bridge_piece == BridgePieces::BRIDGE_PIECE_NORTH {
            if axis == Axis::AXIS_X {
                Slope::SLOPE_NE
            } else {
                Slope::SLOPE_NW
            }
        } else if axis == Axis::AXIS_X {
            Slope::SLOPE_SW
        } else {
            Slope::SLOPE_SE
        };
        if *tileh != Slope::SLOPE_FLAT && *tileh != valid_inclined {
            return cmd_error(out);
        }

        if f == Foundation::FOUNDATION_NONE {
            return out.zero();
        }

        out.set(price(Price::PR_BUILD_FOUNDATION));
    }

    /// `CheckBridgeAvailability`: is a bridge of the specified type and length available?
    /// `bridge_type` is the wanted type of bridge, `bridge_len` the wanted length of the
    /// bridge. Writes a succeeded (the requested bridge is available) or failed (it cannot be
    /// built) command into `out`.
    fn check_bridge_availability(
        &self,
        out: Cost<'_>,
        bridge_type: BridgeType,
        bridge_len: u32,
        flags: DoCommandFlags,
    ) {
        if flags.test(DoCommandFlag::QueryCost) {
            if bridge_len <= u32::from(self.max_bridge_length()) {
                return out.zero();
            }
            return out.error(STR_ERROR_BRIDGE_TOO_LONG);
        }

        if bridge_type >= MAX_BRIDGES {
            return cmd_error(out);
        }

        let b = (self.s.availability)(bridge_type);
        if crate::timer_game_calendar::CalendarYear::from_base(b.avail_year)
            > crate::timer_game_common::calendar_year()
        {
            return cmd_error(out);
        }

        let max = b.max_length.min(self.max_bridge_length());

        if u32::from(b.min_length) > bridge_len {
            return cmd_error(out);
        }
        if bridge_len <= u32::from(max) {
            return out.zero();
        }
        out.error(STR_ERROR_BRIDGE_TOO_LONG);
    }

    /// `TunnelBridgeClearCost`: calculate the base cost of clearing a tunnel/bridge per tile.
    /// `tile` is the start tile of the tunnel/bridge. Returns how much clearing this
    /// tunnel/bridge costs per tile.
    fn tunnel_bridge_clear_cost(&self, tile: TileIndex, base_price: Price) -> i64 {
        let mut base_cost = price(base_price);

        /* Add the cost of the transport that is on the tunnel/bridge. */
        match self.world.get_tunnel_bridge_transport_type(tile) {
            TransportType::TRANSPORT_ROAD => {
                let road_rt = self.world.get_road_type_road(tile);
                let tram_rt = self.world.get_road_type_tram(tile);

                if road_rt != RoadType::INVALID_ROADTYPE {
                    base_cost = base_cost
                        .saturating_add(road_clear_cost(self.shared, road_rt).saturating_mul(2));
                }
                if tram_rt != RoadType::INVALID_ROADTYPE {
                    base_cost = base_cost
                        .saturating_add(road_clear_cost(self.shared, tram_rt).saturating_mul(2));
                }
            }

            TransportType::TRANSPORT_RAIL => {
                base_cost = base_cost
                    .saturating_add(rail_clear_cost(self.shared, self.world.get_rail_type(tile)));
            }
            /* Aqueducts have their own clear price. */
            TransportType::TRANSPORT_WATER => base_cost = price(Price::PR_CLEAR_AQUEDUCT),
            _ => {}
        }

        base_cost
    }

    /// `CheckBuildAbove`.
    fn check_build_above(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        axis: Axis,
        height: i32,
    ) {
        match self.world.kind(tile) {
            TileType::MP_CLEAR => crate::ground::check_build_above_clear(out),
            TileType::MP_RAILWAY => self.check_build_above_track(out, tile, flags),
            TileType::MP_ROAD => {
                crate::road_cmd::check_build_above_road(self.road, out.0, tile, flags);
            }
            TileType::MP_STATION => self.check_build_above_station(out, tile, height),
            TileType::MP_WATER => self.check_build_above_water(out, tile, flags, height),
            TileType::MP_TUNNELBRIDGE => {
                self.check_build_above_tunnel_bridge(out, tile, flags, axis, height);
            }
            TileType::MP_OBJECT => self.check_build_above_object(out, tile, flags, height),
            /* A tile without a handler must be cleared. */
            _ => self.landscape_clear(out, flags, tile),
        }
    }

    /// `CmdBuildBridge`: build a bridge. Writes the cost of this operation or an error into
    /// `cost`; `ret`, `terraform_cost_north` and `terraform_cost_south` are the original's
    /// local results.
    fn cmd_build_bridge(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        terraform_cost_north: Cost<'_>,
        terraform_cost_south: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdBuildBridge,
    ) {
        let CmdBuildBridge {
            mut tile_end,
            mut tile_start,
            transport_type,
            bridge_type,
            road_rail_type,
        } = args;
        w::hit(w::TB_BUILD_BRIDGE);
        let mut company = self.current_company();

        let mut railtype = RailType::INVALID_RAILTYPE;
        let mut roadtype = RoadType::INVALID_ROADTYPE;

        for t in [tile_start, tile_end] {
            if !self.world.is_valid_tile(t) {
                return cost.error(STR_ERROR_BRIDGE_THROUGH_MAP_BORDER);
            }
            /* User cannot modify height of tiles with one coordinate equal to zero, they are always at the sea level, and you can't build bridge in the sea.
             * Furthermore, they are void tiles unless map is infinite water. If we don't return for them here, we will still fail as their slope is invalid. */
            if self.map().tile_x(t) == 0 || self.map().tile_y(t) == 0 {
                return cost.error(if transport_type == TransportType::TRANSPORT_WATER {
                    STR_ERROR_BRIDGE_THROUGH_MAP_BORDER
                } else {
                    STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP
                });
            }
        }

        /* type of bridge */
        match transport_type {
            TransportType::TRANSPORT_ROAD => {
                roadtype = RoadType::from_underlying(road_rail_type);
                if !val_param_road_type(self.shared, roadtype) {
                    return cmd_error(cost);
                }
            }

            TransportType::TRANSPORT_RAIL => {
                railtype = RailType::from_underlying(road_rail_type);
                if !val_param_rail_type(self.shared, railtype) {
                    return cmd_error(cost);
                }
            }

            TransportType::TRANSPORT_WATER => {}

            /* Airports don't have bridges. */
            _ => return cmd_error(cost),
        }

        if company == Owner::OWNER_DEITY {
            if transport_type != TransportType::TRANSPORT_ROAD {
                return cmd_error(cost);
            }
            w::hit(w::TB_DEITY);
            let town = self.calc_closest_town_from_tile(tile_start);

            company = Owner::OWNER_TOWN;

            /* If we are not within a town, we are not owned by the town */
            if town.is_null() || {
                let owner = (self.shared.town_owner)(town);
                self.map().distance_square(tile_start, Self::xy(owner))
                    > Self::squared_town_zone_radius(owner, HouseZone::TownEdge)
            } {
                company = Owner::OWNER_NONE;
            }
        }

        if tile_start == tile_end {
            return cost.error(STR_ERROR_CAN_T_START_AND_END_ON);
        }

        let direction = if self.map().tile_x(tile_start) == self.map().tile_x(tile_end) {
            Axis::AXIS_Y
        } else if self.map().tile_y(tile_start) == self.map().tile_y(tile_end) {
            Axis::AXIS_X
        } else {
            return cost.error(STR_ERROR_START_AND_END_MUST_BE_IN);
        };

        if tile_end < tile_start {
            std::mem::swap(&mut tile_start, &mut tile_end);
        }

        let mut bridge_len = get_tunnel_bridge_length(self.map(), tile_start, tile_end);
        if transport_type != TransportType::TRANSPORT_WATER {
            /* set and test bridge length, availability */
            self.check_bridge_availability(ret, bridge_type, bridge_len, flags);
            if ret.failed() {
                return cost.take(ret);
            }
        } else if bridge_len > u32::from(self.max_bridge_length()) {
            return cost.error(STR_ERROR_BRIDGE_TOO_LONG);
        }
        bridge_len = bridge_len.wrapping_add(2); // begin and end tiles/ramps

        let (mut tileh_start, mut z_start) = self.world.tile_slope_z(tile_start);
        let (mut tileh_end, mut z_end) = self.world.tile_slope_z(tile_end);
        let mut pbs_reservation = false;

        self.check_bridge_slope(
            terraform_cost_north,
            BridgePieces::BRIDGE_PIECE_NORTH,
            direction,
            &mut tileh_start,
            &mut z_start,
        );
        self.check_bridge_slope(
            terraform_cost_south,
            BridgePieces::BRIDGE_PIECE_SOUTH,
            direction,
            &mut tileh_end,
            &mut z_end,
        );

        /* Aqueducts can't be built of flat land. */
        if transport_type == TransportType::TRANSPORT_WATER
            && (tileh_start == Slope::SLOPE_FLAT || tileh_end == Slope::SLOPE_FLAT)
        {
            return cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION);
        }
        if z_start != z_end {
            return cost.error(STR_ERROR_BRIDGEHEADS_NOT_SAME_HEIGHT);
        }

        cost.set(0);
        let mut owner;
        let is_new_owner;
        let mut road_rt = RoadType::INVALID_ROADTYPE;
        let mut tram_rt = RoadType::INVALID_ROADTYPE;
        if self.world.is_bridge_tile(tile_start)
            && self.world.is_bridge_tile(tile_end)
            && self.world.get_other_bridge_end(tile_start) == tile_end
            && self.world.get_tunnel_bridge_transport_type(tile_start) == transport_type
        {
            /* Replace a current bridge. */
            w::hit(w::TB_REPLACE_BRIDGE);

            match transport_type {
                TransportType::TRANSPORT_RAIL => {
                    /* Keep the reservation, the path stays valid. */
                    pbs_reservation = self.world.has_tunnel_bridge_reservation(tile_start);
                }

                TransportType::TRANSPORT_ROAD => {
                    /* Do not remove road types when upgrading a bridge */
                    road_rt = self.world.get_road_type_road(tile_start);
                    tram_rt = self.world.get_road_type_tram(tile_start);
                }

                _ => {}
            }

            /* If this is a railway bridge, make sure the railtypes match. */
            if transport_type == TransportType::TRANSPORT_RAIL
                && self.world.get_rail_type(tile_start) != railtype
            {
                return cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
            }

            /* If this is a road bridge, make sure the roadtype matches. */
            if transport_type == TransportType::TRANSPORT_ROAD {
                let existing_rt = if road_type_is_road(roadtype) {
                    road_rt
                } else {
                    tram_rt
                };
                if existing_rt != roadtype && existing_rt != RoadType::INVALID_ROADTYPE {
                    return cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
                }
            }

            if !flags.test(DoCommandFlag::QueryCost) {
                /* Do not replace the bridge with the same bridge type. */
                if bridge_type == self.world.get_bridge_type(tile_start)
                    && (transport_type != TransportType::TRANSPORT_ROAD
                        || road_rt == roadtype
                        || tram_rt == roadtype)
                {
                    return cost.error(STR_ERROR_ALREADY_BUILT);
                }

                /* Do not replace town bridges with lower speed bridges, unless in scenario editor. */
                if self.world.is_tile_owner(tile_start, Owner::OWNER_TOWN)
                    && crate::session::game_mode() != GameMode::GM_EDITOR
                {
                    let t = self.closest_town_from_tile(tile_start, u32::MAX);
                    if t.is_null() {
                        return cmd_error(cost);
                    }

                    if (self.s.speed)(bridge_type)
                        < (self.s.speed)(self.world.get_bridge_type(tile_start))
                    {
                        return self.command_cost_with_param(
                            cost,
                            STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS,
                            u64::from(self.authority.index(t).base()),
                        );
                    }
                    self.change_town_rating(
                        t,
                        &TownOwner::new(),
                        RATING_TUNNEL_BRIDGE_UP_STEP,
                        RATING_MAXIMUM,
                        flags,
                    );
                }
            }

            /* Do not allow replacing another company's bridges. */
            if !self.world.is_tile_owner(tile_start, company)
                && !self.world.is_tile_owner(tile_start, Owner::OWNER_TOWN)
                && !self.world.is_tile_owner(tile_start, Owner::OWNER_NONE)
            {
                return cost.error(STR_ERROR_AREA_IS_OWNED_BY_ANOTHER);
            }

            /* The cost of clearing the current bridge. */
            cost.add_cost(
                self.tunnel_bridge_clear_cost(tile_start, Price::PR_CLEAR_BRIDGE)
                    .saturating_mul(i64::from(bridge_len)),
            );
            owner = self.world.owner(tile_start);

            /* If bridge belonged to bankrupt company, it has a new owner now */
            is_new_owner = owner == Owner::OWNER_NONE;
            if is_new_owner {
                owner = company;
            }

            /* Check if the new bridge is compatible with tiles underneath. */
            let delta = if direction == Axis::AXIS_X {
                self.map().diff(1, 0)
            } else {
                self.map().diff(0, 1)
            };
            let mut tile = tile_start + delta;
            while tile != tile_end {
                self.check_build_above(ret, tile, flags, direction, z_start.wrapping_add(1));
                if ret.failed() {
                    return cost.take(ret);
                }
                cost.add_cost(ret.get_cost());
                tile += delta;
            }
        } else {
            /* Build a new bridge. */
            w::hit(w::TB_NEW_BRIDGE);

            let allow_on_slopes = self.shared.settings().build_on_slopes()
                && transport_type != TransportType::TRANSPORT_WATER;

            /* Try and clear the start landscape */
            self.landscape_clear(ret, flags, tile_start);
            if ret.failed() {
                return cost.take(ret);
            }
            cost.take(ret);

            if terraform_cost_north.failed()
                || (terraform_cost_north.get_cost() != 0 && !allow_on_slopes)
            {
                return cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION);
            }
            cost.add_cost(terraform_cost_north.get_cost());

            /* Try and clear the end landscape */
            self.landscape_clear(ret, flags, tile_end);
            if ret.failed() {
                return cost.take(ret);
            }
            cost.add_cost(ret.get_cost());

            /* false - end tile slope check */
            if terraform_cost_south.failed()
                || (terraform_cost_south.get_cost() != 0 && !allow_on_slopes)
            {
                return cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION);
            }
            cost.add_cost(terraform_cost_south.get_cost());

            /* Check for bridges above the bridge ramps. */
            for tile in [tile_start, tile_end] {
                if !self.world.is_bridge_above(tile) {
                    continue;
                }

                if direction == self.world.get_bridge_axis(tile) {
                    return cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
                }

                if z_start.wrapping_add(1)
                    == self
                        .world
                        .get_bridge_height(self.world.get_northern_bridge_end(tile))
                {
                    return cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
                }
            }

            let delta = self.map().offs_by_axis(direction);
            let mut tile = tile_start + delta;
            while tile != tile_end {
                if self.world.tile_max_z(tile) > z_start {
                    return cost.error(STR_ERROR_BRIDGE_TOO_LOW_FOR_TERRAIN);
                }

                if z_start
                    >= self
                        .world
                        .tile_z(tile)
                        .wrapping_add(i32::from(self.max_bridge_height()))
                {
                    /*
                     * Disallow too high bridges.
                     * Properly rendering a map where very high bridges (might) exist is expensive.
                     * See http://www.tt-forums.net/viewtopic.php?f=33&t=40844&start=980#p1131762
                     * for a detailed discussion. z_start here is one heightlevel below the bridge level.
                     */
                    return cost.error(STR_ERROR_BRIDGE_TOO_HIGH_FOR_TERRAIN);
                }

                if self.world.is_bridge_above(tile) {
                    /* Disallow crossing bridges for the time being */
                    return cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
                }

                self.check_build_above(ret, tile, flags, direction, z_start.wrapping_add(1));
                if ret.failed() {
                    return cost.take(ret);
                }
                cost.add_cost(ret.get_cost());

                if flags.test(DoCommandFlag::Execute) {
                    /* We do this here because when replacing a bridge with another
                     * type calling SetBridgeMiddle isn't needed. After all, the
                     * tile already has the has_bridge_above bits set. */
                    (self.s.set_middle)(tile.base(), direction);
                }
                tile += delta;
            }

            owner = company;
            is_new_owner = true;
        }

        let mut hasroad = road_rt != RoadType::INVALID_ROADTYPE;
        let mut hastram = tram_rt != RoadType::INVALID_ROADTYPE;
        if transport_type == TransportType::TRANSPORT_ROAD {
            if road_type_is_road(roadtype) {
                road_rt = roadtype;
            }
            if road_type_is_tram(roadtype) {
                tram_rt = roadtype;
            }
        }

        /* do the drill? */
        if flags.test(DoCommandFlag::Execute) {
            let dir = axis_to_diag_dir(direction);

            let c = self.company_get_if_valid(company);
            // `c->infrastructure`, resolved at its first access.
            let infrastructure = std::cell::OnceCell::new();
            let infrastructure =
                |c: &CompanyRef| *infrastructure.get_or_init(|| self.infrastructure(c));
            match transport_type {
                TransportType::TRANSPORT_RAIL => {
                    /* Add to company infrastructure count if required. */
                    if is_new_owner && let Some(c) = &c {
                        Self::add_rail_infrastructure(
                            infrastructure(c),
                            railtype,
                            bridge_len.wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR),
                        );
                    }
                    (self.s.make_rail_bridge)(
                        tile_start.base(),
                        owner.base(),
                        bridge_type,
                        dir,
                        railtype,
                    );
                    (self.s.make_rail_bridge)(
                        tile_end.base(),
                        owner.base(),
                        bridge_type,
                        reverse_diag_dir(dir),
                        railtype,
                    );
                    self.world
                        .set_tunnel_bridge_reservation(tile_start, pbs_reservation);
                    self.world
                        .set_tunnel_bridge_reservation(tile_end, pbs_reservation);
                }

                TransportType::TRANSPORT_ROAD => {
                    if is_new_owner {
                        /* Also give unowned present roadtypes to new owner */
                        if hasroad
                            && self.world.get_road_owner(
                                tile_start,
                                crate::road_type::RoadTramType::RTT_ROAD,
                            ) == Owner::OWNER_NONE
                        {
                            hasroad = false;
                        }
                        if hastram
                            && self.world.get_road_owner(
                                tile_start,
                                crate::road_type::RoadTramType::RTT_TRAM,
                            ) == Owner::OWNER_NONE
                        {
                            hastram = false;
                        }
                    }
                    if let Some(c) = &c {
                        /* Add all new road types to the company infrastructure counter. */
                        if !hasroad && road_rt != RoadType::INVALID_ROADTYPE {
                            /* A full diagonal road tile has two road bits. */
                            Self::add_road_infrastructure(
                                infrastructure(c),
                                road_rt,
                                bridge_len
                                    .wrapping_mul(2)
                                    .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR),
                            );
                        }
                        if !hastram && tram_rt != RoadType::INVALID_ROADTYPE {
                            /* A full diagonal road tile has two road bits. */
                            Self::add_road_infrastructure(
                                infrastructure(c),
                                tram_rt,
                                bridge_len
                                    .wrapping_mul(2)
                                    .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR),
                            );
                        }
                    }
                    let owner_road = if hasroad {
                        self.world
                            .get_road_owner(tile_start, crate::road_type::RoadTramType::RTT_ROAD)
                    } else {
                        company
                    };
                    let owner_tram = if hastram {
                        self.world
                            .get_road_owner(tile_start, crate::road_type::RoadTramType::RTT_TRAM)
                    } else {
                        company
                    };
                    (self.s.make_road_bridge)(
                        tile_start.base(),
                        owner.base(),
                        owner_road.base(),
                        owner_tram.base(),
                        bridge_type,
                        dir,
                        road_rt,
                        tram_rt,
                    );
                    (self.s.make_road_bridge)(
                        tile_end.base(),
                        owner.base(),
                        owner_road.base(),
                        owner_tram.base(),
                        bridge_type,
                        reverse_diag_dir(dir),
                        road_rt,
                        tram_rt,
                    );
                }

                TransportType::TRANSPORT_WATER => {
                    if is_new_owner && let Some(c) = &c {
                        Self::add_water_infrastructure(
                            infrastructure(c),
                            bridge_len.wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR),
                        );
                    }
                    (self.s.make_aqueduct)(tile_start.base(), owner.base(), dir);
                    (self.s.make_aqueduct)(tile_end.base(), owner.base(), reverse_diag_dir(dir));
                    self.check_for_docking_tile(tile_start);
                    self.check_for_docking_tile(tile_end);
                }

                _ => crate::services_assert::not_reached(),
            }

            /* Mark all tiles dirty */
            crate::tunnelbridge::mark_bridge_dirty_between(
                self.shared,
                tile_start,
                tile_end,
                axis_to_diag_dir(direction),
                z_start.cast_unsigned(),
            );
            self.dirty_company_infrastructure_windows(company);
        }

        if flags.test(DoCommandFlag::Execute) && transport_type == TransportType::TRANSPORT_RAIL {
            let track = axis_to_track(direction);
            self.add_side_to_signal_buffer(tile_start, DiagDirection::INVALID_DIAGDIR, company);
            yapf_notify_track_layout_change(tile_start, track);
        }

        /* Human players that build bridges get a selection to choose from (DoCommandFlag::QueryCost)
         * It's unnecessary to execute this command every time for every bridge.
         * So it is done only for humans and cost is computed in bridge_gui.cpp.
         * For (non-spectated) AI, Towns this has to be of course calculated. */
        let c = self.company_get_if_valid(company);
        if !flags.test(DoCommandFlag::QueryCost)
            || c.as_ref()
                .is_some_and(|c| self.is_ai(c) && company != self.local_company())
        {
            if flags.test(DoCommandFlag::QueryCost) {
                w::hit(w::TB_AI_QUERY);
            }
            match transport_type {
                TransportType::TRANSPORT_ROAD => {
                    if road_rt != RoadType::INVALID_ROADTYPE {
                        cost.add_cost(
                            road_build_cost(self.shared, road_rt)
                                .saturating_mul(i64::from(bridge_len.wrapping_mul(2))),
                        );
                    }
                    if tram_rt != RoadType::INVALID_ROADTYPE {
                        cost.add_cost(
                            road_build_cost(self.shared, tram_rt)
                                .saturating_mul(i64::from(bridge_len.wrapping_mul(2))),
                        );
                    }
                }

                TransportType::TRANSPORT_RAIL => cost.add_cost(
                    rail_build_cost(self.shared, railtype).saturating_mul(i64::from(bridge_len)),
                ),
                _ => {}
            }

            if c.is_some() {
                bridge_len = calc_bridge_len_cost_factor(bridge_len.cast_signed()).cast_unsigned();
            }

            if transport_type == TransportType::TRANSPORT_WATER {
                /* Aqueducts use a separate base cost. */
                cost.add_cost(
                    i64::from(bridge_len).saturating_mul(price(Price::PR_BUILD_AQUEDUCT)),
                );
            } else {
                cost.add_cost(
                    i64::from(bridge_len)
                        .saturating_mul(price(Price::PR_BUILD_BRIDGE))
                        .saturating_mul(i64::from((self.s.price)(bridge_type)))
                        >> 8,
                );
            }
        }
    }

    /// `CmdBuildTunnel`: build a tunnel. Writes the cost of this operation or an error into
    /// `cost`; `ret` is the original's local result.
    fn cmd_build_tunnel(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdBuildTunnel,
    ) {
        let CmdBuildTunnel {
            start_tile,
            transport_type,
            road_rail_type,
        } = args;
        w::hit(w::TB_BUILD_TUNNEL);
        let mut company = self.current_company();

        let mut railtype = RailType::INVALID_RAILTYPE;
        let mut roadtype = RoadType::INVALID_ROADTYPE;
        BUILD_TUNNEL_ENDTILE.store(0, Ordering::Relaxed);
        match transport_type {
            TransportType::TRANSPORT_RAIL => {
                railtype = RailType::from_underlying(road_rail_type);
                if !val_param_rail_type(self.shared, railtype) {
                    return cmd_error(cost);
                }
            }

            TransportType::TRANSPORT_ROAD => {
                roadtype = RoadType::from_underlying(road_rail_type);
                if !val_param_road_type(self.shared, roadtype) {
                    return cmd_error(cost);
                }
            }

            _ => return cmd_error(cost),
        }

        if company == Owner::OWNER_DEITY {
            if transport_type != TransportType::TRANSPORT_ROAD {
                return cmd_error(cost);
            }
            w::hit(w::TB_DEITY);
            let town = self.calc_closest_town_from_tile(start_tile);

            company = Owner::OWNER_TOWN;

            /* If we are not within a town, we are not owned by the town */
            if town.is_null() || {
                let owner = (self.shared.town_owner)(town);
                self.map().distance_square(start_tile, Self::xy(owner))
                    > Self::squared_town_zone_radius(owner, HouseZone::TownEdge)
            } {
                company = Owner::OWNER_NONE;
            }
        }

        let (start_tileh, start_z) = self.world.tile_slope_z(start_tile);
        let direction = get_inclined_slope_direction(start_tileh);
        if direction == DiagDirection::INVALID_DIAGDIR {
            return cost.error(STR_ERROR_SITE_UNSUITABLE_FOR_TUNNEL);
        }

        if self.world.has_tile_water_ground(start_tile) {
            return cost.error(STR_ERROR_CAN_T_BUILD_ON_WATER);
        }

        self.landscape_clear(ret, flags, start_tile);
        if ret.failed() {
            return cost.take(ret);
        }

        /* XXX - do NOT change 'ret' in the loop, as it is used as the price
         * for the clearing of the entrance of the tunnel. Assigning it to
         * cost before the loop will yield different costs depending on start-
         * position, because of increased-cost-by-length: 'cost += cost >> 3' */

        let delta = self.map().tile_offs_by_diag_dir(direction);
        let tunnel_in_way_dir = if diag_dir_to_axis(direction) == Axis::AXIS_Y {
            if self.map().tile_x(start_tile) < self.map().max_x() / 2 {
                DiagDirection::DIAGDIR_SW
            } else {
                DiagDirection::DIAGDIR_NE
            }
        } else if self.map().tile_y(start_tile) < self.map().max_x() / 2 {
            DiagDirection::DIAGDIR_SE
        } else {
            DiagDirection::DIAGDIR_NW
        };

        let mut end_tile = start_tile;

        /* Tile shift coefficient. Will decrease for very long tunnels to avoid exponential growth of price*/
        let mut tiles_coef = 3;
        /* Number of tiles from start of tunnel */
        let mut tiles: i32 = 0;
        /* Number of tiles at which the cost increase coefficient per tile is halved */
        let mut tiles_bump: i32 = 25;

        cost.set(0);
        let mut end_tileh;
        let mut end_z;
        loop {
            end_tile += delta;
            if !self.world.is_valid_tile(end_tile) {
                return cost.error(STR_ERROR_TUNNEL_THROUGH_MAP_BORDER);
            }
            (end_tileh, end_z) = self.world.tile_slope_z(end_tile);

            if start_z == end_z {
                break;
            }

            if !crate::cheat::crossing_tunnels()
                && self
                    .world
                    .is_tunnel_in_way_dir(end_tile, start_z, tunnel_in_way_dir)
            {
                return cost.error(STR_ERROR_ANOTHER_TUNNEL_IN_THE_WAY);
            }

            tiles = tiles.wrapping_add(1);
            if tiles == tiles_bump {
                tiles_coef += 1;
                tiles_bump = tiles_bump.wrapping_mul(2);
            }

            cost.add_cost(price(Price::PR_BUILD_TUNNEL));
            cost.add_cost(cost.get_cost() >> tiles_coef); // add a multiplier for longer tunnels
        }

        /* Add the cost of the entrance */
        cost.add_cost(price(Price::PR_BUILD_TUNNEL));
        cost.add_cost(ret.get_cost());

        /* if the command fails from here on we want the end tile to be highlighted */
        BUILD_TUNNEL_ENDTILE.store(end_tile.base(), Ordering::Relaxed);

        if tiles > i32::from(self.max_tunnel_length()) {
            return cost.error(STR_ERROR_TUNNEL_TOO_LONG);
        }

        if self.world.has_tile_water_ground(end_tile) {
            return cost.error(STR_ERROR_CAN_T_BUILD_ON_WATER);
        }

        /* Clear the tile in any case */
        self.landscape_clear(ret, flags, end_tile);
        if ret.failed() {
            return cost.error(STR_ERROR_UNABLE_TO_EXCAVATE_LAND);
        }
        cost.add_cost(ret.get_cost());

        /* slope of end tile must be complementary to the slope of the start tile */
        if end_tileh != complement_slope(start_tileh) {
            w::hit(w::TB_TUNNEL_TERRAFORM);
            /* Mark the tile as already cleared for the terraform command.
             * Do this for all tiles (like trees), not only objects.
             * Then hide the tile from the terraforming command. */
            let coa = crate::objects::hide_for_tunnel(self.map(), end_tile);

            /* CMD_TERRAFORM_LAND may append further items to _cleared_object_areas,
             * however it will never erase or re-order existing items.
             * _cleared_object_areas is a value-type self-resizing vector, therefore appending items
             * may result in a backing-store re-allocation, which would invalidate a pointer to
             * the entry. The index of the entry into the _cleared_object_areas vector remains
             * valid, and can be used safely after the CMD_TERRAFORM_LAND operation.
             * The entry is held by its index alone, so no dangling pointer to it is left
             * which could inadvertently be dereferenced.
             */
            native_assert!(self.world.assertions() => coa.index < crate::objects::cleared_object_areas_len());
            let coa_index = coa.index;
            // more than 2**32 cleared areas would be a bug in itself
            native_assert!(self.world.assertions() => coa_index < u32::MAX as usize);

            self.terraform_land(ret, flags, end_tile, end_tileh & start_tileh, false);
            crate::objects::restore_after_tunnel(coa);
            if ret.failed() {
                return cost.error(STR_ERROR_UNABLE_TO_EXCAVATE_LAND);
            }
            cost.add_cost(ret.get_cost());
        }
        cost.add_cost(price(Price::PR_BUILD_TUNNEL));

        /* Pay for the rail/road in the tunnel including entrances */
        match transport_type {
            TransportType::TRANSPORT_ROAD => cost.add_cost(
                road_build_cost(self.shared, roadtype)
                    .saturating_mul(i64::from(tiles.wrapping_add(2)))
                    .saturating_mul(2),
            ),
            TransportType::TRANSPORT_RAIL => cost.add_cost(
                rail_build_cost(self.shared, railtype)
                    .saturating_mul(i64::from(tiles.wrapping_add(2))),
            ),
            _ => crate::services_assert::not_reached(),
        }

        if flags.test(DoCommandFlag::Execute) {
            let c = self.company_get_if_valid(company);
            let num_pieces = tiles
                .wrapping_add(2)
                .cast_unsigned()
                .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR);
            if transport_type == TransportType::TRANSPORT_RAIL {
                if let Some(c) = &c {
                    Self::add_rail_infrastructure(self.infrastructure(c), railtype, num_pieces);
                }
                (self.s.make_rail_tunnel)(start_tile.base(), company.base(), direction, railtype);
                (self.s.make_rail_tunnel)(
                    end_tile.base(),
                    company.base(),
                    reverse_diag_dir(direction),
                    railtype,
                );
                self.add_side_to_signal_buffer(start_tile, DiagDirection::INVALID_DIAGDIR, company);
                yapf_notify_track_layout_change(start_tile, diag_dir_to_diag_track(direction));
            } else {
                if let Some(c) = &c {
                    // A full diagonal road has two road bits.
                    Self::add_road_infrastructure(
                        self.infrastructure(c),
                        roadtype,
                        num_pieces.wrapping_mul(2),
                    );
                }
                let road_rt = if road_type_is_road(roadtype) {
                    roadtype
                } else {
                    RoadType::INVALID_ROADTYPE
                };
                let tram_rt = if road_type_is_tram(roadtype) {
                    roadtype
                } else {
                    RoadType::INVALID_ROADTYPE
                };
                (self.s.make_road_tunnel)(
                    start_tile.base(),
                    company.base(),
                    direction,
                    road_rt,
                    tram_rt,
                );
                (self.s.make_road_tunnel)(
                    end_tile.base(),
                    company.base(),
                    reverse_diag_dir(direction),
                    road_rt,
                    tram_rt,
                );
            }
            self.dirty_company_infrastructure_windows(company);
        }
    }

    /// `CheckAllowRemoveTunnelBridge`: are we allowed to remove the tunnel or bridge at
    /// `tile`, an end point of the tunnel or bridge? Writes a succeeded command if the tunnel
    /// or bridge may be removed, a failed command otherwise, into `out`.
    fn check_allow_remove_tunnel_bridge(&self, out: Cost<'_>, tile: TileIndex) {
        /* Floods can remove anything as well as the scenario editor */
        if self.current_company() == Owner::OWNER_WATER
            || crate::session::game_mode() == GameMode::GM_EDITOR
        {
            return out.zero();
        }

        match self.world.get_tunnel_bridge_transport_type(tile) {
            TransportType::TRANSPORT_ROAD => {
                let road_rt = self.world.get_road_type_road(tile);
                let tram_rt = self.world.get_road_type_tram(tile);
                let mut road_owner = self.current_company();
                let mut tram_owner = self.current_company();

                if road_rt != RoadType::INVALID_ROADTYPE {
                    road_owner = self
                        .world
                        .get_road_owner(tile, crate::road_type::RoadTramType::RTT_ROAD);
                }
                if tram_rt != RoadType::INVALID_ROADTYPE {
                    tram_owner = self
                        .world
                        .get_road_owner(tile, crate::road_type::RoadTramType::RTT_TRAM);
                }

                /* We can remove unowned road and if the town allows it */
                if road_owner == Owner::OWNER_TOWN
                    && self.current_company() != Owner::OWNER_TOWN
                    && !((self.road.extra_dynamite)() || crate::cheat::magic_bulldozer())
                {
                    /* Town does not allow */
                    return self.check_tile_ownership(out, tile);
                }
                if road_owner == Owner::OWNER_NONE || road_owner == Owner::OWNER_TOWN {
                    road_owner = self.current_company();
                }
                if tram_owner == Owner::OWNER_NONE {
                    tram_owner = self.current_company();
                }

                self.check_ownership(out, road_owner, tile);
                if out.succeeded() {
                    self.check_ownership(out, tram_owner, tile);
                }
            }

            TransportType::TRANSPORT_RAIL => {
                self.check_ownership(out, self.world.owner(tile), TileIndex::from_base(0));
            }

            TransportType::TRANSPORT_WATER => {
                /* Always allow to remove aqueducts without owner. */
                let mut aqueduct_owner = self.world.owner(tile);
                if aqueduct_owner == Owner::OWNER_NONE {
                    aqueduct_owner = self.current_company();
                }
                self.check_ownership(out, aqueduct_owner, TileIndex::from_base(0));
            }

            _ => crate::services_assert::not_reached(),
        }
    }

    /// `DoClearTunnel`: remove a tunnel from the game, update town rating, etc. `tile` is a
    /// tile containing one of the endpoints of the tunnel. Writes the succeeded or failed
    /// command into `cost`; `ret` is the original's local result.
    fn do_clear_tunnel(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
    ) {
        w::hit(w::TB_CLEAR_TUNNEL);
        self.check_allow_remove_tunnel_bridge(ret, tile);
        if ret.failed() {
            return cost.take(ret);
        }

        let endtile = self.world.get_other_tunnel_end(tile);

        self.tunnel_bridge_is_free(ret, tile, endtile);
        if ret.failed() {
            w::hit(w::TB_OCCUPIED);
            return cost.take(ret);
        }

        BUILD_TUNNEL_ENDTILE.store(endtile.base(), Ordering::Relaxed);

        let mut t = std::ptr::null();
        let town_owner = TownOwner::new();
        if self.world.is_tile_owner(tile, Owner::OWNER_TOWN)
            && crate::session::game_mode() != GameMode::GM_EDITOR
        {
            t = self.closest_town_from_tile(tile, u32::MAX); // town penalty rating

            /* Check if you are allowed to remove the tunnel owned by a town
             * Removal depends on difficulty settings */
            self.check_for_town_rating(
                ret,
                flags,
                t,
                TownRatingCheckType::TunnelBridgeRemove,
                &town_owner,
            );
            if ret.failed() {
                return cost.take(ret);
            }
        }

        /* checks if the owner is town then decrease town rating by RATING_TUNNEL_BRIDGE_DOWN_STEP until
         * you have a "Poor" (0) town rating */
        if self.world.is_tile_owner(tile, Owner::OWNER_TOWN)
            && crate::session::game_mode() != GameMode::GM_EDITOR
        {
            self.change_town_rating(
                t,
                &town_owner,
                RATING_TUNNEL_BRIDGE_DOWN_STEP,
                RATING_TUNNEL_BRIDGE_MINIMUM,
                flags,
            );
        }

        let base_cost = self.tunnel_bridge_clear_cost(tile, Price::PR_CLEAR_TUNNEL);
        let len = get_tunnel_bridge_length(self.map(), tile, endtile).wrapping_add(2); // Don't forget the end tiles.

        if flags.test(DoCommandFlag::Execute) {
            if self.world.get_tunnel_bridge_transport_type(tile) == TransportType::TRANSPORT_RAIL {
                /* We first need to request values before calling DoClearSquare */
                let dir = self.world.get_tunnel_bridge_direction(tile);
                let track = diag_dir_to_diag_track(dir);
                let owner = self.world.owner(tile);

                let mut v = Handle::NONE;
                if self.world.has_tunnel_bridge_reservation(tile) {
                    w::hit(w::TB_RESERVATION);
                    v = self.get_train_for_reservation(tile, track);
                    if v != Handle::NONE {
                        self.free_train_track_reservation(v);
                    }
                }

                if self.company_is_valid_id(owner) {
                    let c = CompanyGet::new(owner);
                    Self::add_rail_infrastructure(
                        self.company_get(&c),
                        self.world.get_rail_type(tile),
                        len.wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR)
                            .wrapping_neg(),
                    );
                    self.dirty_company_infrastructure_windows(owner);
                }

                self.do_clear_square(tile);
                self.do_clear_square(endtile);

                /* cannot use INVALID_DIAGDIR for signal update because the tunnel doesn't exist anymore */
                self.add_side_to_signal_buffer(tile, reverse_diag_dir(dir), owner);
                self.add_side_to_signal_buffer(endtile, dir, owner);

                yapf_notify_track_layout_change(tile, track);
                yapf_notify_track_layout_change(endtile, track);

                if v != Handle::NONE {
                    self.try_path_reserve(v, false);
                }
            } else {
                /* A full diagonal road tile has two road bits. */
                self.update_company_road_infrastructure(
                    self.world.get_road_type_road(tile),
                    self.world
                        .get_road_owner(tile, crate::road_type::RoadTramType::RTT_ROAD),
                    len.wrapping_mul(2)
                        .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR)
                        .cast_signed()
                        .wrapping_neg(),
                );
                self.update_company_road_infrastructure(
                    self.world.get_road_type_tram(tile),
                    self.world
                        .get_road_owner(tile, crate::road_type::RoadTramType::RTT_TRAM),
                    len.wrapping_mul(2)
                        .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR)
                        .cast_signed()
                        .wrapping_neg(),
                );

                self.do_clear_square(tile);
                self.do_clear_square(endtile);
            }
        }

        cost.set(i64::from(len).saturating_mul(base_cost));
    }

    /// `DoClearBridge`: remove a bridge from the game, update town rating, etc. `tile` is a
    /// tile containing one of the endpoints of the bridge. Writes the succeeded or failed
    /// command into `cost`; `ret` is the original's local result.
    fn do_clear_bridge(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
    ) {
        w::hit(w::TB_CLEAR_BRIDGE);
        self.check_allow_remove_tunnel_bridge(ret, tile);
        if ret.failed() {
            return cost.take(ret);
        }

        let endtile = self.world.get_other_bridge_end(tile);

        self.tunnel_bridge_is_free(ret, tile, endtile);
        if ret.failed() {
            w::hit(w::TB_OCCUPIED);
            return cost.take(ret);
        }

        let direction = self.world.get_tunnel_bridge_direction(tile);
        let delta = self.map().tile_offs_by_diag_dir(direction);

        let mut t = std::ptr::null();
        let town_owner = TownOwner::new();
        if self.world.is_tile_owner(tile, Owner::OWNER_TOWN)
            && crate::session::game_mode() != GameMode::GM_EDITOR
        {
            t = self.closest_town_from_tile(tile, u32::MAX); // town penalty rating

            /* Check if you are allowed to remove the bridge owned by a town
             * Removal depends on difficulty settings */
            self.check_for_town_rating(
                ret,
                flags,
                t,
                TownRatingCheckType::TunnelBridgeRemove,
                &town_owner,
            );
            if ret.failed() {
                return cost.take(ret);
            }
        }

        /* checks if the owner is town then decrease town rating by RATING_TUNNEL_BRIDGE_DOWN_STEP until
         * you have a "Poor" (0) town rating */
        if self.world.is_tile_owner(tile, Owner::OWNER_TOWN)
            && crate::session::game_mode() != GameMode::GM_EDITOR
        {
            self.change_town_rating(
                t,
                &town_owner,
                RATING_TUNNEL_BRIDGE_DOWN_STEP,
                RATING_TUNNEL_BRIDGE_MINIMUM,
                flags,
            );
        }

        let base_cost = self.tunnel_bridge_clear_cost(tile, Price::PR_CLEAR_BRIDGE);
        let len = get_tunnel_bridge_length(self.map(), tile, endtile).wrapping_add(2); // Don't forget the end tiles.

        if flags.test(DoCommandFlag::Execute) {
            /* read this value before actual removal of bridge */
            let rail =
                self.world.get_tunnel_bridge_transport_type(tile) == TransportType::TRANSPORT_RAIL;
            let owner = self.world.owner(tile);
            let height = self.world.get_bridge_height(tile);
            let mut v = Handle::NONE;

            if rail && self.world.has_tunnel_bridge_reservation(tile) {
                w::hit(w::TB_RESERVATION);
                v = self.get_train_for_reservation(tile, diag_dir_to_diag_track(direction));
                if v != Handle::NONE {
                    self.free_train_track_reservation(v);
                }
            }

            /* Update company infrastructure counts. */
            if rail {
                if self.company_is_valid_id(owner) {
                    let c = CompanyGet::new(owner);
                    Self::add_rail_infrastructure(
                        self.company_get(&c),
                        self.world.get_rail_type(tile),
                        len.wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR)
                            .wrapping_neg(),
                    );
                }
            } else if self.world.get_tunnel_bridge_transport_type(tile)
                == TransportType::TRANSPORT_ROAD
            {
                /* A full diagonal road tile has two road bits. */
                self.update_company_road_infrastructure(
                    self.world.get_road_type_road(tile),
                    self.world
                        .get_road_owner(tile, crate::road_type::RoadTramType::RTT_ROAD),
                    len.wrapping_mul(2)
                        .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR)
                        .cast_signed()
                        .wrapping_neg(),
                );
                self.update_company_road_infrastructure(
                    self.world.get_road_type_tram(tile),
                    self.world
                        .get_road_owner(tile, crate::road_type::RoadTramType::RTT_TRAM),
                    len.wrapping_mul(2)
                        .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR)
                        .cast_signed()
                        .wrapping_neg(),
                );
            } else {
                // Aqueduct
                if self.company_is_valid_id(owner) {
                    let c = CompanyGet::new(owner);
                    Self::add_water_infrastructure(
                        self.company_get(&c),
                        len.wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR)
                            .wrapping_neg(),
                    );
                }
            }
            self.dirty_company_infrastructure_windows(owner);

            self.do_clear_square(tile);
            self.do_clear_square(endtile);

            let mut c = tile + delta;
            while c != endtile {
                /* do not let trees appear from 'nowhere' after removing bridge */
                if self.world.is_normal_road_tile(c)
                    && self.world.get_roadside(c) == Roadside::Trees
                {
                    let minz = self.world.tile_max_z(c).wrapping_add(3);
                    if height < minz {
                        self.set_roadside(c, Roadside::Paved);
                    }
                }
                (self.shared.clear_bridge_middle)(c.base());
                self.mark_tile_dirty_by_tile_offset(
                    c,
                    height
                        .cast_unsigned()
                        .wrapping_sub(self.tile_height(c))
                        .cast_signed(),
                );
                c += delta;
            }

            if rail {
                /* cannot use INVALID_DIAGDIR for signal update because the bridge doesn't exist anymore */
                self.add_side_to_signal_buffer(tile, reverse_diag_dir(direction), owner);
                self.add_side_to_signal_buffer(endtile, direction, owner);

                let track = diag_dir_to_diag_track(direction);
                yapf_notify_track_layout_change(tile, track);
                yapf_notify_track_layout_change(endtile, track);

                if v != Handle::NONE {
                    self.try_path_reserve(v, true);
                }
            }
        }

        cost.set(i64::from(len).saturating_mul(base_cost));
    }

    /// `ClearTile_TunnelBridge`: remove a tunnel or a bridge from the game. `tile` is a tile
    /// containing one of the endpoints. Writes the succeeded or failed command into `cost`;
    /// `ret` is the scratch result of the clearing.
    fn clear_tile_tunnel_bridge(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
    ) {
        if self.world.is_tunnel(tile) {
            if flags.test(DoCommandFlag::Auto) {
                return cost.error(STR_ERROR_MUST_DEMOLISH_TUNNEL_FIRST);
            }
            self.do_clear_tunnel(cost, ret, tile, flags);
        } else {
            // IsBridge(tile)
            if flags.test(DoCommandFlag::Auto) {
                return cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
            }
            self.do_clear_bridge(cost, ret, tile, flags);
        }
    }

    /// `ChangeTileOwner_TunnelBridge`; `ret` receives the discarded command result.
    fn change_tile_owner_tunnel_bridge(
        &self,
        ret: Cost<'_>,
        tile: TileIndex,
        old_owner: Owner,
        new_owner: Owner,
    ) {
        w::hit(w::TB_OWNER);
        let old = CompanyGet::new(old_owner);
        let new = CompanyGet::new(new_owner);
        let other_end = self.world.get_other_tunnel_bridge_end(tile);
        /* Set number of pieces to zero if it's the southern tile as we
         * don't want to update the infrastructure counts twice. */
        let num_pieces = if tile < other_end {
            get_tunnel_bridge_length(self.map(), tile, other_end)
                .wrapping_add(2)
                .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR)
        } else {
            0
        };

        let tt = self.world.get_tunnel_bridge_transport_type(tile);

        if tt == TransportType::TRANSPORT_ROAD {
            for rtt in ROADTRAMTYPES {
                /* Update all roadtypes, no matter if they are present */
                if self.world.get_road_owner(tile, rtt) == old_owner {
                    let rt = self.world.get_road_type(tile, rtt);
                    if rt != RoadType::INVALID_ROADTYPE {
                        /* Update company infrastructure counts. A full diagonal road tile has two road bits.
                         * No need to dirty windows here, we'll redraw the whole screen anyway. */
                        Self::add_road_infrastructure(
                            self.company_get(&old),
                            rt,
                            num_pieces.wrapping_mul(2).wrapping_neg(),
                        );
                        if new_owner != Owner::INVALID_OWNER {
                            Self::add_road_infrastructure(
                                self.company_get(&new),
                                rt,
                                num_pieces.wrapping_mul(2),
                            );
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
        }

        if !self.world.is_tile_owner(tile, old_owner) {
            return;
        }

        /* Update company infrastructure counts for rail and water as well.
         * No need to dirty windows here, we'll redraw the whole screen anyway. */
        let old = self.company_get(&old);
        if tt == TransportType::TRANSPORT_RAIL {
            Self::add_rail_infrastructure(
                old,
                self.world.get_rail_type(tile),
                num_pieces.wrapping_neg(),
            );
            if new_owner != Owner::INVALID_OWNER {
                Self::add_rail_infrastructure(
                    self.company_get(&new),
                    self.world.get_rail_type(tile),
                    num_pieces,
                );
            }
        } else if tt == TransportType::TRANSPORT_WATER {
            Self::add_water_infrastructure(old, num_pieces.wrapping_neg());
            if new_owner != Owner::INVALID_OWNER {
                Self::add_water_infrastructure(self.company_get(&new), num_pieces);
            }
        }

        if new_owner != Owner::INVALID_OWNER {
            self.world.set_tile_owner(tile, new_owner);
        } else if tt == TransportType::TRANSPORT_RAIL {
            /* Since all of our vehicles have been removed, it is safe to remove the rail
             * bridge / tunnel. */
            self.landscape_clear(
                ret,
                DoCommandFlags::from_element(DoCommandFlag::Execute).set(DoCommandFlag::Bankrupt),
                tile,
            );
            native_assert!(self.world.assertions() => ret.succeeded());
        } else {
            /* In any other case, we can safely reassign the ownership to OWNER_NONE. */
            self.world.set_tile_owner(tile, Owner::OWNER_NONE);
        }
    }

    /// `TerraformTile_TunnelBridge`; `res` is the original's local result.
    fn terraform_tile_tunnel_bridge(
        &self,
        cost: Cost<'_>,
        res: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        mut z_new: i32,
        mut tileh_new: Slope,
    ) {
        if self.shared.settings().build_on_slopes()
            && crate::autoslope::autoslope_enabled(self.shared)
            && self.world.is_bridge(tile)
            && self.world.get_tunnel_bridge_transport_type(tile) != TransportType::TRANSPORT_WATER
        {
            let direction = self.world.get_tunnel_bridge_direction(tile);
            let axis = diag_dir_to_axis(direction);
            let (mut tileh_old, mut z_old) = self.world.tile_slope_z(tile);

            /* Check if new slope is valid for bridges in general (so we can safely call GetBridgeFoundation()) */
            let bridge_piece = if direction == DiagDirection::DIAGDIR_NW
                || direction == DiagDirection::DIAGDIR_NE
            {
                BridgePieces::BRIDGE_PIECE_SOUTH
            } else {
                BridgePieces::BRIDGE_PIECE_NORTH
            };
            self.check_bridge_slope(res, bridge_piece, axis, &mut tileh_old, &mut z_old);
            self.check_bridge_slope(res, bridge_piece, axis, &mut tileh_new, &mut z_new);

            /* Surface slope is valid and remains unchanged? */
            if res.succeeded() && z_old == z_new && tileh_old == tileh_new {
                w::hit(w::TB_AUTOSLOPE);
                return cost.set(price(Price::PR_BUILD_FOUNDATION));
            }
        }

        self.landscape_clear(cost, flags, tile);
    }

    /// `CheckBuildAbove_TunnelBridge`.
    fn check_build_above_tunnel_bridge(
        &self,
        cost: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        axis: Axis,
        height: i32,
    ) {
        w::hit(w::TB_BUILD_ABOVE);
        if self.world.is_tunnel(tile) {
            return cost.zero();
        }

        if axis != diag_dir_to_axis(self.world.get_tunnel_bridge_direction(tile))
            && height > self.world.get_bridge_height(tile)
        {
            return cost.zero();
        }

        self.landscape_clear(cost, flags, tile);
    }
}

/// `ClearTile_TunnelBridge` into `cost`; `ret` is its scratch result.
pub(crate) fn clear_tile_tunnel_bridge(
    s: &TunnelBridgeServices,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    let x = Ctx::new(s);
    x.clear_tile_tunnel_bridge(x.c(cost), x.c(ret), tile, flags);
}
/// `ChangeTileOwner_TunnelBridge`; `ret` receives the discarded command result.
pub(crate) fn change_tile_owner_tunnel_bridge(
    s: &TunnelBridgeServices,
    ret: *mut CommandCost,
    tile: TileIndex,
    old_owner: Owner,
    new_owner: Owner,
) {
    let x = Ctx::new(s);
    x.change_tile_owner_tunnel_bridge(x.c(ret), tile, old_owner, new_owner);
}
/// `TerraformTile_TunnelBridge` into `cost`; `res` is its scratch result.
pub(crate) fn terraform_tile_tunnel_bridge(
    s: &TunnelBridgeServices,
    cost: *mut CommandCost,
    res: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    z_new: i32,
    tileh_new: Slope,
) {
    let x = Ctx::new(s);
    x.terraform_tile_tunnel_bridge(x.c(cost), x.c(res), tile, flags, z_new, tileh_new);
}

// The exports below are the native facades' shims: each takes the command's parameters as
// base integers and builds the command's argument struct, with the original's local results
// on this stack frame. Every entry shares the module's contract.

/// `_build_tunnel_endtile`, for the GUI.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_tunnel_endtile() -> u32 {
    BUILD_TUNNEL_ENDTILE.load(Ordering::Relaxed)
}

/// `CheckBridgeAvailability`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_bridge_available(
    s: &TunnelBridgeServices,
    cost: *mut CommandCost,
    bridge_type: u32,
    bridge_len: u32,
    flags: u16,
) {
    let x = Ctx::new(s);
    x.check_bridge_availability(
        x.c(cost),
        bridge_type,
        bridge_len,
        DoCommandFlags::from_base(flags),
    );
}

/// `CmdBuildBridge`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_build_bridge(
    s: &TunnelBridgeServices,
    cost: *mut CommandCost,
    flags: u16,
    tile_end: u32,
    tile_start: u32,
    transport_type: u8,
    bridge_type: u32,
    road_rail_type: u8,
) {
    let x = Ctx::new(s);
    let args = CmdBuildBridge {
        tile_end: TileIndex::from_base(tile_end),
        tile_start: TileIndex::from_base(tile_start),
        transport_type: TransportType::from_underlying(transport_type),
        bridge_type,
        road_rail_type,
    };
    x.with_cost(|ret| {
        x.with_cost(|terraform_cost_north| {
            x.with_cost(|terraform_cost_south| {
                x.cmd_build_bridge(
                    x.c(cost),
                    ret,
                    terraform_cost_north,
                    terraform_cost_south,
                    DoCommandFlags::from_base(flags),
                    args,
                );
            });
        });
    });
}

/// `CmdBuildTunnel`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_build_tunnel(
    s: &TunnelBridgeServices,
    cost: *mut CommandCost,
    flags: u16,
    start_tile: u32,
    transport_type: u8,
    road_rail_type: u8,
) {
    let x = Ctx::new(s);
    let args = CmdBuildTunnel {
        start_tile: TileIndex::from_base(start_tile),
        transport_type: TransportType::from_underlying(transport_type),
        road_rail_type,
    };
    x.with_cost(|ret| x.cmd_build_tunnel(x.c(cost), ret, DoCommandFlags::from_base(flags), args));
}

/// `ClearTile_TunnelBridge`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_tunnelbridge_clear(
    s: &TunnelBridgeServices,
    cost: *mut CommandCost,
    tile: u32,
    flags: u16,
) {
    let x = Ctx::new(s);
    x.with_cost(|ret| {
        x.clear_tile_tunnel_bridge(
            x.c(cost),
            ret,
            TileIndex::from_base(tile),
            DoCommandFlags::from_base(flags),
        );
    });
}

/// `TerraformTile_TunnelBridge`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_tunnelbridge_terraform(
    s: &TunnelBridgeServices,
    cost: *mut CommandCost,
    tile: u32,
    flags: u16,
    z_new: i32,
    tileh_new: u8,
) {
    let x = Ctx::new(s);
    x.with_cost(|res| {
        x.terraform_tile_tunnel_bridge(
            x.c(cost),
            res,
            TileIndex::from_base(tile),
            DoCommandFlags::from_base(flags),
            z_new,
            Slope::from_underlying(tileh_new),
        );
    });
}

/// `CheckBuildAbove_TunnelBridge`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_tunnelbridge_build_above(
    s: &TunnelBridgeServices,
    cost: *mut CommandCost,
    tile: u32,
    flags: u16,
    axis: u8,
    height: i32,
) {
    let x = Ctx::new(s);
    x.check_build_above_tunnel_bridge(
        x.c(cost),
        TileIndex::from_base(tile),
        DoCommandFlags::from_base(flags),
        Axis::from_underlying(axis),
        height,
    );
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDBridgeAvailability" ["probe"] => Availability { avail_year, min_length, max_length, };
    "OpenTTDTunnelBridgeServices" ["probe"] => TunnelBridgeServices {
        company,
        objects,
        rail,
        road,
        water,
        availability,
        make_aqueduct,
        make_rail_bridge,
        make_rail_tunnel,
        make_road_bridge,
        make_road_tunnel,
        price,
        set_middle,
        speed,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tunnel_output_is_shared_with_the_gui_thread() {
        let before = BUILD_TUNNEL_ENDTILE.swap(0x1234_5678, Ordering::Relaxed);
        let value = std::thread::spawn(|| {
            assert_eq!(openttd_rust_tunnel_endtile(), 0x1234_5678);
            BUILD_TUNNEL_ENDTILE.store(0x8765_4321, Ordering::Relaxed);
        });
        value.join().expect("GUI reader thread");
        assert_eq!(openttd_rust_tunnel_endtile(), 0x8765_4321);
        BUILD_TUNNEL_ENDTILE.store(before, Ordering::Relaxed);
    }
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
        // CmdBuildBridge(flags, TileIndex tile_end, TileIndex tile_start, TransportType transport_type, BridgeType bridge_type, uint8_t road_rail_type), BridgeType being uint
        assert_eq!(
            packed(&CmdBuildBridge {
                tile_end: TileIndex::from_base(0x1413_1211),
                tile_start: TileIndex::from_base(0x1817_1615),
                transport_type: crate::transport_type::TransportType::from_underlying(0x19),
                bridge_type: 0x1D1C_1B1A,
                road_rail_type: 0x1E,
            }),
            [
                0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E
            ]
        );
        // CmdBuildTunnel(flags, TileIndex start_tile, TransportType transport_type, uint8_t road_rail_type)
        assert_eq!(
            packed(&CmdBuildTunnel {
                start_tile: TileIndex::from_base(0x2221_201F),
                transport_type: crate::transport_type::TransportType::from_underlying(0x23),
                road_rail_type: 0x24,
            }),
            [0x1F, 0x20, 0x21, 0x22, 0x23, 0x24]
        );
    }
}
