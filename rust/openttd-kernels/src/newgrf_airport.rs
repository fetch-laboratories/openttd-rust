/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_airport.h`, `newgrf_airport.cpp`, `newgrf_airporttiles.h` and
//! `newgrf_airporttiles.cpp`: `NewGRF` handling of airports and airport tiles, without the
//! drawing and GUI functions, which stay C++, and without `AnimateAirportTile` and the airport
//! animation triggers, which are `animated_tile.rs`'s.
//!
//! # The resolvers
//!
//! [`AirportScopeResolver`] and [`AirportTileScopeResolver`] are the original's scopes as
//! records that both languages use in place: a Rust caller builds them inside its own
//! [`AirportTileResolverObject`], and the C++ scope resolvers embed them for the drawing
//! callers, the build GUI, the debug window and the fixtures that still build a C++ object.
//! Only C++ builds an `AirportResolverObject`, so this file holds its bodies and no Rust type.
//!
//! # Contract
//!
//! Every entry holds the game-state mutex, and the airport table is in place from game start.
//! A scope's station is null or a live `Station`, and its specs are live: specs live while
//! their `GRFFile` does, which outlives every game. A scope's record is live for its object's
//! evaluation, which may reenter a scope function with the same record, so the record is read
//! through its pointer, field by field, and no Rust reference to it lives across a call.
use crate::airport::{AirportTypes, INVALID_AIRPORTTILE, NEW_AIRPORTTILE_OFFSET, NUM_AIRPORTTILES};
use crate::bitmath_func::{has_bit, sb};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::debug::debug;
use crate::direction_type::Axis;
use crate::game_state::GameState;
use crate::map_func::World;
use crate::newgrf::GRFFileRef;
use crate::newgrf_animation_base::AnimationBase;
use crate::newgrf_callbacks::{AirportTileCallbackMask, AirportTileCallbackMasks, CallbackID};
use crate::newgrf_class::{ClassSpec, Registry};
use crate::newgrf_commons::get_nearby_tile;
use crate::newgrf_specs::{SpecServices, Specs};
use crate::newgrf_spritegroup::{
    RegisterSpan, ResolverClass, ResolverObject, ResolverObjectMethods, ResolverScopes, ScopeClass,
    ScopeData, ScopeResolver, VarSpriteGroupScope,
};
use crate::newgrf_storage::{PersistentStorageArray, PersistentStorageRef};
use crate::station::{BaseStation, Station};
use crate::station_cmd::AirportSpec;
use crate::station_map::StationGfx;
use crate::station_type::{AirportAnimationTrigger, AirportAnimationTriggers, StationID};
use crate::table::strings::{
    STR_AIRPORT_CLASS_HELIPORTS, STR_AIRPORT_CLASS_HUB, STR_AIRPORT_CLASS_LARGE,
    STR_AIRPORT_CLASS_SMALL,
};
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_calendar::{CalendarDate, CalendarYear};
use crate::town::resolver::{NativeTownHolder, TownHolder};
use crate::town_type::TownHandle;
use std::{ffi::c_void, ptr};

/// `AirportClassID`: list of default airport classes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AirportClassID(u8);
crate::enum_type::impl_underlying!(AirportClassID, u8);
#[allow(
    dead_code,
    reason = "newgrf_airport.h's whole enum; Rust reads APC_MAX only"
)]
impl AirportClassID {
    /// Lowest valid airport class id
    pub const APC_BEGIN: Self = Self(0);
    /// id for small airports class
    pub const APC_SMALL: Self = Self(0);
    /// id for large airports class
    pub const APC_LARGE: Self = Self(1);
    /// id for hub airports class
    pub const APC_HUB: Self = Self(2);
    /// id for heliports
    pub const APC_HELIPORT: Self = Self(3);
    /// maximum number of airport classes
    pub const APC_MAX: Self = Self(16);
}

/// `TTDPAirportType`: TTDP airport types. Used to map our types to `TTDPatch`'s
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TTDPAirportType(u8);
crate::enum_type::impl_underlying!(TTDPAirportType, u8; to_underlying);
#[allow(
    dead_code,
    reason = "newgrf_airport.h's whole enum; Rust reads ATP_TTDP_LARGE only"
)]
impl TTDPAirportType {
    /// Same as `AT_SMALL`
    pub const ATP_TTDP_SMALL: Self = Self(0);
    /// Same as `AT_LARGE`
    pub const ATP_TTDP_LARGE: Self = Self(1);
    /// Same as `AT_HELIPORT`
    pub const ATP_TTDP_HELIPORT: Self = Self(2);
    /// Same as `AT_OILRIG`
    pub const ATP_TTDP_OILRIG: Self = Self(3);
}

/// The airport table, which C++ fills.
#[repr(C)]
pub struct Services {
    /// `st->airport.psa`.
    airport_psa: extern "C" fn(*const BaseStation) -> *mut PersistentStorageArray<256>,
    /// `AirportTileSpec::animation_special_flags`.
    animation_special_flags: extern "C" fn(*const AirportTileSpec) -> u8,
    /// `AirportTileSpec::animation.triggers`.
    animation_triggers: extern "C" fn(*const AirportTileSpec) -> u8,
    /// `&AirportSpec::specs[type]`. The name is the slot's while `airport_definitions.rs`
    /// binds the same leaf as `airport_base` (#734).
    base_spec: extern "C" fn(u16) -> *const AirportSpec,
    /// `Station::GetByTile`.
    pub(crate) by_tile: extern "C" fn(u32) -> *mut Station,
    /// `AirportSpec::catchment`.
    pub(crate) catchment: extern "C" fn(*const AirportSpec) -> u8,
    /// `AirportSpec::depots.size()`.
    pub(crate) depot_count: extern "C" fn(*const AirportSpec) -> usize,
    /// `AirportSpec::depots[index].ti`.
    pub(crate) depot_offset:
        extern "C" fn(*const AirportSpec, usize) -> crate::map_type::TileIndexDiffC,
    /// `GetAirport(AT_DUMMY)`: the dummy airport's finite state machine.
    pub(crate) dummy_fta: *const c_void,
    /// `&AirportSpec::dummy`.
    pub(crate) dummy_spec: *const AirportSpec,
    /// `AirportResolverObject::town_scope` of a C++ object: its scope, or null.
    existing_town: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    /// `AirportSpec::fsm`.
    pub(crate) fta: extern "C" fn(*const AirportSpec) -> *const c_void,
    /// `AirportFTAClass::layout[index].heading`.
    pub(crate) fta_heading: extern "C" fn(*const c_void, u32) -> u8,
    /// `AirportFTAClass::layout[index].position`.
    pub(crate) fta_position: extern "C" fn(*const c_void, u32) -> u8,
    /// `Station::Get`.
    pub(crate) get_station: extern "C" fn(u16) -> *mut Station,
    /// `st->airport.GetHangarTile(index)` over the selected spec.
    pub(crate) hangar_tile: extern "C" fn(*const BaseStation, u32, *const AirportSpec) -> u32,
    /// `st->airport.HasHangar()` over the selected spec.
    pub(crate) has_hangar: extern "C" fn(*const BaseStation, *const AirportSpec) -> bool,
    /// `st->airport.layout`.
    layout: extern "C" fn(*const BaseStation) -> u8,
    /// `AirportResolverObject::town_scope.emplace(*this, t, readonly)` of a C++ object.
    make_town: unsafe extern "C" fn(*mut c_void, *mut TownHandle, bool) -> *mut c_void,
    /// `AirportSpec::max_year`.
    max_year: extern "C" fn(*const AirportSpec) -> i32,
    /// `AirportSpec::min_year`.
    min_year: extern "C" fn(*const AirportSpec) -> i32,
    /// `st->airport.GetRotatedTileFromOffset(offset, spec)`.
    pub(crate) rotated_offset: extern "C" fn(
        *const BaseStation,
        crate::map_type::TileIndexDiffC,
        *const AirportSpec,
    ) -> u32,
    /// `st->airport.psa = psa`.
    set_airport_psa:
        extern "C" fn(*mut BaseStation, *mut crate::newgrf_storage::BasePersistentStorageArray),
    /// The shared table.
    shared: *const crate::services::Services,
    /// `st->index`, for the callers of [`Services::station_index`].
    station_id: extern "C" fn(*const BaseStation) -> u16,
    /// The persistent storage table.
    storage: *const crate::newgrf_storage::Services,
    /// `&AirportTileSpec::tiles[gfx]`, named as `base_spec` while `airport_definitions.rs`
    /// binds the same leaf as `tile_base` (#734).
    tile_spec: extern "C" fn(u8) -> *const AirportTileSpec,
    /// `AirportSpec::ttd_airport_type`.
    pub(crate) ttd_airport_type: extern "C" fn(*const AirportSpec) -> TTDPAirportType,
    /// The vehicle table.
    pub(crate) vehicles: *const crate::vehicle::VehicleServices,
}
/// `AirportTileSpec`: the native airport tile specification, read through this module's
/// readers.
#[repr(C)]
pub struct AirportTileSpec {
    _private: [u8; 0],
}
static REGISTRY: GameState<*const Services> = GameState::new(ptr::null());
#[cfg(test)]
impl Services {
    /// A table whose only reachable entry is `st->index`.
    pub(crate) const fn with_station_id(
        station_id: extern "C" fn(*const BaseStation) -> u16,
    ) -> Self {
        use crate::test_tables::{unreachable1, unreachable2, unreachable3};
        Self {
            airport_psa: unreachable1,
            animation_special_flags: unreachable1,
            animation_triggers: unreachable1,
            base_spec: unreachable1,
            by_tile: unreachable1,
            catchment: unreachable1,
            depot_count: unreachable1,
            depot_offset: unreachable2,
            dummy_fta: ptr::null(),
            dummy_spec: ptr::null(),
            existing_town: unreachable1,
            fta: unreachable1,
            fta_heading: unreachable2,
            fta_position: unreachable2,
            get_station: unreachable1,
            hangar_tile: unreachable3,
            has_hangar: unreachable2,
            layout: unreachable1,
            make_town: unreachable3,
            max_year: unreachable1,
            min_year: unreachable1,
            rotated_offset: unreachable3,
            set_airport_psa: unreachable2,
            shared: ptr::null(),
            station_id,
            storage: ptr::null(),
            tile_spec: unreachable1,
            ttd_airport_type: unreachable1,
            vehicles: ptr::null(),
        }
    }
}
/// Install the airport table, returning the previous one.
///
/// # Safety
/// `services` is null or a table that lives until it is exchanged again.
#[allow(unsafe_code, reason = "installs the caller's process-lifetime table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_exchange(
    services: *const Services,
) -> *const Services {
    exchange(services)
}
/// Install `services`, returning the previous table; [`openttd_rust_airport_exchange`]'s
/// body. The previous table is never dereferenced, and `runtime` reads the installed one under
/// the module's contract.
pub(crate) fn exchange(services: *const Services) -> *const Services {
    REGISTRY.exchange(services)
}
/// The airport table.
#[allow(
    unsafe_code,
    reason = "the installed table, under the module's contract"
)]
pub(crate) fn runtime() -> &'static Services {
    // SAFETY: The module's contract: the table is installed before any entry.
    unsafe { REGISTRY.table() }
}
impl Services {
    /// `AirportTileSpec::animation.triggers`.
    fn animation_triggers(&self, ats: *const AirportTileSpec) -> AirportAnimationTriggers {
        AirportAnimationTriggers::from_base((self.animation_triggers)(ats))
    }
    /// `st->index`.
    pub(crate) fn station_index(&self, st: *const BaseStation) -> StationID {
        StationID::from_base((self.station_id)(st))
    }
    /// The shared table.
    #[allow(unsafe_code, reason = "the process-lifetime shared table")]
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: C++ points it at the process-lifetime shared table.
        unsafe { &*self.shared }
    }
    /// `st->airport.psa`.
    ///
    /// # Safety
    /// `st` is a live station, whose storage stays live while the handle is used.
    #[allow(unsafe_code, reason = "the caller's live station storage")]
    unsafe fn airport_psa(&self, st: *const BaseStation) -> Option<PersistentStorageRef> {
        // SAFETY: The caller's contract.
        unsafe { PersistentStorageRef::of((self.airport_psa)(st)) }
    }
    /// The station command table.
    #[allow(unsafe_code, reason = "the process-lifetime station command table")]
    pub(crate) fn commands(&self) -> &crate::station_cmd::CommandServicesTable {
        // SAFETY: The shared table returns the process-lifetime command table.
        unsafe { &*(self.shared().station_commands)() }
    }
    /// The aircraft leaves, which the station command table names.
    #[allow(unsafe_code, reason = "the process-lifetime aircraft leaves")]
    pub(crate) fn aircraft(&self) -> &crate::aircraft::Leaves {
        // SAFETY: The command table points at the process-lifetime aircraft leaves.
        unsafe { &*self.commands().aircraft }
    }
    /// The engine capabilities, which the vehicle table's resolver table names.
    #[allow(unsafe_code, reason = "the process-lifetime vehicle table")]
    pub(crate) fn capabilities(&self) -> &'static crate::engine_capabilities::Services {
        // SAFETY: C++ points it at the process-lifetime vehicle table.
        unsafe { &*self.vehicles }.newgrf().capabilities
    }
    /// `st->index`, through the station records' binding.
    #[allow(unsafe_code, reason = "the process-lifetime station table")]
    fn index(&self, st: *const Station) -> StationID {
        // SAFETY: The command table points at the process-lifetime station table.
        let stations = unsafe { &*self.commands().station };
        StationID::from_base((stations.graphs.station_id)(st.cast()))
    }
}

/// `AirportSpec::Get`: retrieve airport spec for the given airport. If an override is
/// available it is returned.
/// @param type index of airport
/// @return A pointer to the corresponding `AirportSpec`
#[allow(unsafe_code, reason = "the live registered override manager")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "uint8_t subst_id = _airport_mngr.GetSubstituteID(type) keeps the original's implicit conversion"
)]
pub(crate) fn airport_spec_get(r#type: u8, s: &Services) -> *const AirportSpec {
    crate::services_assert::assert_with(|| r#type < AirportTypes::NUM_AIRPORTS.to_underlying());
    let substitute = s.shared().specs().airport().substitute();
    let mut r#as = (s.base_spec)(u16::from(r#type));
    if r#type >= AirportTypes::NEW_AIRPORT_OFFSET.to_underlying() && !(substitute.enabled)(r#as) {
        let airport_mngr = crate::override_manager::airport_mngr();
        // SAFETY: `_airport_mngr` is the live registered manager.
        if unsafe { (*airport_mngr).get_grfid(u16::from(r#type)) } == 0 {
            return r#as;
        }
        // SAFETY: As above.
        let subst_id = unsafe { (*airport_mngr).get_substitute_id(u16::from(r#type)) } as u8;
        if subst_id == AirportTypes::AT_INVALID.to_underlying() {
            return r#as;
        }
        r#as = (s.base_spec)(u16::from(subst_id));
    }
    let override_id = (substitute.override_id)(r#as);
    if override_id != u16::from(AirportTypes::AT_INVALID.to_underlying()) {
        return (s.base_spec)(override_id);
    }
    r#as
}

/// `AirportSpec::IsAvailable`: check whether this airport is available to build.
#[allow(unsafe_code, reason = "the process-lifetime game settings")]
pub(crate) fn airport_spec_is_available(spec: *const AirportSpec, s: &Services) -> bool {
    if !(s.shared().specs().airport().substitute().enabled)(spec) {
        return false;
    }
    if crate::timer_game_common::calendar_year() < CalendarYear::from_base((s.min_year)(spec)) {
        return false;
    }
    // SAFETY: The settings table names the live game settings.
    if unsafe { s.shared().settings().never_expire_airports.read() } {
        return true;
    }
    crate::timer_game_common::calendar_year() <= CalendarYear::from_base((s.max_year)(spec))
}

/// `AirportSpec::IsWithinMapBounds`: check if the airport would be within the map bounds at
/// the given tile.
/// @param table Selected layout table. This affects airport rotation, and therefore dimensions.
/// @param tile Top corner of the airport.
/// @return true iff the airport would be within the map bounds at the given tile.
pub(crate) fn airport_spec_is_within_map_bounds(
    spec: *const AirportSpec,
    table: u8,
    tile: TileIndex,
    s: &Services,
) -> bool {
    let c = s.commands();
    if usize::from(table) >= (c.airport_layout_count)(spec) {
        return false;
    }

    let size = (c.airport_size)(spec);
    let mut w = size.w;
    let mut h = size.h;
    let rotation = (c.airport_layout)(spec, table).rotation;
    if crate::direction_type::Direction::from_underlying(rotation)
        == crate::direction_type::Direction::DIR_E
        || crate::direction_type::Direction::from_underlying(rotation)
            == crate::direction_type::Direction::DIR_W
    {
        std::mem::swap(&mut w, &mut h);
    }

    let world = World::new(s.shared());
    world.dimensions.tile_x(tile) + u32::from(w) < world.dimensions.size_x()
        && world.dimensions.tile_y(tile) + u32::from(h) < world.size_y()
}

/// `AirportSpec::Get`, for the C++ facade.
///
/// # Safety
/// `s` is the installed airport table.
#[allow(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_spec(
    r#type: u8,
    s: *const Services,
) -> *const AirportSpec {
    // SAFETY: The caller's contract.
    airport_spec_get(r#type, unsafe { &*s })
}
/// `AirportSpec::IsAvailable`, for the C++ facade.
///
/// # Safety
/// `s` is the installed airport table.
#[allow(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_available_abi(
    spec: *const AirportSpec,
    s: *const Services,
) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(airport_spec_is_available(spec, unsafe { &*s }))
}
/// `AirportSpec::IsWithinMapBounds`, for the C++ facade.
///
/// # Safety
/// `s` is the installed airport table.
#[allow(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_in_bounds_abi(
    spec: *const AirportSpec,
    table: u8,
    tile: u32,
    s: *const Services,
) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(airport_spec_is_within_map_bounds(
        spec,
        table,
        TileIndex::from_base(tile),
        unsafe { &*s },
    ))
}
/// `Airport::GetSpec`, for the C++ facade.
///
/// # Safety
/// `s` is the installed airport table.
#[allow(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_get_spec(
    tile: u32,
    kind: u8,
    s: *const Services,
) -> *const AirportSpec {
    // SAFETY: The caller's contract.
    crate::station_base::airport_get_spec(TileIndex::from_base(tile), || kind, unsafe { &*s })
}

/// `AirportTileSpec::Get`: retrieve airport tile spec for the given airport tile
/// @param gfx index of airport tile
/// @return A pointer to the corresponding `AirportTileSpec`
pub(crate) fn airport_tile_spec_get(gfx: StationGfx, s: &Services) -> *const AirportTileSpec {
    /* should be assert(gfx < lengthof(tiles)), but that gives compiler warnings
     * since it's always true if the following holds: */
    const _: () = assert!(u8::MAX as u16 + 1 == NUM_AIRPORTTILES);
    (s.tile_spec)(gfx.base())
}

/// `AirportTileSpec::GetByTile`: retrieve airport tile spec for the given airport tile.
/// @param tile The airport tile.
/// @return A pointer to the corresponding `AirportTileSpec`.
pub(crate) fn airport_tile_spec_get_by_tile(
    tile: TileIndex,
    s: &Services,
) -> *const AirportTileSpec {
    airport_tile_spec_get(crate::station_map::get_airport_gfx(tile, s.shared(), s), s)
}

/// `GetTranslatedAirportTileID`: do airporttile gfx ID translation for `NewGRFs`.
/// @param gfx the type to get the override for.
/// @return the gfx to actually work with.
pub(crate) fn get_translated_airport_tile_id(gfx: StationGfx, s: &Services) -> StationGfx {
    let it = airport_tile_spec_get(gfx, s);
    translated_airport_tile_id(gfx, it, s)
}
/// `GetTranslatedAirportTileID` after its `AirportTileSpec::Get(gfx)`, which found `it`:
/// the spec's `override_id`, or `gfx` where it has none.
#[allow(
    clippy::cast_possible_truncation,
    reason = "returning the uint16_t override_id as StationGfx keeps the original's implicit conversion"
)]
#[inline]
fn translated_airport_tile_id(
    gfx: StationGfx,
    it: *const AirportTileSpec,
    s: &Services,
) -> StationGfx {
    let override_id = (s.shared().specs().airport_tile().substitute().override_id)(it);
    if override_id == INVALID_AIRPORTTILE {
        gfx
    } else {
        StationGfx::from_base(override_id as u8)
    }
}
/// `AirportTileSpec::Get(GetTranslatedAirportTileID(gfx))`, the spec
/// `AirportTileSpec::GetByTile` returns for an airport tile's untranslated gfx.
/// `Get` is `&AirportTileSpec::tiles[gfx]`, address arithmetic on a static table
/// whose address no code changes, so where the translated gfx is `gfx` the second
/// lookup returns the spec the translation's lookup found, and shares it. Between
/// the two lies only the `override_id` leaf, which reads `grf_prop.override_id`
/// and writes nothing: no write, other call or random draw.
#[inline]
fn airport_tile_spec_get_translated(gfx: StationGfx, s: &Services) -> *const AirportTileSpec {
    let it = airport_tile_spec_get(gfx, s);
    let translated = translated_airport_tile_id(gfx, it, s);
    if translated == gfx {
        it
    } else {
        airport_tile_spec_get(translated, s)
    }
}
/// `GetTranslatedAirportTileID`, for the C++ facade.
///
/// # Safety
/// `s` is the installed airport table.
#[allow(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_translate_tile(gfx: u8, s: *const Services) -> u8 {
    // SAFETY: The caller's contract.
    get_translated_airport_tile_id(StationGfx::from_base(gfx), unsafe { &*s }).base()
}

crate::abi::shared_records! {
    fn abi_record;
    /// `AirportScopeResolver`: resolver for the airport scope. The C++ `AirportScopeResolver`
    /// embeds it.
    #[derive(Clone, Copy)]
    "OpenTTDAirportScopeResolver" ["airport_resolver"] => pub struct AirportScopeResolver {
        /// %Station of the airport for which the callback is run, or \c nullptr for build gui.
        pub st: *mut Station => "Station *",
        /// `AirportSpec` for which the callback is run.
        pub spec: *const AirportSpec => "const AirportSpec *",
        /// Layout of the airport to build.
        pub layout: u8,
        /// %Tile for the callback, only valid for airporttile callbacks.
        pub tile: TileIndex => "uint32_t",
    }
    /// `AirportTileScopeResolver`: scope resolver for handling the tiles of an airport. The C++
    /// `AirportTileScopeResolver` embeds it.
    #[derive(Clone, Copy)]
    "OpenTTDAirportTileScopeResolver" ["airport_resolver"] => pub struct AirportTileScopeResolver {
        /// %Station of the airport for which the callback is run, or \c nullptr for build gui.
        pub st: *mut Station => "Station *",
        /// Type of airport for which the callback is run.
        pub airport_id: u8,
        /// %Tile for the callback, only valid for airporttile callbacks.
        pub tile: TileIndex => "uint32_t",
        /// Specification of the airport tiles.
        pub ats: *const AirportTileSpec => "const AirportTileSpec *",
    }
}

impl AirportScopeResolver {
    /// `AirportScopeResolver::AirportScopeResolver`: constructor of the scope resolver for an
    /// airport. `tile` is the %Tile for the callback, only valid for airporttile callbacks; `st`
    /// the %Station of the airport for which the callback is run, or null for build gui; `spec`
    /// the `AirportSpec` for which the callback is run; `layout` the layout of the airport to
    /// build.
    pub(crate) const fn new(
        tile: TileIndex,
        st: *mut Station,
        spec: *const AirportSpec,
        layout: u8,
    ) -> Self {
        Self {
            st,
            spec,
            layout,
            tile,
        }
    }

    /// `AirportScopeResolver::GetVariable`: the variable `variable` with `parameter` of the
    /// scope `scope` of the object `ro`; `available` is set to false where the variable does
    /// not exist.
    ///
    /// # Safety
    /// `scope` and `ro` are the evaluating object's live records and `available` is writable.
    #[allow(unsafe_code, reason = "the module's contract")]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "GetNewGRFVariable(this->ro, variable, parameter, ...) keeps the original's implicit uint32_t to uint8_t conversion"
    )]
    #[allow(
        clippy::cast_sign_loss,
        reason = "returning the int32_t PSA value as uint32_t keeps the original's implicit conversion"
    )]
    pub(crate) unsafe fn get_variable(
        s: &Services,
        scope: *const Self,
        ro: *const ResolverObject,
        variable: u8,
        parameter: u32,
        available: *mut bool,
    ) -> u32 {
        let shared = s.shared();
        // SAFETY: The caller's contract.
        let (st, spec, layout) = unsafe { ((*scope).st, (*scope).spec, (*scope).layout) };
        match variable {
            0x40 => return u32::from(layout),

            0x7A => {
                // SAFETY: The caller's contract: a resolver's file is live while it resolves,
                // and the original dereferences it unchecked.
                let grffile = unsafe { GRFFileRef::of(shared, (*ro).grffile) };
                return (shared.specs().airport().badges)(spec)
                    .get_badge_variable_result(shared, grffile, parameter);
            }
            _ => {}
        }

        if st.is_null() {
            // SAFETY: The caller's contract.
            unsafe { available.write(false) };
            return u32::MAX;
        }

        match variable {
            /* Get a variable from the persistent storage */
            // SAFETY: The module's contract: the station is live.
            0x7C => {
                return match unsafe { s.airport_psa(st.cast()) } {
                    Some(psa) => psa.get_value(parameter) as u32,
                    None => 0,
                };
            }

            0xF0 => return u32::from(s.commands().facilities(st.cast()).base()),
            0xFA => {
                let station = crate::newgrf_station::services();
                return crate::newgrf_station::clamp_build_date(CalendarDate::from_base((station
                    .build_date)(
                    st.cast(),
                )));
            }
            _ => {}
        }

        // SAFETY: The caller's contract; the station is live.
        unsafe {
            crate::newgrf_station::base_station_get_newgrf_variable(
                st.cast(),
                ro,
                variable,
                parameter as u8,
                available,
            )
        }
    }

    /// `AirportScopeResolver::GetRandomBits`.
    ///
    /// # Safety
    /// `scope` is a live record.
    #[allow(unsafe_code, reason = "the module's contract")]
    pub(crate) unsafe fn get_random_bits(scope: *const Self) -> u32 {
        // SAFETY: The caller's contract.
        let st = unsafe { (*scope).st };
        if st.is_null() {
            0
        } else {
            u32::from((crate::newgrf_station::services().random_bits)(st.cast()))
        }
    }

    /// `AirportScopeResolver::StorePSA`: store a value into the object's persistent storage.
    /// @param pos Position in the persistent storage to use.
    /// @param value Value to store.
    ///
    /// # Safety
    /// `scope` and `ro` are the evaluating object's live records.
    #[allow(unsafe_code, reason = "the module's contract")]
    pub(crate) unsafe fn store_psa(
        s: &Services,
        scope: *const Self,
        ro: *const ResolverObject,
        pos: u32,
        value: i32,
    ) {
        // SAFETY: The caller's contract.
        let st = unsafe { (*scope).st }.cast::<BaseStation>();
        if st.is_null() {
            return;
        }

        // SAFETY: The module's contract: the station is live.
        let psa = if let Some(psa) = unsafe { s.airport_psa(st) } {
            psa
        } else {
            /* There is no need to create a storage if the value is zero. */
            if value == 0 {
                return;
            }

            /* Create storage on first modification. */
            // SAFETY: The caller's contract: a non-null file is the resolver's live file.
            let grfid =
                unsafe { GRFFileRef::new(s.shared(), (*ro).grffile) }.map_or(0, GRFFileRef::grfid);
            // SAFETY: C++ points it at the process-lifetime storage table.
            let storage = unsafe { &*s.storage };
            crate::services_assert::assert_with(|| {
                PersistentStorageRef::can_allocate_item(storage)
            });
            let psa = PersistentStorageRef::new(
                storage,
                grfid,
                crate::newgrf::GrfSpecFeature::GSF_AIRPORTS,
                TileIndex::from_base((s.commands().airport_tile)(st)),
            );
            (s.set_airport_psa)(st, psa.shell());
            psa
        };
        psa.store_value(pos, value);
    }
}

/// `AirportScopeResolver::AirportScopeResolver`, for the C++ scope's constructor.
///
/// # Safety
/// `scope` is the C++ scope's writable record.
#[allow(unsafe_code, reason = "writes the C++ scope's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_scope_new(
    scope: *mut AirportScopeResolver,
    tile: u32,
    st: *mut Station,
    spec: *const AirportSpec,
    layout: u8,
) {
    // SAFETY: The caller's contract.
    unsafe {
        scope.write(AirportScopeResolver::new(
            TileIndex::from_base(tile),
            st,
            spec,
            layout,
        ));
    }
}

/// `AirportScopeResolver::GetVariable`, for the C++ scope.
///
/// # Safety
/// As [`AirportScopeResolver::get_variable`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_variable(
    scope: *const AirportScopeResolver,
    ro: *const ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    // SAFETY: The caller's contract.
    unsafe {
        AirportScopeResolver::get_variable(runtime(), scope, ro, variable, parameter, available)
    }
}

/// `AirportScopeResolver::GetRandomBits`, for the C++ scope.
///
/// # Safety
/// As [`AirportScopeResolver::get_random_bits`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_random_bits(
    scope: *const AirportScopeResolver,
) -> u32 {
    // SAFETY: The caller's contract.
    unsafe { AirportScopeResolver::get_random_bits(scope) }
}

/// `AirportScopeResolver::StorePSA`, for the C++ scope.
///
/// # Safety
/// As [`AirportScopeResolver::store_psa`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage_airport(
    scope: *const AirportScopeResolver,
    ro: *const ResolverObject,
    pos: u32,
    value: i32,
) {
    // SAFETY: The caller's contract.
    unsafe { AirportScopeResolver::store_psa(runtime(), scope, ro, pos, value) }
}

/// `AirportResolverObject::AirportResolverObject`'s body, after the base and the airport scope
/// are built: the root sprite group of the record `ro`, for the spec and station of
/// `airport_scope`.
///
/// # Safety
/// `ro` and `airport_scope` are the object's live records.
#[allow(unsafe_code, reason = "the module's contract")]
unsafe fn airport_resolver_object_body(
    s: &Services,
    ro: *mut ResolverObject,
    airport_scope: *const AirportScopeResolver,
) {
    // SAFETY: The caller's contract.
    let (spec, st) = unsafe { ((*airport_scope).spec, (*airport_scope).st) };
    let group = (s.shared().specs().airport().standard().get_sprite_group)(spec, !st.is_null());
    // SAFETY: The caller's contract; a field-sized store to the record.
    unsafe { (*ro).root_spritegroup = group.cast() };
}

/// `AirportResolverObject::AirportResolverObject`'s body, for the C++ object's constructor.
///
/// # Safety
/// As [`airport_resolver_object_body`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_resolver_object(
    ro: *mut ResolverObject,
    airport_scope: *const AirportScopeResolver,
) {
    // SAFETY: The caller's contract.
    unsafe { airport_resolver_object_body(runtime(), ro, airport_scope) };
}

/// `AirportResolverObject::GetTown`: get the town scope associated with a station, if it
/// exists. On the first call, the town scope is created (if possible), in the C++ object's
/// `holder`.
/// @return Town scope, if available.
///
/// # Safety
/// `airport_scope` is the object's live scope, whose station is null or live.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn get_town(
    s: &Services,
    airport_scope: *const AirportScopeResolver,
    mut holder: NativeTownHolder,
) -> Option<*mut c_void> {
    if let Some(town) = holder.existing() {
        return Some(town);
    }
    // SAFETY: The caller's contract.
    let (st, tile) = unsafe { ((*airport_scope).st, (*airport_scope).tile) };
    let mut t: *mut TownHandle = ptr::null_mut();
    if !st.is_null() {
        t = (s.commands().station_town)(st.cast()).cast_mut();
    } else if tile != TileIndex::INVALID {
        t = crate::town::spatial::closest_town_from_tile(s.shared(), tile, u32::MAX).cast_mut();
    }
    if t.is_null() {
        return None;
    }
    Some(holder.emplace(t, st.is_null()))
}

/// The holder of the C++ `AirportResolverObject` `ro`'s town scope.
pub(crate) fn native_town_holder(s: &Services, ro: *mut c_void) -> NativeTownHolder {
    NativeTownHolder::new(ro, s.existing_town, s.make_town)
}

/// `AirportResolverObject::GetTown`, for the C++ object.
///
/// # Safety
/// Live C++ airport resolver `ro` whose scope's record is `airport_scope`.
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_town(
    airport_scope: *const AirportScopeResolver,
    ro: *mut c_void,
) -> *mut c_void {
    let s = runtime();
    // SAFETY: The caller's contract.
    unsafe { get_town(s, airport_scope, native_town_holder(s, ro)) }.unwrap_or(ptr::null_mut())
}

/// `AirportResolverObject::GetScope`'s choice: `airport_scope` for `VSG_SCOPE_SELF`,
/// `GetTown`'s scope for `VSG_SCOPE_PARENT` where there is a town, else
/// `ResolverObject::GetScope`'s `default_scope`.
pub(crate) fn airport_get_scope<T>(
    scope: VarSpriteGroupScope,
    airport_scope: T,
    get_town: impl FnOnce() -> Option<T>,
    default_scope: T,
) -> T {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF => airport_scope,
        VarSpriteGroupScope::VSG_SCOPE_PARENT => get_town().unwrap_or(default_scope),
        _ => default_scope,
    }
}

/// `AirportResolverObject::GetScope`, for the C++ object's override.
///
/// # Safety
/// Live C++ airport resolver `ro`, whose scope is `own` with the record `airport_scope`.
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_scope(
    airport_scope: *const AirportScopeResolver,
    ro: *mut c_void,
    own: *mut c_void,
    default_scope: *mut c_void,
    scope: u8,
) -> *mut c_void {
    let s = runtime();
    airport_get_scope(
        VarSpriteGroupScope::from_underlying(scope),
        own,
        // SAFETY: The caller's contract.
        || unsafe { get_town(s, airport_scope, native_town_holder(s, ro)) },
        default_scope,
    )
}

/// `AirportResolverObject::GetDebugID`: the local ID of the spec of `airport_scope`.
///
/// # Safety
/// `airport_scope` is a live scope.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn airport_get_debug_id(airport_scope: *const AirportScopeResolver) -> u32 {
    // SAFETY: The caller's contract.
    let spec = unsafe { (*airport_scope).spec };
    u32::from((runtime().shared().specs().airport().local_id)(spec))
}

/// `GetNearbyAirportTileInformation`: based on newhouses/newindustries equivalent, but adapted
/// for airports.
/// @param parameter from callback. It's in fact a pair of coordinates
/// @param tile `TileIndex` from which the callback was initiated
/// @param index of the industry been queried for
/// @param `grf_version8` True, if we are dealing with a new `NewGRF` which uses GRF version >= 8.
/// @return a construction of bits obeying the newgrf format
fn get_nearby_airport_tile_information(
    world: &World<'_>,
    parameter: u8,
    mut tile: TileIndex,
    index: StationID,
    grf_version8: bool,
) -> u32 {
    if parameter != 0 {
        tile = get_nearby_tile(world, parameter, tile, true, Axis::INVALID_AXIS); // only perform if it is required
    }
    let is_same_airport = world.is_tile_type(tile, TileType::MP_STATION)
        && world.is_airport(tile)
        && world.get_station_index(tile) == index;

    (world.shared.nearby_tile_information)(tile.base(), grf_version8)
        | u32::from(is_same_airport) << 8
}

/// `GetAirportTileIDAtOffset`: make an analysis of a tile and check whether it belongs to the
/// same airport, and/or the same grf file
/// @param tile `TileIndex` of the tile to query
/// @param st Station to which to compare the tile to
/// @param `cur_grfid` GRFID of the current callback
/// @return value encoded as per NFO specs
#[allow(
    clippy::cast_possible_truncation,
    reason = "AirportTileSpec::Get(ats->grf_prop.override_id) keeps the original's implicit uint16_t to StationGfx conversion"
)]
fn get_airport_tile_id_at_offset(
    s: &Services,
    world: &World<'_>,
    tile: TileIndex,
    st: *const Station,
    cur_grfid: u32,
) -> u32 {
    let shared = s.shared();
    // The proof's window holds only the index comparison and the gfx load.
    let Some(airport_tile) = crate::station_base::airport_tile_of(world, s.index(st), tile) else {
        return 0xFFFF;
    };

    let gfx = get_translated_airport_tile_id(airport_tile.station_gfx(), s);
    let ats = airport_tile_spec_get(gfx, s);
    let specs = shared.specs().airport_tile();

    if gfx.base() < NEW_AIRPORTTILE_OFFSET {
        // Does it belongs to an old type?
        /* It is an old tile.  We have to see if it's been overridden */
        let override_id = (specs.substitute().override_id)(ats);
        if override_id == INVALID_AIRPORTTILE {
            // has it been overridden?
            return 0xFF << 8 | u32::from(gfx.base()); // no. Tag FF + the gfx id of that tile
        }
        /* Overridden */
        let tile_ovr = airport_tile_spec_get(StationGfx::from_base(override_id as u8), s);

        return if (specs.grfid)(tile_ovr) == cur_grfid {
            u32::from((specs.local_id)(tile_ovr)) // same grf file
        } else {
            0xFFFE // not the same grf file
        };
    }
    /* Not an 'old type' tile */
    if (specs.standard().has_sprite_groups)(ats) {
        return if (specs.grfid)(ats) == cur_grfid {
            // same airport, same grf ?
            u32::from((specs.local_id)(ats))
        } else {
            0xFFFE // Defined in another grf file
        };
    }
    /* The tile has no spritegroup */
    0xFF << 8 | u32::from((specs.substitute().subst_id)(ats)) // so just give it the substitute
}

impl AirportTileScopeResolver {
    /// `AirportTileScopeResolver::AirportTileScopeResolver`: constructor of the scope resolver
    /// specific for airport tiles. `ats` is the specification of the airport tiles, `tile` the
    /// %Tile for the callback, only valid for airporttile callbacks, and `st` the %Station of
    /// the airport for which the callback is run.
    pub(crate) fn new(
        ats: *const AirportTileSpec,
        tile: TileIndex,
        st: *mut Station,
        s: &Services,
    ) -> Self {
        crate::services_assert::assert_with(|| !st.is_null());
        Self {
            st,
            airport_id: (s.commands().airport_type)(st.cast()),
            tile,
            ats,
        }
    }

    /// `AirportTileScopeResolver::GetVariable`: the variable `variable` with `parameter` of
    /// the scope `scope` of the object `ro`; `available` is set to false where the variable
    /// does not exist.
    ///
    /// # Safety
    /// `scope` and `ro` are the evaluating object's live records and `available` is writable.
    #[allow(unsafe_code, reason = "the module's contract")]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "GetNearbyTile(parameter, ...) and GetNearbyAirportTileInformation(parameter, ...) keep the original's implicit uint32_t to uint8_t conversion"
    )]
    pub(crate) unsafe fn get_variable(
        s: &Services,
        scope: *const Self,
        ro: *const ResolverObject,
        variable: u8,
        parameter: u32,
        available: *mut bool,
    ) -> u32 {
        // SAFETY: The caller's contract.
        let st = unsafe { (*scope).st };
        crate::services_assert::assert_with(|| !st.is_null());

        let shared = s.shared();
        // The map descriptor, loaded by the variables that read the map.
        let world = || World::new(shared);
        // SAFETY: The caller's contract; the record's fields are read at each use below.
        let this_tile = unsafe { (*scope).tile };
        // SAFETY: The caller's contract: a resolver's file is live while it resolves, and the
        // original dereferences it unchecked.
        let grffile = || unsafe { GRFFileRef::of(shared, (*ro).grffile) };
        match variable {
            /* Terrain type */
            0x41 => (shared.terrain_type)(this_tile.base()),

            /* Current town zone of the tile in the nearest town */
            0x42 => {
                let town =
                    crate::town::spatial::closest_town_from_tile(shared, this_tile, u32::MAX);
                // SAFETY: The town's live owner.
                u32::from(
                    unsafe {
                        crate::town::get_town_radius_group(
                            (shared.town_owner)(town),
                            this_tile,
                            shared.map(),
                        )
                    }
                    .to_underlying(),
                )
            }

            /* Position relative to most northern airport tile. */
            0x43 => crate::industry::resolver::get_relative_position(
                this_tile,
                TileIndex::from_base((s.commands().airport_tile)(st.cast())),
                shared.map(),
            ),

            /* Animation frame of tile */
            0x44 => u32::from(world().get_animation_frame(this_tile)),

            /* Land info of nearby tiles */
            0x60 => get_nearby_airport_tile_information(
                &world(),
                parameter as u8,
                this_tile,
                s.index(st),
                grffile().grf_version() >= 8,
            ),

            /* Animation stage of nearby tiles */
            0x61 => {
                let world = world();
                let tile =
                    get_nearby_tile(&world, parameter as u8, this_tile, true, Axis::INVALID_AXIS);
                if crate::station_base::tile_belongs_to_airport(&world, s.index(st), tile) {
                    return u32::from(world.get_animation_frame(tile));
                }
                u32::MAX
            }

            /* Get airport tile ID at offset */
            0x62 => {
                let world = world();
                get_airport_tile_id_at_offset(
                    s,
                    &world,
                    get_nearby_tile(&world, parameter as u8, this_tile, true, Axis::INVALID_AXIS),
                    st,
                    grffile().grfid(),
                )
            }

            0x7A => {
                // SAFETY: The caller's contract.
                let ats = unsafe { (*scope).ats };
                (shared.specs().airport_tile().badges)(ats).get_badge_variable_result(
                    shared,
                    grffile(),
                    parameter,
                )
            }

            _ => {
                debug!(grf, 1, "Unhandled airport tile variable 0x{:X}", variable);

                // SAFETY: The caller's contract.
                unsafe { available.write(false) };
                u32::MAX
            }
        }
    }

    /// `AirportTileScopeResolver::GetRandomBits`.
    ///
    /// # Safety
    /// `scope` is a live record.
    #[allow(unsafe_code, reason = "the module's contract")]
    pub(crate) unsafe fn get_random_bits(scope: *const Self) -> u32 {
        let station = crate::newgrf_station::services();
        // SAFETY: The caller's contract.
        let (st, tile) = unsafe { ((*scope).st, (*scope).tile) };
        (if st.is_null() {
            0
        } else {
            u32::from((station.random_bits)(st.cast()))
        }) | if tile == TileIndex::INVALID {
            0
        } else {
            u32::from((station.get_station_tile_random_bits)(tile.base())) << 16
        }
    }
}

/// `AirportTileScopeResolver::AirportTileScopeResolver`, for the C++ scope's constructor.
///
/// # Safety
/// `scope` is the C++ scope's writable record.
#[allow(unsafe_code, reason = "writes the C++ scope's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_tile_scope_new(
    scope: *mut AirportTileScopeResolver,
    ats: *const AirportTileSpec,
    tile: u32,
    st: *mut Station,
) {
    let record = AirportTileScopeResolver::new(ats, TileIndex::from_base(tile), st, runtime());
    // SAFETY: The caller's contract.
    unsafe { scope.write(record) };
}

/// `AirportTileScopeResolver::GetVariable`, for the C++ scope.
///
/// # Safety
/// As [`AirportTileScopeResolver::get_variable`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_tile_variable(
    scope: *const AirportTileScopeResolver,
    ro: *const ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    // SAFETY: The caller's contract.
    unsafe {
        AirportTileScopeResolver::get_variable(runtime(), scope, ro, variable, parameter, available)
    }
}

/// `AirportTileScopeResolver::GetRandomBits`, for the C++ scope.
///
/// # Safety
/// As [`AirportTileScopeResolver::get_random_bits`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_tile_random_bits(
    scope: *const AirportTileScopeResolver,
) -> u32 {
    // SAFETY: The caller's contract.
    unsafe { AirportTileScopeResolver::get_random_bits(scope) }
}

/// The airport scope of an `AirportTileResolverObject`:
/// `airport_scope(*this, tile, st, st != nullptr ? AirportSpec::Get(st->airport.type) : nullptr,
/// st != nullptr ? st->airport.layout : 0)`.
fn airport_scope_of_tile(tile: TileIndex, st: *mut Station, s: &Services) -> AirportScopeResolver {
    let spec = if st.is_null() {
        ptr::null()
    } else {
        airport_spec_get((s.commands().airport_type)(st.cast()), s)
    };
    let layout = if st.is_null() {
        0
    } else {
        (s.layout)(st.cast())
    };
    AirportScopeResolver::new(tile, st, spec, layout)
}

/// `AirportTileResolverObject::AirportTileResolverObject`'s body, after the base and both
/// scopes are built: the root sprite group of the record `ro`, for the spec and station of
/// `tiles_scope`.
///
/// # Safety
/// `ro` and `tiles_scope` are the object's live records.
#[allow(unsafe_code, reason = "the module's contract")]
unsafe fn airport_tile_resolver_object_body(
    s: &Services,
    ro: *mut ResolverObject,
    tiles_scope: *const AirportTileScopeResolver,
) {
    // SAFETY: The caller's contract.
    let (ats, st) = unsafe { ((*tiles_scope).ats, (*tiles_scope).st) };
    let group = (s
        .shared()
        .specs()
        .airport_tile()
        .standard()
        .get_sprite_group)(ats, !st.is_null());
    // SAFETY: The caller's contract; a field-sized store to the record.
    unsafe { (*ro).root_spritegroup = group.cast() };
}

/// `AirportTileResolverObject::AirportTileResolverObject`, for the C++ object's constructor,
/// whose member initialiser built the base, the tile scope and a placeholder airport scope:
/// write the airport scope and run the body.
///
/// # Safety
/// `ro`, `tiles_scope` and `airport_scope` are the C++ object's live records.
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_tile_resolver_object(
    ro: *mut ResolverObject,
    tiles_scope: *const AirportTileScopeResolver,
    airport_scope: *mut AirportScopeResolver,
) {
    let s = runtime();
    // SAFETY: The caller's contract.
    unsafe {
        let (tile, st) = ((*tiles_scope).tile, (*tiles_scope).st);
        airport_scope.write(airport_scope_of_tile(tile, st, s));
        airport_tile_resolver_object_body(s, ro, tiles_scope);
    }
}

/// `AirportTileResolverObject`: resolver for tiles of an airport.
pub(crate) struct AirportTileResolverObject {
    /// The base resolver.
    base: ResolverObject,
    /// Scope resolver for the tiles.
    tiles_scope: AirportTileScopeResolver,
    /// Scope resolver for the airport owning the tile.
    airport_scope: AirportScopeResolver,
}

impl AirportTileResolverObject {
    /// `AirportTileResolverObject::AirportTileResolverObject`: constructor of the resolver for
    /// airport tiles. `ats` is the specification of the airport tiles, `tile` the %Tile for the
    /// callback, only valid for airporttile callbacks, `st` the %Station of the airport for
    /// which the callback is run, `callback` the callback ID, and `callback_param1` and
    /// `callback_param2` the first (var 10) and second (var 18) parameters of the callback. The
    /// caller writes the original's defaults, `CBID_NO_CALLBACK`, `0` and `0`.
    #[allow(unsafe_code, reason = "the object's own record")]
    pub(crate) fn new(
        ats: *const AirportTileSpec,
        tile: TileIndex,
        st: *mut Station,
        callback: CallbackID,
        callback_param1: u32,
        callback_param2: u32,
    ) -> Self {
        let s = runtime();
        let base = ResolverObject::new(
            (s.shared().specs().airport_tile().grffile)(ats),
            callback,
            callback_param1,
            callback_param2,
        );
        let tiles_scope = AirportTileScopeResolver::new(ats, tile, st, s);
        let airport_scope = airport_scope_of_tile(tile, st, s);
        let mut object = Self {
            base,
            tiles_scope,
            airport_scope,
        };
        // SAFETY: The object's own records; the caller's station is live.
        unsafe {
            airport_tile_resolver_object_body(
                s,
                &raw mut object.base,
                &raw const object.tiles_scope,
            );
        }
        object
    }
}

impl ResolverObjectMethods<'static> for AirportTileResolverObject {
    fn sprite_groups(&self) -> &'static crate::newgrf_spritegroup::Services {
        crate::newgrf_station::services().shared().sprite_groups()
    }
    /// The record, with the tile's and the airport's scopes bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        self.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::AIRPORT_TILE,
                ScopeData {
                    airport_tile: &raw const self.tiles_scope,
                },
            ),
            parent_scope: ScopeResolver::new(
                ScopeClass::AIRPORT,
                ScopeData {
                    airport: &raw const self.airport_scope,
                },
            ),
            ..ResolverScopes::of(ResolverClass::AIRPORT_TILE, ptr::null_mut())
        };
        &raw mut self.base
    }
    fn resolver_object(&self) -> &ResolverObject {
        &self.base
    }
}

