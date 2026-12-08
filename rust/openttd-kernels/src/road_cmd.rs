/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Road command policy. Map and pool storage stay native; calls keep only copied identities,
//! and costs are stack-owned opaque native objects.
#![allow(
    unsafe_code,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::if_not_else,
    clippy::fn_params_excessive_bools
)]
use crate::command_type::DoCommandFlag;
use crate::company_base::CompanyInfrastructure;
use crate::company_type::CompanyID;
use crate::company_type::{
    INVALID_OWNER, MAX_COMPANIES, OWNER_DEITY, OWNER_NONE, OWNER_TOWN, OWNER_WATER,
};
use crate::direction_type::DiagDirection;
use crate::economy_type::LEVELCROSSING_TRACKBIT_FACTOR;
use crate::rail_cmd::{CrossingRoad, RailCommandServices};
use crate::services::{
    CommandCost, CommandCostServices, CommandServices, Foundation, Map, RailMapServices, Services,
    Slope, TownHandle,
};
use crate::slope_func::{
    get_slope_max_z_raw, is_slope_with_one_corner_raised_raw, is_steep_slope_raw,
};
use crate::slope_type::VALID_LEVEL_CROSSING_SLOPES;
use crate::strings_type::INVALID_STRING_ID;
use crate::tile_type::TileIndex;
use crate::tile_type::{MP_RAILWAY, MP_ROAD, MP_STATION, MP_TUNNELBRIDGE};
use crate::tunnelbridge::TUNNELBRIDGE_TRACKBIT_FACTOR;
use crate::witness as w;
/// Opaque caller-owned native affected-road-vehicle list.
#[repr(C)]
pub struct ConvertFrame {
    _private: [u8; 0],
}
/// Caller-owned native stack results and lazy conversion cursor. Never dereferenced.
#[repr(C)]
pub struct CommandScratch {
    _private: [u8; 0],
}
/// Caller-owned native slot that holds a context only once a road vehicle builds.
#[repr(C)]
pub struct CommandSlot {
    _private: [u8; 0],
}
/// Borrowed native stack context supplied by the outer command/controller frame.
#[repr(C)]
pub struct CommandContext {
    pub services: *const RoadCommandServices,
    pub scratch: *mut CommandScratch,
    pub cost: *mut CommandCost,
    pub ret: *mut CommandCost,
}
impl CommandContext {
    /// # Safety
    /// All context pointers denote live exclusive caller-owned stack storage.
    pub(crate) unsafe fn build(&self, flags: u16, tile: u32, bits: u8, rt: u8, town: u16) -> bool {
        // SAFETY: immutable native table and exclusive stack slots outlive the call.
        let s = unsafe { &*self.services };
        unsafe {
            (s.do_build)(
                self.services,
                self.scratch,
                self.cost,
                self.ret,
                flags,
                tile,
                bits,
                rt,
                0,
                town,
            );
            self.succeeded()
        }
    }
    /// `Command<CMD_BUILD_ROAD>::Do` through the Rust owner, into this context's native
    /// stack results.
    ///
    /// # Safety
    /// All context pointers denote live exclusive caller-owned stack storage.
    pub(crate) unsafe fn do_build(
        &self,
        flags: crate::command_type::DoCommandFlags,
        tile: TileIndex,
        rb: crate::road_type::RoadBits,
        rt: crate::road_type::RoadType,
        drd: crate::road_type::DisallowedRoadDirections,
        town_id: crate::town_type::TownID,
    ) {
        // SAFETY: immutable native tables and exclusive stack slots outlive the call.
        let c = unsafe { Ctx::new(self.services) };
        c.do_build(
            self.scratch,
            c.c(self.cost),
            c.c(self.ret),
            flags.0,
            tile.0,
            rb.0,
            rt.0,
            drd.0,
            town_id.0,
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
/// Only the native stack objects needed by a nested conversion.
#[repr(C)]
pub struct ConversionScratch {
    pub frame: *mut ConvertFrame,
    pub error: *mut CommandCost,
    pub ret: *mut CommandCost,
}
/// Only the three original predicates reached by the nearest-town map scan.
#[repr(C)]
pub struct NearestTownTile {
    pub road: bool,
    pub depot: bool,
    pub town_owned: bool,
}
/// Fields read together only in the deity town-boundary branch.
#[repr(C)]
pub struct TownEdge {
    pub tile: u32,
    pub radius: u32,
}
/// Fields needed to advance the original ascending effect iterator.
#[repr(C)]
pub struct WorksEffect {
    pub id: u32,
    pub tile: u32,
}
/// Native immutable table; pointer callbacks require live stack costs/frames.
#[repr(C)]
pub struct RoadCommandServices {
    pub physics: &'static crate::ground_vehicle::Services,
    /// Native `rail_commands` service.
    /// Direct Rust owner entry; production binds `openttd_rust_road_do_build`.
    pub do_build: unsafe extern "C" fn(
        *const RoadCommandServices,
        *mut CommandScratch,
        *mut CommandCost,
        *mut CommandCost,
        u16,
        u32,
        u8,
        u8,
        u8,
        u16,
    ),
    pub rail_commands: *const RailCommandServices,
    /// Native `town` service.
    pub town: *const crate::town::Leaves,
    /// Native `authority` service.
    pub authority: *const crate::town::AuthorityServices,
    /// Native `town_valid` service.
    pub nearest_tile: extern "C" fn(u32) -> NearestTownTile,
    pub town_valid: extern "C" fn(u16) -> bool,
    /// Native `town_edge` service.
    pub town_edge: extern "C" fn(*const TownHandle) -> TownEdge,
    /// Native `set_town` service.
    pub set_town: extern "C" fn(u32, u16),
    /// Native `extra_dynamite` service.
    pub extra_dynamite: extern "C" fn() -> bool,
    /// Native `depot_slope` service.
    pub depot_slope: extern "C" fn(u8, u8) -> bool,
    /// Native `make_depot` service.
    pub make_depot: extern "C" fn(u32, u8, u16, u8, u8),
    /// Native `depot_exit` service.
    pub depot_exit: extern "C" fn(u32, u8),
    /// Next effect in native pool order; `u32::MAX` denotes end.
    pub next_effect: extern "C" fn(u32) -> WorksEffect,
    /// Delete the source-valid effect shell and its owner.
    pub delete_effect: extern "C" fn(u32),
    /// One extra native result for nested build or low-money remove test.
    pub scratch_cost: unsafe extern "C" fn(*mut CommandScratch) -> *mut CommandCost,
    /// Lazily construct the nested conversion stack objects, resetting prior use.
    pub conversion_scratch: unsafe extern "C" fn(*mut CommandScratch) -> ConversionScratch,
    /// Native insertion into the command-local affected vehicle container.
    pub include_vehicle: unsafe extern "C" fn(*mut ConvertFrame, crate::vehicle::VehicleRef),
    /// Native `cargo_changed` service.
    pub affected_count: unsafe extern "C" fn(*mut ConvertFrame) -> usize,
    pub affected_at: unsafe extern "C" fn(*mut ConvertFrame, usize) -> crate::vehicle::VehicleRef,
}
use crate::road_type::INVALID_ROADTYPE as INVALID;
use crate::road_type::RoadTramType;
use crate::services::Cost;
const INVALID_TOWN: u16 = u16::MAX;
const RATING_ROAD_DOWN_STEP_EDGE: i32 = -18;
const RATING_ROAD_DOWN_STEP_INNER: i32 = -50;
const RATING_ROAD_MINIMUM: i32 = -100;
const ROAD_DEPOT_TRACKBIT_FACTOR: u32 = 2;
use crate::economy_type::ROAD_STOP_TRACKBIT_FACTOR;
use crate::table::strings::{
    STR_ERROR_ALREADY_BUILT, STR_ERROR_BUILDING_MUST_BE_DEMOLISHED,
    STR_ERROR_CROSSING_DISALLOWED_RAIL, STR_ERROR_CROSSING_DISALLOWED_ROAD,
    STR_ERROR_FLAT_LAND_REQUIRED, STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION,
    STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS, STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST,
    STR_ERROR_MUST_REMOVE_ROAD_FIRST, STR_ERROR_NO_SUITABLE_ROAD, STR_ERROR_NO_SUITABLE_TRAMWAY,
    STR_ERROR_ONEWAY_ROADS_CAN_T_HAVE_JUNCTION, STR_ERROR_OWNED_BY,
    STR_ERROR_ROAD_WORKS_IN_PROGRESS, STR_ERROR_THERE_IS_NO_ROAD, STR_ERROR_THERE_IS_NO_TRAMWAY,
};
pub(crate) const INVALID_SLOPES: [[u8; 15]; 2] = [
    [0, 12, 9, 8, 3, 0, 1, 0, 6, 4, 0, 0, 2, 0, 0],
    [0, 0, 0, 5, 0, 15, 10, 15, 0, 10, 15, 15, 5, 15, 15],
];
fn mirror(bits: u8) -> u8 {
    ((bits << 2) | (bits >> 2)) & 15
}
fn straight(bits: u8) -> bool {
    bits == 10 || bits == 5
}
fn axis_bits(axis: u8) -> u8 {
    if axis == 0 { 10 } else { 5 }
}
fn dir_bit(dir: u8) -> u8 {
    8 >> dir
}
fn simple_slope(slope: u8) -> u8 {
    if !is_steep_slope_raw(slope) {
        return slope;
    }
    // Steep W/S/E/N have every corner except the opposite corner raised.
    match slope & 15 {
        11 => 1,
        7 => 2,
        14 => 4,
        13 => 8,
        _ => unreachable!(),
    }
}
fn price(index: usize) -> i64 {
    crate::company::price_raw(index)
}
/// Original `CanConvertUnownedRoadType` permission helper.
fn can_convert_unowned_road_type(owner: u8, rtt: u8) -> bool {
    owner == OWNER_NONE || (owner == OWNER_TOWN && rtt == 0)
}
struct Ctx<'a> {
    s: &'a RoadCommandServices,
    r: &'a RailCommandServices,
    shared: &'a Services,
    rail: &'a RailMapServices,
    ground: &'a crate::ground::RailServices,
    costs: &'a CommandCostServices,
    commands: &'a CommandServices,
    town: &'a crate::town::Leaves,
    authority: &'a crate::town::AuthorityServices,
    map: Map,
}
impl<'a> Ctx<'a> {
    /// # Safety
    /// Native immutable process-lifetime tables and nested tables are valid.
    unsafe fn new(s: *const RoadCommandServices) -> Self {
        w::hit(w::ROAD_COMMANDS_ENTRIES);
        // SAFETY: caller supplies immutable process-lifetime tables.
        let s = unsafe { &*s };
        let r = unsafe { &*s.rail_commands };
        let shared = unsafe { &*r.shared };
        let rail = unsafe { &*r.rail };
        Self {
            s,
            r,
            shared,
            rail,
            ground: unsafe { &*rail.ground },
            costs: unsafe { &*r.cost },
            commands: unsafe { &*r.command },
            town: unsafe { &*s.town },
            authority: unsafe { &*s.authority },
            map: shared.map(),
        }
    }
    fn command(&self, cost: Cost<'_>, flags: u16, tile: u32, body: impl FnMut(u16) -> i64) -> i64 {
        crate::command::nested(self.commands, self.shared, cost, tile, flags, body)
    }

    fn owned_by_town(&self, error: Cost<'_>, tile: u32) {
        // SAFETY: The context's canonical command table owns the company service.
        let company = unsafe { &*(self.commands.company)() };
        error.make_error(STR_ERROR_OWNED_BY.0);
        if (company.shared.local_company)() == (company.finance.current_company)() {
            (error.1.encode_owned_by)(error.0, crate::company_type::Owner::TOWN, TileIndex(tile));
        }
    }

    fn do_build(
        &self,
        nested: *mut CommandScratch,
        cost: Cost<'_>,
        ret: Cost<'_>,
        flags: u16,
        tile: u32,
        bits: u8,
        rt: u8,
        drd: u8,
        town: u16,
    ) {
        self.command(cost, flags, tile, |f| {
            self.build(nested, cost, ret, f, tile, bits, rt, drd, town);
            0
        });
    }
    fn do_convert(
        &self,
        nested: *mut CommandScratch,
        cost: Cost<'_>,
        flags: u16,
        end: u32,
        start: u32,
        rt: u8,
        diagonal: bool,
    ) {
        self.command(cost, flags, end, |f| {
            // SAFETY: native caller owns the stack frame. Reset for each actual
            // proc call, just as the native test and execute have separate locals.
            let scratch = unsafe { (self.s.conversion_scratch)(nested) };
            self.convert(
                scratch.frame,
                cost,
                self.c(scratch.error),
                self.c(scratch.ret),
                f,
                end,
                start,
                rt,
                diagonal,
            );
            0
        });
    }
    fn c(&self, p: *mut CommandCost) -> Cost<'a> {
        Cost(p, self.costs)
    }
    fn size(&self) -> u32 {
        self.map
            .size_x()
            .wrapping_mul((self.shared.map_max_y)().wrapping_add(1))
    }
    fn tile_type(&self, tile: u32) -> u8 {
        (self.shared.tile_type)(tile)
    }
    fn kind(&self, tile: u32) -> u8 {
        crate::map_func::World::new(self.shared).get_road_tile_type_raw(tile)
    }
    fn rt(&self, tile: u32, rtt: u8) -> u8 {
        if rtt == 0 {
            (self.shared.road_type)(tile)
        } else {
            (self.shared.tram_type)(tile).0
        }
    }
    fn owner(&self, tile: u32, rtt: u8) -> u8 {
        if rtt == 0 {
            crate::map_func::World::new(self.shared).get_road_owner_raw(tile, false)
        } else {
            crate::map_func::World::new(self.shared).get_road_owner_raw(tile, true)
        }
    }
    fn bits(&self, tile: u32, rtt: u8) -> u8 {
        crate::map_func::World::new(self.shared).get_road_bits_raw(tile, rtt != 0)
    }
    fn any_bits(&self, tile: u32, rtt: u8) -> u8 {
        (self.shared.road_bits)(tile, rtt, false)
    }
    fn may_have(&self, tile: u32) -> bool {
        let present = (self.shared.may_have_road)(tile);
        if !present {
            w::hit(w::ROAD_COMMANDS_NON_ROAD);
        }
        present
    }
    fn no_road(c: Cost<'_>, rtt: RoadTramType) {
        c.error(if rtt == RoadTramType::RTT_TRAM {
            STR_ERROR_THERE_IS_NO_TRAMWAY.0
        } else {
            STR_ERROR_THERE_IS_NO_ROAD.0
        });
    }
    fn clear(&self, c: Cost<'_>, flags: u16, tile: u32) {
        crate::landscape_cmd::clear_command_raw(self.commands, c.0, tile, flags);
    }
    unsafe fn collect_vehicles(&self, frame: *mut ConvertFrame, tile: u32) {
        crate::vehicle_func::vehicles_on_tile_raw(self.map, tile, |v| {
            if v.vehicle_type_raw() == crate::vehicle::VehicleType::ROAD.0 {
                unsafe {
                    (self.s.include_vehicle)(frame, v.first());
                }
            }
        });
    }
    fn infrastructure(&self, rt: u8, owner: u8, count: i32) {
        // SAFETY: canonical immutable table; this entry holds no world borrow.
        unsafe {
            update_company_road_infrastructure(self.s, rt, owner, count);
        }
    }

    fn update_town(&self, tile: u32) {
        let town = crate::town::spatial::calc_closest(self.shared, tile, u32::MAX);
        let id = if town.is_null() {
            INVALID_TOWN
        } else {
            (self.authority.town_index)(town)
        };
        (self.s.set_town)(tile, id);
    }
    fn rating(&self, c: Cost<'_>, town: *const TownHandle, flags: u16, kind: u8) {
        // SAFETY: live native town identity (or null), immutable tables and stack cost.
        unsafe {
            crate::town::check_for_town_rating(
                &*self.s.authority,
                &*self.r.shared,
                &*self.r.cost,
                c.0,
                crate::command_type::DoCommandFlags(flags),
                town,
                crate::town::TownRatingCheckType(kind),
            );
        }
    }
    fn allow_remove(
        &self,
        c: Cost<'_>,
        tile: u32,
        remove: u8,
        owner: u8,
        rtt: u8,
        flags: u16,
        town_check: bool,
    ) {
        c.zero();
        if (self.town.environment.editor)() || remove == 0 {
            return;
        }
        let company = (self.shared.current_company)();
        if company == OWNER_WATER || (rtt == 0 && !(self.shared.company_valid)(company)) {
            return;
        }
        if owner != OWNER_TOWN {
            if owner != OWNER_NONE {
                c.ownership(self.commands, owner, 0);
            }
            return;
        }
        if !town_check || (self.authority.bulldozer)() {
            return;
        }
        let town = crate::town::spatial::closest(self.shared, tile, u32::MAX);
        if town.is_null() {
            return;
        }
        w::hit(w::ROAD_COMMANDS_TOWN_REMOVE);
        self.rating(c, town, flags, 0);
        if !c.ok() {
            return;
        }
        let present = self.any_bits(tile, rtt);
        let mut neighbours = 0;
        for dir in 0..4 {
            if present & dir_bit(dir) != 0
                && self.any_bits(
                    self.map
                        .tile_add_by_diag_dir(
                            TileIndex(tile),
                            DiagDirection(dir),
                            crate::map_func::native_check,
                        )
                        .0,
                    rtt,
                ) & dir_bit(dir ^ 2)
                    != 0
            {
                neighbours |= dir_bit(dir);
            }
        }
        let mut decrease = RATING_ROAD_DOWN_STEP_EDGE;
        if neighbours & neighbours.wrapping_sub(1) != 0 && neighbours & remove != 0 {
            if !(self.s.extra_dynamite)() {
                (self.costs.error_param)(
                    c.0,
                    STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS.0,
                    u64::from((self.authority.town_index)(town)),
                );
                return;
            }
            decrease = RATING_ROAD_DOWN_STEP_INNER;
        }
        // SAFETY: owner access resolves here and ends before the reentrant dirty-window service.
        unsafe {
            crate::town::change_town_rating(
                &*self.s.town,
                &*self.r.shared,
                crate::town::RatedTown {
                    state: (self.shared.town_owner)(town),
                    id: crate::town_type::TownId((self.authority.town_index)(town)),
                    shell: town,
                },
                crate::town::RatingChange {
                    company: CompanyID(company),
                    add: decrease,
                    maximum: RATING_ROAD_MINIMUM,
                    flags: crate::command_type::DoCommandFlags(flags),
                    bulldozer: (self.authority.bulldozer)(),
                },
            );
        }
    }
    fn remove(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        tile: u32,
        flags: u16,
        mut pieces: u8,
        rtt: u8,
        town_check: bool,
    ) {
        debug_assert!(pieces != 0);
        w::hit(w::ROAD_COMMANDS_REMOVE);
        let rt = if self.may_have(tile) {
            self.rt(tile, rtt)
        } else {
            INVALID
        };
        if rt == INVALID {
            Self::no_road(cost, RoadTramType(rtt != 0));
            return;
        }
        match self.tile_type(tile) {
            MP_ROAD => cost.no_vehicle(self.commands, tile),
            MP_STATION => {
                if !crate::map_func::World::new(self.shared).drive_through_stop_tile(tile) {
                    cost.error(INVALID_STRING_ID);
                    return;
                }
                cost.no_vehicle(self.commands, tile);
            }
            MP_TUNNELBRIDGE => {
                if crate::map_func::World::new(self.shared).tunnel_bridge_transport(tile) != 1 {
                    cost.error(INVALID_STRING_ID);
                    return;
                }
                cost.wormhole_free(
                    self.commands,
                    tile,
                    (self.rail.other_tunnel_bridge_end)(tile),
                );
            }
            _ => {
                cost.error(INVALID_STRING_ID);
                return;
            }
        }
        if !cost.ok() {
            return;
        }
        self.allow_remove(
            cost,
            tile,
            pieces,
            self.owner(tile, rtt),
            rtt,
            flags,
            town_check,
        );
        if !cost.ok() {
            return;
        }
        if self.tile_type(tile) != MP_ROAD {
            if self.rt(tile, rtt ^ 1) == INVALID {
                self.clear(cost, flags, tile);
                return;
            }
            cost.set(0);
            if self.tile_type(tile) == MP_TUNNELBRIDGE {
                w::hit(w::ROAD_COMMANDS_REMOVE_WORMHOLE);
                if axis_bits((self.shared.tunnel_bridge_direction)(tile) & 1) & pieces == 0 {
                    Self::no_road(cost, RoadTramType(rtt != 0));
                    return;
                }
                let end = (self.rail.other_tunnel_bridge_end)(tile);
                let len = self.length(tile, end).wrapping_add(2);
                cost.add_money(
                    crate::road::road_clear_cost(self.shared, crate::road_type::RoadType(rt))
                        .saturating_mul(i64::from(len.wrapping_mul(2))),
                );
                if flags & DoCommandFlag::EXECUTE != 0 {
                    self.infrastructure(
                        rt,
                        self.owner(tile, rtt),
                        len.wrapping_mul(2)
                            .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR)
                            .wrapping_neg() as i32,
                    );
                    (self.shared.set_road_type)(end, rtt, INVALID);
                    (self.shared.set_road_type)(tile, rtt, INVALID);
                    let other_owner = self.owner(tile, rtt ^ 1);
                    let owner = (self.shared.tile_owner)(tile);
                    if owner != other_owner && owner != OWNER_TOWN {
                        (self.shared.set_tile_owner)(tile, other_owner);
                        (self.shared.set_tile_owner)(end, other_owner);
                    }
                    self.dirty_wormhole(tile, end);
                }
            } else {
                w::hit(w::ROAD_COMMANDS_REMOVE_STOP);
                cost.add_money(
                    crate::road::road_clear_cost(self.shared, crate::road_type::RoadType(rt))
                        .saturating_mul(2),
                );
                if flags & DoCommandFlag::EXECUTE != 0 {
                    self.infrastructure(rt, self.owner(tile, rtt), -2);
                    (self.shared.set_road_type)(tile, rtt, INVALID);
                    (self.shared.mark_dirty)(tile);
                }
            }
            return;
        }
        match self.kind(tile) {
            0 => {
                let slope = simple_slope(
                    crate::map_func::World::new(self.shared)
                        .tile_slope(TileIndex(tile))
                        .0,
                );
                let mut present = self.bits(tile, rtt);
                let other = self.bits(tile, rtt ^ 1);
                let foundation = crate::movement::road_foundation(slope, present, |ok| {
                    crate::movement::native_assert(self.shared, ok);
                });
                if crate::map_func::World::new(self.shared).has_road_works_raw(tile)
                    && (self.shared.current_company)() != OWNER_WATER
                {
                    cost.error(STR_ERROR_ROAD_WORKS_IN_PROGRESS.0);
                    return;
                }
                if (straight(other) && other & INVALID_SLOPES[0][usize::from(slope & 15)] != 0)
                    || (slope != 0 && !(self.shared.build_on_slopes)())
                {
                    pieces |= mirror(pieces);
                }
                pieces &= present;
                if pieces == 0 {
                    Self::no_road(cost, RoadTramType(rtt != 0));
                    return;
                }
                present ^= pieces;
                if slope != 0
                    && present != 0
                    && present & INVALID_SLOPES[0][usize::from(slope & 15)] == present
                {
                    cost.error(INVALID_STRING_ID);
                    return;
                }
                if flags & DoCommandFlag::EXECUTE != 0 {
                    if crate::map_func::World::new(self.shared).has_road_works_raw(tile) {
                        debug_assert_eq!((self.shared.current_company)(), OWNER_WATER);
                        w::hit(w::ROAD_COMMANDS_FLOOD_WORKS);
                        let mut from = 0;
                        loop {
                            let effect = (self.s.next_effect)(from);
                            if effect.id == u32::MAX {
                                break;
                            }
                            from = effect.id.wrapping_add(1);
                            if effect.tile == tile {
                                (self.s.delete_effect)(effect.id);
                            }
                        }
                    }
                    self.infrastructure(rt, self.owner(tile, rtt), -(pieces.count_ones() as i32));
                    if present == 0 {
                        if self.rt(tile, rtt ^ 1) == INVALID {
                            crate::ground::do_clear_square_raw(tile, self.shared);
                        } else {
                            if rtt == 0 && self.owner(tile, rtt) == OWNER_TOWN {
                                self.update_town(tile);
                            }
                            if rtt == 0 {
                                (self.shared.set_road_directions)(tile, 0);
                            }
                            (self.shared.set_road_bits)(tile, 0, rtt);
                            (self.shared.set_road_type)(tile, rtt, INVALID);
                            (self.shared.mark_dirty)(tile);
                        }
                    } else {
                        if rtt == 0 {
                            (self.shared.set_road_directions)(tile, 0);
                        }
                        (self.shared.set_road_bits)(tile, present, rtt);
                        (self.shared.mark_dirty)(tile);
                    }
                }
                cost.set(
                    crate::road::road_clear_cost(self.shared, crate::road_type::RoadType(rt))
                        .saturating_mul(i64::from(pieces.count_ones())),
                );
                if foundation == 0
                    && crate::movement::road_foundation(slope, present, |ok| {
                        crate::movement::native_assert(self.shared, ok);
                    }) != 0
                {
                    cost.add_money(price(57));
                }
            }
            1 => {
                w::hit(w::ROAD_COMMANDS_REMOVE_CROSSING);
                if pieces & ((self.shared.crossing_road_bits)(tile).0 ^ 15) != 0 {
                    cost.error(INVALID_STRING_ID);
                    return;
                }
                if flags & DoCommandFlag::EXECUTE != 0 {
                    (self.r.crossing_removed)(
                        tile,
                        crate::services::Axis(
                            crate::map_func::World::new(self.shared)
                                .get_crossing_road_axis_raw(tile),
                        )
                        .0,
                    );
                    /* A full diagonal road tile has two road bits. */
                    self.infrastructure(rt, self.owner(tile, rtt), -2);
                    let track = crate::map_func::World::new(self.shared)
                        .get_crossing_rail_track(TileIndex(tile))
                        .0;
                    if self.rt(tile, rtt ^ 1) == INVALID {
                        let tracks = crate::services::TrackBits(
                            crate::map_func::World::new(self.shared)
                                .get_crossing_rail_bits_raw(tile),
                        )
                        .0;
                        let reserved = (self.shared.crossing_reserved)(tile);
                        (self.rail.make_rail_normal)(
                            tile,
                            (self.shared.tile_owner)(tile),
                            tracks,
                            crate::services::RailType(
                                crate::map_func::World::new(self.shared).get_rail_type_raw(tile),
                            )
                            .0,
                        );
                        if reserved {
                            (self.rail.set_track_reservation)(tile, tracks);
                        }
                        /* Update rail count for level crossings. The plain track should still be accounted
                         * for, so only subtract the difference to the level crossing cost. */
                        let owner = (self.shared.tile_owner)(tile);
                        if (self.shared.company_valid)(owner) {
                            unsafe {
                                CompanyInfrastructure::add_rail(
                                    CompanyInfrastructure::get(self.shared, CompanyID(owner)),
                                    crate::rail_type::RailType(
                                        crate::services::RailType(
                                            crate::map_func::World::new(self.shared)
                                                .get_rail_type_raw(tile),
                                        )
                                        .0,
                                    ),
                                    (LEVELCROSSING_TRACKBIT_FACTOR - 1).wrapping_neg(),
                                );
                            };
                            (self.commands.infrastructure_dirty)(owner);
                        }
                    } else {
                        (self.shared.set_road_type)(tile, rtt, INVALID);
                    }
                    (self.shared.mark_dirty)(tile);
                    (self.r.layout_changed)(tile, track);
                }
                cost.set(
                    crate::road::road_clear_cost(self.shared, crate::road_type::RoadType(rt))
                        .saturating_mul(2),
                );
            }
            _ => cost.error(INVALID_STRING_ID),
        }
        // ret is a separate native slot reserved by callers for nested command paths.
        let _ = ret;
    }
    fn slope(&self, cost: Cost<'_>, mut slope: u8, pieces: &mut u8, existing: u8, other: u8) {
        *pieces &= !existing;
        if *pieces == 0 {
            cost.error(INVALID_STRING_ID);
            return;
        }
        cost.zero();
        if slope == 0 {
            return;
        }
        w::hit(w::ROAD_COMMANDS_SLOPE);
        slope = simple_slope(slope);
        let mut type_bits = existing | *pieces;
        if (self.shared.build_on_slopes)()
            && INVALID_SLOPES[0][usize::from(slope)] & (other | type_bits) == 0
        {
            if other | existing == 0 {
                cost.set(price(57));
            }
            return;
        }
        *pieces |= mirror(*pieces);
        type_bits = existing | *pieces;
        if straight(type_bits)
            && (other == type_bits || other == 0)
            && INVALID_SLOPES[1][usize::from(slope)] & (other | type_bits) == 0
        {
            if is_slope_with_one_corner_raised_raw(slope) {
                if (self.shared.build_on_slopes)() {
                    if other | existing == 0 {
                        cost.set(price(57));
                    }
                    return;
                }
            } else {
                if existing.is_power_of_two()
                    && crate::movement::road_foundation(slope, existing, |ok| {
                        crate::movement::native_assert(self.shared, ok);
                    }) == 0
                {
                    cost.set(price(57));
                }
                return;
            }
        }
        cost.error(INVALID_STRING_ID);
    }
    fn length(&self, tile: u32, end: u32) -> u32 {
        let a = (self.map.tile_x(TileIndex(tile)) + self.map.tile_y(TileIndex(tile))) as i32;
        let b = (self.map.tile_x(TileIndex(end)) + self.map.tile_y(TileIndex(end))) as i32;
        a.abs_diff(b).wrapping_sub(1)
    }
    fn dirty_wormhole(&self, tile: u32, end: u32) {
        if (self.shared.is_bridge)(tile) {
            (self.shared.mark_bridge_dirty)(tile);
        } else {
            (self.shared.mark_dirty)(tile);
            (self.shared.mark_dirty)(end);
        }
    }
    fn build(
        &self,
        nested: *mut CommandScratch,
        cost: Cost<'_>,
        ret: Cost<'_>,
        flags: u16,
        tile: u32,
        mut pieces: u8,
        mut rt: u8,
        toggle: u8,
        mut town_id: u16,
    ) {
        w::hit(w::ROAD_COMMANDS_BUILD);
        let mut company = (self.shared.current_company)();
        cost.set(0);
        let mut existing = 0;
        let mut other = 0;
        if ((self.shared.company_valid)(company) && town_id != INVALID_TOWN)
            || (company == OWNER_TOWN && !(self.s.town_valid)(town_id))
            || (company == OWNER_DEITY && town_id != INVALID_TOWN)
        {
            cost.error(INVALID_STRING_ID);
            return;
        }
        if company != OWNER_TOWN {
            let town = crate::town::spatial::calc_closest(self.shared, tile, u32::MAX);
            town_id = if town.is_null() {
                INVALID_TOWN
            } else {
                (self.authority.town_index)(town)
            };
            if company == OWNER_DEITY {
                company = OWNER_TOWN;
                if town.is_null() {
                    company = OWNER_NONE;
                } else {
                    let edge = (self.s.town_edge)(town);
                    if self
                        .map
                        .distance_square(TileIndex(tile), TileIndex(edge.tile))
                        > edge.radius
                    {
                        company = OWNER_NONE;
                    }
                }
            }
        }
        if pieces == 0
            || pieces & !15 != 0
            || toggle >= 4
            || !crate::road::val_param_road_type_raw(self.shared, rt)
        {
            cost.error(INVALID_STRING_ID);
            return;
        }
        let slope = crate::map_func::World::new(self.shared).tile_slope(TileIndex(tile));
        let rtt = u8::from(crate::road::get_road_tram_type_raw(rt).0);
        let mut clear = false;
        match self.tile_type(tile) {
            MP_ROAD => match self.kind(tile) {
                0 => {
                    if crate::map_func::World::new(self.shared).has_road_works_raw(tile) {
                        cost.error(STR_ERROR_ROAD_WORKS_IN_PROGRESS.0);
                        return;
                    }
                    other = self.bits(tile, rtt ^ 1);
                    if self.rt(tile, rtt) != INVALID {
                        existing = self.bits(tile, rtt);
                        if rtt == 0
                            && (crate::map_func::World::new(self.shared)
                                .get_disallowed_road_directions_raw(tile)
                                != 0
                                || toggle != 0)
                            && !straight(existing | pieces)
                        {
                            cost.error(STR_ERROR_ONEWAY_ROADS_CAN_T_HAVE_JUNCTION.0);
                            return;
                        }
                        if existing & pieces == pieces {
                            if toggle != 0 && rtt == 0 {
                                w::hit(w::ROAD_COMMANDS_ONEWAY);
                                let owner = self.owner(tile, rtt);
                                if owner != OWNER_NONE {
                                    ret.ownership(self.commands, owner, tile);
                                    if !ret.ok() {
                                        cost.take(ret);
                                        return;
                                    }
                                }
                                let old = crate::map_func::World::new(self.shared)
                                    .get_disallowed_road_directions_raw(tile);
                                let new = old ^ toggle;
                                if old.count_ones() <= new.count_ones() {
                                    ret.no_vehicle(self.commands, tile);
                                    if !ret.ok() {
                                        cost.take(ret);
                                        return;
                                    }
                                }
                                if flags & DoCommandFlag::EXECUTE != 0 && straight(existing) {
                                    (self.shared.set_road_directions)(tile, new);
                                    (self.shared.mark_dirty)(tile);
                                }
                                cost.zero();
                                return;
                            }
                            cost.error(STR_ERROR_ALREADY_BUILT.0);
                            return;
                        }
                        if rtt == 1 && existing.is_power_of_two() {
                            let owner = self.owner(tile, rtt);
                            if (self.shared.company_valid)(owner) {
                                ret.ownership(self.commands, owner, 0);
                                if !ret.ok() {
                                    cost.take(ret);
                                    return;
                                }
                            }
                        }
                    }
                }
                1 => {
                    if (self.r.road_no_crossing)(rt) {
                        cost.error(STR_ERROR_CROSSING_DISALLOWED_ROAD.0);
                        return;
                    }
                    other = (self.shared.crossing_road_bits)(tile).0;
                    if pieces & (other ^ 15) != 0 {
                        clear = true;
                    } else {
                        pieces = other;
                        if self.rt(tile, rtt) != INVALID {
                            cost.error(STR_ERROR_ALREADY_BUILT.0);
                            return;
                        }
                    }
                }
                2 => {
                    if self.any_bits(tile, rtt) & pieces == pieces {
                        cost.error(STR_ERROR_ALREADY_BUILT.0);
                        return;
                    }
                    clear = true;
                }
                _ => unreachable!(),
            },
            MP_RAILWAY => {
                if is_steep_slope_raw(slope.0)
                    || !crate::bitmath_func::has_bit(VALID_LEVEL_CROSSING_SLOPES, slope.0)
                {
                    cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION.0);
                    return;
                }
                if !(self.r.crossing_with_competitor)()
                    && company != OWNER_TOWN
                    && company != OWNER_DEITY
                {
                    ret.tile_ownership(self.commands, tile);
                    if !ret.ok() {
                        cost.take(ret);
                        return;
                    }
                }
                if crate::services::RailTileType(
                    crate::map_func::World::new(self.shared).get_rail_tile_type_raw(tile),
                )
                .0 != 0
                {
                    clear = true;
                } else {
                    if (self.r.road_no_crossing)(rt) {
                        cost.error(STR_ERROR_CROSSING_DISALLOWED_ROAD.0);
                        return;
                    }
                    if crate::rail::rail_no_level_crossings(
                        self.shared,
                        crate::services::RailType(
                            crate::map_func::World::new(self.shared).get_rail_type_raw(tile),
                        ),
                    ) {
                        cost.error(STR_ERROR_CROSSING_DISALLOWED_RAIL.0);
                        return;
                    }
                    let tracks = (self.ground.tracks)(tile).0;
                    let axis = match tracks {
                        1 if pieces & 0b1010 == 0 => 1,
                        2 if pieces & 5 == 0 => 0,
                        _ => {
                            clear = true;
                            0
                        }
                    };
                    if !clear {
                        ret.no_vehicle(self.commands, tile);
                        if !ret.ok() {
                            cost.take(ret);
                            return;
                        }
                        w::hit(w::ROAD_COMMANDS_BUILD_CROSSING);
                        if flags & DoCommandFlag::EXECUTE != 0 {
                            let track = axis ^ 1;
                            (self.r.layout_changed)(tile, track);
                            /* Update company infrastructure counts. A level crossing has two road bits. */
                            self.infrastructure(rt, company, 2);
                            /* Update rail count for level crossings. The plain track is already
                             * counted, so only add the difference to the level crossing cost. */
                            let owner = (self.shared.tile_owner)(tile);
                            if (self.shared.company_valid)(owner) {
                                unsafe {
                                    CompanyInfrastructure::add_rail(
                                        CompanyInfrastructure::get(self.shared, CompanyID(owner)),
                                        crate::rail_type::RailType(
                                            crate::services::RailType(
                                                crate::map_func::World::new(self.shared)
                                                    .get_rail_type_raw(tile),
                                            )
                                            .0,
                                        ),
                                        LEVELCROSSING_TRACKBIT_FACTOR - 1,
                                    );
                                };
                                (self.commands.infrastructure_dirty)(owner);
                            }
                            let reserved = crate::pbs::Pbs::acquire(self.shared)
                                .get_reserved_trackbits_raw(tile)
                                & (1 << track)
                                != 0;
                            (self.r.make_crossing)(
                                tile,
                                company,
                                company,
                                (self.shared.tile_owner)(tile),
                                axis,
                                crate::services::RailType(
                                    crate::map_func::World::new(self.shared)
                                        .get_rail_type_raw(tile),
                                )
                                .0,
                                if rtt == 0 { rt } else { INVALID },
                                if rtt == 1 { rt } else { INVALID },
                                town_id,
                            );
                            (self.shared.set_crossing_reserved)(tile, reserved);
                            (self.shared.update_level_crossing)(tile, false);
                            (self.r.mark_crossings)(
                                tile,
                                crate::services::Axis(
                                    crate::map_func::World::new(self.shared)
                                        .get_crossing_road_axis_raw(tile),
                                )
                                .0,
                            );
                            (self.shared.mark_dirty)(tile);
                        }
                        cost.set(
                            crate::road::road_build_cost(
                                self.shared,
                                crate::road_type::RoadType(rt),
                            )
                            .saturating_mul(2),
                        );
                        return;
                    }
                }
            }
            MP_STATION => {
                if self.any_bits(tile, rtt) & pieces == pieces {
                    cost.error(STR_ERROR_ALREADY_BUILT.0);
                    return;
                }
                if !crate::map_func::World::new(self.shared).drive_through_stop_tile(tile) {
                    clear = true;
                } else {
                    let bits = axis_bits(
                        crate::map_func::World::new(self.shared).drive_through_axis(tile),
                    );
                    if pieces & !bits != 0 {
                        clear = true;
                    } else {
                        pieces = bits;
                        if self.rt(tile, rtt) != INVALID {
                            cost.error(STR_ERROR_ALREADY_BUILT.0);
                            return;
                        }
                    }
                }
            }
            MP_TUNNELBRIDGE => {
                if crate::map_func::World::new(self.shared).tunnel_bridge_transport(tile) != 1
                    || mirror(dir_bit((self.shared.tunnel_bridge_direction)(tile))) != pieces
                {
                    clear = true;
                } else {
                    if self.rt(tile, rtt) != INVALID {
                        cost.error(STR_ERROR_ALREADY_BUILT.0);
                        return;
                    }
                    ret.wormhole_free(
                        self.commands,
                        tile,
                        (self.rail.other_tunnel_bridge_end)(tile),
                    );
                    if !ret.ok() {
                        cost.take(ret);
                        return;
                    }
                }
            }
            _ => clear = true,
        }
        if clear {
            w::hit(w::ROAD_COMMANDS_BUILD_CLEAR);
            self.clear(ret, flags, tile);
            if !ret.ok() {
                cost.take(ret);
                return;
            }
            cost.add_money(ret.money());
        }
        if other != pieces {
            self.slope(ret, slope.0, &mut pieces, existing, other);
            if !ret.ok() || (ret.money() != 0 && !(self.shared.build_on_slopes)()) {
                cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION.0);
                return;
            }
            cost.add_money(ret.money());
        }
        if !clear {
            if self.tile_type(tile) == MP_ROAD {
                pieces &= existing ^ 15;
                if crate::map_func::World::new(self.shared).is_normal_road_tile_raw(tile) {
                    let slope =
                        crate::map_func::World::new(self.shared).tile_slope(TileIndex(tile));
                    let new = crate::movement::road_foundation(slope.0, pieces | existing, |ok| {
                        crate::movement::native_assert(self.shared, ok);
                    });
                    let bits = self.bits(tile, rtt ^ 1);
                    if bits != 0
                        && crate::movement::road_foundation(slope.0, bits, |ok| {
                            crate::movement::native_assert(self.shared, ok);
                        }) != new
                    {
                        cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION.0);
                        return;
                    }
                }
            }
            ret.no_vehicle(self.commands, tile);
            if !ret.ok() {
                cost.take(ret);
                return;
            }
            if self.tile_type(tile) == MP_ROAD
                && crate::map_func::World::new(self.shared).is_normal_road_tile_raw(tile)
            {
                let old = self.rt(tile, rtt);
                if old != INVALID && old != rt {
                    if (self.shared.road_powered)(rt, old) {
                        rt = old;
                    } else if (self.shared.road_powered)(old, rt) {
                        self.do_convert(nested, ret, flags, tile, tile, rt, false);
                        if !ret.ok() {
                            cost.take(ret);
                            return;
                        }
                        cost.add_money(ret.money());
                    } else {
                        cost.error(INVALID_STRING_ID);
                        return;
                    }
                }
            }
        }
        let mut num = if !clear && self.tile_type(tile) == MP_TUNNELBRIDGE {
            self.length(tile, (self.rail.other_tunnel_bridge_end)(tile))
                .wrapping_add(2)
                .wrapping_mul(2)
        } else {
            pieces.count_ones()
        };
        cost.add_money(
            crate::road::road_build_cost(self.shared, crate::road_type::RoadType(rt))
                .saturating_mul(i64::from(num)),
        );
        if flags & DoCommandFlag::EXECUTE != 0 {
            match self.tile_type(tile) {
                MP_ROAD => {
                    let kind = self.kind(tile);
                    if existing == 0 || kind == 1 {
                        (self.shared.set_road_type)(tile, rtt, rt);
                        (self.shared.set_road_owner)(tile, rtt, company);
                        if rtt == 0 {
                            (self.s.set_town)(tile, town_id);
                        }
                    }
                    if kind != 1 {
                        (self.shared.set_road_bits)(tile, existing | pieces, rtt);
                    }
                }
                MP_TUNNELBRIDGE => {
                    w::hit(w::ROAD_COMMANDS_BUILD_WORMHOLE);
                    let end = (self.rail.other_tunnel_bridge_end)(tile);
                    (self.shared.set_road_type)(end, rtt, rt);
                    (self.shared.set_road_type)(tile, rtt, rt);
                    (self.shared.set_road_owner)(end, rtt, company);
                    (self.shared.set_road_owner)(tile, rtt, company);
                    if (self.shared.is_bridge)(tile) {
                        (self.shared.mark_bridge_dirty)(tile);
                    } else {
                        (self.shared.mark_dirty)(end);
                        (self.shared.mark_dirty)(tile);
                    }
                }
                MP_STATION => {
                    w::hit(w::ROAD_COMMANDS_BUILD_STOP);
                    debug_assert!(
                        crate::map_func::World::new(self.shared).drive_through_stop_tile(tile)
                    );
                    (self.shared.set_road_type)(tile, rtt, rt);
                    (self.shared.set_road_owner)(tile, rtt, company);
                }
                _ => (self.r.make_road)(
                    tile,
                    CrossingRoad {
                        bits: crate::road_type::RoadBits(pieces),
                        road_type: crate::road_type::RoadType(if rtt == 0 { rt } else { INVALID }),
                        tram_type: crate::road_type::RoadType(if rtt == 1 { rt } else { INVALID }),
                        town: town_id,
                        road_owner: company,
                        tram_owner: company,
                    },
                ),
            }
            if self.tile_type(tile) == MP_TUNNELBRIDGE {
                num = num.wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR);
            }
            self.infrastructure(rt, self.owner(tile, rtt), num as i32);
            if rtt == 0
                && self.tile_type(tile) == MP_ROAD
                && crate::map_func::World::new(self.shared).is_normal_road_tile_raw(tile)
            {
                existing |= pieces;
                (self.shared.set_road_directions)(
                    tile,
                    if straight(existing) {
                        crate::map_func::World::new(self.shared)
                            .get_disallowed_road_directions_raw(tile)
                            ^ toggle
                    } else {
                        0
                    },
                );
            }
            (self.shared.mark_dirty)(tile);
        }
    }
    fn connect(&self, tile: u32, rt: u8, dir: u8) -> bool {
        let tile = (TileIndex(tile)
            + self
                .map
                .tile_offs_by_diag_dir(DiagDirection(dir), crate::map_func::native_check))
        .0;
        if !(self.shared.tile_valid)(tile) || !self.may_have(tile) {
            return false;
        }
        let rtt = u8::from(crate::road::get_road_tram_type_raw(rt).0);
        let old = self.rt(tile, rtt);
        if old == INVALID
            || (!(self.shared.road_powered)(old, rt) && !(self.shared.road_powered)(rt, old))
        {
            return false;
        }
        (self.shared.road_bits)(tile, rtt, false) & dir_bit(dir ^ 2) != 0
    }
    fn valid_drag(&self, start: u32, end: u32, rt: u8, axis: u8) -> bool {
        start < self.size()
            && crate::road::val_param_road_type_raw(self.shared, rt)
            && axis < 2
            && (if axis == 0 {
                self.map.tile_y(TileIndex(start)) == self.map.tile_y(TileIndex(end))
            } else {
                self.map.tile_x(TileIndex(start)) == self.map.tile_x(TileIndex(end))
            })
    }
    fn build_long(
        &self,
        nested: *mut CommandScratch,
        cost: Cost<'_>,
        last: Cost<'_>,
        ret: Cost<'_>,
        flags: u16,
        end: u32,
        start: u32,
        rt: u8,
        axis: u8,
        mut drd: u8,
        mut start_half: bool,
        mut end_half: bool,
        ai: bool,
    ) {
        w::hit(w::ROAD_COMMANDS_BUILD_LONG);
        if !self.valid_drag(start, end, rt, axis) || drd >= 4 {
            cost.error(INVALID_STRING_ID);
            return;
        }
        let mut dir = if axis == 0 { 2 } else { 1 };
        if start > end || (start == end && start_half) {
            dir ^= 2;
            start_half = !start_half;
            end_half = !end_half;
            if drd == 1 || drd == 2 {
                drd ^= 3;
            }
        }
        if (drd == 1 || drd == 2) && (axis == 1) == (start == end && start_half == end_half) {
            drd ^= 3;
        }
        cost.set(0);
        last.error(INVALID_STRING_ID);
        let mut tile = start;
        let (mut bridge, mut tunnel, mut success) = (false, false, false);
        // SAFETY: the native extra result is distinct and retains its address
        // through this synchronous drag, including nested conversion/reentry.
        let build_ret = self.c(unsafe { (self.s.scratch_cost)(nested) });
        loop {
            let mut bits = axis_bits(axis);
            if !ai && start != end {
                if tile == end && !self.connect(tile, rt, dir) {
                    bits = dir_bit(dir ^ 2);
                } else if tile == start && !self.connect(tile, rt, dir ^ 2) {
                    bits = dir_bit(dir);
                }
            } else {
                if tile == end && !end_half {
                    bits &= dir_bit(dir ^ 2);
                }
                if tile == start && start_half {
                    bits &= dir_bit(dir);
                }
            }
            self.do_build(
                nested,
                ret,
                build_ret,
                flags,
                tile,
                bits,
                rt,
                drd,
                INVALID_TOWN,
            );
            if !ai && ret.message() == STR_ERROR_ALREADY_BUILT.0 {
                success = true;
            }
            if !ret.ok() {
                last.take(ret);
                if last.message() != STR_ERROR_ALREADY_BUILT.0 {
                    if ai {
                        cost.take(last);
                        return;
                    }
                    if success {
                        w::hit(w::ROAD_COMMANDS_DRAG_OBSTACLE);
                        break;
                    }
                }
            } else {
                success = true;
                if self.tile_type(tile) == MP_TUNNELBRIDGE {
                    if (self.shared.is_bridge)(tile) {
                        if !bridge || (self.shared.tunnel_bridge_direction)(tile) == dir {
                            cost.add_money(ret.money());
                        }
                        bridge = true;
                    } else {
                        if !tunnel || (self.shared.tunnel_bridge_direction)(tile) == dir {
                            cost.add_money(ret.money());
                        }
                        tunnel = true;
                    }
                } else {
                    cost.add_money(ret.money());
                }
            }
            if tile == end {
                break;
            }
            tile = (TileIndex(tile)
                + self
                    .map
                    .tile_offs_by_diag_dir(DiagDirection(dir), crate::map_func::native_check))
            .0;
        }
        if !success {
            cost.take(last);
        }
    }
    fn remove_long(
        &self,
        nested: *mut CommandScratch,
        cost: Cost<'_>,
        last: Cost<'_>,
        ret: Cost<'_>,
        scratch: Cost<'_>,
        flags: u16,
        mut end: u32,
        mut start: u32,
        rt: u8,
        axis: u8,
        mut start_half: bool,
        mut end_half: bool,
    ) -> i64 {
        w::hit(w::ROAD_COMMANDS_REMOVE_LONG);
        cost.set(0);
        if !self.valid_drag(start, end, rt, axis) {
            cost.error(INVALID_STRING_ID);
            return 0;
        }
        if start > end || (start == end && start_half) {
            core::mem::swap(&mut start, &mut end);
            core::mem::swap(&mut start_half, &mut end_half);
        }
        let available = crate::command::available_money(self.commands);
        let mut spent = 0_i64;
        let mut tile = start;
        last.error(INVALID_STRING_ID);
        let mut success = false;
        loop {
            let mut bits = axis_bits(axis);
            if tile == end && !end_half {
                bits &= 1 | 8;
            }
            if tile == start && start_half {
                bits &= 4 | 2;
            }
            if bits != 0 {
                let rtt = u8::from(crate::road::get_road_tram_type_raw(rt).0);
                self.remove(
                    ret,
                    scratch,
                    tile,
                    flags & !DoCommandFlag::EXECUTE,
                    bits,
                    rtt,
                    true,
                );
                if ret.ok() {
                    if flags & DoCommandFlag::EXECUTE != 0 {
                        spent = spent.saturating_add(ret.money());
                        if spent > 0 && spent > available {
                            w::hit(w::ROAD_COMMANDS_REMOVE_MONEY);
                            // Parent cost retains its partial executed result. The
                            // other three costs can be reused: we return immediately.
                            // SAFETY: native extra slot is distinct from parent slots.
                            let nested_ret = self.c(unsafe { (self.s.scratch_cost)(nested) });
                            self.command(ret, flags & !DoCommandFlag::EXECUTE, end, |f| {
                                self.remove_long(
                                    nested, ret, last, nested_ret, scratch, f, end, start, rt,
                                    axis, start_half, end_half,
                                )
                            });
                            return ret.money();
                        }
                        self.remove(scratch, last, tile, flags, bits, rtt, false);
                    }
                    cost.add_money(ret.money());
                    success = true;
                } else if last.message() != STR_ERROR_OWNED_BY.0
                    && last.message() != STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS.0
                {
                    last.take(ret);
                }
            }
            if tile == end {
                break;
            }
            tile = tile.wrapping_add(if axis == 0 { 1 } else { self.map.size_x() });
        }
        if !success {
            cost.take(last);
        }
        0
    }
    fn build_depot(&self, cost: Cost<'_>, ret: Cost<'_>, flags: u16, tile: u32, rt: u8, dir: u8) {
        w::hit(w::ROAD_COMMANDS_DEPOT_BUILD);
        if !crate::road::val_param_road_type_raw(self.shared, rt) || dir >= 4 {
            cost.error(INVALID_STRING_ID);
            return;
        }
        cost.set(0);
        let slope = crate::map_func::World::new(self.shared).tile_slope(TileIndex(tile));
        if slope != crate::slope_type::Slope::SLOPE_FLAT {
            if !(self.shared.build_on_slopes)() || !(self.s.depot_slope)(dir, slope.0) {
                cost.error(STR_ERROR_FLAT_LAND_REQUIRED.0);
                return;
            }
            cost.add_money(price(57));
        }
        let mut rotate = false;
        if self.tile_type(tile) == MP_ROAD
            && (self.shared.is_road_depot)(tile)
            && rt
                == if self.rt(tile, 1) != INVALID {
                    self.rt(tile, 1)
                } else {
                    self.rt(tile, 0)
                }
        {
            ret.tile_ownership(self.commands, tile);
            if !ret.ok() {
                cost.take(ret);
                return;
            }
            if dir == crate::map_func::World::new(self.shared).get_road_depot_direction_raw(tile) {
                cost.zero();
                return;
            }
            ret.no_vehicle(self.commands, tile);
            if !ret.ok() {
                cost.take(ret);
                return;
            }
            rotate = true;
        }
        if !rotate {
            self.clear(ret, flags, tile);
            cost.add(ret);
            if !cost.ok() {
                return;
            }
            if crate::map_func::World::new(self.shared).bridge_above(TileIndex(tile)) {
                cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST.0);
                return;
            }
            if !(self.r.depot_available)() {
                cost.error(INVALID_STRING_ID);
                return;
            }
        }
        if flags & DoCommandFlag::EXECUTE != 0 {
            if rotate {
                w::hit(w::ROAD_COMMANDS_DEPOT_ROTATE);
                (self.s.depot_exit)(tile, dir);
            } else {
                let depot = (self.r.new_depot)(tile);
                (self.s.make_depot)(tile, (self.shared.current_company)(), depot, dir, rt);
                (self.r.depot_name)(depot);
                self.infrastructure(
                    rt,
                    (self.shared.current_company)(),
                    ROAD_DEPOT_TRACKBIT_FACTOR as i32,
                );
            }
            (self.shared.mark_dirty)(tile);
        }
        cost.add_money(price(6));
    }
    fn remove_depot(&self, cost: Cost<'_>, flags: u16, tile: u32) {
        w::hit(w::ROAD_COMMANDS_DEPOT_REMOVE);
        if (self.shared.current_company)() != OWNER_WATER {
            cost.tile_ownership(self.commands, tile);
            if !cost.ok() {
                return;
            }
        }
        cost.no_vehicle(self.commands, tile);
        if !cost.ok() {
            return;
        }
        if flags & DoCommandFlag::EXECUTE != 0 {
            let owner = (self.shared.tile_owner)(tile);
            if (self.shared.company_valid)(owner) {
                /* A road depot has two road bits. */
                let mut rt = self.rt(tile, 0);
                if rt == INVALID {
                    rt = self.rt(tile, 1);
                }
                // The original skips INVALID_ROADTYPE only for the public update helper;
                // a depot is guaranteed to have one valid type here.
                unsafe {
                    CompanyInfrastructure::add_road(
                        CompanyInfrastructure::get(self.shared, CompanyID(owner)),
                        crate::road_type::RoadType(rt),
                        ROAD_DEPOT_TRACKBIT_FACTOR.wrapping_neg(),
                    );
                };
                (self.commands.infrastructure_dirty)(owner);
            }
            (self.r.delete_depot)(tile);
            crate::ground::do_clear_square_raw(tile, self.shared);
        }
        cost.set(price(31));
    }
    fn clear_tile(&self, cost: Cost<'_>, ret: Cost<'_>, scratch: Cost<'_>, flags: u16, tile: u32) {
        w::hit(w::ROAD_COMMANDS_CLEAR);
        match self.kind(tile) {
            0 => {
                let bits = self.bits(tile, 0) | self.bits(tile, 1);
                if (bits.is_power_of_two() && self.bits(tile, 1) == 0)
                    || flags & DoCommandFlag::AUTO == 0
                {
                    cost.set(0);
                    for rtt in [0, 1] {
                        if !self.may_have(tile) || self.rt(tile, rtt) == INVALID {
                            continue;
                        }
                        self.remove(ret, scratch, tile, flags, self.bits(tile, rtt), rtt, true);
                        if !ret.ok() {
                            cost.take(ret);
                            return;
                        }
                        cost.add_money(ret.money());
                    }
                } else {
                    cost.error(STR_ERROR_MUST_REMOVE_ROAD_FIRST.0);
                }
            }
            1 => {
                cost.set(0);
                if flags & DoCommandFlag::AUTO != 0 {
                    cost.error(STR_ERROR_MUST_REMOVE_ROAD_FIRST.0);
                    return;
                }
                for rtt in [1, 0] {
                    if !self.may_have(tile) || self.rt(tile, rtt) == INVALID {
                        continue;
                    }
                    self.remove(
                        ret,
                        scratch,
                        tile,
                        flags,
                        (self.shared.crossing_road_bits)(tile).0,
                        rtt,
                        true,
                    );
                    if !ret.ok() {
                        cost.take(ret);
                        return;
                    }
                    cost.add_money(ret.money());
                }
                if flags & DoCommandFlag::EXECUTE != 0 {
                    self.clear(ret, flags, tile);
                }
            }
            _ => {
                if flags & DoCommandFlag::AUTO != 0 {
                    cost.error(STR_ERROR_BUILDING_MUST_BE_DEMOLISHED.0);
                    return;
                }
                self.remove_depot(cost, flags, tile);
            }
        }
    }
    fn nearest_towns(&self, invalidate: bool) {
        for tile in 0..self.size() {
            let read = (self.s.nearest_tile)(tile);
            if read.road && !read.depot && !read.town_owned {
                if invalidate {
                    (self.s.set_town)(tile, INVALID_TOWN);
                } else {
                    self.update_town(tile);
                }
            }
        }
    }
    fn change_owner(&self, ret: Cost<'_>, scratch: Cost<'_>, tile: u32, old: u8, new: u8) {
        // Resolve at the first original access; the raw pointer retains no Rust borrow.
        let mut new_infrastructure_ptr: *mut CompanyInfrastructure = std::ptr::null_mut();
        // Resolve at the first original access; the raw pointer retains no Rust borrow.
        let mut old_infrastructure_ptr: *mut CompanyInfrastructure = std::ptr::null_mut();
        w::hit(w::ROAD_COMMANDS_OWNER);
        if (self.shared.is_road_depot)(tile) {
            if (self.shared.tile_owner)(tile) == old {
                if new == INVALID_OWNER {
                    self.clear(ret, DoCommandFlag::EXECUTE | DoCommandFlag::BANKRUPT, tile);
                } else {
                    /* A road depot has two road bits. No need to dirty windows here, we'll redraw the whole screen anyway. */
                    let mut rt = self.rt(tile, 0);
                    if rt == INVALID {
                        rt = self.rt(tile, 1);
                    }
                    unsafe {
                        CompanyInfrastructure::add_road(
                            {
                                if old_infrastructure_ptr.is_null() {
                                    old_infrastructure_ptr =
                                        CompanyInfrastructure::get(self.shared, CompanyID(old));
                                }
                                old_infrastructure_ptr
                            },
                            crate::road_type::RoadType(rt),
                            ROAD_DEPOT_TRACKBIT_FACTOR.wrapping_neg(),
                        );
                    };
                    unsafe {
                        CompanyInfrastructure::add_road(
                            {
                                if new_infrastructure_ptr.is_null() {
                                    new_infrastructure_ptr =
                                        CompanyInfrastructure::get(self.shared, CompanyID(new));
                                }
                                new_infrastructure_ptr
                            },
                            crate::road_type::RoadType(rt),
                            ROAD_DEPOT_TRACKBIT_FACTOR,
                        );
                    };
                    (self.shared.set_tile_owner)(tile, new);
                    for rtt in [0, 1] {
                        if self.owner(tile, rtt) == old {
                            (self.shared.set_road_owner)(tile, rtt, new);
                        }
                    }
                }
            }
            return;
        }
        for rtt in [0, 1] {
            if self.owner(tile, rtt) == old {
                let rt = self.rt(tile, rtt);
                if rt != INVALID {
                    /* A level crossing has two road bits. No need to dirty windows here, we'll redraw the whole screen anyway. */
                    let num = if crate::map_func::World::new(self.shared)
                        .is_level_crossing_tile_raw(tile)
                    {
                        2
                    } else {
                        self.bits(tile, rtt).count_ones()
                    };
                    unsafe {
                        CompanyInfrastructure::add_road(
                            {
                                if old_infrastructure_ptr.is_null() {
                                    old_infrastructure_ptr =
                                        CompanyInfrastructure::get(self.shared, CompanyID(old));
                                }
                                old_infrastructure_ptr
                            },
                            crate::road_type::RoadType(rt),
                            num.wrapping_neg(),
                        );
                    };
                    if new != INVALID_OWNER {
                        unsafe {
                            CompanyInfrastructure::add_road(
                                {
                                    if new_infrastructure_ptr.is_null() {
                                        new_infrastructure_ptr =
                                            CompanyInfrastructure::get(self.shared, CompanyID(new));
                                    }
                                    new_infrastructure_ptr
                                },
                                crate::road_type::RoadType(rt),
                                num,
                            );
                        };
                    }
                }
                (self.shared.set_road_owner)(
                    tile,
                    rtt,
                    if new == INVALID_OWNER {
                        OWNER_NONE
                    } else {
                        new
                    },
                );
            }
        }
        if crate::map_func::World::new(self.shared).is_level_crossing_tile_raw(tile)
            && (self.shared.tile_owner)(tile) == old
        {
            if new == INVALID_OWNER {
                let track = crate::map_func::World::new(self.shared)
                    .get_crossing_rail_track(TileIndex(tile))
                    .0;
                self.command(
                    ret,
                    DoCommandFlag::EXECUTE | DoCommandFlag::BANKRUPT,
                    tile,
                    |flags| {
                        // SAFETY: the outer owner-change frame owns both native results.
                        unsafe {
                            crate::rail_cmd::openttd_rust_rail_remove_single(
                                self.s.rail_commands,
                                ret.0,
                                scratch.0,
                                flags,
                                tile,
                                track,
                            );
                        }
                        0
                    },
                );
            } else {
                /* Update infrastructure counts. No need to dirty windows here, we'll redraw the whole screen anyway. */
                let rt = crate::services::RailType(
                    crate::map_func::World::new(self.shared).get_rail_type_raw(tile),
                )
                .0;
                unsafe {
                    CompanyInfrastructure::add_rail(
                        {
                            if old_infrastructure_ptr.is_null() {
                                old_infrastructure_ptr =
                                    CompanyInfrastructure::get(self.shared, CompanyID(old));
                            }
                            old_infrastructure_ptr
                        },
                        crate::rail_type::RailType(rt),
                        LEVELCROSSING_TRACKBIT_FACTOR.wrapping_neg(),
                    );
                };
                unsafe {
                    CompanyInfrastructure::add_rail(
                        {
                            if new_infrastructure_ptr.is_null() {
                                new_infrastructure_ptr =
                                    CompanyInfrastructure::get(self.shared, CompanyID(new));
                            }
                            new_infrastructure_ptr
                        },
                        crate::rail_type::RailType(rt),
                        LEVELCROSSING_TRACKBIT_FACTOR,
                    );
                };
                (self.shared.set_tile_owner)(tile, new);
            }
        }
    }
    fn terraform(
        &self,
        cost: Cost<'_>,
        scratch: Cost<'_>,
        flags: u16,
        tile: u32,
        mut z: i32,
        mut slope: u8,
    ) {
        w::hit(w::ROAD_COMMANDS_TERRAFORM);
        if (self.shared.build_on_slopes)() && (self.shared.autoslope)() {
            let valid = match self.kind(tile) {
                1 => {
                    !is_steep_slope_raw(slope)
                        && (self.shared.tile_max_z)(tile) == z + get_slope_max_z_raw(slope)
                        && crate::bitmath_func::has_bit(VALID_LEVEL_CROSSING_SLOPES, slope)
                }
                2 => (self.r.entrance_edge)(
                    tile,
                    z,
                    slope,
                    crate::map_func::World::new(self.shared).get_road_depot_direction_raw(tile),
                ),
                0 => {
                    let bits = self.bits(tile, 0) | self.bits(tile, 1);
                    let mut copy = bits;
                    self.slope(scratch, slope, &mut copy, 0, 0);
                    if scratch.ok() && bits == copy {
                        let mut old_slope =
                            crate::map_func::World::new(self.shared).tile_slope(TileIndex(tile));
                        let mut old_z = (self.shared.tile_z)(tile);
                        let old = (self.shared.apply_foundation)(
                            Foundation(crate::movement::road_foundation(old_slope.0, bits, |ok| {
                                crate::movement::native_assert(self.shared, ok);
                            })),
                            Slope(old_slope.0),
                        );
                        old_z += old.z;
                        old_slope = crate::slope_type::Slope(old.slope.0);
                        let new = (self.shared.apply_foundation)(
                            Foundation(crate::movement::road_foundation(slope, bits, |ok| {
                                crate::movement::native_assert(self.shared, ok);
                            })),
                            Slope(slope),
                        );
                        z += new.z;
                        slope = new.slope.0;
                        old_z == z && old_slope == crate::slope_type::Slope(slope)
                    } else {
                        false
                    }
                }
                _ => unreachable!(),
            };
            if valid {
                w::hit(w::ROAD_COMMANDS_AUTOSLOPE);
                cost.set(price(57));
                return;
            }
        }
        self.clear(cost, flags, tile);
    }
    fn convert_owner(&self, tile: u32, num: u32, owner: u8, from: u8, to: u8) {
        let company = (self.shared.current_company)();
        if u32::from(company) >= u32::from(MAX_COMPANIES)
            || (u32::from(owner) >= u32::from(MAX_COMPANIES) && owner != OWNER_NONE)
        {
            return;
        }
        if owner == OWNER_NONE {
            (self.shared.set_road_owner)(
                tile,
                u8::from(crate::road::get_road_tram_type_raw(to).0),
                company,
            );
            self.infrastructure(to, company, num as i32);
        } else {
            let infrastructure = CompanyInfrastructure::get(self.shared, CompanyID(owner));
            unsafe {
                CompanyInfrastructure::add_road(
                    infrastructure,
                    crate::road_type::RoadType(from),
                    num.wrapping_neg(),
                );
            };
            unsafe {
                CompanyInfrastructure::add_road(
                    infrastructure,
                    crate::road_type::RoadType(to),
                    num,
                );
            };
            (self.commands.infrastructure_dirty)(owner);
        }
    }
    fn convert(
        &self,
        frame: *mut ConvertFrame,
        cost: Cost<'_>,
        error: Cost<'_>,
        ret: Cost<'_>,
        flags: u16,
        end: u32,
        start: u32,
        to: u8,
        diagonal: bool,
    ) {
        w::hit(w::ROAD_COMMANDS_CONVERT);
        if !crate::road::val_param_road_type_raw(self.shared, to) || start >= self.size() {
            cost.error(INVALID_STRING_ID);
            return;
        }
        let rtt = u8::from(crate::road::get_road_tram_type_raw(to).0);
        cost.set(0);
        error.error(if rtt == 1 {
            STR_ERROR_NO_SUITABLE_TRAMWAY.0
        } else {
            STR_ERROR_NO_SUITABLE_ROAD.0
        });
        let mut found = false;
        let check = |ok| crate::movement::native_assert(self.shared, ok);
        let mut iter = crate::tilearea::TileIterator::create(
            self.map,
            self.size(),
            TileIndex(start),
            TileIndex(end),
            diagonal,
            check,
        );
        loop {
            let tile = iter.tile().0;
            if tile == u32::MAX {
                break;
            }
            // Advance at the bottom even when this tile fails, preserving the native iterator order.
            self.convert_tile(
                frame, cost, error, ret, flags, tile, start, end, to, rtt, diagonal, &mut found,
            );
            iter.advance(self.map, self.size(), check);
        }
        if flags & DoCommandFlag::EXECUTE != 0 {
            unsafe {
                let count = (self.s.affected_count)(frame);
                for i in 0..count {
                    let v = (self.s.affected_at)(frame, i);
                    crate::ground_vehicle::cargo_changed(self.s.physics, v);
                }
            }
        }
        if !found {
            cost.take(error);
        }
    }
    fn convert_tile(
        &self,
        frame: *mut ConvertFrame,
        cost: Cost<'_>,
        error: Cost<'_>,
        ret: Cost<'_>,
        flags: u16,
        tile: u32,
        start: u32,
        end: u32,
        to: u8,
        rtt: u8,
        diagonal: bool,
        found: &mut bool,
    ) {
        if !self.may_have(tile) {
            return;
        }
        let from = self.rt(tile, rtt);
        if from == INVALID || from == to {
            return;
        }
        let tt = self.tile_type(tile);
        match tt {
            MP_STATION => {
                if !crate::map_func::World::new(self.shared).any_road_stop_tile(tile) {
                    return;
                }
            }
            MP_ROAD => {
                if crate::map_func::World::new(self.shared).is_level_crossing_tile_raw(tile)
                    && (self.r.road_no_crossing)(to)
                {
                    error.make_error(STR_ERROR_CROSSING_DISALLOWED_ROAD.0);
                    return;
                }
            }
            MP_TUNNELBRIDGE => {
                if crate::map_func::World::new(self.shared).tunnel_bridge_transport(tile) != 1 {
                    return;
                }
            }
            _ => return,
        }
        let owner = self.owner(tile, rtt);
        if !can_convert_unowned_road_type(owner, rtt) {
            ret.ownership(self.commands, owner, tile);
            if !ret.ok() {
                error.take(ret);
                return;
            }
        }
        if owner == OWNER_TOWN {
            let town = crate::town::spatial::closest(
                self.shared,
                tile,
                u32::from(crate::town::authority_distance(self.shared)),
            );
            self.rating(ret, town, 0, u8::from(tt == MP_TUNNELBRIDGE));
            if !ret.ok() {
                error.take(ret);
                return;
            }
        }
        if tt != MP_TUNNELBRIDGE {
            if !(self.shared.road_powered)(from, to) {
                ret.no_vehicle(self.commands, tile);
                if !ret.ok() {
                    error.take(ret);
                    return;
                }
                if rtt == 0 && owner == OWNER_TOWN {
                    self.owned_by_town(error, tile);
                    return;
                }
            }
            let mut num = self.any_bits(tile, rtt).count_ones();
            if tt == MP_STATION && crate::map_func::World::new(self.shared).bay_stop(tile) {
                num = num.wrapping_mul(ROAD_STOP_TRACKBIT_FACTOR);
            } else if tt == MP_ROAD && (self.shared.is_road_depot)(tile) {
                num = num.wrapping_mul(ROAD_DEPOT_TRACKBIT_FACTOR);
            }
            *found = true;
            cost.add_money(
                crate::road::road_convert_cost(
                    self.shared,
                    crate::road_type::RoadType(from),
                    crate::road_type::RoadType(to),
                )
                .saturating_mul(i64::from(num)),
            );
            if flags & DoCommandFlag::EXECUTE != 0 {
                w::hit(w::ROAD_COMMANDS_CONVERT_TILE);
                if owner == (self.shared.current_company)() {
                    self.convert_owner(tile, num, owner, from, to);
                }
                (self.shared.set_road_type)(tile, rtt, to);
                (self.shared.mark_dirty)(tile);
                unsafe {
                    self.collect_vehicles(frame, tile);
                }
                if self.tile_type(tile) == MP_ROAD && (self.shared.is_road_depot)(tile) {
                    (self.r.depot_windows)(tile);
                }
            }
        } else {
            let other = (self.rail.other_tunnel_bridge_end)(tile);
            if other < tile {
                let check = |ok| crate::movement::native_assert(self.shared, ok);
                let (area_start, area_end) = (TileIndex(start), TileIndex(end));
                if diagonal {
                    if crate::tilearea::DiagonalTileArea::from_corners(
                        self.map,
                        self.size(),
                        area_start,
                        area_end,
                        check,
                    )
                    .contains(TileIndex(other), self.map)
                    {
                        return;
                    }
                } else if crate::tilearea::OrthogonalTileArea::from_corners(
                    self.map,
                    self.size(),
                    area_start,
                    area_end,
                    check,
                )
                .contains(TileIndex(other), self.map, check)
                {
                    return;
                }
            }
            if !(self.shared.road_powered)(from, to) {
                ret.wormhole_free(self.commands, tile, other);
                if !ret.ok() {
                    error.take(ret);
                    return;
                }
                if rtt == 0 && owner == OWNER_TOWN {
                    self.owned_by_town(error, tile);
                    return;
                }
            }
            let num = self.length(tile, other).wrapping_add(2).wrapping_mul(2);
            *found = true;
            cost.add_money(
                crate::road::road_convert_cost(
                    self.shared,
                    crate::road_type::RoadType(from),
                    crate::road_type::RoadType(to),
                )
                .saturating_mul(i64::from(num)),
            );
            if flags & DoCommandFlag::EXECUTE != 0 {
                w::hit(w::ROAD_COMMANDS_CONVERT_WORMHOLE);
                if owner == (self.shared.current_company)() {
                    self.convert_owner(
                        tile,
                        num.wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR),
                        owner,
                        from,
                        to,
                    );
                    crate::tunnelbridge::set_tunnel_bridge_owner(
                        TileIndex(tile),
                        TileIndex(other),
                        crate::company_type::CompanyID((self.shared.current_company)()),
                        self.shared,
                    );
                }
                (self.shared.set_road_type)(tile, rtt, to);
                (self.shared.set_road_type)(other, rtt, to);
                unsafe {
                    self.collect_vehicles(frame, tile);
                    self.collect_vehicles(frame, other);
                }
                self.dirty_wormhole(tile, other);
            }
        }
    }
    fn build_above(&self, cost: Cost<'_>, flags: u16, tile: u32) {
        cost.zero();
        if (self.shared.is_road_depot)(tile) {
            w::hit(w::ROAD_COMMANDS_BUILD_ABOVE);
            self.clear(cost, flags, tile);
        }
    }
}

