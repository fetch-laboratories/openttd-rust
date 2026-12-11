/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The flooding half of `water_cmd.cpp`: `MakeWaterKeepingClass`, `TileLoop_Water` with
//! the flooding and drying of its neighbours, the flooding of vehicles, and the dirty and
//! non-flooding marks around a water tile. Map writers without a Rust port, the pools and
//! every `CommandCost` stay native; nested commands run under `command::with_cost` and may
//! reenter any owner.
//!
//! Every entry holds the game-state mutex and is given the water table, whose nested tables
//! are immutable and live for the process. Rust holds no reference to native state across a
//! call: map reads are field-sized loads through the entry's `map_func::World`, and the
//! vehicle hash is read for the next vehicle only after the flooding of the current one
//! returns.
use crate::company::CompanyRef;
use crate::company_base::CompanyInfrastructure;
use crate::company_type::{CompanyID, Owner};
use crate::direction_func::reverse_dir;
use crate::direction_type::{DiagDirection, Direction, Directions};
use crate::effect::create_effect_vehicle_rel;
use crate::effectvehicle_func::EffectVehicleType;
use crate::ground::{ClearServices, RailServices, Witness, hit};
use crate::map_func::{World, tile_index_diff_c_by_dir};
use crate::news_func::add_tile_news_item;
use crate::news_type::NewsType;
use crate::rail_map::RailGroundType;
use crate::script_event_types::{CrashReason, ScriptEvent};
use crate::services::{CommandCostServices, CommandServices, Services};
use crate::slope_func::{get_inclined_slope_direction, is_slope_with_one_corner_raised};
use crate::slope_type::Slope;
use crate::sound_type::{SoundFx, SoundID};
use crate::station_type::StationID;
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::STR_NEWS_DISASTER_FLOOD_VEHICLE;
use crate::tile_type::{TileIndex, TileType};
use crate::track_type::TrackBits;
use crate::tree_map::{TreeGround, get_tree_ground};
use crate::vehicle::{VehicleRef, VehicleServices};
use crate::vehicle_base::VehState;
use crate::vehicle_func::vehicles_on_tile;
use crate::vehicle_type::VehicleType;
use crate::water_map::{WaterClass, is_non_flooding_water_tile};
use crate::witness as w;

/// `RIVER_OFFSET_DESERT_DISTANCE`: diameter of the non-desert search around a river tile.
pub const RIVER_OFFSET_DESERT_DISTANCE: u32 = 5;

/// The native leaves and tables of the flooding bodies.
#[repr(C)]
pub struct WaterServices {
    /// The aircraft table, for `Aircraft::Crash` and `AirportFTAClass::delta_z`.
    pub aircraft: *const crate::aircraft::Leaves,
    /// The clear map leaves, for `MakeClear`.
    pub clear: *const ClearServices,
    /// The command table, for `Command<CMD_LANDSCAPE_CLEAR>::Do` and
    /// `DirtyCompanyInfrastructureWindows`.
    pub commands: *const CommandServices,
    /// The company table, for `_current_company`'s backups and `Company::GetIfValid`.
    pub company: *const crate::company::Services,
    /// The command result table.
    pub cost: *const CommandCostServices,
    /// `MakeSea`.
    pub make_sea: extern "C" fn(u32),
    /// The rail map leaves, for `SetRailGroundType`.
    pub rail: *const RailServices,
    /// The rail command table, for `FloodHalftile`.
    pub rail_commands: *const crate::rail_cmd::RailCommandServices,
    /// The road vehicle table, for `RoadVehicle::Crash`.
    pub road: *const crate::road::Leaves,
    /// `SetNonFloodingWaterTile`.
    pub set_non_flooding: extern "C" fn(u32, bool),
    /// `SetTreeGroundDensity`.
    pub set_tree_ground: extern "C" fn(u32, TreeGround, u32),
    /// The signal update context, for `UpdateSignalsInBuffer`.
    pub signal_context: extern "C" fn() -> crate::signal::Context,
    /// The train table, for `Train::Crash`.
    pub train: *const crate::train::Leaves,
    /// The vehicle table, for `SndPlayVehicleFx` and `Vehicle::index`.
    pub vehicles: *const VehicleServices,
    /// The current map's water region owner.
    pub water_regions: extern "C" fn() -> *mut crate::water_regions::Regions,
}

