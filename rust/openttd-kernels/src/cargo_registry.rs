/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The cargo registry: the globals of `cargotype.cpp` and the bodies over `CargoSpec::array`
//! from `cargotype.cpp`, `newgrf_cargo.cpp`, `newgrf.cpp`, `newgrf/newgrf_act0_cargo.cpp`
//! and `town_cmd.cpp`.
//!
//! The specs and the lists over them are `cargotype.rs`'s and the files `_grf_files`'s; specs and
//! files are reached through their handles ([`CargoSpecRef`], [`GRFFileRef`]). The registry's
//! state is process-wide. It is reset and rebuilt only by `NewGRF` loading and language loading,
//! which run outside the game loop and command execution. C++ reads the two masks, the sort order
//! and the lists in place. No borrow of the state lasts across a service call.
use crate::cargo_type::{CargoLabel, CargoType, CargoTypes};
use crate::cargotype::{
    CargoClass, CargoSpec, CargoSpecRef, TownAcceptanceEffect, TownProductionEffect,
    cargo_spec_get, iterate, lists,
};
use crate::game_state::GameState;
use crate::gfx_type::SpriteID;
use crate::industrytype::{NativeSpan, NativeVec};
use crate::landscape_type::{LandscapeType, NUM_LANDSCAPE};
use crate::newgrf::GRFFileRef;
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_spritegroup::{RegisterSpan, ResolverClass, ResolverObject, ResolverScopes};
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::std_sort;
use crate::string_func::str_natural_compare;
use crate::strings_func::get_string;
use crate::table::cargo_const::default_climate_cargo;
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
    let mut value = mask.load();
    value.set_bit(bit);
    mask.store(value);
}

/// The registry state C++ does not read in place, with the shared table the last setup or sort
/// installed.
struct Registry {
    services: *const Services,
    /// List of default cargo labels, used when setting up cargo types for default vehicles.
    /// This is done by label so that a cargo label can be redefined in a different slot.
    default_cargo_labels: Vec<CargoLabel>,
    /// `CargoSpec::label_map`.
    label_map: BTreeMap<CargoLabel, CargoType>,
}

static REGISTRY: GameState<Registry> = GameState::new(Registry {
    services: ptr::null(),
    default_cargo_labels: Vec::new(),
    label_map: BTreeMap::new(),
});

/// Run `f` on the registry state. `f` makes no service call, so no other borrow of the
/// state can begin while it runs.
#[allow(
    unsafe_code,
    reason = "the process-wide registry, borrowed for one closure that makes no call"
)]
fn with_registry<R>(f: impl FnOnce(&mut Registry) -> R) -> R {
    // SAFETY: The state is reset only by serialized loading, no pointer into it is published,
    // and the borrow ends before any service call.
    f(unsafe { &mut *REGISTRY.get() })
}

/// One of the lists over the specs.
type SpecList = NativeVec<*const CargoSpec>;

/// `_sorted_cargo_specs`.
#[expect(unsafe_code, reason = "the address of one list of the static")]
fn sorted_cargo_specs() -> *mut SpecList {
    // SAFETY: The static is live; no reference to it is formed.
    unsafe { &raw mut (*lists()).sorted_cargo_specs }
}

/// `CargoSpec::town_production_cargoes[tpe]`.
#[expect(unsafe_code, reason = "the address of one list of the static")]
fn town_production_list(tpe: TownProductionEffect) -> *mut SpecList {
    // SAFETY: As for `sorted_cargo_specs`.
    unsafe { &raw mut (*lists()).town_production_cargoes[usize::from(tpe.to_underlying())] }
}

/// `data()` and `size()` of one of the lists.
#[expect(unsafe_code, reason = "field-sized loads of a list of the static")]
fn list_parts(list: *const SpecList) -> (*const *const CargoSpec, usize) {
    // SAFETY: The list is one of the static's, to which no reference is live here.
    unsafe { NativeVec::raw_parts(list) }
}

/// `operator[]` of one of the lists, unchecked as the original's is.
#[expect(
    unsafe_code,
    reason = "the original's unchecked std::vector::operator[]"
)]
fn list_at(list: *const SpecList, index: usize) -> CargoSpecRef {
    // SAFETY: Every caller but `FindSubsidyPassengerRoute` passes an index below the size. That
    // one can read past the list, exactly as the original's `operator[]` does.
    CargoSpecRef::of(unsafe { list_parts(list).0.add(index).read() })
}

