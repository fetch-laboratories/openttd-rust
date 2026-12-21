/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_airport.h`, `newgrf_airport.cpp`, `newgrf_airporttiles.h` and
//! `newgrf_airporttiles.cpp`: `NewGRF` handling of airports and airport tiles, without the
//! drawing and GUI functions, which stay C++, and without `AnimateAirportTile` and the airport
//! animation triggers, which are `animated_tile.rs`'s.
//!
//! # The specs
//!
//! [`AirportSpec`], [`AirportTileLayout`] and [`AirportTileSpec`] are defined here, and C++
//! reads them in place through their generated declarations. `AirportSpec::specs` and
//! `AirportTileSpec::tiles` are process-wide statics: the address of a slot never changes, and
//! what a slot holds changes only in the resets, Action 0's property 08 with `0xFF` and
//! publication, all while GRFs load (`airport_definitions.rs`). A file's specs are Rust boxes
//! in `GRFFile::airportspec` and `GRFFile::airtspec` until publication moves them into their
//! slots. The default tables and the dummy spec stay constant C++ records, which Rust clones or
//! reads. Rust takes a spec's pointer once per entry and reads its fields by field-sized loads;
//! no reference into either array survives a reset, a publication or a callback.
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
//! A scope's station is null or a live `Station`, and its specs are live: a slot of the
//! static arrays, the dummy constant, or a file's box, which lives while its `GRFFile` does. A scope's record is live for its object's
//! evaluation, which may reenter a scope function with the same record, so the record is read
//! through its pointer, field by field, and no Rust reference to it lives across a call.
use crate::airport::{AirportTypes, INVALID_AIRPORTTILE, NEW_AIRPORTTILE_OFFSET, NUM_AIRPORTTILES};
use crate::bitmath_func::{has_bit, sb};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::debug::debug;
use crate::direction_type::{Axis, Direction};
use crate::game_state::GameState;
use crate::gfx_type::SpriteID;
use crate::industrytype::{NativeSpan, NativeVec, SubstituteProps};
use crate::map_func::World;
use crate::map_type::TileIndexDiffC;
use crate::newgrf::GRFFileRef;
use crate::newgrf_animation_base::AnimationBase;
use crate::newgrf_animation_type::AirportAnimationInfo;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_callbacks::{AirportTileCallbackMask, AirportTileCallbackMasks, CallbackID};
use crate::newgrf_class::{ClassSpec, Registry};
use crate::newgrf_commons::get_nearby_tile;
use crate::newgrf_spritegroup::{
    RegisterSpan, ResolverClass, ResolverObject, ResolverObjectMethods, ResolverScopes, ScopeClass,
    ScopeData, ScopeResolver, VarSpriteGroupScope,
};
use crate::newgrf_storage::{PersistentStorageArray, PersistentStorageRef};
use crate::services_assert::native_assert;
use crate::station::{BaseStation, Station};
use crate::station_map::StationGfx;
use crate::station_type::{AirportAnimationTrigger, StationID};
use crate::strings_type::StringID;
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
crate::enum_type::impl_underlying!(TTDPAirportType, u8);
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

/// `AirportTileTable`: tile-offset / `AirportTileID` pair. A C++ struct, because the constant
/// tables build it by aggregate.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AirportTileTable {
    /// Tile offset from  the top-most airport tile.
    pub ti: TileIndexDiffC,
    /// `AirportTile` to use for this tile.
    pub gfx: StationGfx,
}

/// `HangarTileTable`: a list of all hangar tiles in an airport. A C++ struct, because the
/// constant tables of `table/airport_movement.h` build it by aggregate.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HangarTileTable {
    /// Tile offset from the top-most airport tile.
    pub ti: TileIndexDiffC,
    /// Direction of the exit.
    pub dir: Direction,
    /// The hangar to which this tile belongs.
    pub hangar_num: u8,
}

impl std::fmt::Debug for AirportTileTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AirportTileTable").finish_non_exhaustive()
    }
}
impl std::fmt::Debug for HangarTileTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HangarTileTable").finish_non_exhaustive()
    }
}
impl std::fmt::Debug for AirportTileLayout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AirportTileLayout").finish_non_exhaustive()
    }
}
impl std::fmt::Debug for AirportSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AirportSpec").finish_non_exhaustive()
    }
}
impl std::fmt::Debug for AirportTileSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AirportTileSpec").finish_non_exhaustive()
    }
}

impl AirportSpec {
    /// `AirportSpec{}`: everything zero or empty, and `grf_prop` as
    /// `SubstituteGRFFileProps()`.
    pub const DEFAULT: Self = Self {
        class_index: AirportClassID::APC_BEGIN,
        index: 0,
        fsm: ptr::null(),
        layouts: NativeVec::new(),
        depots: NativeSpan::EMPTY,
        size_x: 0,
        size_y: 0,
        noise_level: 0,
        catchment: 0,
        min_year: CalendarYear::from_base(0),
        max_year: CalendarYear::from_base(0),
        name: StringID::from_base(0),
        ttd_airport_type: TTDPAirportType::ATP_TTDP_SMALL,
        preview_sprite: 0,
        maintenance_cost: 0,
        enabled: false,
        grf_prop: SubstituteProps::new(0),
        badges: NativeVec::new(),
    };

    /// `AirportSpec::operator=(AirportSpec &&)`: move `source` into `self`. The old layouts and
    /// badges of `self` are dropped; `source` keeps empty vectors and its other members,
    /// `depots` included.
    pub(crate) fn move_from(&mut self, source: &mut Self) {
        let layouts = std::mem::take(&mut source.layouts);
        let badges = std::mem::take(&mut source.badges);
        *self = Self {
            layouts,
            badges,
            ..*source
        };
    }

    /// `AirportSpec::Get`: retrieve airport spec for the given airport. If an override is
    /// available it is returned.
    /// @param type index of airport
    /// @return A pointer to the corresponding `AirportSpec`
    #[expect(
        unsafe_code,
        reason = "field-sized loads of the specs and the live manager"
    )]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "uint8_t subst_id = _airport_mngr.GetSubstituteID(type) keeps the original's implicit conversion"
    )]
    pub(crate) fn get(r#type: u8) -> *mut Self {
        native_assert!(r#type < AirportTypes::NUM_AIRPORTS.to_underlying());
        let mut r#as = spec_slot(usize::from(r#type));
        // SAFETY: The module's contract; field-sized loads of a slot.
        if r#type >= AirportTypes::NEW_AIRPORT_OFFSET.to_underlying() && !unsafe { (*r#as).enabled }
        {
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
            r#as = spec_slot(usize::from(subst_id));
        }
        // SAFETY: As above.
        let override_id = unsafe { (*r#as).grf_prop.override_id };
        if override_id != u16::from(AirportTypes::AT_INVALID.to_underlying()) {
            return spec_slot(usize::from(override_id));
        }
        r#as
    }

    /// `&AirportSpec::specs[index]`, unchecked, as the original's direct indexing of the
    /// array (`ResetAirports`' traversal, `SetEntitySpec`'s destination).
    pub(crate) fn slot(index: usize) -> *mut Self {
        spec_slot(index)
    }

    /// `AirportSpec::GetWithoutOverride`: retrieve airport spec for the given airport, without
    /// its overrides.
    pub(crate) fn get_without_override(r#type: u8) -> *mut Self {
        native_assert!(r#type < AirportTypes::NUM_AIRPORTS.to_underlying());
        spec_slot(usize::from(r#type))
    }

    /// `AirportSpec::IsAvailable`: check whether this airport is available to build.
    ///
    /// # Safety
    /// `this` is a live spec.
    #[expect(
        unsafe_code,
        reason = "field-sized loads of a live spec and the settings"
    )]
    pub(crate) unsafe fn is_available(this: *const Self, s: &Services) -> bool {
        // SAFETY: The caller's contract; field-sized loads.
        let (enabled, min_year, max_year) =
            unsafe { ((*this).enabled, (*this).min_year, (*this).max_year) };
        if !enabled {
            return false;
        }
        if crate::timer_game_common::calendar_year() < min_year {
            return false;
        }
        // SAFETY: The settings table names the live game settings.
        if unsafe { s.shared().settings().never_expire_airports.read() } {
            return true;
        }
        crate::timer_game_common::calendar_year() <= max_year
    }

    /// `AirportSpec::IsWithinMapBounds`: check if the airport would be within the map bounds
    /// at the given tile.
    /// @param table Selected layout table. This affects airport rotation, and therefore
    /// dimensions.
    /// @param tile Top corner of the airport.
    /// @return true iff the airport would be within the map bounds at the given tile.
    ///
    /// # Safety
    /// `this` is a live spec.
    #[expect(unsafe_code, reason = "field-sized loads of a live spec")]
    pub(crate) unsafe fn is_within_map_bounds(
        this: *const Self,
        table: u8,
        tile: TileIndex,
        s: &Services,
    ) -> bool {
        // SAFETY: The caller's contract; the layout vector is read in place and no call
        // intervenes.
        let (layouts, mut w, mut h) = unsafe { (&(*this).layouts, (*this).size_x, (*this).size_y) };
        if usize::from(table) >= layouts.len() {
            return false;
        }

        let rotation = layouts[usize::from(table)].rotation;
        if rotation == Direction::DIR_E || rotation == Direction::DIR_W {
            std::mem::swap(&mut w, &mut h);
        }

        let world = World::new(s.shared());
        world.dimensions.tile_x(tile) + u32::from(w) < world.dimensions.size_x()
            && world.dimensions.tile_y(tile) + u32::from(h) < world.size_y()
    }
}

impl AirportTileSpec {
    /// `AirportTileSpec{}`: everything zero or empty, `grf_prop` as
    /// `SubstituteGRFFileProps()` and `animation` at `AnimationInfo`'s defaults.
    pub const DEFAULT: Self = Self {
        animation: AirportAnimationInfo::DEFAULT,
        name: StringID::from_base(0),
        callback_mask: AirportTileCallbackMasks::from_base(0),
        animation_special_flags: 0,
        enabled: false,
        grf_prop: SubstituteProps::new(0),
        badges: NativeVec::new(),
    };

    /// `AirportTileSpec::operator=(AirportTileSpec &&)`: move `source` into `self`. The old
    /// badges of `self` are dropped and `source` keeps an empty badge vector and its other
    /// members.
    pub(crate) fn move_from(&mut self, source: &mut Self) {
        let badges = std::mem::take(&mut source.badges);
        *self = Self { badges, ..*source };
    }

    /// `AirportTileSpec::Get`: retrieve airport tile spec for the given airport tile
    /// @param gfx index of airport tile
    /// @return A pointer to the corresponding `AirportTileSpec`
    pub(crate) fn get(gfx: StationGfx) -> *mut Self {
        /* should be assert(gfx < lengthof(tiles)), but that gives compiler warnings
         * since it's always true if the following holds: */
        const _: () = assert!(u8::MAX as u16 + 1 == NUM_AIRPORTTILES);
        TILES
            .get()
            .cast::<Self>()
            .wrapping_add(usize::from(gfx.base()))
    }

    /// `AirportTileSpec::GetByTile`: retrieve airport tile spec for the given airport tile.
    /// @param tile The airport tile.
    /// @return A pointer to the corresponding `AirportTileSpec`.
    pub(crate) fn get_by_tile(tile: TileIndex, s: &Services) -> *mut Self {
        Self::get(crate::station_map::get_airport_gfx(tile, s.shared()))
    }
}

/// `AddBadgeToSpecs(file.airportspec, ...)` of `FinaliseBadges`: push `badge` onto each spec
/// the file defines; whether any was.
#[expect(unsafe_code, reason = "the file's live boxes")]
pub(crate) fn add_badge_to_airport_specs(file: GRFFileRef<'_>, badge: BadgeID) -> bool {
    let mut any = false;
    for id in 0..file.airportspec_size() {
        let spec = file.airportspec_get(id);
        if spec.is_null() {
            continue;
        }
        // SAFETY: The file's live box, which no other reference reaches.
        unsafe { (*spec).badges.push(badge) };
        any = true;
    }
    any
}

/// `AddBadgeToSpecs(file.airtspec, ...)` of `FinaliseBadges`: push `badge` onto each spec the
/// file defines; whether any was.
#[expect(unsafe_code, reason = "the file's live boxes")]
pub(crate) fn add_badge_to_airport_tile_specs(file: GRFFileRef<'_>, badge: BadgeID) -> bool {
    let mut any = false;
    for id in 0..file.airtspec_size() {
        let spec = file.airtspec_get(id);
        if spec.is_null() {
            continue;
        }
        // SAFETY: The file's live box, which no other reference reaches.
        unsafe { (*spec).badges.push(badge) };
        any = true;
    }
    any
}

/// `AirportSpec::specs`: the specs of the airports.
static SPECS: GameState<[AirportSpec; AirportTypes::NUM_AIRPORTS.to_underlying() as usize]> =
    GameState::new([AirportSpec::DEFAULT; AirportTypes::NUM_AIRPORTS.to_underlying() as usize]);
/// `AirportTileSpec::tiles`: the specs of the airport tiles.
static TILES: GameState<[AirportTileSpec; NUM_AIRPORTTILES as usize]> =
    GameState::new([AirportTileSpec::DEFAULT; NUM_AIRPORTTILES as usize]);

/// `&AirportSpec::specs[index]`, by address: a slot's address never changes. `Get` indexes
/// with the spec's 16-bit `override_id`, unchecked, as the original does.
fn spec_slot(index: usize) -> *mut AirportSpec {
    SPECS.get().cast::<AirportSpec>().wrapping_add(index)
}

/// `AirportSpec::specs`, for C++'s inline accessors (`newgrf_airport.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_specs() -> *mut AirportSpec {
    SPECS.get().cast()
}

