/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Engine definition while `NewGRF`s load: `engine.cpp`'s `EngineOverrideManager` and
//! `SetupEngines`, `newgrf.cpp`'s `_grf_id_overrides`, `GetNewEngine`, `GetNewEngineID`,
//! `TranslateRefitMask`, `ConvertTTDBasePrice`, `_gted`, `CalculateRefitMasks` and
//! `FinaliseEngineArray` with the engine statements of `ResetNewGRFData`, `AfterLoadGRFs` and
//! `FinaliseBadges`, `newgrf_act0.cpp`'s `CommonVehicleChangeInfo`,
//! `newgrf_internal_vehicle.h`'s `IsValidNewGRFImageIndex`, and `newgrf_engine.cpp`'s vehicle
//! list order changes. The vehicle handlers of Action 0 are in [`properties`].
//!
//! The four statics, [`MAPPINGS`], [`GRF_ID_OVERRIDES`], [`GTED`] and
//! [`LIST_ORDER_CHANGES`], are the original's process-wide statics. The game-state mutex
//! serializes every entry, and no borrow of a static outlives the statement that takes it:
//! each body reads an element again after any call, so no reference into a static lives
//! across a callback, a pool allocation or a resize. [`gted`] hands out a raw pointer to an
//! element of `_gted`, valid until the next resize or clear, which only the loader's
//! serialized steps perform; a caller reads and writes through it at its original
//! statement and holds no reference. The tables this module reads name process-lifetime
//! tables, and the engines it visits are live engines of the pool. A `NewGRF` file passed to
//! [`get_new_engine_id`] is live and, when `dynamic_engines` is enabled, present, as the
//! original dereferences it untested there.
use crate::cargo_registry::{
    cargo_mask, get_cargo_translation, get_cargo_type_by_label, is_default_cargo,
    standard_cargo_mask,
};
use crate::cargo_type::{CargoLabel, CargoType, CargoTypes, is_valid_cargo_type};
use crate::cargotype::{CargoClass, CargoClasses};
use crate::container_func::slide;
use crate::debug::{Bytes, grf_msg};
use crate::economy_type::Price;
use crate::engine::access::EngineInfoRef;
use crate::engine_capabilities::{get, index, iterate, iterate_type};
use crate::engine_type::{
    EngineDisplayFlag, EngineDisplayFlags, EngineID, EngineMiscFlag, RailVehicleTypes,
};
use crate::game_state::GameState;
use crate::landscape_type::{LandscapeType, LandscapeTypes};
use crate::livery::LiveryScheme;
use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature, INVALID_GRFID, get_active_cargo_label};
use crate::newgrf_bytereader::{ByteReaderRef, OTTDByteReaderSignal, Read};
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, VehicleCallbackMask};
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_properties::PropertyID;
use crate::rail_type::{RailType, RailTypeLabel, RailTypes};
use crate::road_type::{RoadTramType, RoadType};
use crate::services::Services as Shared;
use crate::services_assert::{assert_with, not_reached};
use crate::sound_type::SoundID;
use crate::table::strings::STR_NEWGRF_INVALID_ENGINE;
use crate::timer_game_calendar::{CalendarTime, CalendarYear};
use crate::vehicle::{EngineRef, OpenTTDEngine, VehicleType};
use crate::vehicle_func::CustomVehicleSpriteNum;
use crate::window_type::WindowClass;
use std::collections::BTreeMap;
pub(crate) mod properties;

/// The engine loading table: the tables its bodies reach, `_engine_counts`, and the engine
/// pool's allocation and `NewGRF` file lookups, which stay C++.
#[repr(C)]
pub struct Services {
    /// The engine queries' table: `Engine::Get`, `Engine::Iterate` and `PoolItem::index`.
    pub(crate) capabilities: &'static crate::engine_capabilities::Services,
    /// The company identity table, for `GetEngineLiveryScheme`.
    identity: &'static crate::company_identity::Services,
    /// The vehicle resolver table: `GetVehicleCallback`, a vehicle's index, and the rail and
    /// road types' badges.
    pub(crate) resolver: *const crate::newgrf_vehicle::Services,
    /// The shared table.
    pub(crate) shared: *const Shared,

    /// `_engine_counts`: the number of original engines of each vehicle type
    /// (`table/engines.h`), C++ data indexed by `VehicleType`.
    engine_counts: *const u8,

    /// `Engine::CanAllocateItem()`: the engine pool allocates in C++.
    can_allocate_item: extern "C" fn() -> bool,
    /// `_engine_pool.CleanPool()`.
    clean_pool: extern "C" fn(),
    /// `new Engine(type, internal_id)`: the new engine's record.
    construct: extern "C" fn(u8, u16) -> *const OpenTTDEngine,
    /// `new (index) Engine(type, internal_id)`.
    construct_at: extern "C" fn(u8, u16, u16),
    /// `GetFileByGRFID`: `_grf_files` is C++.
    pub(crate) get_file_by_grfid: extern "C" fn(u32) -> *mut GRFFile,
    /// `GetNewGRFSoundID` (`newgrf_sound.cpp`): the file's sounds are C++.
    get_new_grf_sound_id: extern "C" fn(*const GRFFile, u16) -> u16,
    /// `Engine::GetNumItems()`.
    get_num_items: extern "C" fn() -> usize,
    /// `Engine::GetPoolSize()`.
    get_pool_size: extern "C" fn() -> usize,
    /// `IsValidImageIndex<VEH_AIRCRAFT>` (`aircraft_cmd.cpp`), over `_aircraft_sprite`.
    pub(crate) is_valid_image_index_aircraft: extern "C" fn(u8) -> bool,
    /// `IsValidImageIndex<VEH_ROAD>` (`roadveh_cmd.cpp`), over `_roadveh_images`.
    pub(crate) is_valid_image_index_road: extern "C" fn(u8) -> bool,
    /// `IsValidImageIndex<VEH_SHIP>` (`ship_cmd.cpp`), over `_ship_sprites`.
    pub(crate) is_valid_image_index_ship: extern "C" fn(u8) -> bool,
    /// `IsValidImageIndex<VEH_TRAIN>` (`train_cmd.cpp`), over `_engine_sprite_base`.
    pub(crate) is_valid_image_index_train: extern "C" fn(u8) -> bool,
    /// `std::ranges::sort(ordering, EnginePreSort)` of `CommitVehicleListOrderChanges`. The
    /// order of engines that compare equal is the standard library's, and two engines can
    /// share type, GRF ID and local ID, so the sort stays the C++ library's.
    order_sort: extern "C" fn(*mut u16, usize),
    /// `ReloadNewGRFData` (`saveload/afterload.cpp`).
    reload_newgrf_data: extern "C" fn(),
}

impl Services {
    /// The shared table.
    #[allow(unsafe_code, reason = "the process-lifetime shared table")]
    pub(crate) fn shared(&self) -> &Shared {
        // SAFETY: The table names the process-lifetime shared table (the module's contract).
        unsafe { &*self.shared }
    }

    /// The vehicle resolver table.
    #[allow(unsafe_code, reason = "the process-lifetime resolver table")]
    fn resolver(&self) -> &crate::newgrf_vehicle::Services {
        // SAFETY: The table names the process-lifetime resolver table (the module's contract).
        unsafe { &*self.resolver }
    }

    /// `GetNewGRFSoundID`: resolve `NewGRF` sound ID. `file` is the `NewGRF` to get sound
    /// from, `sound_id` the GRF-specific sound ID (GRF-local for IDs above
    /// `ORIGINAL_SAMPLE_COUNT`). Returns the translated (global) sound ID, or
    /// `INVALID_SOUND`. The body stays C++ (`newgrf_sound.cpp`), where `PlayVehicleSound`
    /// and `PlayTileSound` call it too.
    pub(crate) fn get_new_grf_sound_id(&self, file: GRFFileRef<'_>, sound_id: SoundID) -> SoundID {
        SoundID((self.get_new_grf_sound_id)(file.as_ptr(), sound_id.0))
    }