/// Change one of the lists. `f` makes no service call, so neither Rust nor C++ reaches the list
/// while it runs.
#[expect(
    unsafe_code,
    reason = "one process-wide list, borrowed for one closure that makes no call"
)]
fn edit_list(list: *mut SpecList, f: impl FnOnce(&mut SpecList)) {
    // SAFETY: Loading holds the game-state mutex, and the borrow of this one list ends before any
    // service call.
    f(unsafe { &mut *list });
}

/// Publish `_sorted_standard_cargo_specs`: the first `len` elements at `data`.
#[expect(unsafe_code, reason = "stores the span C++ reads in place")]
fn set_sorted_standard_cargo_specs(data: *mut *const CargoSpec, len: usize) {
    // SAFETY: The static is live, and no reference to the span is.
    unsafe { (*lists()).sorted_standard_cargo_specs = NativeSpan::of_mut(data, len) };
}

/// `_sorted_standard_cargo_specs.size()`.
#[expect(unsafe_code, reason = "a load of the static's span")]
fn sorted_standard_cargo_specs_len() -> usize {
    // SAFETY: The static is live, and nothing changes the span meanwhile.
    unsafe { (*lists()).sorted_standard_cargo_specs.len }
}

/// The shared table the last setup or sort installed.
#[allow(unsafe_code, reason = "the installed process-lifetime table")]
fn services() -> &'static Services {
    let s = with_registry(|r| r.services);
    // SAFETY: Setup and sort install the process-lifetime table before any reader runs.
    unsafe { &*s }
}

/// The handle of a file an FFI entry receives: `_cur_gps.grffile`, or a
/// spec's or resolver's `grffile`, which the original dereferences unchecked.
#[allow(unsafe_code, reason = "the caller's live file")]
fn grf_file(file: Handle) -> GRFFileRef<'static> {
    // SAFETY: Each FFI entry receives a live `GRFFile` (its callers'
    // contract), as the original's dereference requires.
    unsafe { GRFFileRef::of(services(), file.cast()) }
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
#[must_use]
pub fn cargo_mask() -> CargoTypes {
    global!(cargo_mask: CargoTypes).load()
}

/// `_standard_cargo_mask`: bitmask of real cargo types available. Phony cargoes like
/// regearing cargoes are excluded. One field-sized load.
#[must_use]
pub fn standard_cargo_mask() -> CargoTypes {
    global!(standard_cargo_mask: CargoTypes).load()
}

#[allow(unsafe_code, reason = "export; C++ binds a span to the global")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_reverse() -> *mut u8 {
    global!(sorted_cargo_types: [u8; CargoType::NUM_CARGO.base() as usize])
        .0
        .cast()
}

/// `CargoTypeComparator` (`cargotype.h`): comparator to sort cargo types by according to desired
/// order, that of `_sorted_cargo_types`.
#[must_use]
pub fn cargo_type_comparator(lhs: CargoType, rhs: CargoType) -> std::cmp::Ordering {
    let order = global!(sorted_cargo_types: [u8; CargoType::NUM_CARGO.base() as usize]);
    let place = |cargo: CargoType| order.at(cargo.base().into()).load();
    place(lhs).cmp(&place(rhs))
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
        let cs = cargo_spec_get(CargoType::from_base(insert));
        cs.assign(*default_climate_cargo(l, CargoType::from_base(insert)));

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
    while insert < CargoType::NUM_CARGO.base() {
        cargo_spec_get(CargoType::from_base(insert)).assign(CargoSpec::DEFAULT);
        insert += 1;
    }

    build_cargo_label_map();
}

#[allow(unsafe_code, reason = "export and the caller's process-lifetime table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_cargo_setup(s: *const Services, climate: u8) {
    // SAFETY: The caller passes the process-lifetime shared table.
    setup_cargo_for_climate(unsafe { &*s }, LandscapeType::from_underlying(climate));
}