/// `AirportTileSpec::tiles`, for C++'s inline accessors (`newgrf_airporttiles.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_tile_specs() -> *mut AirportTileSpec {
    TILES.get().cast()
}

/// The airport table, which C++ fills.
#[repr(C)]
pub struct Services {
    /// `st->airport.psa`.
    airport_psa: extern "C" fn(*const BaseStation) -> *mut PersistentStorageArray<256>,
    /// `Station::GetByTile`.
    pub(crate) by_tile: extern "C" fn(u32) -> *mut Station,
    /// `GetAirport(AT_DUMMY)`: the dummy airport's finite state machine.
    pub(crate) dummy_fta: *const c_void,
    /// `&AirportSpec::dummy`.
    pub(crate) dummy_spec: *const AirportSpec,
    /// `AirportResolverObject::town_scope` of a C++ object: its scope, or null.
    existing_town: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    /// `AirportFTAClass::layout[index].heading`.
    pub(crate) fta_heading: extern "C" fn(*const c_void, u32) -> u8,
    /// `AirportFTAClass::layout[index].position`.
    pub(crate) fta_position: extern "C" fn(*const c_void, u32) -> u8,
    /// `Station::Get`.
    pub(crate) get_station: extern "C" fn(u16) -> *mut Station,
    /// `st->airport.layout`.
    layout: extern "C" fn(*const BaseStation) -> u8,
    /// `AirportResolverObject::town_scope.emplace(*this, t, readonly)` of a C++ object.
    make_town: unsafe extern "C" fn(*mut c_void, *mut TownHandle, bool) -> *mut c_void,
    /// `st->airport.psa = psa`.
    set_airport_psa: extern "C" fn(*mut BaseStation, *mut crate::newgrf_storage::PersistentStorage),
    /// The shared table.
    shared: *const crate::services::Services,
    /// The persistent storage table.
    storage: *const crate::newgrf_storage::Services,
    /// The vehicle table.
    pub(crate) vehicles: *const crate::vehicle::VehicleServices,
}
static REGISTRY: GameState<*const Services> = GameState::new(ptr::null());
#[cfg(test)]
impl Services {
    /// A table whose only reachable entry is `shared`, the shared table.
    pub(crate) const fn with_shared(shared: *const crate::services::Services) -> Self {
        use crate::test_tables::{unreachable1, unreachable2, unreachable3};
        Self {
            airport_psa: unreachable1,
            by_tile: unreachable1,
            dummy_fta: ptr::null(),
            dummy_spec: ptr::null(),
            existing_town: unreachable1,
            fta_heading: unreachable2,
            fta_position: unreachable2,
            get_station: unreachable1,
            layout: unreachable1,
            make_town: unreachable3,
            set_airport_psa: unreachable2,
            shared,
            storage: ptr::null(),
            vehicles: ptr::null(),
        }
    }
}
/// Install the airport table, returning the previous one.
///
/// # Safety
/// `services` is null or a table that lives until it is exchanged again.
#[expect(unsafe_code, reason = "installs the caller's process-lifetime table")]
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
#[expect(
    unsafe_code,
    reason = "the installed table, under the module's contract"
)]
pub(crate) fn runtime() -> &'static Services {
    // SAFETY: The module's contract: the table is installed before any entry.
    unsafe { REGISTRY.table() }
}
impl Services {
    /// The shared table.
    #[expect(unsafe_code, reason = "the process-lifetime shared table")]
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: C++ points it at the process-lifetime shared table.
        unsafe { &*self.shared }
    }
    /// `st->airport.psa`.
    ///
    /// # Safety
    /// `st` is a live station, whose storage stays live while the handle is used.
    #[expect(unsafe_code, reason = "the caller's live station storage")]
    unsafe fn airport_psa(&self, st: *const BaseStation) -> Option<PersistentStorageRef> {
        // SAFETY: The caller's contract.
        unsafe { PersistentStorageRef::of((self.airport_psa)(st)) }
    }
    /// The station command table.
    #[expect(unsafe_code, reason = "the process-lifetime station command table")]
    pub(crate) fn commands(&self) -> &crate::station_cmd::CommandServicesTable {
        // SAFETY: The shared table returns the process-lifetime command table.
        unsafe { &*(self.shared().station_commands)() }
    }
    /// The aircraft leaves, which the station command table names.
    #[expect(unsafe_code, reason = "the process-lifetime aircraft leaves")]
    pub(crate) fn aircraft(&self) -> &crate::aircraft::Leaves {
        // SAFETY: The command table points at the process-lifetime aircraft leaves.
        unsafe { &*self.commands().aircraft }
    }
    /// The engine capabilities, which the vehicle table's resolver table names.
    #[expect(unsafe_code, reason = "the process-lifetime vehicle table")]
    pub(crate) fn capabilities(&self) -> &'static crate::engine_capabilities::Services {
        // SAFETY: C++ points it at the process-lifetime vehicle table.
        unsafe { &*self.vehicles }.newgrf().capabilities
    }
}