    /// `_engine_counts[type]`.
    #[allow(unsafe_code, reason = "an element load of the C++ table")]
    fn engine_counts(&self, r#type: VehicleType) -> u8 {
        // SAFETY: `_engine_counts` has an element for each company-buildable vehicle type,
        // which every caller passes.
        unsafe { self.engine_counts.add(usize::from(r#type.0)).read() }
    }
}

/// Test-only table for `crate::test_tables`; its private fields keep it in this module.
#[cfg(test)]
pub(crate) const TEST_TABLE: Services = Services {
    capabilities: &crate::engine_capabilities::TEST_TABLE,
    identity: &crate::test_tables::COMPANY_IDENTITY,
    resolver: std::ptr::null(),
    shared: &crate::test_tables::SHARED,
    engine_counts: std::ptr::null(),
    can_allocate_item: crate::test_tables::unreachable0,
    clean_pool: crate::test_tables::unreachable0,
    construct: crate::test_tables::unreachable2,
    construct_at: crate::test_tables::unreachable3,
    get_file_by_grfid: crate::test_tables::unreachable1,
    get_new_grf_sound_id: crate::test_tables::unreachable2,
    get_num_items: crate::test_tables::unreachable0,
    get_pool_size: crate::test_tables::unreachable0,
    is_valid_image_index_aircraft: crate::test_tables::unreachable1,
    is_valid_image_index_road: crate::test_tables::unreachable1,
    is_valid_image_index_ship: crate::test_tables::unreachable1,
    is_valid_image_index_train: crate::test_tables::unreachable1,
    order_sort: crate::test_tables::unreachable2,
    reload_newgrf_data: crate::test_tables::unreachable0,
};

/* EngineOverrideManager (engine.cpp) */

/// `EngineIDMapping`, C++'s declaration in `engine_base.h`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EngineIDMapping {
    /// The GRF ID of the file the entity belongs to.
    pub(crate) grfid: u32,
    /// The internal ID within the GRF file.
    pub(crate) internal_id: u16,
    /// The engine type.
    pub(crate) r#type: u8,
    /// The (original) entity ID to use if this GRF is not available (currently not used).
    pub(crate) substitute_id: u8,
    /// The engine.
    pub(crate) engine: u16,
}

impl EngineIDMapping {
    /// `EngineIDMapping::Key(grfid, internal_id)`.
    pub(crate) const fn key(grfid: u32, internal_id: u16) -> u64 {
        ((grfid as u64) << 32) | internal_id as u64
    }

    /// `EngineIDMapping::Key() const`, also `EngineIDMappingKeyProjection`.
    pub(crate) const fn own_key(self) -> u64 {
        Self::key(self.grfid, self.internal_id)
    }
}

/// `_engine_mngr.mappings`: for each company-buildable vehicle type, the mappings sorted by
/// their key.
static MAPPINGS: GameState<[Vec<EngineIDMapping>; VehicleType::VEH_COMPANY_END.0 as usize]> =
    GameState::new([const { Vec::new() }; VehicleType::VEH_COMPANY_END.0 as usize]);

/// `_engine_mngr.mappings[type]`, borrowed until the next call of the caller.
#[allow(unsafe_code, reason = "the serialized loader's static")]
fn mappings(r#type: VehicleType) -> &'static mut Vec<EngineIDMapping> {
    // SAFETY: The module's contract: the game-state mutex serializes entries, and each
    // caller ends its borrow before any call that reaches the mappings again.
    unsafe { &mut (*MAPPINGS.get())[usize::from(r#type.0)] }
}

/// `EngineOverrideManager::ResetToDefaultMapping`: initializes the `EngineOverrideManager`
/// with the default engines.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the original's `uint` internal_id narrowed into the mapping's `uint16_t` and `uint8_t` members"
)]
pub(crate) fn reset_to_default_mapping(s: &Services) {
    let mut id = EngineID::BEGIN;
    for r#type in (VehicleType::VEH_TRAIN.0..=VehicleType::VEH_AIRCRAFT.0).map(VehicleType) {
        let map = mappings(r#type);
        map.clear();
        for internal_id in 0..u32::from(s.engine_counts(r#type)) {
            map.push(EngineIDMapping {
                grfid: INVALID_GRFID,
                internal_id: internal_id as u16,
                r#type: r#type.0,
                substitute_id: internal_id as u8,
                engine: id.0,
            });
            id = EngineID(id.0 + 1);
        }
    }
}

/// `EngineOverrideManager::GetID`: looks up an `EngineID` in the `EngineOverrideManager`.
/// `grfid` is the GRF ID that defines the scope of `grf_local_id`. If a `NewGRF` overrides
/// the engines of another `NewGRF`, the "scope grfid" is the ID of the overridden `NewGRF`.
/// If `dynamic_engines` is disabled, all `NewGRF`s share the same ID scope identified by
/// `INVALID_GRFID`. Returns the engine ID if present, or `EngineID::Invalid()` if not.
pub(crate) fn get_id(r#type: VehicleType, grf_local_id: u16, grfid: u32) -> EngineID {
    let map = mappings(r#type);
    let key = EngineIDMapping::key(grfid, grf_local_id);
    let it = map.partition_point(|m| m.own_key() < key);
    match map.get(it) {
        Some(m) if m.own_key() == key => EngineID(m.engine),
        _ => EngineID::INVALID,
    }
}

/// `EngineOverrideManager::UseUnreservedID`: look for an unreserved `EngineID` matching the
/// local id, and reserve it if found. `grfid` defines the scope of `grf_local_id`, as for
/// [`get_id`]. `static_access` tells whether to actually reserve the `EngineID`. Returns the
/// engine ID if present and now reserved, or `EngineID::Invalid()` if not.
pub(crate) fn use_unreserved_id(
    r#type: VehicleType,
    grf_local_id: u16,
    grfid: u32,
    static_access: bool,
) -> EngineID {
    let map = mappings(r#type);
    let key = EngineIDMapping::key(INVALID_GRFID, grf_local_id);
    let mut it = map.partition_point(|m| m.own_key() < key);
    if it == map.len() || map[it].own_key() != key {
        return EngineID::INVALID;
    }

    if !static_access && grfid != INVALID_GRFID {
        // Reserve the engine slot for the new grfid.
        map[it].grfid = grfid;

        // Relocate entry to its new position in the mapping list to keep it sorted.
        let p = map.partition_point(|m| m.own_key() < EngineIDMapping::key(grfid, grf_local_id));
        it = slide(map, it, it + 1, p).0;
    }

    EngineID(map[it].engine)
}

/// `EngineOverrideManager::SetID`.
pub(crate) fn set_id(
    r#type: VehicleType,
    grf_local_id: u16,
    grfid: u32,
    substitute_id: u8,
    engine: EngineID,
) {
    let map = mappings(r#type);
    let key = EngineIDMapping::key(grfid, grf_local_id);
    let it = map.partition_point(|m| m.own_key() < key);
    if it == map.len() || map[it].own_key() != key {
        map.insert(
            it,
            EngineIDMapping {
                grfid,
                internal_id: grf_local_id,
                r#type: r#type.0,
                substitute_id,
                engine: engine.0,
            },
        );
    } else {
        map[it].engine = engine.0;
    }
}

/// `EngineOverrideManager::ResetToCurrentNewGRFConfig`: tries to reset the engine mapping to
/// match the current `NewGRF` configuration. This is only possible when there are currently
/// no vehicles in the game. Returns false if resetting failed due to present vehicles.
pub(crate) fn reset_to_current_newgrf_config(s: &Services) -> bool {
    let r = s.resolver();
    let mut from = 0_u32;
    while let Some(v) = (s.shared().vehicle_next)(from) {
        from = v.index(r).0 + 1;
        if crate::vehicle_func::is_company_buildable_vehicle_type(v.vehicle_type()) {
            return false;
        }
    }

    // Reset the engines, they will get new EngineIDs
    reset_to_default_mapping(s);
    (s.reload_newgrf_data)();

    true
}

/// `SetupEngines`: initialise the engine pool with the data from the original vehicles.
pub(crate) fn setup_engines(s: &Services) {
    crate::window_func::close_window_by_class(WindowClass::WC_ENGINE_PREVIEW, 0);
    (s.clean_pool)();

    for r#type in (VehicleType::VEH_BEGIN.0..VehicleType::VEH_COMPANY_END.0).map(VehicleType) {
        // Verify that the engine override manager has at least been set up with the default
        // engines.
        assert_with(|| mappings(r#type).len() >= usize::from(s.engine_counts(r#type)));

        let mut i = 0;
        while let Some(&eid) = mappings(r#type).get(i) {
            (s.construct_at)(r#type.0, eid.internal_id, eid.engine);
            i += 1;
        }
    }
}

/// `EngineOverrideManager::Mappings(type)`: the mappings of one vehicle type, for save/load.
#[repr(C)]
pub struct MappingView {
    /// The first mapping.
    data: *const EngineIDMapping,
    /// The number of mappings.
    size: usize,
}

/// `EngineOverrideManager::Mappings(type)`, for save/load; live until the next mapping
/// change.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_mappings(r#type: u8) -> MappingView {
    let map = mappings(VehicleType(r#type));
    MappingView {
        data: map.as_ptr(),
        size: map.len(),
    }
}

/// `EngineOverrideManager::ClearMapping()`.
pub(crate) fn clear_mapping() {
    for r#type in (VehicleType::VEH_BEGIN.0..VehicleType::VEH_COMPANY_END.0).map(VehicleType) {
        *mappings(r#type) = Vec::new();
    }
}

/// [`clear_mapping`] for save/load.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_mapping_clear() {
    clear_mapping();
}

/// [`reset_to_default_mapping`] for `EngineOverrideManager::ResetToDefaultMapping`'s C++
/// callers.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_mapping_defaults(s: &Services) {
    reset_to_default_mapping(s);
}

/// [`get_id`] for `EngineOverrideManager::GetID`'s C++ callers.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_mapping_get(
    r#type: u8,
    grf_local_id: u16,
    grfid: u32,
) -> u16 {
    get_id(VehicleType(r#type), grf_local_id, grfid).0
}

/// [`set_id`] for `EngineOverrideManager::SetID`'s C++ callers.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_mapping_set(
    r#type: u8,
    grf_local_id: u16,
    grfid: u32,
    substitute_id: u8,
    engine: u16,
) {
    set_id(
        VehicleType(r#type),
        grf_local_id,
        grfid,
        substitute_id,
        EngineID(engine),
    );
}

/// [`reset_to_current_newgrf_config`] for `EngineOverrideManager::ResetToCurrentNewGRFConfig`'s
/// C++ callers.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_reset_config_abi(s: &Services) -> u8 {
    u8::from(reset_to_current_newgrf_config(s))
}

/* _grf_id_overrides, GetNewEngine and GetNewEngineID (newgrf.cpp) */

/// `_grf_id_overrides`.
static GRF_ID_OVERRIDES: GameState<BTreeMap<u32, u32>> = GameState::new(BTreeMap::new());

/// `_grf_id_overrides.find(grfid)`: the overridden GRF ID, if `grfid` has one.
#[allow(unsafe_code, reason = "the serialized loader's static")]
fn find_grf_id_override(grfid: u32) -> Option<u32> {
    // SAFETY: The module's contract; the borrow ends with the lookup.
    unsafe { &*GRF_ID_OVERRIDES.get() }.get(&grfid).copied()
}

/// `SetNewGRFOverride`: set the override for a `NewGRF`. `source_grfid` is the grfID which
/// wants to override another `NewGRF`; `target_grfid` is the grfID which is being
/// overridden.
#[allow(unsafe_code, reason = "the serialized loader's static")]
pub(crate) fn set_new_grf_override(source_grfid: u32, target_grfid: u32) {
    // SAFETY: The module's contract; each borrow ends with its statement.
    if target_grfid == 0 {
        unsafe { &mut *GRF_ID_OVERRIDES.get() }.remove(&source_grfid);
        grf_msg!(
            5,
            "SetNewGRFOverride: Removed override of 0x{:X}",
            source_grfid.swap_bytes()
        );
    } else {
        unsafe { &mut *GRF_ID_OVERRIDES.get() }.insert(source_grfid, target_grfid);
        grf_msg!(
            5,
            "SetNewGRFOverride: Added override of 0x{:X} to 0x{:X}",
            source_grfid.swap_bytes(),
            target_grfid.swap_bytes()
        );
    }
}

/// `_grf_id_overrides.clear()` of `ResetNewGRFData`.
#[allow(unsafe_code, reason = "the serialized loader's static")]
pub(crate) fn clear_grf_id_overrides() {
    // SAFETY: The module's contract.
    unsafe { &mut *GRF_ID_OVERRIDES.get() }.clear();
}

/// [`set_new_grf_override`] for `SetNewGRFOverride`'s C++ callers.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_set_override(source_grfid: u32, target_grfid: u32) {
    set_new_grf_override(source_grfid, target_grfid);
}

/// `_grf_id_overrides.find(source)` for C++'s `GetGRFOverride` facade: whether `source` has
/// an override, stored in `target`.
///
/// # Safety
/// `target` is writable.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_engine_override_get_abi(source: u32, target: *mut u32) -> u8 {
    match find_grf_id_override(source) {
        Some(value) => {
            // SAFETY: The caller's contract.
            unsafe { target.write(value) };
            1
        }
        None => 0,
    }
}

/// `GetCurrentGRFOverride`: get overridden GRF for current GRF if present, where `file` is
/// `_cur_gps.grffile`. Returns the overridden `GRFFile` if present, or `None`.
#[allow(unsafe_code, reason = "a file the lookup returns")]
pub(crate) fn get_current_grf_override<'a>(
    s: &'a Services,
    file: GRFFileRef<'_>,
) -> Option<GRFFileRef<'a>> {
    let found = find_grf_id_override(file.grfid())?;
    let grffile = (s.get_file_by_grfid)(found);
    // SAFETY: `GetFileByGRFID` returns a live file or null.
    unsafe { GRFFileRef::new(s.shared(), grffile.cast_const()) }
}

/// `GetNewEngine`: returns the engine associated to a certain `internal_id`, resp.
/// allocates it. `file` is the `NewGRF` that wants to change the engine, `type` the vehicle
/// type and `internal_id` the engine ID inside the `NewGRF`. If the engine is not present
/// and `static_access` is set, returns `None` instead of allocating a new engine (used for
/// static Action 0x04).
#[allow(
    clippy::cast_possible_truncation,
    reason = "`std::min<uint8_t>(internal_id, ..)` of `GetNewEngine` converts internal_id to uint8_t"
)]
pub(crate) fn get_new_engine(
    s: &Services,
    file: GRFFileRef<'_>,
    r#type: VehicleType,
    internal_id: u16,
    static_access: bool,
) -> Option<EngineRef> {
    let shared = s.shared();
    // Hack for add-on GRFs that need to modify another GRF's engines. This lets them use
    // the same engine slots.
    let mut scope_grfid = INVALID_GRFID; // If not using dynamic_engines, all newgrfs share their ID range
    if shared.settings().dynamic_engines() {
        // If dynamic_engies is enabled, there can be multiple independent ID ranges.
        scope_grfid = file.grfid();
        if let Some(target) = find_grf_id_override(file.grfid()) {
            scope_grfid = target;
            let grf_match = (s.get_file_by_grfid)(scope_grfid);
            if grf_match.is_null() {
                grf_msg!(
                    5,
                    "Tried mapping from GRFID {:x} to {:x} but target is not loaded",
                    file.grfid().swap_bytes(),
                    scope_grfid.swap_bytes()
                );
            } else {
                grf_msg!(
                    5,
                    "Mapping from GRFID {:x} to {:x}",
                    file.grfid().swap_bytes(),
                    scope_grfid.swap_bytes()
                );
            }
        }

        // Check if the engine is registered in the override manager
        let engine = get_id(r#type, internal_id, scope_grfid);
        if engine != EngineID::INVALID {
            let e = get(s.capabilities, engine);
            if !e.grf_prop().has_grf_file() {
                e.grf_prop().set_grf_file(shared, file.as_ptr());
            }
            return Some(e);
        }
    }

    // Check if there is an unreserved slot
    let engine = use_unreserved_id(r#type, internal_id, scope_grfid, static_access);
    if engine != EngineID::INVALID {
        let e = get(s.capabilities, engine);

        if !e.grf_prop().has_grf_file() {
            e.grf_prop().set_grf_file(shared, file.as_ptr());
            grf_msg!(
                5,
                "Replaced engine at index {} for GRFID {:x}, type {}, index {}",
                index(s.capabilities, e).0,
                file.grfid().swap_bytes(),
                r#type.0,
                internal_id
            );
        }

        return Some(e);
    }

    if static_access {
        return None;
    }

    if !(s.can_allocate_item)() {
        grf_msg!(0, "Can't allocate any more engines");
        return None;
    }

    let engine_pool_size = (s.get_pool_size)();

    // ... it's not, so create a new one based off an existing engine
    let e = EngineRef::of((s.construct)(r#type.0, internal_id));
    e.grf_prop().set_grf_file(shared, file.as_ptr());

    // Reserve the engine slot
    let substitute_id = (internal_id as u8).min(s.engine_counts(r#type));
    set_id(
        r#type,
        internal_id,
        scope_grfid,
        substitute_id,
        index(s.capabilities, e),
    );

    if engine_pool_size != (s.get_pool_size)() {
        // Resize temporary engine data ...
        resize_gted((s.get_pool_size)());
    }
    if r#type == VehicleType::VEH_TRAIN {
        fill_rail_type_labels(s, e);
    }

    grf_msg!(
        5,
        "Created new engine at index {} for GRFID {:x}, type {}, index {}",
        index(s.capabilities, e).0,
        file.grfid().swap_bytes(),
        r#type.0,
        internal_id
    );

    Some(e)
}

/// [`get_new_engine`] for `GetNewEngine`'s C++ callers: the engine's record, or null.
///
/// # Safety
/// `file` is the caller's live `NewGRF` file.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_new_engine(
    s: &Services,
    file: *const GRFFile,
    r#type: u8,
    internal_id: u16,
    static_access: bool,
) -> *const OpenTTDEngine {
    // SAFETY: The caller's contract.
    let file = unsafe { GRFFileRef::of(s.shared(), file) };
    get_new_engine(s, file, VehicleType(r#type), internal_id, static_access)
        .map_or(std::ptr::null(), EngineRef::as_ptr)
}

/// `GetNewEngineID`: return the ID of a new engine of the vehicle type `type`, with the
/// `NewGRF`-internal ID `internal_id`, provided by the `NewGRF` `file`. Depending on the
/// `dynamic_engine` setting and a possible override property the grfID may be unique or
/// overwriting or partially re-defining properties of an existing engine.
#[allow(
    unsafe_code,
    reason = "the original's untested dereference of the file"
)]
pub(crate) fn get_new_engine_id(
    s: &Services,
    file: Option<GRFFileRef<'_>>,
    r#type: VehicleType,
    internal_id: u16,
) -> EngineID {
    let mut scope_grfid = INVALID_GRFID; // If not using dynamic_engines, all newgrfs share their ID range
    if s.shared().settings().dynamic_engines() {
        // The original dereferences `file` untested here.
        // SAFETY: The module's contract: under `dynamic_engines` every caller passes a live
        // file (an engine with a variant or an articulated callback was defined by one).
        let file = unsafe {
            GRFFileRef::of(
                s.shared(),
                file.map_or(std::ptr::null(), GRFFileRef::as_ptr),
            )
        };
        scope_grfid = file.grfid();
        if let Some(target) = find_grf_id_override(file.grfid()) {
            scope_grfid = target;
        }
    }

    get_id(r#type, internal_id, scope_grfid)
}

/// [`get_new_engine_id`] for `GetNewEngineID`'s C++ callers.
///
/// # Safety
/// A non-null `file` is the caller's live `NewGRF` file, and `file` is non-null whenever
/// `dynamic_engines` is enabled, as the original's untested dereference requires.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_engine_new_id(
    s: &Services,
    file: *const GRFFile,
    r#type: u8,
    internal_id: u16,
) -> u16 {
    // SAFETY: The caller's contract.
    let file = unsafe { GRFFileRef::new(s.shared(), file) };
    get_new_engine_id(s, file, VehicleType(r#type), internal_id).0
}

/// `TranslateRefitMask`: translate the refit mask. `refit_mask` is `uint32_t` as it has not
/// been mapped to `CargoTypes`; `grffile` is the file whose cargo translation applies.
pub(crate) fn translate_refit_mask(refit_mask: u32, grffile: GRFFileRef<'_>) -> CargoTypes {
    let mut result = CargoTypes(0);
    for bit in crate::bitmath_func::SetBitIterator::new(u64::from(refit_mask)) {
        let cargo = get_cargo_translation(bit, grffile, true);
        if is_valid_cargo_type(cargo.0) {
            result.set_bit(cargo);
        }
    }
    result
}

/* newgrf_internal_vehicle.h */

/// `IsValidNewGRFImageIndex<T>`: helper to check whether an image index is valid for a
/// particular `NewGRF` vehicle, where `is_valid_image_index` is `IsValidImageIndex<T>` of the
/// type of vehicle. Returns true iff the image index is valid, or `CUSTOM_VEHICLE_SPRITENUM`
/// (use new graphics).
pub(crate) fn is_valid_newgrf_image_index(
    image_index: u8,
    is_valid_image_index: extern "C" fn(u8) -> bool,
) -> bool {
    u32::from(image_index) == CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.0
        || is_valid_image_index(image_index)
}

/// `CommonVehicleChangeInfo`: define properties common to all vehicles. `ei` is the engine
/// info, `prop` the property to change and `buf` the property value.
pub(crate) fn common_vehicle_change_info(
    ei: EngineInfoRef,
    prop: i32,
    buf: &mut ByteReaderRef<'_>,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    match prop {
        // Introduction date
        0x00 => ei.set_base_intro(
            CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR + i32::from(buf.read_word()?),
        ),

        // Decay speed
        0x02 => ei.set_decay_speed(buf.read_byte()?),

        // Vehicle life
        0x03 => ei.set_lifelength(CalendarYear(i32::from(buf.read_byte()?))),

        // Model life
        0x04 => ei.set_base_life(CalendarYear(i32::from(buf.read_byte()?))),

        // Climates available
        0x06 => ei.set_climates(LandscapeTypes(buf.read_byte()?)),

        // 0x07 Loading speed
        p if p == i32::from(PropertyID::PROP_VEHICLE_LOAD_AMOUNT.0) => {
            // Amount of cargo loaded during a vehicle's "loading tick"
            ei.set_load_amount(buf.read_byte()?);
        }

        _ => return Ok(ChangeInfoResult::CIR_UNKNOWN),
    }

    Ok(ChangeInfoResult::CIR_SUCCESS)
}

/// `ConvertTTDBasePrice`: converts TTD(P) Base Price pointers into the enum used by OTTD.
/// See <http://wiki.ttdpatch.net/tiki-index.php?page=BaseCosts>. `base_pointer` is the
/// TTD(P) Base Price Pointer and `error_location` the function name for grf error messages.
/// If `base_pointer` is valid, `index` is called to assign the matching price; else it is
/// left unchanged.
#[allow(
    clippy::cast_possible_truncation,
    reason = "`(Price)((base_pointer - start) / size)` of `ConvertTTDBasePrice`, below `PR_END`"
)]
pub(crate) fn convert_ttd_base_price(
    base_pointer: u32,
    error_location: &str,
    index: impl FnOnce(Price),
) {
    /// Position of first base price
    const START: u32 = 0x4B34;
    /// Size of each base price record
    const SIZE: u32 = 6;

    // Special value for 'none'
    if base_pointer == 0 {
        index(Price::INVALID_PRICE);
        return;
    }

    if base_pointer < START
        || !(base_pointer - START).is_multiple_of(SIZE)
        || (base_pointer - START) / SIZE >= u32::from(Price::PR_END.0)
    {
        grf_msg!(
            1,
            "{}: Unsupported running cost base 0x{:04X}, ignoring",
            error_location,
            base_pointer
        );
        return;
    }

    index(Price(((base_pointer - START) / SIZE) as u8));
}

/* _gted (newgrf.cpp) */

/// `GRFTempEngineData::Refittability`: summary state of refittability properties.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Refittability(u8);

impl Refittability {
    /// No properties assigned. Default refit masks shall be activated.
    pub(crate) const UNSET: Self = Self(0);
    /// GRF defined vehicle as not-refittable. The vehicle shall only carry the default cargo.
    pub(crate) const EMPTY: Self = Self(1);
    /// GRF defined the vehicle as refittable. If the refitmask is empty after translation
    /// (cargotypes not available), disable the vehicle.
    pub(crate) const NONEMPTY: Self = Self(2);
}

/// `GRFTempEngineData`: temporary engine data used when loading only.
pub(crate) struct GRFTempEngineData {
    /// Bitmask of cargo classes that are allowed as a refit.
    pub(crate) cargo_allowed: CargoClasses,
    /// Bitmask of cargo classes that are required to be all present to allow a cargo as a
    /// refit.
    pub(crate) cargo_allowed_required: CargoClasses,
    /// Bitmask of cargo classes that are disallowed as a refit.
    pub(crate) cargo_disallowed: CargoClasses,
    /// `railtypelabels`.
    pub(crate) railtypelabels: Vec<RailTypeLabel>,
    /// `roadtramtype`.
    pub(crate) roadtramtype: u8,
    /// GRF defining the cargo translation table to use if the default cargo is the 'first
    /// refittable'.
    pub(crate) defaultcargo_grf: *const GRFFile,
    /// Did the newgrf set any refittability property? If not, default refittability will be
    /// applied.
    pub(crate) refittability: Refittability,
    /// Temporary storage of RV prop 15, maximum speed in mph/0.8.
    pub(crate) rv_max_speed: u8,
    /// Cargo types always included in the refit mask.
    pub(crate) ctt_include_mask: CargoTypes,
    /// Cargo types always excluded from the refit mask.
    pub(crate) ctt_exclude_mask: CargoTypes,
}

impl Default for GRFTempEngineData {
    /// The value-initialised element `std::vector::resize` appends.
    fn default() -> Self {
        Self {
            cargo_allowed: CargoClasses::EMPTY,
            cargo_allowed_required: CargoClasses::EMPTY,
            cargo_disallowed: CargoClasses::EMPTY,
            railtypelabels: Vec::new(),
            roadtramtype: 0,
            defaultcargo_grf: std::ptr::null(),
            refittability: Refittability::UNSET,
            rv_max_speed: 0,
            ctt_include_mask: CargoTypes(0),
            ctt_exclude_mask: CargoTypes(0),
        }
    }
}

impl GRFTempEngineData {
    /// `UpdateRefittability`: update the summary refittability on setting a refittability
    /// property. `non_empty` is true if the GRF sets the vehicle to be refittable.
    pub(crate) fn update_refittability(&mut self, non_empty: bool) {
        if non_empty {
            self.refittability = Refittability::NONEMPTY;
        } else if self.refittability == Refittability::UNSET {
            self.refittability = Refittability::EMPTY;
        }
    }
}

/// `_gted`: temporary engine data used during `NewGRF` loading.
static GTED: GameState<Vec<GRFTempEngineData>> = GameState::new(Vec::new());

/// `&_gted[engine]`: valid until the next resize or clear of `_gted` (the module's
/// contract).
#[allow(
    unsafe_code,
    reason = "an element address of the serialized loader's static"
)]
pub(crate) fn gted(engine: EngineID) -> *mut GRFTempEngineData {
    // SAFETY: The module's contract: `_gted` holds an element for every engine of the pool
    // while the loader runs, and this takes only the element's address.
    unsafe { (*GTED.get()).as_mut_ptr().add(usize::from(engine.0)) }
}

/// `_gted.resize(size)`.
#[allow(unsafe_code, reason = "the serialized loader's static")]
fn resize_gted(size: usize) {
    // SAFETY: The module's contract: no element pointer is held across a resize.
    unsafe { &mut *GTED.get() }.resize_with(size, GRFTempEngineData::default);
}

/// `_gted[e->index].railtypelabels`, refilled from the engine's rail types: the loop
/// `GetNewEngine` and `ResetNewGRFData` each write.
#[allow(
    unsafe_code,
    reason = "the element of `_gted` the module's contract allows"
)]
fn fill_rail_type_labels(s: &Services, e: EngineRef) {
    let g = gted(index(s.capabilities, e));
    // SAFETY: The module's contract; each borrow ends with its statement.
    unsafe { (*g).railtypelabels.clear() };
    let railtypes = e.rail_veh_info().railtypes();
    for rt in crate::bitmath_func::SetBitIterator::new(railtypes.0).map(RailType) {
        let label = crate::rail::get_rail_type_info(s.shared(), rt).label();
        // SAFETY: As above.
        unsafe { (*g).railtypelabels.push(label) };
    }
}

/// `ResetNewGRFData`'s two statements on `_gted`.
pub(crate) fn allocate_gted(s: &Services) {
    // Allocate temporary refit/cargo class data
    resize_gted((s.get_pool_size)());

    // Fill rail type label temporary data for default trains
    for e in iterate_type(s.capabilities, VehicleType::VEH_TRAIN) {
        fill_rail_type_labels(s, e);
    }
}

/// `_gted.clear()` of `AfterLoadGRFs`.
#[allow(unsafe_code, reason = "the serialized loader's static")]
pub(crate) fn clear_gted() {
    // SAFETY: The module's contract: no element pointer is held across a clear.
    unsafe { &mut *GTED.get() }.clear();
}

/* CalculateRefitMasks (newgrf.cpp) */

/// One row of `CalculateRefitMasks`' `_default_refit_masks`.
struct DefaultRefitMasks {
    /// `climate`.
    climate: LandscapeTypes,
    /// `cargo_label`.
    cargo_label: CargoLabel,
    /// `cargo_allowed`.
    cargo_allowed: CargoClasses,
    /// `cargo_disallowed`.
    cargo_disallowed: CargoClasses,
}

/// `{a, b, ..}` of `CargoClasses`.
const fn classes(list: &[CargoClass]) -> CargoClasses {
    let mut result = CargoClasses::EMPTY;
    let mut i = 0;
    while i < list.len() {
        result = result.with(CargoClasses::from_element(list[i]));
        i += 1;
    }
    result
}

/// `{a, b, ..}` of `LandscapeTypes`.
const fn landscapes(list: &[LandscapeType]) -> LandscapeTypes {
    let mut result = LandscapeTypes::EMPTY;
    let mut i = 0;
    while i < list.len() {
        result = result.with(LandscapeTypes::from_element(list[i]));
        i += 1;
    }
    result
}

/// `_default_refit_masks` of `CalculateRefitMasks`.
const DEFAULT_REFIT_MASKS: [DefaultRefitMasks; 13] = {
    use CargoClass as C;
    const T: LandscapeType = LandscapeType::Temperate;
    const A: LandscapeType = LandscapeType::Arctic;
    const S: LandscapeType = LandscapeType::Tropic;
    const Y: LandscapeType = LandscapeType::Toyland;
    const fn row(
        climate: &[LandscapeType],
        cargo_label: CargoLabel,
        cargo_allowed: &[CargoClass],
        cargo_disallowed: &[CargoClass],
    ) -> DefaultRefitMasks {
        DefaultRefitMasks {
            climate: landscapes(climate),
            cargo_label,
            cargo_allowed: classes(cargo_allowed),
            cargo_disallowed: classes(cargo_disallowed),
        }
    }
    [
        row(
            &[T, A, S, Y],
            CargoLabel::CT_PASSENGERS,
            &[C::Passengers],
            &[],
        ),
        row(&[T, A, S], CargoLabel::CT_MAIL, &[C::Mail], &[]),
        row(
            &[T, A, S],
            CargoLabel::CT_VALUABLES,
            &[C::Armoured],
            &[C::Liquid],
        ),
        row(
            &[Y],
            CargoLabel::CT_MAIL,
            &[C::Mail, C::Armoured],
            &[C::Liquid],
        ),
        row(&[T, A], CargoLabel::CT_COAL, &[C::Bulk], &[]),
        row(&[S], CargoLabel::CT_COPPER_ORE, &[C::Bulk], &[]),
        row(&[Y], CargoLabel::CT_SUGAR, &[C::Bulk], &[]),
        row(&[T, A, S], CargoLabel::CT_OIL, &[C::Liquid], &[]),
        row(&[Y], CargoLabel::CT_COLA, &[C::Liquid], &[]),
        row(
            &[T],
            CargoLabel::CT_GOODS,
            &[C::PieceGoods, C::Express],
            &[C::Liquid, C::Passengers],
        ),
        row(
            &[A, S],
            CargoLabel::CT_GOODS,
            &[C::PieceGoods, C::Express],
            &[C::Liquid, C::Passengers, C::Refrigerated],
        ),
        row(&[A, S], CargoLabel::CT_FOOD, &[C::Refrigerated], &[]),
        row(
            &[Y],
            CargoLabel::CT_CANDY,
            &[C::PieceGoods, C::Express],
            &[C::Liquid, C::Passengers],
        ),
    ]
};

/// `_gted[engine].defaultcargo_grf`, or `e->GetGRF()` where it is null: the file whose
/// cargo translation table the refit computation uses.
#[allow(
    unsafe_code,
    reason = "the element of `_gted` the module's contract allows"
)]
fn defaultcargo_grf_or_grf(
    shared: &Shared,
    e: EngineRef,
    g: *mut GRFTempEngineData,
) -> Option<GRFFileRef<'_>> {
    // SAFETY: The module's contract; a non-null `defaultcargo_grf` is a loaded file.
    unsafe { GRFFileRef::new(shared, (*g).defaultcargo_grf) }.or_else(|| e.get_grf(shared))
}

