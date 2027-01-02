/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `Engine`'s capacity gate, its price, running cost, range and life length queries.
//! Expectations are `engine.cpp`'s and `GetPrice`'s.
use super::*;
use crate::engine::records::{
    AircraftVehicleInfo, RailVehicleInfo, RoadVehicleInfo, ShipVehicleInfo, VehicleInfo,
};
use crate::newgrf_spritegroup::{ResolverObject, ResolverResult, ResultValue, SpriteGroup};
use crate::test_kit::{TestEngines, leak};
use std::cell::Cell;

#[cfg(test)] // `tools/ffi-bool-returns.py` reads this file without its parent.
mod capacity;

/// Carry the original native capability fixture's observations across reader retirement.
/// Decision results were observed from unchanged `Engine::CanCarryCargo` at
/// 14ec60f248547d4d062a1160f0fc26d742319888 for these exact six inputs, and
/// `GetDefaultCargoType` returns the stored cargo for each.
#[test]
fn can_carry_cargo_preserves_type_and_zero_capacity_gates() {
    for (kind, capacity, cargo, carries) in [
        (VehicleType::VEH_TRAIN, 0, 0, false),
        (VehicleType::VEH_TRAIN, 255, 0, true),
        (VehicleType::VEH_ROAD, 0, 0, false),
        (VehicleType::VEH_ROAD, 255, 255, false),
        (VehicleType::VEH_SHIP, 0, 0, true),
        (VehicleType::VEH_AIRCRAFT, 0, 255, false),
    ] {
        let mut record = Lifecycle::default();
        record.r#type = kind;
        record.vehicle_info_type = kind;
        record.vehicle_info = match kind {
            VehicleType::VEH_TRAIN => VehicleInfo {
                rail: RailVehicleInfo {
                    capacity,
                    ..RailVehicleInfo::default()
                },
            },
            VehicleType::VEH_ROAD => VehicleInfo {
                road: RoadVehicleInfo {
                    capacity,
                    ..RoadVehicleInfo::default()
                },
            },
            VehicleType::VEH_SHIP => VehicleInfo {
                ship: ShipVehicleInfo::default(),
            },
            _ => VehicleInfo {
                aircraft: AircraftVehicleInfo::default(),
            },
        };
        record.info.cargo_type = cargo;
        let engine = EngineRef::of(&raw const record);
        assert_eq!(can_carry_cargo(engine), carries);
        assert_eq!(engine.get_default_cargo_type(), CargoType::from_base(cargo));
    }
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The property callback's answer.
    static ANSWER: Cell<u16> = const { Cell::new(CALLBACK_FAILED) };
    /// The callbacks since the last take, each its engine, property and second parameter.
    static ASKED: std::cell::RefCell<Vec<(u16, u32, u32)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The engine's sprite group: record the callback and answer `ANSWER`.
#[expect(unsafe_code, reason = "the evaluating record")]
extern "C" fn answer(_: *const SpriteGroup, ro: *mut ResolverObject) -> ResultValue {
    // SAFETY: The evaluator passes its live record and bound vehicle scope.
    let (callback, param1, param2, scope) = unsafe {
        (
            (*ro).callback,
            (*ro).callback_param1,
            (*ro).callback_param2,
            crate::newgrf_vehicle::test_self_scope(ro),
        )
    };
    assert_eq!(callback, CallbackID::CBID_VEHICLE_MODIFY_PROPERTY);
    ASKED.with_borrow_mut(|asked| asked.push((scope.self_type.base(), param1, param2)));
    match ANSWER.get() {
        CALLBACK_FAILED => ResolverResult::Monostate.into(),
        result => ResolverResult::CallbackResult(result).into(),
    }
}
extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
    leak(crate::newgrf_spritegroup::native_table(answer))
}

