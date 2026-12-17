/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The cargo registry: the globals of `cargotype.cpp` and the bodies over `CargoSpec::array`
//! from `cargotype.cpp`, `newgrf_cargo.cpp`, `newgrf.cpp`, `newgrf/newgrf_act0_cargo.cpp`
//! and `town_cmd.cpp`.
//!
//! The specs stay in C++'s `CargoSpec::array` and the files in `_grf_files`; both are read
//! through their handles ([`CargoSpecRef`], [`GRFFileRef`]). The registry's state is
//! process-wide. It is reset and rebuilt only by `NewGRF` loading and language loading, which
//! run outside the game loop and command execution. C++ reads the two masks, the sort order
//! and the three label tables in place, and the sorted lists through spans this module
//! publishes after each change. No borrow of the state lasts across a service call.
use crate::bitmath_func::{clr_bit64, set_bit64};
use crate::cargo_type::{CargoLabel, CargoType, CargoTypes};
use crate::cargotype::{
    CargoClass, CargoSpec, CargoSpecRef, TownAcceptanceEffect, TownProductionEffect,
    cargo_spec_get, iterate,
};
use crate::game_state::GameState;
use crate::gfx_type::SpriteID;
use crate::landscape_type::{LandscapeType, NUM_LANDSCAPE};
use crate::newgrf::{GRFFile, GRFFileRef};
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_spritegroup::{
    RegisterSpan, ResolverClass, ResolverObject, ResolverScopes, SpriteGroup,
};
use crate::services_assert::native_assert;
use crate::table::strings::{
    STR_NEWGRF_INVALID_CARGO, STR_NEWGRF_INVALID_CARGO_ABBREV, STR_NEWGRF_INVALID_CARGO_QUANTITY,
};
use std::{collections::BTreeMap, ffi::c_void, ptr};

type Handle = *const c_void;

/// `std::span<const CargoLabel>`: a cargo translation table, live while its owner is
/// unchanged (a `GRFFile`'s `cargo_list`, or one of the registry's two label tables).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Labels {
    pub(crate) data: *const CargoLabel,
    pub(crate) size: usize,
}

impl Labels {
    /// `std::span::empty`.
    pub(crate) const fn is_empty(&self) -> bool {
        self.size == 0
    }

    /// The labels, borrowed for a search with no call in between.
    #[allow(
        unsafe_code,
        reason = "the span's live labels; an empty span may carry a null pointer"
    )]
    pub(crate) fn as_slice(&self) -> &[CargoLabel] {
        if self.size == 0 {
            &[]
        } else {
            // SAFETY: A span holds `size` live labels until its owner changes, and the
            // returned slice borrows the span for a search that makes no call.
            unsafe { std::slice::from_raw_parts(self.data, self.size) }
        }
    }
}

/// The cargo registry table: the `CargoSpec` members Rust reads and writes, the C++ bodies
/// over the default cargo table, the sorted-list spans GUI code reads, and the members of a
/// `ResultSpriteGroup`.
#[repr(C)]
pub struct Services {
    /// The shared table.
    pub(crate) shared: *const crate::services::Services,

    /// `CargoSpec::Get`, with its native index assertion.
    pub(crate) spec: extern "C" fn(u8) -> *const CargoSpec,
    /// `*insert = std::visit(visitor{}, _default_climate_cargo[l][slot])` (`SetupCargoForClimate`),
    /// with the visitor's `NOT_REACHED`.
    pub(crate) copy_default_cargo: extern "C" fn(*mut CargoSpec, u8, u8),
    /// `std::fill(insert, std::end(CargoSpec::array), CargoSpec{})` from slot `first`.
    fill_default: extern "C" fn(u8),

    /// `CargoSpec::bitnum`.
    pub(crate) bitnum: extern "C" fn(*const CargoSpec) -> u8,
    /// `CargoSpec::callback_mask`.
    pub(crate) callback_mask: extern "C" fn(*const CargoSpec) -> u8,
    /// `CargoSpec::classes`.
    pub(crate) classes: extern "C" fn(*const CargoSpec) -> u16,
    /// `CargoSpec::current_payment`.
    pub(crate) current_payment: extern "C" fn(*const CargoSpec) -> i64,
    /// `CargoSpec::grffile`.
    pub(crate) grffile: extern "C" fn(*const CargoSpec) -> *const GRFFile,
    /// `CargoSpec::group`.
    pub(crate) group: extern "C" fn(*const CargoSpec) -> *const SpriteGroup,
    /// `CargoSpec::Index`.
    pub(crate) index: extern "C" fn(*const CargoSpec) -> u8,
    /// `CargoSpec::initial_payment`.
    pub(crate) initial_payment: extern "C" fn(*const CargoSpec) -> i32,
    /// `CargoSpec::label`.
    pub(crate) label: extern "C" fn(*const CargoSpec) -> u32,
    /// `CargoSpec::multiplier`.
    pub(crate) multiplier: extern "C" fn(*const CargoSpec) -> u16,
    /// `CargoSpec::town_acceptance_effect`.
    pub(crate) town_acceptance_effect: extern "C" fn(*const CargoSpec) -> u8,
    /// `CargoSpec::town_production_effect`.
    pub(crate) town_production_effect: extern "C" fn(*const CargoSpec) -> u8,
    /// `CargoSpec::town_production_multiplier`.
    pub(crate) town_production_multiplier: extern "C" fn(*const CargoSpec) -> u16,
    /// The address of `CargoSpec::transit_periods`, whose two bytes the reader loads.
    pub(crate) transit_periods: extern "C" fn(*const CargoSpec) -> *const [u8; 2],
    /// `CargoSpec::weight`.
    pub(crate) weight: extern "C" fn(*const CargoSpec) -> u8,