/// The `Ctx` of an entry's `services` table.
macro_rules! entry_ctx {
    ($services:expr) => {
        // SAFETY: The entry's contract keeps its immutable tables valid until it returns.
        unsafe { Ctx::new($services) }
    };
}

/// Original road `allow_remove` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
pub unsafe extern "C" fn openttd_rust_road_allow_remove(
    services: *const RoadCommandServices,
    out: *mut CommandCost,
    tile: u32,
    bits: u8,
    owner: u8,
    rtt: u8,
    flags: u16,
    town_check: bool,
) {
    let c = entry_ctx!(services);
    c.allow_remove(c.c(out), tile, bits, owner, rtt, flags, town_check);
}

/// Original road `build` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_build(
    services: *const RoadCommandServices,
    nested: *mut CommandScratch,
    out: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    bits: u8,
    rt: u8,
    drd: u8,
    town: u16,
) {
    let c = entry_ctx!(services);
    c.build(nested, c.c(out), c.c(ret), flags, tile, bits, rt, drd, town);
}

/// Shared ordinary road-build command for native callers, including town growth.
/// # Safety
/// Same caller-owned distinct native slots and synchronous lifetime as `road_build`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_do_build(
    services: *const RoadCommandServices,
    nested: *mut CommandScratch,
    out: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    bits: u8,
    rt: u8,
    drd: u8,
    town: u16,
) {
    // SAFETY: native caller supplies the immutable tables and live stack slots.
    let c = unsafe { Ctx::new(services) };
    c.do_build(nested, c.c(out), c.c(ret), flags, tile, bits, rt, drd, town);
}