/// The nested tables of the water table, each immutable and live for the process.
#[allow(
    unsafe_code,
    reason = "the water table's nested process-lifetime tables and the water region owner"
)]
impl WaterServices {
    fn rail(&self) -> &RailServices {
        // SAFETY: the native table names its immutable process-lifetime tables.
        unsafe { &*self.rail }
    }
    fn clear(&self) -> &ClearServices {
        // SAFETY: as `rail`.
        unsafe { &*self.clear }
    }
    fn vehicles(&self) -> &VehicleServices {
        // SAFETY: as `rail`.
        unsafe { &*self.vehicles }
    }
    fn commands(&self) -> &CommandServices {
        // SAFETY: as `rail`.
        unsafe { &*self.commands }
    }
    fn cost(&self) -> &CommandCostServices {
        // SAFETY: as `rail`.
        unsafe { &*self.cost }
    }
    fn company(&self) -> &crate::company::Services {
        // SAFETY: as `rail`.
        unsafe { &*self.company }
    }
    fn rail_commands(&self) -> &crate::rail_cmd::RailCommandServices {
        // SAFETY: as `rail`.
        unsafe { &*self.rail_commands }
    }
    fn train(&self) -> &crate::train::Leaves {
        // SAFETY: as `rail`.
        unsafe { &*self.train }
    }
    fn road(&self) -> &crate::road::Leaves {
        // SAFETY: as `rail`.
        unsafe { &*self.road }
    }
    fn aircraft(&self) -> &crate::aircraft::Leaves {
        // SAFETY: as `rail`.
        unsafe { &*self.aircraft }
    }
    /// `InvalidateWaterRegion`.
    pub(crate) fn invalidate_water_region(&self, s: &Services, tile: TileIndex) {
        let regions = (self.water_regions)();
        // SAFETY: the service returns the current map's region owner, exclusively for this
        // call.
        crate::water_regions::invalidate_water_region(unsafe { &mut *regions }, s, tile);
    }
    /// `Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, tile).Succeeded()`.
    fn landscape_clear_succeeded(&self, tile: TileIndex) -> bool {
        // SAFETY: the result lives only for the synchronous command.
        unsafe {
            crate::command::with_cost(self.cost(), |ret| {
                crate::landscape_cmd::clear_command(
                    self.commands(),
                    ret.0,
                    tile,
                    crate::command_type::DoCommandFlags::from_element(
                        crate::command_type::DoCommandFlag::Execute,
                    ),
                );
                ret.ok()
            })
        }
    }
    /// `st->airport`, the airport tile area of the live station `st`.
    fn airport_area(s: &Services, st: *mut crate::station::Station) -> crate::tilearea::TileArea {
        // SAFETY: the getter lends the process-lifetime station table.
        unsafe { &*(s.station_commands)() }.airport(st.cast())
    }
    /// `CheckPossibleDocking(tile)`.
    fn check_possible_docking(s: &Services, tile: TileIndex) {
        // SAFETY: the getter lends the process-lifetime station table; docking runs
        // synchronously and borrows no water state.
        unsafe { crate::station_cmd::check_possible_docking((s.station_commands)(), tile) };
    }
    /// `RoadVehicle::Crash(flooded)` of the live road vehicle `v`, through its road owner.
    fn road_crash(&self, v: VehicleRef, flooded: bool) -> u32 {
        // SAFETY: `v` is a live road vehicle and its record names its road owner.
        unsafe { crate::road::crash(self.road(), v, v.road(), flooded) }
    }
    /// `CheckForDockingTile(tile)`.
    fn check_for_docking_tile(s: &Services, tile: TileIndex) {
        // SAFETY: the getter lends the process-lifetime station table; docking runs
        // synchronously and borrows no water state.
        unsafe { crate::station_cmd::check_for_docking_tile((s.station_commands)(), tile) };
    }
    /// `c->infrastructure.water += delta` of the live company `c`.
    fn add_water_infrastructure(&self, c: &CompanyRef, delta: u32) {
        // SAFETY: the company is live and serialized; one field-sized update.
        unsafe {
            CompanyInfrastructure::add_water(c.infrastructure(self.company().identity), delta);
        };
    }
}

/// Native packed-map leaves of the restored water classes.
#[repr(C)]
pub struct RestorationServices {
    /// `MakeCanal(tile, owner, random_bits)`.
    pub make_canal: extern "C" fn(u32, u8, u8),
    /// `MakeRiver(tile, random_bits)`.
    pub make_river: extern "C" fn(u32, u8),
}