/// `CalculateRefitMasks`: precalculate refit masks from cargo classes for all vehicles.
#[allow(
    unsafe_code,
    clippy::too_many_lines,
    reason = "the elements of `_gted` the module's contract allows; one original body"
)]
pub(crate) fn calculate_refit_masks(s: &Services) {
    let shared = s.shared();
    let cargo_specs = crate::cargo_registry::services();
    let mut original_known_cargoes = CargoTypes(0);
    for cargo_type in (0..CargoType::NUM_CARGO.0).map(CargoType) {
        if is_default_cargo(cargo_type) {
            original_known_cargoes.set_bit(cargo_type);
        }
    }

    for e in iterate(s.capabilities) {
        let engine = index(s.capabilities, e);
        let ei = e.info();
        let g = gted(engine);

        // Apply default cargo translation map if cargo type hasn't been set, either
        // explicitly or by aircraft cargo handling.
        if !is_valid_cargo_type(e.info().cargo_type().0) {
            e.info()
                .set_cargo_type(get_cargo_type_by_label(get_active_cargo_label(
                    e.info().cargo_label(),
                )));
        }

        // SAFETY (each `(*g)` of this body): the module's contract; each borrow ends with its
        // statement.
        // If the NewGRF did not set any cargo properties, we apply default values.
        if unsafe { (*g).defaultcargo_grf }.is_null() {
            // If the vehicle has any capacity, apply the default refit masks
            if e.r#type() != VehicleType::VEH_TRAIN || e.rail_veh_info().capacity() != 0 {
                if e.r#type() == VehicleType::VEH_AIRCRAFT {
                    // Aircraft default to "light" cargoes
                    unsafe {
                        (*g).cargo_allowed = classes(&[
                            CargoClass::Passengers,
                            CargoClass::Mail,
                            CargoClass::Armoured,
                            CargoClass::Express,
                        ]);
                        (*g).cargo_disallowed = classes(&[CargoClass::Liquid]);
                    }
                } else if e.r#type() == VehicleType::VEH_SHIP {
                    let label = get_active_cargo_label(ei.cargo_label());
                    match label {
                        CargoLabel::CT_PASSENGERS => unsafe {
                            // Ferries
                            (*g).cargo_allowed = classes(&[CargoClass::Passengers]);
                            (*g).cargo_disallowed = CargoClasses::EMPTY;
                        },
                        CargoLabel::CT_OIL => unsafe {
                            // Tankers
                            (*g).cargo_allowed = classes(&[CargoClass::Liquid]);
                            (*g).cargo_disallowed = CargoClasses::EMPTY;
                        },
                        _ => {
                            // Cargo ships
                            if s.shared().settings().landscape() == LandscapeType::Toyland {
                                // No tanker in toyland :(
                                unsafe {
                                    (*g).cargo_allowed = classes(&[
                                        CargoClass::Mail,
                                        CargoClass::Armoured,
                                        CargoClass::Express,
                                        CargoClass::Bulk,
                                        CargoClass::PieceGoods,
                                        CargoClass::Liquid,
                                    ]);
                                    (*g).cargo_disallowed = classes(&[CargoClass::Passengers]);
                                }
                            } else {
                                unsafe {
                                    (*g).cargo_allowed = classes(&[
                                        CargoClass::Mail,
                                        CargoClass::Armoured,
                                        CargoClass::Express,
                                        CargoClass::Bulk,
                                        CargoClass::PieceGoods,
                                    ]);
                                    (*g).cargo_disallowed =
                                        classes(&[CargoClass::Liquid, CargoClass::Passengers]);
                                }
                            }
                        }
                    }
                    e.ship_veh_info().set_old_refittable(true);
                } else if e.r#type() == VehicleType::VEH_TRAIN
                    && e.rail_veh_info().railveh_type() != RailVehicleTypes::WAGON
                {
                    // Train engines default to all cargoes, so you can build single-cargo
                    // consists with fast engines. Trains loading multiple cargoes may start
                    // stations accepting unwanted cargoes.
                    unsafe {
                        (*g).cargo_allowed = classes(&[
                            CargoClass::Passengers,
                            CargoClass::Mail,
                            CargoClass::Armoured,
                            CargoClass::Express,
                            CargoClass::Bulk,
                            CargoClass::PieceGoods,
                            CargoClass::Liquid,
                        ]);
                        (*g).cargo_disallowed = CargoClasses::EMPTY;
                    }
                } else {
                    // Train wagons and road vehicles are classified by their default cargo type
                    let label = get_active_cargo_label(ei.cargo_label());
                    for drm in &DEFAULT_REFIT_MASKS {
                        if !drm.climate.test(s.shared().settings().landscape()) {
                            continue;
                        }
                        if drm.cargo_label != label {
                            continue;
                        }

                        unsafe {
                            (*g).cargo_allowed = drm.cargo_allowed;
                            (*g).cargo_disallowed = drm.cargo_disallowed;
                        }
                        break;
                    }

                    // All original cargoes have specialised vehicles, so exclude them
                    unsafe { (*g).ctt_exclude_mask = original_known_cargoes };
                }
            }
            unsafe { (*g).update_refittability(!(*g).cargo_allowed.none()) };

            if is_valid_cargo_type(ei.cargo_type().0) {
                unsafe { (*g).ctt_exclude_mask.clr_bit(ei.cargo_type()) };
            }
        }

        // Set if the vehicle shall carry only the default cargo
        let only_defaultcargo;
        // Compute refittability
        {
            let mut mask = CargoTypes(0);
            let mut not_mask = CargoTypes(0);
            let xor_mask = ei.refit_mask();

            // If the original masks set by the grf are zero, the vehicle shall only carry the
            // default cargo.
            // Note: After applying the translations, the vehicle may end up carrying no defined
            // cargo. It becomes unavailable in that case.
            only_defaultcargo = unsafe { (*g).refittability } != Refittability::NONEMPTY;

            if !unsafe { (*g).cargo_allowed }.none() {
                // Build up the list of cargo types from the set cargo classes.
                for cs in crate::cargotype::iterate(cargo_specs) {
                    if cs.classes().any(unsafe { (*g).cargo_allowed })
                        && cs.classes().all(unsafe { (*g).cargo_allowed_required })
                    {
                        mask.set_bit(cs.index());
                    }
                    if cs.classes().any(unsafe { (*g).cargo_disallowed }) {
                        not_mask.set_bit(cs.index());
                    }
                }
            }

            ei.set_refit_mask(((mask & !not_mask) ^ xor_mask) & cargo_mask());

            // Apply explicit refit includes/excludes.
            ei.set_refit_mask(ei.refit_mask() | unsafe { (*g).ctt_include_mask });
            ei.set_refit_mask(ei.refit_mask() & !unsafe { (*g).ctt_exclude_mask });

            // Custom refit mask callback.
            let file = defaultcargo_grf_or_grf(shared, e, g);
            if let Some(file) = file
                && e.info()
                    .callback_mask()
                    .test(VehicleCallbackMask::CustomRefit)
            {
                for cs in crate::cargotype::iterate(cargo_specs) {
                    let local_slot = file.cargo_map(cs.index());
                    let callback = crate::newgrf_vehicle::get_vehicle_callback(
                        s.resolver(),
                        CallbackID::CBID_VEHICLE_CUSTOM_REFIT,
                        u32::from(cs.classes().0),
                        u32::from(local_slot),
                        engine,
                        None,
                    );
                    match callback {
                        CALLBACK_FAILED | 0 => {} // Do nothing.
                        1 => {
                            let mut refit_mask = ei.refit_mask();
                            refit_mask.set_bit(cs.index());
                            ei.set_refit_mask(refit_mask);
                        }
                        2 => {
                            let mut refit_mask = ei.refit_mask();
                            refit_mask.clr_bit(cs.index());
                            ei.set_refit_mask(refit_mask);
                        }

                        _ => crate::engine_capabilities::error_unknown_callback_result(
                            s.capabilities,
                            file.grfid(),
                            CallbackID::CBID_VEHICLE_CUSTOM_REFIT,
                            callback,
                        ),
                    }
                }
            }
        }

        // Clear invalid cargoslots (from default vehicles or pre-NewCargo GRFs)
        if is_valid_cargo_type(ei.cargo_type().0) && !cargo_mask().has_bit(ei.cargo_type()) {
            ei.set_cargo_type(CargoType::INVALID_CARGO);
        }

        // Ensure that the vehicle is either not refittable, or that the default cargo is one of
        // the refittable cargoes.
        // Note: Vehicles refittable to no cargo are handle differently to vehicle refittable to
        // a single cargo. The latter might have subtypes.
        if !only_defaultcargo
            && (e.r#type() != VehicleType::VEH_SHIP || e.ship_veh_info().old_refittable())
            && is_valid_cargo_type(ei.cargo_type().0)
            && !ei.refit_mask().has_bit(ei.cargo_type())
        {
            ei.set_cargo_type(CargoType::INVALID_CARGO);
        }

        // Check if this engine's cargo type is valid. If not, set to the first refittable
        // cargo type. Finally disable the vehicle, if there is still no cargo.
        if !is_valid_cargo_type(ei.cargo_type().0) && ei.refit_mask() != CargoTypes(0) {
            // Figure out which CTT to use for the default cargo, if it is 'first refittable'.
            let file = defaultcargo_grf_or_grf(shared, e, g);
            if let Some(file) = file
                && file.grf_version() >= 8
                && !file.cargo_list().is_empty()
            {
                // Use first refittable cargo from cargo translation table
                let mut best_local_slot = u8::MAX;
                let refit_mask = ei.refit_mask();
                for cargo_type in crate::cargotype::SetCargoBitIterator::new(refit_mask) {
                    let local_slot = file.cargo_map(cargo_type);
                    if local_slot < best_local_slot {
                        best_local_slot = local_slot;
                        ei.set_cargo_type(cargo_type);
                    }
                }
            }

            if !is_valid_cargo_type(ei.cargo_type().0) {
                // Use first refittable cargo slot
                ei.set_cargo_type(CargoType(crate::bitmath_func::find_first_bit(
                    ei.refit_mask().0,
                )));
            }
        }
        if !is_valid_cargo_type(ei.cargo_type().0)
            && e.r#type() == VehicleType::VEH_TRAIN
            && e.rail_veh_info().railveh_type() != RailVehicleTypes::WAGON
            && e.rail_veh_info().capacity() == 0
        {
            // For train engines which do not carry cargo it does not matter if their cargo type
            // is invalid. Fallback to the first available instead, if the cargo type has not
            // been changed (as indicated by cargo_label not being CT_INVALID).
            if get_active_cargo_label(ei.cargo_label()) != CargoLabel::CT_INVALID {
                ei.set_cargo_type(CargoType(crate::bitmath_func::find_first_bit(
                    standard_cargo_mask().0,
                )));
            }
        }
        if !is_valid_cargo_type(ei.cargo_type().0) {
            ei.set_climates(LandscapeTypes::EMPTY);
        }

        // Clear refit_mask for not refittable ships
        if e.r#type() == VehicleType::VEH_SHIP && !e.ship_veh_info().old_refittable() {
            ei.set_refit_mask(CargoTypes(0));
        }
    }
}

