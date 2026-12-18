/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the loader's statics and of what `FinaliseEngineArray` writes that no scenario
//! distinguishes. The tests share the process-wide `_engine_mngr.mappings`, `_gted` and
//! `_list_order_changes`, so each takes [`lock`] and resets what it reads.
use super::*;
use crate::engine::records::RailVehicleInfo;
use crate::engine_type::{EngineClass, EngineMiscFlag, EngineMiscFlags};
use crate::rail_type::RailTypes;
use std::cell::{Cell, RefCell};
use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};
mod mappings;

/// The lock every test of this module and of `properties`' holds while it uses the loader's
/// statics.
pub(super) fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
#[allow(unsafe_code)] // Elements of `_gted` under the module's contract.
fn loading_state_and_order_queue_cross_serialized_threads() {
    let _lock = lock();
    let one = EngineID::from_base(1);
    resize_gted(3);
    unsafe {
        (*gted(one)).cargo_allowed = CargoClasses::from_base(123);
        (*gted(one))
            .railtypelabels
            .push(RailTypeLabel::RAILTYPE_LABEL_RAIL);
        (*gted(one)).update_refittability(false);
    }
    alter_vehicle_list_order(one, 7);
    std::thread::spawn(move || unsafe {
        assert_eq!((*gted(one)).cargo_allowed, CargoClasses::from_base(123));
        assert_eq!((*gted(one)).refittability, Refittability::EMPTY);
        assert_eq!((&*LIST_ORDER_CHANGES.get())[0].target, 7);
        (*gted(one)).update_refittability(true);
        (*gted(one)).ctt_include_mask = CargoTypes::from_base(7);
        alter_vehicle_list_order(EngineID::from_base(2), 8);
    })
    .join()
    .unwrap();
    resize_gted(70);
    unsafe {
        assert_eq!((*gted(one)).ctt_include_mask, CargoTypes::from_base(7));
        assert_eq!(
            (&(*gted(one)).railtypelabels)[0],
            RailTypeLabel::RAILTYPE_LABEL_RAIL
        );
        assert_eq!((*gted(one)).refittability, Refittability::NONEMPTY);
        (*gted(one)).update_refittability(false);
        assert_eq!((*gted(one)).refittability, Refittability::NONEMPTY);
        assert_eq!(
            (*gted(EngineID::from_base(69))).refittability,
            Refittability::UNSET
        );
        assert_eq!(
            (&*LIST_ORDER_CHANGES.get())[1].engine,
            EngineID::from_base(2)
        );
        assert_eq!((&*LIST_ORDER_CHANGES.get())[1].target, 8);
    }
    unsafe { (*GTED.get()).clear() };
    resize_gted(3);
    unsafe {
        assert_eq!((*gted(one)).cargo_allowed, CargoClasses::EMPTY);
        assert_eq!((*gted(one)).railtypelabels, [] as [RailTypeLabel; 0]);
        assert!((*gted(one)).defaultcargo_grf.is_null());
        (*LIST_ORDER_CHANGES.get()).clear();
        (*GTED.get()).clear();
    }
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static ENGINES: RefCell<Vec<*mut Lifecycle>> = const { RefCell::new(Vec::new()) };
}

extern "C" fn engine_by_id(id: u16) -> *const Lifecycle {
    ENGINES.with(|e| {
        e.borrow()
            .get(usize::from(id))
            .map_or(ptr::null(), |&e| e.cast_const())
    })
}
extern "C" fn engine_id(record: *const Lifecycle) -> u16 {
    ENGINES.with(|e| {
        let index = e.borrow().iter().position(|&r| ptr::eq(r, record)).unwrap();
        u16::try_from(index).unwrap()
    })
}
extern "C" fn engine_next(from: u32) -> *const Lifecycle {
    engine_by_id(u16::try_from(from).unwrap_or(u16::MAX))
}
/// The `NewGRF` file of every fixture engine, named `fixture.grf`, live for the process.
pub(super) fn file() -> *const crate::newgrf::GRFFile {
    use std::sync::atomic::{AtomicPtr, Ordering};
    static FILE: AtomicPtr<crate::newgrf::GRFFile> = AtomicPtr::new(ptr::null_mut());
    let file = FILE.load(Ordering::SeqCst);
    if !file.is_null() {
        return file;
    }
    let mut record = crate::newgrf::GRFFile::new();
    record.filename = crate::industrytype::NativeVec::from_vec(b"fixture.grf".to_vec());
    let record = Box::into_raw(Box::new(record));
    // A thread that loses the race leaks its record.
    match FILE.compare_exchange(ptr::null_mut(), record, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(_) => record,
        Err(existing) => existing,
    }
}
extern "C" fn vehicle_resolver() -> *const crate::newgrf_vehicle::Services {
    &crate::newgrf_vehicle::TEST_TABLE
}