/// `MakeWaterKeepingClass`: makes a tile canal or water depending on the surroundings.
#[allow(
    clippy::cast_possible_truncation,
    reason = "MakeCanal and MakeRiver take Random() as uint8_t random_bits"
)]
pub(crate) fn make_water_keeping_class(
    s: &Services,
    water: &WaterServices,
    r: &RestorationServices,
    tile: TileIndex,
    o: Owner,
) {
    let world = World::new(s);
    let mut wc = world.get_water_class(tile);

    /* Autoslope might turn an originally canal or river tile into land */
    let (slope, z) = world.tile_slope_z(tile);

    if slope != Slope::SLOPE_FLAT {
        if wc == WaterClass::Canal {
            /* If we clear the canal, we have to remove it from the infrastructure count as well. */
            if let Some(c) = CompanyRef::get_if_valid(water.company().identity, o) {
                water.add_water_infrastructure(&c, u32::MAX);
                (water.commands().infrastructure_dirty)(c.index.base());
            }
            /* Sloped canals are locks and no natural water remains whatever the slope direction */
            wc = WaterClass::Invalid;
        }

        /* Only river water should be restored on appropriate slopes. Other water would be invalid on slopes */
        if wc != WaterClass::River
            || get_inclined_slope_direction(slope) == DiagDirection::INVALID_DIAGDIR
        {
            wc = WaterClass::Invalid;
        }
    }

    if wc == WaterClass::Sea && z > 0 {
        /* Update company infrastructure count. */
        if let Some(c) = CompanyRef::get_if_valid(water.company().identity, o) {
            water.add_water_infrastructure(&c, 1);
            (water.commands().infrastructure_dirty)(c.index.base());
        }

        wc = WaterClass::Canal;
    }

    /* Zero map array and terminate animation */
    crate::ground::do_clear_square(tile, s);

    /* Maybe change to water */
    match wc {
        WaterClass::Sea => (water.make_sea)(tile.base()),
        WaterClass::Canal => (r.make_canal)(tile.base(), o.base(), s.random() as u8),
        WaterClass::River => (r.make_river)(tile.base(), s.random() as u8),
        _ => {}
    }

    if wc != WaterClass::Invalid {
        WaterServices::check_for_docking_tile(s, tile);
    }
    (s.mark_dirty)(tile.base());
    w::hit(w::WATER_CMD_RESTORE);
}

/// `MakeWaterKeepingClass(tile, owner)` for the native facade.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_restore(
    tile: u32,
    owner: u8,
    s: &Services,
    water: &WaterServices,
    r: &RestorationServices,
) {
    make_water_keeping_class(
        s,
        water,
        r,
        TileIndex::from_base(tile),
        CompanyID::from_base(owner),
    );
}

/// The directions of `_flood_from_dirs`' initializer lists.
const fn directions(elements: &[Direction]) -> Directions {
    let mut set = Directions::EMPTY;
    let mut i = 0;
    while i < elements.len() {
        set = set.with(Directions::from_element(elements[i]));
        i += 1;
    }
    set
}

/// `_flood_from_dirs`: describes from which directions a specific slope can be flooded (if
/// the tile is floodable at all).
pub(crate) const FLOOD_FROM_DIRS: [Directions; 15] = [
    directions(&[
        Direction::DIR_NW,
        Direction::DIR_SW,
        Direction::DIR_SE,
        Direction::DIR_NE,
    ]), // SLOPE_FLAT
    directions(&[Direction::DIR_NE, Direction::DIR_SE]), // SLOPE_W
    directions(&[Direction::DIR_NW, Direction::DIR_NE]), // SLOPE_S
    directions(&[Direction::DIR_NE]),                    // SLOPE_SW
    directions(&[Direction::DIR_NW, Direction::DIR_SW]), // SLOPE_E
    directions(&[]),                                     // SLOPE_EW
    directions(&[Direction::DIR_NW]),                    // SLOPE_SE
    directions(&[Direction::DIR_N, Direction::DIR_NW, Direction::DIR_NE]), // SLOPE_WSE, SLOPE_STEEP_S
    directions(&[Direction::DIR_SW, Direction::DIR_SE]),                   // SLOPE_N
    directions(&[Direction::DIR_SE]),                                      // SLOPE_NW
    directions(&[]),                                                       // SLOPE_NS
    directions(&[Direction::DIR_E, Direction::DIR_NE, Direction::DIR_SE]), // SLOPE_NWS, SLOPE_STEEP_W
    directions(&[Direction::DIR_SW]),                                      // SLOPE_NE
    directions(&[Direction::DIR_S, Direction::DIR_SW, Direction::DIR_SE]), // SLOPE_ENW, SLOPE_STEEP_N
    directions(&[Direction::DIR_W, Direction::DIR_SW, Direction::DIR_NW]), // SLOPE_SEN, SLOPE_STEEP_E
];

/// `for (Direction dir = DIR_BEGIN; dir < DIR_END; dir++)`.
fn all_directions() -> impl Iterator<Item = Direction> {
    Direction::range(Direction::DIR_BEGIN, Direction::DIR_END)
}

