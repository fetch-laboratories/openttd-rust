/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! House lifecycle, tile simulation, cargo, clearing, placement, and cache rebuilds
//! (`src/town_cmd.cpp` and `src/newgrf_house.cpp` triggers).
//!
//! Cache rebuilds are also called from `src/saveload/town_sl.cpp`.
//!
//! Rust owns `tile_loop`, `animate`, construction-stage progression, builtin lifts, house cargo
//! acceptance and production (`add_accepted_cargo_of_house`, `add_produced_cargo_town`,
//! `add_accepted_cargo_town`), `clear_tile_town`, `get_foundation_town`, `terraform_tile_town`,
//! rebuilding and placement (`CmdPlaceHouse`),
//! the description of a house (`get_tile_desc_town`),
//! `trigger_house_animation_watched_cargo_accepted`, `economy_towns_yearly`, cache rebuild
//! ([`rebuild_town_caches`]), and full update ([`update_houses_and_towns`]).
//! Sprite callbacks and animation control delegate to `town::resolver::HouseAnimationBase` and
//! `crate::newgrf_animation_base::AnimationBase` in Rust.
//!
//! House tile fields are read and written in place through `map_func::World`. `HouseServices`
//! supplies a setting (`place_houses`) and the shared cost/command tables.
//! Call-local `StationFinder<'a>` lazily caches `crate::station::StationFinder` and
//! `crate::station::Ctx<'a>` in `RefCell`/`OnceCell` for a single tile-loop call. `HouseSpec`
//! records live in Rust (`crate::house` and `crate::house_definition`, viewed in place by C++).
//!
//! There are no module-level mutable statics. Every entry runs synchronously under the game-state
//! mutex with immutable `Leaves`, `Services`, and `HouseServices` tables, and no owner or map
//! reference survives a service call or callback.
use super::record::get_by_tile;
use super::resolver::{CallbackArgs, HouseAnimationBase, get_house_callback_args};
use super::{
    Leaves, TOWN_POOL, Town, TownCouncilAttitudes, TownFlag, change_population, engine,
    update_town_radius,
};
use crate::bitmath_func::{gb, has_bit};
use crate::cargo_type::{
    CargoArray, CargoLabel, CargoType, CargoTypes, EMPTY_CARGO_ARRAY, is_valid_cargo_type,
};
use crate::cargotype::{TOWN_PRODUCTION_DIVISOR, TownProductionEffect};
use crate::command::PostedCommand;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_func::{current_company, set_current_company};
use crate::company_type::{CompanyID, Owner};
use crate::direction_type::DiagDirection;
use crate::economy_func::economy_is_in_recession;
use crate::economy_func::scale_by_cargo_scale;
use crate::economy_type::ExpensesType;
use crate::endian_buffer::command_args;
use crate::history_type::THIS_MONTH;
use crate::house::{
    BuildingFlag, BuildingFlags, HouseExtraFlag, HouseSpec, HouseSpecRef, NEW_HOUSE_OFFSET,
    spec_grffile,
};
use crate::house_type::{HouseID, HouseRandomTrigger};
use crate::landscape_type::LandscapeType;
use crate::map_func::{Map, World};
use crate::map_type::TileIndexDiff;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_animation_base::AnimationBase;
use crate::newgrf_callbacks::{
    CALLBACK_FAILED, CALLBACK_HOUSEPRODCARGO_END, CallbackID, HouseCallbackMask,
};
use crate::newgrf_commons::error_unknown_callback_result;
use crate::newgrf_debug::delete_newgrf_inspect_window;
use crate::newgrf_spritegroup::{RegisterSpan, ResolverObjectMethods};
use crate::newgrf_text::get_grf_string_id;
use crate::newgrf_text_type::GRFStringID;
use crate::openttd::GameMode;
use crate::random_func;
use crate::random_func::chance16_i;
use crate::raw_field::read_field;
use crate::services::Cost;
use crate::services::{CommandCost, CommandCostServices, CommandServices, Services};
use crate::services_assert::native_assert;
use crate::settings_type::PlaceHouses;
use crate::settings_type::settings_game;
use crate::slope_func::{flattening_foundation, get_slope_max_z, is_steep_slope};
use crate::slope_type::{Foundation, Slope};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_BUILDING_IS_PROTECTED, STR_ERROR_BUILDING_MUST_BE_DEMOLISHED,
    STR_ERROR_FLAT_LAND_REQUIRED, STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION,
    STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS, STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST,
    STR_ERROR_MUST_FOUND_TOWN_FIRST, STR_LAI_TOWN_INDUSTRY_DESCRIPTION_UNDER_CONSTRUCTION,
    STR_NULL, STR_UNDEFINED,
};
use crate::tile_cmd::TileDesc;
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_tick::tick_counter;
use crate::town_type::{
    RATING_HOUSE_MINIMUM, RATING_MAXIMUM, TownCargoGenMode, TownExpandMode, TownExpandModes,
};
use crate::viewport::mark_tile_dirty_by_tile;
use std::cell::{OnceCell, RefCell};

crate::abi::service_table! {
    fn abi_service_table;
    /// Typed native house services; shared tables are referenced, not copied.
    "OpenTTDHouseServices" ["house"] => pub struct HouseServices {
        pub commands: *const CommandServices,
        pub cost: *const CommandCostServices,
    }
}

/// `TileLoop_Town`'s call-local `StationFinder`, computed on the first
/// `GetStations` and reused for the rest of the tile; the catchment tables are
/// captured with it.
struct StationFinder<'a> {
    finder: RefCell<crate::station::StationFinder>,
    catchment: OnceCell<crate::station::Ctx<'a>>,
}

impl StationFinder<'_> {
    /// `StationFinder stations(TileArea(tile, 1, 1))`.
    fn new(tile: TileIndex) -> Self {
        let area = crate::tilearea::TileArea::new(tile, 1, 1);
        Self {
            finder: RefCell::new(crate::station::StationFinder::new(area)),
            catchment: OnceCell::new(),
        }
    }
}

/// `produced[cargo]++`.
fn add_one(cargoes: &mut CargoArray, cargo: CargoType) {
    let slot = &mut cargoes[usize::from(cargo.base())];
    *slot = slot.wrapping_add(1);
}

/// Gameplay arguments of `town_cmd.cpp::CmdPlaceHouse`, in command order.
#[derive(Clone, Copy, Debug)]
pub struct CmdPlaceHouse {
    /// tile on which to place the house
    pub tile: TileIndex,
    /// the house to place
    pub house: HouseID,
    /// Whether the house is protected from the town upgrading it.
    pub is_protected: bool,
    /// Whether to automatically demolish an existing house on this tile, if present.
    pub replace: bool,
}

command_args!(CMD_PLACE_HOUSE: CmdPlaceHouse { tile, house, is_protected, replace });

impl PostedCommand for CmdPlaceHouse {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let house = house(
            crate::command_post::town_founding().growth,
            crate::command_post::shared(),
        );
        house.cmd_place_house(
            HouseCommandCall {
                result: out.0,
                flags,
            },
            *self,
        );
    }
}

/// Execution flags and result storage for the house command.
#[derive(Clone, Copy)]
pub(super) struct HouseCommandCall {
    pub(super) result: *mut CommandCost,
    pub(super) flags: DoCommandFlags,
}