/// `AirportTileResolverObject::GetScope`'s choice: `tiles_scope` for `VSG_SCOPE_SELF`,
/// `airport_scope` for `VSG_SCOPE_PARENT`, else `ResolverObject::GetScope`'s `default_scope`.
pub(crate) fn airport_tile_get_scope<T>(
    scope: VarSpriteGroupScope,
    tiles_scope: T,
    airport_scope: T,
    default_scope: T,
) -> T {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF => tiles_scope,
        VarSpriteGroupScope::VSG_SCOPE_PARENT => airport_scope,
        _ => default_scope,
    }
}

/// `AirportTileResolverObject::GetScope`, for the C++ object's override.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_tile_scope(
    tiles_scope: *mut c_void,
    airport_scope: *mut c_void,
    default_scope: *mut c_void,
    scope: u8,
) -> *mut c_void {
    airport_tile_get_scope(
        VarSpriteGroupScope::from_underlying(scope),
        tiles_scope,
        airport_scope,
        default_scope,
    )
}

/// `AirportTileResolverObject::GetDebugID`: the local ID of the spec of `tiles_scope`.
///
/// # Safety
/// `tiles_scope` is a live scope.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn airport_tile_get_debug_id(
    tiles_scope: *const AirportTileScopeResolver,
) -> u32 {
    // SAFETY: The caller's contract.
    let ats = unsafe { (*tiles_scope).ats };
    u32::from((runtime().shared().specs().airport_tile().local_id)(ats))
}