/// The settings `FinaliseEngineArray` reads, each a cell the catalog points at.
pub(super) struct Settings {
    climate: Cell<u8>,
    dynamic_engines: Cell<bool>,
}

/// The loading table over the pool `engines` in the temperate climate without dynamic
/// engines, and the original's mappings for `counts` default engines of each vehicle type.
pub(super) fn fixture(
    engines: Vec<Lifecycle>,
    counts: [u8; 4],
) -> (&'static Services, &'static Settings) {
    ENGINES.with(|e| {
        *e.borrow_mut() = engines
            .into_iter()
            .map(|r| Box::into_raw(Box::new(r)))
            .collect();
    });
    let values: &'static Settings = Box::leak(Box::new(Settings {
        climate: Cell::new(LandscapeType::Temperate.to_underlying()),
        dynamic_engines: Cell::new(false),
    }));
    let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
        landscape: values.climate.as_ptr(),
        dynamic_engines: values.dynamic_engines.as_ptr(),
        ..crate::settings_type::SettingAddresses::NULL
    }));
    let shared: &'static Shared = Box::leak(Box::new(Shared {
        settings,
        ..crate::test_tables::SHARED
    }));
    let vehicles = Box::leak(Box::new(crate::vehicle::VehicleServices {
        newgrf: vehicle_resolver,
        ..crate::test_tables::VEHICLE
    }));
    let mut capabilities = crate::engine_capabilities::TEST_TABLE;
    capabilities.vehicles = vehicles;
    capabilities.engine = engine_by_id;
    capabilities.engine_if_valid = engine_by_id;
    capabilities.id = engine_id;
    capabilities.next = engine_next;
    capabilities.shared = shared;
    let capabilities = Box::leak(Box::new(capabilities));
    let identity = Box::leak(Box::new(crate::company_identity::Services {
        capabilities,
        shared,
        ..crate::test_tables::COMPANY_IDENTITY
    }));
    let counts: &'static [u8; 4] = Box::leak(Box::new(counts));
    let s: &'static Services = Box::leak(Box::new(Services {
        capabilities,
        identity,
        shared,
        engine_counts: counts.as_ptr(),
        ..TEST_TABLE
    }));
    reset_to_default_mapping(s);
    (s, values)
}

/// A train engine record of `railveh_type` and `engclass` with `misc_flags`, available in
/// `climates`, carrying cargo type 0 on no rail type, defined by the stand-in file with the
/// `NewGRF` variant `variant_id`.
fn train(
    railveh_type: RailVehicleTypes,
    engclass: EngineClass,
    misc_flags: EngineMiscFlags,
    climates: LandscapeTypes,
    variant_id: EngineID,
) -> Lifecycle {
    let mut e = Lifecycle::default();
    e.r#type = VehicleType::VEH_TRAIN;
    e.vehicle_info_type = VehicleType::VEH_TRAIN;
    e.info.climates = climates.base();
    e.info.cargo_type = 0;
    e.info.misc_flags = misc_flags.base();
    e.info.variant_id = variant_id;
    e.bindings.grf_prop.grffile = file().cast();
    e.vehicle_info.rail = RailVehicleInfo {
        railveh_type: railveh_type.to_underlying(),
        engclass: engclass.to_underlying(),
        railtypes: RailTypes::EMPTY.base(),
        ..RailVehicleInfo::default()
    };
    e
}

/// The fixture engine `id`.
pub(super) fn engine(id: u16) -> EngineRef {
    EngineRef::of(engine_by_id(id))
}