/// Immutable native tables for one synchronous entry.
pub(super) struct House<'a> {
    l: &'a Leaves,
    s: &'a Services,
    h: &'a HouseServices,
    map: OnceCell<Map>,
    /// The entry's map descriptor, loaded at its first use: no house entry allocates the
    /// map or yields the game-state mutex.
    world: OnceCell<crate::map_func::World<'a>>,
}
impl<'a> House<'a> {
    /// The entry's map descriptor.
    fn world(&self) -> &crate::map_func::World<'a> {
        self.world
            .get_or_init(|| crate::map_func::World::new(self.s))
    }
}
pub(super) fn house<'a>(leaves: *const Leaves, services: *const Services) -> House<'a> {
    // SAFETY: Native immutable static tables outlive every synchronous entry.
    let (l, s) = unsafe { (&*leaves, &*services) };
    // SAFETY: The leaves table references the static house table.
    let h = unsafe { &*l.houses };
    House {
        l,
        s,
        h,
        map: OnceCell::new(),
        world: OnceCell::new(),
    }
}
/// `HouseSpec::Get(house)->building_flags`.
pub(super) fn building_flags(house: HouseID) -> BuildingFlags {
    // SAFETY: The spec storage's contract (`house.rs`); one field-sized load.
    unsafe { (*HouseSpec::get(house)).building_flags }
}
/// Determines if a given `HouseID` is part of a multitile house (`GetHouseNorthPart`).
/// The given ID is set to the ID of the north tile and the `TileIndexDiff` to the north
/// tile is returned. Shared by lifecycle and resolver queries.
pub(super) fn get_house_north_part(house: &mut HouseID, map: Map) -> TileIndexDiff {
    // House id 0,1,2 MUST be single tile houses, or this code breaks.
    if *house >= 3 {
        let previous_flags = building_flags(*house - 1);
        if previous_flags.test(BuildingFlag::Size2x1) {
            *house -= 1;
            return map.diff(-1, 0);
        } else if previous_flags.any(BuildingFlags::BUILDING_2_TILES_Y) {
            *house -= 1;
            return map.diff(0, -1);
        } else if building_flags(*house - 2).any(BuildingFlags::BUILDING_HAS_4_TILES) {
            *house -= 2;
            return map.diff(-1, 0);
        } else if building_flags(*house - 3).any(BuildingFlags::BUILDING_HAS_4_TILES) {
            *house -= 3;
            return map.diff(-1, -1);
        }
    }
    map.diff(0, 0)
}
impl<'a> House<'a> {
    fn map(&self) -> Map {
        *self.map.get_or_init(|| self.s.map())
    }
    fn engine(&self, town: *mut Town) -> super::Engine<'_> {
        let mut engine = engine(self.l, self.s);
        engine.owner = town;
        engine.map = self.map.clone();
        engine
    }
    fn costs(&self) -> &CommandCostServices {
        // SAFETY: Static table referenced by the static house table.
        unsafe { &*self.h.cost }
    }
    /// `IsTileType(tile, MP_HOUSE)`.
    fn is_house_tile(&self, tile: TileIndex) -> bool {
        self.world()
            .is_tile_type(tile, crate::tile_type::TileType::MP_HOUSE)
    }
    /// `tile + TileDiffXY(x, y)`.
    fn tile_diff_xy(&self, tile: TileIndex, x: i32, y: i32) -> TileIndex {
        tile + self.map().diff(x, y)
    }
    /// `TileAddXY`.
    fn tile_add_xy(&self, tile: TileIndex, x: i32, y: i32) -> TileIndex {
        self.map().tile_add_xy(tile, x, y)
    }
    /// `MarkTileDirtyByTile`.
    fn mark_tile_dirty_by_tile(&self, tile: TileIndex) {
        mark_tile_dirty_by_tile(self.s, tile);
    }
    fn get_house_north_part(&self, house: &mut HouseID) -> TileIndexDiff {
        get_house_north_part(house, self.map())
    }
    /// `TriggerHouseAnimation_ConstructionStageChanged`.
    fn trigger_house_animation_construction_stage_changed(
        town: *mut Town,
        tile: TileIndex,
        house: HouseID,
        first_call: bool,
    ) {
        let hs = HouseSpec::get(house);
        // SAFETY: The spec storage's contract (`house.rs`); one field-sized load.
        if unsafe { (*hs).callback_mask }
            .test(HouseCallbackMask::AnimationTriggerConstructionStageChanged)
        {
            let random = random_func::random();
            HouseAnimationBase::change_animation_frame(
                CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_CONSTRUCTION_STAGE_CHANGED,
                hs,
                town,
                tile,
                random,
                u32::from(first_call),
                CargoTypes::from_base(0),
            );
        }
    }
    /// `CanDeleteHouse`.
    fn can_delete_house(&self, town: *mut Town, tile: TileIndex, house: HouseID) -> bool {
        let hs = HouseSpec::get(house);
        let company = current_company();
        // Humans are always allowed to remove buildings, as is water and disasters and
        // anyone using the scenario editor.
        if crate::company_base::is_valid_human_id(self.s, company)
            || company == CompanyID::OWNER_WATER
            || company == CompanyID::OWNER_NONE
            || crate::session::game_mode() == GameMode::GM_EDITOR
            || crate::genworld::generating()
        {
            return true;
        }
        // SAFETY: The spec storage's contract (`house.rs`); one field-sized load.
        if unsafe { (*hs).callback_mask }.test(HouseCallbackMask::DenyDestruction) {
            let callback = CallbackID::CBID_HOUSE_DENY_DESTRUCTION;
            // SAFETY: The entry resolved the live town; no owner borrow spans resolution.
            let callback_res = unsafe {
                super::resolver::get_house_callback(callback, 0, 0, house, town, tile, false)
            };
            callback_res == CALLBACK_FAILED
                || !crate::newgrf_commons::convert_boolean_callback(
                    spec_grffile(self.s, hs),
                    callback,
                    callback_res,
                )
        } else {
            !self.world().is_house_protected(tile)
        }
    }
    /// `RemoveNearbyStations`: remove stations from the nearby station list if the town
    /// is no longer in the catchment area of each. To improve performance only checks
    /// stations that cover the provided house area (which need not contain a house).
    /// Ordered set traversal; erasure keeps the successor.
    fn remove_nearby_stations(&self, town: *mut Town, tile: TileIndex, flags: BuildingFlags) {
        let c = crate::station::Ctx::from_shared(self.s);
        let list = super::stations_near(town);
        let below = self.tile_diff_xy(tile, 0, 1);
        let right = self.tile_diff_xy(tile, 1, 0);
        let diagonal = self.tile_diff_xy(tile, 1, 1);
        // SAFETY: The entry resolved the live town; erasure removes only set
        // membership and traversal resumes after the visited station.
        unsafe {
            crate::station::for_each_station(list, |near| {
                let st = near.station;
                let mut covers_area = crate::station::tile_is_in_catchment(st, tile, c.map);
                if flags.any(BuildingFlags::BUILDING_2_TILES_Y) {
                    covers_area |= crate::station::tile_is_in_catchment(st, below, c.map);
                }
                if flags.any(BuildingFlags::BUILDING_2_TILES_X) {
                    covers_area |= crate::station::tile_is_in_catchment(st, right, c.map);
                }
                if flags.any(BuildingFlags::BUILDING_HAS_4_TILES) {
                    covers_area |= crate::station::tile_is_in_catchment(st, diagonal, c.map);
                }
                if covers_area && !crate::station::catchment_covers_town(st, super::index(town), &c)
                {
                    (*list).erase(near.id);
                }
            });
        }
    }
    /// `DoClearTownHouseHelper`: update data structures when a house is removed.
    fn do_clear_town_house_helper(&self, tile: TileIndex, town: *mut Town, house: HouseID) {
        // SAFETY: One field-sized load of the spec.
        let class = unsafe { (*HouseSpec::get(house)).class_id };
        // SAFETY: Live owner; count access ends before the map writes below.
        unsafe { super::decrease_building(town, house, class) };
        crate::ground::do_clear_square(tile, self.s);
        delete_newgrf_inspect_window(GrfSpecFeature::GSF_HOUSES, tile.base());
    }
    /// `ClearTownHouse`: population, counts and flags precede the footprint.
    fn clear_town_house(&self, town: *mut Town, tile: TileIndex, mut house: HouseID) {
        // The northernmost tile of the house is the main house.
        let tile = tile + self.get_house_north_part(&mut house);
        let hs = HouseSpec::get(house);
        // SAFETY (each load of `hs`): The spec storage's contract (`house.rs`); field-sized
        // loads, before any callback.
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        let flags = unsafe { (*hs).building_flags };
        // Remove population from the town if the house is finished.
        if self.world().is_house_completed(tile) {
            // SAFETY: Live owner; presentation callbacks run after the write.
            unsafe {
                change_population(self.s, town, -i32::from((*hs).population));
            }
        }
        // SAFETY: Immediate owner mutations; no service runs while accessed.
        unsafe {
            (*town).cache.num_houses = (*town).cache.num_houses.wrapping_sub(1);
            // Clear flags for houses that only may exist once/town.
            let mut town_flags = (*town).flags;
            if flags.test(BuildingFlag::IsChurch) {
                town_flags.reset(TownFlag::HasChurch);
                (*town).flags = town_flags;
            } else if flags.test(BuildingFlag::IsStadium) {
                town_flags.reset(TownFlag::HasStadium);
                (*town).flags = town_flags;
            }
        }
        // Do the actual clearing of tiles.
        self.do_clear_town_house_helper(tile, town, house);
        if flags.any(BuildingFlags::BUILDING_2_TILES_Y) {
            house = house.wrapping_add(1);
            self.do_clear_town_house_helper(self.tile_diff_xy(tile, 0, 1), town, house);
        }
        if flags.any(BuildingFlags::BUILDING_2_TILES_X) {
            house = house.wrapping_add(1);
            self.do_clear_town_house_helper(self.tile_diff_xy(tile, 1, 0), town, house);
        }
        if flags.any(BuildingFlags::BUILDING_HAS_4_TILES) {
            house = house.wrapping_add(1);
            self.do_clear_town_house_helper(self.tile_diff_xy(tile, 1, 1), town, house);
        }
        self.remove_nearby_stations(town, tile, flags);
        // SAFETY: Pure immediate owner mutation, without native callbacks.
        unsafe { update_town_radius(town) };
    }
    /// `TriggerHouseAnimation_TileLoop`: call the tile loop animation trigger for
    /// houses, if enabled; `random_bits` are the shared bits of the synchronized trigger.
    fn trigger_house_animation_tile_loop(
        &self,
        town: *mut Town,
        tile: TileIndex,
        sync: bool,
        random_bits: u16,
    ) {
        let hs = HouseSpec::get(self.world().get_house_type(tile));
        // Check whether the matching trigger is enabled.
        // SAFETY: Field-sized loads of the spec.
        if unsafe { (*hs).callback_mask }.test(HouseCallbackMask::AnimationTriggerTileLoop)
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            && unsafe { (*hs).extra_flags }.test(HouseExtraFlag::SynchronisedCallback1B) == sync
        {
            let param = if sync {
                gb(random_func::random(), 0, 16) | u32::from(random_bits) << 16
            } else {
                random_func::random()
            };
            HouseAnimationBase::change_animation_frame(
                CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_TILE_LOOP,
                hs,
                town,
                tile,
                param,
                0,
                CargoTypes::from_base(0),
            );
        }
    }
    /// `DoTriggerHouseRandomisation`, including TTDP's scope-ignoring reseed.
    fn do_trigger_house_randomisation(
        &self,
        town: *mut Town,
        tile: TileIndex,
        trigger: HouseRandomTrigger,
        base_random: u8,
        first: bool,
    ) {
        // We can't trigger a non-existent building...
        native_assert!(self.is_house_tile(tile));

        let hid = self.world().get_house_type(tile);
        let hs = crate::house::HouseSpec::get(hid);
        // SAFETY: The spec storage's contract (`house.rs`): `hs` stays live through the
        // callbacks below, which load no GRF; field-sized loads.
        if !unsafe { (*hs).grf_prop.has_sprite_groups() } {
            return;
        }
        let mut object = super::resolver::HouseResolverObject::random_trigger(hid, tile, town);
        let mut waiting_random_triggers = self.world().get_house_random_triggers(tile);
        waiting_random_triggers.set(trigger);
        // Store now for var 5F.
        self.world()
            .set_house_random_triggers(tile, waiting_random_triggers);
        object.set_waiting_random_triggers(waiting_random_triggers);

        object.resolve_rerandomisation();

        // Store remaining triggers.
        waiting_random_triggers.reset(object.get_used_random_triggers());
        self.world()
            .set_house_random_triggers(tile, waiting_random_triggers);

        // Rerandomise bits. Scopes other than SELF are invalid for houses. For
        // bug-to-bug-compatibility with TTDP we ignore the scope.
        let new_random_bits = random_func::random() as u8;
        let mut random_bits = self.world().get_house_random_bits(tile);
        let reseed = object.get_reseed_sum();
        random_bits = (u32::from(random_bits) & !reseed) as u8;
        random_bits |=
            (u32::from(if first { new_random_bits } else { base_random }) & reseed) as u8;
        self.world().set_house_random_bits(tile, random_bits);
        // `HouseRandomTrigger::TileLoop`: random value already set.
        if trigger == HouseRandomTrigger::TileLoopNorth {
            if !first {
                // The top tile is marked dirty by the usual TileLoop.
                self.mark_tile_dirty_by_tile(tile);
                return;
            }
            // Random value of first tile already set.
            // SAFETY: As above.
            let flags = unsafe { (*hs).building_flags };
            if flags.any(BuildingFlags::BUILDING_2_TILES_Y) {
                let part = self.tile_add_xy(tile, 0, 1);
                self.do_trigger_house_randomisation(town, part, trigger, random_bits, false);
            }
            if flags.any(BuildingFlags::BUILDING_2_TILES_X) {
                let part = self.tile_add_xy(tile, 1, 0);
                self.do_trigger_house_randomisation(town, part, trigger, random_bits, false);
            }
            if flags.any(BuildingFlags::BUILDING_HAS_4_TILES) {
                let part = self.tile_add_xy(tile, 1, 1);
                self.do_trigger_house_randomisation(town, part, trigger, random_bits, false);
            }
        }
    }
    /// `TriggerHouseRandomisation`.
    fn trigger_house_randomisation(
        &self,
        town: *mut Town,
        tile: TileIndex,
        trigger: HouseRandomTrigger,
    ) {
        self.do_trigger_house_randomisation(town, tile, trigger, 0, true);
    }
    /// `NewHouseTileLoop`; false when callback 21 destroyed the house.
    fn new_house_tile_loop(&self, town: *mut Town, tile: TileIndex, house: HouseID) -> bool {
        if self.world().get_house_processing_time(tile) > 0 {
            self.world().dec_house_processing_time(tile);
            return true;
        }
        let hs = HouseSpec::get(house);
        // SAFETY (each load of `hs` below): The spec storage's contract (`house.rs`): `hs`
        // stays live through the callbacks of the tile loop, which load no GRF.
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        let flags = unsafe { (*hs).building_flags };
        self.trigger_house_randomisation(town, tile, HouseRandomTrigger::TileLoop);
        if flags.any(BuildingFlags::BUILDING_HAS_1_TILE) {
            self.trigger_house_randomisation(town, tile, HouseRandomTrigger::TileLoopNorth);
        }
        // Call the unsynchronized tile loop trigger.
        self.trigger_house_animation_tile_loop(town, tile, false, 0);
        // Call the synchronized tile loop trigger, if this is the north tile.
        if flags.any(BuildingFlags::BUILDING_HAS_1_TILE) {
            let random = gb(random_func::random(), 0, 16) as u16;
            self.trigger_house_animation_tile_loop(town, tile, true, random);
            if flags.any(BuildingFlags::BUILDING_2_TILES_Y) {
                let part = self.tile_add_xy(tile, 0, 1);
                self.trigger_house_animation_tile_loop(town, part, true, random);
            }
            if flags.any(BuildingFlags::BUILDING_2_TILES_X) {
                let part = self.tile_add_xy(tile, 1, 0);
                self.trigger_house_animation_tile_loop(town, part, true, random);
            }
            if flags.any(BuildingFlags::BUILDING_HAS_4_TILES) {
                let part = self.tile_add_xy(tile, 1, 1);
                self.trigger_house_animation_tile_loop(town, part, true, random);
            }
        }
        // Check callback 21, which determines if a house should be destroyed.
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        if unsafe { (*hs).callback_mask }.test(HouseCallbackMask::Destruction) {
            let callback = CallbackID::CBID_HOUSE_DESTRUCTION;
            let house = self.world().get_house_type(tile);
            // SAFETY: Live town; the destruction command follows resolution.
            let callback_res = unsafe {
                super::resolver::get_house_callback(callback, 0, 0, house, town, tile, false)
            };
            if callback_res != CALLBACK_FAILED
                && crate::newgrf_commons::convert_8bit_boolean_callback(
                    // SAFETY: A house whose callback answered has a live file.
                    unsafe {
                        crate::newgrf::GRFFileRef::of(self.s, (*hs).grf_prop.props.grffile.cast())
                    },
                    callback,
                    callback_res,
                )
            {
                self.clear_town_house(town, tile, house);
                return false;
            }
        }
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        self.world()
            .set_house_processing_time(tile, unsafe { (*hs).processing_time });
        self.mark_tile_dirty_by_tile(tile);
        true
    }
    /// `AdvanceSingleHouseConstruction`: house construction stage progression.
    fn advance_single_house_construction(&self, town: *mut Town, tile: TileIndex) {
        // Progress in construction stages.
        let world = self.world();
        world.inc_house_construction_tick(tile);
        if world.get_house_construction_tick(tile) != 0 {
            return;
        }
        let house = world.get_house_type(tile);
        Self::trigger_house_animation_construction_stage_changed(town, tile, house, false);
        if world.is_house_completed(tile) {
            // Now that construction is complete, we can add the population of the
            // building to the town.
            // SAFETY: One field-sized load of the spec.
            let population = unsafe { (*HouseSpec::get(world.get_house_type(tile))).population };
            // SAFETY: Live owner; presentation callbacks follow the write.
            unsafe {
                change_population(self.s, town, i32::from(population));
            }
            world.reset_house_age(tile);
        }
        self.mark_tile_dirty_by_tile(tile);
    }
    /// `AdvanceHouseConstruction`: increase the construction stage of a house.
    fn advance_house_construction(&self, town: *mut Town, tile: TileIndex, house: HouseID) {
        let flags = building_flags(house);
        if flags.any(BuildingFlags::BUILDING_HAS_1_TILE) {
            self.advance_single_house_construction(town, self.tile_add_xy(tile, 0, 0));
        }
        if flags.any(BuildingFlags::BUILDING_2_TILES_Y) {
            self.advance_single_house_construction(town, self.tile_add_xy(tile, 0, 1));
        }
        if flags.any(BuildingFlags::BUILDING_2_TILES_X) {
            self.advance_single_house_construction(town, self.tile_add_xy(tile, 1, 0));
        }
        if flags.any(BuildingFlags::BUILDING_HAS_4_TILES) {
            self.advance_single_house_construction(town, self.tile_add_xy(tile, 1, 1));
        }
    }
    /// `TownGenerateCargo`: generate cargo for a house, scaled by the current economy
    /// scale. Production precedes the delivery; transported follows.
    fn town_generate_cargo(
        &self,
        town: *mut Town,
        cargo: CargoType,
        mut amount: u32,
        stations: &StationFinder<'a>,
        affected_by_recession: bool,
    ) {
        if amount == 0 {
            return;
        }
        // All production is halved during a recession (except for NewGRF-supplied town cargo).
        if affected_by_recession && economy_is_in_recession() {
            amount = (amount + 1) >> 1;
        }
        // Scale by cargo scale setting.
        amount = scale_by_cargo_scale(amount, true);
        if amount == 0 {
            return;
        }
        // Actually generate cargo and update town statistics.
        // SAFETY: Live owner. Like the source reference, the row pointer spans
        // only the station delivery, which never touches town supplied rows.
        let supplied = unsafe { super::supplied_entry(town, cargo) };
        unsafe {
            (*supplied).history[usize::from(THIS_MONTH)].production = (*supplied).history
                [usize::from(THIS_MONTH)]
            .production
            .wrapping_add(amount);
        }
        let c = stations
            .catchment
            .get_or_init(|| crate::station::Ctx::from_shared(self.s));
        let mut finder = stations.finder.borrow_mut();
        let list = std::ptr::from_ref(finder.get_stations(c));
        let source = crate::source_type::Source::town(super::index(town));
        // SAFETY: The call-local finder's set outlives the delivery and no
        // service can reach it.
        let moved = unsafe {
            crate::station::move_goods_to_station(
                cargo,
                amount,
                source,
                list,
                Owner::INVALID_OWNER,
                c,
            )
        };
        // SAFETY: As above; the row is still the live canonical entry.
        unsafe {
            (*supplied).history[usize::from(THIS_MONTH)].transported = (*supplied).history
                [usize::from(THIS_MONTH)]
            .transported
            .wrapping_add(moved);
        }
    }
    /// `TownGenerateCargoOriginal`: generate cargo for a house using the original algorithm.
    fn town_generate_cargo_original(
        &self,
        town: *mut Town,
        tpe: TownProductionEffect,
        rate: u8,
        stations: &StationFinder<'a>,
    ) {
        let town_production_cargoes = crate::cargo_registry::town_production_cargoes(tpe);
        let mut at = 0;
        while at < town_production_cargoes.len() {
            let cs = town_production_cargoes.get(at);
            at += 1;
            let r = random_func::random();
            if gb(r, 0, 8) < u32::from(rate) {
                let cargo_type = cs.index();
                let amt = (gb(r, 0, 8) * u32::from(cs.town_production_multiplier())
                    / TOWN_PRODUCTION_DIVISOR)
                    / 8
                    + 1;
                self.town_generate_cargo(town, cargo_type, amt, stations, true);
            }
        }
    }
    /// `TownGenerateCargoBinomial`: generate cargo for a house using the binomial algorithm.
    fn town_generate_cargo_binomial(
        &self,
        town: *mut Town,
        tpe: TownProductionEffect,
        rate: u8,
        stations: &StationFinder<'a>,
    ) {
        let town_production_cargoes = crate::cargo_registry::town_production_cargoes(tpe);
        let mut at = 0;
        while at < town_production_cargoes.len() {
            let cs = town_production_cargoes.get(at);
            at += 1;
            let cargo_type = cs.index();
            let r = random_func::random();
            // Make a bitmask with up to 32 bits set, one for each potential pax.
            let genmax = u32::from(rate).div_ceil(8);
            let genmask = if genmax >= 32 {
                u32::MAX
            } else {
                (1 << genmax) - 1
            };
            // Mask random value by potential pax and count number of actual pax.
            let amt = (r & genmask).count_ones() * u32::from(cs.town_production_multiplier())
                / TOWN_PRODUCTION_DIVISOR;
            self.town_generate_cargo(town, cargo_type, amt, stations, true);
        }
    }
    /// `TileLoop_Town`: periodic tick handler for the tiles of a town.
    fn tile_loop_town(&self, tile: TileIndex) {
        let t = get_by_tile(self.world(), tile);
        let house_id = self.world().get_house_type(tile);
        // NewHouseTileLoop returns false if Callback 21 succeeded, i.e. the house
        // doesn't exist any more, so don't continue here.
        if house_id >= NEW_HOUSE_OFFSET && !self.new_house_tile_loop(t, tile, house_id) {
            return;
        }
        if !self.world().is_house_completed(tile) {
            // Construction is not completed, so we advance a construction stage.
            self.advance_house_construction(t, tile, house_id);
            return;
        }
        let hs = HouseSpec::get(house_id);
        // SAFETY (each load of `hs` below): The spec storage's contract (`house.rs`): `hs`
        // stays live through the callbacks of the tile loop, which load no GRF.
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        let flags = unsafe { (*hs).building_flags };
        // If the lift has a destination, it is already an animated tile.
        if flags.test(BuildingFlag::IsAnimated)
            && house_id < NEW_HOUSE_OFFSET
            && !self.world().lift_has_destination(tile)
            && chance16_i(1, 2, random_func::random())
        {
            crate::animated_tile::add_animated_tile(tile, true);
        }
        let r = random_func::random();
        let stations = StationFinder::new(tile);
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        if unsafe { (*hs).callback_mask }.test(HouseCallbackMask::ProduceCargo) {
            for i in 0..256 {
                // SAFETY: Live town; no owner borrow spans the callback.
                let callback = unsafe {
                    let id = CallbackID::CBID_HOUSE_PRODUCE_CARGO;
                    super::resolver::get_house_callback(id, i, r, house_id, t, tile, false)
                };
                if callback == CALLBACK_FAILED || callback == CALLBACK_HOUSEPRODCARGO_END {
                    break;
                }
                let cargo = crate::cargo_registry::get_cargo_translation(
                    gb(u32::from(callback), 8, 7) as u8,
                    spec_grffile(self.s, hs),
                    false,
                );
                if !is_valid_cargo_type(cargo) {
                    continue;
                }
                let amt = gb(u32::from(callback), 0, 8);
                if amt == 0 {
                    continue;
                }
                // NewGRF-supplied town cargos are not affected by recessions.
                self.town_generate_cargo(t, cargo, amt, &stations, false);
            }
        } else {
            let pax = TownProductionEffect::TPE_PASSENGERS;
            let mail = TownProductionEffect::TPE_MAIL;
            match settings_game().economy.town_cargogen_mode.get() {
                TownCargoGenMode::TCGM_ORIGINAL => {
                    // Original (quadratic) cargo generation algorithm.
                    self.town_generate_cargo_original(
                        t,
                        pax,
                        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                        unsafe { (*hs).population },
                        &stations,
                    );
                    self.town_generate_cargo_original(
                        t,
                        mail,
                        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                        unsafe { (*hs).mail_generation },
                        &stations,
                    );
                }
                TownCargoGenMode::TCGM_BITCOUNT => {
                    // Binomial distribution per tick, by a series of coin flips.
                    // Reduce generation rate to a 1/4, using tile bits to spread out distribution.
                    // As tick counter is incremented by 256 between each call, we ignore the lower 8 bits.
                    if gb(tick_counter() as u32, 8, 2) == gb(tile.base(), 0, 2) {
                        self.town_generate_cargo_binomial(
                            t,
                            pax,
                            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                            unsafe { (*hs).population },
                            &stations,
                        );
                        self.town_generate_cargo_binomial(
                            t,
                            mail,
                            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                            unsafe { (*hs).mail_generation },
                            &stations,
                        );
                    }
                }
                _ => crate::services_assert::not_reached(),
            }
        }
        let cur_company = current_company();
        set_current_company(CompanyID::OWNER_TOWN);
        // SAFETY: Immediate owner reads/writes in source short-circuit order;
        // each access ends before the next service.
        let growing = unsafe { (*t).flags }.test(TownFlag::IsGrowing);
        if flags.any(BuildingFlags::BUILDING_HAS_1_TILE)
            && growing
            && self.can_delete_house(t, tile, house_id)
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            && self.world().get_house_age(tile).base() >= i32::from(unsafe { (*hs).minimum_life })
            // SAFETY: The live town; the borrow ends with the block.
            && unsafe {
                let rebuild = &raw mut (*t).time_until_rebuild;
                *rebuild = (*rebuild).wrapping_sub(1);
                *rebuild == 0
            }
        {
            // SAFETY: Immediate owner write before clearing services.
            unsafe { (*t).time_until_rebuild = gb(r, 16, 8) as u16 + 192 };
            self.clear_town_house(t, tile, house_id);
            // Rebuild with another house?
            if gb(r, 24, 8) >= 12 {
                let mut tile = tile;
                // If we are multi-tile houses, make sure to replace the house
                // closest to city center. If we do not do this, houses tend to
                // wander away from roads and other houses.
                if flags.any(BuildingFlags::BUILDING_HAS_2_TILES) {
                    // House tiles are always the most north tile. Move the new
                    // house to the south if we are north of the city center.
                    let map = self.map();
                    // SAFETY: Immediate copied owner read.
                    let xy = unsafe { super::position(t) };
                    // `TileIndexToTileIndexDiffC(t->xy, tile)`, clamped to 0..=1.
                    let grid_pos = map.tile_index_to_tile_index_diff_c(xy, tile);
                    let x = crate::math::clamp(i32::from(grid_pos.x), 0, 1);
                    let y = crate::math::clamp(i32::from(grid_pos.y), 0, 1);
                    if flags.test(BuildingFlag::Size2x2) {
                        tile = self.tile_add_xy(tile, x, y);
                    } else if flags.test(BuildingFlag::Size1x2) {
                        tile = self.tile_add_xy(tile, 0, y);
                    } else if flags.test(BuildingFlag::Size2x1) {
                        tile = self.tile_add_xy(tile, x, 0);
                    }
                }
                let mut modes = TownExpandModes::from_element(TownExpandMode::Buildings);
                if settings_game().economy.allow_town_roads.get() {
                    modes = modes.with(TownExpandModes::from_element(TownExpandMode::Roads));
                }
                self.engine(t)
                    .try_build_town_house(super::index(t), tile, modes);
            }
        }
        set_current_company(cur_company);
    }
    /// `AnimateNewHouseTile` (`newgrf_house.cpp`).
    fn animate_new_house_tile(&self, tile: TileIndex) {
        let hs = HouseSpec::get(self.world().get_house_type(tile));
        if hs.is_null() {
            return;
        }

        HouseAnimationBase::animate_tile(
            hs,
            get_by_tile(self.world(), tile),
            tile,
            // SAFETY: One field-sized load of the spec.
            unsafe { (*hs).extra_flags }.test(HouseExtraFlag::Callback1ARandomBits),
            CargoTypes::from_base(0),
        );
    }
    /// `AnimateTile_Town`: animate a tile for a town. Only certain houses can be
    /// animated; the `NewGRF` house animation (`AnimationBase`) supersedes builtin lifts.
    fn animate_tile_town(&self, tile: TileIndex) {
        let house = self.world().get_house_type(tile);
        if house >= NEW_HOUSE_OFFSET {
            self.animate_new_house_tile(tile);
            return;
        }
        if tick_counter() & 3 != 0 {
            return;
        }
        // If the house is not one with a lift anymore, then stop this animating.
        // Not exactly sure when this happens, but probably when a house changes.
        // Before this was just a return...so it'd leak animated tiles..
        // That bug seems to have been here since day 1??
        if !building_flags(house).test(BuildingFlag::IsAnimated) {
            crate::animated_tile::delete_animated_tile(tile, false);
            return;
        }
        let world = self.world();
        if !world.lift_has_destination(tile) {
            let mut i;
            // Building has 6 floors, number 0 .. 6, where 1 is illegal.
            // This is due to the fact that the first floor is, in the graphics,
            //  the height of 2 'normal' floors.
            // Furthermore, there are 6 lift positions from floor N (incl) to floor N + 1 (excl)
            loop {
                i = random_func::random_range(7);
                if !(i == 1 || i * 6 == u32::from(world.get_lift_position(tile))) {
                    break;
                }
            }
            world.set_lift_destination(tile, i as u8);
        }
        let mut pos = i32::from(world.get_lift_position(tile));
        let dest = i32::from(world.get_lift_destination(tile)) * 6;
        pos += if pos < dest { 1 } else { -1 };
        world.set_lift_position(tile, pos as u8);
        if pos == dest {
            world.halt_lift(tile);
            crate::animated_tile::delete_animated_tile(tile, false);
        }
        self.mark_tile_dirty_by_tile(tile);
    }
    /// `ClearTile_Town`: callback function to clear a house tile.
    fn clear_tile_town(&self, result: *mut CommandCost, tile: TileIndex, flags: DoCommandFlags) {
        let c = self.costs();
        if flags.test(DoCommandFlag::Auto) {
            (c.error)(result, STR_ERROR_BUILDING_MUST_BE_DEMOLISHED.base());
            return;
        }
        let house = self.world().get_house_type(tile);
        let t = get_by_tile(self.world(), tile);
        if !self.can_delete_house(t, tile, house) {
            (c.error)(result, STR_ERROR_BUILDING_IS_PROTECTED.base());
            return;
        }
        let hs = HouseSpec::get(house);
        (c.expense_money)(
            result,
            ExpensesType::EXPENSES_CONSTRUCTION.to_underlying(),
            // SAFETY: One field-sized load of the spec.
            super::policy::get_removal_cost(unsafe { (*hs).removal_cost }),
        );
        // SAFETY: As above.
        let rating = i32::from(unsafe { (*hs).remove_rating_decrease });
        let company = current_company();
        if crate::company_base::is_valid_id(self.s, company)
            && !crate::cheat::magic_bulldozer()
            && !flags.test(DoCommandFlag::NoTestTownRating)
        {
            // NewGRFs can add indestructible houses.
            if rating > RATING_MAXIMUM {
                (c.error)(result, STR_ERROR_BUILDING_IS_PROTECTED.base());
                return;
            }
            // If town authority controls removal, check the company's rating.
            // SAFETY: Valid company; immediate canonical (not scratch) rating read.
            let current = i32::from(unsafe { (*t).ratings[usize::from(company.base())] });
            if rating > current
                && TownCouncilAttitudes::from_underlying(crate::town::council_tolerance())
                    != TownCouncilAttitudes::TOWN_COUNCIL_PERMISSIVE
            {
                (c.error_param)(
                    result,
                    STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS.base(),
                    u64::from(super::index(t).base()),
                );
                return;
            }
        }
        // SAFETY: Static tables and live town, whose address keys scratch ratings.
        unsafe {
            super::change_town_rating(
                self.s,
                t,
                super::RatingChange {
                    company,
                    add: -rating,
                    maximum: RATING_HOUSE_MINIMUM,
                    flags,
                    bulldozer: crate::cheat::magic_bulldozer(),
                },
            );
        }
        if flags.test(DoCommandFlag::Execute) {
            self.clear_town_house(t, tile, house);
        }
    }
    /// `GetFoundation_Town`: get the foundation for a house. This is a tile
    /// callback routine.
    fn get_foundation_town(&self, tile: TileIndex, tileh: Slope) -> Foundation {
        let hid = self.world().get_house_type(tile);

        /* For NewGRF house tiles we might not be drawing a foundation. We need to
         * account for this, as other structures should
         * draw the wall of the foundation in this case.
         */
        if hid >= NEW_HOUSE_OFFSET {
            let hs = HouseSpec::get(hid);
            let town = || get_by_tile(self.world(), tile);
            if !draws_foundation(self.world(), hs, hid, town, tile) {
                return Foundation::FOUNDATION_NONE;
            }
        }
        flattening_foundation(tileh)
    }
    /// `TerraformTile_Town`.
    fn terraform_tile_town(
        &self,
        result: *mut CommandCost,
        tile: TileIndex,
        flags: DoCommandFlags,
        z_new: i32,
        tileh_new: Slope,
    ) {
        if crate::autoslope::autoslope_enabled() {
            let mut house = self.world().get_house_type(tile);
            // Modifies house to the ID of the north tile.
            self.get_house_north_part(&mut house);
            let hs = HouseSpec::get(house);
            // Here we differ from TTDP by checking BuildingFlag::NotSloped.
            // SAFETY: The spec storage's contract (`house.rs`); one field-sized load.
            if !unsafe { (*hs).building_flags }.test(BuildingFlag::NotSloped)
                && !is_steep_slope(tileh_new)
                && self.world().tile_max_z(tile) == z_new + get_slope_max_z(tileh_new)
            {
                let mut allow_terraform = true;
                // Call the autosloping callback per tile, not for the whole building at once.
                let house = self.world().get_house_type(tile);
                let hs = HouseSpec::get(house);
                // SAFETY: As above.
                if unsafe { (*hs).callback_mask }.test(HouseCallbackMask::Autoslope) {
                    let callback = CallbackID::CBID_HOUSE_AUTOSLOPE;
                    let town = get_by_tile(self.world(), tile);
                    // If the callback fails, allow autoslope.
                    // SAFETY: Live town; no owner borrow spans the callback.
                    let res = unsafe {
                        super::resolver::get_house_callback(
                            callback, 0, 0, house, town, tile, false,
                        )
                    };
                    if res != CALLBACK_FAILED
                        && crate::newgrf_commons::convert_boolean_callback(
                            spec_grffile(self.s, hs),
                            callback,
                            res,
                        )
                    {
                        allow_terraform = false;
                    }
                }
                if allow_terraform {
                    (self.costs().expense_money)(
                        result,
                        ExpensesType::EXPENSES_CONSTRUCTION.to_underlying(),
                        crate::company::price(crate::economy_type::Price::PR_BUILD_FOUNDATION),
                    );
                    return;
                }
            }
        }
        // SAFETY: Static command table referenced by the house table.
        crate::landscape_cmd::clear_command(unsafe { &*self.h.commands }, result, tile, flags);
    }
    /// `CmdPlaceHouse`; test clears write into the result, replaced on success.
    pub(super) fn cmd_place_house(&self, call: HouseCommandCall, args: CmdPlaceHouse) {
        let tile = args.tile;
        let house = args.house;
        let replace = args.replace;
        let c = self.costs();
        if crate::session::game_mode() != GameMode::GM_EDITOR
            && settings_game().economy.place_houses.get() == PlaceHouses::PH_FORBIDDEN
        {
            // CMD_ERROR.
            crate::command_func::cmd_error(crate::services::Cost(call.result, c));
            return;
        }
        if TOWN_POOL.num_items() == 0 {
            (c.error)(call.result, STR_ERROR_MUST_FOUND_TOWN_FIRST.base());
            return;
        }
        // SAFETY: The spec storage's contract (`house.rs`); the vector's length.
        if usize::from(house) >= unsafe { crate::house::house_specs() }.len() {
            // CMD_ERROR.
            crate::command_func::cmd_error(crate::services::Cost(call.result, c));
            return;
        }
        let hs = HouseSpec::get(house);
        // SAFETY (each load of `hs` below): The spec storage's contract (`house.rs`): `hs`
        // stays live through the command, which loads no GRF; field-sized loads.
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        if !unsafe { (*hs).enabled } {
            // CMD_ERROR.
            crate::command_func::cmd_error(crate::services::Cost(call.result, c));
            return;
        }
        let maxz = self.world().tile_max_z(tile);
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        let building_flags = unsafe { (*hs).building_flags };
        let map = self.map();
        // Check each tile of a multi-tile house.
        let mut ta = crate::tilearea::TileArea::new(tile, 1, 1);
        if building_flags.test(BuildingFlag::Size2x2) {
            ta.add(self.tile_add_xy(tile, 1, 1), map);
        }
        if building_flags.test(BuildingFlag::Size2x1) {
            ta.add(
                map.tile_add_by_diag_dir(tile, DiagDirection::DIAGDIR_SW),
                map,
            );
        }
        if building_flags.test(BuildingFlag::Size1x2) {
            ta.add(
                map.tile_add_by_diag_dir(tile, DiagDirection::DIAGDIR_SE),
                map,
            );
        }
        // SAFETY: Static command table referenced by the house table.
        let commands = unsafe { &*self.h.commands };
        for subtile in ta.tiles(map) {
            // Houses cannot be built on steep slopes.
            let slope = self.world().tile_slope(subtile);
            if is_steep_slope(slope) {
                (c.error)(call.result, STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION.base());
                return;
            }
            // Houses cannot be built under bridges.
            if self.world().is_bridge_above(subtile) {
                (c.error)(call.result, STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST.base());
                return;
            }
            // Make sure there is no slope?
            let noslope = building_flags.test(BuildingFlag::NotSloped);
            if noslope && slope != Slope::SLOPE_FLAT {
                (c.error)(call.result, STR_ERROR_FLAT_LAND_REQUIRED.base());
                return;
            }
            // All tiles of a multi-tile house must have the same z-level.
            if self.world().tile_max_z(subtile) != maxz {
                (c.error)(call.result, STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION.base());
                return;
            }
            // We might be replacing an existing house, otherwise check if we can clear land.
            if !(replace && self.world().kind(subtile) == TileType::MP_HOUSE) {
                crate::landscape_cmd::clear_command(
                    commands,
                    call.result,
                    subtile,
                    DoCommandFlags::from_element(DoCommandFlag::Auto)
                        .with(DoCommandFlags::from_element(DoCommandFlag::NoWater)),
                );
                if !(c.success)(call.result) {
                    return;
                }
            }
        }
        (c.zero)(call.result);
        if call.flags.test(DoCommandFlag::Execute) {
            // If replacing, clear any existing houses first.
            if replace {
                for subtile in ta.tiles(map) {
                    if self.world().kind(subtile) == TileType::MP_HOUSE {
                        self.clear_town_house(
                            get_by_tile(self.world(), subtile),
                            subtile,
                            self.world().get_house_type(subtile),
                        );
                    }
                }
            }
            let town = crate::town::spatial::closest_town_from_tile(self.s, tile, u32::MAX);
            let house_completed =
                settings_game().economy.place_houses.get() == PlaceHouses::PH_ALLOWED_CONSTRUCTED;
            // `BuildTownHouse` takes `uint8_t random_bits`.
            let random_bits = gb(random_func::random(), 0, 8) as u8;
            self.engine(town.cast_mut()).build_town_house(
                super::index(town),
                super::BuildTownHouse {
                    tile,
                    hs,
                    house,
                    random_bits,
                    house_completed,
                    is_protected: args.is_protected,
                },
            );
        }
    }
    /// `AddAcceptedCargoSetMask`: fill the cargo acceptance array and always-accepted
    /// mask, if the cargo type is valid.
    fn add_accepted_cargo_set_mask(
        cargo: CargoType,
        amount: u32,
        acceptance: &mut CargoArray,
        always_accepted: &mut CargoTypes,
    ) {
        if !is_valid_cargo_type(cargo) || amount == 0 {
            return;
        }
        let slot = &mut acceptance[usize::from(cargo.base())];
        *slot = slot.wrapping_add(amount);
        always_accepted.set_bit(cargo);
    }
    /// `AddAcceptedCargoOfHouse`: determine accepted cargo for a house.
    /// `TileIndex::INVALID_TILE` with a null town is a prototype not yet built.
    fn add_accepted_cargo_of_house(
        &self,
        tile: TileIndex,
        house: HouseID,
        hs: *const HouseSpec,
        t: *mut Town,
        acceptance: &mut CargoArray,
        always_accepted: &mut CargoTypes,
    ) {
        // SAFETY: The spec storage's contract (`house.rs`); one field-sized load.
        let callback_mask = unsafe { (*hs).callback_mask };
        let not_yet_constructed = tile == TileIndex::INVALID_TILE;
        // Set the initial accepted cargo types.
        // SAFETY: The spec storage's contract (`house.rs`); a copy of the field.
        let mut accepts = unsafe { (*hs).accepts_cargo };
        // Check for custom accepted cargo types.
        if callback_mask.test(HouseCallbackMask::AcceptCargo) {
            let id = CallbackID::CBID_HOUSE_ACCEPT_CARGO;
            // SAFETY: The caller supplies a live town, or null for a prototype.
            let callback = unsafe {
                super::resolver::get_house_callback(id, 0, 0, house, t, tile, not_yet_constructed)
            };
            if callback != CALLBACK_FAILED {
                // Replace accepted cargo types with translated values from callback.
                let callback = u32::from(callback);
                accepts[0] = crate::cargo_registry::get_cargo_translation(
                    gb(callback, 0, 5) as u8,
                    spec_grffile(self.s, hs),
                    false,
                );
                accepts[1] = crate::cargo_registry::get_cargo_translation(
                    gb(callback, 5, 5) as u8,
                    spec_grffile(self.s, hs),
                    false,
                );
                accepts[2] = crate::cargo_registry::get_cargo_translation(
                    gb(callback, 10, 5) as u8,
                    spec_grffile(self.s, hs),
                    false,
                );
            }
        }
        // Check for custom cargo acceptance.
        if callback_mask.test(HouseCallbackMask::CargoAcceptance) {
            let id = CallbackID::CBID_HOUSE_CARGO_ACCEPTANCE;
            // SAFETY: The caller supplies a live town, or null for a prototype.
            let callback = unsafe {
                super::resolver::get_house_callback(id, 0, 0, house, t, tile, not_yet_constructed)
            };
            if callback != CALLBACK_FAILED {
                let callback = u32::from(callback);
                let (a, always) = (acceptance, always_accepted);
                Self::add_accepted_cargo_set_mask(
                    accepts[0],
                    gb(callback, 0, 4),
                    &mut *a,
                    &mut *always,
                );
                Self::add_accepted_cargo_set_mask(
                    accepts[1],
                    gb(callback, 4, 4),
                    &mut *a,
                    &mut *always,
                );
                if settings_game().game_creation.landscape.get() != LandscapeType::Temperate
                    && has_bit(callback, 12)
                {
                    // The 'S' bit indicates food instead of goods.
                    let food = crate::cargo_registry::get_cargo_type_by_label(CargoLabel::CT_FOOD);
                    Self::add_accepted_cargo_set_mask(food, gb(callback, 8, 4), a, always);
                } else {
                    Self::add_accepted_cargo_set_mask(accepts[2], gb(callback, 8, 4), a, always);
                }
                return;
            }
        }
        // No custom acceptance, so fill in with the default values.
        // SAFETY: The spec storage's contract (`house.rs`): `hs` stays live through the
        // callbacks, which load no GRF; a copy of the field.
        let amounts = unsafe { (*hs).cargo_acceptance };
        for (cargo, amount) in accepts.into_iter().zip(amounts) {
            Self::add_accepted_cargo_set_mask(
                cargo,
                u32::from(amount),
                &mut *acceptance,
                &mut *always_accepted,
            );
        }
    }
    /// `AddAcceptedCargo_Town`.
    fn add_accepted_cargo_town(
        &self,
        tile: TileIndex,
        acceptance: &mut CargoArray,
        always: &mut CargoTypes,
    ) {
        let house = self.world().get_house_type(tile);
        let town = get_by_tile(self.world(), tile);
        let hs = HouseSpec::get(house);
        self.add_accepted_cargo_of_house(tile, house, hs, town, acceptance, always);
    }
    /// `AddProducedCargo_Town`.
    fn add_produced_cargo_town(&self, tile: TileIndex, produced: &mut CargoArray) {
        let house_id = self.world().get_house_type(tile);
        let hs = HouseSpec::get(house_id);
        let t = get_by_tile(self.world(), tile);
        // SAFETY (each load of `hs`): The spec storage's contract (`house.rs`): `hs` stays
        // live through the callbacks, which load no GRF.
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        if unsafe { (*hs).callback_mask }.test(HouseCallbackMask::ProduceCargo) {
            for i in 0..256 {
                // SAFETY: Live town; no owner borrow spans the callback.
                let callback = unsafe {
                    let id = CallbackID::CBID_HOUSE_PRODUCE_CARGO;
                    super::resolver::get_house_callback(id, i, 0, house_id, t, tile, false)
                };
                if callback == CALLBACK_FAILED || callback == CALLBACK_HOUSEPRODCARGO_END {
                    break;
                }
                let cargo = crate::cargo_registry::get_cargo_translation(
                    gb(u32::from(callback), 8, 7) as u8,
                    spec_grffile(self.s, hs),
                    false,
                );
                if !is_valid_cargo_type(cargo) {
                    continue;
                }
                add_one(produced, cargo);
            }
        } else {
            for (tpe, rate) in [
                // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                (TownProductionEffect::TPE_PASSENGERS, unsafe {
                    (*hs).population
                }),
                // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                (TownProductionEffect::TPE_MAIL, unsafe {
                    (*hs).mail_generation
                }),
            ] {
                if rate == 0 {
                    continue;
                }
                let town_production_cargoes = crate::cargo_registry::town_production_cargoes(tpe);
                let mut at = 0;
                while at < town_production_cargoes.len() {
                    add_one(produced, town_production_cargoes.get(at).index());
                    at += 1;
                }
            }
        }
    }
    /// `TriggerHouseAnimation_WatchedCargoAccepted`: run the watched cargo accepted
    /// callback for every tile of a house.
    fn trigger_house_animation_watched_cargo_accepted(
        &self,
        tile: TileIndex,
        trigger_cargoes: CargoTypes,
    ) {
        let mut id = self.world().get_house_type(tile);
        // SAFETY: One field-sized load of the spec.
        let watched = unsafe { (*HouseSpec::get(id)).watched_cargoes };
        let trigger_cargoes = trigger_cargoes & watched;
        // None of the trigger cargoes is watched?
        if trigger_cargoes.base() == 0 {
            return;
        }
        // Same random value for all tiles of a multi-tile house.
        let r = random_func::random() as u16;
        let map = self.map();
        // Do the callback, start at northern tile.
        let north = tile + self.get_house_north_part(&mut id);
        let flags = building_flags(id);
        let town = get_by_tile(self.world(), tile);
        // `DoTriggerHouseAnimation_WatchedCargoAccepted`: run the callback for a single
        // house tile, with `TileIndexToTileIndexDiffC(origin, tile)`.
        let trigger = |part: TileIndex| {
            let diff = map.tile_index_to_tile_index_diff_c(tile, part);
            let (x, y) = (diff.x as u8, diff.y as u8);
            let cb_info = u32::from(r) << 16 | u32::from(y) << 8 | u32::from(x);
            HouseAnimationBase::change_animation_frame(
                CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_WATCHED_CARGO_ACCEPTED,
                HouseSpec::get(self.world().get_house_type(part)),
                town,
                part,
                0,
                cb_info,
                trigger_cargoes,
            );
        };
        trigger(north);
        if flags.any(BuildingFlags::BUILDING_2_TILES_Y) {
            trigger(self.tile_add_xy(north, 0, 1));
        }
        if flags.any(BuildingFlags::BUILDING_2_TILES_X) {
            trigger(self.tile_add_xy(north, 1, 0));
        }
        if flags.any(BuildingFlags::BUILDING_HAS_4_TILES) {
            trigger(self.tile_add_xy(north, 1, 1));
        }
    }
    /// `Map::Iterate`, over `Map::Size()`.
    fn map_iterate(&self) -> impl Iterator<Item = TileIndex> {
        Map::iterate(self.s.map_size())
    }
    /// `RebuildTownCaches`: rebuild all the cached variables of towns; canonical
    /// counts, population and houses in map order.
    fn rebuild_town_caches(&self) {
        // SAFETY: Rebuild entry is serialized; no native count view survives reset.
        unsafe {
            super::resolver::initialize_building_counts(
                std::ptr::null_mut(),
                crate::house::house_specs().len(),
            );
        };
        crate::town::spatial::rebuild_town_kdtree(self.s);
        // Reset town population and num_houses.
        // SAFETY: Immediate owner writes; no service runs while accessed.
        TOWN_POOL.iter().for_each(|town| unsafe {
            (*town).cache.population = 0;
            (*town).cache.num_houses = 0;
        });
        for t in self.map_iterate() {
            if !self.is_house_tile(t) {
                continue;
            }
            let house_id = self.world().get_house_type(t);
            let town = get_by_tile(self.world(), t);
            // SAFETY: One field-sized load of the spec.
            let class = unsafe { (*HouseSpec::get(house_id)).class_id };
            // SAFETY: Live owner; each access ends before the next spec query.
            unsafe { super::increase_building(town, house_id, class) };
            if self.world().is_house_completed(t) {
                // SAFETY: One field-sized load of the spec.
                let population = unsafe { (*HouseSpec::get(house_id)).population };
                // SAFETY: As above.
                unsafe {
                    (*town).cache.population =
                        (*town).cache.population.wrapping_add(u32::from(population));
                }
            }
            // Increase the number of houses for every house, but only once.
            let mut house_id = house_id;
            if self.get_house_north_part(&mut house_id) == self.map().diff(0, 0) {
                // SAFETY: As above.
                unsafe {
                    (*town).cache.num_houses = (*town).cache.num_houses.wrapping_add(1);
                }
            }
        }
        // Update the population and num_house dependent values.
        // SAFETY: Pure owner mutation per live town.
        TOWN_POOL
            .iter()
            .for_each(|town| unsafe { update_town_radius(town) });
    }
    /// The yearly economy timer: increment house ages in `Map::Iterate` order.
    fn increment_house_ages(&self) {
        for t in self.map_iterate() {
            if !self.is_house_tile(t) {
                continue;
            }
            self.world().increment_house_age(t);
        }
    }
    /// `IsTileType(tile, MP_HOUSE) && GetCleanHouseType(tile) == house_type`.
    fn is_house_part(&self, tile: TileIndex, house_type: u32) -> bool {
        self.is_house_tile(tile) && u32::from(self.world().get_clean_house_type(tile)) == house_type
    }
    /// `UpdateHousesAndTowns`: check the `HouseID`s and update the town population, the
    /// number of houses per town, the town radius and the max passengers of the town.
    fn update_houses_and_towns(&self) {
        for t in self.map_iterate() {
            if !self.is_house_tile(t) {
                continue;
            }
            let house_id = self.world().get_clean_house_type(t);
            // SAFETY: One field-sized load of the spec.
            if !unsafe { (*HouseSpec::get(house_id)).enabled } && house_id >= NEW_HOUSE_OFFSET {
                // The specs for this type of house are not available any more, so
                // replace it with the substitute original house type.
                self.world().set_house_type(t, unsafe {
                    (*crate::override_manager::house_mngr()).get_substitute_id(house_id)
                });
            }
        }
        // Check for cases when a NewGRF has set a wrong house substitute type.
        for t in self.map_iterate() {
            if !self.is_house_tile(t) {
                continue;
            }
            let mut house_type = self.world().get_clean_house_type(t);
            // Modifies 'house_type'!
            let north_tile = t + self.get_house_north_part(&mut house_type);
            let id = u32::from(house_type);
            if t == north_tile {
                let flags = building_flags(house_type);
                let mut valid_house = true;
                if flags.test(BuildingFlag::Size2x1) {
                    valid_house &= self.is_house_part(self.tile_diff_xy(t, 1, 0), id + 1);
                } else if flags.test(BuildingFlag::Size1x2) {
                    valid_house &= self.is_house_part(self.tile_diff_xy(t, 0, 1), id + 1);
                } else if flags.test(BuildingFlag::Size2x2) {
                    valid_house &= self.is_house_part(self.tile_diff_xy(t, 0, 1), id + 1);
                    valid_house &= self.is_house_part(self.tile_diff_xy(t, 1, 0), id + 2);
                    valid_house &= self.is_house_part(self.tile_diff_xy(t, 1, 1), id + 3);
                }
                // If not all tiles of this house are present remove the house.
                // The other tiles will get removed later in this loop because
                // their north tile is not the correct type anymore.
                if !valid_house {
                    crate::ground::do_clear_square(t, self.s);
                }
            } else if !self.is_house_part(north_tile, id) {
                // This tile should be part of a multi-tile building but the
                // north tile of this house isn't on the map.
                crate::ground::do_clear_square(t, self.s);
            }
        }
        self.rebuild_town_caches();
    }
}