/// `AirportSpec::Get`, for the C++ facade (`GetAirportSpec`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_spec(r#type: u8) -> *const AirportSpec {
    AirportSpec::get(r#type)
}
/// `AirportSpec::IsAvailable`, for the C++ facade.
///
/// # Safety
/// `s` is the installed airport table.
#[expect(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_available_abi(
    spec: *const AirportSpec,
    s: *const Services,
) -> u8 {
    // SAFETY: The caller's contract: a live spec and the installed table.
    u8::from(unsafe { AirportSpec::is_available(spec, &*s) })
}
/// `AirportSpec::IsWithinMapBounds`, for the C++ facade.
///
/// # Safety
/// `s` is the installed airport table.
#[expect(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_in_bounds_abi(
    spec: *const AirportSpec,
    table: u8,
    tile: u32,
    s: *const Services,
) -> u8 {
    // SAFETY: The caller's contract: a live spec and the installed table.
    u8::from(unsafe {
        AirportSpec::is_within_map_bounds(spec, table, TileIndex::from_base(tile), &*s)
    })
}
/// `Airport::GetSpec`, for the C++ facade.
///
/// # Safety
/// `s` is the installed airport table.
#[expect(unsafe_code, reason = "the caller's airport table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_get_spec(
    tile: u32,
    kind: u8,
    s: *const Services,
) -> *const AirportSpec {
    // SAFETY: The caller's contract.
    crate::station_base::airport_get_spec(TileIndex::from_base(tile), || kind, unsafe { &*s })
}

/// `GetTranslatedAirportTileID`: do airporttile gfx ID translation for `NewGRFs`.
/// @param gfx the type to get the override for.
/// @return the gfx to actually work with.
pub(crate) fn get_translated_airport_tile_id(gfx: StationGfx) -> StationGfx {
    let it = AirportTileSpec::get(gfx);
    translated_airport_tile_id(gfx, it)
}
/// `GetTranslatedAirportTileID` after its `AirportTileSpec::Get(gfx)`, which found `it`:
/// the spec's `override_id`, or `gfx` where it has none.
#[expect(unsafe_code, reason = "a field-sized load of a spec slot")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "returning the uint16_t override_id as StationGfx keeps the original's implicit conversion"
)]
#[inline]
fn translated_airport_tile_id(gfx: StationGfx, it: *const AirportTileSpec) -> StationGfx {
    // SAFETY: The module's contract; a slot of the static array.
    let override_id = unsafe { (*it).grf_prop.override_id };
    if override_id == INVALID_AIRPORTTILE {
        gfx
    } else {
        StationGfx::from_base(override_id as u8)
    }
}
/// `GetTranslatedAirportTileID(gfx)` and `AirportTileSpec::Get` of the result: the
/// translated gfx and its spec, as `AirportTileSpec::GetByTile` and the callers that translate
/// an airport tile's gfx take them. `Get` is `&AirportTileSpec::tiles[gfx]`, address
/// arithmetic on a static table whose address no code changes, so where the translated gfx is
/// `gfx` the second lookup returns the spec the translation's lookup found, and shares it.
/// Between the two lies only the load of `grf_prop.override_id`: no write, other call or
/// random draw.
#[inline]
pub(crate) fn translated_airport_tile(gfx: StationGfx) -> (StationGfx, *const AirportTileSpec) {
    let it = AirportTileSpec::get(gfx).cast_const();
    let translated = translated_airport_tile_id(gfx, it);
    if translated == gfx {
        (gfx, it)
    } else {
        (translated, AirportTileSpec::get(translated).cast_const())
    }
}
/// `AirportTileSpec::Get(GetTranslatedAirportTileID(gfx))`: the spec of [`translated_airport_tile`].
#[inline]
pub(crate) fn airport_tile_spec_get_translated(gfx: StationGfx) -> *const AirportTileSpec {
    translated_airport_tile(gfx).1
}
/// `GetTranslatedAirportTileID`, for the C++ facade.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_translate_tile(gfx: u8) -> u8 {
    get_translated_airport_tile_id(StationGfx::from_base(gfx)).base()
}