/// `GetClimateDependentCargoTranslationTable`: get default climate-dependent cargo
/// translation table for a `NewGRF`, used if the `NewGRF` does not provide its own.
pub(crate) fn get_climate_dependent_cargo_translation_table() -> Labels {
    global!(climate_dependent_cargo_labels: [CargoLabel; 12]).labels()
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
    for index in 0..CargoType::NUM_CARGO.base() {
        let cs = cargo_spec_get(CargoType::from_base(index));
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
    let mut value = mask.load();
    value.clr_bit(cargo);
    mask.store(value);
}

/// `GetCargoTypeByLabel`: get the cargo type of `label`, or `INVALID_CARGO`.
#[must_use]
pub fn get_cargo_type_by_label(label: CargoLabel) -> CargoType {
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
    let cs = cargo_spec_get(cargo_type);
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
#[derive(Clone, Copy, Debug)]
pub struct TownProductionCargoes {
    tpe: TownProductionEffect,
}

/// `CargoSpec::town_production_cargoes[tpe]`.
#[must_use]
pub fn town_production_cargoes(tpe: TownProductionEffect) -> TownProductionCargoes {
    TownProductionCargoes { tpe }
}

impl TownProductionCargoes {
    /// The cargo specs of the list, each read when it is reached.
    pub fn iter(self) -> impl Iterator<Item = CargoSpecRef> {
        (0..self.len()).map(move |index| self.get(index))
    }

    /// `size()`.
    #[must_use]
    pub fn len(self) -> usize {
        list_parts(town_production_list(self.tpe)).1
    }

    /// `empty()`.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// `operator[]`, unchecked as the original's is: an index at or past [`Self::len`] reads
    /// past the list, as `FindSubsidyPassengerRoute` does when no cargo has `TPE_PASSENGERS`.
    pub(crate) fn get(self, index: usize) -> CargoSpecRef {
        list_at(town_production_list(self.tpe), index)
    }
}

/// `_sorted_cargo_specs`, in order.
pub fn iterate_sorted_cargo_specs() -> impl Iterator<Item = CargoSpecRef> {
    (0..sorted_cargo_specs_len()).map(sorted_cargo_spec)
}

/// `_sorted_cargo_specs.size()`.
#[must_use]
pub fn sorted_cargo_specs_len() -> usize {
    list_parts(sorted_cargo_specs()).1
}

/// `_sorted_cargo_specs[index]`.
#[must_use]
pub fn sorted_cargo_spec(index: usize) -> CargoSpecRef {
    list_at(sorted_cargo_specs(), index)
}

/// `_sorted_standard_cargo_specs`, in order.
pub fn iterate_sorted_standard_cargo_specs() -> impl Iterator<Item = CargoSpecRef> {
    // The span is the first part of `_sorted_cargo_specs`.
    (0..sorted_standard_cargo_specs_len()).map(|index| list_at(sorted_cargo_specs(), index))
}

/// `CargoSpecNameSorter`: sort cargo specifications by their name.
fn cargo_spec_name_sorter(a: CargoSpecRef, b: CargoSpecRef) -> bool {
    let a_name = get_string(a.name(), []);
    let b_name = get_string(b.name(), []);

    let res = str_natural_compare(&a_name, &b_name, false); // Sort by name (natural sorting).

    // If the names are equal, sort by cargo bitnum.
    if res != 0 {
        res < 0
    } else {
        a.bitnum() < b.bitnum()
    }
}

/// `CargoSpecClassSorter`: sort cargo specifications by their cargo class.
fn cargo_spec_class_sorter(a: CargoSpecRef, b: CargoSpecRef) -> bool {
    let (a_classes, b_classes) = (a.classes(), b.classes());
    let res = b_classes
        .test(CargoClass::Passengers)
        .cmp(&a_classes.test(CargoClass::Passengers))
        .then_with(|| {
            b_classes
                .test(CargoClass::Mail)
                .cmp(&a_classes.test(CargoClass::Mail))
        })
        .then_with(|| {
            a_classes
                .test(CargoClass::Special)
                .cmp(&b_classes.test(CargoClass::Special))
        });
    match res {
        std::cmp::Ordering::Equal => cargo_spec_name_sorter(a, b),
        res => res.is_lt(),
    }
}

/// `std::sort(list, &CargoSpecClassSorter)`. A cargo's name takes no parameters, so no code in it
/// reads the list, which is borrowed while it is sorted.
#[expect(unsafe_code, reason = "borrows one list of the static")]
fn sort_cargo_specs(list: *mut SpecList) {
    // SAFETY: Loading holds the game-state mutex, and formatting a name does not reach the list.
    let list = unsafe { &mut *list };
    std_sort::sort(list, |&a, &b| {
        cargo_spec_class_sorter(CargoSpecRef::of(a), CargoSpecRef::of(b))
    });
}

/// `InitializeSortedCargoSpecs`: initialize the list of sorted cargo specifications.
#[allow(
    clippy::cast_possible_truncation,
    reason = "static_cast<uint8_t>(it - std::begin(_sorted_cargo_specs))"
)]
pub(crate) fn initialize_sorted_cargo_specs(s: &'static Services) {
    // Language loading sorts the initially empty specification array before climate setup.
    with_registry(|r| r.services = s);
    for tpe in [
        TownProductionEffect::TPE_NONE,
        TownProductionEffect::TPE_PASSENGERS,
        TownProductionEffect::TPE_MAIL,
    ] {
        edit_list(town_production_list(tpe), NativeVec::clear);
    }
    edit_list(sorted_cargo_specs(), NativeVec::clear);
    // Add each cargo spec to the list, and determine the largest cargo icon size.
    for cargo in iterate() {
        edit_list(sorted_cargo_specs(), |list| list.push(cargo.as_ptr()));
    }
    let (data, count) = list_parts(sorted_cargo_specs());

    // Sort cargo specifications by cargo class and name.
    sort_cargo_specs(sorted_cargo_specs());

    // Populate
    for it in 0..count {
        let cargo = list_at(sorted_cargo_specs(), it).index();
        global!(sorted_cargo_types: [u8; CargoType::NUM_CARGO.base() as usize])
            .at(usize::from(cargo.base()))
            .store(it as u8);
    }

    // Count the number of standard cargos and fill the mask.
    global!(standard_cargo_mask: CargoTypes).store(CargoTypes::from_base(0));
    let mut nb_standard_cargo: u8 = 0;
    for it in 0..count {
        let cargo = list_at(sorted_cargo_specs(), it);
        let town_production_effect = cargo.town_production_effect();
        native_assert!(town_production_effect != TownProductionEffect::INVALID_TPE);
        edit_list(town_production_list(town_production_effect), |list| {
            list.push(cargo.as_ptr());
        });
        if cargo.classes().test(CargoClass::Special) {
            break;
        }
        nb_standard_cargo += 1;
        let index = cargo.index();
        set_mask_bit(global!(standard_cargo_mask: CargoTypes), index);
    }

    // _sorted_standard_cargo_specs is a subset of _sorted_cargo_specs.
    set_sorted_standard_cargo_specs(data.cast_mut(), usize::from(nb_standard_cargo));
}