/// `TriggerHouseAnimation_ConstructionStageChanged` with `first_call`, used by town
/// growth's house construction.
pub(super) fn trigger_house_animation_construction_stage_changed(
    leaves: &Leaves,
    services: &Services,
    town: *mut Town,
    tile: TileIndex,
) {
    let engine = house(leaves, services);
    // The original reads GetHouseType after construction for each part: the
    // stored ID can have a NewGRF override, including on CmdPlaceHouse.
    let house_id = engine.world().get_house_type(tile);
    House::trigger_house_animation_construction_stage_changed(town, tile, house_id, true);
}

// Native entries: immutable static tables outlive each synchronous call; native
// result and cargo-array storage are stack-owned by the native frame.
/// `TileLoop_Town`; the tile scheduler calls it directly, like every Rust-owned tile kind.
pub(crate) unsafe fn tile_loop(leaves: *const Leaves, services: *const Services, tile: TileIndex) {
    house(leaves, services).tile_loop_town(tile);
}
/// `AnimateTile_Town`, for the animated-tile dispatch.
pub(crate) unsafe fn animate(leaves: *const Leaves, services: *const Services, tile: TileIndex) {
    house(leaves, services).animate_tile_town(tile);
}
/// `ClearTile_Town`, for the landscape clear dispatch.
pub(crate) unsafe fn clear_tile_town(
    leaves: *const Leaves,
    services: *const Services,
    result: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    house(leaves, services).clear_tile_town(result, tile, flags);
}
/// Whether the leveled foundation is drawn below a `NewGRF` house on a slope: what its callback says,
/// if it has the callback. `hs` is the spec of the house, and `town` gives the tile's town, for which
/// only the callback asks.
#[expect(unsafe_code, reason = "a field-sized load of the house's spec")]
pub(super) fn draws_foundation(
    world: &World<'_>,
    hs: *const HouseSpec,
    house_id: HouseID,
    town: impl FnOnce() -> *mut Town,
    tile: TileIndex,
) -> bool {
    // SAFETY: The spec storage's contract (`house.rs`).
    if !unsafe { (*hs).callback_mask }.test(HouseCallbackMask::DrawFoundations) {
        return true;
    }
    // Called to determine the type (if any) of foundation to draw for the house tile
    let callback = CallbackID::CBID_HOUSE_DRAW_FOUNDATIONS;
    let callback_res =
        super::resolver::get_house_tile_callback(world, callback, house_id, town(), tile);
    if callback_res == CALLBACK_FAILED {
        return true;
    }
    let grffile = spec_grffile(world.shared, hs);
    crate::newgrf_commons::convert_boolean_callback(grffile, callback, callback_res)
}
/// `GetFoundation_Town`, for the movement foundation dispatch.
pub(crate) fn get_foundation_town(
    leaves: &Leaves,
    services: &Services,
    tile: TileIndex,
    tileh: Slope,
) -> Foundation {
    house(leaves, services).get_foundation_town(tile, tileh)
}
/// `TerraformTile_Town`, for the landscape terraform dispatch.
pub(crate) unsafe fn terraform_tile_town(
    leaves: *const Leaves,
    services: *const Services,
    result: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    z_new: i32,
    tileh_new: Slope,
) {
    house(leaves, services).terraform_tile_town(result, tile, flags, z_new, tileh_new);
}

