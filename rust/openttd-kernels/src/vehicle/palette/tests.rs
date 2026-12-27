/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The answers of the callback for the colour map that no file of the scenes gives: an unchanged
//! map, and one for a vehicle of an invalid company.
use super::*;
use crate::newgrf_spritegroup::{ResolverObject, ResolverResult, ResultValue, SpriteGroup};
use crate::test_kit::{TestEngines, leak};
use crate::vehicle::VehicleServices;
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_type::VehicleType;
use std::cell::Cell;

const ENGINE: EngineID = EngineID::from_base(0);

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// What the callback answers, and how often it was asked.
    static ANSWER: Cell<u16> = const { Cell::new(CALLBACK_FAILED) };
    static ASKED: Cell<u32> = const { Cell::new(0) };
    static VEHICLES: Cell<*const VehicleServices> = const { Cell::new(std::ptr::null()) };
    static NEWGRF: Cell<*const crate::newgrf_vehicle::Services> =
        const { Cell::new(std::ptr::null()) };
}
#[expect(unsafe_code, reason = "the evaluating record")]
extern "C" fn answer(_: *const SpriteGroup, ro: *mut ResolverObject) -> ResultValue {
    // SAFETY: The evaluator passes its live record.
    let callback = unsafe { (*ro).callback };
    assert_eq!(callback, CallbackID::CBID_VEHICLE_COLOUR_MAPPING);
    ASKED.set(ASKED.get() + 1);
    match ANSWER.get() {
        CALLBACK_FAILED => ResolverResult::Monostate.into(),
        answer => ResolverResult::CallbackResult(answer).into(),
    }
}
extern "C" fn groups() -> *const crate::newgrf_spritegroup::Services {
    leak(crate::newgrf_spritegroup::native_table(answer))
}
extern "C" fn vehicles() -> *const VehicleServices {
    VEHICLES.get()
}
extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
    NEWGRF.get()
}

/// `GetEngineColourMap` (`vehicle.cpp`): 0x4000 stands for the default map, and the map of an
/// invalid company is asked for each time, since it is not kept. A map without bit 14 needs no
/// company and is kept.
#[test]
fn a_map_without_a_company_is_kept_only_if_the_callback_gives_it_whole() {
    let mut engine = Box::new(crate::engine::Lifecycle::default());
    engine.r#type = VehicleType::VEH_SHIP;
    engine.vehicle_info_type = VehicleType::VEH_SHIP;
    engine.info.callback_mask = crate::newgrf_callbacks::VehicleCallbackMasks::from_element(
        VehicleCallbackMask::ColourRemap,
    )
    .base();
    let engine = Box::into_raw(engine);
    crate::newgrf_vehicle::give_test_group(engine);
    let engine_pool = TestEngines::one(ENGINE, engine);
    let shared = leak(crate::services::Services {
        vehicles,
        ..crate::test_tables::SHARED
    });
    NEWGRF.set(leak(
        crate::newgrf_vehicle::TEST_TABLE
            .with_capabilities(leak(
                crate::engine_capabilities::test_table_with_shared(shared).with_pool(engine_pool),
            ))
            .with_shared(shared)
            .with_sprite_groups(groups),
    ));
    VEHICLES.set(leak(VehicleServices {
        engine_pool,
        maintenance: leak(maintenance::Services {
            company: &crate::test_tables::COMPANY_IDENTITY,
            ..crate::test_tables::MAINTENANCE
        }),
        newgrf,
        ..crate::test_tables::VEHICLE
    }));
    crate::services_assert::bind_test_services(shared, true);

    let v = VehicleRef::of(VehicleRecord::new(
        std::ptr::null_mut(),
        VehicleType::VEH_SHIP,
    ));
    v.set_engine_type(ENGINE);
    v.set_owner(CompanyID::from_base(3));
    // The answer, the map, and whether the vehicle keeps it.
    for (answer, map, kept) in [
        (0x4000, PALETTE_RECOLOUR_START, false),
        (0x4000 + 900, 900, false),
        (CALLBACK_FAILED, PALETTE_RECOLOUR_START, false),
        (900, 900, true),
    ] {
        ANSWER.set(answer);
        ASKED.set(0);
        v.set_colourmap(PAL_NONE);
        for _ in 0..2 {
            assert_eq!(get_vehicle_palette(v), map, "{answer:#x}");
        }
        let (colourmap, asked) = if kept { (map, 1) } else { (PAL_NONE, 2) };
        assert_eq!((v.colourmap(), ASKED.get()), (colourmap, asked));
    }
}
