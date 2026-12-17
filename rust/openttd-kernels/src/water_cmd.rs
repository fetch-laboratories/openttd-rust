/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The water commands of `water_cmd.cpp`, with the water clear, owner, terraform and
//! build-above tile procs and `MakeRiverAndModifyDesertZoneAround`. Map writers without a
//! Rust port, the depot and company pools and every `CommandCost` stay native; nested clear
//! commands run under `command::with_cost` and may reenter any owner.
//!
//! Every entry builds one [`Ctx`] over the immutable process-lifetime tables and holds the
//! game-state mutex; Rust holds no reference to native state across a call, and every
//! `CommandCost` pointer is a distinct live native object for the synchronous call.
use crate::command_func::cmd_error;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::CompanyRef;
use crate::company_base::CompanyInfrastructure;
use crate::company_type::{CompanyID, Owner};
use crate::direction_func::{is_valid_axis, reverse_diag_dir};
use crate::direction_type::{Axis, DiagDirection};
use crate::economy_type::{LOCK_DEPOT_TILE_FACTOR, Price};
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::map_func::{Map, World};
use crate::map_type::TileIndexDiffC;
use crate::math::is_inside_mm;
use crate::openttd::GameMode;
use crate::rail_cmd::RailCommandServices;
use crate::script_object::PackCommand;
use crate::services::{CommandCost, CommandCostServices, CommandServices, Cost, Services};
use crate::slope_func::{
    get_inclined_slope_direction, is_inclined_slope, is_slope_with_one_corner_raised,
};
use crate::slope_type::Slope;
use crate::spiral::spiral_tile_sequence;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_ALREADY_BUILT, STR_ERROR_BRIDGE_TOO_LOW_FOR_LOCK,
    STR_ERROR_BUILDING_MUST_BE_DEMOLISHED, STR_ERROR_CAN_T_BUILD_ON_WATER,
    STR_ERROR_FLAT_LAND_REQUIRED, STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION,
    STR_ERROR_MUST_BE_BUILT_ON_WATER, STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST,
    STR_ERROR_MUST_DEMOLISH_CANAL_FIRST, STR_ERROR_SITE_UNSUITABLE,
    STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP,
};
use crate::tile_map::{get_tropic_zone, tile_height_in};
use crate::tile_type::{TileIndex, TileType, TropicZone};
use crate::tilearea::TileIterator;
use crate::viewport_func::TILE_HEIGHT_STEP;
use crate::water::{Flood, RIVER_OFFSET_DESERT_DISTANCE, RestorationServices, WaterServices};
use crate::water_map::{DepotPart, LockPart, WaterClass, WaterTileType, is_valid_water_class};
use crate::witness as w;

/// Immutable native service table: the water command callees that have no Rust port.
#[repr(C)]
pub struct WaterCommandServices {
    /// The command table.
    pub command: *const CommandServices,
    /// The command result table.
    pub cost: *const CommandCostServices,
    /// `MakeShipDepot(t, o, did, part, a, original_water_class)`.
    pub make_depot: extern "C" fn(u32, u8, u16, DepotPart, Axis, WaterClass),
    /// `MakeLock(t, o, d, wc_lower, wc_upper, wc_middle)`.
    pub make_lock: extern "C" fn(u32, u8, DiagDirection, WaterClass, WaterClass, WaterClass),
    /// The rail command table, for the depot pool.
    pub rail: *const RailCommandServices,
    /// The restored water classes' map writers.
    pub restoration: RestorationServices,
    /// The shared table.
    pub shared: *const Services,
    /// The water table, for `MakeWaterKeepingClass` and the dirty and non-flooding marks.
    pub water: *const WaterServices,
}

/// `CmdBuildShipDepot`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildShipDepot {
    /// Tile where ship depot is built.
    pub tile: TileIndex,
    /// Depot orientation (Axis).
    pub axis: Axis,
}

/// `CmdBuildLock`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildLock {
    /// Tile where to place the lock.
    pub tile: TileIndex,
}

/// `CmdBuildCanal`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildCanal {
    /// End tile of stretch-dragging.
    pub tile: TileIndex,
    /// Start tile of stretch-dragging.
    pub start_tile: TileIndex,
    /// Waterclass to build. sea and river can only be built in scenario editor.
    pub wc: WaterClass,
    /// Whether to use the Orthogonal (0) or Diagonal (1) iterator.
    pub diagonal: bool,
}

impl PackCommand for CmdBuildShipDepot {
    const PACKED_SIZE: usize = 5;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u8(self.axis.to_underlying());
    }
}

impl PackCommand for CmdBuildLock {
    const PACKED_SIZE: usize = 4;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base());
    }
}

impl PackCommand for CmdBuildCanal {
    const PACKED_SIZE: usize = 10;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u32(self.start_tile.base())
            .write_u8(self.wc.to_underlying())
            .write_bool(self.diagonal);
    }
}

/// `GetLockPartMinimalBridgeHeight`: get the minimal height required for a bridge above a
/// lock part.
fn get_lock_part_minimal_bridge_height(lock_part: LockPart) -> u8 {
    const MINIMAL_BRIDGE_HEIGHT: [u8; LockPart::End.to_underlying() as usize] = [
        2, // LockPart::Middle
        3, // LockPart::Lower
        2, // LockPart::Upper
    ];
    MINIMAL_BRIDGE_HEIGHT[usize::from(lock_part.to_underlying())]
}

