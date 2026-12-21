/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! House and town `NewGRF` resolvers, house class IDs, and `HouseAnimationBase`
//! (`src/newgrf_house.cpp`, `src/newgrf_town.cpp`).
//!
//! Handles `TownScopeResolver`, `HouseScopeResolver`, `HouseResolverObject`, variable queries,
//! town persistent-storage writes, and animation metadata.
//!
//! Process-wide `GameState` statics own `CLASSES: GameState<Vec<HouseClassMapping>>` (original
//! `_class_mapping`, reserving index `0` for `HOUSE_NO_CLASS`) and
//! `REGISTRY: GameState<*const ResolverServices>` (installed via `exchange` /
//! `openttd_rust_house_resolver_exchange`). Rust implements `TownScope`, `HouseScope`,
//! `CallbackArgs`, `HouseResolverObject` (`ResolverObjectMethods<'static>`), `TownHolder`
//! (`RustTownHolder` and `NativeTownHolder`), `HouseAnimationBase` (`AnimationBase`),
//! `reset_house_classes`, `allocate_house_class_id`, `initialize_building_counts`,
//! `town_get_variable`, `town_store_psa`, `house_get_random_bits`, `house_get_random_triggers`,
//! `house_get_variable`, `house_get_debug_id`, `house_get_scope`, `town_get_scope`, and
//! `get_simple_house_callback`.
//!
//! `ResolverServices` references `Leaves`, `Services`, `newgrf_storage::Services`,
//! `super::commands::CommandServices` (for town `psa_list`), and native readers (`larger_towns`,
//! `stage`, `age`, `random_bits`, `random_triggers`), backing the `extern "C"` exports
//! (`openttd_rust_house_*`, `openttd_rust_town_variable`, `openttd_rust_town_scope*`).
//! `HouseSpec` (`crate::house` / `crate::house_definition`) and `GRFFile` (`crate::newgrf`)
//! records live in Rust and are viewed in place by C++; town shells and `psa_list` backing
//! storage, packed house tile fields, and C++-built resolver objects hosting optional town scopes
//! (bridged via `NativeTownHolder`) stay native.
//!
//! Access is serialized by the game-state mutex. `REGISTRY` must be installed on house reset
//! before any callback and must reference an immutable process-lifetime table. `CLASSES` borrows
//! end before any resize or callback; `ro.grffile`, `TownHandle`, and `State` pointers must stay
//! live for the active resolution, and no borrow survives `Action2` evaluation or `psa_list`
//! access.
use super::{BUILDING_COUNTS, Leaves, State, house};
use crate::cargo_type::{CargoLabel, CargoType, CargoTypes, is_valid_cargo_type};
use crate::debug::debug;
use crate::direction_type::Axis;
use crate::game_state::GameState;
use crate::history_type::{LAST_MONTH, THIS_MONTH};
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
use crate::newgrf_storage::{self, PersistentStorageRef};
use crate::services::Services;
use crate::tile_type::{TileIndex, TileType};
use crate::town_type::TownHandle;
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
#[derive(Clone, Copy)]
pub struct TownScope {
    town: *mut TownHandle,
    owner: *mut State,
    id: u16,
    readonly: bool,
}
/// `HouseScopeResolver`: scope resolver for houses.
#[repr(C)]
#[derive(Clone, Copy)]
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
#[repr(C)]
pub struct ResolverServices {
    pub(crate) towns: *const Leaves,
    pub(crate) shared: *const Services,
    storage: *const newgrf_storage::Services,
    /// The town command table, which holds the town's `psa_list`.
    commands: *const super::commands::CommandServices,
    larger_towns: extern "C" fn() -> u8,
    stage: extern "C" fn(u32) -> u8,
    age: extern "C" fn(u32) -> i32,
    random_bits: extern "C" fn(u32) -> u8,
    random_triggers: extern "C" fn(u32) -> u8,
}
/// Test-only table for `crate::test_tables`; its private fields keep it in this module.
#[cfg(test)]
pub(crate) const TEST_TABLE: ResolverServices = ResolverServices {
    towns: std::ptr::null(),
    shared: std::ptr::null(),
    storage: std::ptr::null(),
    commands: std::ptr::null(),
    larger_towns: crate::test_tables::unreachable0,
    stage: crate::test_tables::unreachable1,
    age: crate::test_tables::unreachable1,
    random_bits: crate::test_tables::unreachable1,
    random_triggers: crate::test_tables::unreachable1,
};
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
    fn find_psa(&self, t: *mut TownHandle, grfid: u32) -> Option<PersistentStorageRef> {
        // SAFETY: the town command table lives for the process.
        let commands = unsafe { &*self.commands };
        for index in 0..(commands.storage_count)(t) {
            // SAFETY: each element of a live town's list is a live storage.
            let it = unsafe { PersistentStorageRef::of_live((commands.psa_list)(t, index)) };
            if it.grfid() == grfid {
                return Some(it);
            }
        }
        None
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
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_house_classes_reset() {
    reset_house_classes();
}
/// `ResetHouseClassIDs`.
pub(crate) fn reset_house_classes() {
    unsafe {
        let classes = &mut *CLASSES.get();
        classes.clear();
        // Add initial entry for HOUSE_NO_CLASS.
        classes.push(HouseClassMapping::default());
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_house_class_allocate(grf_class_id: u8, grfid: u32) -> HouseClassID {
    allocate_house_class_id(grf_class_id, grfid)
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
unsafe fn initialize_counts(owner: *mut State, specs: usize, classes: usize) {
    let owner = unsafe { &mut *owner };
    owner.id_counts.clear();
    owner.class_counts.clear();
    owner.id_counts.resize(specs, 0);
    owner.class_counts.resize(classes, 0);
}
/// Initialise global building counts and all town building counts
/// (`InitializeBuildingCounts()`), or only `owner`'s counts when it is not null.
pub(crate) unsafe fn initialize_building_counts(
    l: &Leaves,
    s: &Services,
    owner: *mut State,
    specs: usize,
) {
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
    for id in super::iterate(|from| l.next_town(from)) {
        let owner = (s.town_owner_by_id)(u32::from(id.base()));
        unsafe { initialize_counts(owner, specs, classes) };
    }
}
/// `GetNumHouses`: direct canonical counts; all four `ClampTo<uint8_t>` precede packing.
unsafe fn get_num_houses(owner: *const State, house_id: HouseID, class_id: HouseClassID) -> u32 {
    let (town_id_count, town_class_count) = unsafe {
        let state = &*owner;
        (
            state.id_counts[usize::from(house_id)],
            state.class_counts[usize::from(class_id)],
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
    owner: *const State,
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
/// # Safety
/// As `town_get_variable`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_variable(
    s: &ResolverServices,
    scope: *const TownScope,
    ro: *const ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    unsafe { town_get_variable(s, scope, ro, variable, parameter, available) }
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

        return s
            .find_psa(scope.town, grfid)
            .map_or(0, |it| it.get_value(parameter) as u32);
    }
    // Larger towns.
    if variable == 0x40 {
        if (s.larger_towns)() == 0 {
            return 2;
        }
        return u32::from(unsafe { (*scope.owner).simulation.larger_town });
    }
    // Passenger and mail production and transport, this and last month.
    if (0xBA..=0xC9).contains(&variable) {
        let index = variable - 0xBA;
        let cargo = crate::cargo_registry::get_cargo_type_by_label(if index & 2 == 0 {
            CargoLabel::CT_PASSENGERS
        } else {
            CargoLabel::CT_MAIL
        });
        let value = unsafe {
            town_history_helper(
                scope.owner,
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
        return u32::from(unsafe { super::get_percent_transported(scope.owner, cargo) });
    }
    let value = unsafe {
        let state = &*scope.owner;
        match variable {
            // Town index.
            0x41 => u32::from(scope.id),
            // Town properties.
            0x80 => state.simulation.xy,
            0x81 => gb(state.simulation.xy, 8, 8),
            0x82 | 0x83 => {
                u32::from(clamp_to_u16(i64::from(state.simulation.population)))
                    >> (8 * (variable & 1))
            }
            0x8A => (i32::from(state.growth.counter) / TOWN_GROWTH_TICKS).cast_unsigned(),
            // In original game, 0x92 and 0x93 are one word.
            0x92 => u32::from(state.growth.flags),
            0x93 => 0,
            // Squared zone radii from `HouseZone::TownEdge` to `HouseZone::TownCentre`.
            0x94..=0x9D => {
                u32::from(clamp_to_u16(i64::from(
                    state.simulation.radius
                        [usize::from(HouseZone::TownEdge.to_underlying() + (variable - 0x94) / 2)],
                ))) >> (8 * (variable & 1))
            }
            0x9E..=0xAD => {
                let rating = state.simulation.ratings[usize::from((variable - 0x9E) / 2)];
                if variable & 1 == 0 {
                    rating as u32
                } else {
                    u32::from((rating as u16) >> 8)
                }
            }
            0xAE => u32::from(state.simulation.have_ratings),
            0xB2 => u32::from(state.simulation.statues),
            0xB6 => u32::from(clamp_to_u16(i64::from(state.simulation.num_houses))),
            0xB9 => (i32::from(state.growth.rate) / TOWN_GROWTH_TICKS).cast_unsigned(),
            0xCC..=0xD3 => {
                let index = variable - 0xCC;
                let effect = if index & 2 == 0 {
                    TownAcceptanceEffect::TAE_FOOD
                } else {
                    TownAcceptanceEffect::TAE_WATER
                };
                let received = state.simulation.received[usize::from(effect.to_underlying())];
                let value = if index < 4 {
                    received.new_act
                } else {
                    received.old_act
                };
                u32::from(value) >> (8 * (index & 1))
            }
            0xD4 => u32::from(state.growth.road),
            0xD5 => u32::from(state.growth.funding),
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
/// # Safety
/// As `town_store_psa`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_scope_store(
    s: &ResolverServices,
    scope: *const TownScope,
    ro: *const ResolverObject,
    pos: u32,
    value: i32,
) {
    unsafe { town_store_psa(s, scope, ro, pos, value) }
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
    if let Some(it) = s.find_psa(scope.town, grfid) {
        it.store_value(pos, value);
        return;
    }

    /* Create a new storage. */
    // SAFETY: the storage table lives for the process.
    let storage = unsafe { &*s.storage };
    native_assert!(PersistentStorageRef::can_allocate_item(storage));
    // SAFETY: a town scope with a town has its live owner.
    let xy = unsafe { super::position(scope.owner) };
    let psa = PersistentStorageRef::new(storage, grfid, GrfSpecFeature::GSF_FAKE_TOWNS, xy);
    psa.store_value(pos, value);
    // SAFETY: the town command table lives for the process.
    (unsafe { &*s.commands }.psa_list_push)(scope.town, psa.shell());
}
/// `GetHouseRandomTriggers`.
pub(super) fn get_house_random_triggers(s: &ResolverServices, t: TileIndex) -> HouseRandomTriggers {
    HouseRandomTriggers::from_base((s.random_triggers)(t.base()))
}
/// `GetHouseRandomBits`.
pub(super) fn get_house_random_bits(s: &ResolverServices, t: TileIndex) -> u8 {
    (s.random_bits)(t.base())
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
        u32::from(get_house_random_bits(s, TileIndex::from_base(scope.tile)))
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
        u32::from(get_house_random_triggers(s, TileIndex::from_base(scope.tile)).base())
    }
}
/// `HouseScopeResolver::GetRandomBits`, for the C++ scope's override.
///
/// # Safety
/// As [`house_get_random_bits`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_house_random_bits(
    s: &ResolverServices,
    scope: *const HouseScope,
) -> u32 {
    unsafe { house_get_random_bits(s, scope) }
}
/// `HouseScopeResolver::GetRandomTriggers`, for the C++ scope's override.
///
/// # Safety
/// As [`house_get_random_bits`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_house_random_triggers(
    s: &ResolverServices,
    scope: *const HouseScope,
) -> u32 {
    unsafe { house_get_random_triggers(s, scope) }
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
/// # Safety
/// As `house_get_variable`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_house_variable(
    s: &ResolverServices,
    scope: *const HouseScope,
    ro: *const ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    unsafe { house_get_variable(s, scope, ro, variable, parameter, available) }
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
    let l = unsafe { &*s.towns };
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
    let dimensions = OnceCell::new();
    let map = || *dimensions.get_or_init(|| Map::from_log_x((l.map_log_x)()));
    // The query's reads and callbacks neither allocate the map nor yield. The descriptor is
    // loaded at its first use, so a variable whose helper loads its own loads it once.
    let loaded = OnceCell::new();
    let world = || loaded.get_or_init(|| World::new(shared));
    let is_house = |tile: TileIndex| world().is_tile_type(tile, TileType::MP_HOUSE);
    match variable {
        // Construction stage.
        0x40 => {
            let stage = if is_house(tile) {
                u32::from((s.stage)(tile.base()))
            } else {
                0
            };
            stage | crate::tile_map::tile_hash_2bit(map().tile_x(tile), map().tile_y(tile)) << 2
        }
        // Building age.
        0x41 => {
            if is_house(tile) {
                (s.age)(tile.base()) as u32
            } else {
                0
            }
        }
        // Town zone.
        0x42 => {
            let map = map();
            u32::from(
                unsafe { super::get_town_radius_group(scope.town.owner, tile, map) }
                    .to_underlying(),
            )
        }
        // Terrain type.
        0x43 => crate::newgrf_commons::get_terrain_type(
            world(),
            tile,
            crate::newgrf_commons::TileContext::TCX_NORMAL,
        ),
        // Number of this type of building on the map.
        0x44 => unsafe {
            get_num_houses(
                scope.town.owner,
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
                unsafe {
                    get_num_houses(
                        scope.town.owner,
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
                unsafe {
                    get_num_houses(scope.town.owner, house, (*HouseSpec::get(house)).class_id)
                }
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
            let ge = crate::station_service::goods((c.c.owner)(near.station), cargo);
            // Read only canonical status, then use the shared pure conversion.
            result |= u32::from(crate::station_base::goods_entry::convert_state(
                crate::station_base::goods_entry::States::from_base((*ge).status),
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
    "OpenTTDHouseCallbackArgs" ["probe"] => CallbackArgs { town, watched_cargo_triggers, param1, param2, tile, view, house_id, callback, initial_random_bits, not_yet_constructed };
    "OpenTTDTownScope" ["probe"] => TownScope { town, owner, id, readonly };
    "OpenTTDHouseScope" ["probe"] => HouseScope { town, watched_cargo_triggers, tile, view, house_id, initial_random_bits, not_yet_constructed };
    "OpenTTDHouseResolverServices" ["probe"] => ResolverServices {
        towns, shared, storage, commands, larger_towns, stage, age, random_bits,
        random_triggers, };
}

/// Immutable process-lifetime native leaves, installed on house-class reset
/// before any callback.
static REGISTRY: GameState<*const ResolverServices> = GameState::new(std::ptr::null());
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_house_resolver_exchange(
    s: *const ResolverServices,
) -> *const ResolverServices {
    exchange(s)
}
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
    town: *mut TownHandle,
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
    const fn new(house_id: HouseID, tile: TileIndex, town: *mut TownHandle) -> Self {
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
    pub(crate) fn new(t: *mut TownHandle, readonly: bool) -> Self {
        let s = services();
        Self {
            town: t,
            owner: if t.is_null() {
                std::ptr::null_mut()
            } else {
                (s.shared().town_owner)(t)
            },
            // SAFETY: The town tables live for the process.
            id: if t.is_null() {
                0
            } else {
                unsafe { &*(*(*s.towns).houses).authority }.index(t).base()
            },
            readonly,
        }
    }
}
/// [`TEST_TABLE`] over the town tables `towns` and the shared table `shared`, which
/// `TownScope::new` reads.
#[cfg(test)]
pub(crate) const fn town_scope_table(
    towns: *const Leaves,
    shared: *const Services,
) -> ResolverServices {
    ResolverServices {
        towns,
        shared,
        ..TEST_TABLE
    }
}
#[cfg(test)]
impl TownScope {
    /// The scope's town.
    pub(crate) const fn town(&self) -> *mut TownHandle {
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
    fn emplace(&mut self, t: *mut TownHandle, readonly: bool) -> Self::Scope;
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
    fn emplace(&mut self, t: *mut TownHandle, readonly: bool) -> ScopeResolver {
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
    make_town: unsafe extern "C" fn(*mut c_void, *mut TownHandle, bool) -> *mut c_void,
}
impl NativeTownHolder {
    /// The holder of the C++ object `ro`, through its feature's two bindings.
    pub(crate) const fn new(
        ro: *mut c_void,
        existing_town: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        make_town: unsafe extern "C" fn(*mut c_void, *mut TownHandle, bool) -> *mut c_void,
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
    fn emplace(&mut self, t: *mut TownHandle, readonly: bool) -> *mut c_void {
        // SAFETY: A live C++ object and town.
        unsafe { (self.make_town)(self.ro, t, readonly) }
    }
}
/// `TownScopeResolver::TownScopeResolver`, for the C++ scope's constructor.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_scope_new(t: *mut TownHandle, readonly: bool) -> TownScope {
    TownScope::new(t, readonly)
}
impl HouseScope {
    /// `HouseScopeResolver::HouseScopeResolver`: constructor of a house scope resolver.
    pub(crate) fn new(
        house_id: HouseID,
        tile: TileIndex,
        town: *mut TownHandle,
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
/// `HouseScopeResolver::HouseScopeResolver`, for the C++ scope's constructor.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_house_scope_new(
    house_id: u16,
    tile: u32,
    town: *mut TownHandle,
    not_yet_constructed: bool,
    initial_random_bits: u8,
    watched_cargo_triggers: u64,
    view: i32,
) -> HouseScope {
    HouseScope::new(
        house_id,
        TileIndex::from_base(tile),
        town,
        not_yet_constructed,
        initial_random_bits,
        CargoTypes::from_base(watched_cargo_triggers),
        view,
    )
}
/// The body of `HouseResolverObject`'s constructor: the tile assertion, then the root group
/// of `ro`.
///
/// # Safety
/// `ro` is the object's live record.
unsafe fn house_resolver_object_body(
    ro: *mut ResolverObject,
    house_id: HouseID,
    tile: TileIndex,
    not_yet_constructed: bool,
) {
    let s = services();
    let map = crate::map_func::World::new(s.shared());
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
/// The body of `HouseResolverObject`'s constructor, for the C++ object.
///
/// # Safety
/// As [`house_resolver_object_body`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_house_resolver_object(
    ro: *mut ResolverObject,
    house_id: u16,
    tile: u32,
    not_yet_constructed: bool,
) {
    unsafe {
        house_resolver_object_body(
            ro,
            house_id,
            TileIndex::from_base(tile),
            not_yet_constructed,
        );
    }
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
    pub(super) fn random_trigger(
        house_id: HouseID,
        tile: TileIndex,
        town: *mut TownHandle,
    ) -> Self {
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
fn get_house_callback_args(args: &CallbackArgs, regs100: RegisterSpan) -> u16 {
    let mut object = HouseResolverObject::new(args);
    object.resolve_callback(regs100)
}
/// `GetHouseCallback`, for the C++ facade.
///
/// # Safety
/// `args` is live, and `registers` holds `count` writable values or is null with `count`
/// zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_house_callback(
    args: *const CallbackArgs,
    registers: *mut i32,
    count: usize,
) -> u16 {
    // SAFETY: The caller's contract: `registers` addresses `count` writable registers for the call.
    let regs100 = unsafe { RegisterSpan::from_raw(registers, count) };
    // SAFETY: The caller's contract.
    get_house_callback_args(unsafe { &*args }, regs100)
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
    town: *mut TownHandle,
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
    town: crate::town_type::TownID,
    tile: TileIndex,
    hs: *const HouseSpec,
    house: HouseID,
    random_bits: u8,
) -> bool {
    let town = (services().shared().town_by_id)(u32::from(town.base()));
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
/// `HouseResolverObject::GetDebugID`, for the C++ object's override.
///
/// # Safety
/// As [`house_get_debug_id`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_house_debug_id(scope: *const HouseScope) -> u32 {
    // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
    unsafe { house_get_debug_id(scope) }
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
/// `HouseResolverObject::GetScope`, for the C++ object's override.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_house_scope(
    house_scope: *mut c_void,
    town_scope: *mut c_void,
    default_scope: *mut c_void,
    scope: u8,
) -> *mut c_void {
    house_get_scope(
        VarSpriteGroupScope::from_underlying(scope),
        house_scope,
        town_scope,
        default_scope,
    )
}
/// `TownResolverObject::GetScope`'s choice: `town_scope` for `VSG_SCOPE_SELF`, else
/// `ResolverObject::GetScope`'s `default_scope`.
pub(crate) fn town_get_scope<T>(scope: VarSpriteGroupScope, town_scope: T, default_scope: T) -> T {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF => town_scope,
        _ => default_scope,
    }
}
/// `TownResolverObject::GetScope`, for the C++ object's override.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_scope(
    town_scope: *mut c_void,
    default_scope: *mut c_void,
    scope: u8,
) -> *mut c_void {
    town_get_scope(
        VarSpriteGroupScope::from_underlying(scope),
        town_scope,
        default_scope,
    )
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
    town: *mut TownHandle,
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
    type Tobj = TownHandle;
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
        obj: *mut TownHandle,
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
        ResolverObject, ResolverServices, TEST_TABLE, TownScope, town_get_variable, town_store_psa,
    };
    use crate::newgrf::GrfSpecFeature;
    use crate::newgrf_spritegroup::set_register;
    use crate::newgrf_storage::evidence_tests::fixture;
    use crate::newgrf_storage::{PersistentStorageArray, openttd_rust_storage256_get};
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicUsize, Ordering};

    thread_local! {
        static PSA_LIST: RefCell<Vec<*mut PersistentStorageArray<256>>> =
            const { RefCell::new(Vec::new()) };
        /// The value at position 0 of each storage when it was appended.
        static PUSHED_VALUES: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    }
    extern "C" fn storage_count(_: *mut crate::town_type::TownHandle) -> usize {
        PSA_LIST.with(|l| l.borrow().len())
    }
    extern "C" fn psa_list(
        _: *mut crate::town_type::TownHandle,
        index: usize,
    ) -> *mut PersistentStorageArray<256> {
        PSA_LIST.with(|l| l.borrow()[index])
    }
    #[allow(unsafe_code, reason = "a load of a live stand-in storage")]
    extern "C" fn psa_list_push(
        _: *mut crate::town_type::TownHandle,
        shell: *mut crate::newgrf_storage::PersistentStorage,
    ) {
        let array = fixture::array_of(shell);
        PUSHED_VALUES.with(|v| {
            // SAFETY: the storage the body just created.
            let value = unsafe { openttd_rust_storage256_get(array, 0) };
            v.borrow_mut().push(value);
        });
        PSA_LIST.with(|l| l.borrow_mut().push(array));
    }
    static FAILED_ASSERTIONS: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn record_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED_ASSERTIONS.fetch_add(1, Ordering::SeqCst);
    }

    /// `TownScopeResolver::StorePSA` and the `0x7C` case of `GetVariable`. A read-only
    /// scope stores nothing before it reads the file; a resolver without a file and a
    /// foreign GRFID in register `0x100` store nothing. Otherwise a write goes to the
    /// storage with the file's GRFID among several, or creates one with that GRFID,
    /// `GSF_FAKE_TOWNS` and the town's tile, even for a zero value, and appends it to
    /// `psa_list` after the store. The read takes the GRFID in register `0x100`, or the
    /// file's for `0xFFFFFFFF`, and reads zero without a file or a matching storage.
    #[test]
    #[allow(
        unsafe_code,
        reason = "stand-in town, files and resolvers in an isolated child"
    )]
    fn store_psa_and_read_go_to_the_storage_of_the_grfid() {
        const NAME: &str =
            "town::resolver::tests::store_psa_and_read_go_to_the_storage_of_the_grfid";
        if crate::services_assert::isolate_test_check(NAME, record_assertion) {
            return;
        }
        let shared = Box::leak(Box::new(crate::test_tables::SHARED));
        let commands = Box::leak(Box::new(crate::town::commands::CommandServices {
            storage_count,
            psa_list,
            psa_list_push,
            ..crate::test_tables::TOWN_COMMANDS
        }));
        let s = ResolverServices {
            shared,
            storage: &raw const fixture::STORAGE.0,
            commands,
            ..TEST_TABLE
        };
        let owner = crate::town::openttd_rust_town_new();
        // SAFETY: a live owner.
        unsafe { (*owner).simulation.xy = 0x0304 };
        let (own, other) = (0x3931_2345_u32, 0x3935_4321_u32);
        let own_record = crate::newgrf::GRFFile {
            grfid: own,
            ..crate::newgrf::GRFFile::new()
        };
        let own_file: *const c_void = (&raw const own_record).cast();
        let no_file: *const c_void = ptr::null();
        let scope = |readonly| TownScope {
            town: ptr::dangling_mut(),
            owner,
            id: 0,
            readonly,
        };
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
        let count = || PSA_LIST.with(|l| l.borrow().len());

        set_register(0x100, -1);
        store(&own_file, true, 0, 7);
        assert_eq!(count(), 0);
        store(&no_file, false, 0, 7);
        assert_eq!(count(), 0);
        set_register(0x100, other.cast_signed());
        store(&own_file, false, 0, 7);
        assert_eq!(count(), 0);

        // An existing storage of another file stays untouched.
        let foreign = fixture::storage(
            other,
            GrfSpecFeature::GSF_FAKE_TOWNS.to_underlying(),
            crate::tile_type::TileIndex::from_base(0),
        );
        PSA_LIST.with(|l| l.borrow_mut().push(foreign));
        set_register(0x100, -1);
        store(&own_file, false, 256, 0);
        assert_eq!(
            fixture::created(),
            [(own, GrfSpecFeature::GSF_FAKE_TOWNS.to_underlying(), 0x0304)]
        );
        assert_eq!(
            (count(), PUSHED_VALUES.with(|v| v.borrow().clone())),
            (2, vec![0])
        );
        set_register(0x100, own.cast_signed());
        store(&own_file, false, 0, 77);
        set_register(0x100, -1);
        store(&own_file, false, 1, 78);
        assert_eq!(fixture::created(), []);
        let mine = PSA_LIST.with(|l| l.borrow()[1]);
        // SAFETY: both storages live for the process.
        let get = |array, pos| unsafe { openttd_rust_storage256_get(array, pos) };
        assert_eq!((get(mine, 0), get(mine, 1), get(foreign, 0)), (77, 78, 0));
        // A created storage is appended after its store.
        PSA_LIST.with(|l| l.borrow_mut().clear());
        store(&own_file, false, 0, 5);
        assert_eq!(PUSHED_VALUES.with(|v| v.borrow().clone()), [0, 5]);
        PSA_LIST.with(|l| *l.borrow_mut() = vec![foreign, mine]);

        // SAFETY: the foreign storage is live.
        unsafe { crate::newgrf_storage::openttd_rust_storage256_store(foreign, 0, 99) };
        assert_eq!(read(&own_file), (77, true));
        assert_eq!(read(&no_file), (0, true));
        set_register(0x100, other.cast_signed());
        assert_eq!(read(&no_file), (99, true));
        set_register(0x100, 0x1234);
        assert_eq!(read(&own_file), (0, true));
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::SeqCst), 0);
    }
}