/// `AddAcceptedCargoOfHouse`: determine accepted cargo for a house.
/// # Safety
/// Live immutable tables; `town` is a live town or null for a prototype.
pub(crate) unsafe fn add_accepted_cargo_of_house(
    leaves: *const Leaves,
    services: *const Services,
    tile: TileIndex,
    id: HouseID,
    town: *mut Town,
    acceptance: &mut CargoArray,
    always: &mut CargoTypes,
) {
    let hs = HouseSpec::get(id);
    house(leaves, services).add_accepted_cargo_of_house(tile, id, hs, town, acceptance, always);
}
/// `AddProducedCargo_Town`.
/// # Safety
/// Live immutable tables; `tile` is a house tile.
pub(crate) unsafe fn add_produced_cargo_town(
    leaves: *const Leaves,
    services: *const Services,
    tile: TileIndex,
    produced: &mut CargoArray,
) {
    house(leaves, services).add_produced_cargo_town(tile, produced);
}
/// `AddAcceptedCargo_Town`.
/// # Safety
/// Live immutable tables; `tile` is a house tile.
pub(crate) unsafe fn add_accepted_cargo_town(
    leaves: *const Leaves,
    services: *const Services,
    tile: TileIndex,
    acceptance: &mut CargoArray,
    always: &mut CargoTypes,
) {
    house(leaves, services).add_accepted_cargo_town(tile, acceptance, always);
}
/// `TriggerHouseAnimation_WatchedCargoAccepted`.
/// # Safety
/// Live immutable tables; `tile` is a house tile.
pub(crate) unsafe fn trigger_house_animation_watched_cargo_accepted(
    leaves: *const Leaves,
    services: *const Services,
    tile: TileIndex,
    trigger_cargoes: CargoTypes,
) {
    house(leaves, services).trigger_house_animation_watched_cargo_accepted(tile, trigger_cargoes);
}
/// `RebuildTownCaches`.
pub(crate) fn rebuild_town_caches(leaves: &Leaves, services: &Services) {
    house(leaves, services).rebuild_town_caches();
}
/// `UpdateHousesAndTowns`, for a load and a `NewGRF` reload.
pub(crate) fn update_houses_and_towns(leaves: &Leaves, services: &Services) {
    house(leaves, services).update_houses_and_towns();
}
/// `_economy_towns_yearly`: increment house ages.
pub(crate) unsafe fn economy_towns_yearly(leaves: *const Leaves, services: *const Services) {
    house(leaves, services).increment_house_ages();
}

