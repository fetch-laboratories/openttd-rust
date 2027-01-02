/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! House and town `NewGRF` resolvers, house class IDs, and `HouseAnimationBase`
//! (`src/newgrf_house.cpp`, `src/newgrf_town.cpp`).
//!
//! Handles `TownScopeResolver`, `HouseScopeResolver`, `HouseResolverObject`, variable queries,
//! town persistent-storage writes, and animation metadata.
//!
//! Process-wide `GameState` statics own `CLASSES: GameState<Vec<HouseClassMapping>>` (original
//! `_class_mapping`, reserving index `0` for `HOUSE_NO_CLASS`) and
//! `REGISTRY: GameState<*const ResolverServices>` (installed via `exchange`). Rust implements
//! `TownScope`, `HouseScope`, `CallbackArgs`, `HouseResolverObject`
//! (`ResolverObjectMethods<'static>`), `TownHolder` (`RustTownHolder` and `NativeTownHolder`),
//! `HouseAnimationBase` (`AnimationBase`), `reset_house_classes`, `allocate_house_class_id`,
//! `initialize_building_counts`, `town_get_variable`, `town_store_psa`,
//! `house_get_random_bits`, `house_get_random_triggers`, `house_get_variable`,
//! `house_get_debug_id`, `house_get_scope`, `town_get_scope`, and
//! `get_simple_house_callback`.
//!
//! `ResolverServices` references `Leaves` and `Services`, and `openttd_rust_town_scope_new`
//! initializes C++'s `TownScopeResolver` wrapper.
//! `HouseSpec` (`crate::house` / `crate::house_definition`) and `GRFFile` (`crate::newgrf`)
//! records live in Rust and are viewed in place by C++; C++-built resolver objects hosting
//! optional town scopes (bridged via `NativeTownHolder`) stay native.
//!
//! Access is serialized by the game-state mutex. `REGISTRY` must be installed on house reset
//! before any callback and must reference an immutable process-lifetime table. `CLASSES` borrows
//! end before any resize or callback; `ro.grffile`, and `Town` pointers must stay
//! live for the active resolution, and no borrow survives `Action2` evaluation or `psa_list`
//! access.
use super::{BUILDING_COUNTS, Leaves, TOWN_POOL, Town, house};
use crate::cargo_type::{CargoLabel, CargoType, CargoTypes, is_valid_cargo_type};
use crate::debug::debug;
use crate::direction_type::Axis;
use crate::game_state::GameState;
use crate::history_type::{LAST_MONTH, THIS_MONTH};
use crate::industrytype::NativeVec;
use crate::map_func::Map;
use crate::map_func::World;
use crate::math::{clamp_to_u8, clamp_to_u16};
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_commons::get_nearby_tile;
use crate::newgrf_spritegroup::{
    RandomTriggersBase, RegisterSpan, ResolverClass, ResolverObject, ResolverObjectMethods,
    ResolverScopes, ScopeClass, ScopeData, ScopeResolver, SpecializedResolverObject,
    VarSpriteGroupScope, get_register,
};
use crate::newgrf_storage::PersistentStorageRef;
use crate::services::Services;
use crate::settings_type::settings_game;
use crate::tile_type::{TileIndex, TileType};
use std::{cell::OnceCell, ffi::c_void};

use crate::bitmath_func::gb;
use crate::cargotype::TownAcceptanceEffect;
use crate::house::HouseZone;
use crate::house_type::{HouseClassID, HouseID, HouseRandomTriggers};
use crate::newgrf_callbacks::{CallbackID, HouseCallbackMask, HouseCallbackMasks};