/// `GetAirportTileCallback`: perform the airport tile callback `callback` with `param1` and
/// `param2` for the spec `ats` of the tile `tile` of the station `st`; `regs100` receives the
/// additional result values from registers 100+.
pub(crate) fn get_airport_tile_callback(
    callback: CallbackID,
    param1: u32,
    param2: u32,
    ats: *const AirportTileSpec,
    st: *mut Station,
    tile: TileIndex,
    regs100: RegisterSpan,
) -> u16 {
    let mut object = AirportTileResolverObject::new(ats, tile, st, callback, param1, param2);
    object.resolve_callback(regs100)
}

/// `AnimateAirportTile`: animate the airport tile `tile`.
pub(crate) fn animate_airport_tile(tile: TileIndex) {
    let s = runtime();
    let ats = airport_tile_spec_get_by_tile(tile, s);
    if ats.is_null() {
        return;
    }

    AirportTileAnimationBase::animate_tile(
        ats,
        crate::station_map::station_get_by_tile(tile, s),
        tile,
        has_bit((s.animation_special_flags)(ats), 0),
        0,
    );
}

/// [`animate_airport_tile`], for the C++ facade.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animate_airport(tile: u32) {
    animate_airport_tile(TileIndex::from_base(tile));
}

/// `DoTriggerAirportTileAnimation`: change the animation frame of the airport tile `tile` of
/// `st` when its spec listens to `trigger`; whether it does.
fn do_trigger_airport_tile_animation(
    st: *mut Station,
    tile: TileIndex,
    trigger: AirportAnimationTrigger,
    random: u32,
    var18_extra: u32,
) -> bool {
    let s = runtime();
    let ats = airport_tile_spec_get_by_tile(tile, s);
    if !s.animation_triggers(ats).test(trigger) {
        return false;
    }

    AirportTileAnimationBase::change_animation_frame(
        CallbackID::CBID_AIRPTILE_ANIMATION_TRIGGER,
        ats,
        st,
        tile,
        random,
        u32::from(trigger.to_underlying()) | var18_extra,
        0,
    );
    true
}