/// `GetAcceptedCargoOfHouse`: get accepted cargo of a house prototype.
#[must_use]
pub fn get_accepted_cargo_of_house(hs: HouseSpecRef) -> CargoArray {
    let mut acceptance = EMPTY_CARGO_ARRAY;
    let mut always = CargoTypes::from_base(0);
    let tables = crate::command_post::town_founding();
    house(tables.growth, crate::command_post::shared()).add_accepted_cargo_of_house(
        TileIndex::INVALID_TILE,
        hs.index(),
        hs.as_ptr(),
        std::ptr::null_mut(),
        &mut acceptance,
        &mut always,
    );
    acceptance
}

/// The name that the `NewGRF` of a house gives it by `CBID_HOUSE_CUSTOM_NAME`, if it gives one.
fn get_custom_house_name(grfid: u32, args: &CallbackArgs) -> Option<StringID> {
    // `std::array<int32_t, 1> regs100`, which the original leaves uninitialised.
    let mut regs100 = [0; 1];
    let callback_res = get_house_callback_args(args, RegisterSpan::from(&mut regs100[..]));
    if callback_res == CALLBACK_FAILED || callback_res == 0x400 {
        return None;
    }
    let new_name = if callback_res == 0x40F {
        get_grf_string_id(grfid, GRFStringID::from_base(regs100[0].cast_unsigned()))
    } else if callback_res > 0x400 {
        error_unknown_callback_result(grfid, CallbackID::CBID_HOUSE_CUSTOM_NAME, callback_res);
        return None;
    } else {
        let string = GRFStringID::GRFSTR_MISC_GRF_TEXT + u32::from(callback_res);
        get_grf_string_id(grfid, string)
    };
    (new_name != STR_NULL && new_name != STR_UNDEFINED).then_some(new_name)
}