/* FinaliseEngineArray (newgrf.cpp) */

/// `SetBit(_loaded_newgrf_features.used_liveries, ls)`.
#[allow(
    unsafe_code,
    reason = "a field-sized load and store of the loader's global"
)]
fn set_used_liveries_bit(s: &Services, ls: LiveryScheme) {
    let used_liveries = s.shared().settings().used_liveries;
    // SAFETY: The settings catalog names the process-wide `_loaded_newgrf_features`, which
    // the serialized loader writes; no reference to it is held.
    let mut value = unsafe { used_liveries.read() };
    crate::bitmath_func::set_bit64(&mut value, ls.0);
    // SAFETY: As above.
    unsafe { used_liveries.write(value) };
}

/// `FinaliseEngineArray`: check for invalid engines.
#[allow(
    unsafe_code,
    clippy::too_many_lines,
    reason = "the original's untested dereference of the engine's file; one original body"
)]
pub(crate) fn finalise_engine_array(s: &Services) {
    let shared = s.shared();
    for e in iterate(s.capabilities) {
        if e.get_grf(shared).is_none() {
            let id = index(s.capabilities, e);
            let found = mappings(e.r#type())
                .iter()
                .find(|m| m.engine == id.0)
                .copied();
            if found.is_none_or(|found| {
                found.grfid != INVALID_GRFID || found.internal_id != u16::from(found.substitute_id)
            }) {
                e.info().set_string_id(STR_NEWGRF_INVALID_ENGINE);
            }
        }

        // Do final mapping on variant engine ID.
        if e.info().variant_id() != EngineID::INVALID {
            e.info().set_variant_id(get_new_engine_id(
                s,
                e.get_grf(shared),
                e.r#type(),
                e.info().variant_id().0,
            ));
        }

        if !e.info().climates().test(s.shared().settings().landscape()) {
            continue;
        }

        match e.r#type() {
            VehicleType::VEH_TRAIN => {
                let railtypes = e.rail_veh_info().railtypes();
                for rt in crate::bitmath_func::SetBitIterator::new(railtypes.0).map(RailType) {
                    crate::engine::bindings::append_copyable_badge_list(
                        shared,
                        e,
                        rail_type_badges(s, rt),
                        GrfSpecFeature::GSF_TRAINS,
                    );
                }
            }
            VehicleType::VEH_ROAD => crate::engine::bindings::append_copyable_badge_list(
                shared,
                e,
                road_type_badges(s, e.road_veh_info().roadtype()),
                GrfSpecFeature::GSF_ROADVEHICLES,
            ),
            _ => {}
        }

        // Skip wagons, there livery is defined via the engine
        if e.r#type() != VehicleType::VEH_TRAIN
            || e.rail_veh_info().railveh_type() != RailVehicleTypes::WAGON
        {
            let ls = crate::company_identity::get_engine_livery_scheme(
                s.identity,
                index(s.capabilities, e),
                EngineID::INVALID,
                None,
            );
            set_used_liveries_bit(s, ls);
            // Note: For ships and roadvehicles we assume that they cannot be refitted between
            // passenger and freight

            if e.r#type() == VehicleType::VEH_TRAIN {
                set_used_liveries_bit(s, LiveryScheme::LS_FREIGHT_WAGON);
                match ls {
                    LiveryScheme::LS_STEAM
                    | LiveryScheme::LS_DIESEL
                    | LiveryScheme::LS_ELECTRIC
                    | LiveryScheme::LS_MONORAIL
                    | LiveryScheme::LS_MAGLEV => set_used_liveries_bit(
                        s,
                        LiveryScheme(
                            LiveryScheme::LS_PASSENGER_WAGON_STEAM.0 + ls.0
                                - LiveryScheme::LS_STEAM.0,
                        ),
                    ),

                    LiveryScheme::LS_DMU | LiveryScheme::LS_EMU => set_used_liveries_bit(
                        s,
                        LiveryScheme(
                            LiveryScheme::LS_PASSENGER_WAGON_DIESEL.0 + ls.0
                                - LiveryScheme::LS_DMU.0,
                        ),
                    ),

                    _ => not_reached(),
                }
            }
        }
    }

    // Check engine variants don't point back on themselves (either directly or via a loop) then
    // set appropriate flags on variant engine. This is performed separately as all variant
    // engines need to have been resolved. Use Floyd's cycle-detection algorithm to handle the
    // case where a cycle is present but does not include the starting engine ID.
    for e in iterate(s.capabilities) {
        let mut parent = e.info().variant_id();
        let mut parent_slow = parent;
        let mut update_slow = false;
        while parent != EngineID::INVALID {
            parent = get(s.capabilities, parent).info().variant_id();
            if update_slow {
                parent_slow = get(s.capabilities, parent_slow).info().variant_id();
            }
            update_slow = !update_slow;
            if parent != index(s.capabilities, e) && parent != parent_slow {
                continue;
            }

            // Engine looped back on itself, so clear the variant.
            e.info().set_variant_id(EngineID::INVALID);

            // The original dereferences `e->GetGRF()` untested, and only where the message
            // prints: an engine with a variant was defined by a loaded file.
            grf_msg!(
                1,
                "FinaliseEngineArray: Variant of engine {:x} in '{}' loops back on itself",
                e.grf_prop().local_id(),
                // SAFETY: As above.
                Bytes(
                    unsafe {
                        GRFFileRef::of(
                            shared,
                            e.get_grf(shared)
                                .map_or(std::ptr::null(), GRFFileRef::as_ptr),
                        )
                    }
                    .filename()
                )
            );
            break;
        }

        if e.info().variant_id() != EngineID::INVALID {
            let variant = get(s.capabilities, e.info().variant_id());
            variant.set_display_flags(
                variant.display_flags()
                    | EngineDisplayFlags::from_element(EngineDisplayFlag::HasVariants)
                    | EngineDisplayFlags::from_element(EngineDisplayFlag::IsFolded),
            );
        }
    }
}