/// `TriggerAirportTileAnimation`: trigger the animation of the airport tile `tile` of `st`.
pub(crate) fn trigger_airport_tile_animation(
    st: *mut Station,
    tile: TileIndex,
    trigger: AirportAnimationTrigger,
) -> bool {
    do_trigger_airport_tile_animation(st, tile, trigger, runtime().shared().random(), 0)
}

/// [`trigger_airport_tile_animation`], for the C++ facade.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_trigger_airport_tile_abi(
    st: *mut Station,
    tile: u32,
    trigger: u8,
) -> u8 {
    u8::from(trigger_airport_tile_animation(
        st,
        TileIndex::from_base(tile),
        AirportAnimationTrigger::from_underlying(trigger),
    ))
}

/// `TriggerAirportAnimation`: trigger the animation of every airport tile of `st` with
/// `cargo_type`; whether every tile's spec listened.
#[allow(unsafe_code, reason = "the spec's live file")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "var18_extra |= cargo_map[cargo_type] << 8 keeps the original's uint8_t narrowing"
)]
pub(crate) fn trigger_airport_animation(
    st: *mut Station,
    trigger: AirportAnimationTrigger,
    cargo_type: CargoType,
) -> bool {
    let s = runtime();
    let shared = s.shared();
    let airport = (s.commands().airport_area)(st);
    // SAFETY: The binding addresses the live station's airport area; one field-sized load.
    if unsafe { ptr::addr_of!((*airport).tile).read() } == TileIndex::INVALID {
        return false;
    }

    let mut ret = true;
    let mut random = shared.random();
    let world = World::new(shared);
    let index = s.index(st);
    // SAFETY: As above; the loop's range is read where the original's range-for reads it.
    let area = unsafe { airport.read() };
    for tile in area.tiles(shared.map()) {
        // `TileBelongsToAirport`, then `GetByTile`'s `GetAirportGfx` through the tile's
        // proof: the window holds only the index comparison and the gfx load.
        let Some(airport_tile) = crate::station_base::airport_tile_of(&world, index, tile) else {
            continue;
        };

        let ats = airport_tile_spec_get_translated(airport_tile.station_gfx(), s);
        if !(shared.specs().airport_tile().has_grf_file)(ats) {
            continue;
        }

        let mut var18_extra: u8 = 0;
        if is_valid_cargo_type(cargo_type) {
            // SAFETY: A spec with a GRF file has its live file.
            let grffile = unsafe {
                GRFFileRef::of(shared, (shared.specs().airport_tile().grffile)(ats).cast())
            };
            var18_extra |= (u32::from(grffile.cargo_map(cargo_type)) << 8) as u8;
        }

        if do_trigger_airport_tile_animation(st, tile, trigger, random, u32::from(var18_extra)) {
            sb(&mut random, 0, 16, shared.random());
        } else {
            ret = false;
        }
    }
    ret
}

