/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `GetRefitCost` with its callback, whose vehicle is that of a live refit, or null for the
//! estimate of a clone. Expectations are `vehicle_cmd.cpp`'s.
use super::*;
use crate::cargo_registry::TestCargoRegistry;
use crate::cargotype::{CargoClass, CargoClasses, CargoSpec};
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
use crate::newgrf_spritegroup::{ResolverObject, ResolverResult, ResultValue, SpriteGroup};
use crate::test_kit::{TestEngines, leak};
use std::cell::Cell;
use std::ptr;

const ENGINE: EngineID = EngineID::from_base(27);
const MAIL: CargoType = CargoType::from_base(2);

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static ANSWER: Cell<u16> = const { Cell::new(CALLBACK_FAILED) };
    /// The callback's first parameter, and whether it has a vehicle.
    static ASKED: Cell<Option<(u32, bool)>> = const { Cell::new(None) };
    static NEWGRF: Cell<*const crate::newgrf_vehicle::Services> =
        const { Cell::new(ptr::null()) };
    static COST: Cell<Option<(u8, i64)>> = const { Cell::new(None) };
}
#[expect(unsafe_code, reason = "the evaluating record")]
extern "C" fn answer(_: *const SpriteGroup, ro: *mut ResolverObject) -> ResultValue {
    // SAFETY: The evaluator passes its live record and bound vehicle scope.
    let (callback, param1, scope) = unsafe {
        (
            (*ro).callback,
            (*ro).callback_param1,
            crate::newgrf_vehicle::test_self_scope(ro),
        )
    };
    assert_eq!(callback, CallbackID::CBID_VEHICLE_REFIT_COST);
    ASKED.set(Some((param1, !scope.v.is_null())));
    match ANSWER.get() {
        CALLBACK_FAILED => ResolverResult::Monostate,
        result => ResolverResult::CallbackResult(result),
    }
    .into()
}
extern "C" fn groups() -> *const crate::newgrf_spritegroup::Services {
    leak(crate::newgrf_spritegroup::native_table(answer))
}
fn newgrf() -> *const crate::newgrf_vehicle::Services {
    NEWGRF.get()
}
extern "C" fn expense_money(_: *mut CommandCost, expense: u8, money: i64) {
    COST.set(Some((expense, money)));
}