/// `GetHouseCallback(callback, param1, 0, GetHouseIndex(hs), nullptr, INVALID_TILE, {}, true)`: ask a
/// house that stands nowhere.
#[must_use]
pub fn get_house_callback_of_prototype(hs: HouseSpecRef, callback: CallbackID, param1: u32) -> u16 {
    let args = CallbackArgs::prototype(hs.index(), callback, param1);
    get_house_callback_args(&args, RegisterSpan::from(&mut [0_i32; 0][..]))
}

/// `GetHouseName` (`town_gui.cpp`): get name for a prototype house.
#[must_use]
pub fn get_house_name(hs: HouseSpecRef) -> StringID {
    // The house is completed.
    let args = CallbackArgs::prototype(hs.index(), CallbackID::CBID_HOUSE_CUSTOM_NAME, 1);
    get_custom_house_name(hs.grfid(), &args).unwrap_or_else(|| hs.building_name())
}

/// `GetTileDesc_Town`.
#[expect(unsafe_code, reason = "field-sized loads of the live spec")]
pub(crate) fn get_tile_desc_town(world: &World<'_>, tile: TileIndex, td: &mut TileDesc) {
    let house = world.get_house_type(tile);
    let hs = HouseSpec::get(house);
    let house_completed = world.is_house_completed(tile);

    td.str = read_field!(hs, building_name);
    td.town_can_upgrade = Some(!world.is_house_protected(tile));

    let grfid = read_field!(hs, grf_prop.props.grfid);
    let args = CallbackArgs::custom_name(house, tile, get_by_tile(world, tile), house_completed);
    if let Some(new_name) = get_custom_house_name(grfid, &args) {
        td.str = new_name;
    }

    if !house_completed {
        td.dparam = td.str.base().into();
        td.str = STR_LAI_TOWN_INDUSTRY_DESCRIPTION_UNDER_CONSTRUCTION;
    }

    // SAFETY: A spec of the live table, which nothing writes during the call.
    if unsafe { (*hs).grf_prop.has_grf_file() } {
        td.set_grf(grfid);
    }

    td.owner[0] = Owner::OWNER_TOWN;
}