use crate::house::{
    HOUSE_NO_CLASS, HouseSpec, INVALID_HOUSE_ID, NEW_HOUSE_OFFSET, TOWN_HOUSE_COMPLETED,
};
use crate::services_assert::native_assert;
use crate::timer_game_tick::TOWN_GROWTH_TICKS;
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TownScope {
    town: *mut Town,
    readonly: bool,
}
/// `HouseScopeResolver`: scope resolver for houses.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HouseScope {
    /// %Town containing the house.
    town: TownScope,
    /// Cargo types that triggered the watched cargo callback.
    watched_cargo_triggers: u64,
    /// %Tile containing the house.
    tile: u32,
    /// The house's 'view'.
    view: i32,
    /// Type of house being queried.
    house_id: u16,
    /// Random bits during construction checks.
    initial_random_bits: u16,
    /// True for construction check.
    not_yet_constructed: bool,
}
crate::abi::service_table! {
    fn abi_service_table;
    /// The tables the house and town resolvers reach.
    "OpenTTDHouseResolverServices" ["house_resolver"] => pub struct ResolverServices {
        /// The shared table.
        pub shared: *const Services,
        /// The town table.
        pub towns: *const Leaves,
    }
}
impl ResolverServices {
    pub(crate) fn shared(&self) -> &Services {
        // SAFETY: `GetHouseResolverServices` points at the process-lifetime shared table.
        unsafe { &*self.shared }
    }
    /// `ro.grffile`, or `None` where the resolver has no file.
    ///
    /// # Safety
    /// `ro` is the live record being resolved.
    unsafe fn resolver_grffile(
        &self,
        ro: *const ResolverObject,
    ) -> Option<crate::newgrf::GRFFileRef<'_>> {
        // SAFETY: The caller's contract; a resolver's file is live while it resolves.
        unsafe { crate::newgrf::GRFFileRef::new(self.shared(), (*ro).grffile) }
    }
    /// `*ro.grffile`, which the original dereferences unchecked.
    ///
    /// # Safety
    /// As [`Self::resolver_grffile`].
    unsafe fn resolver_grffile_of(
        &self,
        ro: *const ResolverObject,
    ) -> crate::newgrf::GRFFileRef<'_> {
        // SAFETY: The caller's contract; a resolver's file is live while it resolves.
        unsafe { crate::newgrf::GRFFileRef::of(self.shared(), (*ro).grffile) }
    }
    /// The storage of `t->psa_list` whose `grfid` is `grfid`: the list's size is read
    /// once, as the original's range-for reads it, and for each element the element
    /// and then its `grfid`, up to the first match.
    ///
    /// # Safety
    /// `t` is a live town.
    pub(crate) unsafe fn find_psa(t: *const Town, grfid: u32) -> Option<PersistentStorageRef> {
        // SAFETY: The caller's contract; the reads change nothing, and each element of a live
        // town's list is a live storage, never null.
        unsafe {
            let (list, count) = NativeVec::raw_parts(&raw const (*t).psa_list);
            (0..count)
                .map(|index| PersistentStorageRef::of_live(*list.add(index)))
                .find(|it| it.grfid() == grfid)
        }
    }
}
/// Makes class IDs unique to each GRF file (`HouseClassMapping`).
#[derive(Clone, Copy, Default)]
struct HouseClassMapping {
    /// The GRF ID of the file this class belongs to.
    grfid: u32,
    /// The class id within the grf file.
    class_id: u8,
}
/// Original `_class_mapping`.
static CLASSES: GameState<Vec<HouseClassMapping>> = GameState::new(Vec::new());
/// `ResetHouseClassIDs`.
pub(crate) fn reset_house_classes() {
    unsafe {
        let classes = &mut *CLASSES.get();
        classes.clear();
        // Add initial entry for HOUSE_NO_CLASS.
        classes.push(HouseClassMapping::default());
    }
}
/// `AllocateHouseClassID`.
pub(crate) fn allocate_house_class_id(grf_class_id: u8, grfid: u32) -> HouseClassID {
    unsafe {
        let classes = &mut *CLASSES.get();
        // Start from 1 because 0 means that no class has been assigned.
        if let Some(index) = classes
            .iter()
            .skip(1)
            .position(|map| map.class_id == grf_class_id && map.grfid == grfid)
        {
            return (index + 1) as HouseClassID;
        }
        // HouseClass not found, allocate a new one.
        let index = classes.len();
        classes.push(HouseClassMapping {
            grfid,
            class_id: grf_class_id,
        });
        index as HouseClassID
    }
}
/// Initialise building counts for a town (`InitializeBuildingCounts(Town *)`).
unsafe fn initialize_counts(owner: *mut Town, specs: usize, classes: usize) {
    let owner = unsafe { &mut *owner };
    owner.cache.building_counts.id_count.clear();
    owner.cache.building_counts.class_count.clear();
    owner.cache.building_counts.id_count.resize(specs, 0);
    owner.cache.building_counts.class_count.resize(classes, 0);
}
/// Initialise global building counts and all town building counts
/// (`InitializeBuildingCounts()`), or only `owner`'s counts when it is not null.
pub(crate) unsafe fn initialize_building_counts(owner: *mut Town, specs: usize) {
    let classes = unsafe { (*CLASSES.get()).len() };
    if !owner.is_null() {
        unsafe { initialize_counts(owner, specs, classes) };
        return;
    }
    unsafe {
        let counts = &mut *BUILDING_COUNTS.get();
        counts.ids.clear();
        counts.classes.clear();
        counts.ids.resize(specs, 0);
        counts.classes.resize(classes, 0);
    };
    for t in TOWN_POOL.iter() {
        // SAFETY: The pool's live town, to which no reference is held.
        unsafe { initialize_counts(t, specs, classes) };
    }
}
/// `GetNumHouses`: direct canonical counts; all four `ClampTo<uint8_t>` precede packing.
unsafe fn get_num_houses(owner: *const Town, house_id: HouseID, class_id: HouseClassID) -> u32 {
    // SAFETY: The caller's live town; the borrow ends with the block.
    let (town_id_count, town_class_count) = unsafe {
        let state = &*owner;
        (
            state.cache.building_counts.id_count[usize::from(house_id)],
            state.cache.building_counts.class_count[usize::from(class_id)],
        )
    };
    let (map_id_count, map_class_count) = unsafe {
        let c = &*BUILDING_COUNTS.get();
        (
            c.ids[usize::from(house_id)],
            c.classes[usize::from(class_id)],
        )
    };
    u32::from(clamp_to_u8(i64::from(map_class_count))) << 24
        | u32::from(clamp_to_u8(i64::from(town_class_count))) << 16
        | u32::from(clamp_to_u8(i64::from(map_id_count))) << 8
        | u32::from(clamp_to_u8(i64::from(town_id_count)))
}
/// `TownHistoryHelper`: lookup is performed after the shared label translation.
unsafe fn town_history_helper(
    owner: *const Town,
    cargo: CargoType,
    period: u8,
    transported: bool,
) -> u32 {
    unsafe { super::supplied_history(owner, cargo, period) }.map_or(0, |h| {
        u32::from(clamp_to_u16(i64::from(if transported {
            h.transported
        } else {
            h.production
        })))
    })
}
/// `TownScopeResolver::GetVariable`.
pub(crate) unsafe fn town_get_variable(
    s: &ResolverServices,
    scope: *const TownScope,
    ro: *const ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    let scope = unsafe { *scope };
    if scope.town.is_null() {
        unsafe { *available = false };
        return u32::MAX;
    }
    // Get a variable from the persistent storage
    if variable == 0x7C {
        /* Check the persistent storage for the GrfID stored in register 100h. */
        let mut grfid = get_register(0x100) as u32;
        if grfid == 0xFFFF_FFFF {
            let Some(grffile) = (unsafe { s.resolver_grffile(ro) }) else {
                return 0;
            };
            grfid = grffile.grfid();
        }

        // SAFETY: The scope's live town.
        return unsafe { ResolverServices::find_psa(scope.town, grfid) }
            .map_or(0, |it| it.get_value(parameter) as u32);
    }
    // Larger towns.
    if variable == 0x40 {
        if settings_game().economy.larger_towns.get() == 0 {
            return 2;
        }
        // SAFETY: The town record's contract: a live town; one field-sized read.
        return u32::from(unsafe { (*scope.town).larger_town });
    }
    // Passenger and mail production and transport, this and last month.
    if (0xBA..=0xC9).contains(&variable) {
        let index = variable - 0xBA;
        let cargo = crate::cargo_registry::get_cargo_type_by_label(if index & 2 == 0 {
            CargoLabel::CT_PASSENGERS
        } else {
            CargoLabel::CT_MAIL
        });
        // SAFETY: The scope's live town; the call reads its rows only.
        let value = unsafe {
            town_history_helper(
                scope.town,
                cargo,
                if index < 8 { THIS_MONTH } else { LAST_MONTH },
                index & 4 != 0,
            )
        };
        return if index & 1 == 0 { value } else { value >> 8 };
    }
    if variable == 0xCA || variable == 0xCB {
        let cargo = crate::cargo_registry::get_cargo_type_by_label(if variable == 0xCA {
            CargoLabel::CT_PASSENGERS
        } else {
            CargoLabel::CT_MAIL
        });
        // SAFETY: The scope's live town; the call reads its rows only.
        return u32::from(unsafe { super::get_percent_transported(scope.town, cargo) });
    }
    // SAFETY: The scope's live town; the borrow spans field reads only.
    let value = unsafe {
        let state = &*scope.town;
        match variable {
            // Town index.
            0x41 => u32::from(state.index.base()),
            // Town properties.
            0x80 => state.xy.base(),
            0x81 => gb(state.xy.base(), 8, 8),
            0x82 | 0x83 => {
                u32::from(clamp_to_u16(i64::from(state.cache.population))) >> (8 * (variable & 1))
            }
            0x8A => (i32::from(state.grow_counter) / TOWN_GROWTH_TICKS).cast_unsigned(),
            // In original game, 0x92 and 0x93 are one word.
            0x92 => u32::from(state.flags.base()),
            0x93 => 0,
            // Squared zone radii from `HouseZone::TownEdge` to `HouseZone::TownCentre`.
            0x94..=0x9D => {
                u32::from(clamp_to_u16(i64::from(
                    state.cache.squared_town_zone_radius
                        [usize::from(HouseZone::TownEdge.to_underlying() + (variable - 0x94) / 2)],
                ))) >> (8 * (variable & 1))
            }
            0x9E..=0xAD => {
                let rating = state.ratings[usize::from((variable - 0x9E) / 2)];
                if variable & 1 == 0 {
                    rating as u32
                } else {
                    u32::from((rating as u16) >> 8)
                }
            }
            0xAE => u32::from(state.have_ratings.base()),
            0xB2 => u32::from(state.statues.base()),
            0xB6 => u32::from(clamp_to_u16(i64::from(state.cache.num_houses))),
            0xB9 => (i32::from(state.growth_rate) / TOWN_GROWTH_TICKS).cast_unsigned(),
            0xCC..=0xD3 => {
                let index = variable - 0xCC;
                let effect = if index & 2 == 0 {
                    TownAcceptanceEffect::TAE_FOOD
                } else {
                    TownAcceptanceEffect::TAE_WATER
                };
                let received = state.received[usize::from(effect.to_underlying())];
                let value = if index < 4 {
                    received.new_act
                } else {
                    received.old_act
                };
                u32::from(value) >> (8 * (index & 1))
            }
            0xD4 => u32::from(state.road_build_months),
            0xD5 => u32::from(state.fund_buildings_months),
            _ => {
                // End the canonical borrow before diagnostics below.
                debug!(grf, 1, "Unhandled town variable 0x{:X}", variable);
                *available = false;
                return u32::MAX;
            }
        }
    };
    // Only the high-byte aliases take GB(..., 8, 8); full words retain their widths.
    if matches!(
        variable,
        0x83 | 0x95 | 0x97 | 0x99 | 0x9B | 0x9D | 0xCD | 0xCF | 0xD1 | 0xD3
    ) {
        gb(value, 0, 8)
    } else {
        value
    }
}
/// `TownScopeResolver::StorePSA`: store a value in town persistent storage.
pub(crate) unsafe fn town_store_psa(
    s: &ResolverServices,
    scope: *const TownScope,
    ro: *const ResolverObject,
    pos: u32,
    value: i32,
) {
    let scope = unsafe { *scope };
    if scope.readonly {
        return;
    }

    native_assert!(!scope.town.is_null());
    /* We can't store anything if the caller has no #GRFFile. */
    let Some(grffile) = (unsafe { s.resolver_grffile(ro) }) else {
        return;
    };

    /* Check the persistent storage for the GrfID stored in register 100h. */
    let mut grfid = get_register(0x100) as u32;

    /* A NewGRF can only write in the persistent storage associated to its own GRFID. */
    let file_grfid = grffile.grfid();
    if grfid == 0xFFFF_FFFF {
        grfid = file_grfid;
    }
    if grfid != file_grfid {
        return;
    }

    /* Check if the storage exists. */
    // SAFETY: The scope's live town.
    if let Some(it) = unsafe { ResolverServices::find_psa(scope.town, grfid) } {
        it.store_value(pos, value);
        return;
    }

    /* Create a new storage. */
    // SAFETY: a town scope with a town has its live owner.
    let xy = unsafe { super::position(scope.town) };
    let psa = PersistentStorageRef::new(grfid, GrfSpecFeature::GSF_FAKE_TOWNS, xy);
    psa.store_value(pos, value);
    // SAFETY: The scope's live town, to whose list no reference is held.
    unsafe { (*scope.town).psa_list.push(psa.as_ptr()) };
}
/// `HouseScopeResolver::GetRandomBits`.
///
/// # Safety
/// `scope` is the evaluating object's live scope.
pub(crate) unsafe fn house_get_random_bits(s: &ResolverServices, scope: *const HouseScope) -> u32 {
    let scope = unsafe { *scope };
    // Note: Towns build houses over houses. So during construction checks 'tile' may be a
    // valid but unrelated house.
    if scope.not_yet_constructed {
        u32::from(scope.initial_random_bits)
    } else {
        // SAFETY: The shared table lives for the process.
        u32::from(
            World::new(unsafe { &*s.shared })
                .get_house_random_bits(TileIndex::from_base(scope.tile)),
        )
    }
}
/// `HouseScopeResolver::GetRandomTriggers`.
///
/// # Safety
/// As [`house_get_random_bits`].
pub(crate) unsafe fn house_get_random_triggers(
    s: &ResolverServices,
    scope: *const HouseScope,
) -> u32 {
    let scope = unsafe { *scope };
    // Note: Towns build houses over houses. So during construction checks 'tile' may be a
    // valid but unrelated house.
    if scope.not_yet_constructed {
        0
    } else {
        // SAFETY: The shared table lives for the process.
        u32::from(
            World::new(unsafe { &*s.shared })
                .get_house_random_triggers(TileIndex::from_base(scope.tile))
                .base(),
        )
    }
}
/// Activate a search around a central tile, looking for houses that fit the requested
/// characteristics (`GetDistanceFromNearbyHouse`). `parameter` bits 0..5 are the radius
/// of the search and bits 6..7 the search type: 0 = houseID, 1 = classID, 2 = grfID.
/// Return the Manhattan distance from the center tile, if any, and 0 if failure.
unsafe fn get_distance_from_nearby_house(
    s: &ResolverServices,
    parameter: u8,
    start_tile: TileIndex,
    start_house: HouseID,
    map: Map,
) -> u32 {
    let searchtype = gb(u32::from(parameter), 6, 2);
    let searchradius = gb(u32::from(parameter), 0, 6);
    // do not use a too low radius
    if searchradius < 1 {
        return 0;
    }
    let start_hs = HouseSpec::get(start_house);
    let mut start_house = start_house;
    // modifies 'start_house'!
    let start_north_tile = start_tile + house::get_house_north_part(&mut start_house, map);
    // The search's calls read specs and the map; none allocates the map or yields.
    let world = crate::map_func::World::new(unsafe { &*s.shared });
    let size_y = world.size_y();
    let mut spiral = crate::spiral::square(
        map.tile_x(start_tile),
        map.tile_y(start_tile),
        2 * searchradius + 1,
        map.size_x(),
        size_y,
    );
    while !spiral.is_end() {
        let tile = map.tile_xy(spiral.x, spiral.y);
        if world.is_tile_type(tile, TileType::MP_HOUSE) {
            let mut house = world.get_house_type(tile);
            let hs = HouseSpec::get(house);
            // SAFETY (each load of `hs` and `start_hs` below): The spec storage's contract
            // (`house.rs`): the search reads specs and the map and moves no spec; field-sized
            // loads.
            // must be one from a grf file
            // Always ignore origin house
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            if unsafe { (*hs).grf_prop.has_grf_file() }
                && start_north_tile != tile + house::get_house_north_part(&mut house, map)
            {
                // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                let grfid = unsafe { (*hs).grf_prop.props.grfid };
                // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                let start_grfid = unsafe { (*start_hs).grf_prop.props.grfid };
                let matched = match searchtype {
                    // same local id as the one requested, from the same grf
                    0 => {
                        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                        (unsafe {
                            (*hs).grf_prop.props.local_id == (*start_hs).grf_prop.props.local_id
                        }) && grfid == start_grfid
                    }
                    // same classid as the one requested, from the same grf
                    1 => {
                        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                        (unsafe { (*hs).class_id == (*start_hs).class_id }) && grfid == start_grfid
                    }
                    2 => grfid == start_grfid, // from the same grf
                    _ => return 0,
                };
                if matched {
                    return map.distance_manhattan(tile, start_tile);
                }
            }
        }
        spiral = spiral.advance(map.size_x(), size_y);
    }
    0
}
/// `HouseScopeResolver::GetVariable`, used by the resolver to get values for feature 07
/// deterministic spritegroups.
pub(crate) unsafe fn house_get_variable(
    s: &ResolverServices,
    scope: *const HouseScope,
    ro: *const ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    let scope = unsafe { *scope };
    let shared = unsafe { &*s.shared };
    let tile = TileIndex::from_base(scope.tile);
    if tile == TileIndex::INVALID_TILE {
        // House does not yet exist, nor is it being planned to exist. Provide some default values instead.
        return match variable {
            // Construction stage.
            0x40 => u32::from(TOWN_HOUSE_COMPLETED) | (scope.view as u32).wrapping_shl(2),
            0x41..=0x44 | 0x46 | 0x47 | 0x60..=0x65 | 0x67 => 0,
            0x45 => u32::from(crate::genworld::generating()),
            // Class and ID of nearby house.
            0x66 => u32::MAX,
            0x7A => {
                let hs = HouseSpec::get(scope.house_id);
                crate::newgrf_badge::get_badge_variable_result(
                    // SAFETY: A resolver's file is live while it resolves.
                    unsafe { s.resolver_grffile_of(ro) },
                    // SAFETY: The spec storage's contract (`house.rs`): the badge vector of a
                    // live spec, borrowed for the search alone, which makes no call.
                    unsafe { (*hs).badges.as_slice() },
                    parameter,
                )
            }
            _ => {
                debug!(grf, 1, "Unhandled house variable 0x{:X}", variable);
                unsafe { *available = false };
                u32::MAX
            }
        };
    }
    // The query's reads and callbacks neither allocate the map nor yield. The descriptor is
    // loaded at its first use, so a variable whose helper loads its own loads it once.
    let loaded = OnceCell::new();
    let world = || loaded.get_or_init(|| World::new(shared));
    let map = || world().dimensions;
    let is_house = |tile: TileIndex| world().is_tile_type(tile, TileType::MP_HOUSE);
    match variable {
        // Construction stage.
        0x40 => {
            let stage = if is_house(tile) {
                u32::from(world().get_house_building_stage(tile))
            } else {
                0
            };
            stage | crate::tile_map::tile_hash_2bit(map().tile_x(tile), map().tile_y(tile)) << 2
        }
        // Building age.
        0x41 => {
            if is_house(tile) {
                world().get_house_age(tile).base() as u32
            } else {
                0
            }
        }
        // Town zone.
        0x42 => {
            let map = map();
            u32::from(
                // SAFETY: The scope's live town.
                unsafe { super::get_town_radius_group(scope.town.town, tile, map) }.to_underlying(),
            )
        }
        // Terrain type.
        0x43 => crate::newgrf_commons::get_terrain_type(
            world(),
            tile,
            crate::newgrf_commons::TileContext::TCX_NORMAL,
        ),
        // Number of this type of building on the map.
        // SAFETY: The scope's live town and the storage's spec; field reads.
        0x44 => unsafe {
            get_num_houses(
                scope.town.town,
                scope.house_id,
                (*HouseSpec::get(scope.house_id)).class_id,
            )
        },
        // Whether the town is being created or just expanded.
        0x45 => u32::from(crate::genworld::generating()),
        // Current animation frame.
        0x46 => {
            if is_house(tile) {
                u32::from(world().get_animation_frame(tile))
            } else {
                0
            }
        }
        // Position of the house.
        0x47 => map().tile_y(tile) << 16 | map().tile_x(tile),
        // Building counts for old houses with id = parameter.
        0x60 => {
            if parameter < u32::from(NEW_HOUSE_OFFSET) {
                // SAFETY: The scope's live town and the storage's spec; field reads.
                unsafe {
                    get_num_houses(
                        scope.town.town,
                        parameter as HouseID,
                        (*HouseSpec::get(parameter as HouseID)).class_id,
                    )
                }
            } else {
                0
            }
        }
        // Building counts for new houses with id = parameter.
        0x61 => {
            let hs = HouseSpec::get(scope.house_id);
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads.
            if !unsafe { (*hs).grf_prop.has_grf_file() } {
                return 0;
            }
            let house = unsafe {
                (*crate::override_manager::house_mngr())
                    .get_id(parameter as HouseID, (*hs).grf_prop.props.grfid)
            };
            if house == INVALID_HOUSE_ID {
                0
            } else {
                // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                unsafe { get_num_houses(scope.town.town, house, (*HouseSpec::get(house)).class_id) }
            }
        }
        // Land info for nearby tiles.
        0x62 => crate::newgrf_commons::get_nearby_tile_information(
            world(),
            get_nearby_tile(world(), parameter as u8, tile, true, Axis::INVALID_AXIS),
            // SAFETY: A resolver's file is live while it resolves.
            unsafe { s.resolver_grffile_of(ro) }.grf_version() >= 8,
        ),
        // Current animation frame of nearby house tiles.
        0x63 => {
            let tile = get_nearby_tile(world(), parameter as u8, tile, true, Axis::INVALID_AXIS);
            if is_house(tile) {
                u32::from(world().get_animation_frame(tile))
            } else {
                0
            }
        }
        // Cargo acceptance history of nearby stations
        0x64 => unsafe {
            acceptance_history(
                s,
                CargoTypes::from_base(scope.watched_cargo_triggers),
                tile,
                ro,
                parameter,
                map(),
            )
        },
        // Distance test for some house types.
        0x65 => unsafe {
            get_distance_from_nearby_house(s, parameter as u8, tile, scope.house_id, map())
        },
        // Class and ID of nearby house tile.
        0x66 => {
            let testtile =
                get_nearby_tile(world(), parameter as u8, tile, true, Axis::INVALID_AXIS);
            if !is_house(testtile) {
                return u32::MAX;
            }
            let nearby_house_id = world().get_house_type(testtile);
            let hs = HouseSpec::get(nearby_house_id);
            // SAFETY (each load of `hs` below): The spec storage's contract (`house.rs`);
            // field-sized loads.
            // SAFETY: The evaluating record.
            let grffile = unsafe { (*ro).grffile };
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            let same_file = if unsafe { (*hs).grf_prop.props.grffile } == grffile.cast() {
                1
            } else {
                2
            };
            // Information about the grf local classid if the house has a class.
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            let class_id = unsafe { (*hs).class_id };
            let houseclass = if class_id == HOUSE_NO_CLASS {
                0
            } else {
                // SAFETY: The class table's contract; one element read.
                let local_class = unsafe { (&*CLASSES.get())[usize::from(class_id)].class_id };
                same_file << 8 | u32::from(local_class)
            };
            // Old house type or grf-local houseid.
            let local_houseid = if nearby_house_id < NEW_HOUSE_OFFSET {
                u32::from(nearby_house_id)
            } else {
                // Spec only allows 8 bits, so all local-ids above 254 are clamped.
                same_file << 8
                    // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                    | u32::from(clamp_to_u8(i64::from(unsafe { (*hs).grf_prop.props.local_id })))
            };
            houseclass << 16 | local_houseid
        }
        // GRFID of nearby house tile.
        0x67 => {
            let testtile =
                get_nearby_tile(world(), parameter as u8, tile, true, Axis::INVALID_AXIS);
            if !is_house(testtile) {
                return u32::MAX;
            }
            let house = world().get_house_type(testtile);
            if house < NEW_HOUSE_OFFSET {
                0
            } else {
                // Checking the grffile information via HouseSpec doesn't work in case the
                // newgrf was removed.
                unsafe { (*crate::override_manager::house_mngr()).get_grfid(house) }
            }
        }
        0x7A => {
            let hs = HouseSpec::get(scope.house_id);
            crate::newgrf_badge::get_badge_variable_result(
                // SAFETY: A resolver's file is live while it resolves.
                unsafe { s.resolver_grffile_of(ro) },
                // SAFETY: The spec storage's contract (`house.rs`): the badge vector of a
                // live spec, borrowed for the search alone, which makes no call.
                unsafe { (*hs).badges.as_slice() },
                parameter,
            )
        }
        _ => {
            debug!(grf, 1, "Unhandled house variable 0x{:X}", variable);
            unsafe { *available = false };
            u32::MAX
        }
    }
}
unsafe fn acceptance_history(
    s: &ResolverServices,
    watched_cargo_triggers: CargoTypes,
    tile: TileIndex,
    ro: *const ResolverObject,
    parameter: u32,
    map: Map,
) -> u32 {
    let cargo = crate::cargo_registry::get_cargo_translation(
        parameter as u8,
        // SAFETY: A resolver's file is live while it resolves.
        unsafe { s.resolver_grffile_of(ro) },
        false,
    );
    if !is_valid_cargo_type(cargo) {
        return 0;
    }
    // Extract tile offset. ResolverObject::GetRegister uses this process-wide canonical
    // temporary storage. The fixed 0x100 index satisfies its original <0x110 precondition.
    let register = get_register(0x100) as u32;
    let x_offs = gb(register, 0, 8) as i8;
    let y_offs = gb(register, 8, 8) as i8;
    let offset = map.diff(i32::from(x_offs), i32::from(y_offs));
    let shared = unsafe { &*s.shared };
    let tile = map.wrap_to_map(tile + offset, crate::map_func::World::new(shared).size_y());
    let c = crate::station::Ctx::from_shared(shared);
    let mut stations =
        crate::station::StationFinder::new(crate::tilearea::TileArea { tile, w: 1, h: 1 });
    let list = std::ptr::from_ref(stations.get_stations(&c));
    // Collect acceptance stats.
    let mut result = 0;
    // SAFETY: The call-local finder's set; each visit reads canonical status only.
    unsafe {
        crate::station::for_each_station(list, |near| {
            let ge = crate::base_station_base::goods(near.station, cargo);
            // Read only canonical status, then use the shared pure conversion.
            result |= u32::from(crate::station_base::goods_entry::convert_state(
                (*ge).status,
            ));
        });
    }
    // Cargo triggered CB 148?
    if watched_cargo_triggers.has_bit(cargo) {
        crate::bitmath_func::set_bit(&mut result, 4);
    }
    result
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDTownScope" ["probe"] => TownScope { town, readonly };
}