/// Original road `build_long` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_build_long(
    services: *const RoadCommandServices,
    nested: *mut CommandScratch,
    out: *mut CommandCost,
    last: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    end: u32,
    start: u32,
    rt: u8,
    axis: u8,
    drd: u8,
    start_half: bool,
    end_half: bool,
    ai: bool,
) {
    let c = entry_ctx!(services);
    c.build_long(
        nested,
        c.c(out),
        c.c(last),
        c.c(ret),
        flags,
        end,
        start,
        rt,
        axis,
        drd,
        start_half,
        end_half,
        ai,
    );
}

/// Original road `remove_long` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_remove_long(
    services: *const RoadCommandServices,
    nested: *mut CommandScratch,
    out: *mut CommandCost,
    last: *mut CommandCost,
    ret: *mut CommandCost,
    scratch: *mut CommandCost,
    flags: u16,
    end: u32,
    start: u32,
    rt: u8,
    axis: u8,
    start_half: bool,
    end_half: bool,
) -> i64 {
    let c = entry_ctx!(services);
    c.remove_long(
        nested,
        c.c(out),
        c.c(last),
        c.c(ret),
        c.c(scratch),
        flags,
        end,
        start,
        rt,
        axis,
        start_half,
        end_half,
    )
}

/// Original road `build_depot` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_build_depot(
    services: *const RoadCommandServices,
    out: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    rt: u8,
    dir: u8,
) {
    let c = entry_ctx!(services);
    c.build_depot(c.c(out), c.c(ret), flags, tile, rt, dir);
}