/// `GetFloodingBehaviour`: returns the behaviour of a tile during flooding. Always inlined:
/// the tile loop calls it for each drying neighbour.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_flooding_behaviour(world: &World<'_>, tile: TileIndex) -> FloodingBehaviour {
    /* FLOOD_ACTIVE:  'single-corner-raised'-coast, sea, sea-shipdepots, sea-buoys, sea-docks (water part), rail with flooded halftile, sea-water-industries, sea-oilrigs
     * FLOOD_DRYUP:   coast with more than one corner raised, coast with rail-track, coast with trees
     * FLOOD_PASSIVE: (not used)
     * FLOOD_NONE:    canals, rivers, everything else
     */
    match world.kind(tile) {
        TileType::MP_WATER if world.is_coast(tile) => {
            let tileh = world.tile_slope(tile);
            if is_slope_with_one_corner_raised(tileh) {
                FloodingBehaviour::FLOOD_ACTIVE
            } else {
                FloodingBehaviour::FLOOD_DRYUP
            }
        }
        TileType::MP_WATER | TileType::MP_STATION | TileType::MP_INDUSTRY | TileType::MP_OBJECT => {
            if world.get_water_class(tile) == WaterClass::Sea {
                FloodingBehaviour::FLOOD_ACTIVE
            } else {
                FloodingBehaviour::FLOOD_NONE
            }
        }

        TileType::MP_RAILWAY => {
            if world.get_rail_ground_type(tile) == RailGroundType::HalfTileWater {
                return if is_slope_with_one_corner_raised(world.tile_slope(tile)) {
                    FloodingBehaviour::FLOOD_ACTIVE
                } else {
                    FloodingBehaviour::FLOOD_DRYUP
                };
            }
            FloodingBehaviour::FLOOD_NONE
        }

        TileType::MP_TREES => {
            if world.asserted(|m| get_tree_ground(m, tile)) == TreeGround::TREE_GROUND_SHORE {
                FloodingBehaviour::FLOOD_DRYUP
            } else {
                FloodingBehaviour::FLOOD_NONE
            }
        }

        TileType::MP_VOID => FloodingBehaviour::FLOOD_ACTIVE,

        _ => FloodingBehaviour::FLOOD_NONE,
    }
}

/// One flooding entry: the caller's map descriptor and the water table.
pub(crate) struct Flood<'a> {
    world: &'a World<'a>,
    water: &'a WaterServices,
}