    /// Store `CargoSpec::abbrev`.
    pub(crate) set_abbrev: extern "C" fn(*mut CargoSpec, u32),
    /// Store `CargoSpec::bitnum`.
    pub(crate) set_bitnum: extern "C" fn(*mut CargoSpec, u8),
    /// Store `CargoSpec::callback_mask`.
    pub(crate) set_callback_mask: extern "C" fn(*mut CargoSpec, u8),
    /// Store `CargoSpec::classes`.
    pub(crate) set_classes: extern "C" fn(*mut CargoSpec, u16),
    /// Store `CargoSpec::current_payment`.
    pub(crate) set_current_payment: extern "C" fn(*mut CargoSpec, i64),
    /// Store `CargoSpec::grffile`.
    pub(crate) set_grffile: extern "C" fn(*mut CargoSpec, *const GRFFile),
    /// Store `CargoSpec::group`.
    pub(crate) set_group:
        extern "C" fn(*mut CargoSpec, *const crate::newgrf_spritegroup::SpriteGroup),
    /// Store `CargoSpec::initial_payment`.
    pub(crate) set_initial_payment: extern "C" fn(*mut CargoSpec, i32),
    /// Store `CargoSpec::is_freight`.
    pub(crate) set_is_freight: extern "C" fn(*mut CargoSpec, bool),
    /// Store `CargoSpec::label`.
    pub(crate) set_label: extern "C" fn(*mut CargoSpec, u32),
    /// Store `CargoSpec::legend_colour`.
    pub(crate) set_legend_colour: extern "C" fn(*mut CargoSpec, u8),
    /// Store `CargoSpec::multiplier`.
    pub(crate) set_multiplier: extern "C" fn(*mut CargoSpec, u16),
    /// Store `CargoSpec::name`.
    pub(crate) set_name: extern "C" fn(*mut CargoSpec, u32),
    /// Store `CargoSpec::name_single`.
    pub(crate) set_name_single: extern "C" fn(*mut CargoSpec, u32),
    /// Store `CargoSpec::quantifier`.
    pub(crate) set_quantifier: extern "C" fn(*mut CargoSpec, u32),
    /// Store `CargoSpec::rating_colour`.
    pub(crate) set_rating_colour: extern "C" fn(*mut CargoSpec, u8),
    /// Store `CargoSpec::sprite`.
    pub(crate) set_sprite: extern "C" fn(*mut CargoSpec, u32),
    /// Store `CargoSpec::town_acceptance_effect`.
    pub(crate) set_town_acceptance_effect: extern "C" fn(*mut CargoSpec, u8),
    /// Store `CargoSpec::town_production_effect`.
    pub(crate) set_town_production_effect: extern "C" fn(*mut CargoSpec, u8),
    /// Store `CargoSpec::town_production_multiplier`.
    pub(crate) set_town_production_multiplier: extern "C" fn(*mut CargoSpec, u16),
    /// Store `CargoSpec::transit_periods[index]`.
    pub(crate) set_transit_periods: extern "C" fn(*mut CargoSpec, usize, u8),
    /// Store `CargoSpec::units_volume`.
    pub(crate) set_units_volume: extern "C" fn(*mut CargoSpec, u32),
    /// Store `CargoSpec::weight`.
    pub(crate) set_weight: extern "C" fn(*mut CargoSpec, u8),

    /// Store the span `_sorted_cargo_specs`.
    set_sorted_cargo_specs: extern "C" fn(*mut *const CargoSpec, usize),
    /// Store the span `_sorted_standard_cargo_specs`.
    set_sorted_standard_cargo_specs: extern "C" fn(*mut *const CargoSpec, usize),
    /// Store the span `CargoSpec::town_production_cargoes[tpe]`.
    set_town_production_cargoes: extern "C" fn(u8, *mut *const CargoSpec, usize),
    /// `std::sort(..., &CargoSpecClassSorter)`, whose names are compared by `GetString`.
    sort: extern "C" fn(*mut *const CargoSpec, usize),

    /// `ResultSpriteGroup::num_sprites`.
    num_sprites: extern "C" fn(*const SpriteGroup) -> u8,
    /// `ResultSpriteGroup::sprite`.
    sprite: extern "C" fn(*const SpriteGroup) -> u32,
}

/// Test-only table for `crate::test_tables`; its private fields keep it in this module.
#[cfg(test)]
pub(crate) const TEST_TABLE: Services = Services {
    shared: std::ptr::null(),

    spec: crate::test_tables::unreachable1,
    copy_default_cargo: crate::test_tables::unreachable3,
    fill_default: crate::test_tables::unreachable1,

    bitnum: crate::test_tables::unreachable1,
    callback_mask: crate::test_tables::unreachable1,
    classes: crate::test_tables::unreachable1,
    current_payment: crate::test_tables::unreachable1,
    grffile: crate::test_tables::unreachable1,
    group: crate::test_tables::unreachable1,
    index: crate::test_tables::unreachable1,
    initial_payment: crate::test_tables::unreachable1,
    label: crate::test_tables::unreachable1,
    multiplier: crate::test_tables::unreachable1,
    town_acceptance_effect: crate::test_tables::unreachable1,
    town_production_effect: crate::test_tables::unreachable1,
    town_production_multiplier: crate::test_tables::unreachable1,
    transit_periods: crate::test_tables::unreachable1,
    weight: crate::test_tables::unreachable1,

    set_abbrev: crate::test_tables::unreachable2,
    set_bitnum: crate::test_tables::unreachable2,
    set_callback_mask: crate::test_tables::unreachable2,
    set_classes: crate::test_tables::unreachable2,
    set_current_payment: crate::test_tables::unreachable2,
    set_grffile: crate::test_tables::unreachable2,
    set_group: crate::test_tables::unreachable2,
    set_initial_payment: crate::test_tables::unreachable2,
    set_is_freight: crate::test_tables::unreachable2,
    set_label: crate::test_tables::unreachable2,
    set_legend_colour: crate::test_tables::unreachable2,
    set_multiplier: crate::test_tables::unreachable2,
    set_name: crate::test_tables::unreachable2,
    set_name_single: crate::test_tables::unreachable2,
    set_quantifier: crate::test_tables::unreachable2,
    set_rating_colour: crate::test_tables::unreachable2,
    set_sprite: crate::test_tables::unreachable2,
    set_town_acceptance_effect: crate::test_tables::unreachable2,
    set_town_production_effect: crate::test_tables::unreachable2,
    set_town_production_multiplier: crate::test_tables::unreachable2,
    set_transit_periods: crate::test_tables::unreachable3,
    set_units_volume: crate::test_tables::unreachable2,
    set_weight: crate::test_tables::unreachable2,

    set_sorted_cargo_specs: crate::test_tables::unreachable2,
    set_sorted_standard_cargo_specs: crate::test_tables::unreachable2,
    set_town_production_cargoes: crate::test_tables::unreachable3,
    sort: crate::test_tables::unreachable2,

    num_sprites: crate::test_tables::unreachable1,
    sprite: crate::test_tables::unreachable1,
};