/// `GetRailTypeInfo(rt)->badges`, through the resolver table's binding.
#[allow(unsafe_code, reason = "the resolver table's leaf")]
fn rail_type_badges(s: &Services, rt: RailType) -> crate::newgrf_specs::BadgeSpan {
    // SAFETY: The leaf reads the live rail type's badges.
    unsafe { (s.resolver().rail_badge)(rt) }
}

/// `GetRoadTypeInfo(rt)->badges`, through the resolver table's binding.
#[allow(unsafe_code, reason = "the resolver table's leaf")]
fn road_type_badges(s: &Services, rt: RoadType) -> crate::newgrf_specs::BadgeSpan {
    // SAFETY: The leaf reads the live road type's badges.
    unsafe { (s.resolver().road_badge)(rt) }
}

/// `FinaliseBadges`' engine loop for the badge of `file`: append `badge` to every engine
/// from `file`, returning the features of those engines' types.
#[allow(unsafe_code, reason = "the live record's badge vector")]
fn finalise_file_badges(
    s: &Services,
    file: *const GRFFile,
    badge: crate::newgrf_badge_type::BadgeID,
) -> crate::newgrf::GrfSpecFeatures {
    let mut features = crate::newgrf::GrfSpecFeatures::EMPTY;
    for e in iterate(s.capabilities) {
        if e.grf_prop().grffile() != file {
            continue;
        }
        // SAFETY: The engine is live (the module's contract) and nothing else borrows its
        // badge vector during the push.
        unsafe { (*e.as_ptr().cast_mut()).bindings.badges.push(badge.0) };
        features.set(GrfSpecFeature(GrfSpecFeature::GSF_TRAINS.0 + e.r#type().0));
    }
    features
}

/// [`finalise_file_badges`] for `FinaliseBadges`, which stays C++ until the badge port.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_file_badge(
    s: &Services,
    file: *const GRFFile,
    badge: u32,
) -> u32 {
    finalise_file_badges(s, file, crate::newgrf_badge_type::BadgeID(badge)).0
}

/* AfterLoadGRFs (newgrf.cpp) */

/// `AfterLoadGRFs`' two loops that bind road vehicles to road types and trains to rail types.
#[allow(
    unsafe_code,
    reason = "the elements of `_gted` the module's contract allows"
)]
pub(crate) fn bind_engine_types(s: &Services) {
    let shared = s.shared();
    for e in iterate_type(s.capabilities, VehicleType::VEH_ROAD) {
        let g = gted(index(s.capabilities, e));
        // SAFETY (each `(*g)` of this loop): the module's contract; each borrow ends with its
        // statement.
        if unsafe { (*g).rv_max_speed } != 0 {
            // Set RV maximum speed from the mph/0.8 unit value
            e.road_veh_info()
                .set_max_speed(u16::from(unsafe { (*g).rv_max_speed }) * 4);
        }

        let rtt = if e.info().misc_flags().test(EngineMiscFlag::RoadIsTram) {
            RoadTramType::RTT_TRAM
        } else {
            RoadTramType::RTT_ROAD
        };

        let file = e.get_grf(shared);
        let Some(file) = file.filter(|_| unsafe { (*g).roadtramtype } != 0) else {
            e.road_veh_info()
                .set_roadtype(if rtt == RoadTramType::RTT_TRAM {
                    RoadType::ROADTYPE_TRAM
                } else {
                    RoadType::ROADTYPE_ROAD
                });
            continue;
        };

        // Remove +1 offset.
        unsafe { (*g).roadtramtype -= 1 };

        let list = if rtt == RoadTramType::RTT_TRAM {
            file.tramtype_list()
        } else {
            file.roadtype_list()
        };
        let roadtramtype = usize::from(unsafe { (*g).roadtramtype });
        if roadtramtype < list.len() {
            // SAFETY: The index is below the list's length, and nothing has changed the list
            // since it was read.
            let rtl = unsafe { list.at(roadtramtype) };
            let rt = crate::type_registry::get_road_type_by_label(rtl, true);
            if rt != RoadType::INVALID_ROADTYPE
                && crate::road::availability::get_road_tram_type(rt) == rtt
            {
                e.road_veh_info().set_roadtype(rt);
                continue;
            }
        }

        // Road type is not available, so disable this engine
        e.info().set_climates(LandscapeTypes::EMPTY);
    }

    for e in iterate_type(s.capabilities, VehicleType::VEH_TRAIN) {
        let g = gted(index(s.capabilities, e));
        let mut railtypes = RailTypes::EMPTY;
        let mut i = 0;
        // SAFETY: The module's contract; each borrow ends with its statement.
        while let Some(&label) = unsafe { <[RailTypeLabel]>::get(&(*g).railtypelabels, i) } {
            let rt = crate::type_registry::get_rail_type_by_label(label, true);
            if rt != RailType::INVALID_RAILTYPE {
                railtypes = railtypes.set(rt, true);
            }
            i += 1;
        }

        if railtypes.any() {
            e.rail_veh_info().set_railtypes(railtypes);
            e.rail_veh_info().set_intended_railtypes(railtypes);
        } else {
            // Rail type is not available, so disable this engine
            e.info().set_climates(LandscapeTypes::EMPTY);
        }
    }
}