/// Immutable process-lifetime native leaves, installed on house-class reset
/// before any callback.
static REGISTRY: GameState<*const ResolverServices> = GameState::new(std::ptr::null());
/// Install `s` as the house resolver table and return the previous one.
pub(crate) fn exchange(s: *const ResolverServices) -> *const ResolverServices {
    REGISTRY.exchange(s)
}
pub(super) fn services<'a>() -> &'a ResolverServices {
    // SAFETY: ResetHouses installs before use. Table is immutable and process-live.
    unsafe { REGISTRY.table() }
}
/// The arguments of `HouseResolverObject`'s constructor and of `GetHouseCallback`, under the
/// constructor's parameter names.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CallbackArgs {
    /// %Town containing the house.
    town: *mut Town,
    /// Cargo types that triggered the watched cargo callback.
    watched_cargo_triggers: u64,
    /// First parameter (var 10) of the callback.
    param1: u32,
    /// Second parameter (var 18) of the callback.
    param2: u32,
    /// %Tile containing the house.
    tile: u32,
    /// The house's 'view'.
    view: i32,
    /// House to query.
    house_id: u16,
    /// Callback ID.
    callback: u16,
    /// Random bits during construction checks.
    initial_random_bits: u8,
    /// House is still under construction.
    not_yet_constructed: bool,
}
impl CallbackArgs {
    /// The constructor's arguments with its defaults: no callback, no parameters, a
    /// constructed house, no random bits, no watched cargo and view 0.
    pub(crate) const fn new(house_id: HouseID, tile: TileIndex, town: *mut Town) -> Self {
        Self {
            town,
            watched_cargo_triggers: 0,
            param1: 0,
            param2: 0,
            tile: tile.base(),
            view: 0,
            house_id,
            callback: CallbackID::CBID_NO_CALLBACK.to_underlying(),
            initial_random_bits: 0,
            not_yet_constructed: false,
        }
    }
    /// The arguments of `CBID_HOUSE_CUSTOM_NAME`, which gets whether the house is completed.
    pub(super) fn custom_name(
        house_id: HouseID,
        tile: TileIndex,
        town: *mut Town,
        house_completed: bool,
    ) -> Self {
        Self {
            param1: u32::from(house_completed),
            callback: CallbackID::CBID_HOUSE_CUSTOM_NAME.to_underlying(),
            ..Self::new(house_id, tile, town)
        }
    }
    /// The arguments for a house that a window shows, which stands nowhere. The original's window
    /// passes the house's view in the place of `initial_random_bits`, and none as the view.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original passes the int of the view to a uint8_t"
    )]
    pub(super) const fn in_gui(house_id: HouseID, callback: CallbackID, view: i32) -> Self {
        Self {
            callback: callback.to_underlying(),
            initial_random_bits: view as u8,
            not_yet_constructed: true,
            ..Self::new(house_id, TileIndex::INVALID_TILE, std::ptr::null_mut())
        }
    }
}
impl CallbackArgs {
    /// The arguments for a house that stands nowhere, with the first parameter of the callback.
    pub(super) const fn prototype(house_id: HouseID, callback: CallbackID, param1: u32) -> Self {
        Self {
            param1,
            ..Self::in_gui(house_id, callback, 0)
        }
    }
}
impl RandomTriggersBase for HouseRandomTriggers {
    fn base(self) -> u32 {
        u32::from(self.base())
    }
    fn from_base(value: u32) -> Self {
        Self::from_base(value as u8)
    }
}
/// `GetHouseSpecGrf`: retrieve the grf file associated with a house, which may be null.
fn get_house_spec_grf(house_id: HouseID) -> *const crate::newgrf::GRFFile {
    let hs = HouseSpec::get(house_id);
    if hs.is_null() {
        std::ptr::null()
    } else {
        // SAFETY: The spec storage's contract (`house.rs`); one field-sized load.
        unsafe { (*hs).grf_prop.props.grffile.cast() }
    }
}
impl TownScope {
    /// `TownScopeResolver::TownScopeResolver`: resolver of a town scope; `t` is the %Town of
    /// the scope and `readonly` whether the scope may not change persistent storage of the
    /// town.
    pub(crate) fn new(t: *mut Town, readonly: bool) -> Self {
        Self { town: t, readonly }
    }
}
/// The table over the town tables `towns` and the shared table `shared`.
#[cfg(test)]
pub(crate) const fn town_scope_table(
    towns: *const Leaves,
    shared: *const Services,
) -> ResolverServices {
    ResolverServices { shared, towns }
}
#[cfg(test)]
impl HouseScope {
    /// The scope's tile.
    pub(crate) const fn tile(&self) -> TileIndex {
        TileIndex::from_base(self.tile)
    }
}
#[cfg(test)]
impl TownScope {
    /// The scope's town.
    pub(crate) const fn town(&self) -> *mut Town {
        self.town
    }
    /// Whether the scope may not change persistent storage of the town.
    pub(crate) const fn readonly(&self) -> bool {
        self.readonly
    }
}
/// The holder of a resolver's `std::optional<TownScopeResolver> town_scope`, which its
/// `GetTown` tests and fills.
pub(crate) trait TownHolder {
    /// What `GetTown` returns: a scope value, or the C++ scope's address.
    type Scope;
    /// `town_scope.has_value()`, and the scope if it has one.
    fn existing(&mut self) -> Option<Self::Scope>;
    /// `town_scope.emplace(*this, t, readonly)`.
    fn emplace(&mut self, t: *mut Town, readonly: bool) -> Self::Scope;
}
/// The optional of a Rust-built object.
pub(crate) struct RustTownHolder(*mut Option<TownScope>);
impl RustTownHolder {
    /// The holder of the member `town_scope` of a Rust-built object, which outlives the
    /// holder.
    pub(crate) const fn new(town_scope: *mut Option<TownScope>) -> Self {
        Self(town_scope)
    }
}
impl TownHolder for RustTownHolder {
    type Scope = ScopeResolver;
    /// The value over the held scope.
    fn existing(&mut self) -> Option<ScopeResolver> {
        // SAFETY: The object outlives its evaluation, and no other access to the member is
        // live.
        unsafe { (*self.0).as_ref() }.map(|town| {
            ScopeResolver::new(
                ScopeClass::TOWN,
                ScopeData {
                    town: std::ptr::from_ref(town),
                },
            )
        })
    }
    fn emplace(&mut self, t: *mut Town, readonly: bool) -> ScopeResolver {
        let town = TownScope::new(t, readonly);
        // SAFETY: As `existing`.
        let town = unsafe { (*self.0).insert(town) };
        ScopeResolver::new(
            ScopeClass::TOWN,
            ScopeData {
                town: std::ptr::from_ref(town),
            },
        )
    }
}
/// The `std::optional<TownScopeResolver>` of a C++-built object, through its feature's two
/// bindings.
pub(crate) struct NativeTownHolder {
    /// The C++ resolver object.
    ro: *mut c_void,
    /// `town_scope.has_value() ? &*town_scope : nullptr`.
    existing_town: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    /// `&town_scope.emplace(*this, t, readonly)`.
    make_town: unsafe extern "C" fn(*mut c_void, *mut Town, bool) -> *mut c_void,
}
impl NativeTownHolder {
    /// The holder of the C++ object `ro`, through its feature's two bindings.
    pub(crate) const fn new(
        ro: *mut c_void,
        existing_town: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        make_town: unsafe extern "C" fn(*mut c_void, *mut Town, bool) -> *mut c_void,
    ) -> Self {
        Self {
            ro,
            existing_town,
            make_town,
        }
    }
}
impl TownHolder for NativeTownHolder {
    type Scope = *mut c_void;
    fn existing(&mut self) -> Option<*mut c_void> {
        // SAFETY: A live C++ object.
        let town = unsafe { (self.existing_town)(self.ro) };
        (!town.is_null()).then_some(town)
    }
    fn emplace(&mut self, t: *mut Town, readonly: bool) -> *mut c_void {
        // SAFETY: A live C++ object and town.
        unsafe { (self.make_town)(self.ro, t, readonly) }
    }
}
/// `TownScopeResolver::TownScopeResolver`, for the C++ scope's constructor.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_scope_new(t: *mut Town, readonly: bool) -> TownScope {
    TownScope::new(t, readonly)
}
impl HouseScope {
    /// `HouseScopeResolver::HouseScopeResolver`: constructor of a house scope resolver.
    pub(crate) fn new(
        house_id: HouseID,
        tile: TileIndex,
        town: *mut Town,
        not_yet_constructed: bool,
        initial_random_bits: u8,
        watched_cargo_triggers: CargoTypes,
        view: i32,
    ) -> Self {
        Self {
            town: TownScope::new(town, not_yet_constructed),
            watched_cargo_triggers: watched_cargo_triggers.base(),
            tile: tile.base(),
            view,
            house_id,
            initial_random_bits: u16::from(initial_random_bits),
            not_yet_constructed,
        }
    }
}
/// The body of `HouseResolverObject`'s constructor: the tile assertion, then the root group
/// of `ro`.
///
/// # Safety
/// `ro` is the object's live record.
unsafe fn house_resolver_object_body(
    map: &World<'_>,
    ro: *mut ResolverObject,
    house_id: HouseID,
    tile: TileIndex,
    not_yet_constructed: bool,
) {
    // Tile must be valid and a house tile, unless not yet constructed in which case it may also
    // be INVALID_TILE.
    native_assert!(
        (map.is_valid_tile(tile)
            && (not_yet_constructed || map.is_tile_type(tile, TileType::MP_HOUSE)))
            || (not_yet_constructed && tile == TileIndex::INVALID_TILE)
    );

    let spec = HouseSpec::get(house_id);
    // SAFETY: The spec storage's contract (`house.rs`); field-sized loads.
    let group = unsafe { (*spec).grf_prop.sprite_group(!not_yet_constructed) };
    // SAFETY: The caller's contract.
    unsafe { (*ro).root_spritegroup = group };
}
/// `HouseResolverObject`: resolver object to be used for houses (feature 07 spritegroups).
pub(crate) struct HouseResolverObject {
    /// The base resolver.
    base: SpecializedResolverObject<HouseRandomTriggers>,
    /// The house scope.
    house_scope: HouseScope,
    /// The town scope.
    town_scope: TownScope,
}
impl HouseResolverObject {
    /// `HouseResolverObject::HouseResolverObject`: construct a resolver for a house.
    pub(crate) fn new(args: &CallbackArgs) -> Self {
        Self::in_world(&World::new(services().shared()), args)
    }
    /// [`Self::new`], for a caller that holds a view of the map.
    pub(super) fn in_world(world: &World<'_>, args: &CallbackArgs) -> Self {
        let tile = TileIndex::from_base(args.tile);
        let mut object = Self {
            base: SpecializedResolverObject::new(ResolverObject::new(
                get_house_spec_grf(args.house_id),
                CallbackID::from_underlying(args.callback),
                args.param1,
                args.param2,
            )),
            house_scope: HouseScope::new(
                args.house_id,
                tile,
                args.town,
                args.not_yet_constructed,
                args.initial_random_bits,
                CargoTypes::from_base(args.watched_cargo_triggers),
                args.view,
            ),
            // Don't access StorePSA if house is not yet constructed.
            town_scope: TownScope::new(args.town, args.not_yet_constructed),
        };
        // SAFETY: The object's own record.
        unsafe {
            house_resolver_object_body(
                world,
                &raw mut object.base.base,
                args.house_id,
                tile,
                args.not_yet_constructed,
            );
        }
        object
    }
    /// `SpecializedResolverObject::SetWaitingRandomTriggers`.
    pub(super) fn set_waiting_random_triggers(&mut self, triggers: HouseRandomTriggers) {
        // SAFETY: The object's own record.
        unsafe {
            SpecializedResolverObject::set_waiting_random_triggers(&raw mut self.base, triggers);
        }
    }
    /// `SpecializedResolverObject::GetUsedRandomTriggers`.
    pub(super) fn get_used_random_triggers(&self) -> HouseRandomTriggers {
        // SAFETY: The object's own record.
        unsafe { SpecializedResolverObject::get_used_random_triggers(&raw const self.base) }
    }
    /// The object of `DoTriggerHouseRandomisation`: `HouseResolverObject object(hid, tile,
    /// town, CBID_RANDOM_TRIGGER)`.
    pub(super) fn random_trigger(house_id: HouseID, tile: TileIndex, town: *mut Town) -> Self {
        Self::new(&CallbackArgs {
            callback: CallbackID::CBID_RANDOM_TRIGGER.to_underlying(),
            ..CallbackArgs::new(house_id, tile, town)
        })
    }
}