/// [`trigger_airport_animation`], for the C++ facade.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_trigger_airport_abi(
    st: *mut Station,
    trigger: u8,
    cargo_type: u8,
) -> u8 {
    u8::from(trigger_airport_animation(
        st,
        AirportAnimationTrigger::from_underlying(trigger),
        CargoType::from_base(cargo_type),
    ))
}

/// Helper class for animation control.
pub(crate) struct AirportTileAnimationBase;

impl crate::newgrf_animation_base::AnimationBase for AirportTileAnimationBase {
    type Tspec = AirportTileSpec;
    type Tobj = Station;
    type Textra = i32;
    type Tframehelper = crate::newgrf_animation_base::TileAnimationFrameAnimationHelper;
    type CallbackMasks = AirportTileCallbackMasks;

    const CB_ANIMATION_SPEED: CallbackID = CallbackID::CBID_AIRPTILE_ANIMATION_SPEED;
    const CB_ANIMATION_NEXT_FRAME: CallbackID = CallbackID::CBID_AIRPTILE_ANIMATION_NEXT_FRAME;

    const CBM_ANIMATION_SPEED: AirportTileCallbackMask = AirportTileCallbackMask::AnimationSpeed;
    const CBM_ANIMATION_NEXT_FRAME: AirportTileCallbackMask =
        AirportTileCallbackMask::AnimationNextFrame;