impl<'a> Flood<'a> {
    /// The entry's context over `world` and the water table.
    pub(crate) fn new(world: &'a World<'a>, water: &'a WaterServices) -> Self {
        Self { world, water }
    }
    fn shared(&self) -> &'a Services {
        self.world.shared
    }
    /// The native assertion of the shared header helpers.
    fn check(&self) -> impl Fn(bool) + Copy + '_ {
        move |ok| self.world.check(ok)
    }
    /// `MarkTileDirtyByTile`.
    fn mark_tile_dirty_by_tile(&self, tile: TileIndex) {
        (self.shared().mark_dirty)(tile.base());
    }
    /// `Backup<CompanyID> cur_company(_current_company, company)`: the company it saved.
    fn backup_current_company(&self, company: CompanyID) -> CompanyID {
        let saved = CompanyID::from_base((self.shared().current_company)());
        (self.water.company().finance.set_current_company)(company.base());
        saved
    }
    /// `cur_company.Restore()`.
    fn restore_current_company(&self, saved: CompanyID) {
        (self.water.company().finance.set_current_company)(saved.base());
    }

    /// `MarkTileDirtyIfCanalOrRiver`: marks tile dirty if it is a canal or river tile.
    /// Called to avoid glitches when flooding tiles next to canal tile.
    fn mark_tile_dirty_if_canal_or_river(&self, tile: TileIndex) {
        if self.world.is_valid_tile(tile)
            && self.world.is_tile_type(tile, TileType::MP_WATER)
            && (self.world.is_canal(tile) || self.world.is_river(tile))
        {
            self.mark_tile_dirty_by_tile(tile);
        }
    }

    /// `MarkCanalsAndRiversAroundDirty`: marks the tiles around a tile as dirty, if they are
    /// canals or rivers.
    pub(crate) fn mark_canals_and_rivers_around_dirty(&self, tile: TileIndex) {
        for dir in all_directions() {
            self.mark_tile_dirty_if_canal_or_river(
                tile + self.world.dimensions.tile_offs_by_dir(dir, self.check()),
            );
        }
    }

    /// `ClearNeighbourNonFloodingStates`: clear non-flooding state of the tiles around a
    /// tile.
    pub(crate) fn clear_neighbour_non_flooding_states(&self, tile: TileIndex) {
        for dir in all_directions() {
            let dest = tile + self.world.dimensions.tile_offs_by_dir(dir, self.check());
            if self.world.is_valid_tile(dest) && self.world.is_tile_type(dest, TileType::MP_WATER) {
                (self.water.set_non_flooding)(dest.base(), false);
                hit(Witness::Wakeup);
            }
        }
    }

    /// `FloodVehicle`: handle the flooding of a vehicle. This sets the vehicle state to
    /// crashed, creates a newsitem and dirties the necessary windows. `crash` is the body
    /// `v->Crash(flooded)` reaches for the vehicle's type.
    fn flood_vehicle(&self, v: VehicleRef, crash: impl FnOnce(bool) -> u32) {
        let victims = crash(true);

        let newgrf = self.water.vehicles().newgrf();
        crate::ai::new_event(
            v.owner(),
            &ScriptEvent::vehicle_crashed(
                v.index(newgrf),
                v.tile(),
                CrashReason::CRASH_FLOODED,
                victims,
                v.owner(),
            ),
        );
        crate::game::new_event(&ScriptEvent::vehicle_crashed(
            v.index(newgrf),
            v.tile(),
            CrashReason::CRASH_FLOODED,
            victims,
            v.owner(),
        ));
        add_tile_news_item(
            &get_encoded_string(
                STR_NEWS_DISASTER_FLOOD_VEHICLE,
                &[Integer(u64::from(victims))],
            ),
            NewsType::Accident,
            v.tile(),
            StationID::INVALID,
        );
        let _ = create_effect_vehicle_rel(v, 4, 4, 8, EffectVehicleType::EV_EXPLOSION_LARGE);
        if (self.shared().disaster_sound)() {
            (self.water.vehicles().play_sound)(v, SoundID::from(SoundFx::SND_12_EXPLOSION).base());
        }
        hit(Witness::VehicleCrash);
    }

    /// `FloodVehicleProc`: flood a vehicle if we are allowed to flood it, i.e. when it is on
    /// the ground. `z` is the z of level to flood.
    fn flood_vehicle_proc(&self, v: VehicleRef, z: i32) {
        if v.vehstatus().test(VehState::Crashed) {
            hit(Witness::CrashedSkip);
            return;
        }

        match v.vehicle_type() {
            VehicleType::VEH_AIRCRAFT => {
                if !self.world.is_airport_tile(v.tile()) || self.world.tile_max_z(v.tile()) != 0 {
                    return;
                }
                if v.subtype() == crate::aircraft::AircraftSubType::AIR_SHADOW.to_underlying() {
                    return;
                }

                /* We compare v->z_pos against delta_z + 1 because the shadow
                 * is at delta_z and the actual aircraft at delta_z + 1. */
                let runtime = crate::newgrf_airport::runtime();
                let st = crate::station_map::station_get_by_tile(v.tile(), runtime);
                let airport = crate::station_base::station_airport_get_fta(st.cast(), runtime);
                if v.z_pos() != i32::from(self.water.aircraft().airport_delta_z(airport)) + 1 {
                    return;
                }

                self.flood_vehicle(v, |flooded| {
                    let newgrf = self.water.vehicles().newgrf();
                    crate::aircraft::crash(
                        self.water.aircraft(),
                        crate::aircraft::Vehicle::of(v, v.index(newgrf)),
                        flooded,
                    )
                });
            }

            kind @ (VehicleType::VEH_TRAIN | VehicleType::VEH_ROAD) => {
                if v.z_pos() > z {
                    return;
                }
                let first = v.first();
                if kind == VehicleType::VEH_TRAIN {
                    self.flood_vehicle(first, |flooded| {
                        crate::train::crash(
                            self.water.train(),
                            self.shared(),
                            crate::train::Handle::from_vehicle(first),
                            flooded,
                        )
                    });
                } else {
                    self.flood_vehicle(first, |flooded| self.water.road_crash(first, flooded));
                }
            }

            _ => {}
        }
    }

    /// `FloodVehiclesOnTile`. The vehicle hash is read for the next vehicle only after the
    /// flooding of the current one returns.
    fn flood_vehicles_on_tile(&self, tile: TileIndex, z: i32) {
        vehicles_on_tile(self.world.dimensions, tile, |v| {
            self.flood_vehicle_proc(v, z);
        });
    }

    /// `FloodVehicles`: finds a vehicle to flood. It does not find vehicles that are already
    /// crashed on bridges, i.e. flooded.
    fn flood_vehicles(&self, tile: TileIndex) {
        if self.world.is_airport_tile(tile) {
            let runtime = crate::newgrf_airport::runtime();
            let st = crate::station_map::station_get_by_tile(tile, runtime);
            let index = runtime.station_index(st.cast());
            for airport_tile in
                WaterServices::airport_area(self.shared(), st).tiles(self.world.dimensions)
            {
                if crate::station_base::tile_belongs_to_airport(self.world, index, airport_tile) {
                    hit(Witness::AirportMember);
                    self.flood_vehicles_on_tile(airport_tile, 0);
                }
            }

            /* No vehicle could be flooded on this airport anymore */
            return;
        }

        if !self.world.is_bridge_tile(tile) {
            self.flood_vehicles_on_tile(tile, 0);
            return;
        }

        let end = self.world.get_other_bridge_end(tile);
        let z = self.world.get_bridge_pixel_height(tile);

        hit(Witness::BridgeStart);
        self.flood_vehicles_on_tile(tile, z);
        hit(Witness::BridgeEnd);
        self.flood_vehicles_on_tile(end, z);
    }

    /// `DoFloodTile`: floods a tile.
    fn do_flood_tile(&self, target: TileIndex) {
        self.world
            .assert_with(|| !self.world.is_tile_type(target, TileType::MP_WATER));

        let mut flooded = false; // Will be set to true if something is changed.

        let cur_company = self.backup_current_company(Owner::WATER);

        let tileh = self.world.tile_slope(target);
        if tileh == Slope::SLOPE_FLAT {
            /* Flood vehicles */
            self.flood_vehicles(target);

            /* flood flat tile */
            if self.water.landscape_clear_succeeded(target) {
                (self.water.make_sea)(target.base());
                self.mark_tile_dirty_by_tile(target);
                flooded = true;
            }
        } else {
            /* make coast.. */
            match self.world.kind(target) {
                TileType::MP_RAILWAY => {
                    if self.world.is_plain_rail(target) {
                        self.flood_vehicles(target);
                        flooded =
                            crate::rail_cmd::flood_halftile(self.water.rail_commands(), target);
                    }
                }

                TileType::MP_TREES if !is_slope_with_one_corner_raised(tileh) => {
                    (self.water.set_tree_ground)(target.base(), TreeGround::TREE_GROUND_SHORE, 3);
                    self.mark_tile_dirty_by_tile(target);
                    flooded = true;
                }

                TileType::MP_TREES | TileType::MP_CLEAR => {
                    flooded = self.water.landscape_clear_succeeded(target);
                    if flooded {
                        (self.shared().make_shore)(target.base());
                        self.mark_tile_dirty_by_tile(target);
                    }
                }

                _ => {}
            }
        }

        if flooded {
            /* Mark surrounding canal tiles dirty too to avoid glitches */
            self.mark_canals_and_rivers_around_dirty(target);

            /* update signals if needed */
            crate::signal::acquire_context(self.water.signal_context).update_signals_in_buffer();

            WaterServices::check_possible_docking(self.shared(), target);
            self.water.invalidate_water_region(self.shared(), target);
            hit(Witness::FloodSuccess);
        } else {
            hit(Witness::FloodFail);
        }

        self.restore_current_company(cur_company);
    }

    /// `DoDryUp`: drys a tile up.
    fn do_dry_up(&self, tile: TileIndex) {
        let cur_company = self.backup_current_company(Owner::WATER);

        match self.world.kind(tile) {
            TileType::MP_RAILWAY => {
                self.world.assert_with(|| self.world.is_plain_rail(tile));
                self.world.assert_with(|| {
                    self.world.get_rail_ground_type(tile) == RailGroundType::HalfTileWater
                });

                let new_ground = match self.world.get_track_bits(tile) {
                    TrackBits::TRACK_BIT_UPPER => RailGroundType::FenceHoriz1,
                    TrackBits::TRACK_BIT_LOWER => RailGroundType::FenceHoriz2,
                    TrackBits::TRACK_BIT_LEFT => RailGroundType::FenceVert1,
                    TrackBits::TRACK_BIT_RIGHT => RailGroundType::FenceVert2,
                    _ => crate::services_assert::not_reached(),
                };
                (self.water.rail().set_ground)(tile.base(), new_ground);
                self.mark_tile_dirty_by_tile(tile);
                hit(Witness::DryRail);
            }

            TileType::MP_TREES => {
                (self.water.set_tree_ground)(tile.base(), TreeGround::TREE_GROUND_GRASS, 3);
                self.mark_tile_dirty_by_tile(tile);
                hit(Witness::DryTree);
            }

            TileType::MP_WATER => {
                self.world.assert_with(|| self.world.is_coast(tile));

                if self.water.landscape_clear_succeeded(tile) {
                    (self.water.clear().make_clear)(
                        tile.base(),
                        crate::clear_map::ClearGround::CLEAR_GRASS,
                        3,
                    );
                    self.mark_tile_dirty_by_tile(tile);
                    hit(Witness::DryCoast);
                }
            }

            _ => crate::services_assert::not_reached(),
        }

        self.restore_current_company(cur_company);
    }
}