impl ResolverObjectMethods<'static> for HouseResolverObject {
    fn sprite_groups(&self) -> &'static crate::newgrf_spritegroup::Services {
        services().shared().sprite_groups()
    }
    /// The record, with the house's scopes bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        self.base.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::HOUSE,
                ScopeData {
                    house: &raw const self.house_scope,
                },
            ),
            parent_scope: ScopeResolver::new(
                ScopeClass::TOWN,
                ScopeData {
                    town: &raw const self.town_scope,
                },
            ),
            ..ResolverScopes::of(ResolverClass::HOUSE, std::ptr::null_mut())
        };
        &raw mut self.base.base
    }
    fn resolver_object(&self) -> &ResolverObject {
        &self.base.base
    }
}
/// `GetHouseCallback`, with `regs100`.
pub(super) fn get_house_callback_args(args: &CallbackArgs, regs100: RegisterSpan) -> u16 {
    let mut object = HouseResolverObject::new(args);
    object.resolve_callback(regs100)
}
/// `GetHouseCallback` without parameters, for a house on its tile and a caller that holds a view of
/// the map. `town` is the tile's town.
pub(super) fn get_house_tile_callback(
    world: &World<'_>,
    callback: CallbackID,
    house_id: HouseID,
    town: *mut Town,
    tile: TileIndex,
) -> u16 {
    let args = CallbackArgs {
        callback: callback.to_underlying(),
        ..CallbackArgs::new(house_id, tile, town)
    };
    HouseResolverObject::in_world(world, &args).resolve_callback(RegisterSpan::EMPTY)
}
/// `GetHouseCallback`: direct owner entry for lifecycle, production, acceptance and animation.
///
/// # Safety
/// `town` is a live town, or null for a house not yet constructed.
pub(super) unsafe fn get_house_callback(
    callback: CallbackID,
    param1: u32,
    param2: u32,
    house_id: HouseID,
    town: *mut Town,
    tile: TileIndex,
    not_yet_constructed: bool,
) -> u16 {
    get_house_callback_args(
        &CallbackArgs {
            param1,
            param2,
            callback: callback.to_underlying(),
            not_yet_constructed,
            ..CallbackArgs::new(house_id, tile, town)
        },
        RegisterSpan::EMPTY,
    )
}
/// `GetHouseCallback(CBID_HOUSE_ALLOW_CONSTRUCTION, ...)` with `Convert8bitBooleanCallback`
/// (`TryBuildTownHouse`): whether the house may be built here.
///
/// # Safety
/// `town` is a live town.
pub(super) unsafe fn allow_construction(
    town: *mut Town,
    tile: TileIndex,
    hs: *const HouseSpec,
    house: HouseID,
    random_bits: u8,
) -> bool {
    let result = get_house_callback_args(
        &CallbackArgs {
            callback: CallbackID::CBID_HOUSE_ALLOW_CONSTRUCTION.to_underlying(),
            initial_random_bits: random_bits,
            not_yet_constructed: true,
            ..CallbackArgs::new(house, tile, town)
        },
        RegisterSpan::EMPTY,
    );
    result == crate::newgrf_callbacks::CALLBACK_FAILED
        || crate::newgrf_commons::convert_8bit_boolean_callback(
            // SAFETY: The spec storage's contract (`house.rs`); a house whose callback
            // answered has a live file.
            unsafe {
                crate::newgrf::GRFFileRef::of(
                    services().shared(),
                    (*hs).grf_prop.props.grffile.cast(),
                )
            },
            CallbackID::CBID_HOUSE_ALLOW_CONSTRUCTION,
            result,
        )
}
/// `HouseResolverObject::GetDebugID`: the house's local ID.
///
/// # Safety
/// `scope` is the object's live house scope.
pub(crate) unsafe fn house_get_debug_id(scope: *const HouseScope) -> u32 {
    // SAFETY: The caller's contract.
    let house_id = unsafe { (*scope).house_id };
    // SAFETY: The spec storage's contract (`house.rs`); one field-sized load.
    u32::from(unsafe { (*HouseSpec::get(house_id)).grf_prop.props.local_id })
}
/// `HouseResolverObject::GetScope`'s choice: `house_scope` for `VSG_SCOPE_SELF`, `town_scope`
/// for `VSG_SCOPE_PARENT`, else `ResolverObject::GetScope`'s `default_scope`.
pub(crate) fn house_get_scope<T>(
    scope: VarSpriteGroupScope,
    house_scope: T,
    town_scope: T,
    default_scope: T,
) -> T {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF => house_scope,
        VarSpriteGroupScope::VSG_SCOPE_PARENT => town_scope,
        _ => default_scope,
    }
}
/// `TownResolverObject::GetScope`'s choice: `town_scope` for `VSG_SCOPE_SELF`, else
/// `ResolverObject::GetScope`'s `default_scope`.
pub(crate) fn town_get_scope<T>(scope: VarSpriteGroupScope, town_scope: T, default_scope: T) -> T {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF => town_scope,
        _ => default_scope,
    }
}