    /// `GetSimpleAirportTileCallback`: simple wrapper for `GetAirportTileCallback` to keep the
    /// animation unified.
    fn get_callback(
        callback: CallbackID,
        param1: u32,
        param2: u32,
        ats: *const AirportTileSpec,
        st: *mut Station,
        tile: TileIndex,
        _: i32,
    ) -> u16 {
        get_airport_tile_callback(callback, param1, param2, ats, st, tile, RegisterSpan::EMPTY)
    }
    fn animation_speed(spec: *const AirportTileSpec) -> u8 {
        (runtime().shared().specs().airport_tile().animated().speed)(spec)
    }
    fn animation_frames(spec: *const AirportTileSpec) -> u8 {
        (runtime().shared().specs().airport_tile().animated().frames)(spec)
    }
    fn animation_status(
        spec: *const AirportTileSpec,
    ) -> crate::newgrf_animation_type::AnimationStatus {
        (runtime().shared().specs().airport_tile().animated().status)(spec)
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the capability widens the set's uint8_t storage to uint16_t"
    )]
    fn callback_mask(spec: *const AirportTileSpec) -> AirportTileCallbackMasks {
        AirportTileCallbackMasks::from_base((runtime()
            .shared()
            .specs()
            .airport_tile()
            .animated()
            .callback_mask)(spec) as u8)
    }
    fn grffile(spec: *const AirportTileSpec) -> *const crate::newgrf::GRFFile {
        (runtime().shared().specs().airport_tile().grffile)(spec)
    }
    fn grfid(spec: *const AirportTileSpec) -> u32 {
        (runtime().shared().specs().airport_tile().grfid)(spec)
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDAirportResolverServices" ["probe"] => Services {
        airport_psa,
        animation_special_flags,
        animation_triggers,
        base_spec,
        by_tile,
        catchment,
        depot_count,
        depot_offset,
        dummy_fta,
        dummy_spec,
        existing_town,
        fta,
        fta_heading,
        fta_position,
        get_station,
        hangar_tile,
        has_hangar,
        layout,
        make_town,
        max_year,
        min_year,
        rotated_offset,
        set_airport_psa,
        shared,
        station_id,
        storage,
        tile_spec,
        ttd_airport_type,
        vehicles,
    };
}