/// The globals of `cargotype.cpp` that C++ reads in place, under their names. They are reached
/// only through [`Global`] places, never through a borrow, so the references and spans C++
/// keeps, and the label spans Rust hands out, stay valid.
struct Globals {
    /// Bitmask of cargo types available. This includes phony cargoes like regearing cargoes.
    cargo_mask: CargoTypes,
    /// Bitmask of real cargo types available. Phony cargoes like regearing cargoes are
    /// excluded.
    standard_cargo_mask: CargoTypes,
    /// Default cargo translation for up to version 7 `NewGRF`s.
    /// This maps the original 12 cargo slots to their original label. If a climate dependent
    /// cargo is not present it will map to `CT_INVALID`. For default cargoes this ends up as a
    /// 1:1 mapping via climate slot -> label -> cargo type.
    climate_dependent_cargo_labels: [CargoLabel; 12],
    /// Default cargo translation for version 8+ `NewGRF`s.
    /// This maps the 32 "bitnum" cargo slots to their original label. If a bitnum is not
    /// present it will map to `CT_INVALID`.
    climate_independent_cargo_labels: [CargoLabel; 32],
    /// Sort order of cargoes by cargo type.
    sorted_cargo_types: [u8; CargoType::NUM_CARGO.base() as usize],
}

static GLOBALS: GameState<Globals> = GameState::new(Globals {
    cargo_mask: CargoTypes::from_base(0),
    standard_cargo_mask: CargoTypes::from_base(0),
    climate_dependent_cargo_labels: [CargoLabel::from_base(0); 12],
    climate_independent_cargo_labels: [CargoLabel::from_base(0); 32],
    sorted_cargo_types: [0; CargoType::NUM_CARGO.base() as usize],
});

/// One published global, or one element of it: a field-sized place derived from the static's
/// own pointer, read and written by raw loads and stores.
#[derive(Clone, Copy)]
struct Global<T>(*mut T);

/// The [`Global`] of the field `$field`, of type `$ty`.
macro_rules! global {
    ($field:ident: $ty:ty) => {
        Global::<$ty>(
            GLOBALS
                .get()
                .wrapping_byte_add(std::mem::offset_of!(Globals, $field))
                .cast(),
        )
    };
}

impl<T: Copy> Global<T> {
    /// A field-sized load.
    #[allow(unsafe_code, reason = "a field-sized load of a published global")]
    fn load(self) -> T {
        // SAFETY: The place is a field, or an element below its length, of the static, which
        // no borrow covers; the game state is serialized.
        unsafe { self.0.read() }
    }

    /// A field-sized store.
    #[allow(unsafe_code, reason = "a field-sized store to a published global")]
    fn store(self, value: T) {
        // SAFETY: As for `load`.
        unsafe { self.0.write(value) }
    }
}

impl<E: Copy, const N: usize> Global<[E; N]> {
    /// `operator[]`, unchecked as the original's `std::array` is.
    fn at(self, index: usize) -> Global<E> {
        Global(self.0.cast::<E>().wrapping_add(index))
    }

    /// `fill(value)`.
    fn fill(self, value: E) {
        for index in 0..N {
            self.at(index).store(value);
        }
    }
}

impl<const N: usize> Global<[CargoLabel; N]> {
    /// The table as a span.
    fn labels(self) -> Labels {
        Labels {
            data: self.0.cast_const().cast(),
            size: N,
        }
    }
}

/// `SetBit` on a published mask.
fn set_mask_bit(mask: Global<CargoTypes>, bit: CargoType) {
    let mut value = mask.load().base();
    set_bit64(&mut value, bit.base());
    mask.store(CargoTypes::from_base(value));
}

/// The registry state C++ does not read in place, with the table the last setup or sort
/// installed. The sorted lists' buffers are published to C++ as spans after each change.
struct Registry {
    services: *const Services,
    /// List of default cargo labels, used when setting up cargo types for default vehicles.
    /// This is done by label so that a cargo label can be redefined in a different slot.
    default_cargo_labels: Vec<CargoLabel>,
    /// `CargoSpec::label_map`.
    label_map: BTreeMap<CargoLabel, CargoType>,
    /// Cargo specifications sorted alphabetically by name.
    sorted_cargo_specs: Vec<*const CargoSpec>,
    /// List of cargo specs for each Town Product Effect.
    town_production_cargoes:
        [Vec<*const CargoSpec>; TownProductionEffect::NUM_TPE.to_underlying() as usize],
}

static REGISTRY: GameState<Registry> = GameState::new(Registry {
    services: ptr::null(),
    default_cargo_labels: Vec::new(),
    label_map: BTreeMap::new(),
    sorted_cargo_specs: Vec::new(),
    town_production_cargoes: [const { Vec::new() };
        TownProductionEffect::NUM_TPE.to_underlying() as usize],
});

/// Run `f` on the registry state. `f` makes no service call, so no other borrow of the
/// state can begin while it runs.
#[allow(
    unsafe_code,
    reason = "the process-wide registry, borrowed for one closure that makes no call"
)]
fn with_registry<R>(f: impl FnOnce(&mut Registry) -> R) -> R {
    // SAFETY: The state is reset only by serialized loading, no pointer into it is published
    // (the sorted lists publish their heap buffers), and the borrow ends before any service
    // call.
    f(unsafe { &mut *REGISTRY.get() })
}

/// The table the last setup or sort installed.
#[allow(unsafe_code, reason = "the installed process-lifetime table")]
pub(crate) fn services() -> &'static Services {
    let s = with_registry(|r| r.services);
    // SAFETY: Setup and sort install the process-lifetime table before any reader runs.
    unsafe { &*s }
}

impl Services {
    /// The shared table.
    #[allow(unsafe_code, reason = "one borrow of the process-lifetime table")]
    fn shared(&self) -> &crate::services::Services {
        // SAFETY: Both tables are process-lifetime.
        unsafe { &*self.shared }
    }
}