/// `++lock_part`.
fn next_lock_part(mut lock_part: LockPart) -> LockPart {
    lock_part.increment();
    lock_part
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

/// One synchronous water command entry: its tables and map descriptor.
struct Ctx<'a> {
    a: &'a WaterCommandServices,
    shared: &'a Services,
    cost: &'a CommandCostServices,
    command: &'a CommandServices,
    water: &'a WaterServices,
    rail: &'a RailCommandServices,
    world: World<'a>,
}

/// The entry's tables, and the operations whose native contracts hold for the synchronous
/// entry: company counters and scratch results.
#[allow(
    unsafe_code,
    reason = "the native tables, company infrastructure and scratch results of the synchronous entry"
)]
impl<'a> Ctx<'a> {
    /// The entry's context over the water command table and the tables it names.
    fn new(a: &'a WaterCommandServices) -> Self {
        // SAFETY: native immutable process-lifetime tables.
        let shared = unsafe { &*a.shared };
        Self {
            a,
            shared,
            cost: unsafe { &*a.cost },
            command: unsafe { &*a.command },
            water: unsafe { &*a.water },
            rail: unsafe { &*a.rail },
            world: World::new(shared),
        }
    }
    /// A native `CommandCost` local to the call of `body`.
    fn with_cost<T>(&self, body: impl for<'c> FnOnce(Cost<'c>) -> T) -> T {
        // SAFETY: the result lives only for the synchronous body.
        unsafe { crate::command::with_cost(self.cost, body) }
    }
    /// `c->infrastructure.water += delta` of the live company `c`.
    fn add_water_infrastructure(&self, c: CompanyID, delta: u32) {
        // SAFETY: the company is live and serialized; one field-sized update.
        unsafe {
            CompanyInfrastructure::add_water(CompanyInfrastructure::get(self.shared, c), delta);
        }
    }
    /// `infrastructure->water += delta` of a live company's infrastructure.
    fn add_water(infrastructure: *mut CompanyInfrastructure, delta: u32) {
        // SAFETY: as `add_water_infrastructure`.
        unsafe { CompanyInfrastructure::add_water(infrastructure, delta) };
    }
    /// `Company::Get(c.id)->infrastructure.water += delta`, with the company resolved at its
    /// first access.
    fn add_water_infrastructure_of(&self, c: &CompanyGet, delta: u32) {
        if c.infrastructure.get().is_null() {
            c.infrastructure
                .set(CompanyInfrastructure::get(self.shared, c.id));
        }
        // SAFETY: as `add_water_infrastructure`.
        unsafe { CompanyInfrastructure::add_water(c.infrastructure.get(), delta) };
    }
    /// The company table.
    fn company(&self) -> &crate::company::Services {
        // SAFETY: the command table lends the immutable process-lifetime company table.
        unsafe { &*(self.command.company)() }
    }
    /// `CheckForDockingTile`.
    fn check_for_docking_tile(&self, t: TileIndex) {
        // SAFETY: the getter lends the process-lifetime station table; docking runs
        // synchronously and borrows no water state.
        unsafe { crate::station_cmd::check_for_docking_tile((self.shared.station_commands)(), t) };
    }
}