/// `CanVehicleUseStation`, for the C++ facade, by engine.
///
/// # Safety
/// `s` is the installed airport table and `station` a live station.
#[allow(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_can_engine_use_station_abi(
    engine: u16,
    station: *const BaseStation,
    s: *const Services,
) -> u8 {
    u8::from(crate::vehicle_func::can_engine_use_station(
        crate::engine_type::EngineID::from_base(engine),
        station,
        // SAFETY: The caller's contract.
        unsafe { &*s },
    ))
}
/// `CanVehicleUseStation`, for the C++ facade, by vehicle.
///
/// # Safety
/// `s` is the installed airport table, and `vehicle` and `station` are live.
#[allow(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_can_vehicle_use_station_abi(
    vehicle: *const crate::vehicle_base::VehicleRecord,
    station: *const BaseStation,
    s: *const Services,
) -> u8 {
    u8::from(crate::vehicle_func::can_vehicle_use_station(
        crate::vehicle::VehicleRef::of(vehicle.cast_mut()),
        station,
        // SAFETY: The caller's contract.
        unsafe { &*s },
    ))
}
/// `IsHangar`, for the C++ facade.
///
/// # Safety
/// `s` is the installed airport table.
#[allow(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_is_hangar_abi(tile: u32, s: *const Services) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(crate::station_map::is_hangar(
        TileIndex::from_base(tile),
        unsafe { &*s },
    ))
}

/// `AirportClass`: the class registry of the airport specs.
pub(crate) type AirportClass = crate::newgrf_class::NewGRFClass<AirportSpec>;

static AIRPORT_REGISTRY: GameState<Registry<AirportSpec>> = GameState::new(Registry::new());
static AIRPORT_SERVICES: GameState<*const crate::newgrf_class::Services<AirportSpec>> =
    GameState::new(std::ptr::null());
impl ClassSpec for AirportSpec {
    type Index = AirportClassID;
    type Triggers = u8;
    const SPEC_SERVICES: fn(&Specs) -> &SpecServices<Self, Self::Triggers> = Specs::airport;
    fn registry() -> *mut Registry<Self> {
        AIRPORT_REGISTRY.get()
    }
    fn services_slot() -> &'static GameState<*const crate::newgrf_class::Services<Self>> {
        &AIRPORT_SERVICES
    }
    /// `AirportClass::IsUIAvailable`.
    fn is_ui_available(_class: crate::newgrf_class::ClassRef<Self>, _index: u32) -> bool {
        true
    }
    /// `AirportClass::InsertDefaults`: reset airport classes to their default state. This
    /// includes initialising the defaults classes with an empty entry, for standard airports.
    fn insert_defaults() {
        let max = AirportClassID::APC_MAX;
        AirportClass::get(AirportClass::allocate(u32::from_be_bytes(*b"SMAL"), max))
            .set_name(STR_AIRPORT_CLASS_SMALL);
        AirportClass::get(AirportClass::allocate(u32::from_be_bytes(*b"LARG"), max))
            .set_name(STR_AIRPORT_CLASS_LARGE);
        AirportClass::get(AirportClass::allocate(u32::from_be_bytes(*b"HUB_"), max))
            .set_name(STR_AIRPORT_CLASS_HUB);
        AirportClass::get(AirportClass::allocate(u32::from_be_bytes(*b"HELI"), max))
            .set_name(STR_AIRPORT_CLASS_HELIPORTS);
    }
}

#[cfg(test)]
mod tests {
    use super::{AirportScopeResolver, AirportTileScopeResolver, BaseStation, Services, Station};
    use crate::newgrf::GrfSpecFeature;
    use crate::newgrf_callbacks::CallbackID;
    use crate::newgrf_specs::BadgeSpan;
    use crate::newgrf_spritegroup::ResolverObject;
    use crate::newgrf_storage::evidence_tests::fixture;
    use crate::newgrf_storage::{PersistentStorageArray, openttd_rust_storage256_get};
    use crate::station_map::StationGfx;
    use crate::tile_type::TileIndex;
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