/// Engine 123 of `kind` with cost factor 53, running cost 29 and maximum range 65535, whose
/// running cost class is `class`, tied to `file`.
fn priced(kind: VehicleType, class: Price, file: *const crate::newgrf::GRFFile) -> Lifecycle {
    let mut record = Lifecycle::default();
    record.r#type = kind;
    record.vehicle_info_type = kind;
    record.bindings.grf_prop.grffile = file.cast();
    record.vehicle_info = match kind {
        VehicleType::VEH_TRAIN => VehicleInfo {
            rail: RailVehicleInfo {
                railveh_type: RailVehicleTypes::RAILVEH_SINGLEHEAD.to_underlying(),
                running_cost_class: class.to_underlying(),
                cost_factor: 53,
                running_cost: 29,
                ..RailVehicleInfo::default()
            },
        },
        VehicleType::VEH_ROAD => VehicleInfo {
            road: RoadVehicleInfo {
                running_cost_class: class.to_underlying(),
                cost_factor: 53,
                running_cost: 29,
                ..RoadVehicleInfo::default()
            },
        },
        VehicleType::VEH_SHIP => VehicleInfo {
            ship: ShipVehicleInfo {
                cost_factor: 53,
                running_cost: 29,
                ..ShipVehicleInfo::default()
            },
        },
        _ => VehicleInfo {
            aircraft: AircraftVehicleInfo {
                cost_factor: 53,
                running_cost: 29,
                max_range: u16::MAX,
                ..AircraftVehicleInfo::default()
            },
        },
    };
    record
}

/// A capability table over engine 123, `record`, whose property callbacks reach [`answer`].
fn property_table(record: Lifecycle) -> (&'static Services, EngineRef) {
    let mut engines = TestEngines::new();
    let e = engines.add(EngineID::from_base(123), record);
    crate::newgrf_vehicle::give_test_group(e.as_ptr());
    let pool = leak(engines).slot();
    let resolver = crate::newgrf_vehicle::LateTable::new();
    let vehicles = leak(crate::vehicle::VehicleServices {
        newgrf: resolver.address(),
        ..crate::test_tables::VEHICLE
    });
    let s: &'static Services = leak(Services {
        vehicles,
        pool,
        ..TEST_TABLE
    });
    resolver.fill(
        crate::newgrf_vehicle::TEST_TABLE
            .with_capabilities(s)
            .with_sprite_groups(sprite_groups),
    );
    (s, e)
}

/// The callbacks since the last take.
fn asked() -> Vec<(u16, u32, u32)> {
    ASKED.with_borrow_mut(std::mem::take)
}

/// `GetPrice(price, factor, file, -8)` with the file's `shift`: the saturated `Money` product,
/// shifted right arithmetically by `8 - shift`.
fn price_of(base: i64, factor: u16, shift: i8) -> i64 {
    let product = i128::from(base) * i128::from(factor);
    let product = i64::try_from(product).unwrap_or(if product < 0 { i64::MIN } else { i64::MAX });
    product >> (8 - i32::from(shift))
}

/// `Engine::GetCost` and `Engine::GetRunningCost` ask the property callback once, for the
/// engine's ID and the vehicle type's property with no second parameter, take the callback's
/// result as an unsigned factor or the plain property when it fails, and price it by the
/// type's price kind and the file's shift. The values are the retired native case's.
#[test]
fn costs_price_the_callback_result_or_the_property() {
    for (kind, build, running, build_prop, run_prop) in [
        (
            VehicleType::VEH_TRAIN,
            Price::PR_BUILD_VEHICLE_TRAIN,
            Price::PR_RUNNING_TRAIN_DIESEL,
            PropertyID::PROP_TRAIN_COST_FACTOR,
            PropertyID::PROP_TRAIN_RUNNING_COST_FACTOR,
        ),
        (
            VehicleType::VEH_ROAD,
            Price::PR_BUILD_VEHICLE_ROAD,
            Price::PR_RUNNING_ROADVEH,
            PropertyID::PROP_ROADVEH_COST_FACTOR,
            PropertyID::PROP_ROADVEH_RUNNING_COST_FACTOR,
        ),
        (
            VehicleType::VEH_SHIP,
            Price::PR_BUILD_VEHICLE_SHIP,
            Price::PR_RUNNING_SHIP,
            PropertyID::PROP_SHIP_COST_FACTOR,
            PropertyID::PROP_SHIP_RUNNING_COST_FACTOR,
        ),
        (
            VehicleType::VEH_AIRCRAFT,
            Price::PR_BUILD_VEHICLE_AIRCRAFT,
            Price::PR_RUNNING_AIRCRAFT,
            PropertyID::PROP_AIRCRAFT_COST_FACTOR,
            PropertyID::PROP_AIRCRAFT_RUNNING_COST_FACTOR,
        ),
    ] {
        for shift in [-2_i8, 0, 2] {
            let mut file = crate::newgrf::GRFFile::new();
            file.price_base_multipliers[usize::from(build.to_underlying())] = shift;
            file.price_base_multipliers[usize::from(running.to_underlying())] = shift;
            let (s, e) = property_table(priced(kind, running, leak(file)));
            for base in [2560, i64::MAX, i64::MIN] {
                let earlier = [build, running]
                    .map(|price| (price, crate::economy_func::tests::set_price(price, base)));
                for result in [CALLBACK_FAILED, 0, 32767, 65534] {
                    ANSWER.set(result);
                    let factor = |plain| {
                        if result == CALLBACK_FAILED {
                            plain
                        } else {
                            result
                        }
                    };
                    assert_eq!(get_cost(s, e), price_of(base, factor(53), shift));
                    assert_eq!(asked(), [(123, build_prop.to_underlying().into(), 0)]);
                    assert_eq!(get_running_cost(s, e), price_of(base, factor(29), shift));
                    assert_eq!(asked(), [(123, run_prop.to_underlying().into(), 0)]);
                }
                for (price, value) in earlier {
                    crate::economy_func::tests::set_price(price, value);
                }
            }
        }
    }
}