/// The handle of a file an FFI entry receives: `_cur_gps.grffile`, or a
/// spec's or resolver's `grffile`, which the original dereferences unchecked.
#[allow(unsafe_code, reason = "the caller's live file")]
fn grf_file(file: Handle) -> GRFFileRef<'static> {
    // SAFETY: Each FFI entry receives a live `GRFFile` (its callers'
    // contract), as the original's dereference requires.
    unsafe { GRFFileRef::of(services().shared(), file.cast()) }
}

#[allow(unsafe_code, reason = "export; C++ binds a reference to the global")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_mask() -> *mut u64 {
    global!(cargo_mask: CargoTypes).0.cast()
}

#[allow(unsafe_code, reason = "export; C++ binds a reference to the global")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_standard_cargo_mask() -> *mut u64 {
    global!(standard_cargo_mask: CargoTypes).0.cast()
}

/// `_cargo_mask`: bitmask of cargo types available. This includes phony cargoes like
/// regearing cargoes. One field-sized load.
pub(crate) fn cargo_mask() -> CargoTypes {
    global!(cargo_mask: CargoTypes).load()
}

/// `_standard_cargo_mask`: bitmask of real cargo types available. Phony cargoes like
/// regearing cargoes are excluded. One field-sized load.
pub(crate) fn standard_cargo_mask() -> CargoTypes {
    global!(standard_cargo_mask: CargoTypes).load()
}

#[allow(unsafe_code, reason = "export; C++ binds a span to the global")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_reverse() -> *mut u8 {
    global!(sorted_cargo_types: [u8; CargoType::NUM_CARGO.base() as usize])
        .0
        .cast()
}

/// `SetupCargoForClimate`: set up the default cargo types for the given landscape type.
pub(crate) fn setup_cargo_for_climate(s: &'static Services, l: LandscapeType) {
    native_assert!(l.to_underlying() < NUM_LANDSCAPE);

    with_registry(|r| r.services = s);
    global!(cargo_mask: CargoTypes).store(CargoTypes::from_base(0));
    with_registry(|r| r.default_cargo_labels.clear());
    global!(climate_dependent_cargo_labels: [CargoLabel; 12]).fill(CargoLabel::CT_INVALID);
    global!(climate_independent_cargo_labels: [CargoLabel; 32]).fill(CargoLabel::CT_INVALID);

    // Copy from default cargo by label or index.
    let mut insert = 0;
    while insert < CargoType::NUM_ORIGINAL_CARGO.base() {
        let cs = cargo_spec_get(s, CargoType::from_base(insert));
        // `*insert = std::visit(visitor{}, cl)`; the table's binding holds the visitor.
        cs.copy_default_cargo(l, insert);

        if cs.is_valid() {
            let index = cs.index();
            let label = cs.label();
            let bitnum = cs.bitnum();
            set_mask_bit(global!(cargo_mask: CargoTypes), index);
            with_registry(|r| r.default_cargo_labels.push(label));
            global!(climate_dependent_cargo_labels: [CargoLabel; 12])
                .at(usize::from(index.base()))
                .store(label);
            global!(climate_independent_cargo_labels: [CargoLabel; 32])
                .at(usize::from(bitnum))
                .store(label);
        }
        insert += 1;
    }

    // Reset and disable remaining cargo types.
    (s.fill_default)(insert);

    build_cargo_label_map();
}

#[allow(unsafe_code, reason = "export and the caller's process-lifetime table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_cargo_setup(s: *const Services, climate: u8) {
    // SAFETY: The caller passes the process-lifetime table.
    setup_cargo_for_climate(unsafe { &*s }, LandscapeType::from_underlying(climate));
}

/// `GetClimateDependentCargoTranslationTable`: get default climate-dependent cargo
/// translation table for a `NewGRF`, used if the `NewGRF` does not provide its own.
pub(crate) fn get_climate_dependent_cargo_translation_table() -> Labels {
    global!(climate_dependent_cargo_labels: [CargoLabel; 12]).labels()
}

#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_climate_labels() -> Labels {
    get_climate_dependent_cargo_translation_table()
}

/// `GetClimateIndependentCargoTranslationTable`: get default climate-independent cargo
/// translation table for a `NewGRF`, used if the `NewGRF` does not provide its own.
pub(crate) fn get_climate_independent_cargo_translation_table() -> Labels {
    global!(climate_independent_cargo_labels: [CargoLabel; 32]).labels()
}

/// `BuildCargoLabelMap`: build cargo label map.
/// This is called multiple times during `NewGRF` initialization as cargos are defined, so
/// that `TranslateRefitMask()` and `GetCargoTranslation()`, also used during initialization,
/// get the correct information.
pub(crate) fn build_cargo_label_map() {
    with_registry(|r| r.label_map.clear());
    let s = services();
    for index in 0..CargoType::NUM_CARGO.base() {
        let cs = cargo_spec_get(s, CargoType::from_base(index));
        // During initialization, CargoSpec can be marked valid before the label has been set.
        if !cs.is_valid() {
            continue;
        }
        let label = cs.label();
        // `CargoLabel{}`.
        if label == CargoLabel::from_base(0) || label == CargoLabel::CT_INVALID {
            continue;
        }
        // Label already exists, don't add again.
        if with_registry(|r| r.label_map.contains_key(&label)) {
            continue;
        }

        let index = cs.index();
        with_registry(|r| r.label_map.insert(label, index));
    }
}

#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_labels_rebuild() {
    build_cargo_label_map();
}

/// `SetBit(_cargo_mask, cargo)`.
pub(crate) fn cargo_mask_set_bit(cargo: CargoType) {
    set_mask_bit(global!(cargo_mask: CargoTypes), cargo);
}

/// `ClrBit(_cargo_mask, cargo)`.
pub(crate) fn cargo_mask_clr_bit(cargo: CargoType) {
    let mask = global!(cargo_mask: CargoTypes);
    let mut value = mask.load().base();
    clr_bit64(&mut value, cargo.base());
    mask.store(CargoTypes::from_base(value));
}

/// `GetCargoTypeByLabel`: get the cargo type of `label`, or `INVALID_CARGO`.
pub(crate) fn get_cargo_type_by_label(label: CargoLabel) -> CargoType {
    with_registry(|r| {
        r.label_map
            .get(&label)
            .copied()
            .unwrap_or(CargoType::INVALID_CARGO)
    })
}