/// Shared readers and the native callees, each in the original's vocabulary.
impl<'a> Ctx<'a> {
    /// `&c->infrastructure` of the live company `c`.
    fn infrastructure(&self, c: &CompanyRef) -> *mut CompanyInfrastructure {
        c.infrastructure(self.company().identity)
    }
    fn map(&self) -> Map {
        self.world.dimensions
    }
    fn c(&self, cost: *mut CommandCost) -> Cost<'a> {
        Cost(cost, self.cost)
    }
    /// The flooding context over this entry's map descriptor.
    fn flood(&self) -> Flood<'_> {
        Flood::new(&self.world, self.water)
    }
    /// `_current_company`.
    fn current_company(&self) -> CompanyID {
        CompanyID::from_base((self.shared.current_company)())
    }
    /// `Company::IsValidID(c)`.
    fn company_is_valid_id(&self, c: CompanyID) -> bool {
        (self.shared.company_valid)(c.base())
    }
    /// `Company::GetIfValid(c)`.
    fn company_get_if_valid(&self, c: CompanyID) -> Option<CompanyRef> {
        CompanyRef::get_if_valid(self.company().identity, c)
    }
    /// `_game_mode == GM_EDITOR`.
    fn game_mode_editor() -> bool {
        crate::session::game_mode() == GameMode::GM_EDITOR
    }
    /// `_settings_game.construction.freeform_edges`.
    fn freeform_edges(&self) -> bool {
        self.shared.settings().freeform_edges()
    }
    /// `Random()`.
    fn random(&self) -> u32 {
        self.shared.random()
    }
    /// `MarkTileDirtyByTile`.
    fn mark_tile_dirty_by_tile(&self, tile: TileIndex) {
        (self.shared.mark_dirty)(tile.base());
    }
    /// `DirtyCompanyInfrastructureWindows`.
    fn dirty_company_infrastructure_windows(&self, company: CompanyID) {
        (self.command.infrastructure_dirty)(company.base());
    }
    /// `MakeRiver(t, random_bits)`.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "MakeRiver takes Random() as uint8_t random_bits"
    )]
    fn make_river(&self, t: TileIndex, random_bits: u32) {
        (self.a.restoration.make_river)(t.base(), random_bits as u8);
    }
    /// `GetTropicZone`.
    fn get_tropic_zone(&self, tile: TileIndex) -> TropicZone {
        self.world.asserted(move |m| get_tropic_zone(m, tile))
    }
    /// `SetTropicZone`.
    fn set_tropic_zone(&self, tile: TileIndex, kind: TropicZone) {
        (self.shared.set_tropic_zone)(tile.base(), kind.to_underlying());
    }
    /// `DoClearSquare`.
    fn do_clear_square(&self, tile: TileIndex) {
        crate::ground::do_clear_square(tile, self.shared);
    }
    /// `MakeWaterKeepingClass`.
    fn make_water_keeping_class(&self, tile: TileIndex, o: Owner) {
        crate::water::make_water_keeping_class(
            self.shared,
            self.water,
            &self.a.restoration,
            tile,
            o,
        );
    }
    /// `CheckTileOwnership(tile)` into `out`.
    fn check_tile_ownership(&self, out: Cost<'_>, tile: TileIndex) {
        crate::company::check_tile_ownership(self.company(), out, tile);
    }
    /// `EnsureNoVehicleOnGround(tile)` into `out`.
    fn ensure_no_vehicle_on_ground(&self, out: Cost<'_>, tile: TileIndex) {
        self.command.no_vehicle(out.0, tile);
    }
    /// `Command<CMD_LANDSCAPE_CLEAR>::Do(flags, tile)` into `out`.
    fn landscape_clear(&self, out: Cost<'_>, flags: DoCommandFlags, tile: TileIndex) {
        crate::landscape_cmd::clear_command(self.command, out.0, tile, flags);
    }
    /// `CommandCostWithParam(str, value)` into `out`.
    #[allow(
        clippy::cast_sign_loss,
        reason = "CommandCostWithParam encodes its int parameter as the 64-bit string parameter"
    )]
    fn command_cost_with_param(&self, out: Cost<'_>, str: StringID, value: i32) {
        (self.cost.error_param)(out.0, str.base(), i64::from(value) as u64);
    }
    /// `!IsInsideMM(TileX(tile), 1, Map::MaxX() - 1) || !IsInsideMM(TileY(tile), 1,
    /// Map::MaxY() - 1)`.
    fn is_edge_tile(&self, tile: TileIndex) -> bool {
        let map = self.map();
        !is_inside_mm(
            map.tile_x(tile) as usize,
            1,
            map.max_x().wrapping_sub(1) as usize,
        ) || !is_inside_mm(
            map.tile_y(tile) as usize,
            1,
            Map::max_y(self.world.size_y()).wrapping_sub(1) as usize,
        )
    }

    /// `CmdBuildShipDepot`: build a ship depot.
    fn cmd_build_ship_depot(&self, cost: Cost<'_>, flags: DoCommandFlags, args: CmdBuildShipDepot) {
        let CmdBuildShipDepot { tile, axis } = args;
        let world = &self.world;
        if !is_valid_axis(axis) {
            return cmd_error(cost);
        }
        let tile2 = tile + self.map().offs_by_axis(axis);

        if !world.has_tile_water_ground(tile) || !world.has_tile_water_ground(tile2) {
            return cost.error(STR_ERROR_MUST_BE_BUILT_ON_WATER);
        }

        if world.is_bridge_above(tile) || world.is_bridge_above(tile2) {
            return cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
        }

        if !world.tile_flat(tile) || !world.tile_flat(tile2) {
            /* Prevent depots on rapids */
            return cost.error(STR_ERROR_SITE_UNSUITABLE);
        }

        if !(self.rail.depot_available)() {
            return cmd_error(cost);
        }

        let wc1 = world.get_water_class(tile);
        let wc2 = world.get_water_class(tile2);
        cost.set(crate::company::price(Price::PR_BUILD_DEPOT_SHIP));

        let done = self.with_cost(|ret| {
            let mut add_cost = !world.is_water_tile(tile);
            self.landscape_clear(ret, flags.set(DoCommandFlag::Auto), tile);
            if ret.failed() {
                cost.take(ret);
                return false;
            }
            if add_cost {
                cost.add_cost(ret.get_cost());
            }
            add_cost = !world.is_water_tile(tile2);
            self.landscape_clear(ret, flags.set(DoCommandFlag::Auto), tile2);
            if ret.failed() {
                cost.take(ret);
                return false;
            }
            if add_cost {
                cost.add_cost(ret.get_cost());
            }
            true
        });
        if !done {
            return;
        }

        if flags.test(DoCommandFlag::Execute) {
            let depot = (self.rail.new_depot)(tile.base());
            let current_company = self.current_company();

            let mut new_water_infra = 2 * LOCK_DEPOT_TILE_FACTOR;
            /* Update infrastructure counts after the tile clears earlier.
             * Clearing object tiles may result in water tiles which are already accounted for in the water infrastructure total.
             * See: MakeWaterKeepingClass() */
            if wc1 == WaterClass::Canal
                && !(world.has_tile_water_class(tile)
                    && world.get_water_class(tile) == WaterClass::Canal
                    && world.is_tile_owner(tile, current_company))
            {
                new_water_infra += 1;
            }
            if wc2 == WaterClass::Canal
                && !(world.has_tile_water_class(tile2)
                    && world.get_water_class(tile2) == WaterClass::Canal
                    && world.is_tile_owner(tile2, current_company))
            {
                new_water_infra += 1;
            }

            self.add_water_infrastructure(current_company, new_water_infra);
            self.dirty_company_infrastructure_windows(current_company);

            (self.a.make_depot)(
                tile.base(),
                current_company.base(),
                depot.index.base(),
                DepotPart::North,
                axis,
                wc1,
            );
            (self.a.make_depot)(
                tile2.base(),
                current_company.base(),
                depot.index.base(),
                DepotPart::South,
                axis,
                wc2,
            );
            self.check_for_docking_tile(tile);
            self.check_for_docking_tile(tile2);
            self.mark_tile_dirty_by_tile(tile);
            self.mark_tile_dirty_by_tile(tile2);
            (self.rail.depot_name)(depot.depot);
            w::hit(w::WATER_CMD_DEPOT);
        }
    }

    /// `RemoveShipDepot`.
    fn remove_ship_depot(&self, cost: Cost<'_>, tile: TileIndex, flags: DoCommandFlags) {
        let world = &self.world;
        if !world.is_ship_depot(tile) {
            return cmd_error(cost);
        }

        let done = self.with_cost(|ret| {
            self.check_tile_ownership(ret, tile);
            if ret.failed() {
                cost.take(ret);
                return false;
            }

            let tile2 = world.get_other_ship_depot_tile(tile);

            /* do not check for ship on tile when company goes bankrupt */
            if !flags.test(DoCommandFlag::Bankrupt) {
                self.ensure_no_vehicle_on_ground(ret, tile);
                if ret.succeeded() {
                    self.ensure_no_vehicle_on_ground(ret, tile2);
                }
                if ret.failed() {
                    cost.take(ret);
                    return false;
                }
            }

            let do_clear = flags.test(DoCommandFlag::ForceClearTile);

            if flags.test(DoCommandFlag::Execute) {
                (self.rail.delete_depot)(tile.base());

                if let Some(c) = self.company_get_if_valid(world.owner(tile)) {
                    let infrastructure = self.infrastructure(&c);
                    Self::add_water(infrastructure, (2 * LOCK_DEPOT_TILE_FACTOR).wrapping_neg());
                    if do_clear && world.get_water_class(tile) == WaterClass::Canal {
                        Self::add_water(infrastructure, u32::MAX);
                    }
                    self.dirty_company_infrastructure_windows(c.index);
                }

                if !do_clear {
                    self.make_water_keeping_class(tile, world.owner(tile));
                }
                self.make_water_keeping_class(tile2, world.owner(tile2));
                w::hit(w::WATER_CMD_REMOVE_DEPOT);
                if do_clear {
                    w::hit(w::WATER_CMD_FORCE);
                }
            }
            true
        });
        if !done {
            return;
        }

        cost.set(crate::company::price(Price::PR_CLEAR_DEPOT_SHIP));
    }

    /// `DoBuildLock`: builds a lock. `tile` is the central tile of the lock and `dir` the
    /// uphill direction.
    #[allow(clippy::too_many_lines, reason = "the original's DoBuildLock body")]
    fn do_build_lock(
        &self,
        cost: Cost<'_>,
        tile: TileIndex,
        dir: DiagDirection,
        flags: DoCommandFlags,
    ) {
        let world = &self.world;
        cost.set(0);

        let delta = self.map().tile_offs_by_diag_dir(dir);
        let done = self.with_cost(|ret| {
            self.ensure_no_vehicle_on_ground(ret, tile);
            if ret.succeeded() {
                self.ensure_no_vehicle_on_ground(ret, tile + delta);
            }
            if ret.succeeded() {
                self.ensure_no_vehicle_on_ground(ret, tile - delta);
            }
            if ret.failed() {
                cost.take(ret);
                return None;
            }

            /* middle tile */
            let wc_middle = if world.has_tile_water_ground(tile) {
                world.get_water_class(tile)
            } else {
                WaterClass::Canal
            };
            self.landscape_clear(ret, flags, tile);
            if ret.failed() {
                cost.take(ret);
                return None;
            }
            cost.add_cost(ret.get_cost());

            /* lower tile */
            if !world.is_water_tile(tile - delta) {
                self.landscape_clear(ret, flags, tile - delta);
                if ret.failed() {
                    cost.take(ret);
                    return None;
                }
                cost.add_cost(ret.get_cost());
                cost.add_cost(crate::company::price(Price::PR_BUILD_CANAL));
            }
            if !world.tile_flat(tile - delta) {
                cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION);
                return None;
            }
            let wc_lower = if world.is_water_tile(tile - delta) {
                world.get_water_class(tile - delta)
            } else {
                WaterClass::Canal
            };

            /* upper tile */
            if !world.is_water_tile(tile + delta) {
                self.landscape_clear(ret, flags, tile + delta);
                if ret.failed() {
                    cost.take(ret);
                    return None;
                }
                cost.add_cost(ret.get_cost());
                cost.add_cost(crate::company::price(Price::PR_BUILD_CANAL));
            }
            if !world.tile_flat(tile + delta) {
                cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION);
                return None;
            }
            let wc_upper = if world.is_water_tile(tile + delta) {
                world.get_water_class(tile + delta)
            } else {
                WaterClass::Canal
            };
            Some((wc_middle, wc_lower, wc_upper))
        });
        let Some((wc_middle, wc_lower, wc_upper)) = done else {
            return;
        };

        let mut lock_part = LockPart::Middle;
        for t in [tile, tile - delta, tile + delta] {
            if world.is_bridge_above(t)
                && world.get_bridge_height(world.get_southern_bridge_end(t))
                    < world.tile_max_z(t)
                        + i32::from(get_lock_part_minimal_bridge_height(lock_part))
            {
                let height_diff = (world.tile_max_z(tile)
                    + i32::from(get_lock_part_minimal_bridge_height(lock_part))
                    - world.get_bridge_height(world.get_southern_bridge_end(t)))
                .wrapping_mul(TILE_HEIGHT_STEP);
                return self.command_cost_with_param(
                    cost,
                    STR_ERROR_BRIDGE_TOO_LOW_FOR_LOCK,
                    height_diff,
                );
            }
            lock_part = next_lock_part(lock_part);
        }

        if flags.test(DoCommandFlag::Execute) {
            /* Update company infrastructure counts. */
            if let Some(c) = self.company_get_if_valid(self.current_company()) {
                let infrastructure = self.infrastructure(&c);
                /* Counts for the water. */
                if !world.is_water_tile(tile - delta) {
                    Self::add_water(infrastructure, 1);
                }
                if !world.is_water_tile(tile + delta) {
                    Self::add_water(infrastructure, 1);
                }
                /* Count for the lock itself. */
                Self::add_water(infrastructure, 3 * LOCK_DEPOT_TILE_FACTOR); // Lock is three tiles.
                self.dirty_company_infrastructure_windows(self.current_company());
            }

            (self.a.make_lock)(
                tile.base(),
                self.current_company().base(),
                dir,
                wc_lower,
                wc_upper,
                wc_middle,
            );
            self.check_for_docking_tile(tile - delta);
            self.check_for_docking_tile(tile + delta);
            self.mark_tile_dirty_by_tile(tile);
            self.mark_tile_dirty_by_tile(tile - delta);
            self.mark_tile_dirty_by_tile(tile + delta);
            self.flood()
                .mark_canals_and_rivers_around_dirty(tile - delta);
            self.flood()
                .mark_canals_and_rivers_around_dirty(tile + delta);
            self.water
                .invalidate_water_region(self.shared, tile - delta);
            self.water
                .invalidate_water_region(self.shared, tile + delta);
            w::hit(w::WATER_CMD_LOCK);
        }
        cost.add_cost(crate::company::price(Price::PR_BUILD_LOCK));
    }

    /// `RemoveLock`: remove a lock. `tile` is the central tile of the lock.
    fn remove_lock(&self, cost: Cost<'_>, tile: TileIndex, flags: DoCommandFlags) {
        let world = &self.world;
        let done = self.with_cost(|ret| {
            if world.owner(tile) != Owner::OWNER_NONE {
                self.check_tile_ownership(ret, tile);
                if ret.failed() {
                    cost.take(ret);
                    return false;
                }
            }

            let delta = self
                .map()
                .tile_offs_by_diag_dir(world.get_lock_direction(tile));

            /* make sure no vehicle is on the tile. */
            self.ensure_no_vehicle_on_ground(ret, tile);
            if ret.succeeded() {
                self.ensure_no_vehicle_on_ground(ret, tile + delta);
            }
            if ret.succeeded() {
                self.ensure_no_vehicle_on_ground(ret, tile - delta);
            }
            if ret.failed() {
                cost.take(ret);
                return false;
            }

            if flags.test(DoCommandFlag::Execute) {
                /* Remove middle part from company infrastructure count. */
                if let Some(c) = self.company_get_if_valid(world.owner(tile)) {
                    Self::add_water(
                        self.infrastructure(&c),
                        (3 * LOCK_DEPOT_TILE_FACTOR).wrapping_neg(),
                    ); // three parts of the lock.
                    self.dirty_company_infrastructure_windows(c.index);
                }

                if world.get_water_class(tile) == WaterClass::River {
                    self.make_river(tile, self.random());
                } else {
                    self.do_clear_square(tile);
                    self.flood().clear_neighbour_non_flooding_states(tile);
                }
                self.make_water_keeping_class(tile + delta, world.owner(tile + delta));
                self.make_water_keeping_class(tile - delta, world.owner(tile - delta));
                self.flood().mark_canals_and_rivers_around_dirty(tile);
                self.flood()
                    .mark_canals_and_rivers_around_dirty(tile - delta);
                self.flood()
                    .mark_canals_and_rivers_around_dirty(tile + delta);
                w::hit(w::WATER_CMD_REMOVE_LOCK);
            }
            true
        });
        if !done {
            return;
        }

        cost.set(crate::company::price(Price::PR_CLEAR_LOCK));
    }

    /// `CmdBuildLock`: builds a lock.
    fn cmd_build_lock(&self, cost: Cost<'_>, flags: DoCommandFlags, args: CmdBuildLock) {
        let CmdBuildLock { tile } = args;
        let dir = get_inclined_slope_direction(self.world.tile_slope(tile));
        if dir == DiagDirection::INVALID_DIAGDIR {
            return cost.error(STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION);
        }

        let lower_tile = self.map().tile_add_by_diag_dir(tile, reverse_diag_dir(dir));

        /* If freeform edges are disabled, don't allow building on edge tiles. */
        if !self.freeform_edges() && self.is_edge_tile(lower_tile) {
            return cost.error(STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP);
        }

        self.do_build_lock(cost, tile, dir, flags);
    }

    /// `MakeRiverAndModifyDesertZoneAround`: make a river tile and remove desert directly
    /// around it.
    fn make_river_and_modify_desert_zone_around(&self, tile: TileIndex) {
        self.make_river(tile, self.random());
        self.mark_tile_dirty_by_tile(tile);

        /* Remove desert directly around the river tile. */
        for t in spiral_tile_sequence(&self.world, tile, RIVER_OFFSET_DESERT_DISTANCE) {
            if self.get_tropic_zone(t) == TropicZone::TROPICZONE_DESERT {
                self.set_tropic_zone(t, TropicZone::TROPICZONE_NORMAL);
                w::hit(w::WATER_CMD_DESERT);
            }
        }
    }

    /// `CmdBuildCanal`: build a piece of canal.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "MakeCanal takes Random() as uint8_t random_bits"
    )]
    fn cmd_build_canal(&self, cost: Cost<'_>, flags: DoCommandFlags, args: CmdBuildCanal) {
        let CmdBuildCanal {
            tile,
            start_tile,
            wc,
            diagonal,
        } = args;
        let world = &self.world;
        let size = self.shared.map_size();
        if start_tile >= size || !is_valid_water_class(wc) {
            return cmd_error(cost);
        }

        /* Outside of the editor you can only build canals, not oceans */
        if wc != WaterClass::Canal && !Self::game_mode_editor() {
            return cmd_error(cost);
        }

        cost.set(0);

        let map = self.map();
        let mut iter = TileIterator::create(map, size, tile, start_tile, diagonal);
        while iter.tile() != TileIndex::INVALID_TILE {
            let current_tile = iter.tile();
            let failed = self.with_cost(|ret| {
                let slope = world.tile_slope(current_tile);
                if slope != Slope::SLOPE_FLAT
                    && (wc != WaterClass::River || !is_inclined_slope(slope))
                {
                    cost.error(STR_ERROR_FLAT_LAND_REQUIRED);
                    return true;
                }

                let water = world.is_water_tile(current_tile);

                /* Outside the editor, prevent building canals over your own or OWNER_NONE owned canals */
                if water
                    && world.is_canal(current_tile)
                    && !Self::game_mode_editor()
                    && (world.is_tile_owner(current_tile, self.current_company())
                        || world.is_tile_owner(current_tile, Owner::OWNER_NONE))
                {
                    w::hit(w::WATER_CMD_SKIP);
                    return false;
                }

                self.landscape_clear(ret, flags, current_tile);
                if ret.failed() {
                    cost.take(ret);
                    return true;
                }

                if !water {
                    cost.add_cost(ret.get_cost());
                }

                if flags.test(DoCommandFlag::Execute) {
                    if world.is_tile_type(current_tile, TileType::MP_WATER)
                        && world.is_canal(current_tile)
                    {
                        let owner = world.owner(current_tile);
                        if self.company_is_valid_id(owner) {
                            self.add_water_infrastructure(owner, u32::MAX);
                            self.dirty_company_infrastructure_windows(owner);
                        }
                    }

                    match wc {
                        WaterClass::River => {
                            self.make_river(current_tile, self.random());
                            if Self::game_mode_editor() {
                                /* Remove desert directly around the river tile. */
                                for t in spiral_tile_sequence(&self.world, current_tile, RIVER_OFFSET_DESERT_DISTANCE) {
                                    if self.get_tropic_zone(t) == TropicZone::TROPICZONE_DESERT {
                                        self.set_tropic_zone(t, TropicZone::TROPICZONE_NORMAL);
                                        w::hit(w::WATER_CMD_DESERT);
                                    }
                                }
                            }
                        }

                        WaterClass::Sea if tile_height_in(world, current_tile) == 0 => {
                            self.world
                                .make_sea(current_tile, || self.freeform_edges());
                        }

                        _ => {
                            self.world.make_canal(
                                current_tile,
                                self.current_company(),
                                self.random() as u8,
                                || self.freeform_edges(),
                            );
                            if self.company_is_valid_id(self.current_company()) {
                                self.add_water_infrastructure(self.current_company(), 1);
                                self.dirty_company_infrastructure_windows(self.current_company());
                            }
                        }
                    }
                    self.mark_tile_dirty_by_tile(current_tile);
                    self.flood().mark_canals_and_rivers_around_dirty(current_tile);
                    self.check_for_docking_tile(current_tile);
                    w::hit(w::WATER_CMD_CANAL);
                }

                cost.add_cost(crate::company::price(Price::PR_BUILD_CANAL));
                false
            });
            if failed {
                return;
            }
            iter.advance(map, size);
        }

        if cost.get_cost() == 0 {
            cost.error(STR_ERROR_ALREADY_BUILT);
        }
    }

    /// `ClearTile_Water`.
    fn clear_tile_water(&self, cost: Cost<'_>, tile: TileIndex, flags: DoCommandFlags) {
        let world = &self.world;
        match world.get_water_tile_type(tile) {
            WaterTileType::Clear => {
                if flags.test(DoCommandFlag::NoWater) {
                    return cost.error(STR_ERROR_CAN_T_BUILD_ON_WATER);
                }

                let base_cost = if world.is_canal(tile) {
                    crate::company::price(Price::PR_CLEAR_CANAL)
                } else {
                    crate::company::price(Price::PR_CLEAR_WATER)
                };
                /* Make sure freeform edges are allowed or it's not an edge tile. */
                if !self.freeform_edges() && self.is_edge_tile(tile) {
                    return cost.error(STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP);
                }

                let done = self.with_cost(|ret| {
                    /* Make sure no vehicle is on the tile */
                    self.ensure_no_vehicle_on_ground(ret, tile);
                    if ret.failed() {
                        cost.take(ret);
                        return false;
                    }

                    let owner = world.owner(tile);
                    if owner != Owner::OWNER_WATER && owner != Owner::OWNER_NONE {
                        self.check_tile_ownership(ret, tile);
                        if ret.failed() {
                            cost.take(ret);
                            return false;
                        }
                    }

                    if flags.test(DoCommandFlag::Execute) {
                        if world.is_canal(tile) && self.company_is_valid_id(owner) {
                            self.add_water_infrastructure(owner, u32::MAX);
                            self.dirty_company_infrastructure_windows(owner);
                        }
                        self.do_clear_square(tile);
                        self.flood().mark_canals_and_rivers_around_dirty(tile);
                        self.flood().clear_neighbour_non_flooding_states(tile);
                        w::hit(w::WATER_CMD_CLEAR);
                    }
                    true
                });
                if done {
                    cost.set(base_cost);
                }
            }

            WaterTileType::Coast => {
                let slope = world.tile_slope(tile);

                let done = self.with_cost(|ret| {
                    /* Make sure no vehicle is on the tile */
                    self.ensure_no_vehicle_on_ground(ret, tile);
                    if ret.failed() {
                        cost.take(ret);
                        return false;
                    }
                    true
                });
                if !done {
                    return;
                }

                if flags.test(DoCommandFlag::Execute) {
                    self.do_clear_square(tile);
                    self.flood().mark_canals_and_rivers_around_dirty(tile);
                    self.flood().clear_neighbour_non_flooding_states(tile);
                }
                if is_slope_with_one_corner_raised(slope) {
                    cost.set(crate::company::price(Price::PR_CLEAR_WATER));
                } else {
                    cost.set(crate::company::price(Price::PR_CLEAR_ROUGH));
                }
            }

            WaterTileType::Lock => {
                use TileIndexDiffC as D;
                #[rustfmt::skip]
                const LOCK_TOMIDDLE_OFFS: [[TileIndexDiffC; DiagDirection::DIAGDIR_END.to_underlying() as usize]; LockPart::End.to_underlying() as usize] = [
                    /*   NE       SE        SW      NW       */
                    [D { x: 0, y: 0 }, D { x: 0, y: 0 }, D { x: 0, y: 0 }, D { x: 0, y: 0 }], // LockPart::Middle
                    [D { x: -1, y: 0 }, D { x: 0, y: 1 }, D { x: 1, y: 0 }, D { x: 0, y: -1 }], // LockPart::Lower
                    [D { x: 1, y: 0 }, D { x: 0, y: -1 }, D { x: -1, y: 0 }, D { x: 0, y: 1 }], // LockPart::Upper
                ];

                if flags.test(DoCommandFlag::Auto) {
                    return cost.error(STR_ERROR_BUILDING_MUST_BE_DEMOLISHED);
                }
                if self.current_company() == Owner::OWNER_WATER {
                    return cmd_error(cost);
                }
                /* move to the middle tile.. */
                let offs = LOCK_TOMIDDLE_OFFS
                    [usize::from(world.get_lock_part(tile).to_underlying())]
                    [usize::from(world.get_lock_direction(tile).to_underlying())];
                self.remove_lock(cost, tile + self.map().to_tile_index_diff(offs), flags);
            }

            WaterTileType::Depot => {
                if flags.test(DoCommandFlag::Auto) {
                    return cost.error(STR_ERROR_BUILDING_MUST_BE_DEMOLISHED);
                }
                self.remove_ship_depot(cost, tile, flags);
            }

            _ => crate::services_assert::not_reached(),
        }
    }

    /// `ChangeTileOwner_Water`.
    fn change_tile_owner_water(&self, tile: TileIndex, old_owner: Owner, new_owner: Owner) {
        let world = &self.world;
        if !world.is_tile_owner(tile, old_owner) {
            return;
        }
        let old = CompanyGet::new(old_owner);
        let new = CompanyGet::new(new_owner);

        let is_lock_middle = world.is_lock(tile) && world.get_lock_part(tile) == LockPart::Middle;

        /* No need to dirty company windows here, we'll redraw the whole screen anyway. */
        if is_lock_middle {
            self.add_water_infrastructure_of(&old, (3 * LOCK_DEPOT_TILE_FACTOR).wrapping_neg()); // Lock has three parts.
        }
        if new_owner != Owner::INVALID_OWNER {
            if is_lock_middle {
                self.add_water_infrastructure_of(&new, 3 * LOCK_DEPOT_TILE_FACTOR); // Lock has three parts.
            }
            /* Only subtract from the old owner here if the new owner is valid,
             * otherwise we clear ship depots and canal water below. */
            if world.get_water_class(tile) == WaterClass::Canal && !is_lock_middle {
                self.add_water_infrastructure_of(&old, u32::MAX);
                self.add_water_infrastructure_of(&new, 1);
            }
            if world.is_ship_depot(tile) {
                self.add_water_infrastructure_of(&old, LOCK_DEPOT_TILE_FACTOR.wrapping_neg());
                self.add_water_infrastructure_of(&new, LOCK_DEPOT_TILE_FACTOR);
            }

            self.world.set_tile_owner(tile, new_owner);
            return;
        }

        /* Remove depot */
        if world.is_ship_depot(tile) {
            self.with_cost(|ret| {
                self.landscape_clear(
                    ret,
                    DoCommandFlags::from_element(DoCommandFlag::Execute)
                        .with(DoCommandFlags::from_element(DoCommandFlag::Bankrupt)),
                    tile,
                );
            });
        }

        /* Set owner of canals and locks ... and also canal under dock there was before.
         * Check if the new owner after removing depot isn't OWNER_WATER. */
        if world.is_tile_owner(tile, old_owner) {
            if world.get_water_class(tile) == WaterClass::Canal && !is_lock_middle {
                self.add_water_infrastructure_of(&old, u32::MAX);
            }
            self.world.set_tile_owner(tile, Owner::OWNER_NONE);
        }
        w::hit(w::WATER_CMD_OWNER);
    }

    /// `CheckBuildAbove_Water`.
    fn check_build_above_water(
        &self,
        cost: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        height: i32,
    ) {
        let world = &self.world;
        if world.is_water(tile) || world.is_coast(tile) {
            return cost.zero();
        }
        if world.is_lock(tile) {
            if world.tile_max_z(tile)
                + i32::from(get_lock_part_minimal_bridge_height(
                    world.get_lock_part(tile),
                ))
                <= height
            {
                return cost.zero();
            }
            let height_diff = (world.tile_max_z(tile)
                + i32::from(get_lock_part_minimal_bridge_height(
                    world.get_lock_part(tile),
                )))
            .wrapping_sub(height)
            .wrapping_mul(TILE_HEIGHT_STEP);
            return self.command_cost_with_param(
                cost,
                STR_ERROR_BRIDGE_TOO_LOW_FOR_LOCK,
                height_diff,
            );
        }
        self.landscape_clear(cost, flags, tile);
    }
}