/// Original road `clear` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_clear(
    services: *const RoadCommandServices,
    out: *mut CommandCost,
    ret: *mut CommandCost,
    scratch: *mut CommandCost,
    flags: u16,
    tile: u32,
) {
    let c = entry_ctx!(services);
    c.clear_tile(c.c(out), c.c(ret), c.c(scratch), flags, tile);
}

/// Original road `nearest_towns` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_nearest_towns(
    services: *const RoadCommandServices,
    invalidate: bool,
) {
    let c = entry_ctx!(services);
    c.nearest_towns(invalidate);
}

/// Original road `change_owner` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
pub(crate) unsafe fn openttd_rust_road_change_owner(
    services: *const RoadCommandServices,
    ret: *mut CommandCost,
    scratch: *mut CommandCost,
    tile: u32,
    old: u8,
    new: u8,
) {
    let c = entry_ctx!(services);
    c.change_owner(c.c(ret), c.c(scratch), tile, old, new);
}

/// Original road `terraform` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_terraform(
    services: *const RoadCommandServices,
    out: *mut CommandCost,
    scratch: *mut CommandCost,
    flags: u16,
    tile: u32,
    z: i32,
    slope: u8,
) {
    let c = entry_ctx!(services);
    c.terraform(c.c(out), c.c(scratch), flags, tile, z, slope);
}