#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_by_label(label: u32) -> u8 {
    get_cargo_type_by_label(CargoLabel::from_base(label)).base()
}

/// `IsDefaultCargo`: test if a cargo is a default cargo type.
pub(crate) fn is_default_cargo(cargo_type: CargoType) -> bool {
    let cs = cargo_spec_get(services(), cargo_type);
    if !cs.is_valid() {
        return false;
    }

    let label = cs.label();
    with_registry(|r| r.default_cargo_labels.contains(&label))
}

#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_is_default_abi(cargo: u8) -> u8 {
    u8::from(is_default_cargo(CargoType::from_base(cargo)))
}

/// `CargoSpec::town_production_cargoes[tpe]`: the cargo specs of one town production effect.
/// Each call reads the list again, so no borrow of the registry lasts across a caller's
/// random draw or callback.
#[derive(Clone, Copy)]
pub(crate) struct TownProductionCargoes {
    tpe: TownProductionEffect,
}

/// `CargoSpec::town_production_cargoes[tpe]`.
pub(crate) fn town_production_cargoes(tpe: TownProductionEffect) -> TownProductionCargoes {
    TownProductionCargoes { tpe }
}

impl TownProductionCargoes {
    /// `size()`.
    pub(crate) fn len(self) -> usize {
        with_registry(|r| r.town_production_cargoes[usize::from(self.tpe.to_underlying())].len())
    }

    /// `operator[]`, unchecked as the original's is: an index at or past [`Self::len`] reads
    /// past the list, as `FindSubsidyPassengerRoute` does when no cargo has `TPE_PASSENGERS`.
    #[allow(
        unsafe_code,
        reason = "the original's unchecked std::vector::operator[]"
    )]
    pub(crate) fn get(self, index: usize) -> CargoSpecRef<'static> {
        let data = with_registry(|r| {
            r.town_production_cargoes[usize::from(self.tpe.to_underlying())].as_ptr()
        });
        // SAFETY: Every caller but the one above passes an index below `len()`; that one reads
        // past the list exactly as the original's `operator[]` does.
        let cs = unsafe { data.add(index).read() };
        CargoSpecRef::of(services(), cs)
    }
}

/// `InitializeSortedCargoSpecs`: initialize the list of sorted cargo specifications.
#[allow(
    clippy::cast_possible_truncation,
    reason = "static_cast<uint8_t>(it - std::begin(_sorted_cargo_specs))"
)]
pub(crate) fn initialize_sorted_cargo_specs(s: &'static Services) {
    // Language loading sorts the initially empty specification array before climate setup.
    with_registry(|r| r.services = s);
    for tpe in 0..TownProductionEffect::NUM_TPE.to_underlying() {
        let data = with_registry(|r| {
            let tpc = &mut r.town_production_cargoes[usize::from(tpe)];
            tpc.clear();
            tpc.as_mut_ptr()
        });
        (s.set_town_production_cargoes)(tpe, data, 0);
    }
    let data = with_registry(|r| {
        r.sorted_cargo_specs.clear();
        r.sorted_cargo_specs.as_mut_ptr()
    });
    (s.set_sorted_cargo_specs)(data, 0);
    // Add each cargo spec to the list, and determine the largest cargo icon size.
    for cargo in iterate(s) {
        with_registry(|r| r.sorted_cargo_specs.push(cargo.as_ptr()));
    }
    let (data, count) = with_registry(|r| {
        (
            r.sorted_cargo_specs.as_mut_ptr(),
            r.sorted_cargo_specs.len(),
        )
    });
    (s.set_sorted_cargo_specs)(data, count);

    // Sort cargo specifications by cargo class and name.
    (s.sort)(data, count);

    // Populate
    let sorted = |index: usize| CargoSpecRef::of(s, with_registry(|r| r.sorted_cargo_specs[index]));
    for it in 0..count {
        let cargo = sorted(it).index();
        global!(sorted_cargo_types: [u8; CargoType::NUM_CARGO.base() as usize])
            .at(usize::from(cargo.base()))
            .store(it as u8);
    }

    // Count the number of standard cargos and fill the mask.
    global!(standard_cargo_mask: CargoTypes).store(CargoTypes::from_base(0));
    let mut nb_standard_cargo: u8 = 0;
    for it in 0..count {
        let cargo = sorted(it);
        let town_production_effect = cargo.town_production_effect();
        native_assert!(town_production_effect != TownProductionEffect::INVALID_TPE);
        let (town_data, town_count) = with_registry(|r| {
            let tpc =
                &mut r.town_production_cargoes[usize::from(town_production_effect.to_underlying())];
            tpc.push(cargo.as_ptr());
            (tpc.as_mut_ptr(), tpc.len())
        });
        (s.set_town_production_cargoes)(
            town_production_effect.to_underlying(),
            town_data,
            town_count,
        );
        if cargo.classes().test(CargoClass::Special) {
            break;
        }
        nb_standard_cargo += 1;
        let index = cargo.index();
        set_mask_bit(global!(standard_cargo_mask: CargoTypes), index);
    }

    // _sorted_standard_cargo_specs is a subset of _sorted_cargo_specs.
    (s.set_sorted_standard_cargo_specs)(data, usize::from(nb_standard_cargo));
}

#[allow(unsafe_code, reason = "export and the caller's process-lifetime table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_cargo_sort(s: *const Services) {
    // SAFETY: The caller passes the process-lifetime table.
    initialize_sorted_cargo_specs(unsafe { &*s });
}

