/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `UpdateDisableElrailSettingState` over engines and trains of the tests' own. Expected values
//! come from the pinned `elrail.cpp`; `session-lifecycle` compares the companies' rail types and
//! the `ConsistChanged` of the setting's callback in a loaded game.

use std::cell::{Cell, RefCell};

use super::*;
use crate::engine_type::EngineID;
use crate::test_kit::{TestCompanies, TestEngines, TestVehicles, leak};
use crate::vehicle::VehicleRef;
use crate::vehicle_base::VehicleRecord;
use crate::window::installed::{NO_WINDOWS, RustWindows, install};

const RAIL: RailTypes = RailTypes::from_element(RailType::RAILTYPE_RAIL);
const ELECTRIC: RailTypes = RailTypes::from_element(RailType::RAILTYPE_ELECTRIC);
const MONO: RailTypes = RailTypes::from_element(RailType::RAILTYPE_MONO);

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The argument of the last `ReinitGuiAfterToggleElrail`.
    static REINITIALIZED: Cell<Option<bool>> = const { Cell::new(None) };
    static TRAINS: RefCell<TestVehicles> = RefCell::new(TestVehicles::new());
}
static WINDOWS: RustWindows = RustWindows {
    reinit_gui_after_toggle_elrail: |disable| REINITIALIZED.set(Some(disable)),
    ..NO_WINDOWS
};
extern "C" fn availability() -> *const crate::type_availability::Services {
    leak(crate::test_tables::TYPE_AVAILABILITY)
}

/// Train `index` of `types`, compatible with the same.
#[expect(unsafe_code, reason = "writes the fresh record's index")]
fn train(index: u32, types: RailTypes) -> Handle {
    let record = VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_TRAIN);
    crate::raw_field::write_field!(
        record,
        index,
        crate::vehicle_type::VehicleID::from_base(index)
    );
    let v = VehicleRef::of(record);
    TRAINS.with_borrow_mut(|trains| trains.put(v));
    let t = Handle::from_vehicle(v);
    t.set_railtypes(types);
    t.set_compatible_railtypes(types);
    t
}

/// Only an engine meant for electric rail changes with the setting. Disabling it makes the
/// electric trains rail trains for good: enabling it again leaves them so.
#[test]
fn the_setting_moves_electric_engines_and_trains_to_rail() {
    install(&WINDOWS);
    let mut engines = TestEngines::new();
    let engines_of = [(ELECTRIC, 0), (RAIL.with(ELECTRIC), 1), (MONO, 2)].map(|(intended, id)| {
        let mut record = crate::engine::Lifecycle::default();
        record.r#type = VehicleType::VEH_TRAIN;
        record.vehicle_info_type = VehicleType::VEH_TRAIN;
        let engine = engines.add(EngineID::from_base(id), record);
        engine.rail_veh_info().set_intended_railtypes(intended);
        engine.rail_veh_info().set_railtypes(intended);
        engine
    });
    let mut capabilities = crate::engine_capabilities::TEST_TABLE;
    capabilities.pool = engines.slot();
    let mut loading = crate::engine_loading::Services::TEST_TABLE;
    loading.capabilities = leak(capabilities);
    crate::test_kit::set_company_identity(
        TestCompanies::new()
            .leak()
            .identity(&crate::test_tables::COMPANY_IDENTITY),
    );
    let session = Services {
        engines: leak(loading),
        shared: leak(crate::services::Services {
            company_identity: crate::test_kit::company_identity,
            type_availability: availability,
            vehicle_pool: TRAINS.with_borrow(TestVehicles::slot),
            ..crate::test_tables::SHARED
        }),
        ..crate::test_tables::SESSION
    };
    let electric = train(0, ELECTRIC);
    let rail = train(1, RAIL);

    for (disable, expected) in [
        (true, [RAIL, RAIL, MONO]),
        (false, [ELECTRIC, RAIL.with(ELECTRIC), MONO]),
    ] {
        update_disable_elrail_setting_state(
            &session,
            &SchedulerServices::TEST_TABLE,
            disable,
            false,
        );
        assert_eq!(
            engines_of.map(|e| e.rail_veh_info().railtypes()),
            expected,
            "disable {disable}"
        );
        let state = |t: Handle| {
            (
                t.railtypes(),
                t.compatible_railtypes(),
                t.flags().test(VehicleRailFlag::AllowedOnNormalRail),
            )
        };
        assert_eq!(state(electric), (RAIL, RAIL.with(ELECTRIC), true));
        assert_eq!(state(rail), (RAIL, RAIL, false));
        assert_eq!(REINITIALIZED.take(), Some(disable));
    }
}