/// Original road `convert` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_convert(
    services: *const RoadCommandServices,
    frame: *mut ConvertFrame,
    out: *mut CommandCost,
    error: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    end: u32,
    start: u32,
    rt: u8,
    diagonal: bool,
) {
    let c = entry_ctx!(services);
    c.convert(
        frame,
        c.c(out),
        c.c(error),
        c.c(ret),
        flags,
        end,
        start,
        rt,
        diagonal,
    );
}

/// Original road `build_above` entry.
/// # Safety
/// Immutable tables and live native cost/frame slots outlive this synchronous
/// invocation. Slots are distinct; no native borrow survives reentrant calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_build_above(
    services: *const RoadCommandServices,
    out: *mut CommandCost,
    flags: u16,
    tile: u32,
) {
    let c = entry_ctx!(services);
    c.build_above(c.c(out), flags, tile);
}

/// Original `RemoveRoad` entry.
/// # Safety
/// Immutable tables and distinct live cost slots outlive this synchronous call.
pub unsafe extern "C" fn openttd_rust_road_remove(
    services: *const RoadCommandServices,
    out: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    pieces: u8,
    rtt: u8,
    town_check: bool,
) {
    // SAFETY: caller supplies valid tables and source-valid map inputs.
    let c = unsafe { Ctx::new(services) };
    c.remove(c.c(out), c.c(ret), tile, flags, pieces, rtt, town_check);
}