/// The callback gives a signed factor of 14 bits and the automatic refit's bit; when it fails
/// the property counts for another cargo only, and a free one may be automatic. A wagon's price
/// is doubled. No draw is made: the table's `random` is unreachable.
#[test]
#[expect(
    unsafe_code,
    reason = "calls the body with the test's own tables and vehicle"
)]
fn the_refit_cost_asks_with_or_without_a_vehicle() {
    let _registry = TestCargoRegistry::new().spec(
        MAIL.base(),
        CargoSpec {
            classes: CargoClasses::from_element(CargoClass::Mail),
            ..CargoSpec::DEFAULT
        },
    );
    let mut file = crate::newgrf::GRFFile::new();
    file.cargo_map[usize::from(MAIL.base())] = 9;
    let mut record = crate::engine::Lifecycle::default();
    record.r#type = VehicleType::VEH_TRAIN;
    record.vehicle_info_type = VehicleType::VEH_TRAIN;
    record.info.refit_cost = 20;
    record.vehicle_info = crate::engine::records::VehicleInfo {
        rail: crate::engine::records::RailVehicleInfo {
            railveh_type: RailVehicleTypes::RAILVEH_WAGON.to_underlying(),
            ..crate::engine::records::RailVehicleInfo::default()
        },
    };
    let mut engines = TestEngines::new();
    let e = engines.add(ENGINE, record);
    e.grf_prop().set_grf_file(leak(file));
    crate::newgrf_vehicle::give_test_group(e.as_ptr());
    let pool = leak(engines).slot();
    let shared = &crate::test_tables::SHARED;
    let capabilities =
        leak(crate::engine_capabilities::test_table_with_shared(shared).with_pool(pool));
    NEWGRF.set(leak(
        crate::newgrf_vehicle::TEST_TABLE
            .with_capabilities(capabilities)
            .with_sprite_groups(groups),
    ));
    let s = Services {
        capabilities,
        common: leak(CommonServices {
            base: leak(super::super::TransactionServices {
                cost: leak(crate::services::CommandCostServices {
                    expense_money,
                    ..crate::test_tables::COMMAND_COSTS
                }),
                ..crate::test_tables::VEHICLE_TRANSACTION
            }),
            vehicles: leak(crate::vehicle::VehicleServices {
                engine_pool: pool,
                newgrf: newgrf(),
                ..crate::test_tables::VEHICLE
            }),
            ..crate::test_tables::VEHICLE_COMMON
        }),
        ..Services::TEST_TABLE
    };
    let earlier = crate::economy_func::tests::set_price(Price::PR_BUILD_VEHICLE_WAGON, 1024);
    let v = VehicleRef::of(VehicleRecord::new(ptr::null_mut(), VehicleType::VEH_TRAIN));
    v.set_engine_type(ENGINE);
    let expense = ExpensesType::EXPENSES_TRAIN_RUN.to_underlying();
    for (answer, cargo, vehicle, cost, automatic) in [
        (0x40, MAIL, true, 128, false),
        (0x40, MAIL, false, 128, false),
        (0x4001, MAIL, true, 2, true),
        // -1 in 14 bits.
        (0x3FFF, MAIL, false, -2, false),
        (CALLBACK_FAILED, CargoType::from_base(0), true, 40, false),
        (CALLBACK_FAILED, MAIL, true, 0, false),
        (CALLBACK_FAILED, MAIL, false, 40, false),
    ] {
        v.set_cargo_type(cargo);
        ANSWER.set(answer);
        ASKED.set(None);
        // SAFETY: The test's own tables and vehicle; the recorder ignores the null cost.
        let allowed =
            unsafe { get_refit_cost(&s, ptr::null_mut(), vehicle.then_some(v), ENGINE, MAIL, 3) };
        assert_eq!((COST.take(), allowed), (Some((expense, cost)), automatic));
        // The cargo's classes, the subtype and the file's own cargo.
        assert_eq!(ASKED.get(), Some((0x0002_0309, vehicle)));
        assert_eq!(v.cargo_type(), cargo);
    }
    crate::economy_func::tests::set_price(Price::PR_BUILD_VEHICLE_WAGON, earlier);
}

/// `RefitVehicle`'s per-vehicle refit gate (`src/vehicle_cmd.cpp:414`) and `CmdRefitVehicle`'s
/// `NUM_CARGO` refusal (`src/vehicle_cmd.cpp:551`).
#[test]
fn vehicle_refit_eligibility_and_cargo_bounds() {
    use crate::cargo_type::CargoTypes;
    use crate::engine_type::{EngineMiscFlag, EngineMiscFlags};

    let passengers = CargoType::from_base(0);
    let goods = CargoType::from_base(5);
    let mut mask = CargoTypes::from_base(0);
    mask.set_bit(goods);
    mask.set_bit(MAIL);
    let manual_only = EngineMiscFlags::EMPTY;
    let auto_ok = EngineMiscFlags::from_element(EngineMiscFlag::AutoRefit);

    // Excluded cargo (e.g. Passengers on a Goods+Mail engine) is not refittable -> zero added cap.
    assert!(!is_vehicle_refittable_to(
        mask,
        manual_only,
        passengers,
        false
    ));
    assert!(!is_vehicle_refittable_to(mask, auto_ok, passengers, true));
    // Included cargo is refittable manually; automatic refitting requires `AutoRefit`.
    assert!(is_vehicle_refittable_to(mask, manual_only, MAIL, false));
    assert!(!is_vehicle_refittable_to(mask, manual_only, MAIL, true));
    assert!(is_vehicle_refittable_to(mask, auto_ok, MAIL, true));

    // `CmdRefitVehicle` accepts `0..NUM_CARGO` and rejects `NUM_CARGO` (64) and `INVALID_CARGO`.
    assert!(is_valid_refit_cargo(CargoType::from_base(0)));
    assert!(is_valid_refit_cargo(CargoType::from_base(
        CargoType::NUM_CARGO.base() - 1
    )));
    assert!(!is_valid_refit_cargo(CargoType::NUM_CARGO));
    assert!(!is_valid_refit_cargo(CargoType::INVALID_CARGO));
}