/// An invalid running cost class costs nothing and asks no callback; a wagon is priced as a
/// wagon; and `Engine::GetRange` takes the callback's result or the property.
#[test]
fn invalid_running_class_wagon_price_and_range() {
    let file = leak(crate::newgrf::GRFFile::new());
    ANSWER.set(CALLBACK_FAILED);
    asked();
    for kind in [VehicleType::VEH_TRAIN, VehicleType::VEH_ROAD] {
        let (s, e) = property_table(priced(kind, Price::INVALID_PRICE, file));
        assert_eq!(get_running_cost(s, e), 0);
        assert_eq!(asked(), []);
    }

    let mut wagon = priced(VehicleType::VEH_TRAIN, Price::INVALID_PRICE, file);
    wagon.vehicle_info.rail = RailVehicleInfo {
        railveh_type: RailVehicleTypes::RAILVEH_WAGON.to_underlying(),
        cost_factor: 53,
        ..RailVehicleInfo::default()
    };
    let (s, e) = property_table(wagon);
    let earlier = [
        (Price::PR_BUILD_VEHICLE_WAGON, 2560),
        (Price::PR_BUILD_VEHICLE_TRAIN, 5120),
    ]
    .map(|(price, base)| (price, crate::economy_func::tests::set_price(price, base)));
    assert_eq!(get_cost(s, e), price_of(2560, 53, 0));
    for (price, value) in earlier {
        crate::economy_func::tests::set_price(price, value);
    }

    let (s, e) = property_table(priced(
        VehicleType::VEH_AIRCRAFT,
        Price::INVALID_PRICE,
        file,
    ));
    assert_eq!(get_range(s, e), u16::MAX);
    ANSWER.set(32767);
    asked();
    assert_eq!(get_range(s, e), 32767);
    assert_eq!(
        asked(),
        [(
            123,
            PropertyID::PROP_AIRCRAFT_RANGE.to_underlying().into(),
            0
        )]
    );
}

/// Engine 123 of `kind` with `vehicle_info`, for the display queries.
fn displayed(kind: VehicleType, vehicle_info: VehicleInfo) -> (&'static Services, EngineRef) {
    let mut record = Lifecycle::default();
    record.r#type = kind;
    record.vehicle_info_type = kind;
    record.vehicle_info = vehicle_info;
    property_table(record)
}