/// `MakeRiverAndModifyDesertZoneAround`: make a river tile and remove desert directly
/// around it.
pub(crate) fn make_river_and_modify_desert_zone_around(s: &WaterCommandServices, tile: TileIndex) {
    Ctx::new(s).make_river_and_modify_desert_zone_around(tile);
}
/// `ClearTile_Water` into `cost`.
pub(crate) fn clear_tile_water(
    s: &WaterCommandServices,
    cost: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    let x = Ctx::new(s);
    x.clear_tile_water(x.c(cost), tile, flags);
}
/// `ChangeTileOwner_Water`.
pub(crate) fn change_tile_owner_water(
    s: &WaterCommandServices,
    tile: TileIndex,
    old_owner: Owner,
    new_owner: Owner,
) {
    Ctx::new(s).change_tile_owner_water(tile, old_owner, new_owner);
}
/// `TerraformTile_Water` into `cost`.
pub(crate) fn terraform_tile_water(
    s: &WaterCommandServices,
    cost: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    let x = Ctx::new(s);
    let cost = x.c(cost);
    /* Canals can't be terraformed */
    if x.world.is_water_tile(tile) && x.world.is_canal(tile) {
        return cost.error(STR_ERROR_MUST_DEMOLISH_CANAL_FIRST);
    }

    x.landscape_clear(cost, flags, tile);
}
/// `CheckBuildAbove_Water` into `cost`.
pub(crate) fn check_build_above_water(
    s: &WaterCommandServices,
    cost: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    height: i32,
) {
    let x = Ctx::new(s);
    x.check_build_above_water(x.c(cost), tile, flags, height);
}