crate::abi::shared_records! {
    fn abi_record;
    /// `AirportTileLayout`.
    #[derive(Clone)]
    "AirportTileLayout" ["airport_spec"] => pub struct AirportTileLayout {
        /// List of all tiles in this layout.
        pub tiles: NativeVec<AirportTileTable> => "RustVector<AirportTileTable>",
        /// The rotation of this layout.
        pub rotation: Direction => "Direction",
    }
    /// `AirportSpec`: defines the data structure for an airport. The members of its
    /// `NewGRFSpecBase` base come first.
    #[derive(Clone)]
    "AirportSpec" ["airport_spec"] => pub struct AirportSpec {
        /// Class index of this spec, invalid until class is allocated.
        pub class_index: AirportClassID => "AirportClassID",
        /// Index within class of this spec, invalid until inserted into class.
        pub index: u16,
        /// the finite statemachine for the default airports
        pub fsm: *const c_void => "const AirportFTAClass *",
        /// List of layouts composing the airport.
        pub layouts: NativeVec<AirportTileLayout> => "RustVector<AirportTileLayout>",
        /// Position of the depots on the airports.
        pub depots: NativeSpan<HangarTileTable> => "std::span<const HangarTileTable>",
        /// size of airport in x direction
        pub size_x: u8,
        /// size of airport in y direction
        pub size_y: u8,
        /// noise that this airport generates
        pub noise_level: u8,
        /// catchment area of this airport
        pub catchment: u8,
        /// first year the airport is available
        pub min_year: CalendarYear => "TimerGameCalendar::Year",
        /// last year the airport is available
        pub max_year: CalendarYear => "TimerGameCalendar::Year",
        /// name of this airport
        pub name: StringID => "StringID",
        /// ttdpatch airport type (Small/Large/Helipad/Oilrig)
        pub ttd_airport_type: TTDPAirportType => "TTDPAirportType",
        /// preview sprite for this airport
        pub preview_sprite: SpriteID => "SpriteID",
        /// maintenance cost multiplier
        pub maintenance_cost: u16,
        /* Newgrf data */
        /// Entity still available (by default true). Newgrf can disable it, though.
        pub enabled: bool,
        /// Properties related to the grf file.
        pub grf_prop: SubstituteProps => "SubstituteGRFFileProps",
        /// The airport's badges.
        pub badges: NativeVec<BadgeID> => "RustVector<BadgeID>",
    }
    /// `AirportTileSpec`: defines the data structure of each individual tile of an airport.
    #[derive(Clone)]
    "AirportTileSpec" ["airport_spec"] => pub struct AirportTileSpec {
        /// Information about the animation.
        pub animation: AirportAnimationInfo => "AnimationInfo<AirportAnimationTriggers>",
        /// Tile Subname string, land information on this tile will give you "`AirportName` (`TileSubname`)"
        pub name: StringID => "StringID",
        /// Bitmask telling which grf callback is set
        pub callback_mask: AirportTileCallbackMasks => "AirportTileCallbackMasks",
        /// Extra flags to influence the animation
        pub animation_special_flags: u8,
        /// entity still available (by default true). newgrf can disable it, though
        pub enabled: bool,
        /// properties related the the grf file
        pub grf_prop: SubstituteProps => "SubstituteGRFFileProps",
        /// The tile's badges.
        pub badges: NativeVec<BadgeID> => "RustVector<BadgeID>",
    }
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
    #[expect(unsafe_code, reason = "the module's contract")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "GetNewGRFVariable(this->ro, variable, parameter, ...) keeps the original's implicit uint32_t to uint8_t conversion"
    )]
    #[expect(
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
                return crate::newgrf_badge::get_badge_variable_result(
                    grffile,
                    // SAFETY: The module's contract: the badge vector of a live spec,
                    // borrowed for the search alone, which makes no call.
                    unsafe { (*spec).badges.as_slice() },
                    parameter,
                );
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
    #[expect(unsafe_code, reason = "the module's contract")]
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
    #[expect(unsafe_code, reason = "the module's contract")]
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
            native_assert!(PersistentStorageRef::can_allocate_item(storage));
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
#[expect(unsafe_code, reason = "writes the C++ scope's record")]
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
#[expect(unsafe_code, reason = "the module's contract")]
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
#[expect(unsafe_code, reason = "the module's contract")]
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
#[expect(unsafe_code, reason = "the module's contract")]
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
#[expect(unsafe_code, reason = "the module's contract")]
unsafe fn airport_resolver_object_body(
    ro: *mut ResolverObject,
    airport_scope: *const AirportScopeResolver,
) {
    // SAFETY: The caller's contract.
    let (spec, st) = unsafe { ((*airport_scope).spec, (*airport_scope).st) };
    // SAFETY: The caller's contract: the scope's spec is live; a field-sized load.
    let group = unsafe { (*spec).grf_prop.sprite_group(!st.is_null()) };
    // SAFETY: The caller's contract; a field-sized store to the record.
    unsafe { (*ro).root_spritegroup = group };
}

/// `AirportResolverObject::AirportResolverObject`'s body, for the C++ object's constructor.
///
/// # Safety
/// As [`airport_resolver_object_body`].
#[expect(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_resolver_object(
    ro: *mut ResolverObject,
    airport_scope: *const AirportScopeResolver,
) {
    // SAFETY: The caller's contract.
    unsafe { airport_resolver_object_body(ro, airport_scope) };
}

/// `AirportResolverObject::GetTown`: get the town scope associated with a station, if it
/// exists. On the first call, the town scope is created (if possible), in the C++ object's
/// `holder`.
/// @return Town scope, if available.
///
/// # Safety
/// `airport_scope` is the object's live scope, whose station is null or live.
#[expect(unsafe_code, reason = "the module's contract")]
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
    } else if tile != TileIndex::INVALID_TILE {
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
#[expect(unsafe_code, reason = "the module's contract")]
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
#[expect(unsafe_code, reason = "the module's contract")]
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
#[expect(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn airport_get_debug_id(airport_scope: *const AirportScopeResolver) -> u32 {
    // SAFETY: The caller's contract.
    let spec = unsafe { (*airport_scope).spec };
    // SAFETY: The caller's contract: the scope's spec is live.
    u32::from(unsafe { (*spec).grf_prop.props.local_id })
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

    crate::newgrf_commons::get_nearby_tile_information(world, tile, grf_version8)
        | u32::from(is_same_airport) << 8
}