/// `FinaliseCargoArray`: check for invalid cargoes.
pub(crate) fn finalise_cargo_array(s: &Services) {
    for index in 0..CargoType::NUM_CARGO.base() {
        let cs = cargo_spec_get(s, CargoType::from_base(index));
        if cs.town_production_effect() == TownProductionEffect::INVALID_TPE {
            // Set default town production effect by cargo label.
            cs.set_town_production_effect(match cs.label() {
                CargoLabel::CT_PASSENGERS => TownProductionEffect::TPE_PASSENGERS,
                CargoLabel::CT_MAIL => TownProductionEffect::TPE_MAIL,
                _ => TownProductionEffect::TPE_NONE,
            });
        }
        if !cs.is_valid() {
            // `cs.name = cs.name_single = cs.units_volume = STR_NEWGRF_INVALID_CARGO`.
            cs.set_units_volume(STR_NEWGRF_INVALID_CARGO);
            cs.set_name_single(STR_NEWGRF_INVALID_CARGO);
            cs.set_name(STR_NEWGRF_INVALID_CARGO);
            cs.set_quantifier(STR_NEWGRF_INVALID_CARGO_QUANTITY);
            cs.set_abbrev(STR_NEWGRF_INVALID_CARGO_ABBREV);
        }
    }
}

/// Kept for the cargo registry console fixture (#634).
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_finalise() {
    finalise_cargo_array(services());
}

/// `GetCargoTranslationTable`: get the cargo translation table to use for the given GRF file.
pub(crate) fn get_cargo_translation_table(grffile: GRFFileRef<'_>) -> Labels {
    // Always use the translation table if it's installed.
    let cargo_list = grffile.cargo_list();
    if cargo_list.size != 0 {
        return cargo_list;
    }

    // Pre-v7 use climate-dependent "slot" table.
    if grffile.grf_version() < 7 {
        return get_climate_dependent_cargo_translation_table();
    }

    // Otherwise use climate-independent "bitnum" table.
    get_climate_independent_cargo_translation_table()
}

/// `GetCargoTranslation`: translate a GRF-local cargo slot/bitnum into a `CargoType`.
/// `usebit` defines the meaning of `cargo` for GRF version < 7: if true, then `cargo` is a
/// bitnum; if false, then `cargo` is a cargoslot. For GRF version >= 7 `cargo` is always a
/// translated cargo bit. Returns `CargoType` or `INVALID_CARGO` if the cargo is not available.
pub(crate) fn get_cargo_translation(cargo: u8, grffile: GRFFileRef<'_>, usebit: bool) -> CargoType {
    // We can't use GetCargoTranslationTable here as the usebit flag changes behaviour.
    // Pre-version 7 uses the bitnum lookup from (standard in v8) instead of climate dependent in some places..
    let cargo_list = if grffile.grf_version() < 7 && !usebit && !grffile.cargo_list_is_fallback() {
        get_climate_dependent_cargo_translation_table()
    } else {
        let cargo_list = grffile.cargo_list();
        if cargo_list.size != 0 {
            cargo_list
        } else {
            get_climate_independent_cargo_translation_table()
        }
    };

    match cargo_list.as_slice().get(usize::from(cargo)) {
        Some(&label) => get_cargo_type_by_label(label),
        None => CargoType::INVALID_CARGO,
    }
}

#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_translate(cargo: u8, file: Handle, usebit: bool) -> u8 {
    get_cargo_translation(cargo, grf_file(file), usebit).base()
}

/// `BuildCargoTranslationMap`: construct the cargo mapping, the reverse of a cargo
/// translation table, for the file being loaded.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "cargo_map[cs->Index()] = idx stores the int to a uint8_t"
)]
pub(crate) fn build_cargo_translation_map(grffile: GRFFileRef<'_>) {
    grffile.cargo_map_fill(u8::MAX);

    let cargo_list = get_cargo_translation_table(grffile);

    for cs in iterate(services()) {
        // Check the translation table for this cargo's label
        let label = cs.label();
        let idx = crate::container_func::find_index(cargo_list.as_slice(), &label);
        if idx >= 0 {
            grffile.set_cargo_map(cs.index(), idx as u8);
        }
    }
}

/// Kept for the cargo registry console fixture (#634).
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_build_inverse(file: Handle) {
    build_cargo_translation_map(grf_file(file));
}

/// `CargoResolverObject`: resolver of cargo.
struct CargoResolverObject<'a> {
    /// The base resolver.
    base: ResolverObject,
    /// The cargo.
    cargospec: CargoSpecRef<'a>,
}

impl<'a> CargoResolverObject<'a> {
    /// Constructor of the cargo resolver: `cs` is the cargo being resolved, `callback` the
    /// callback ID, `callback_param1` the first parameter (var 10) of the callback and
    /// `callback_param2` the second parameter (var 18) of the callback.
    fn new(
        cs: CargoSpecRef<'a>,
        callback: CallbackID,
        callback_param1: u32,
        callback_param2: u32,
    ) -> Self {
        let mut base =
            ResolverObject::new(cs.grffile(), callback, callback_param1, callback_param2);
        base.root_spritegroup = cs.group();
        Self {
            base,
            cargospec: cs,
        }
    }

    /// The base record, with the scopes of a cargo object bound.
    fn bind(&mut self) -> *mut ResolverObject {
        self.base.scopes = ResolverScopes::of(
            ResolverClass::CARGO,
            self.cargospec.as_ptr().cast_mut().cast(),
        );
        &raw mut self.base
    }
}

/// `CargoResolverObject::GetDebugID`: the label of the record's spec `cargospec`.
pub(crate) fn get_debug_id(cargospec: *const CargoSpec) -> u32 {
    CargoSpecRef::of(services(), cargospec).label().base()
}

/// `GetCustomCargoSprite`: get the custom sprite for the given cargo type, or 0 if not
/// available.
#[allow(unsafe_code, reason = "the frame's own record")]
pub(crate) fn get_custom_cargo_sprite(cs: CargoSpecRef<'_>) -> SpriteID {
    let mut object = CargoResolverObject::new(cs, CallbackID::CBID_NO_CALLBACK, 0, 0);
    let ro = object.bind();
    // SAFETY: The record is this frame's, and the spec's file and groups are live.
    let group = unsafe {
        ResolverObject::resolve_result_sprite_group(cs.services().shared().sprite_groups(), ro)
    };
    if group.is_null() || (cs.services().num_sprites)(group) == 0 {
        return 0;
    }

    (cs.services().sprite)(group)
}

#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_custom_sprite(spec: *const CargoSpec) -> u32 {
    get_custom_cargo_sprite(CargoSpecRef::of(services(), spec))
}