/// `TileLoop_Water`: let a water tile flood its diagonal adjoining tiles, called from
/// `tunnelbridge_cmd`, and by `TileLoop_Industry()` and `TileLoop_Track()`.
///
/// `tile_type` is `GetTileType(tile)` and `ambient` the `AmbientSoundEffect` gate, each read
/// by a caller with no write, call or random draw between its read and this call. Always
/// inlined: the scheduler dispatches each water tile here.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn tile_loop_water(c: &Flood<'_>, tile: TileIndex, tile_type: TileType, ambient: bool) {
    if tile_type == TileType::MP_WATER {
        crate::newgrf_generic::ambient_sound_effect(ambient, tile);
        if c.world.asserted(|m| is_non_flooding_water_tile(m, tile)) {
            return;
        }
    }

    let map = c.world.dimensions;
    let size_y = c.world.size_y();
    match get_flooding_behaviour(c.world, tile) {
        FloodingBehaviour::FLOOD_ACTIVE => {
            let mut continue_flooding = false;
            for dir in all_directions() {
                let dest = map.add_tile_index_diff_c_wrap(
                    tile,
                    tile_index_diff_c_by_dir(dir, c.check()),
                    size_y,
                );
                /* Contrary to drying up, flooding does not consider MP_VOID tiles. */
                if !c.world.is_valid_tile(dest) {
                    continue;
                }
                /* do not try to flood water tiles - increases performance a lot */
                if c.world.is_tile_type(dest, TileType::MP_WATER) {
                    continue;
                }

                /* Buoys and docks cannot be flooded, and when removed turn into flooding water. */
                if c.world.is_tile_type(dest, TileType::MP_STATION)
                    && (c.world.is_buoy(dest) || c.world.is_dock(dest))
                {
                    continue;
                }

                /* This neighbour tile might be floodable later if the tile is cleared, so allow flooding to continue. */
                continue_flooding = true;

                /* TREE_GROUND_SHORE is the sign of a previous flood. */
                if c.world.is_tile_type(dest, TileType::MP_TREES)
                    && c.world.asserted(|m| get_tree_ground(m, dest))
                        == TreeGround::TREE_GROUND_SHORE
                {
                    continue;
                }

                let (slope_dest, z_dest) = crate::movement::get_foundation_slope(c.shared(), dest);
                if z_dest > 0 {
                    continue;
                }

                if !FLOOD_FROM_DIRS[usize::from(
                    (slope_dest & !Slope::SLOPE_HALFTILE_MASK & !Slope::SLOPE_STEEP)
                        .to_underlying(),
                )]
                .test(reverse_dir(dir, c.check()))
                {
                    continue;
                }

                c.do_flood_tile(dest);
            }
            if !continue_flooding && c.world.is_tile_type(tile, TileType::MP_WATER) {
                (c.water.set_non_flooding)(tile.base(), true);
            }
        }

        FloodingBehaviour::FLOOD_DRYUP => {
            let slope_here = crate::movement::get_foundation_slope(c.shared(), tile).0
                & !Slope::SLOPE_HALFTILE_MASK
                & !Slope::SLOPE_STEEP;
            let from = FLOOD_FROM_DIRS[usize::from(slope_here.to_underlying())];
            for dir in from.iter() {
                let dest = map.add_tile_index_diff_c_wrap(
                    tile,
                    tile_index_diff_c_by_dir(dir, c.check()),
                    size_y,
                );
                /* Contrary to flooding, drying up does consider MP_VOID tiles. */
                if dest == TileIndex::INVALID {
                    continue;
                }

                let dest_behaviour = get_flooding_behaviour(c.world, dest);
                if dest_behaviour == FloodingBehaviour::FLOOD_ACTIVE
                    || dest_behaviour == FloodingBehaviour::FLOOD_PASSIVE
                {
                    return;
                }
            }
            c.do_dry_up(tile);
        }

        _ => {}
    }
}