/// The engines of the display query tests, each with its own table.
struct Displayed {
    single: (&'static Services, EngineRef),
    multi: (&'static Services, EngineRef),
    road: (&'static Services, EngineRef),
    ship: (&'static Services, EngineRef),
    aircraft: (&'static Services, EngineRef),
}

impl Displayed {
    fn new() -> Self {
        let rail = |railveh_type: RailVehicleTypes| {
            displayed(
                VehicleType::VEH_TRAIN,
                VehicleInfo {
                    rail: RailVehicleInfo {
                        railveh_type: railveh_type.to_underlying(),
                        max_speed: 161,
                        power: 1001,
                        weight: 47,
                        tractive_effort: 77,
                        ..RailVehicleInfo::default()
                    },
                },
            )
        };
        let road = RoadVehicleInfo {
            max_speed: 113,
            power: 12,
            weight: 43,
            tractive_effort: 77,
            ..RoadVehicleInfo::default()
        };
        let ship = ShipVehicleInfo {
            max_speed: 49,
            ..ShipVehicleInfo::default()
        };
        let aircraft = AircraftVehicleInfo {
            max_speed: 945,
            ..AircraftVehicleInfo::default()
        };
        Self {
            single: rail(RailVehicleTypes::RAILVEH_SINGLEHEAD),
            multi: rail(RailVehicleTypes::RAILVEH_MULTIHEAD),
            road: displayed(VehicleType::VEH_ROAD, VehicleInfo { road }),
            ship: displayed(VehicleType::VEH_SHIP, VehicleInfo { ship }),
            aircraft: displayed(VehicleType::VEH_AIRCRAFT, VehicleInfo { aircraft }),
        }
    }
}

/// `query` of the engine asks for `properties` in order, and gives `expected` for a failed
/// callback and for the answers 0 and 75.
fn check_display(
    query: fn(&Services, EngineRef) -> u32,
    (s, e): (&'static Services, EngineRef),
    properties: &[PropertyID],
    expected: [u32; 3],
) {
    asked();
    let properties: Vec<_> = properties
        .iter()
        .map(|p| (123, u32::from(p.to_underlying()), 0))
        .collect();
    for (answer, expected) in [CALLBACK_FAILED, 0, 75].into_iter().zip(expected) {
        ANSWER.set(answer);
        assert_eq!(query(s, e), expected, "answer {answer}");
        assert_eq!(asked(), properties);
    }
}

/// `Engine::GetDisplayMaxSpeed`: a road vehicle's callback speed is doubled and its plain speed
/// halved, a ship's halved, an aircraft's callback speed scaled by 128 / 10 and its plain speed
/// kept. A callback speed of zero is no answer for a road vehicle or an aircraft.
#[test]
fn display_max_speed_scales_the_callback_result_or_the_property() {
    let e = Displayed::new();
    let check = |e, property, expected| {
        check_display(get_display_max_speed, e, &[property], expected);
    };
    check(e.single, PropertyID::PROP_TRAIN_SPEED, [161, 0, 75]);
    check(e.road, PropertyID::PROP_ROADVEH_SPEED, [56, 56, 150]);
    check(e.ship, PropertyID::PROP_SHIP_SPEED, [24, 0, 37]);
    check(e.aircraft, PropertyID::PROP_AIRCRAFT_SPEED, [945, 945, 960]);
}

/// `Engine::GetPower` is in tens for a road vehicle and the property of both heads for a
/// multihead engine; `Engine::GetDisplayWeight` is in quarters for a road vehicle and doubled
/// for a multihead engine.
#[test]
fn power_and_display_weight_scale_the_callback_result_or_the_property() {
    let e = Displayed::new();
    let power = |e, property, expected| check_display(get_power, e, &[property], expected);
    power(e.single, PropertyID::PROP_TRAIN_POWER, [1001, 0, 75]);
    power(e.multi, PropertyID::PROP_TRAIN_POWER, [1001, 0, 75]);
    power(e.road, PropertyID::PROP_ROADVEH_POWER, [120, 0, 750]);
    let weight =
        |e, property, expected| check_display(get_display_weight, e, &[property], expected);
    weight(e.single, PropertyID::PROP_TRAIN_WEIGHT, [47, 0, 75]);
    weight(e.multi, PropertyID::PROP_TRAIN_WEIGHT, [94, 0, 150]);
    weight(e.road, PropertyID::PROP_ROADVEH_WEIGHT, [10, 0, 18]);
}

/// `Engine::GetDisplayMaxTractiveEffort` multiplies 9800, the displayed weight and the
/// coefficient, wrapping in the original's `uint`, and divides by 256.
#[test]
fn display_max_tractive_effort_wraps_its_product() {
    let e = Displayed::new();
    let rail = [
        PropertyID::PROP_TRAIN_WEIGHT,
        PropertyID::PROP_TRAIN_TRACTIVE_EFFORT,
    ];
    let road = [
        PropertyID::PROP_ROADVEH_WEIGHT,
        PropertyID::PROP_ROADVEH_TRACTIVE_EFFORT,
    ];
    let query = get_display_max_tractive_effort;
    // 9800 * 47 * 77 / 256 and 9800 * 75 * 75 / 256.
    check_display(query, e.single, &rail, [138_539, 0, 215_332]);
    // 9800 * 94 * 77 / 256 and 9800 * 150 * 75 / 256.
    check_display(query, e.multi, &rail, [277_079, 0, 430_664]);
    // 9800 * 10 * 77 / 256 and 9800 * 18 * 75 / 256.
    check_display(query, e.road, &road, [29_476, 0, 51_679]);

    let (s, single) = e.single;
    ANSWER.set(32767);
    let exact = 9800_u64 * 32767 * 32767;
    assert_eq!(u64::from(query(s, single)), (exact % (1 << 32)) / 256);
    asked();
}

/// `Engine::GetLifeLengthInDays` is `(years + extension) * 366` in
/// wrapping 32-bit arithmetic.
#[test]
fn life_length_wraps_as_the_originals_day_count() {
    for extension in [0_u8, 1, 255] {
        settings_game().vehicle.extend_vehicle_life.set(extension);
        for years in [0, 255, 65536, i32::MAX, i32::MIN] {
            let mut record = Lifecycle::default();
            record.info.lifelength = years;
            // The low 32 bits of the exact product.
            let exact = (i64::from(years) + i64::from(extension)) * 366;
            let days = get_life_length_in_days(EngineRef::of(&raw const record)).base();
            assert_eq!(
                i64::from(days).rem_euclid(1 << 32),
                exact.rem_euclid(1 << 32),
                "{years} {extension}"
            );
        }
    }
}

/// `Engine::GetGRFID`: returns 0 when `grf_prop.grffile` is null, otherwise returns the live
/// Action 3 `GRFFile`'s `grfid` (winning over any distinct `grf_prop.grfid`). `&TEST_TABLE`
/// supplies only the inert shared reference with zero service callbacks dispatched.
#[test]
fn get_grfid_reads_live_action3_file_or_zero() {
    let mut file = crate::newgrf::GRFFile::new();
    file.grfid = 0x613A_0003;
    let mut record = Lifecycle::default();
    record.bindings.grf_prop.grfid = 0x0000_0BAD;
    record.bindings.grf_prop.grffile = std::ptr::null();
    assert_eq!(get_grfid(&TEST_TABLE, EngineRef::of(&raw const record)), 0);

    record.bindings.grf_prop.grffile = (&raw const file).cast();
    assert_eq!(
        get_grfid(&TEST_TABLE, EngineRef::of(&raw const record)),
        0x613A_0003
    );
}

/// `Engine::GetCost` hits `NOT_REACHED` (`src/engine.cpp:317`) for `VEH_INVALID` before
/// consulting any service table callback.
#[test]
fn get_cost_reaches_not_reached_for_invalid_vehicle_type() {
    crate::services_assert::isolate_test!(isolate_test_not_reached, 0);
    let mut record = Lifecycle::default();
    record.r#type = VehicleType::VEH_INVALID;
    let _ = get_cost(&TEST_TABLE, EngineRef::of(&raw const record));
    unreachable!("NOT_REACHED ends the child");
}

/// `Engine::GetRunningCost` hits `NOT_REACHED` (`src/engine.cpp:280`) for `VEH_INVALID` before
/// consulting any service table callback.
#[test]
fn get_running_cost_reaches_not_reached_for_invalid_vehicle_type() {
    crate::services_assert::isolate_test!(isolate_test_not_reached, 0);
    let mut record = Lifecycle::default();
    record.r#type = VehicleType::VEH_INVALID;
    let _ = get_running_cost(&TEST_TABLE, EngineRef::of(&raw const record));
    unreachable!("NOT_REACHED ends the child");
}

/// `Engine::GetRange` hits `NOT_REACHED` (`src/engine.cpp:452`) for `VEH_INVALID` before
/// consulting any service table callback.
#[test]
fn get_range_reaches_not_reached_for_invalid_vehicle_type() {
    crate::services_assert::isolate_test!(isolate_test_not_reached, 0);
    let mut record = Lifecycle::default();
    record.r#type = VehicleType::VEH_INVALID;
    let _ = get_range(&TEST_TABLE, EngineRef::of(&raw const record));
    unreachable!("NOT_REACHED ends the child");
}