// The exports below are the native facades' shims: each takes the command's parameters as
// base integers and builds the command's argument struct. Every entry shares the module's
// contract.

/// `CmdBuildShipDepot`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_build_depot(
    s: &WaterCommandServices,
    cost: *mut CommandCost,
    flags: u16,
    tile: u32,
    axis: Axis,
) {
    let x = Ctx::new(s);
    x.cmd_build_ship_depot(
        x.c(cost),
        DoCommandFlags::from_base(flags),
        CmdBuildShipDepot {
            tile: TileIndex::from_base(tile),
            axis,
        },
    );
}

/// `CmdBuildLock`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_build_lock(
    s: &WaterCommandServices,
    cost: *mut CommandCost,
    flags: u16,
    tile: u32,
) {
    let x = Ctx::new(s);
    x.cmd_build_lock(
        x.c(cost),
        DoCommandFlags::from_base(flags),
        CmdBuildLock {
            tile: TileIndex::from_base(tile),
        },
    );
}

/// `CmdBuildCanal`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_build_canal(
    s: &WaterCommandServices,
    cost: *mut CommandCost,
    flags: u16,
    tile: u32,
    start_tile: u32,
    wc: WaterClass,
    diagonal: bool,
) {
    let x = Ctx::new(s);
    x.cmd_build_canal(
        x.c(cost),
        DoCommandFlags::from_base(flags),
        CmdBuildCanal {
            tile: TileIndex::from_base(tile),
            start_tile: TileIndex::from_base(start_tile),
            wc,
            diagonal,
        },
    );
}