/// `GetAirportTileIDAtOffset`: make an analysis of a tile and check whether it belongs to the
/// same airport, and/or the same grf file
/// @param tile `TileIndex` of the tile to query
/// @param st Station to which to compare the tile to
/// @param `cur_grfid` GRFID of the current callback
/// @return value encoded as per NFO specs
#[expect(unsafe_code, reason = "field-sized loads of spec slots")]
#[expect(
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
    // The proof's window holds only the index comparison and the gfx load.
    let Some(airport_tile) =
        crate::station_base::airport_tile_of(world, s.commands().index(st.cast()), tile)
    else {
        return 0xFFFF;
    };

    let (gfx, ats) = translated_airport_tile(airport_tile.station_gfx());
    // SAFETY: The module's contract: slots of the static array; field-sized loads.
    let grf_prop = unsafe { &raw const (*ats).grf_prop };

    if gfx.base() < NEW_AIRPORTTILE_OFFSET {
        // Does it belongs to an old type?
        /* It is an old tile.  We have to see if it's been overridden */
        // SAFETY: As above.
        let override_id = unsafe { (*grf_prop).override_id };
        if override_id == INVALID_AIRPORTTILE {
            // has it been overridden?
            return 0xFF << 8 | u32::from(gfx.base()); // no. Tag FF + the gfx id of that tile
        }
        /* Overridden */
        let tile_ovr = AirportTileSpec::get(StationGfx::from_base(override_id as u8));

        // SAFETY: As above.
        let (grfid, local_id) = unsafe {
            (
                (*tile_ovr).grf_prop.props.grfid,
                (*tile_ovr).grf_prop.props.local_id,
            )
        };
        return if grfid == cur_grfid {
            u32::from(local_id) // same grf file
        } else {
            0xFFFE // not the same grf file
        };
    }
    /* Not an 'old type' tile */
    // SAFETY: As above.
    let (has_sprite_groups, grfid, local_id, subst_id) = unsafe {
        let props = &*grf_prop;
        (
            props.has_sprite_groups(),
            props.grfid,
            props.local_id,
            props.subst_id,
        )
    };
    if has_sprite_groups {
        return if grfid == cur_grfid {
            // same airport, same grf ?
            u32::from(local_id)
        } else {
            0xFFFE // Defined in another grf file
        };
    }
    /* The tile has no spritegroup */
    0xFF << 8 | u32::from(subst_id) // so just give it the substitute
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
        native_assert!(!st.is_null());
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
    #[expect(unsafe_code, reason = "the module's contract")]
    #[expect(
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
        native_assert!(!st.is_null());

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
            0x41 => crate::newgrf_commons::get_terrain_type(
                &world(),
                this_tile,
                crate::newgrf_commons::TileContext::TCX_NORMAL,
            ),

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
                s.commands().index(st.cast()),
                grffile().grf_version() >= 8,
            ),

            /* Animation stage of nearby tiles */
            0x61 => {
                let world = world();
                let tile =
                    get_nearby_tile(&world, parameter as u8, this_tile, true, Axis::INVALID_AXIS);
                if crate::station_base::tile_belongs_to_airport(
                    &world,
                    s.commands().index(st.cast()),
                    tile,
                ) {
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
                crate::newgrf_badge::get_badge_variable_result(
                    grffile(),
                    // SAFETY: The module's contract: the badge vector of a live spec, borrowed
                    // for the search alone, which makes no call.
                    unsafe { (*ats).badges.as_slice() },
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
    #[expect(unsafe_code, reason = "the module's contract")]
    pub(crate) unsafe fn get_random_bits(scope: *const Self) -> u32 {
        let station = crate::newgrf_station::services();
        // SAFETY: The caller's contract.
        let (st, tile) = unsafe { ((*scope).st, (*scope).tile) };
        (if st.is_null() {
            0
        } else {
            u32::from((station.random_bits)(st.cast()))
        }) | if tile == TileIndex::INVALID_TILE {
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
#[expect(unsafe_code, reason = "writes the C++ scope's record")]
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
#[expect(unsafe_code, reason = "the module's contract")]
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
#[expect(unsafe_code, reason = "the module's contract")]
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
        AirportSpec::get((s.commands().airport_type)(st.cast())).cast_const()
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
#[expect(unsafe_code, reason = "the module's contract")]
unsafe fn airport_tile_resolver_object_body(
    ro: *mut ResolverObject,
    tiles_scope: *const AirportTileScopeResolver,
) {
    // SAFETY: The caller's contract.
    let (ats, st) = unsafe { ((*tiles_scope).ats, (*tiles_scope).st) };
    // SAFETY: The caller's contract: the scope's spec is live; a field-sized load.
    let group = unsafe { (*ats).grf_prop.sprite_group(!st.is_null()) };
    // SAFETY: The caller's contract; a field-sized store to the record.
    unsafe { (*ro).root_spritegroup = group };
}

/// `AirportTileResolverObject::AirportTileResolverObject`, for the C++ object's constructor,
/// whose member initialiser built the base, the tile scope and a placeholder airport scope:
/// write the airport scope and run the body.
///
/// # Safety
/// `ro`, `tiles_scope` and `airport_scope` are the C++ object's live records.
#[expect(unsafe_code, reason = "the module's contract")]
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
        airport_tile_resolver_object_body(ro, tiles_scope);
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
    #[expect(unsafe_code, reason = "the object's own record")]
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
            // SAFETY: The caller's spec is live; a field-sized load.
            unsafe { (*ats).grf_prop.props.grffile }.cast(),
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
            airport_tile_resolver_object_body(&raw mut object.base, &raw const object.tiles_scope);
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
#[expect(unsafe_code, reason = "a C ABI export")]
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
#[expect(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn airport_tile_get_debug_id(
    tiles_scope: *const AirportTileScopeResolver,
) -> u32 {
    // SAFETY: The caller's contract.
    let ats = unsafe { (*tiles_scope).ats };
    // SAFETY: The caller's contract: the scope's spec is live.
    u32::from(unsafe { (*ats).grf_prop.props.local_id })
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
#[expect(unsafe_code, reason = "a field-sized load of a spec slot")]
pub(crate) fn animate_airport_tile(tile: TileIndex) {
    let s = runtime();
    let ats = AirportTileSpec::get_by_tile(tile, s);
    if ats.is_null() {
        return;
    }

    // SAFETY: The module's contract: a slot of the static array.
    let special_flags = unsafe { (*ats).animation_special_flags };
    AirportTileAnimationBase::animate_tile(
        ats,
        crate::station_map::station_get_by_tile(tile, s),
        tile,
        has_bit(special_flags, 0),
        0,
    );
}

/// [`animate_airport_tile`], for the C++ facade.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animate_airport(tile: u32) {
    animate_airport_tile(TileIndex::from_base(tile));
}

/// `DoTriggerAirportTileAnimation`: change the animation frame of the airport tile `tile` of
/// `st` when its spec listens to `trigger`; whether it does.
#[expect(unsafe_code, reason = "a field-sized load of a spec slot")]
fn do_trigger_airport_tile_animation(
    st: *mut Station,
    tile: TileIndex,
    trigger: AirportAnimationTrigger,
    random: u32,
    var18_extra: u32,
) -> bool {
    let ats = AirportTileSpec::get_by_tile(tile, runtime());
    // SAFETY: The module's contract: a slot of the static array; a field-sized load.
    if !unsafe { (*ats).animation.triggers }.test(trigger) {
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
#[expect(unsafe_code, reason = "a C ABI export")]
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
#[expect(unsafe_code, reason = "the spec's live file")]
#[expect(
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
    let commands = s.commands();
    let airport = (commands.airport_area)(st);
    // SAFETY: The binding addresses the live station's airport area; one field-sized load.
    if unsafe { ptr::addr_of!((*airport).tile).read() } == TileIndex::INVALID_TILE {
        return false;
    }

    let mut ret = true;
    let mut random = shared.random();
    let world = World::new(shared);
    let index = commands.index(st.cast());
    // SAFETY: As above; the loop's range is read where the original's range-for reads it.
    let area = unsafe { airport.read() };
    for tile in area.tiles(shared.map()) {
        // `TileBelongsToAirport`, then `GetByTile`'s `GetAirportGfx` through the tile's
        // proof: the window holds only the index comparison and the gfx load.
        let Some(airport_tile) = crate::station_base::airport_tile_of(&world, index, tile) else {
            continue;
        };

        let ats = airport_tile_spec_get_translated(airport_tile.station_gfx());
        // SAFETY: The module's contract: a slot of the static array; a field-sized load.
        let grffile = unsafe { (*ats).grf_prop.props.grffile };
        if grffile.is_null() {
            continue;
        }

        let mut var18_extra: u8 = 0;
        if is_valid_cargo_type(cargo_type) {
            // SAFETY: A spec with a GRF file has its live file.
            let grffile = unsafe { GRFFileRef::of(shared, grffile.cast()) };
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
#[expect(unsafe_code, reason = "a C ABI export")]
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
        spec: *const AirportTileSpec,
        obj: *mut Station,
        tile: TileIndex,
        _: i32,
    ) -> u16 {
        get_airport_tile_callback(
            callback,
            param1,
            param2,
            spec,
            obj,
            tile,
            RegisterSpan::EMPTY,
        )
    }
    #[expect(unsafe_code, reason = "a field-sized load of a live spec")]
    fn animation_speed(spec: *const AirportTileSpec) -> u8 {
        // SAFETY: The module's contract: the spec is live.
        unsafe { (*spec).animation.speed }
    }
    #[expect(unsafe_code, reason = "a field-sized load of a live spec")]
    fn animation_frames(spec: *const AirportTileSpec) -> u8 {
        // SAFETY: The module's contract: the spec is live.
        unsafe { (*spec).animation.frames }
    }
    #[expect(unsafe_code, reason = "a field-sized load of a live spec")]
    fn animation_status(
        spec: *const AirportTileSpec,
    ) -> crate::newgrf_animation_type::AnimationStatus {
        // SAFETY: The module's contract: the spec is live.
        unsafe { (*spec).animation.status }
    }
    #[expect(unsafe_code, reason = "a field-sized load of a live spec")]
    fn callback_mask(spec: *const AirportTileSpec) -> AirportTileCallbackMasks {
        // SAFETY: The module's contract: the spec is live.
        unsafe { (*spec).callback_mask }
    }
    #[expect(unsafe_code, reason = "a field-sized load of a live spec")]
    fn grffile(spec: *const AirportTileSpec) -> *const crate::newgrf::GRFFile {
        // SAFETY: The module's contract: the spec is live.
        unsafe { (*spec).grf_prop.props.grffile }.cast()
    }
    #[expect(unsafe_code, reason = "a field-sized load of a live spec")]
    fn grfid(spec: *const AirportTileSpec) -> u32 {
        // SAFETY: The module's contract: the spec is live.
        unsafe { (*spec).grf_prop.props.grfid }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "AirportTileTable" ["airport_spec"] => AirportTileTable { ti, gfx };
    "HangarTileTable" ["airport_spec"] => HangarTileTable { ti, dir, hangar_num };
    "OpenTTDAirportResolverServices" ["probe"] => Services {
        airport_psa,
        by_tile,
        dummy_fta,
        dummy_spec,
        existing_town,
        fta_heading,
        fta_position,
        get_station,
        layout,
        make_town,
        set_airport_psa,
        shared,
        storage,
        vehicles,
    };
}

/// `CanVehicleUseStation`, for the C++ facade, by engine.
///
/// # Safety
/// `s` is the installed airport table and `station` a live station.
#[expect(unsafe_code, reason = "the caller's airport table")]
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
#[expect(unsafe_code, reason = "the caller's airport table")]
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
#[expect(unsafe_code, reason = "the caller's airport table")]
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
impl ClassSpec for AirportSpec {
    type Index = AirportClassID;
    fn registry() -> *mut Registry<Self> {
        AIRPORT_REGISTRY.get()
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn class_index(spec: *const Self) -> AirportClassID {
        // SAFETY: The caller's contract.
        unsafe { (*spec).class_index }
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn set_index(spec: *mut Self, index: u16) {
        // SAFETY: The caller's contract.
        unsafe { (*spec).index = index };
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn local_id(spec: *const Self) -> u16 {
        // SAFETY: The caller's contract.
        unsafe { (*spec).grf_prop.props.local_id }
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn grfid(spec: *const Self) -> u32 {
        // SAFETY: The caller's contract.
        unsafe { (*spec).grf_prop.props.grfid }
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

/// The test fixture of the spec arrays: `GameState` is one process-wide cell without a lock
/// and tests run on parallel threads, so every test that reads or changes `AirportSpec::specs`
/// or `AirportTileSpec::tiles` installs them through [`fixture::Specs`], which holds one
/// process-wide lock and restores both arrays when dropped.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{AirportSpec, AirportTileSpec, SPECS, TILES};
    use crate::airport::{AirportTypes, NUM_AIRPORTTILES};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    static LOCK: Mutex<()> = Mutex::new(());

    /// `NUM_AIRPORTS` specs.
    type Airports = [AirportSpec; AirportTypes::NUM_AIRPORTS.to_underlying() as usize];
    /// `NUM_AIRPORTTILES` specs.
    type Tiles = [AirportTileSpec; NUM_AIRPORTTILES as usize];

    /// The installed arrays; their previous contents come back on drop.
    pub(crate) struct Specs {
        saved: Option<(Box<Airports>, Box<Tiles>)>,
        _lock: MutexGuard<'static, ()>,
    }
    #[expect(
        unsafe_code,
        reason = "swaps the process-wide statics under the fixture's lock"
    )]
    impl Specs {
        /// Install arrays of `AirportSpec{}` and `AirportTileSpec{}`, which the static storage
        /// holds before the first reset.
        pub(crate) fn install() -> Self {
            let lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
            let mut specs: Box<Airports> =
                vec![AirportSpec::DEFAULT; AirportTypes::NUM_AIRPORTS.to_underlying() as usize]
                    .into_boxed_slice()
                    .try_into()
                    .expect("NUM_AIRPORTS specs");
            let mut tiles: Box<Tiles> = vec![AirportTileSpec::DEFAULT; NUM_AIRPORTTILES as usize]
                .into_boxed_slice()
                .try_into()
                .expect("NUM_AIRPORTTILES specs");
            // SAFETY: The lock serializes every test access to the statics.
            unsafe {
                std::ptr::swap(SPECS.get(), &raw mut *specs);
                std::ptr::swap(TILES.get(), &raw mut *tiles);
            }
            let saved = (specs, tiles);
            Self {
                saved: Some(saved),
                _lock: lock,
            }
        }
    }
    #[expect(
        unsafe_code,
        reason = "restores the process-wide statics under the fixture's lock"
    )]
    impl Drop for Specs {
        fn drop(&mut self) {
            if let Some((specs, tiles)) = self.saved.take() {
                let (mut specs, mut tiles) = (specs, tiles);
                // SAFETY: As in `install`.
                unsafe {
                    std::ptr::swap(SPECS.get(), &raw mut *specs);
                    std::ptr::swap(TILES.get(), &raw mut *tiles);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AirportScopeResolver, AirportTileScopeResolver, AirportTileSpec, BaseStation, Services,
        Station,
    };
    use crate::newgrf::GrfSpecFeature;
    use crate::newgrf_callbacks::CallbackID;
    use crate::newgrf_spritegroup::ResolverObject;
    use crate::newgrf_storage::evidence_tests::fixture;
    use crate::newgrf_storage::{PersistentStorageArray, openttd_rust_storage256_get};
    use crate::station_map::StationGfx;
    use crate::tile_type::TileIndex;
    use std::cell::Cell;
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
        shell: *mut crate::newgrf_storage::PersistentStorage,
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
    static FAILED_ASSERTIONS: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn record_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED_ASSERTIONS.fetch_add(1, Ordering::SeqCst);
    }

    /// The tables the tests use: the command table answers `st->airport.tile` and
    /// `st->airport.type`, the shared table a file's GRFID and an empty badge list.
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
            ..crate::test_tables::SHARED
        }));
        Services {
            storage: &raw const fixture::STORAGE.0,
            airport_psa,
            set_airport_psa,
            ..Services::with_shared(shared)
        }
    }

    /// `AirportTileSpec::GetByTile`'s `Get(GetTranslatedAirportTileID(gfx))`
    /// (`newgrf_airporttiles.cpp`) from an airport tile's gfx, as `TriggerAirportAnimation`
    /// takes it: a gfx with no override gives `Get(gfx)`'s slot, a gfx overridden by another
    /// ID gives `Get(override)`'s, and a gfx whose override narrows to itself gives
    /// `Get(gfx)`'s.
    #[test]
    #[expect(unsafe_code, reason = "edits the installed tile slots")]
    fn a_tile_spec_is_looked_up_again_only_when_overridden() {
        let _specs = super::fixture::Specs::install();
        for gfx in 0..=u8::MAX {
            // SAFETY: The fixture's slots, which nothing else reaches under its lock.
            unsafe {
                (*AirportTileSpec::get(StationGfx::from_base(gfx)))
                    .grf_prop
                    .override_id = super::INVALID_AIRPORTTILE;
            }
        }
        // SAFETY: As above.
        unsafe {
            (*AirportTileSpec::get(StationGfx::from_base(40)))
                .grf_prop
                .override_id = 41;
            (*AirportTileSpec::get(StationGfx::from_base(42)))
                .grf_prop
                .override_id = 0x012A;
        }
        for (gfx, spec) in [(41, 41), (40, 41), (42, 42)] {
            let found = super::airport_tile_spec_get_translated(StationGfx::from_base(gfx));
            assert_eq!(
                found,
                AirportTileSpec::get(StationGfx::from_base(spec)).cast_const(),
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
    #[expect(unsafe_code, reason = "stand-in station and file in an isolated child")]
    fn store_psa_creates_the_storage_on_the_first_nonzero_value() {
        const NAME: &str =
            "newgrf_airport::tests::store_psa_creates_the_storage_on_the_first_nonzero_value";
        if crate::services_assert::isolate_test_check(NAME, record_assertion) {
            return;
        }
        let s = tables();
        let own = 0x3931_2345_u32;
        let record = crate::newgrf::GRFFile {
            grfid: own,
            ..crate::newgrf::GRFFile::new()
        };
        let file: *const crate::newgrf::GRFFile = &raw const record;
        let st: *mut Station = ptr::dangling_mut();
        let store = |st: *mut Station, file: *const crate::newgrf::GRFFile, pos, value| {
            let scope = AirportScopeResolver::new(TileIndex::INVALID_TILE, st, ptr::null(), 0);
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
    /// variable. A station passes it and reads the badge variable through the resolver's file,
    /// whose fourth badge the tile's empty list lacks; a null station ends at the native
    /// assertion.
    #[test]
    #[expect(unsafe_code, reason = "stand-in station and file in an isolated child")]
    fn tile_variable_asserts_its_station() {
        const NAME: &str = "newgrf_airport::tests::tile_variable_asserts_its_station";
        if crate::services_assert::isolate_test_exit(NAME) {
            return;
        }
        let s = tables();
        let record = crate::newgrf::GRFFile {
            grfid: 0x3931_2345,
            badge_list: crate::industrytype::NativeVec::from_vec(
                [1, 2, 3, 4]
                    .map(crate::newgrf_badge_type::BadgeID::from_base)
                    .to_vec(),
            ),
            ..crate::newgrf::GRFFile::new()
        };
        let ro = ResolverObject::new(&raw const record, CallbackID::CBID_NO_CALLBACK, 0, 0);
        let ats = AirportTileSpec::DEFAULT;
        let mut scope = AirportTileScopeResolver {
            st: ptr::dangling_mut(),
            airport_id: 0,
            tile: TileIndex::from_base(9),
            ats: &raw const ats,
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
        assert_eq!((value, available), (0, true));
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

    /// Every member of two airport specs, the layouts' and badges' elements included, without
    /// comparing where their buffers are.
    fn assert_airport_members(a: &super::AirportSpec, b: &super::AirportSpec, what: &str) {
        assert_eq!(a.class_index, b.class_index, "{what}");
        assert_eq!((a.index, a.fsm), (b.index, b.fsm), "{what}");
        assert_eq!(a.layouts.len(), b.layouts.len(), "{what}");
        for (x, y) in a.layouts.iter().zip(b.layouts.iter()) {
            assert_eq!(x.rotation, y.rotation, "{what}");
            let tiles = |l: &super::AirportTileLayout| -> Vec<(i16, i16, u8)> {
                l.tiles
                    .iter()
                    .map(|t| (t.ti.x, t.ti.y, t.gfx.base()))
                    .collect()
            };
            assert_eq!(tiles(x), tiles(y), "{what}");
        }
        assert_eq!(
            (a.depots.data, a.depots.len),
            (b.depots.data, b.depots.len),
            "{what}"
        );
        assert_eq!(
            (a.size_x, a.size_y, a.noise_level, a.catchment),
            (b.size_x, b.size_y, b.noise_level, b.catchment),
            "{what}"
        );
        assert_eq!(
            (a.min_year, a.max_year, a.name),
            (b.min_year, b.max_year, b.name),
            "{what}"
        );
        assert_eq!(
            (
                a.ttd_airport_type,
                a.preview_sprite,
                a.maintenance_cost,
                a.enabled
            ),
            (
                b.ttd_airport_type,
                b.preview_sprite,
                b.maintenance_cost,
                b.enabled
            ),
            "{what}"
        );
        assert_grf_prop(&a.grf_prop, &b.grf_prop, what);
        assert_eq!(a.badges.as_slice(), b.badges.as_slice(), "{what}");
    }

    /// Every member of two airport tile specs, the badges' elements included.
    fn assert_tile_members(a: &AirportTileSpec, b: &AirportTileSpec, what: &str) {
        assert_eq!(
            (
                a.animation.frames,
                a.animation.status,
                a.animation.speed,
                a.animation.triggers
            ),
            (
                b.animation.frames,
                b.animation.status,
                b.animation.speed,
                b.animation.triggers
            ),
            "{what}"
        );
        assert_eq!(
            (a.name, a.callback_mask),
            (b.name, b.callback_mask),
            "{what}"
        );
        assert_eq!(
            (a.animation_special_flags, a.enabled),
            (b.animation_special_flags, b.enabled),
            "{what}"
        );
        assert_grf_prop(&a.grf_prop, &b.grf_prop, what);
        assert_eq!(a.badges.as_slice(), b.badges.as_slice(), "{what}");
    }

    /// Every member of two `SubstituteGRFFileProps`.
    fn assert_grf_prop(
        a: &crate::industrytype::SubstituteProps,
        b: &crate::industrytype::SubstituteProps,
        what: &str,
    ) {
        assert_eq!(
            (a.local_id, a.grfid, a.grffile, a.spritegroups),
            (b.local_id, b.grfid, b.grffile, b.spritegroups),
            "{what}"
        );
        assert_eq!(
            (a.subst_id, a.override_id),
            (b.subst_id, b.override_id),
            "{what}"
        );
    }

    /// A layout of `rotation` with two tiles from `gfx`.
    fn two_tile_layout(
        rotation: crate::direction_type::Direction,
        gfx: u8,
    ) -> super::AirportTileLayout {
        use crate::map_type::TileIndexDiffC;
        super::AirportTileLayout {
            tiles: crate::industrytype::NativeVec::from_vec(vec![
                super::AirportTileTable {
                    ti: TileIndexDiffC { x: 0, y: 1 },
                    gfx: StationGfx::from_base(gfx),
                },
                super::AirportTileTable {
                    ti: TileIndexDiffC { x: -1, y: 2 },
                    gfx: StationGfx::from_base(gfx.wrapping_add(1)),
                },
            ]),
            rotation,
        }
    }

    /// A badge list of `ids`.
    fn badge_list(
        ids: &[u32],
    ) -> crate::industrytype::NativeVec<crate::newgrf_badge_type::BadgeID> {
        crate::industrytype::NativeVec::from_vec(
            ids.iter()
                .copied()
                .map(crate::newgrf_badge_type::BadgeID::from_base)
                .collect(),
        )
    }

    /// Default tables of the full `NEW_AIRPORT_OFFSET` and `NEW_AIRPORTTILE_OFFSET` entries, two
    /// entries of each distinct and populated.
    fn reset_default_tables() -> (Vec<super::AirportSpec>, Vec<AirportTileSpec>) {
        use super::AirportSpec;
        use crate::airport::{AirportTypes, NEW_AIRPORTTILE_OFFSET};
        use crate::direction_type::Direction;
        use crate::industrytype::NativeVec;
        use crate::station_type::AirportAnimationTriggers;
        let offset = usize::from(AirportTypes::NEW_AIRPORT_OFFSET.to_underlying());
        let mut origin = vec![AirportSpec::DEFAULT; offset];
        origin[0] = AirportSpec {
            layouts: NativeVec::from_vec(vec![
                two_tile_layout(Direction::DIR_E, 3),
                two_tile_layout(Direction::DIR_N, 9),
            ]),
            size_x: 3,
            size_y: 4,
            catchment: 5,
            noise_level: 6,
            enabled: true,
            badges: badge_list(&[7]),
            ..AirportSpec::DEFAULT
        };
        origin[offset - 1] = AirportSpec {
            layouts: NativeVec::from_vec(vec![two_tile_layout(Direction::DIR_W, 20)]),
            maintenance_cost: 99,
            badges: badge_list(&[1, 2]),
            ..AirportSpec::DEFAULT
        };
        let mut origin_tiles = vec![AirportTileSpec::DEFAULT; usize::from(NEW_AIRPORTTILE_OFFSET)];
        origin_tiles[0].animation.frames = 19;
        origin_tiles[0].badges = badge_list(&[4]);
        origin_tiles[0].enabled = true;
        let last = usize::from(NEW_AIRPORTTILE_OFFSET) - 1;
        origin_tiles[last].animation.triggers = AirportAnimationTriggers::from_base(3);
        origin_tiles[last].animation_special_flags = 1;
        (origin, origin_tiles)
    }

    /// The undefined slots after a reset hold the original's `AirportSpec{}` and
    /// `AirportTileSpec{}`, written out member by member.
    fn assert_undefined_slots(slot: &super::AirportSpec, tile: &AirportTileSpec) {
        // `AirportSpec{}`: every member zero or empty, and `SubstituteGRFFileProps()`, both IDs 0.
        assert_eq!(
            (slot.class_index.to_underlying(), slot.index, slot.fsm),
            (0, 0, ptr::null())
        );
        assert_eq!(
            (slot.layouts.len(), slot.depots.len, slot.badges.len()),
            (0, 0, 0)
        );
        assert_eq!(
            (
                slot.size_x,
                slot.size_y,
                slot.noise_level,
                slot.catchment,
                slot.maintenance_cost
            ),
            (0, 0, 0, 0, 0)
        );
        assert_eq!(
            (
                slot.min_year.base(),
                slot.max_year.base(),
                slot.name.base(),
                slot.preview_sprite
            ),
            (0, 0, 0, 0)
        );
        assert_eq!(
            (slot.ttd_airport_type.to_underlying(), slot.enabled),
            (0, false)
        );
        let undefined_props = |p: &crate::industrytype::SubstituteProps| {
            assert_eq!((p.local_id, p.grfid, p.grffile), (0, 0, ptr::null()));
            assert!(p.spritegroups.iter().all(|g| g.is_null()));
            assert_eq!((p.subst_id, p.override_id), (0, 0));
        };
        undefined_props(&slot.grf_prop);
        // `AirportTileSpec{}`: `AnimationInfo`'s defaults, and every other member zero or empty.
        assert_eq!(
            (tile.animation.frames, tile.animation.triggers),
            (0, crate::station_type::AirportAnimationTriggers::EMPTY)
        );
        assert_eq!(
            (
                tile.name.base(),
                tile.callback_mask,
                tile.animation_special_flags,
                tile.enabled
            ),
            (0, super::AirportTileCallbackMasks::from_base(0), 0, false)
        );
        assert_eq!(tile.badges.len(), 0);
        undefined_props(&tile.grf_prop);
    }

    /// `AirportSpec::ResetAirports` and `AirportTileSpec::ResetAirportTiles`
    /// (`newgrf_airport.cpp`, `newgrf_airporttiles.cpp`): `std::copy` of the default tables,
    /// `std::fill` of the rest with `AirportSpec{}` and `AirportTileSpec{}`, then
    /// `ResetOverride` of each live manager. A slot past each offset that held a defined spec
    /// with a layout and a badge equals the default record member by member (speed 2 and
    /// `NoAnimation` for the tile); each default slot holds its table entry's members, its
    /// layouts and their tiles in buffers of its own, as an element copy makes them; and each
    /// manager's override is gone. The consoles read published and default slots only.
    #[test]
    #[expect(unsafe_code, reason = "the installed slots and the live managers")]
    fn resets_copy_the_defaults_and_clear_the_rest() {
        use super::AirportSpec;
        use crate::airport::{AirportTypes, NEW_AIRPORTTILE_OFFSET, NUM_AIRPORTTILES};
        use crate::direction_type::Direction;
        use crate::industrytype::NativeVec;
        use crate::newgrf_animation_type::AnimationStatus;
        use crate::override_manager::{self, OverrideManagerBase};

        let _specs = super::fixture::Specs::install();
        let offset = AirportTypes::NEW_AIRPORT_OFFSET.to_underlying();
        let invalid = u16::from(AirportTypes::AT_INVALID.to_underlying());
        let mut airports = OverrideManagerBase::new(
            u16::from(offset),
            u16::from(AirportTypes::NUM_AIRPORTS.to_underlying()),
            invalid,
        );
        let mut tiles = OverrideManagerBase::new(
            u16::from(NEW_AIRPORTTILE_OFFSET),
            NUM_AIRPORTTILES,
            super::INVALID_AIRPORTTILE,
        );
        airports.add(5, 0x4142_4344, 3);
        tiles.add(9, 0x4142_4344, 7);
        assert_eq!(
            (airports.entity_overrides(3), tiles.entity_overrides(7)),
            (5, 9)
        );
        let (old_airports, old_tiles) = (
            override_manager::airport_mngr(),
            override_manager::airporttile_mngr(),
        );
        override_manager::openttd_rust_airport_register_manager(&raw mut airports);
        override_manager::openttd_rust_airport_tile_register_manager(&raw mut tiles);

        let (origin, origin_tiles) = reset_default_tables();
        let defined = 20;
        let defined_tile = StationGfx::from_base(100);
        // SAFETY: The fixture's slots, which nothing else reaches under its lock.
        unsafe {
            *AirportSpec::get_without_override(defined) = AirportSpec {
                layouts: NativeVec::from_vec(vec![two_tile_layout(Direction::DIR_S, 40)]),
                enabled: true,
                badges: badge_list(&[9]),
                ..AirportSpec::DEFAULT
            };
            (*AirportTileSpec::get(defined_tile)).badges = badge_list(&[8]);
            (*AirportTileSpec::get(defined_tile)).animation.speed = 0;
        }

        let s = crate::airport_definitions::Services {
            origin: origin.as_ptr(),
            origin_tiles: origin_tiles.as_ptr(),
        };
        // SAFETY: The table's default tables hold the full offsets of live specs.
        unsafe {
            crate::airport_definitions::reset_airports(&raw const s);
            crate::airport_definitions::reset_airport_tiles(&raw const s);
        }

        // SAFETY: The fixture's slots, read under its lock with no call in between.
        let (slot, tile) = unsafe {
            (
                &*AirportSpec::get_without_override(defined),
                &*AirportTileSpec::get(defined_tile),
            )
        };
        assert_undefined_slots(slot, tile);
        assert_eq!(
            (tile.animation.speed, tile.animation.status),
            (2, AnimationStatus::NoAnimation)
        );
        for (id, entry) in origin.iter().enumerate() {
            // SAFETY: As above.
            let slot = unsafe {
                &*AirportSpec::get_without_override(u8::try_from(id).expect("an airport"))
            };
            assert_airport_members(slot, entry, "default airport slot");
            if !entry.layouts.is_empty() {
                assert_ne!(slot.layouts.as_mut_ptr(), entry.layouts.as_mut_ptr());
                for (x, y) in slot.layouts.iter().zip(entry.layouts.iter()) {
                    assert_ne!(x.tiles.as_mut_ptr(), y.tiles.as_mut_ptr());
                }
            }
        }
        for (gfx, entry) in origin_tiles.iter().enumerate() {
            // SAFETY: As above.
            let slot = unsafe {
                &*AirportTileSpec::get(StationGfx::from_base(u8::try_from(gfx).expect("a gfx")))
            };
            assert_tile_members(slot, entry, "default tile slot");
        }
        assert_eq!(
            (airports.entity_overrides(3), airports.grfid_overrides(3)),
            (invalid, 0)
        );
        assert_eq!(
            (tiles.entity_overrides(7), tiles.grfid_overrides(7)),
            (super::INVALID_AIRPORTTILE, 0)
        );

        override_manager::openttd_rust_airport_register_manager(old_airports);
        override_manager::openttd_rust_airport_tile_register_manager(old_tiles);
    }
}