#[allow(unsafe_code, reason = "export and the caller's process-lifetime table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_cargo_sort(s: *const Services) {
    // SAFETY: The caller passes the process-lifetime table.
    initialize_sorted_cargo_specs(unsafe { &*s });
}

/// `FinaliseCargoArray`: check for invalid cargoes.
pub(crate) fn finalise_cargo_array() {
    for index in 0..CargoType::NUM_CARGO.base() {
        let cs = cargo_spec_get(CargoType::from_base(index));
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

/// Kept for the cargo registry console fixture (#736).
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_finalise() {
    finalise_cargo_array();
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
///
/// `usebit` defines the meaning of `cargo` for GRF version < 7: if true, then `cargo` is a
/// bitnum; if false, then `cargo` is a cargoslot. For GRF version >= 7 `cargo` is always a
/// translated cargo bit. Returns `CargoType` or `INVALID_CARGO` if the cargo is not available.
#[must_use]
pub fn get_cargo_translation(cargo: u8, grffile: GRFFileRef<'_>, usebit: bool) -> CargoType {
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

    for cs in iterate() {
        // Check the translation table for this cargo's label
        let label = cs.label();
        let idx = crate::container_func::find_index(cargo_list.as_slice(), &label);
        if idx >= 0 {
            grffile.set_cargo_map(cs.index(), idx as u8);
        }
    }
}

/// Kept for the cargo registry console fixture (#736).
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_build_inverse(file: Handle) {
    build_cargo_translation_map(grf_file(file));
}

/// `CargoResolverObject`: resolver of cargo.
struct CargoResolverObject {
    /// The base resolver.
    base: ResolverObject,
    /// The cargo.
    cargospec: CargoSpecRef,
}

impl CargoResolverObject {
    /// Constructor of the cargo resolver: `cs` is the cargo being resolved, `callback` the
    /// callback ID, `callback_param1` the first parameter (var 10) of the callback and
    /// `callback_param2` the second parameter (var 18) of the callback.
    fn new(
        cs: CargoSpecRef,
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
    CargoSpecRef::of(cargospec).label().base()
}

/// `GetCustomCargoSprite`: get the custom sprite for the given cargo type, or 0 if not
/// available.
#[allow(unsafe_code, reason = "the frame's own record")]
pub(crate) fn get_custom_cargo_sprite(cs: CargoSpecRef) -> SpriteID {
    let mut object = CargoResolverObject::new(cs, CallbackID::CBID_NO_CALLBACK, 0, 0);
    let ro = object.bind();
    let s = services().sprite_groups();
    // SAFETY: The record is this frame's, and the spec's file and groups are live.
    let group = unsafe { ResolverObject::resolve_result_sprite_group(s, ro) };
    if group.is_null() || crate::newgrf_spritegroup::result_num_sprites(group) == 0 {
        return 0;
    }

    crate::newgrf_spritegroup::result_sprite(group)
}

#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_custom_sprite(spec: *const CargoSpec) -> u32 {
    get_custom_cargo_sprite(CargoSpecRef::of(spec))
}

/// `GetCargoCallback`.
#[allow(unsafe_code, reason = "the frame's own record and the caller's span")]
pub(crate) fn get_cargo_callback(
    callback: CallbackID,
    param1: u32,
    param2: u32,
    cs: CargoSpecRef,
    regs100: RegisterSpan,
) -> u16 {
    let mut object = CargoResolverObject::new(cs, callback, param1, param2);
    let ro = object.bind();
    // SAFETY: The record is this frame's, the spec's file and groups are live, and the span
    // is the caller's.
    unsafe { ResolverObject::resolve_callback(services().sprite_groups(), ro, regs100) }
}

/// `FindFirstCargoWithTownAcceptanceEffect`: determines the first cargo with a certain town
/// effect. Returns the first active cargo slot with that effect.
#[must_use]
pub fn find_first_cargo_with_town_acceptance_effect(
    effect: TownAcceptanceEffect,
) -> Option<CargoSpecRef> {
    iterate().find(|cs| cs.town_acceptance_effect() == effect)
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDCargoLabels" ["probe"] => Labels {data,size};
}

/// Test-only: a file at version 8 with no fallback whose cargo list is `labels`.
#[cfg(test)]
pub(crate) fn test_label_file(labels: &[u32]) -> crate::newgrf::GRFFile {
    let mut file = crate::newgrf::GRFFile::new();
    file.grf_version = 8;
    file.cargo_list = crate::industrytype::NativeVec::from_vec(
        labels
            .iter()
            .map(|&label| CargoLabel::from_base(label))
            .collect(),
    );
    file
}

/// Test-only: the process-wide registry, held by one test. It starts with no valid spec, no
/// label and no shared table, and the drop puts the specs back and forgets the rest.
#[cfg(test)]
pub(crate) struct TestCargoRegistry {
    specs: Vec<CargoSpec>,
}

#[cfg(test)]
impl TestCargoRegistry {
    pub(crate) fn new() -> Self {
        let specs = (0..CargoType::NUM_CARGO.base())
            .map(|index| {
                let cs = cargo_spec_get(CargoType::from_base(index));
                let saved = cs.load();
                cs.assign(CargoSpec::DEFAULT);
                saved
            })
            .collect();
        Self { specs }
    }

    /// `*CargoSpec::Get(cargo) = spec`.
    pub(crate) fn spec(self, cargo: u8, spec: CargoSpec) -> Self {
        cargo_spec_get(CargoType::from_base(cargo)).assign(spec);
        self
    }

    /// Each of `labels` maps to its cargo in `cargos`; a file with these labels is
    /// [`test_label_file`]'s.
    pub(crate) fn labels(self, labels: &[u32], cargos: &[u8]) -> Self {
        with_registry(|r| {
            for (label, cargo) in labels.iter().zip(cargos) {
                r.label_map
                    .insert(CargoLabel::from_base(*label), CargoType::from_base(*cargo));
            }
        });
        self
    }

    /// `shared` is the installed shared table, live while the test runs.
    pub(crate) fn shared(self, shared: *const Services) -> Self {
        with_registry(|r| r.services = shared);
        self
    }
}

#[cfg(test)]
impl Drop for TestCargoRegistry {
    fn drop(&mut self) {
        for (index, spec) in (0..).zip(&self.specs) {
            cargo_spec_get(CargoType::from_base(index)).assign(*spec);
        }
        with_registry(|r| {
            r.services = ptr::null();
            r.label_map.clear();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{
        TestCargoRegistry, cargo_mask, finalise_cargo_array,
        get_climate_dependent_cargo_translation_table, openttd_rust_cargo_by_label,
        openttd_rust_cargo_is_default_abi, setup_cargo_for_climate,
    };
    use crate::cargo_type::{CargoLabel, CargoType};
    use crate::cargotype::{CargoSpec, INVALID_CARGO_BITNUM, TownProductionEffect, cargo_spec_get};
    use crate::landscape_type::LandscapeType;
    use crate::strings_type::StringID;
    use crate::table::strings::{
        STR_NEWGRF_INVALID_CARGO, STR_NEWGRF_INVALID_CARGO_ABBREV,
        STR_NEWGRF_INVALID_CARGO_QUANTITY,
    };

    /// The five strings of cargo `cargo`'s spec, in member order.
    fn strings(cargo: u8) -> [StringID; 5] {
        let cs = cargo_spec_get(CargoType::from_base(cargo)).load();
        [
            cs.name,
            cs.name_single,
            cs.units_volume,
            cs.quantifier,
            cs.abbrev,
        ]
    }

    /// `FinaliseCargoArray` stores the five strings of an invalid spec with their constants, and
    /// none for a valid spec. The console observes only `name`.
    #[test]
    fn finalise_cargo_array_invalidates_each_string_of_an_invalid_spec() {
        let valid = CargoSpec {
            label: CargoLabel::CT_COAL,
            bitnum: 1,
            town_production_effect: TownProductionEffect::TPE_NONE,
            name: StringID::from_base(1),
            name_single: StringID::from_base(2),
            units_volume: StringID::from_base(3),
            quantifier: StringID::from_base(4),
            abbrev: StringID::from_base(5),
            ..CargoSpec::DEFAULT
        };
        let invalid = CargoSpec {
            bitnum: INVALID_CARGO_BITNUM,
            ..valid
        };
        let _registry = TestCargoRegistry::new().spec(0, valid).spec(1, invalid);
        finalise_cargo_array();
        assert_eq!(strings(0), [1, 2, 3, 4, 5].map(StringID::from_base));
        assert_eq!(
            strings(1),
            [
                STR_NEWGRF_INVALID_CARGO,
                STR_NEWGRF_INVALID_CARGO,
                STR_NEWGRF_INVALID_CARGO,
                STR_NEWGRF_INVALID_CARGO_QUANTITY,
                STR_NEWGRF_INVALID_CARGO_ABBREV,
            ]
        );
    }

    /// `FinaliseCargoArray` gives a spec labelled `CT_MAIL` with no effect `TPE_MAIL`. The
    /// console observes the passenger and default arms and an explicit effect being kept.
    #[test]
    fn finalise_cargo_array_defaults_mail_to_tpe_mail() {
        let mail = CargoSpec {
            label: CargoLabel::CT_MAIL,
            bitnum: 2,
            ..CargoSpec::DEFAULT
        };
        let _registry = TestCargoRegistry::new().spec(0, mail);
        finalise_cargo_array();
        assert_eq!(
            cargo_spec_get(CargoType::from_base(0)).town_production_effect(),
            TownProductionEffect::TPE_MAIL
        );
    }

    /// `SetupCargoForClimate` publishes to every thread, as the original's globals do: the GUI
    /// runs on the main thread and the game loop on `ottd:game`. Retired from
    /// `src/tests/cargo_registry.cpp`, with its expected values.
    #[test]
    fn setup_and_lookup_are_process_wide() {
        let _registry = TestCargoRegistry::new();
        let cargo = CargoType::from_base(11);
        let food = || {
            (
                openttd_rust_cargo_by_label(CargoLabel::CT_FOOD.base()),
                get_climate_dependent_cargo_translation_table().as_slice()[11],
                cargo_mask().has_bit(cargo),
                openttd_rust_cargo_is_default_abi(cargo.base()),
                cargo_spec_get(cargo).label(),
            )
        };
        let setup = |climate| {
            std::thread::spawn(move || {
                setup_cargo_for_climate(&crate::test_tables::SHARED, climate);
            })
            .join()
            .unwrap();
        };
        setup(LandscapeType::Arctic);
        assert_eq!(
            food(),
            (11, CargoLabel::CT_FOOD, true, 1, CargoLabel::CT_FOOD)
        );
        setup(LandscapeType::Temperate);
        assert_eq!(
            food(),
            (
                CargoType::INVALID_CARGO.base(),
                CargoLabel::CT_INVALID,
                false,
                0,
                CargoLabel::CT_INVALID
            )
        );
    }
}