/// `GetCargoCallback`.
#[allow(unsafe_code, reason = "the frame's own record and the caller's span")]
pub(crate) fn get_cargo_callback(
    callback: CallbackID,
    param1: u32,
    param2: u32,
    cs: CargoSpecRef<'_>,
    regs100: RegisterSpan,
) -> u16 {
    let mut object = CargoResolverObject::new(cs, callback, param1, param2);
    let ro = object.bind();
    // SAFETY: The record is this frame's, the spec's file and groups are live, and the span
    // is the caller's.
    unsafe { ResolverObject::resolve_callback(cs.services().shared().sprite_groups(), ro, regs100) }
}

/// # Safety
/// `regs` holds `count` writable values, or is null with `count` zero.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_cargo_callback(
    callback: u16,
    param1: u32,
    param2: u32,
    spec: *const CargoSpec,
    regs: *mut i32,
    count: usize,
) -> u16 {
    // SAFETY: The caller's contract: `regs` addresses `count` writable registers for the call.
    let regs100 = unsafe { RegisterSpan::from_raw(regs, count) };
    get_cargo_callback(
        CallbackID::from_underlying(callback),
        param1,
        param2,
        CargoSpecRef::of(services(), spec),
        regs100,
    )
}

/// `FindFirstCargoWithTownAcceptanceEffect`: determines the first cargo with a certain town
/// effect. Returns the first active cargo slot with that effect.
pub(crate) fn find_first_cargo_with_town_acceptance_effect(
    effect: TownAcceptanceEffect,
) -> Option<CargoSpecRef<'static>> {
    iterate(services()).find(|cs| cs.town_acceptance_effect() == effect)
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDCargoLabels" ["probe"] => Labels {data,size};
    "OpenTTDCargoRegistryServices" ["probe"] => Services {
        shared,

        spec,
        copy_default_cargo,
        fill_default,

        bitnum,
        callback_mask,
        classes,
        current_payment,
        grffile,
        group,
        index,
        initial_payment,
        label,
        multiplier,
        town_acceptance_effect,
        town_production_effect,
        town_production_multiplier,
        transit_periods,
        weight,

        set_abbrev,
        set_bitnum,
        set_callback_mask,
        set_classes,
        set_current_payment,
        set_grffile,
        set_group,
        set_initial_payment,
        set_is_freight,
        set_label,
        set_legend_colour,
        set_multiplier,
        set_name,
        set_name_single,
        set_quantifier,
        set_rating_colour,
        set_sprite,
        set_town_acceptance_effect,
        set_town_production_effect,
        set_town_production_multiplier,
        set_transit_periods,
        set_units_volume,
        set_weight,

        set_sorted_cargo_specs,
        set_sorted_standard_cargo_specs,
        set_town_production_cargoes,
        sort,

        num_sprites,
        sprite,
    };
}

/// Test-only: the labels [`install_test_labels`] installed, which [`stub_test_label_file`]'s
/// `GRFFile` stubs report for any file.
#[cfg(test)]
static TEST_LABELS: (
    std::sync::atomic::AtomicPtr<u32>,
    std::sync::atomic::AtomicUsize,
) = (
    std::sync::atomic::AtomicPtr::new(ptr::null_mut()),
    std::sync::atomic::AtomicUsize::new(0),
);

/// Test-only: `shared`'s `GRFFile` readers report any file at version 8 with no fallback and
/// the labels [`install_test_labels`] installed as its cargo list. No stub reads the file.
#[cfg(test)]
pub(crate) fn stub_test_label_file(shared: &mut crate::services::Services) {
    use std::sync::atomic::Ordering;
    extern "C" fn cargo_list(_: Handle) -> Labels {
        Labels {
            data: TEST_LABELS.0.load(Ordering::Relaxed).cast_const().cast(),
            size: TEST_LABELS.1.load(Ordering::Relaxed),
        }
    }
    extern "C" fn cargo_list_is_fallback(_: Handle) -> bool {
        false
    }
    extern "C" fn grf_file_version(_: Handle) -> u8 {
        8
    }
    shared.grf_file_cargo_list = cargo_list;
    shared.grf_file_cargo_list_is_fallback = cargo_list_is_fallback;
    shared.grf_file_version = grf_file_version;
}

/// Test-only: a file reports `labels` as its cargo list at version 8 with no fallback, through
/// the registry's shared table and any table [`stub_test_label_file`] stubs, and each label
/// maps to its cargo. Forget it with [`clear_test_labels`].
#[cfg(test)]
pub(crate) fn install_test_labels(labels: &'static [u32], cargos: &[u8]) {
    use std::sync::atomic::Ordering;
    TEST_LABELS
        .0
        .store(labels.as_ptr().cast_mut(), Ordering::Relaxed);
    TEST_LABELS.1.store(labels.len(), Ordering::Relaxed);
    let mut shared = crate::test_tables::SHARED;
    stub_test_label_file(&mut shared);
    let mut table = TEST_TABLE;
    table.shared = Box::leak(Box::new(shared));
    let table: &'static Services = Box::leak(Box::new(table));
    with_registry(|r| {
        r.services = table;
        r.label_map.clear();
        for (label, cargo) in labels.iter().zip(cargos) {
            r.label_map
                .insert(CargoLabel::from_base(*label), CargoType::from_base(*cargo));
        }
    });
}

/// Test-only: the registry holds no valid cargo spec, so [`iterate`] visits none. Forget it
/// with [`clear_test_labels`].
#[cfg(test)]
pub(crate) fn install_test_no_cargo() {
    extern "C" fn spec(_: u8) -> *const CargoSpec {
        ptr::null()
    }
    extern "C" fn bitnum(_: *const CargoSpec) -> u8 {
        crate::cargotype::INVALID_CARGO_BITNUM
    }
    let mut table = TEST_TABLE;
    table.spec = spec;
    table.bitnum = bitnum;
    let table: &'static Services = Box::leak(Box::new(table));
    with_registry(|r| r.services = table);
}

/// Test-only: install `table` as the registry's table. Forget it with
/// [`clear_test_labels`].
#[cfg(test)]
pub(crate) fn install_test_table(table: Services) {
    let table: &'static Services = Box::leak(Box::new(table));
    with_registry(|r| r.services = table);
}

/// Test-only: forget [`install_test_labels`], [`install_test_no_cargo`] and
/// [`install_test_table`].
#[cfg(test)]
pub(crate) fn clear_test_labels() {
    with_registry(|r| {
        r.services = ptr::null();
        r.label_map.clear();
    });
}