/// `TileLoop_Water(tile)` for a caller that has not read the tile's type: reads
/// `GetTileType(tile)` and, on a water tile, the `AmbientSoundEffect` gate.
pub(crate) fn tile_loop_water_at(c: &Flood<'_>, tile: TileIndex) {
    let tile_type = c.world.kind(tile);
    let ambient = tile_type == TileType::MP_WATER
        && crate::newgrf::has_grf_misc_bit(
            crate::newgrf_generic::services().global(),
            crate::newgrf::GrfMiscBit::AmbientSoundCallback,
        );
    tile_loop_water(c, tile, tile_type, ambient);
}

/// `TileLoop_Water` for the native facade.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_tile_loop(tile: u32, w: &WaterServices, s: &Services) {
    tile_loop_water_at(&Flood::new(&World::new(s), w), TileIndex::from_base(tile));
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDWaterGroundServices" ["landscape"] => WaterServices {
        aircraft,
        clear,
        commands,
        company,
        cost,
        make_sea,
        rail,
        rail_commands,
        road,
        set_non_flooding,
        set_tree_ground,
        signal_context,
        train,
        vehicles,
        water_regions,
    };
    "OpenTTDWaterRestorationServices" ["common"] => RestorationServices {
        make_canal,
        make_river,
    };
}

/// `CanalMaintenanceCost`: calculates the maintenance cost of a number of canal tiles.
///
/// Each factor reaches `Money`'s `operator*=(const int)`, so `num` and `1 + IntSqrt(num)`
/// pass through `int` before the saturating multiplication.
#[allow(
    clippy::cast_possible_wrap,
    reason = "OverflowSafeInt::operator*(uint)'s conversion of its factor to operator*=(const int)"
)]
pub(crate) fn canal_maintenance_cost(num: u32) -> i64 {
    // 6 bits scaling.
    crate::company::price(crate::economy_type::Price::PR_INFRASTRUCTURE_WATER)
        .saturating_mul(i64::from(num as i32))
        .saturating_mul(i64::from((1 + crate::math::int_sqrt(num)) as i32))
        >> 6
}