    thread_local! {
        static PSA: Cell<*mut PersistentStorageArray<256>> = const { Cell::new(ptr::null_mut()) };
        static PSA_READS: Cell<usize> = const { Cell::new(0) };
    }
    extern "C" fn airport_psa(_: *const BaseStation) -> *mut PersistentStorageArray<256> {
        PSA_READS.set(PSA_READS.get() + 1);
        PSA.get()
    }
    extern "C" fn set_airport_psa(
        _: *mut BaseStation,
        shell: *mut crate::newgrf_storage::BasePersistentStorageArray,
    ) {
        PSA.set(fixture::array_of(shell));
    }
    extern "C" fn airport_tile(_: *const BaseStation) -> u32 {
        0x0506
    }
    /// `st->airport.type`, which a null station never reaches: the original asserts first.
    extern "C" fn airport_type(st: *const BaseStation) -> u8 {
        if st.is_null() {
            std::process::abort();
        }
        7
    }
    static COMMANDS: AtomicPtr<crate::station_cmd::CommandServicesTable> =
        AtomicPtr::new(ptr::null_mut());
    extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
        COMMANDS.load(Ordering::SeqCst)
    }
    #[allow(unsafe_code, reason = "a load of the test's live file")]
    extern "C" fn grf_file_id(grffile: *const c_void) -> u32 {
        // SAFETY: each file is the test's live `u32` GRFID.
        unsafe { grffile.cast::<u32>().read() }
    }
    static BADGE_READS: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn badges(_: *const crate::newgrf_airport::AirportTileSpec) -> BadgeSpan {
        BadgeSpan {
            data: ptr::null(),
            len: 0,
        }
    }
    extern "C" fn get_badge_variable_result(
        _: *const c_void,
        _: *const u32,
        _: usize,
        parameter: u32,
    ) -> u32 {
        BADGE_READS.fetch_add(1, Ordering::SeqCst);
        parameter ^ 0x5A
    }
    static FAILED_ASSERTIONS: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn record_assertion(condition: bool) {
        if !condition {
            FAILED_ASSERTIONS.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// The tables the tests use: the command table answers `st->airport.tile` and
    /// `st->airport.type`, the shared table a file's GRFID and the badge variable.
    fn tables() -> Services {
        COMMANDS.store(
            Box::leak(Box::new(crate::station_cmd::CommandServicesTable {
                airport_tile,
                airport_type,
                ..crate::test_tables::STATION_COMMANDS
            })),
            Ordering::SeqCst,
        );
        let shared = Box::leak(Box::new(crate::services::Services {
            station_commands,
            grf_file_id,
            get_badge_variable_result,
            newgrf_specs: crate::newgrf_specs::airport_tile_test_specs(
                badges,
                crate::test_tables::unreachable1,
            ),
            ..crate::test_tables::SHARED
        }));
        Services {
            shared,
            storage: &raw const fixture::STORAGE,
            airport_psa,
            set_airport_psa,
            ..Services::with_station_id(crate::test_tables::unreachable1)
        }
    }

    /// One byte per airport tile gfx: `AirportTileSpec::Get`'s distinct addresses.
    static TILE_SPECS: [u8; crate::airport::NUM_AIRPORTTILES as usize] =
        [0; crate::airport::NUM_AIRPORTTILES as usize];
    thread_local! {
        static TILE_SPEC_CALLS: Cell<usize> = const { Cell::new(0) };
    }
    /// `AirportTileSpec::Get`: `&tiles[gfx]`, counted.
    extern "C" fn tile_spec(gfx: u8) -> *const super::AirportTileSpec {
        TILE_SPEC_CALLS.set(TILE_SPEC_CALLS.get() + 1);
        TILE_SPECS[usize::from(gfx)..].as_ptr().cast()
    }
    /// The gfx `tile_spec` returned `spec` for.
    fn gfx_of(spec: *const super::AirportTileSpec) -> u16 {
        u16::try_from(spec.cast::<u8>().addr() - TILE_SPECS.as_ptr().addr()).expect("a gfx")
    }
    /// `grf_prop.override_id`: gfx 40 is overridden by 41, gfx 42 by an ID that the
    /// original's `StationGfx` narrowing makes 42 again, and no other gfx is overridden.
    extern "C" fn override_id(spec: *const super::AirportTileSpec) -> u16 {
        match gfx_of(spec) {
            40 => 41,
            42 => 0x012A,
            _ => super::INVALID_AIRPORTTILE,
        }
    }
    extern "C" fn no_badges(_: *const super::AirportTileSpec) -> BadgeSpan {
        std::process::abort()
    }

    /// `AirportTileSpec::GetByTile`'s `Get(GetTranslatedAirportTileID(gfx))`
    /// (`newgrf_airporttiles.cpp`) from an airport tile's gfx, as `TriggerAirportAnimation`
    /// takes it: a gfx with no override gives `Get(gfx)`'s spec in one lookup, a gfx
    /// overridden by another ID gives `Get(override)`'s in two, and a gfx whose override
    /// narrows to itself gives `Get(gfx)`'s, the same address, in one.
    #[test]
    fn a_tile_spec_is_looked_up_again_only_when_overridden() {
        let shared = Box::leak(Box::new(crate::services::Services {
            newgrf_specs: crate::newgrf_specs::airport_tile_test_specs(no_badges, override_id),
            ..crate::test_tables::SHARED
        }));
        let s = Services {
            shared,
            tile_spec,
            ..Services::with_station_id(crate::test_tables::unreachable1)
        };
        for (gfx, spec, calls) in [(41, 41, 1), (40, 41, 2), (42, 42, 1)] {
            TILE_SPEC_CALLS.set(0);
            let found = super::airport_tile_spec_get_translated(StationGfx::from_base(gfx), &s);
            assert_eq!(
                (gfx_of(found), TILE_SPEC_CALLS.get()),
                (spec, calls),
                "gfx {gfx}"
            );
        }
    }

    /// `AirportScopeResolver::StorePSA`: no station stores nothing and reads no storage;
    /// a zero value creates none; the first other value creates the storage with the
    /// file's GRFID, or 0 without a file, `GSF_AIRPORTS` and the airport's tile and
    /// publishes it in `airport.psa`, even at a position past the array, which stores
    /// nothing; a later value goes to that storage.
    #[test]
    #[allow(unsafe_code, reason = "stand-in station and file in an isolated child")]
    fn store_psa_creates_the_storage_on_the_first_nonzero_value() {
        const NAME: &str =
            "newgrf_airport::tests::store_psa_creates_the_storage_on_the_first_nonzero_value";
        if crate::services_assert::isolate_test_check(NAME, record_assertion) {
            return;
        }
        let s = tables();
        let own = 0x3931_2345_u32;
        let file: *const crate::newgrf::GRFFile = (&raw const own).cast();
        let st: *mut Station = ptr::dangling_mut();
        let store = |st: *mut Station, file: *const crate::newgrf::GRFFile, pos, value| {
            let scope = AirportScopeResolver::new(TileIndex::INVALID, st, ptr::null(), 0);
            let ro = ResolverObject::new(file, CallbackID::CBID_NO_CALLBACK, 0, 0);
            // SAFETY: The station stand-in reaches only the leaves above, and the file is
            // live.
            unsafe {
                AirportScopeResolver::store_psa(&s, &raw const scope, &raw const ro, pos, value);
            };
        };
        store(ptr::null_mut(), file, 0, 7);
        assert_eq!(PSA_READS.get(), 0);
        store(st, file, 0, 0);
        assert_eq!((PSA_READS.get(), PSA.get()), (1, ptr::null_mut()));
        assert_eq!(fixture::created(), []);
        store(st, ptr::null(), 256, 7);
        assert_eq!(
            fixture::created(),
            [(0, GrfSpecFeature::GSF_AIRPORTS.to_underlying(), 0x0506)]
        );
        assert!(!PSA.get().is_null());
        PSA.set(ptr::null_mut());
        store(st, file, 255, 393);
        assert_eq!(
            fixture::created(),
            [(own, GrfSpecFeature::GSF_AIRPORTS.to_underlying(), 0x0506)]
        );
        store(st, file, 254, -1);
        assert_eq!(fixture::created(), []);
        // SAFETY: the storage just created.
        let get = |pos| unsafe { openttd_rust_storage256_get(PSA.get(), pos) };
        assert_eq!((get(255), get(254)), (393, -1));
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::SeqCst), 0);
    }

    /// `AirportTileScopeResolver::AirportTileScopeResolver`: `assert(st != nullptr)`. A station
    /// passes the assertion and stores `st->airport.type`; a null station ends at the native
    /// assertion, before the original's dereference.
    #[test]
    fn tile_scope_constructor_asserts_its_station() {
        const NAME: &str = "newgrf_airport::tests::tile_scope_constructor_asserts_its_station";
        if crate::services_assert::isolate_test_exit(NAME) {
            return;
        }
        let s = tables();
        let st: *mut Station = ptr::dangling_mut();
        let scope = AirportTileScopeResolver::new(ptr::null(), TileIndex::from_base(9), st, &s);
        assert_eq!(
            (scope.st, scope.airport_id, scope.tile),
            (st, 7, TileIndex::from_base(9))
        );
        AirportTileScopeResolver::new(ptr::null(), TileIndex::from_base(9), ptr::null_mut(), &s);
        unreachable!("a null station passed the native assertion");
    }

    /// `AirportTileScopeResolver::GetVariable`: `assert(this->st != nullptr)` before every
    /// variable. A station passes it and reads the badge variable through the resolver's file;
    /// a null station ends at the native assertion.
    #[test]
    #[allow(unsafe_code, reason = "stand-in station and file in an isolated child")]
    fn tile_variable_asserts_its_station() {
        const NAME: &str = "newgrf_airport::tests::tile_variable_asserts_its_station";
        if crate::services_assert::isolate_test_exit(NAME) {
            return;
        }
        let s = tables();
        let own = 0x3931_2345_u32;
        let ro = ResolverObject::new((&raw const own).cast(), CallbackID::CBID_NO_CALLBACK, 0, 0);
        let mut scope = AirportTileScopeResolver {
            st: ptr::dangling_mut(),
            airport_id: 0,
            tile: TileIndex::from_base(9),
            ats: ptr::null(),
        };
        let mut available = true;
        // SAFETY: The station stand-in reaches only the badge leaf, and the file is live.
        let value = unsafe {
            AirportTileScopeResolver::get_variable(
                &s,
                &raw const scope,
                &raw const ro,
                0x7A,
                3,
                &raw mut available,
            )
        };
        assert_eq!(
            (value, available, BADGE_READS.load(Ordering::SeqCst)),
            (3 ^ 0x5A, true, 1)
        );
        scope.st = ptr::null_mut();
        // SAFETY: As above.
        unsafe {
            AirportTileScopeResolver::get_variable(
                &s,
                &raw const scope,
                &raw const ro,
                0x7A,
                3,
                &raw mut available,
            );
        }
        unreachable!("a null station passed the native assertion");
    }
}