/// `FinaliseEngineArray` sets `IsFolded` together with `HasVariants` on a variant's parent,
/// and resolves a cycle as the original's two passes do: C's walk returns to C, so C loses
/// its variant and gets no flag from its own pass; D's walk then reaches C, whose variant is
/// now invalid, so D keeps C and C gets both flags. The scenarios read only `HasVariants`
/// and count the cleared cycles.
#[test]
fn finalise_engine_array_folds_each_parent_and_breaks_a_cycle_at_its_first_engine() {
    let _lock = lock();
    let none = LandscapeTypes::EMPTY;
    let engine_only = |variant| {
        train(
            RailVehicleTypes::RAILVEH_SINGLEHEAD,
            EngineClass::EC_DIESEL,
            EngineMiscFlags::EMPTY,
            none,
            variant,
        )
    };
    // The local IDs are the default mappings', so each names the engine of that index.
    let (s, _) = fixture(
        vec![
            engine_only(EngineID::from_base(1)),
            engine_only(EngineID::Invalid),
            engine_only(EngineID::from_base(3)),
            engine_only(EngineID::from_base(2)),
        ],
        [4, 0, 0, 0],
    );
    finalise_engine_array(s);
    let both = EngineDisplayFlags::from_element(EngineDisplayFlag::HasVariants)
        | EngineDisplayFlags::from_element(EngineDisplayFlag::IsFolded);
    assert_eq!(engine(0).display_flags(), EngineDisplayFlags::EMPTY);
    assert_eq!(engine(0).info().variant_id(), EngineID::from_base(1));
    assert_eq!(engine(1).display_flags(), both);
    assert_eq!(engine(2).display_flags(), both);
    assert_eq!(engine(2).info().variant_id(), EngineID::Invalid);
    assert_eq!(engine(3).display_flags(), EngineDisplayFlags::EMPTY);
    assert_eq!(engine(3).info().variant_id(), EngineID::from_base(2));
    clear_mapping();
}

/// `FinaliseEngineArray` sets exactly the liveries of one engine's scheme: an engine's own,
/// the freight wagon's and the passenger wagon's of its traction, and none for a wagon or an
/// engine outside the climate. The scenarios compare only the union over all engines.
#[test]
fn finalise_engine_array_sets_the_liveries_of_each_engine() {
    let _lock = lock();
    let temperate = LandscapeTypes::from_element(LandscapeType::Temperate);
    let bits = |schemes: &[LiveryScheme]| {
        schemes
            .iter()
            .fold(0, |m, ls| m | (1_u64 << ls.to_underlying()))
    };
    let mu = EngineMiscFlags::from_element(EngineMiscFlag::RailIsMU);
    for (record, expected) in [
        (
            train(
                RailVehicleTypes::RAILVEH_SINGLEHEAD,
                EngineClass::EC_DIESEL,
                EngineMiscFlags::EMPTY,
                temperate,
                EngineID::Invalid,
            ),
            bits(&[
                LiveryScheme::LS_DIESEL,
                LiveryScheme::LS_FREIGHT_WAGON,
                LiveryScheme::LS_PASSENGER_WAGON_DIESEL,
            ]),
        ),
        (
            train(
                RailVehicleTypes::RAILVEH_SINGLEHEAD,
                EngineClass::EC_DIESEL,
                mu,
                temperate,
                EngineID::Invalid,
            ),
            bits(&[
                LiveryScheme::LS_DMU,
                LiveryScheme::LS_FREIGHT_WAGON,
                LiveryScheme::LS_PASSENGER_WAGON_DIESEL,
            ]),
        ),
        (
            train(
                RailVehicleTypes::RAILVEH_WAGON,
                EngineClass::EC_DIESEL,
                EngineMiscFlags::EMPTY,
                temperate,
                EngineID::Invalid,
            ),
            0,
        ),
        (
            train(
                RailVehicleTypes::RAILVEH_SINGLEHEAD,
                EngineClass::EC_DIESEL,
                EngineMiscFlags::EMPTY,
                LandscapeTypes::from_element(LandscapeType::Arctic),
                EngineID::Invalid,
            ),
            0,
        ),
    ] {
        let _features = crate::newgrf::testing::loaded_features();
        let (s, _) = fixture(vec![record], [1, 0, 0, 0]);
        finalise_engine_array(s);
        assert_eq!(crate::newgrf::used_liveries(), expected);
    }
    clear_mapping();
}
