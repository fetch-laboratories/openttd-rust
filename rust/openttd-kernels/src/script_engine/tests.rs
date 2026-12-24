/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ScriptEngine` and `ScriptEventEnginePreview` where no scenario shows them: an engine only
//! its vehicles keep valid, the widest aircraft range, equal capacities, the passenger
//! restriction no stock engine has, and an engine preview. Expectations are
//! `script_engine.cpp`'s and `script_event_types.cpp`'s.

use super::*;
use crate::cargotype::{CargoClass, CargoClasses, CargoSpec};
use crate::company_type::{CompanyMask, Owner};
use crate::engine::Lifecycle;
use crate::engine::records::{AircraftVehicleInfo, RailVehicleInfo, VehicleInfo};
use crate::landscape_type::{LandscapeType, LandscapeTypes};
use crate::script_event_types::ScriptEventEnginePreview;
use crate::script_host::test_support::{last_error, with_active_host};
use crate::script_object::test_support::{COMPANY, Fixture};
use crate::script_types::ScriptErrorType;
use crate::test_kit::{TestEngines, leak};
use std::cell::Cell;
use std::ptr;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static COMPANIES: Cell<*const crate::company::Services> = const { Cell::new(ptr::null()) };
    static ENGINES: Cell<*const engine::Services> = const { Cell::new(ptr::null()) };
    static RESOLVER: Cell<*const crate::newgrf_vehicle::Services> = const { Cell::new(ptr::null()) };
}
extern "C" fn companies() -> *const crate::company::Services {
    COMPANIES.get()
}
extern "C" fn engines() -> *const engine::Services {
    ENGINES.get()
}
extern "C" fn resolver() -> *const crate::newgrf_vehicle::Services {
    RESOLVER.get()
}

/// The fixture's engine ID.
pub(crate) const ENGINE: EngineID = EngineID::from_base(0x0123);

/// An enabled temperate engine of `kind` that no company may buy.
pub(crate) fn record(kind: GameVehicleType, vehicle_info: VehicleInfo) -> Lifecycle {
    let mut e = Lifecycle::default();
    e.r#type = kind;
    e.vehicle_info_type = kind;
    e.vehicle_info = vehicle_info;
    e.info.climates = LandscapeTypes::from_element(LandscapeType::Temperate).base();
    e.info.string_id = 0;
    e
}

/// The host table over `record` as engine [`ENGINE`], in the temperate climate, with
/// [`COMPANY`] the only company; the fixture keeps the map installed.
fn host(fixture: &Fixture, record: Lifecycle) -> (Services, EngineRef) {
    host_with(
        fixture,
        record,
        &crate::settings_type::SettingAddresses::NULL,
        crate::test_tables::VEHICLE.orders,
    )
}

/// [`host`] over the other settings `settings` addresses, with `orders` the vehicle table's
/// orders getter.
#[expect(unsafe_code, reason = "the fixture's leaked company identity table")]
pub(crate) fn host_with(
    fixture: &Fixture,
    record: Lifecycle,
    settings: &crate::settings_type::SettingAddresses,
    orders: extern "C" fn() -> *const crate::orders::Leaves,
) -> (Services, EngineRef) {
    let mut pool = TestEngines::new();
    let e = pool.add(ENGINE, record);
    let pool = leak(pool).slot();
    let settings = leak(crate::settings_type::SettingAddresses {
        landscape: leak(LandscapeType::Temperate.to_underlying()),
        ..*settings
    });
    let shared = leak(crate::services::Services {
        settings,
        ..*fixture.shared
    });
    let vehicles = leak(crate::vehicle::VehicleServices {
        newgrf: resolver,
        engine_pool: pool,
        orders,
        ..crate::test_tables::VEHICLE
    });
    let mut capabilities = engine_capabilities::TEST_TABLE.with_pool(pool);
    capabilities.vehicles = vehicles;
    capabilities.shared = shared;
    let capabilities = leak(capabilities);
    // The engines have no sprite group, so every callback fails.
    RESOLVER.set(leak(
        crate::newgrf_vehicle::TEST_TABLE
            .with_capabilities(capabilities)
            .with_inert_randomisation(),
    ));
    let company = leak(crate::company::Services {
        // SAFETY: The fixture's table is leaked.
        identity: unsafe { &*(shared.company_identity)() },
        shared,
        engines,
        ..crate::test_tables::COMPANY
    });
    COMPANIES.set(company);
    ENGINES.set(leak(engine::Services {
        capabilities,
        company,
        shared,
        ..crate::test_tables::ENGINE
    }));
    let command = leak(crate::services::CommandServices {
        company: companies,
        shared,
        ..crate::test_tables::COMMANDS
    });
    (Services { command }, e)
}

/// An engine the company can no longer buy stays valid while one of its vehicles has it, which
/// the company-wide statistics count, and is invalid at zero; neither sets an error. A deity
/// needs only an enabled engine, and an invalid company is refused with its error.
#[test]
fn an_engine_in_use_stays_valid_until_its_last_vehicle_goes() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let fixture = Fixture::new();
    let ship = record(
        GameVehicleType::VEH_SHIP,
        VehicleInfo {
            ship: crate::engine::records::ShipVehicleInfo::default(),
        },
    );
    let (s, e) = host(&fixture, ship);
    let counts = CompanyRef::get(s.command.shared, COMPANY).group_all(GameVehicleType::VEH_SHIP);
    with_active_host(COMPANY, || {
        assert!(!is_valid_engine(&s, ENGINE));
        counts.add_num_engines(ENGINE, 1);
        assert!(is_valid_engine(&s, ENGINE));
        assert!(!is_buildable(&s, ENGINE));
        assert_eq!(get_vehicle_type(&s, ENGINE), VehicleType::VT_WATER);
        counts.add_num_engines(ENGINE, -1);
        assert!(!is_valid_engine(&s, ENGINE));
        assert_eq!(get_vehicle_type(&s, ENGINE), VehicleType::VT_INVALID);
        assert_eq!(last_error(), ScriptErrorType::ERR_NONE);
    });
    with_active_host(Owner::OWNER_DEITY, || {
        assert!(is_valid_engine(&s, ENGINE));
        assert!(!is_valid_engine(&s, EngineID::from_base(0x0124)));
        e.info().set_climates(LandscapeTypes::from_base(0));
        assert!(!is_valid_engine(&s, ENGINE));
        assert_eq!(last_error(), ScriptErrorType::ERR_NONE);
    });
    with_active_host(crate::company_type::CompanyID::from_base(14), || {
        assert!(!is_valid_engine(&s, ENGINE));
        assert_eq!(
            last_error(),
            ScriptErrorType::ERR_PRECONDITION_INVALID_COMPANY
        );
    });
}

/// `GetMaximumOrderDistance` squares the `uint16_t` range as `SQInteger`.
#[test]
fn the_widest_range_squares_without_overflow() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let fixture = Fixture::new();
    let aircraft = record(
        GameVehicleType::VEH_AIRCRAFT,
        VehicleInfo {
            aircraft: AircraftVehicleInfo {
                max_range: u16::MAX,
                ..AircraftVehicleInfo::default()
            },
        },
    );
    let (s, _) = host(&fixture, aircraft);
    with_active_host(Owner::OWNER_DEITY, || {
        assert_eq!(get_maximum_order_distance(&s, ENGINE), 4_294_836_225);
    });
}

/// `GetCargoType` takes the first of equal maximum capacities, and no cargo when all are zero.
#[test]
fn equal_capacities_give_the_first_cargo() {
    let mut cap: CargoArray = [0; 64];
    assert_eq!(first_maximum(&cap), CargoType::INVALID_CARGO);
    cap[2] = 10;
    cap[5] = 30;
    cap[9] = 30;
    cap[63] = 20;
    assert_eq!(first_maximum(&cap), CargoType::from_base(5));
}

/// `CanPullCargo` of an engine for passenger use only takes a passenger cargo and refuses
/// another; an unrestricted engine takes both, and neither an undefined cargo.
#[test]
fn a_passenger_only_engine_pulls_only_passenger_cargoes() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let fixture = Fixture::new();
    let _registry = crate::cargo_registry::TestCargoRegistry::new()
        .spec(
            0,
            CargoSpec {
                bitnum: 0,
                classes: CargoClasses::from_element(CargoClass::Passengers),
                ..CargoSpec::DEFAULT
            },
        )
        .spec(
            1,
            CargoSpec {
                bitnum: 1,
                classes: CargoClasses::from_element(CargoClass::Bulk),
                ..CargoSpec::DEFAULT
            },
        );
    let train = record(
        GameVehicleType::VEH_TRAIN,
        VehicleInfo {
            rail: RailVehicleInfo::default(),
        },
    );
    let (s, e) = host(&fixture, train);
    with_active_host(Owner::OWNER_DEITY, || {
        for (ai_passenger_only, expected) in [(0, [true, true, false]), (1, [true, false, false])] {
            e.rail_veh_info().set_ai_passenger_only(ai_passenger_only);
            assert_eq!(
                [0, 1, 2].map(|c| can_pull_cargo(&s, ENGINE, CargoType::from_base(c))),
                expected
            );
        }
    });
}

/// A previewed engine no company owns answers through the event while `ScriptEngine` refuses
/// it. `AcceptPreview` plans the engine's ID, refuses a disabled engine without an error, and
/// an invalid company with one before it looks at the engine.
#[test]
fn a_preview_answers_for_an_engine_no_company_owns() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let fixture = Fixture::new();
    let ship = record(
        GameVehicleType::VEH_SHIP,
        VehicleInfo {
            ship: crate::engine::records::ShipVehicleInfo {
                max_speed: 48,
                ..crate::engine::records::ShipVehicleInfo::default()
            },
        },
    );
    let (s, e) = host(&fixture, ship);
    assert_eq!(e.company_avail(), CompanyMask::from_base(0));
    let event = ScriptEventEnginePreview { engine: ENGINE };
    with_active_host(COMPANY, || {
        assert_eq!(get_max_speed(&s, ENGINE), -1);
        assert_eq!(event.get_max_speed(&s), 24);
        assert_eq!(event.get_vehicle_type(&s), VehicleType::VT_WATER);

        let mut plan = CommandPlan::new();
        assert!(event.accept_preview(&s, &mut plan));
        assert_eq!(plan.packed(), ENGINE.base().to_le_bytes());

        e.info().set_climates(LandscapeTypes::from_base(0));
        let mut plan = CommandPlan::new();
        assert!(!event.accept_preview(&s, &mut plan));
        assert_eq!(plan.packed(), []);
        assert_eq!(event.get_max_speed(&s), -1);
        assert_eq!(event.get_vehicle_type(&s), VehicleType::VT_INVALID);
        assert_eq!(last_error(), ScriptErrorType::ERR_NONE);
    });
    with_active_host(crate::company_type::CompanyID::from_base(14), || {
        assert!(!event.accept_preview(&s, &mut CommandPlan::new()));
        assert_eq!(
            last_error(),
            ScriptErrorType::ERR_PRECONDITION_INVALID_COMPANY
        );
    });
}