#[cfg(test)]
mod tests {
    use super::{
        CmdPlaceHouse, House, HouseCommandCall, STR_ERROR_BUILDING_IS_PROTECTED,
        STR_ERROR_BUILDING_MUST_BE_DEMOLISHED, get_tile_desc_town, house,
    };
    use crate::command_type::{DoCommandFlag, DoCommandFlags};
    use crate::house::{BuildingFlag, HouseSpec, INVALID_HOUSE_ID, NEW_HOUSE_OFFSET};
    use crate::newgrf_callbacks::HouseCallbackMask;
    use crate::openttd::GameMode;
    use crate::random_func::testing::GAME;
    use crate::settings_type::{PlaceHouses, settings_game};
    use crate::table::strings::STR_ERROR_MUST_FOUND_TOWN_FIRST;
    use crate::test_kit::{FakeCost, TestStations};
    use crate::tile_type::{TileIndex, TileType};
    use crate::town::command_tests::Fixture;
    use crate::town::{TOWN_POOL, Town, resolver};

    /// `CmdPlaceHouse`: `PH_FORBIDDEN`, empty-towns refusal, invalid/disabled `HouseID`,
    /// 1x1/1x2/2x1/2x2 overridden placement with `AnimationTriggerConstructionStageChanged`
    /// bitmasks (`0, 5, 15`) checking RNG draws and animation frames, occupied vs `replace`,
    /// and protected-house clearance refusal.
    #[test]
    #[expect(
        unsafe_code,
        reason = "drives CmdPlaceHouse and mutates test house specs"
    )]
    fn cmd_place_house_checks_rules_multitile_overrides_animation_and_replace() {
        #[cfg(test)] // `tools/test-kernel-state.py` checks every thread_local!.
        thread_local! {
            static SPRITE_GROUPS: std::cell::Cell<*const crate::newgrf_spritegroup::Services> =
                const { std::cell::Cell::new(std::ptr::null()) };
        }
        extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
            SPRITE_GROUPS.get()
        }

        let stations = TestStations::new();
        let fixture = Fixture::new(&stations);
        let shared = crate::test_kit::leak(crate::services::Services {
            sprite_groups,
            ..*fixture.shared
        });
        let res_svc = crate::test_kit::leak(resolver::ResolverServices {
            shared,
            towns: fixture.founding.growth,
        });
        SPRITE_GROUPS.set(crate::test_kit::leak(
            crate::newgrf_spritegroup::TEST_TABLE
                .with_shared(shared)
                .with_house(res_svc),
        ));
        let saved_reg = resolver::exchange(res_svc);
        crate::house_definition::reset(res_svc);
        // SAFETY: Size global and town building count tables for base specs + 4 override parts.
        unsafe {
            resolver::initialize_building_counts(
                std::ptr::null_mut(),
                usize::from(NEW_HOUSE_OFFSET) + 4,
            );
        };
        crate::town::spatial::rebuild_town_kdtree(shared);
        let saved_mode = crate::session::game_mode();
        let saved_place = settings_game().economy.place_houses.get();

        let h = house(fixture.founding.growth, shared);
        let world = crate::map_func::World::new(shared);
        let exec = DoCommandFlags::from_element(DoCommandFlag::Execute);
        let place = |args: CmdPlaceHouse| {
            let out = FakeCost::new();
            h.cmd_place_house(
                HouseCommandCall {
                    result: out.as_ptr(),
                    flags: exec,
                },
                args,
            );
            out.state()
        };

        let site = TileIndex::from_base(20 * 64 + 20);
        // PH_FORBIDDEN refuses in GM_NORMAL; allowed in GM_EDITOR.
        crate::session::set_game_mode(GameMode::GM_NORMAL);
        settings_game()
            .economy
            .place_houses
            .set(PlaceHouses::PH_FORBIDDEN);
        assert!(
            !place(CmdPlaceHouse {
                tile: site,
                house: 0,
                is_protected: false,
                replace: false
            })
            .succeeded()
        );
        crate::session::set_game_mode(GameMode::GM_EDITOR);

        // Invalid / disabled HouseID refused.
        assert!(
            !place(CmdPlaceHouse {
                tile: site,
                house: 9999,
                is_protected: false,
                replace: false
            })
            .succeeded()
        );
        // SAFETY: Serialized test access to canonical house specs.
        unsafe { (*HouseSpec::get(0)).enabled = false };
        assert!(
            !place(CmdPlaceHouse {
                tile: site,
                house: 0,
                is_protected: false,
                replace: false
            })
            .succeeded()
        );
        // SAFETY: Restore enabled flag.
        unsafe { (*HouseSpec::get(0)).enabled = true };

        let find_size = |flag: BuildingFlag| -> u16 {
            // SAFETY: Read-only scan of test house specs.
            unsafe { crate::house::house_specs() }
                .iter()
                .position(|hs| hs.enabled && hs.building_flags.test(flag))
                .unwrap() as u16
        };
        let sizes = [
            (find_size(BuildingFlag::Size1x1), vec![0_u32]),
            (find_size(BuildingFlag::Size1x2), vec![0, 64]),
            (find_size(BuildingFlag::Size2x1), vec![0, 1]),
            (find_size(BuildingFlag::Size2x2), vec![0, 64, 1, 65]),
        ];
        assert_override_placement_rng_and_frames(&world, site, &sizes, &place);

        let h0 = find_size(BuildingFlag::Size1x1);
        assert_protected_house_clear_and_replace(&h, &world, fixture.town, site, h0, &place);

        // Empty town pool refuses with STR_ERROR_MUST_FOUND_TOWN_FIRST.
        world.set_tile_type(site, TileType::MP_CLEAR);
        TOWN_POOL.clean();
        assert_eq!(
            place(CmdPlaceHouse {
                tile: site,
                house: h0,
                is_protected: false,
                replace: false
            })
            .error,
            STR_ERROR_MUST_FOUND_TOWN_FIRST
        );

        settings_game().economy.place_houses.set(saved_place);
        crate::session::set_game_mode(saved_mode);
        crate::house_definition::reset(saved_reg);
        resolver::exchange(saved_reg);
    }

    /// Helper: verify exact `2 + triggered_parts` RNG draws in `GM_EDITOR`, draw order,
    /// `random_bits`, and per-part callback-distinguished animation frames across all four house
    /// shapes and masks.
    #[expect(unsafe_code, reason = "edits test house specs and sprite groups")]
    fn assert_override_placement_rng_and_frames(
        world: &crate::map_func::World<'_>,
        site: TileIndex,
        sizes: &[(u16, Vec<u32>)],
        place: &impl Fn(CmdPlaceHouse) -> crate::test_kit::RecordedCost,
    ) {
        use crate::newgrf_spritegroup::{
            DeterministicSpriteGroup, DeterministicSpriteGroupAdjust,
            DeterministicSpriteGroupAdjustOperation, DeterministicSpriteGroupAdjustType,
            DeterministicSpriteGroupResult, DeterministicSpriteGroupSize, SpriteGroup,
            SpriteGroupID, VarSpriteGroupScope,
        };
        use crate::random_func::Randomizer;

        // Deterministic callback reading var 0x10 (callback_param1 = per-part RNG draw) & 0x7F.
        let frame_group = DeterministicSpriteGroup {
            var_scope: VarSpriteGroupScope::VSG_SCOPE_SELF,
            size: DeterministicSpriteGroupSize::DSG_SIZE_DWORD,
            adjusts: crate::industrytype::NativeVec::from_vec(vec![
                DeterministicSpriteGroupAdjust {
                    operation: DeterministicSpriteGroupAdjustOperation::DSGA_OP_RST,
                    r#type: DeterministicSpriteGroupAdjustType::DSGA_TYPE_NONE,
                    variable: 0x10,
                    parameter: 0,
                    shift_num: 0,
                    and_mask: 0x7F,
                    add_val: 0,
                    divmod_val: 0,
                    subroutine: std::ptr::null(),
                },
            ]),
            default_result: DeterministicSpriteGroupResult {
                calculated_result: true,
                group: std::ptr::null(),
            },
            ..DeterministicSpriteGroup::new(SpriteGroup::of::<DeterministicSpriteGroup>(
                SpriteGroupID::Invalid,
            ))
        };
        let frame_cb = &raw const frame_group.base;

        for (orig_id, offsets) in sizes {
            let override_base = NEW_HOUSE_OFFSET;
            // SAFETY: Resize specs for this size's override parts.
            unsafe { crate::house::house_specs() }
                .resize(usize::from(override_base) + offsets.len(), HouseSpec::EMPTY);
            for mask in [0_u32, 5, 15] {
                for &off in offsets {
                    world
                        .set_tile_type(TileIndex::from_base(site.base() + off), TileType::MP_CLEAR);
                }
                for i in 0..offsets.len() {
                    let ov = override_base + i as u16;
                    // SAFETY: Test house specs.
                    unsafe {
                        let target = HouseSpec::get(ov);
                        (*target).clone_from(&*HouseSpec::get(*orig_id + i as u16));
                        (*target).callback_mask =
                            crate::newgrf_callbacks::HouseCallbackMasks::EMPTY;
                        if (mask & (1 << i)) != 0 {
                            (*target).callback_mask = (*target).callback_mask.with(
                                crate::newgrf_callbacks::HouseCallbackMasks::from_element(
                                    HouseCallbackMask::AnimationTriggerConstructionStageChanged,
                                ),
                            );
                        }
                        (*target).grf_prop.set_sprite_group(
                            crate::newgrf_commons::StandardSpriteGroup::Default,
                            frame_cb,
                        );
                        (*HouseSpec::get(*orig_id + i as u16)).grf_prop.override_id = ov;
                    }
                }
                let mut expected_rng = Randomizer {
                    state: [0x1111_2222, 0x3333_4444],
                };
                GAME.store(expected_rng);
                assert!(
                    place(CmdPlaceHouse {
                        tile: site,
                        house: *orig_id,
                        is_protected: false,
                        replace: false
                    })
                    .succeeded()
                );
                let triggered_parts = (0..offsets.len())
                    .filter(|&i| (mask & (1 << i)) != 0)
                    .count();
                // 1 draw in CmdPlaceHouse (`random_bits`) + 1 draw in `build_town_house`
                // (`construction_random` in GM_EDITOR) + 1 draw per triggered animation part.
                assert_eq!(GAME.taken(), u32::try_from(2 + triggered_parts).unwrap());
                let house_rand = (expected_rng.next() & 0xFF) as u8;
                let _construction_rand = expected_rng.next();
                for (i, &off) in offsets.iter().enumerate() {
                    let pt = TileIndex::from_base(site.base() + off);
                    let ov = override_base + i as u16;
                    assert_eq!(world.get_clean_house_type(pt), *orig_id + i as u16);
                    assert_eq!(world.get_house_type(pt), ov);
                    assert_eq!(world.get_house_random_bits(pt), house_rand);
                    let expected_frame = if (mask & (1 << i)) != 0 {
                        (expected_rng.next() & 0x7F) as u8
                    } else {
                        0
                    };
                    assert_eq!(
                        world.get_animation_frame(pt),
                        expected_frame,
                        "orig={orig_id} mask={mask} part={i}"
                    );
                    crate::animated_tile::delete_animated_tile(pt, true);
                }
                assert_eq!(GAME.copy().state, expected_rng.state);
                for i in 0..offsets.len() {
                    // SAFETY: Clear override before next mask.
                    unsafe {
                        (*HouseSpec::get(*orig_id + i as u16)).grf_prop.override_id =
                            INVALID_HOUSE_ID;
                    }
                }
            }
            // SAFETY: Trim temporary override specs.
            unsafe { crate::house::house_specs() }
                .resize(usize::from(NEW_HOUSE_OFFSET), HouseSpec::EMPTY);
        }
    }

    /// Helper: verify protected-house `ClearTile_Town` auto/protected refusals, allowed clearance
    /// effects on map + town counters, and occupied `replace=false/true` behaviour.
    #[expect(unsafe_code, reason = "reads test town house count and population")]
    fn assert_protected_house_clear_and_replace(
        h: &House<'_>,
        world: &crate::map_func::World<'_>,
        town: *mut Town,
        site: TileIndex,
        h0: u16,
        place: &impl Fn(CmdPlaceHouse) -> crate::test_kit::RecordedCost,
    ) {
        use crate::company_type::CompanyID;

        let exec = DoCommandFlags::from_element(DoCommandFlag::Execute);
        let clear = |flags: DoCommandFlags| {
            let out = FakeCost::new();
            h.clear_tile_town(out.as_ptr(), site, flags);
            out.state()
        };

        world.set_tile_type(site, TileType::MP_CLEAR);
        assert!(
            place(CmdPlaceHouse {
                tile: site,
                house: h0,
                is_protected: true,
                replace: false
            })
            .succeeded()
        );
        assert!(world.is_house_protected(site));
        let mut td = crate::tile_cmd::TileDesc::default();
        get_tile_desc_town(world, site, &mut td);
        assert_eq!(td.town_can_upgrade, Some(false));
        // SAFETY: Live town record in test pool.
        let houses_before = unsafe { (*town).cache.num_houses };

        // Auto-clear over any house fails with STR_ERROR_BUILDING_MUST_BE_DEMOLISHED.
        assert_eq!(
            clear(exec.with(DoCommandFlags::from_element(DoCommandFlag::Auto))).error,
            STR_ERROR_BUILDING_MUST_BE_DEMOLISHED
        );
        assert_eq!(world.kind(site), TileType::MP_HOUSE);

        // Protected-sensitive actor (non-human, non-water/none in GM_NORMAL) fails with STR_ERROR_BUILDING_IS_PROTECTED.
        crate::session::set_game_mode(GameMode::GM_NORMAL);
        let saved_company = crate::company_func::current_company();
        crate::company_func::set_current_company(CompanyID::OWNER_DEITY);
        assert_eq!(
            clear(DoCommandFlags::EMPTY).error,
            STR_ERROR_BUILDING_IS_PROTECTED
        );
        assert_eq!(clear(exec).error, STR_ERROR_BUILDING_IS_PROTECTED);
        assert_eq!(world.kind(site), TileType::MP_HOUSE);

        // Allowed actor (OWNER_NONE) clears the protected house and updates town counters.
        crate::company_func::set_current_company(CompanyID::OWNER_NONE);
        assert!(clear(exec).succeeded());
        assert_eq!(world.kind(site), TileType::MP_CLEAR);
        // SAFETY: Live town record in test pool.
        let houses_after = unsafe { (*town).cache.num_houses };
        assert_eq!(houses_after + 1, houses_before);
        crate::company_func::set_current_company(saved_company);
        crate::session::set_game_mode(GameMode::GM_EDITOR);

        // Occupied tile refuses replace=false, succeeds replace=true and drops protection.
        assert!(
            place(CmdPlaceHouse {
                tile: site,
                house: h0,
                is_protected: true,
                replace: false
            })
            .succeeded()
        );
        assert!(
            !place(CmdPlaceHouse {
                tile: site,
                house: h0,
                is_protected: false,
                replace: false
            })
            .succeeded()
        );
        assert!(
            place(CmdPlaceHouse {
                tile: site,
                house: h0,
                is_protected: false,
                replace: true
            })
            .succeeded()
        );
        assert!(!world.is_house_protected(site));
        let mut td2 = crate::tile_cmd::TileDesc::default();
        get_tile_desc_town(world, site, &mut td2);
        assert_eq!(td2.town_can_upgrade, Some(true));
    }
}