/// `GetSimpleHouseCallback`: simple wrapper for `GetHouseCallback` to keep the animation
/// unified.
///
/// # Safety
/// `town` is a live town, and `spec` an element of the house spec table.
pub(crate) unsafe fn get_simple_house_callback(
    callback: CallbackID,
    param1: u32,
    param2: u32,
    spec: *const HouseSpec,
    town: *mut Town,
    tile: TileIndex,
    extra_data: CargoTypes,
) -> u16 {
    let house = HouseSpec::index(spec);
    get_house_callback_args(
        &CallbackArgs {
            watched_cargo_triggers: extra_data.base(),
            param1,
            param2,
            callback: callback.to_underlying(),
            ..CallbackArgs::new(house, tile, town)
        },
        RegisterSpan::EMPTY,
    )
}

/// Helper class for animation control.
pub(crate) struct HouseAnimationBase;

impl crate::newgrf_animation_base::AnimationBase for HouseAnimationBase {
    type Tspec = HouseSpec;
    type Tobj = Town;
    type Textra = CargoTypes;
    type Tframehelper = crate::newgrf_animation_base::TileAnimationFrameAnimationHelper;
    type CallbackMasks = HouseCallbackMasks;

    const CB_ANIMATION_SPEED: CallbackID = CallbackID::CBID_HOUSE_ANIMATION_SPEED;
    const CB_ANIMATION_NEXT_FRAME: CallbackID = CallbackID::CBID_HOUSE_ANIMATION_NEXT_FRAME;

    const CBM_ANIMATION_SPEED: HouseCallbackMask = HouseCallbackMask::AnimationSpeed;
    const CBM_ANIMATION_NEXT_FRAME: HouseCallbackMask = HouseCallbackMask::AnimationNextFrame;