#[cfg(test)]
mod tests {
    use super::{TEST_TABLE, finalise_cargo_array};
    use crate::cargo_type::{CargoLabel, CargoType};
    use crate::cargotype::{CargoSpec, INVALID_CARGO_BITNUM, TownProductionEffect};
    use crate::table::strings::{
        STR_NEWGRF_INVALID_CARGO, STR_NEWGRF_INVALID_CARGO_ABBREV,
        STR_NEWGRF_INVALID_CARGO_QUANTITY,
    };
    use std::cell::RefCell;

    /// One spec per cargo slot, as `FinaliseCargoArray` reads and writes it.
    #[derive(Clone, Copy)]
    struct Spec {
        label: CargoLabel,
        bitnum: u8,
        town_production_effect: TownProductionEffect,
    }

    thread_local! {
        static SPECS: RefCell<Vec<Spec>> = const { RefCell::new(Vec::new()) };
        static STORES: RefCell<Vec<(u8, &'static str, u32)>> = const { RefCell::new(Vec::new()) };
    }

    // Each spec pointer is its slot number, offset by one so that slot 0 is not null; no
    // stub reads through it.
    fn slot(cs: *const CargoSpec) -> usize {
        cs.addr() - 1
    }
    extern "C" fn spec(cargo: u8) -> *const CargoSpec {
        std::ptr::without_provenance(usize::from(cargo) + 1)
    }
    extern "C" fn index(cs: *const CargoSpec) -> u8 {
        u8::try_from(slot(cs)).unwrap()
    }
    extern "C" fn bitnum(cs: *const CargoSpec) -> u8 {
        SPECS.with_borrow(|specs| specs[slot(cs)].bitnum)
    }
    extern "C" fn label(cs: *const CargoSpec) -> u32 {
        SPECS.with_borrow(|specs| specs[slot(cs)].label.base())
    }
    extern "C" fn town_production_effect(cs: *const CargoSpec) -> u8 {
        SPECS.with_borrow(|specs| specs[slot(cs)].town_production_effect.to_underlying())
    }
    extern "C" fn set_town_production_effect(cs: *mut CargoSpec, effect: u8) {
        SPECS.with_borrow_mut(|specs| {
            specs[slot(cs)].town_production_effect = TownProductionEffect::from_underlying(effect);
        });
        record(cs, "town_production_effect", u32::from(effect));
    }
    fn record(cs: *mut CargoSpec, member: &'static str, value: u32) {
        STORES.with_borrow_mut(|stores| {
            stores.push((u8::try_from(slot(cs)).unwrap(), member, value));
        });
    }
    extern "C" fn set_name(cs: *mut CargoSpec, value: u32) {
        record(cs, "name", value);
    }
    extern "C" fn set_name_single(cs: *mut CargoSpec, value: u32) {
        record(cs, "name_single", value);
    }
    extern "C" fn set_units_volume(cs: *mut CargoSpec, value: u32) {
        record(cs, "units_volume", value);
    }
    extern "C" fn set_quantifier(cs: *mut CargoSpec, value: u32) {
        record(cs, "quantifier", value);
    }
    extern "C" fn set_abbrev(cs: *mut CargoSpec, value: u32) {
        record(cs, "abbrev", value);
    }

    /// Runs `FinaliseCargoArray` over `specs` (the rest of the array is valid passengers with
    /// an explicit effect) and returns the stores it made, in order.
    fn finalise(specs: &[Spec]) -> Vec<(u8, &'static str, u32)> {
        let mut all = vec![
            Spec {
                label: CargoLabel::CT_PASSENGERS,
                bitnum: 0,
                town_production_effect: TownProductionEffect::TPE_NONE,
            };
            usize::from(CargoType::NUM_CARGO.base())
        ];
        all[..specs.len()].copy_from_slice(specs);
        SPECS.set(all);
        STORES.with_borrow_mut(Vec::clear);
        let mut table = TEST_TABLE;
        table.spec = spec;
        table.index = index;
        table.bitnum = bitnum;
        table.label = label;
        table.town_production_effect = town_production_effect;
        table.set_town_production_effect = set_town_production_effect;
        table.set_name = set_name;
        table.set_name_single = set_name_single;
        table.set_units_volume = set_units_volume;
        table.set_quantifier = set_quantifier;
        table.set_abbrev = set_abbrev;
        finalise_cargo_array(&table);
        STORES.take()
    }

    /// `FinaliseCargoArray` stores the five strings of an invalid spec with their constants,
    /// in the chained assignment's order, and none for a valid spec. The console observes
    /// only `name`.
    #[test]
    fn finalise_cargo_array_invalidates_each_string_of_an_invalid_spec() {
        let valid = Spec {
            label: CargoLabel::CT_COAL,
            bitnum: 1,
            town_production_effect: TownProductionEffect::TPE_NONE,
        };
        let invalid = Spec {
            bitnum: INVALID_CARGO_BITNUM,
            ..valid
        };
        assert_eq!(
            finalise(&[valid, invalid]),
            [
                (1, "units_volume", STR_NEWGRF_INVALID_CARGO.base()),
                (1, "name_single", STR_NEWGRF_INVALID_CARGO.base()),
                (1, "name", STR_NEWGRF_INVALID_CARGO.base()),
                (1, "quantifier", STR_NEWGRF_INVALID_CARGO_QUANTITY.base()),
                (1, "abbrev", STR_NEWGRF_INVALID_CARGO_ABBREV.base()),
            ]
        );
    }

    /// `FinaliseCargoArray` gives a spec labelled `CT_MAIL` with no effect `TPE_MAIL`. The
    /// console observes the passenger and default arms and an explicit effect being kept.
    #[test]
    fn finalise_cargo_array_defaults_mail_to_tpe_mail() {
        let mail = Spec {
            label: CargoLabel::CT_MAIL,
            bitnum: 2,
            town_production_effect: TownProductionEffect::INVALID_TPE,
        };
        assert_eq!(
            finalise(&[mail]),
            [(
                0,
                "town_production_effect",
                u32::from(TownProductionEffect::TPE_MAIL.to_underlying())
            )]
        );
    }
}