#[cfg(test)]
mod maintenance_tests {
    use super::canal_maintenance_cost;
    use crate::company::price;
    use crate::company::testing::set_price;
    use crate::economy_type::Price;

    /// `CanalMaintenanceCost` is `_price[PR_INFRASTRUCTURE_WATER]` times `num` and
    /// `1 + IntSqrt(num)`, shifted right by 6, in `Money`, worked out by hand: each factor
    /// passes through `OverflowSafeInt::operator*=(const int)`, so a `num` past `INT32_MAX`
    /// multiplies as its negative `int`, and a product past `Money`'s range saturates before
    /// the shift.
    #[test]
    fn canal_maintenance_cost_follows_the_original_formula() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let saved = price(Price::PR_INFRASTRUCTURE_WATER);
        let cost = |price: i64, num: u32| {
            set_price(Price::PR_INFRASTRUCTURE_WATER, price);
            canal_maintenance_cost(num)
        };
        // 1000 * 5 * (1 + 2) = 15,000; >> 6 = 234.
        assert_eq!(cost(1000, 5), 234);
        // `int(4,000,000,000)` is -294,967,296 and `IntSqrt` rounds to 63,246:
        // 3 * -294,967,296 * 63,247 = -55,967,389,710,336; >> 6 = -874,490,464,224.
        assert_eq!(cost(3, 4_000_000_000), -874_490_464_224);
        // Saturation at either end of `Money`, then the arithmetic shift.
        assert_eq!(cost(i64::MAX / 2, 3), i64::MAX >> 6);
        assert_eq!(cost(i64::MIN / 2, 3), i64::MIN >> 6);
        set_price(Price::PR_INFRASTRUCTURE_WATER, saved);
    }
}

#[cfg(test)]
pub(crate) fn fixture() -> WaterServices {
    extern "C" fn unused0<R>() -> R {
        panic!("unexpected water fixture service");
    }
    extern "C" fn unused1<A, R>(_: A) -> R {
        panic!("unexpected water fixture service");
    }
    extern "C" fn unused2<A, B, R>(_: A, _: B) -> R {
        panic!("unexpected water fixture service");
    }
    extern "C" fn unused3<A, B, C, R>(_: A, _: B, _: C) -> R {
        panic!("unexpected water fixture service");
    }
    WaterServices {
        rail: std::ptr::null(),
        clear: std::ptr::null(),
        vehicles: std::ptr::null(),
        commands: std::ptr::null(),
        cost: std::ptr::null(),
        company: std::ptr::null(),
        rail_commands: std::ptr::null(),
        train: std::ptr::null(),
        road: std::ptr::null(),
        aircraft: std::ptr::null(),
        signal_context: unused0,
        set_non_flooding: unused2,
        set_tree_ground: unused3,
        make_sea: unused1,
        water_regions: fixture_water_regions,
    }
}

/// The invalidation's `IsValidTile` reads the fixture map, so a fixture that
/// invalidates a valid tile reaches an owner for that map: one per thread,
/// replaced when the installed map's dimensions change.
#[cfg(test)]
#[allow(
    unsafe_code,
    reason = "the fixture statics of this thread's installed map"
)]
extern "C" fn fixture_water_regions() -> *mut crate::water_regions::Regions {
    use std::cell::Cell;
    thread_local! {
        static REGIONS: Cell<(u32, u32, *mut crate::water_regions::Regions)> =
            const { Cell::new((0, 0, std::ptr::null_mut())) };
    }
    // SAFETY: This thread's fixture statics address its installed map.
    let (allocation, map) = unsafe { (*crate::map_func::fixture::statics()).load() };
    let (size_x, size_y) = (map.size_x(), allocation.count / map.size_x());
    let (x, y, regions) = REGIONS.get();
    if !regions.is_null() && (x, y) == (size_x, size_y) {
        return regions;
    }
    // A replaced owner is leaked: a caller may still hold it for this thread's test.
    let regions = Box::into_raw(Box::new(crate::water_regions::Regions::new(size_x, size_y)));
    REGIONS.set((size_x, size_y, regions));
    regions
}

/// `FloodingBehaviour`: describes the behaviour of a tile during flooding.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FloodingBehaviour(u8);
crate::enum_type::impl_underlying!(FloodingBehaviour, u8; #[cfg(feature = "native-test-support")] from_underlying);

impl FloodingBehaviour {
    /// The tile does not flood neighboured tiles.
    pub const FLOOD_NONE: Self = Self(0);
    /// The tile floods neighboured tiles.
    pub const FLOOD_ACTIVE: Self = Self(1);
    /// The tile does not actively flood neighboured tiles, but it prevents them from drying up.
    pub const FLOOD_PASSIVE: Self = Self(2);
    /// The tile drys up if it is not constantly flooded from neighboured tiles.
    pub const FLOOD_DRYUP: Self = Self(3);
}