/* Vehicle purchase list order (newgrf_engine.cpp) */

/// `ListOrderChange`.
#[derive(Clone, Copy)]
struct ListOrderChange {
    /// Engine ID.
    engine: EngineID,
    /// GRF-local ID.
    target: u16,
}

/// `_list_order_changes`.
static LIST_ORDER_CHANGES: GameState<Vec<ListOrderChange>> = GameState::new(Vec::new());

/// `AlterVehicleListOrder`: record a vehicle `ListOrderChange`. `engine` is the engine to
/// move and `target` the local engine ID to move `engine` in front of. All sorting is done
/// later in [`commit_vehicle_list_order_changes`].
#[allow(unsafe_code, reason = "the serialized loader's static")]
pub(crate) fn alter_vehicle_list_order(engine: EngineID, target: u16) {
    // Add the list order change to a queue
    // SAFETY: The module's contract.
    unsafe { &mut *LIST_ORDER_CHANGES.get() }.push(ListOrderChange { engine, target });
}

/// `CommitVehicleListOrderChanges`: determine default engine sorting and execute recorded
/// `ListOrderChange`s from [`alter_vehicle_list_order`].
#[allow(
    unsafe_code,
    clippy::cast_possible_truncation,
    reason = "the serialized loader's static; `std::iota` over EngineID and the original's `uint16_t` index narrow the pool's size_t count"
)]
pub(crate) fn commit_vehicle_list_order_changes(s: &Services) {
    // Build a list of EngineIDs. EngineIDs are sequential from 0 up to the number of pool
    // items with no gaps.
    let mut ordering: Vec<EngineID> = (0..(s.get_num_items)())
        .map(|id| EngineID(EngineID::BEGIN.0 + id as u16))
        .collect();

    // Pre-sort engines by scope-grfid and local index
    (s.order_sort)(ordering.as_mut_ptr().cast(), ordering.len());

    // Apply Insertion-Sort operations
    let mut i = 0;
    // SAFETY: The module's contract; the borrow ends with the copy.
    while let Some(&loc) = unsafe { &*LIST_ORDER_CHANGES.get() }.get(i) {
        i += 1;
        let source = loc.engine;

        let engine_source = get(s.capabilities, source);
        if engine_source.grf_prop().local_id() == loc.target {
            continue;
        }

        let target = get_id(
            engine_source.r#type(),
            loc.target,
            engine_source.grf_prop().grfid(),
        );
        if target == EngineID::INVALID {
            continue;
        }

        let it_source = ordering.iter().position(|&id| id == source);
        let it_target = ordering.iter().position(|&id| id == target);

        assert_with(|| it_source.is_some() && it_target.is_some());
        assert_with(|| it_source != it_target);
        // Where assertions are compiled out the original slides an end iterator, which is
        // undefined; no input reaches it, since both IDs come from the pool the list holds.
        let (Some(it_source), Some(it_target)) = (it_source, it_target) else {
            continue;
        };

        // Move just this item to before the target.
        slide(&mut ordering, it_source, it_source + 1, it_target);
    }

    // Store final sort-order
    for (index, &eid) in ordering.iter().enumerate() {
        get(s.capabilities, eid).set_list_position(index as u16);
    }

    // Clear out the queue
    // SAFETY: The module's contract.
    let changes = unsafe { &mut *LIST_ORDER_CHANGES.get() };
    changes.clear();
    changes.shrink_to_fit();
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDEngineLoadingServices" ["engine_loading"] => Services {
        capabilities,
        identity,
        resolver,
        shared,
        engine_counts,
        can_allocate_item,
        clean_pool,
        construct,
        construct_at,
        get_file_by_grfid,
        get_new_grf_sound_id,
        get_num_items,
        get_pool_size,
        is_valid_image_index_aircraft,
        is_valid_image_index_road,
        is_valid_image_index_ship,
        is_valid_image_index_train,
        order_sort,
        reload_newgrf_data,
    };
    "EngineIDMapping" ["engine_loading"] => EngineIDMapping { grfid, internal_id, r#type => type, substitute_id, engine };
    "OpenTTDEngineMappingView" ["engine_loading"] => MappingView { data, size };
    "OpenTTDNewGRFCargoLabel" ["engine_loading"] => crate::newgrf::CargoLabelChoice { value, mixed };
}

#[cfg(test)]
mod tests;