/// `MakeRiverAndModifyDesertZoneAround`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_make_river(s: &WaterCommandServices, tile: u32) {
    make_river_and_modify_desert_zone_around(s, TileIndex::from_base(tile));
}

/// `ClearTile_Water`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_clear(
    s: &WaterCommandServices,
    cost: *mut CommandCost,
    flags: u16,
    tile: u32,
) {
    clear_tile_water(
        s,
        cost,
        TileIndex::from_base(tile),
        DoCommandFlags::from_base(flags),
    );
}

/// `TerraformTile_Water`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_terraform(
    s: &WaterCommandServices,
    cost: *mut CommandCost,
    flags: u16,
    tile: u32,
) {
    terraform_tile_water(
        s,
        cost,
        TileIndex::from_base(tile),
        DoCommandFlags::from_base(flags),
    );
}

/// `CheckBuildAbove_Water`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_build_above(
    s: &WaterCommandServices,
    cost: *mut CommandCost,
    flags: u16,
    tile: u32,
    height: i32,
) {
    check_build_above_water(
        s,
        cost,
        TileIndex::from_base(tile),
        DoCommandFlags::from_base(flags),
        height,
    );
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDWaterCommandServices" ["common"] => WaterCommandServices {
        command,
        cost,
        make_depot,
        make_lock,
        rail,
        restoration,
        shared,
        water,
    };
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
        // CmdBuildShipDepot(flags, TileIndex tile, Axis axis)
        assert_eq!(
            packed(&CmdBuildShipDepot {
                tile: TileIndex::from_base(0x1413_1211),
                axis: crate::direction_type::Axis::from_underlying(0x15),
            }),
            [0x11, 0x12, 0x13, 0x14, 0x15]
        );
        // CmdBuildLock(flags, TileIndex tile)
        assert_eq!(
            packed(&CmdBuildLock {
                tile: TileIndex::from_base(0x1918_1716),
            }),
            [0x16, 0x17, 0x18, 0x19]
        );
        // CmdBuildCanal(flags, TileIndex tile, TileIndex start_tile, WaterClass wc, bool diagonal)
        assert_eq!(
            packed(&CmdBuildCanal {
                tile: TileIndex::from_base(0x1D1C_1B1A),
                start_tile: TileIndex::from_base(0x2120_1F1E),
                wc: crate::water_map::WaterClass::from_underlying(0x22),
                diagonal: false,
            }),
            [0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x00]
        );
    }
}