    #[allow(
        unsafe_code,
        reason = "the callback, under the animation module's contract"
    )]
    fn get_callback(
        callback: CallbackID,
        param1: u32,
        param2: u32,
        spec: *const HouseSpec,
        obj: *mut Town,
        tile: TileIndex,
        extra_data: CargoTypes,
    ) -> u16 {
        // SAFETY: The animation module's contract: a live town and a spec of the table.
        unsafe { get_simple_house_callback(callback, param1, param2, spec, obj, tile, extra_data) }
    }
    // SAFETY (each load below): The animation module's contract: `spec` is a live spec of
    // the table (`house.rs`); one field-sized load.
    fn animation_speed(spec: *const HouseSpec) -> u8 {
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        unsafe { (*spec).animation.speed }
    }
    fn animation_frames(spec: *const HouseSpec) -> u8 {
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        unsafe { (*spec).animation.frames }
    }
    fn animation_status(spec: *const HouseSpec) -> crate::newgrf_animation_type::AnimationStatus {
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        unsafe { (*spec).animation.status }
    }
    fn callback_mask(spec: *const HouseSpec) -> HouseCallbackMasks {
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        unsafe { (*spec).callback_mask }
    }
    fn grffile(spec: *const HouseSpec) -> *const crate::newgrf::GRFFile {
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        unsafe { (*spec).grf_prop.props.grffile.cast() }
    }
    fn grfid(spec: *const HouseSpec) -> u32 {
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        unsafe { (*spec).grf_prop.props.grfid }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        NativeVec, PersistentStorageRef, ResolverObject, ResolverServices, TileIndex, Town,
        TownScope, town_get_variable, town_store_psa,
    };
    use crate::newgrf::GrfSpecFeature;
    use crate::newgrf_spritegroup::set_register;
    use crate::newgrf_storage::evidence_tests::fixture::TestStorages;
    use crate::town_type::TownID;
    use std::ffi::c_void;
    use std::ptr;

    /// `AllocateHouseClassID`: the class IDs of a file are its own, in the order the files ask
    /// for them from 1 on, and start over at `ResetHouseClassIDs`.
    #[test]
    fn house_classes_are_numbered_per_file() {
        let (one, other) = (0x4091_2345, 0x4095_4321);
        let allocate = |classes: &[(u8, u32)]| -> Vec<_> {
            super::reset_house_classes();
            classes
                .iter()
                .map(|(class, file)| super::allocate_house_class_id(*class, *file))
                .collect()
        };
        assert_eq!(allocate(&[(42, one), (42, other), (42, one)]), [1, 2, 1]);
        // Class 0 of file 0 is not the entry of `HOUSE_NO_CLASS`.
        assert_eq!(allocate(&[(7, other), (42, one), (0, 0)]), [1, 2, 3]);
        super::reset_house_classes();
    }

    /// `TownScopeResolver::StorePSA` and the `0x7C` case of `GetVariable`. A read-only
    /// scope stores nothing before it reads the file; a resolver without a file and a
    /// foreign GRFID in register `0x100` store nothing. Otherwise a write goes to the
    /// storage with the file's GRFID among several, or creates one with that GRFID,
    /// `GSF_FAKE_TOWNS` and the town's tile, even for a zero value, and appends it to
    /// `psa_list`. The read takes the GRFID in register `0x100`, or the
    /// file's for `0xFFFFFFFF`, and reads zero without a file or a matching storage.
    #[test]
    #[allow(
        unsafe_code,
        reason = "stand-in town, files and resolvers in an isolated child"
    )]
    fn store_psa_and_read_go_to_the_storage_of_the_grfid() {
        crate::services_assert::isolate_test!(isolate_test_record);
        let storages = TestStorages::new();
        let shared = Box::leak(Box::new(crate::test_tables::SHARED));
        let s = ResolverServices {
            shared,
            ..ResolverServices::TEST_TABLE
        };
        let mut town = Town::new(TownID::from_base(0), TileIndex::from_base(0x0304));
        let t = &raw mut town;
        let (own, other) = (0x3931_2345_u32, 0x3935_4321_u32);
        let own_record = crate::newgrf::GRFFile {
            grfid: own,
            ..crate::newgrf::GRFFile::new()
        };
        let own_file: *const c_void = (&raw const own_record).cast();
        let no_file: *const c_void = ptr::null();
        let scope = |readonly| TownScope { town: t, readonly };
        let record = |file: &*const c_void| {
            ResolverObject::new(
                file.cast(),
                crate::newgrf_callbacks::CallbackID::from_underlying(0),
                0,
                0,
            )
        };
        // SAFETY (each call): the scope's town, the files and the records are live.
        let store = |file: &*const c_void, readonly, pos, value| unsafe {
            let ro = record(file);
            town_store_psa(&s, &scope(readonly), &raw const ro, pos, value);
        };
        let read = |file: &*const c_void| {
            let mut available = true;
            let ro = record(file);
            // SAFETY: as above.
            let value = unsafe {
                town_get_variable(
                    &s,
                    &scope(false),
                    &raw const ro,
                    0x7C,
                    0,
                    &raw mut available,
                )
            };
            (value, available)
        };
        // SAFETY: the live town; the copy ends the borrow.
        let list = || unsafe { (*t).psa_list.to_vec() };
        let count = || list().len();
        // SAFETY: as above.
        let set_list = |list: Vec<_>| unsafe { (*t).psa_list = NativeVec::from_vec(list) };

        set_register(0x100, -1);
        store(&own_file, true, 0, 7);
        assert_eq!(count(), 0);
        store(&no_file, false, 0, 7);
        assert_eq!(count(), 0);
        set_register(0x100, other.cast_signed());
        store(&own_file, false, 0, 7);
        assert_eq!(count(), 0);

        // An existing storage of another file stays untouched.
        let towns = GrfSpecFeature::GSF_FAKE_TOWNS;
        let foreign = storages.add(other, towns, 0);
        set_list(vec![foreign.as_ptr()]);
        set_register(0x100, -1);
        store(&own_file, false, 256, 0);
        let members = [(other, towns, 0), (own, towns, 0x0304)];
        assert_eq!(storages.members(), members);
        assert_eq!(count(), 2);
        set_register(0x100, own.cast_signed());
        store(&own_file, false, 0, 77);
        set_register(0x100, -1);
        store(&own_file, false, 1, 78);
        assert_eq!(storages.members(), members);
        // SAFETY: the storage the first write created.
        let mine = unsafe { PersistentStorageRef::of_live(list()[1]) };
        let values = (mine.get_value(0), mine.get_value(1), foreign.get_value(0));
        assert_eq!(values, (77, 78, 0));
        foreign.store_value(0, 99);
        assert_eq!(read(&own_file), (77, true));
        assert_eq!(read(&no_file), (0, true));
        set_register(0x100, other.cast_signed());
        assert_eq!(read(&no_file), (99, true));
        set_register(0x100, 0x1234);
        assert_eq!(read(&own_file), (0, true));
        assert_eq!(crate::services_assert::failure_count(), 0);
    }

    /// Helper: verify distinct `Purchase` vs `Default` sprite-group routing and prospective
    /// `initial_random_bits` vs live map `random_bits`, clearing both slots before locals drop.
    #[expect(
        unsafe_code,
        reason = "installs and clears temporary test sprite groups on a test house spec"
    )]
    fn assert_house_prospective_vs_live_groups(
        first: u16,
        origin: TileIndex,
        town: *mut Town,
        default_program: *const crate::newgrf_spritegroup::SpriteGroup,
    ) {
        use super::{CallbackArgs, get_house_callback_args};
        use crate::house::HouseSpec;
        use crate::newgrf_callbacks::CallbackID;
        use crate::newgrf_commons::StandardSpriteGroup;
        use crate::newgrf_spritegroup::{
            CallbackResultSpriteGroup, RandomizedSpriteGroup, RandomizedSpriteGroupCompareMode,
            RegisterSpan, SpriteGroup, SpriteGroupID, VarSpriteGroupScope,
        };

        let p0 = CallbackResultSpriteGroup {
            base: SpriteGroup::of::<CallbackResultSpriteGroup>(SpriteGroupID::Invalid),
            result: 10,
        };
        let p1 = CallbackResultSpriteGroup {
            base: SpriteGroup::of::<CallbackResultSpriteGroup>(SpriteGroupID::Invalid),
            result: 11,
        };
        let random_purchase = RandomizedSpriteGroup {
            base: SpriteGroup::of::<RandomizedSpriteGroup>(SpriteGroupID::Invalid),
            var_scope: VarSpriteGroupScope::VSG_SCOPE_SELF,
            cmp_mode: RandomizedSpriteGroupCompareMode::RSG_CMP_ANY,
            triggers: 1,
            count: 0,
            lowest_randbit: 0,
            groups: NativeVec::from_vec(vec![&raw const p0.base, &raw const p1.base]),
        };
        let l0 = CallbackResultSpriteGroup {
            base: SpriteGroup::of::<CallbackResultSpriteGroup>(SpriteGroupID::Invalid),
            result: 20,
        };
        let l1 = CallbackResultSpriteGroup {
            base: SpriteGroup::of::<CallbackResultSpriteGroup>(SpriteGroupID::Invalid),
            result: 21,
        };
        let random_live = RandomizedSpriteGroup {
            base: SpriteGroup::of::<RandomizedSpriteGroup>(SpriteGroupID::Invalid),
            var_scope: VarSpriteGroupScope::VSG_SCOPE_SELF,
            cmp_mode: RandomizedSpriteGroupCompareMode::RSG_CMP_ANY,
            triggers: 1,
            count: 0,
            lowest_randbit: 0,
            groups: NativeVec::from_vec(vec![&raw const l0.base, &raw const l1.base]),
        };

        // 1. Purchase = random_purchase (10/11), Default = deterministic program (7): proves
        // prospective construction takes Purchase while live callback takes Default.
        // SAFETY: Test house spec is live; pointers are cleared before locals drop.
        unsafe {
            let prop = &mut (*HouseSpec::get(first)).grf_prop;
            prop.set_sprite_group(
                StandardSpriteGroup::Purchase,
                &raw const random_purchase.base,
            );
            prop.set_sprite_group(StandardSpriteGroup::Default, default_program);
        }
        let cb_prospective_p = get_house_callback_args(
            &CallbackArgs {
                callback: CallbackID::CBID_HOUSE_ALLOW_CONSTRUCTION.to_underlying(),
                not_yet_constructed: true,
                initial_random_bits: 0xA5,
                ..CallbackArgs::new(first, origin, town)
            },
            RegisterSpan::EMPTY,
        );
        let cb_live_prog = get_house_callback_args(
            &CallbackArgs {
                callback: CallbackID::CBID_HOUSE_PRODUCE_CARGO.to_underlying(),
                ..CallbackArgs::new(first, origin, town)
            },
            RegisterSpan::EMPTY,
        );
        assert_eq!((cb_prospective_p, cb_live_prog), (11, 7));

        // 2. Purchase = random_purchase (10/11), Default = distinct random_live (20/21): proves
        // prospective uses initial_random_bits on Purchase while live uses map random_bits on Default.
        // SAFETY: Test house spec is live; pointers are cleared immediately below.
        unsafe {
            let prop = &mut (*HouseSpec::get(first)).grf_prop;
            prop.set_sprite_group(StandardSpriteGroup::Default, &raw const random_live.base);
        }
        let cb_prospective_1 = get_house_callback_args(
            &CallbackArgs {
                callback: CallbackID::CBID_HOUSE_ALLOW_CONSTRUCTION.to_underlying(),
                not_yet_constructed: true,
                initial_random_bits: 0xA5,
                ..CallbackArgs::new(first, origin, town)
            },
            RegisterSpan::EMPTY,
        );
        let cb_prospective_0 = get_house_callback_args(
            &CallbackArgs {
                callback: CallbackID::CBID_HOUSE_ALLOW_CONSTRUCTION.to_underlying(),
                not_yet_constructed: true,
                initial_random_bits: 0xA4,
                ..CallbackArgs::new(first, origin, town)
            },
            RegisterSpan::EMPTY,
        );
        let cb_live_rand = get_house_callback_args(
            &CallbackArgs {
                callback: CallbackID::CBID_HOUSE_PRODUCE_CARGO.to_underlying(),
                ..CallbackArgs::new(first, origin, town)
            },
            RegisterSpan::EMPTY,
        );
        assert_eq!(
            (cb_prospective_1, cb_prospective_0, cb_live_rand),
            (11, 10, 20)
        );

        // SAFETY: Clear temporary sprite group pointers before locals drop.
        unsafe {
            let prop = &mut (*HouseSpec::get(first)).grf_prop;
            prop.set_sprite_group(StandardSpriteGroup::Purchase, ptr::null());
            prop.set_sprite_group(StandardSpriteGroup::Default, ptr::null());
        }
    }

    /// Helper: run a real Action2 `DeterministicSpriteGroup` storing `variable` into reg `0x101`
    /// through production `get_house_callback_args` across construction, production, and prototype
    /// contexts, plus `grf_version` 7 vs 8 for `0x62` via field-sized writes on the single stable
    /// `grf_ptr`, and distinct `Purchase` vs `Default` randomized routing.
    #[expect(
        unsafe_code,
        reason = "installs temporary test sprite groups and writes grf_version via stable pointer"
    )]
    fn assert_house_action2_callback_matrix(
        first: u16,
        origin: TileIndex,
        town: *mut Town,
        grf_ptr: *mut crate::newgrf::GRFFile,
    ) {
        use super::{CallbackArgs, get_house_callback_args};
        use crate::cargo_type::CargoTypes;
        use crate::house::{HouseSpec, TOWN_HOUSE_COMPLETED};
        use crate::newgrf_callbacks::CallbackID;
        use crate::newgrf_commons::StandardSpriteGroup;
        use crate::newgrf_spritegroup::{
            CallbackResultSpriteGroup, DeterministicSpriteGroup, DeterministicSpriteGroupAdjust,
            DeterministicSpriteGroupAdjustOperation, DeterministicSpriteGroupAdjustType,
            DeterministicSpriteGroupResult, DeterministicSpriteGroupSize, RegisterSpan,
            SpriteGroup, SpriteGroupID, VarSpriteGroupScope,
        };

        let ok = CallbackResultSpriteGroup {
            base: SpriteGroup::of::<CallbackResultSpriteGroup>(SpriteGroupID::Invalid),
            result: 7,
        };
        let err = CallbackResultSpriteGroup {
            base: SpriteGroup::of::<CallbackResultSpriteGroup>(SpriteGroupID::Invalid),
            result: 0x7FFE,
        };
        let mut program = DeterministicSpriteGroup {
            var_scope: VarSpriteGroupScope::VSG_SCOPE_SELF,
            size: DeterministicSpriteGroupSize::DSG_SIZE_DWORD,
            default_result: DeterministicSpriteGroupResult {
                calculated_result: false,
                group: &raw const ok.base,
            },
            error_group: &raw const err.base,
            ..DeterministicSpriteGroup::new(SpriteGroup::of::<DeterministicSpriteGroup>(
                SpriteGroupID::Invalid,
            ))
        };
        let mut eval = |cb: CallbackID,
                        var: u8,
                        param: u8,
                        prospective: bool,
                        tile: TileIndex,
                        view: i32|
         -> u32 {
            program.adjusts = NativeVec::from_vec(vec![
                DeterministicSpriteGroupAdjust {
                    operation: DeterministicSpriteGroupAdjustOperation::DSGA_OP_RST,
                    r#type: DeterministicSpriteGroupAdjustType::DSGA_TYPE_NONE,
                    variable: var,
                    parameter: param,
                    shift_num: 0,
                    and_mask: u32::MAX,
                    add_val: 0,
                    divmod_val: 0,
                    subroutine: ptr::null(),
                },
                DeterministicSpriteGroupAdjust {
                    operation: DeterministicSpriteGroupAdjustOperation::DSGA_OP_STO,
                    r#type: DeterministicSpriteGroupAdjustType::DSGA_TYPE_NONE,
                    variable: 0x1A,
                    parameter: 0,
                    shift_num: 0,
                    and_mask: 0x101,
                    add_val: 0,
                    divmod_val: 0,
                    subroutine: ptr::null(),
                },
            ]);
            // SAFETY: Test house spec is live for the call.
            unsafe {
                let prop = &mut (*HouseSpec::get(first)).grf_prop;
                prop.set_sprite_group(StandardSpriteGroup::Default, &raw const program.base);
                prop.set_sprite_group(StandardSpriteGroup::Purchase, &raw const program.base);
            }
            let mut regs = [0_i32; 2];
            let args = CallbackArgs {
                callback: cb.to_underlying(),
                param1: 0x1234,
                param2: 0x5678,
                not_yet_constructed: prospective,
                initial_random_bits: 0xA5,
                watched_cargo_triggers: CargoTypes::from_base(1).base(),
                view,
                ..CallbackArgs::new(first, tile, town)
            };
            let res = get_house_callback_args(&args, RegisterSpan::from(regs.as_mut_slice()));
            assert_eq!(res, 7, "cb={cb:?} var={var:#x} prospective={prospective}");
            regs[1] as u32
        };

        // SAFETY: Field-sized load from the single stable GRFFile pointer.
        let grfid = unsafe { ptr::addr_of!((*grf_ptr).grfid).read() };
        let hash2 = crate::tile_map::tile_hash_2bit(20, 20) << 2;
        let same_66 = (1 << 8 | 42) << 16 | (1 << 8 | 255);
        // (var, param, expected_construction, expected_production, expected_prototype)
        // Construction runs over `origin` (an existing completed house, matching the retired
        // `house-resolver-console.inc` harness); clear-tile construction is also verified below.
        let matrix: &[(u8, u8, u32, u32, u32)] = &[
            (
                0x40,
                0x00,
                u32::from(TOWN_HOUSE_COMPLETED) | hash2,
                u32::from(TOWN_HOUSE_COMPLETED) | hash2,
                u32::from(TOWN_HOUSE_COMPLETED) | (5 << 2),
            ),
            (0x41, 0x00, 12, 12, 0),
            (0x42, 0x00, 4, 4, 0),
            (0x43, 0x00, 4, 4, 0),
            (0x44, 0x00, 0x04FF_01FF, 0x04FF_01FF, 0),
            (0x45, 0x00, 0, 0, 0),
            (0x46, 0x00, 9, 9, 0),
            (0x47, 0x00, 20 << 16 | 20, 20 << 16 | 20, 0),
            (0x60, 0x00, 0x0000_0302, 0x0000_0302, 0),
            (0x61, 0x45, 0x04FF_01FF, 0x04FF_01FF, 0),
            (0x62, 0x00, 0x0302_1000, 0x0302_1000, 0),
            (0x63, 0x10, 14, 14, 0),
            (0x66, 0x00, same_66, same_66, u32::MAX),
            (0x67, 0x00, grfid, grfid, 0),
        ];
        for &(var, param, exp_con, exp_prod, exp_proto) in matrix {
            let con = eval(
                CallbackID::CBID_HOUSE_ALLOW_CONSTRUCTION,
                var,
                param,
                true,
                origin,
                0,
            );
            let prod = eval(
                CallbackID::CBID_HOUSE_PRODUCE_CARGO,
                var,
                param,
                false,
                origin,
                0,
            );
            let proto = eval(
                CallbackID::CBID_HOUSE_ALLOW_CONSTRUCTION,
                var,
                param,
                true,
                TileIndex::INVALID_TILE,
                5,
            );
            assert_eq!(
                (con, prod, proto),
                (exp_con, exp_prod, exp_proto),
                "var={var:#x} param={param:#x}"
            );
        }
        // Prospective construction over a non-house tile reports stage=0, age=0, frame=0, 0x66=MAX.
        let clear = TileIndex::from_base(20 * 64 + 22);
        let clear_hash2 = crate::tile_map::tile_hash_2bit(22, 20) << 2;
        for (var, expected) in [
            (0x40_u8, clear_hash2),
            (0x41, 0),
            (0x46, 0),
            (0x66, u32::MAX),
        ] {
            assert_eq!(
                eval(
                    CallbackID::CBID_HOUSE_ALLOW_CONSTRUCTION,
                    var,
                    0,
                    true,
                    clear,
                    0
                ),
                expected,
                "clear var={var:#x}"
            );
        }

        // 0x62 under GRF v7 scales tile height by TILE_HEIGHT (8): z=2 -> 16 (0x10).
        // SAFETY: Field-sized write through the single stable GRFFile pointer ends before eval.
        unsafe { ptr::addr_of_mut!((*grf_ptr).grf_version).write(7) };
        assert_eq!(
            eval(
                CallbackID::CBID_HOUSE_PRODUCE_CARGO,
                0x62,
                0x00,
                false,
                origin,
                0
            ),
            0x0310_1000
        );
        // SAFETY: Restore v8 via the same stable pointer before subsequent callbacks.
        unsafe { ptr::addr_of_mut!((*grf_ptr).grf_version).write(8) };

        // 0x45 reflects world generation in all three contexts (including prototype).
        crate::genworld::set_generating(true);
        assert_eq!(
            eval(
                CallbackID::CBID_HOUSE_ALLOW_CONSTRUCTION,
                0x45,
                0x00,
                true,
                TileIndex::INVALID_TILE,
                5,
            ),
            1
        );
        assert_eq!(
            eval(
                CallbackID::CBID_HOUSE_PRODUCE_CARGO,
                0x45,
                0x00,
                false,
                origin,
                0
            ),
            1
        );
        crate::genworld::set_generating(false);

        assert_house_prospective_vs_live_groups(first, origin, town, &raw const program.base);
    }

    /// `HouseScopeResolver::GetVariable` (`0x40..=0x47`, `0x60..=0x67`, `0x7A`, `0xFF`),
    /// `0x44` u8 clamping, `0x61` local-id mapping, `0x65` 2x2 origin exclusion & Manhattan
    /// distance, `0x64` acceptance-history OR + signed offset + invalid cargo, and prospective
    /// `initial_random_bits` vs live map bits.

    #[test]
    #[expect(
        unsafe_code,
        reason = "evaluates house resolver over live test map, specs and stations"
    )]
    fn house_get_variable_and_prospective_random_bits_match_original() {
        use super::{
            BUILDING_COUNTS, HouseScope, house_get_random_bits, house_get_random_triggers,
            house_get_variable, initialize_building_counts,
        };
        use crate::base_station_base;
        use crate::cargo_registry::TestCargoRegistry;
        use crate::cargo_type::{CargoLabel, CargoType, CargoTypes};
        use crate::cargotype::CargoSpec;
        use crate::company_type::Owner;
        use crate::direction_type::Axis;
        use crate::house::{BuildingFlag, HouseSpec, NEW_HOUSE_OFFSET, TOWN_HOUSE_COMPLETED};
        use crate::landscape_type::LandscapeType;
        use crate::map_func::fixture::TestMap;
        use crate::newgrf::GRFFile;
        use crate::rail_type::RailType;
        use crate::settings_type::settings_game;
        use crate::station_base::goods_entry;
        use crate::station_type::{StationFacilities, StationFacility, StationID};
        use crate::test_kit::TestStations;
        use crate::town::record::fixture::TestTowns;
        use crate::town_map::MakeHouseTile;
        use crate::town_type::TownID;

        #[cfg(test)] // `tools/test-kernel-state.py` checks every thread_local!.
        thread_local! {
            static CATCHMENT: std::cell::Cell<*const crate::station::CatchmentServices> =
                const { std::cell::Cell::new(ptr::null()) };
            static SPRITE_GROUPS: std::cell::Cell<*const crate::newgrf_spritegroup::Services> =
                const { std::cell::Cell::new(ptr::null()) };
        }
        extern "C" fn catchment() -> *const crate::station::CatchmentServices {
            CATCHMENT.get()
        }
        extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
            SPRITE_GROUPS.get()
        }

        let saved_landscape = settings_game().game_creation.landscape.get();
        let saved_snow = settings_game().game_creation.snow_line_height.get();
        settings_game()
            .game_creation
            .landscape
            .set(LandscapeType::Arctic);
        settings_game().game_creation.snow_line_height.set(1);

        let mut stations = TestStations::new();
        let map = TestMap::new(6, 6).with_shared(|sh| {
            sh.station_pool = stations.slot();
            sh.station_catchment = catchment;
            sh.sprite_groups = sprite_groups;
        });
        let shared = *map.shared();
        let catchment_svc = crate::station::CatchmentServices {
            shared: &raw const shared,
            ..crate::station::CatchmentServices::TEST_TABLE
        };
        CATCHMENT.set(&raw const catchment_svc);
        let s = ResolverServices {
            shared: &raw const shared,
            ..ResolverServices::TEST_TABLE
        };
        let sg_svc = crate::newgrf_spritegroup::TEST_TABLE
            .with_shared(&raw const shared)
            .with_house(&raw const s);
        SPRITE_GROUPS.set(&raw const sg_svc);
        let saved_reg = super::exchange(&raw const s);
        crate::house_definition::reset(&raw const s);
        let _cargo = TestCargoRegistry::new()
            .spec(
                0,
                CargoSpec {
                    label: CargoLabel::CT_PASSENGERS,
                    bitnum: 0,
                    ..CargoSpec::DEFAULT
                },
            )
            .labels(&[CargoLabel::CT_PASSENGERS.base()], &[0]);
        let towns = TestTowns::new();
        let origin = TileIndex::from_base(20 * 64 + 20);
        let town = towns.add_at(0, |t| {
            t.xy = origin;
            t.cache.squared_town_zone_radius = [100, 80, 60, 40, 20];
        });

        let mut grf = GRFFile::new();
        grf.grfid = 0x4091_2345;
        grf.grf_version = 8;
        grf.cargo_list = NativeVec::from_vec(vec![CargoLabel::CT_PASSENGERS]);
        let mut foreign = GRFFile::new();
        foreign.grfid = 0x4095_4321;
        foreign.grf_version = 7;
        // SAFETY: Newly created live badge in registry.
        let badge = unsafe { (*crate::newgrf_badge::get_or_create_badge(b"house/test")).index };
        grf.badge_list = NativeVec::from_vec(vec![badge]);

        super::reset_house_classes();
        let foreign_cls = super::allocate_house_class_id(7, foreign.grfid);
        let own_grfid = grf.grfid;
        let own_cls = super::allocate_house_class_id(42, own_grfid);
        assert_eq!((foreign_cls, own_cls), (1, 2));
        // Single stable raw pointer for both house specs and field-sized grf_version updates.
        let grf_ptr: *mut GRFFile = &raw mut grf;

        // Locate a 2x2 original house and install a 4-part NewGRF house at `first..first+4` + 1 foreign.
        // SAFETY: Serialized test access to house_specs and house_mngr.
        let orig_2x2 = unsafe { crate::house::house_specs() }
            .iter()
            .position(|hs| hs.building_flags.test(BuildingFlag::Size2x2))
            .unwrap() as u16;
        let first = NEW_HOUSE_OFFSET + 3;
        let foreign_id = first + 4;
        // SAFETY: As above.
        unsafe { crate::house::house_specs() }
            .resize(usize::from(foreign_id + 1), HouseSpec::EMPTY);
        let parts = [
            origin,
            TileIndex::from_base(origin.base() + 64),
            TileIndex::from_base(origin.base() + 1),
            TileIndex::from_base(origin.base() + 65),
        ];
        let mngr = crate::override_manager::house_mngr();
        let world = crate::map_func::World::new(&shared);
        // Set tile height 2 around origin so Arctic snow (snow_line=1) and v7 vs v8 height scaling differ.
        for dy in 0..=2_u32 {
            for dx in 0..=2_u32 {
                crate::tile_map::set_tile_height(
                    &world,
                    TileIndex::from_base((20 + dy) * 64 + 20 + dx),
                    2,
                );
            }
        }
        for (i, &pt) in parts.iter().enumerate() {
            let id = first + i as u16;
            // SAFETY: Live test house specs and manager.
            unsafe {
                let spec = HouseSpec::get(id);
                (*spec).clone_from(&*HouseSpec::get(orig_2x2 + i as u16));
                (*spec).grf_prop.props.grffile = grf_ptr.cast();
                (*spec).grf_prop.props.grfid = own_grfid;
                (*spec).grf_prop.props.local_id = 0x345 + i as u16;
                (*spec).class_id = own_cls;
                if i == 0 {
                    (*spec).badges = NativeVec::from_vec(vec![badge]);
                }
                (*mngr).mappings.data.cast_mut().add(usize::from(id)).write(
                    crate::override_manager::EntityIDMapping {
                        grfid: own_grfid,
                        entity_id: 0x45 + i as u16,
                        substitute_id: orig_2x2 + i as u16,
                    },
                );
            }
            world.make_house_tile(
                pt,
                MakeHouseTile {
                    tid: TownID::from_base(0),
                    counter: 0,
                    stage: TOWN_HOUSE_COMPLETED,
                    r#type: id,
                    random_bits: 0,
                    house_protected: false,
                },
            );
            world.set_house_random_bits(pt, 0x5A);
            for _ in 0..12 {
                world.increment_house_age(pt);
            }
            world.set_animation_frame(pt, if i == 1 { 14 } else { 9 });
        }
        // Foreign house at (23, 20) (Manhattan distance 3 from origin), original house 0 at (19, 20).
        let foreign_tile = TileIndex::from_base(20 * 64 + 23);
        let orig_tile = TileIndex::from_base(20 * 64 + 19);
        // SAFETY: Live test spec and manager.
        unsafe {
            let fspec = HouseSpec::get(foreign_id);
            (*fspec).clone_from(&*HouseSpec::get(0));
            (*fspec).grf_prop.props.grffile = (&raw const foreign).cast();
            (*fspec).grf_prop.props.grfid = foreign.grfid;
            (*fspec).grf_prop.props.local_id = 3;
            (*fspec).class_id = foreign_cls;
            (*mngr)
                .mappings
                .data
                .cast_mut()
                .add(usize::from(foreign_id))
                .write(crate::override_manager::EntityIDMapping {
                    grfid: foreign.grfid,
                    entity_id: 3,
                    substitute_id: 0,
                });
        }
        for (tile, house_id) in [(foreign_tile, foreign_id), (orig_tile, 0)] {
            world.make_house_tile(
                tile,
                MakeHouseTile {
                    tid: TownID::from_base(0),
                    counter: 0,
                    stage: TOWN_HOUSE_COMPLETED,
                    r#type: house_id,
                    random_bits: 0,
                    house_protected: false,
                },
            );
        }

        // SAFETY: Initialize building counts and test 0x44 clamping, 0x60 old house & 0x61 local mapping.
        unsafe {
            initialize_building_counts(ptr::null_mut(), usize::from(foreign_id + 1));
            let counts = &mut (*town).cache.building_counts;
            counts.id_count[0] = 2;
            counts.id_count[usize::from(first)] = u16::MAX;
            counts.class_count[usize::from(own_cls)] = u16::MAX;
            let global = &mut *BUILDING_COUNTS.get();
            global.ids[0] = 3;
            global.ids[usize::from(first)] = 1;
            global.classes[usize::from(own_cls)] = 4;
        }

        // Drive real Action2 DeterministicSpriteGroup & RandomizedSpriteGroup through production callback entry.
        assert_house_action2_callback_matrix(first, origin, town, grf_ptr);

        let ro = ResolverObject::new(
            grf_ptr.cast_const(),
            crate::newgrf_callbacks::CallbackID::from_underlying(0),
            0,
            0,
        );
        let query = |scope: &HouseScope, var: u8, param: u32| {
            let mut avail = true;
            // SAFETY: Live stack scope, resolver and map.
            let v =
                unsafe { house_get_variable(&s, scope, &raw const ro, var, param, &raw mut avail) };
            (v, avail)
        };

        let proto = HouseScope::new(
            first,
            TileIndex::INVALID_TILE,
            town,
            true,
            0xA5,
            CargoTypes::from_base(1),
            5,
        );
        assert_eq!(
            query(&proto, 0x40, 0),
            (u32::from(TOWN_HOUSE_COMPLETED) | (5 << 2), true)
        );
        assert_eq!(query(&proto, 0x66, 0x00), (u32::MAX, true));
        // SAFETY: Live stack scopes and resolver services.
        let (proto_bits, proto_trigs) = unsafe {
            (
                house_get_random_bits(&s, &raw const proto),
                house_get_random_triggers(&s, &raw const proto),
            )
        };
        assert_eq!((proto_bits, proto_trigs), (0xA5, 0));

        let live = HouseScope::new(
            first,
            origin,
            town,
            false,
            0xA5,
            CargoTypes::from_base(1),
            0,
        );
        // SAFETY: As above.
        let live_bits = unsafe { house_get_random_bits(&s, &raw const live) };
        assert_eq!(live_bits, 0x5A);
        assert_eq!(query(&live, 0x61, 0xFE), (0, true));
        // 0x65: same-house search excludes all 4 parts of the 2x2 origin (returns 0);
        // place a second copy of `first` at (24, 20) -> Manhattan distance 4.
        assert_eq!(query(&live, 0x65, 10), (0, true));
        let copy_tile = TileIndex::from_base(20 * 64 + 24);
        world.make_house_tile(
            copy_tile,
            MakeHouseTile {
                tid: TownID::from_base(0),
                counter: 0,
                stage: TOWN_HOUSE_COMPLETED,
                r#type: first,
                random_bits: 0,
                house_protected: false,
            },
        );
        assert_eq!(query(&live, 0x65, 10), (4, true));
        // 0x66 / 0x67: foreign (+3,0), orig (-1,0), clear (0,-2).
        assert_eq!(
            query(&live, 0x66, 0x03),
            ((2 << 8 | 7) << 16 | (2 << 8 | 3), true)
        );
        assert_eq!(query(&live, 0x67, 0x03), (foreign.grfid, true));
        assert_eq!(query(&live, 0x66, 0x0F), (0, true));
        assert_eq!(query(&live, 0x67, 0x0F), (0, true));
        assert_eq!(query(&live, 0x66, 0xE0), (u32::MAX, true));
        assert_eq!(query(&live, 0x67, 0xE0), (u32::MAX, true));
        // 0x7A badges: index 0 present -> 1, past list -> u32::MAX.
        assert_eq!(query(&live, 0x7A, 0), (1, true));
        assert_eq!(query(&live, 0x7A, 5), (u32::MAX, true));
        // 0xFF unavailable.
        assert_eq!(query(&live, 0xFF, 0), (u32::MAX, false));

        // 0x64 acceptance-history OR across two nearby stations + watched bit 4 + signed offset 0xFFFF + invalid cargo 255.
        for (sid, x, y, bits) in [
            (0_u16, 22_i32, 20_i32, 0b0101_u8 << 2),
            (1_u16, 20_i32, 22_i32, 0b1010_u8 << 2),
        ] {
            let tile = TileIndex::from_base(u32::try_from(y * 64 + x).unwrap());
            let st_id = StationID::from_base(sid);
            stations.add(st_id, |st| {
                base_station_base::set_town(st, town);
                base_station_base::set_facilities(
                    st,
                    StationFacilities::from_element(StationFacility::Train),
                );
                base_station_base::set_train_station(
                    st,
                    crate::tilearea::TileArea { tile, w: 1, h: 1 },
                );
                // SAFETY: Fresh mutable test station rect and cargo status.
                unsafe {
                    (*base_station_base::rect(st)) = crate::station::StationRect {
                        left: x,
                        top: y,
                        right: x,
                        bottom: y,
                    };
                    (*base_station_base::goods(st, CargoType::from_base(0))).status =
                        goods_entry::States::from_base(bits);
                }
            });
            world.make_rail_station(
                tile,
                Owner::OWNER_NONE,
                st_id,
                Axis::AXIS_X,
                0,
                RailType::RAILTYPE_RAIL,
            );
        }
        crate::station::recompute_catchment_for_all(&crate::station::Ctx::from_shared(&shared));
        set_register(0x100, 0);
        assert_eq!(query(&live, 0x64, 0), (31, true));
        set_register(0x100, 0xFFFF);
        let part3_scope =
            HouseScope::new(first, parts[3], town, false, 0, CargoTypes::from_base(1), 0);
        assert_eq!(query(&part3_scope, 0x64, 0), (31, true));
        assert_eq!(query(&live, 0x64, 255), (0, true));

        settings_game().game_creation.landscape.set(saved_landscape);
        settings_game()
            .game_creation
            .snow_line_height
            .set(saved_snow);
        crate::house_definition::reset(saved_reg);
        super::exchange(saved_reg);
    }

    /// `TownScopeResolver::GetVariable`: null-town `0x41` returns `u32::MAX` + `available=false`,
    /// `0x40` `larger_towns==0` returns 2, negative rating `-1234`, `u32::MAX` population clamping,
    /// `TAE_FOOD`/`TAE_WATER` received, `THIS_MONTH`/`LAST_MONTH` supplied history and `0xFF`.
    #[test]
    #[expect(
        unsafe_code,
        reason = "queries town variables over a stack town record"
    )]
    fn town_get_variable_handles_null_town_ratings_clamping_and_cargo_history() {
        use crate::cargo_registry::TestCargoRegistry;
        use crate::cargo_type::{CargoLabel, CargoType};
        use crate::cargotype::{CargoSpec, TownAcceptanceEffect};
        use crate::history_type::{LAST_MONTH, THIS_MONTH};
        use crate::settings_type::settings_game;
        use crate::town::{SuppliedCargo, SuppliedHistory};

        let _cargo = TestCargoRegistry::new()
            .spec(
                0,
                CargoSpec {
                    label: CargoLabel::CT_PASSENGERS,
                    bitnum: 0,
                    ..CargoSpec::DEFAULT
                },
            )
            .spec(
                2,
                CargoSpec {
                    label: CargoLabel::CT_MAIL,
                    bitnum: 2,
                    ..CargoSpec::DEFAULT
                },
            )
            .labels(
                &[CargoLabel::CT_PASSENGERS.base(), CargoLabel::CT_MAIL.base()],
                &[0, 2],
            );
        let s = ResolverServices {
            shared: &crate::test_tables::SHARED,
            ..ResolverServices::TEST_TABLE
        };
        let ro = ResolverObject::new(
            ptr::null(),
            crate::newgrf_callbacks::CallbackID::from_underlying(0),
            0,
            0,
        );
        let query = |scope: &TownScope, var: u8| {
            let mut avail = true;
            // SAFETY: Live stack scope and resolver.
            let val =
                unsafe { town_get_variable(&s, scope, &raw const ro, var, 0, &raw mut avail) };
            (val, avail)
        };

        let null_scope = TownScope::new(ptr::null_mut(), true);
        assert_eq!(query(&null_scope, 0x41), (u32::MAX, false));

        let mut town = Town::new(TownID::from_base(7), TileIndex::from_base(0x1234));
        town.larger_town = true;
        town.cache.population = u32::MAX;
        town.cache.num_houses = u32::MAX;
        town.ratings[0] = -1234;
        town.have_ratings = crate::company_type::CompanyMask::from_base(0x05);
        town.statues = crate::company_type::CompanyMask::from_base(0x03);
        town.road_build_months = 4;
        town.fund_buildings_months = 6;
        town.received[usize::from(TownAcceptanceEffect::TAE_FOOD.to_underlying())].new_act = 0x1122;
        town.received[usize::from(TownAcceptanceEffect::TAE_FOOD.to_underlying())].old_act = 0x3344;
        town.received[usize::from(TownAcceptanceEffect::TAE_WATER.to_underlying())].new_act =
            0x5566;
        town.received[usize::from(TownAcceptanceEffect::TAE_WATER.to_underlying())].old_act =
            0x7788;
        let mut pax = SuppliedCargo {
            cargo: CargoType::from_base(0),
            history: [SuppliedHistory {
                production: 0,
                transported: 0,
            }; crate::history_type::HISTORY_RECORDS],
        };
        pax.history[usize::from(THIS_MONTH)] = SuppliedHistory {
            production: 0x0102,
            transported: 0x0304,
        };
        pax.history[usize::from(LAST_MONTH)] = SuppliedHistory {
            production: 0x0506,
            transported: 0x0708,
        };
        town.supplied = NativeVec::from_vec(vec![pax]);

        let scope = TownScope::new(&raw mut town, false);
        let saved_larger = settings_game().economy.larger_towns.get();
        settings_game().economy.larger_towns.set(0);
        assert_eq!(query(&scope, 0x40), (2, true));
        settings_game().economy.larger_towns.set(4);
        assert_eq!(query(&scope, 0x40), (1, true));
        settings_game().economy.larger_towns.set(saved_larger);

        assert_eq!(query(&scope, 0x41), (7, true));
        assert_eq!(query(&scope, 0x80), (0x1234, true));
        assert_eq!(query(&scope, 0x81), (0x12, true));
        assert_eq!(query(&scope, 0x82), (0xFFFF, true));
        assert_eq!(query(&scope, 0x83), (0xFF, true));
        assert_eq!(
            query(&scope, 0x9E),
            (i32::from(-1234_i16).cast_unsigned(), true)
        );
        assert_eq!(
            query(&scope, 0x9F),
            (u32::from((-1234_i16).cast_unsigned() >> 8), true)
        );
        assert_eq!(query(&scope, 0xAE), (0x05, true));
        assert_eq!(query(&scope, 0xB2), (0x03, true));
        assert_eq!(query(&scope, 0xB6), (0xFFFF, true));
        assert_eq!(query(&scope, 0xBA), (0x0102, true));
        assert_eq!(query(&scope, 0xBB), (0x01, true));
        assert_eq!(query(&scope, 0xBE), (0x0304, true));
        assert_eq!(query(&scope, 0xC2), (0x0506, true));
        assert_eq!(query(&scope, 0xC6), (0x0708, true));
        assert_eq!(query(&scope, 0xCC), (0x1122, true));
        assert_eq!(query(&scope, 0xCD), (0x11, true));
        assert_eq!(query(&scope, 0xCE), (0x5566, true));
        assert_eq!(query(&scope, 0xD0), (0x3344, true));
        assert_eq!(query(&scope, 0xD2), (0x7788, true));
        assert_eq!(query(&scope, 0xD4), (4, true));
        assert_eq!(query(&scope, 0xD5), (6, true));
        assert_eq!(query(&scope, 0xFF), (u32::MAX, false));
    }
}