pub(crate) unsafe fn update_company_road_infrastructure(
    s: *const RoadCommandServices,
    rt: u8,
    owner: u8,
    count: i32,
) {
    // SAFETY: only immutable tables are borrowed; no map/pool borrow survives calls.
    let s = unsafe { &*s };
    let rail = unsafe { &*s.rail_commands };
    let shared = unsafe { &*rail.shared };
    if rt == INVALID || !(shared.company_valid)(owner) {
        return;
    }
    unsafe {
        CompanyInfrastructure::add_road(
            CompanyInfrastructure::get(shared, CompanyID(owner)),
            crate::road_type::RoadType(rt),
            count as u32,
        );
    };
    let commands = unsafe { &*rail.command };
    (commands.infrastructure_dirty)(owner);
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRoadNearestTownTile" ["probe"] => NearestTownTile { road, depot, town_owned, };
    "OpenTTDRoadCommandContext" ["probe"] => CommandContext {
        services,
        scratch,
        cost,
        ret,
    };
    "OpenTTDRoadCommandServices" ["probe"] => RoadCommandServices {
        do_build,
        rail_commands,
        town,
        authority,
        nearest_tile,
        town_valid,
        town_edge,
        set_town,
        extra_dynamite,
        depot_slope,
        make_depot,
        depot_exit,
        next_effect,
        delete_effect,
        scratch_cost,
        conversion_scratch,
        include_vehicle,
        physics,
        affected_count,
        affected_at,
    };
    "OpenTTDRoadConversionScratch" ["probe"] => ConversionScratch {
        frame,
        error,
        ret,
    };
    "OpenTTDRoadTownEdge" ["probe"] => TownEdge {
        tile,
        radius,
    };
    "OpenTTDRoadWorksEffect" ["probe"] => WorksEffect {
        id,
        tile,
    };
}

/// `RoadVehiclesAreBuilt`: whether `RoadVehicle::Iterate()` is nonempty, given the vehicle
/// pool's types in pool order.
pub(crate) fn road_vehicles_are_built(mut kinds: impl Iterator<Item = u8>) -> bool {
    kinds.any(|kind| kind == crate::vehicle_type::VEH_ROAD)
}
