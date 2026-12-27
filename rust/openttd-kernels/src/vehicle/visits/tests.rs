/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Tests of the station and depot visits. Each fixture vehicle is a fresh record with no
//! shell, with its own orders and consist owners; the tables are leaked for
//! the test's thread, and the leaves record what the bodies ask of them.
use super::*;
use crate::cargo_payment::CARGO_PAYMENT_POOL;
use crate::orders::Order;
use crate::vehicle::viewport::testing::{Entry, bind_dedicated, observe_updates};
use crate::vehicle_base::VehicleRecord;
use crate::window_func::testing::Effect as Window;
use std::cell::{Cell, RefCell};

/// The fixture vehicle's `index`.
const INDEX: u32 = 17;
/// A loading indicator, the one text effect.
fn show_loading() -> crate::texteff::TextEffectID {
    crate::viewport::testing::bind();
    crate::session::set_game_mode(crate::openttd::GameMode::GM_NORMAL);
    crate::texteff::show_filling_percent(1, 2, 3, 40, crate::table::strings::STR_PERCENT_UP)
}

/// `_local_company`.
const LOCAL: u8 = 3;

/// A call a leaf received, in the order the body made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    /// `GetBestFittingSubType(v, v, cargo)` asking for the first text, with the cargo type stored
    /// when it runs.
    BestFittingSubType(u8),
    /// `Engine::DetermineCapacity` reading the vehicle's cargo type, with the cargo type and
    /// subtype stored when it reads it.
    Capacity(u8, u8),
    /// `Vehicle::MarkDirty`, with the trip occupancy stored when it runs.
    MarkDirty(i8),
}

#[cfg(test)]

thread_local! {
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    /// The vehicle the last `vehicle` call made.
    static VEHICLE: Cell<*mut VehicleRecord> = const { Cell::new(std::ptr::null_mut()) };
    /// The engine pool, whose engine 0 the refit test's ship is of.
    static ENGINES: RefCell<crate::test_kit::TestEngines> =
        RefCell::new(crate::test_kit::TestEngines::new());
    static RESOLVER: Cell<*const crate::newgrf_vehicle::Services> =
        const { Cell::new(std::ptr::null()) };
    static SUCCEEDED: Cell<bool> = const { Cell::new(false) };
    static MONEY: Cell<i64> = const { Cell::new(0) };
    static VEHICLES: Cell<*const crate::vehicle::VehicleServices> =
        const { Cell::new(std::ptr::null()) };
}
extern "C" fn vehicles() -> *const crate::vehicle::VehicleServices {
    VEHICLES.get()
}

fn record(call: Call) {
    CALLS.with(|c| c.borrow_mut().push(call));
}
fn calls() -> Vec<Call> {
    CALLS.take()
}
use crate::test_kit::leak;

fn newgrf() -> *const crate::newgrf_vehicle::Services {
    RESOLVER.get()
}

// The shell's virtuals.
/// The trip occupancy `v` stores.
#[expect(unsafe_code, reason = "a field-sized load of the test's record")]
fn trip_occupancy(v: VehicleRef) -> i8 {
    // SAFETY: The test's live record.
    unsafe { (*v.0.as_ptr()).trip_occupancy }
}
/// `Aircraft::MarkDirty`'s `UpdateViewport(true, false)`.
fn see_update(entry: Entry, v: VehicleRef) {
    let mark_dirty = Entry::UpdateViewport {
        force_update: true,
        update_delta: false,
    };
    assert_eq!(entry, mark_dirty);
    record(Call::MarkDirty(trip_occupancy(v)));
}
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static ORDERS: Cell<*const crate::orders::Leaves> = const { Cell::new(std::ptr::null()) };
}
extern "C" fn vehicle_orders() -> *const crate::orders::Leaves {
    ORDERS.get()
}
/// The file of the ship's engine, which has one text, for a cargo subtype.
const FILE: u32 = 0x5649_5354;
const TEXT: u16 = 0x20;
/// The engine's sprite group, in which every callback fails but that for the text of a cargo
/// subtype: the ship's own at first has the text of subtype 9, and no other one has it.
/// `DetermineCapacity`'s ship capacity property callback records the cargo type and subtype the
/// vehicle has then.
#[allow(unsafe_code, reason = "the evaluating record")]
extern "C" fn no_callback(
    _: *const crate::newgrf_spritegroup::SpriteGroup,
    ro: *mut crate::newgrf_spritegroup::ResolverObject,
) -> crate::newgrf_spritegroup::ResultValue {
    // SAFETY: The evaluator passes its live record and bound vehicle scope.
    let (callback, property, scope) = unsafe {
        (
            (*ro).callback,
            (*ro).callback_param1,
            crate::newgrf_vehicle::test_self_scope(ro),
        )
    };
    if callback == crate::newgrf_callbacks::CallbackID::CBID_VEHICLE_MODIFY_PROPERTY
        && property
            == u32::from(
                crate::newgrf_properties::PropertyID::PROP_SHIP_CARGO_CAPACITY.to_underlying(),
            )
    {
        let v = VehicleRef::of(scope.v.cast_mut());
        record(Call::Capacity(v.cargo_type().base(), v.cargo_subtype()));
    }
    if callback == crate::newgrf_callbacks::CallbackID::CBID_VEHICLE_CARGO_SUFFIX {
        let v = VehicleRef::of(scope.v.cast_mut());
        let is_first = CALLS.with_borrow(Vec::is_empty);
        if is_first {
            record(Call::BestFittingSubType(v.cargo_type().base()));
        }
        let text = if is_first || v.cargo_subtype() == 9 {
            TEXT
        } else {
            TEXT + 1
        };
        return crate::newgrf_spritegroup::ResolverResult::CallbackResult(text).into();
    }
    crate::newgrf_spritegroup::ResolverResult::Monostate.into()
}
extern "C" fn no_callback_table() -> *const crate::newgrf_spritegroup::Services {
    leak(crate::newgrf_spritegroup::native_table(no_callback))
}

// The shared table.
extern "C" fn local_company() -> u8 {
    LOCAL
}

// The command result.
extern "C" fn success(_: *const crate::services::CommandCost) -> bool {
    SUCCEEDED.get()
}
extern "C" fn money(_: *const crate::services::CommandCost) -> i64 {
    MONEY.get()
}

/// The visit table over the recording leaves, with `edit` applied to the shared, station
/// and loading tables first.
fn visits(
    edit: impl FnOnce(
        &mut crate::services::Services,
        &mut crate::station_service::World,
        &mut crate::station_service::Loading,
    ),
) -> &'static Services {
    let mut shared = crate::services::Services {
        local_company,
        map: crate::map_func::fixture::statics(),
        ..crate::test_tables::SHARED
    };
    let mut station = crate::test_tables::STATION_WORLD;
    let mut loading = crate::test_tables::STATION_LOADING;
    edit(&mut shared, &mut station, &mut loading);
    let shared = leak(shared);
    let resolver_capabilities = leak(
        (crate::engine_capabilities::test_table_with_shared(shared))
            .with_pool(ENGINES.with_borrow(crate::test_kit::TestEngines::slot)),
    );
    let resolver = leak(
        crate::newgrf_vehicle::TEST_TABLE
            .with_capabilities(resolver_capabilities)
            .with_sprite_groups(no_callback_table),
    );
    RESOLVER.set(resolver);
    let vehicles = leak(crate::vehicle::VehicleServices {
        engine_pool: ENGINES.with_borrow(crate::test_kit::TestEngines::slot),
        maintenance: &crate::test_tables::MAINTENANCE,
        newgrf: newgrf(),
        orders: vehicle_orders,
        ..crate::test_tables::VEHICLE
    });
    VEHICLES.set(vehicles);
    let orders = leak(crate::orders::Leaves {
        base: vehicles,
        scheduler: leak(crate::vehicle::scheduler::SchedulerServices {
            aircraft: leak(crate::aircraft::Leaves {
                shared,
                vehicle: vehicles,
                ..crate::test_tables::AIRCRAFT_LEAVES
            }),
            ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
        }),
        ..crate::test_tables::ORDERS
    });
    ORDERS.set(orders);
    bind_dedicated();
    let found = crate::services::Services {
        vehicles: self::vehicles,
        ..*shared
    };
    crate::services_assert::bind_test_services(&found, true);
    observe_updates(see_update);
    let base = leak(crate::vehicle_transactions::TransactionServices {
        shared,
        cost: leak(crate::services::CommandCostServices {
            money,
            success,
            ..crate::test_tables::COMMAND_COSTS
        }),
        ..crate::test_tables::VEHICLE_TRANSACTION
    });
    let transactions = leak(crate::fleet::transactions::Services {
        ..crate::test_tables::FLEET_TRANSACTIONS
    });
    let common = leak(crate::vehicle_transactions::CommonServices {
        base,
        transactions,
        vehicles,
        orders,
    });
    let mut capabilities = crate::engine_capabilities::test_table_with_shared(shared);
    capabilities.vehicles = vehicles;
    let refit = leak(refit::Services {
        common,
        capabilities: leak(capabilities),
        ..crate::vehicle_transactions::refit::Services::TEST_TABLE
    });
    leak(Services {
        links: leak(crate::station_service::Links {
            vehicle_resolver: resolver,
            ..crate::test_tables::STATION_LINKS
        }),
        loading: leak(loading),
        refit,
        shared,
        station: leak(station),
        ..crate::test_tables::VISITS
    })
}

/// A front vehicle of `kind`, owned by `owner`, at `current`, with no orders list.
fn vehicle(kind: VehicleType, owner: crate::company_type::CompanyID, current: Order) -> VehicleRef {
    let record = crate::vehicle_base::VehicleRecord::new(std::ptr::null_mut(), kind);
    // SAFETY: The fresh record, which the test owns.
    unsafe {
        (*record).index = VehicleID::from_base(INDEX);
        (*record).owner = owner;
        (*record).tile = crate::tile_type::TileIndex::from_base(0x0123);
        (*record).x_pos = 21;
        (*record).y_pos = 22;
        (*record).z_pos = 23;
    }
    let v = VehicleRef::of(record);
    // SAFETY: The fresh record's current order.
    unsafe { v.current_order_pointer().write(current) };
    VEHICLE.set(record);
    v
}
const fn order(kind: OrderType, flags: u8, refit: u8) -> Order {
    Order {
        r#type: kind.to_underlying(),
        flags,
        dest: 0,
        refit_cargo: refit,
        wait_time: 0,
        travel_time: 0,
        max_speed: u16::MAX,
    }
}

#[test]
fn autorefit_restore_reuses_storage_and_restores_payload() {
    // These identities are only compared, never dereferenced by restore.
    let vehicle = VehicleRef(std::ptr::NonNull::dangling());
    let mut frame = Refresher {
        vehicle,
        capacities: [37; CargoType::NUM_CARGO.base() as usize],
        refit_capacities: vec![
            RefitDesc {
                cargo: CargoType::from_base(2),
                capacity: 113,
                remaining: 71,
            },
            RefitDesc {
                cargo: CargoType::from_base(9),
                capacity: 211,
                remaining: 0,
            },
        ],
        cargo: CargoType::from_base(9),
        allow_merge: true,
        is_full_loading: true,
    };
    // The original makes one backup allocation, outside the cargo loop.
    let backup = frame.clone();
    let storage = frame.refit_capacities.as_ptr();
    let capacity = frame.refit_capacities.capacity();
    for _ in 0..CargoType::NUM_CARGO.base() {
        let mut other_identity = 0_u8;
        frame.vehicle = VehicleRef(std::ptr::NonNull::from(&mut other_identity).cast());
        frame.capacities.fill(0);
        frame.refit_capacities.fill(RefitDesc {
            cargo: CargoType::from_base(0),
            capacity: 0,
            remaining: 0,
        });
        frame.cargo = CargoType::from_base(0);
        frame.allow_merge = false;
        frame.is_full_loading = false;
        frame.restore(&backup);
        assert_eq!(frame.refit_capacities.as_ptr(), storage);
        assert_eq!(frame.refit_capacities.capacity(), capacity);
        assert_eq!(frame.refit_capacities.len(), backup.refit_capacities.len());
        assert_eq!(frame.vehicle.0, vehicle.0);
        assert_eq!(frame.capacities, backup.capacities);
        for (actual, expected) in frame.refit_capacities.iter().zip(&backup.refit_capacities) {
            assert_eq!(
                (actual.cargo, actual.capacity, actual.remaining),
                (expected.cargo, expected.capacity, expected.remaining)
            );
        }
        assert_eq!(frame.cargo, backup.cargo);
        assert_eq!(frame.allow_merge, backup.allow_merge);
        assert_eq!(frame.is_full_loading, backup.is_full_loading);
    }
}

/// `LinkRefresher::HandleRefit` (`refresh.cpp:81-92`) stores the refit cargo type, asks
/// `GetBestFittingSubType` with that type stored, stores its subtype, and then restores the
/// type and the subtype, each with its own store. `DetermineCapacity` runs between the subtype
/// store and the restores, seeing the refit cargo and subtype. A ship engine of capacity 40
/// whose property callback fails has that capacity, and the refit drops the part's
/// remaining capacity of its old cargo.
#[test]
fn handle_refit_stores_and_restores_type_and_subtype_in_the_original_order() {
    let s = visits(|_, _, _| {});
    let engine = crate::engine::openttd_rust_engine_new();
    let mut file = crate::newgrf::GRFFile::new();
    file.grf_version = 8;
    file.grfid = FILE;
    crate::newgrf_text::add_grf_string(&crate::newgrf_text::AddGRFString {
        grfid: FILE,
        stringid: crate::newgrf_text_type::GRFStringID::GRFSTR_MISC_GRF_TEXT + u32::from(TEXT),
        langid_to_add: 0x7F,
        new_scheme: true,
        allow_newlines: false,
        text_to_add: b"subtype",
        def_string: crate::table::strings::STR_UNDEFINED,
    });
    let e = crate::vehicle::EngineRef::of(engine);
    e.grf_prop().set_grf_file(leak(file));
    e.info()
        .set_callback_mask(crate::newgrf_callbacks::VehicleCallbackMasks::from_element(
            crate::newgrf_callbacks::VehicleCallbackMask::CargoSuffix,
        ));
    // A ship engine carrying cargo 1, with capacity 40 and the callback for its subtypes.
    // SAFETY: The fresh engine; the test owns it.
    unsafe {
        (*engine).index = crate::engine_type::EngineID::from_base(0);
        (*engine).info.refit_mask = 1 << 5;
        (*engine).info.cargo_type = 1;
        (*engine).r#type = VehicleType::VEH_SHIP;
        (*engine).vehicle_info_type = VehicleType::VEH_SHIP;
        (*crate::engine::Lifecycle::ship(engine)).capacity = 40;
    }
    crate::newgrf_vehicle::give_test_group(engine);
    ENGINES.with_borrow_mut(|e| e.put(crate::engine_type::EngineID::from_base(0), engine));
    let v = vehicle(
        VehicleType::VEH_SHIP,
        crate::company_type::CompanyID::from_base(LOCAL),
        order(OrderType::OT_NOTHING, 0, 0xFE),
    );
    v.set_cargo_type(CargoType::from_base(2));
    v.set_cargo_subtype(7);
    // The ship is of the engine whose capacity is asked, as `DetermineCapacity` asserts.
    v.set_engine_type(crate::engine_type::EngineID::from_base(0));
    let mut refresher = Refresher {
        vehicle: v,
        capacities: [0; CargoType::NUM_CARGO.base() as usize],
        refit_capacities: vec![RefitDesc {
            cargo: CargoType::from_base(2),
            capacity: 10,
            remaining: 10,
        }],
        cargo: CargoType::INVALID_CARGO,
        allow_merge: true,
        is_full_loading: false,
    };
    refresher.capacities[2] = 10;
    calls();

    assert!(refresher.handle_refit(CargoType::from_base(5), s));
    assert_eq!(calls(), [Call::BestFittingSubType(5), Call::Capacity(5, 9)]);
    // Both are restored after the capacity is read.
    assert_eq!(
        (v.cargo_type(), v.cargo_subtype()),
        (CargoType::from_base(2), 7)
    );
    let desc = refresher.refit_capacities[0];
    assert_eq!(
        (desc.cargo, desc.capacity, desc.remaining),
        (CargoType::from_base(5), 40, 0)
    );
    assert_eq!(refresher.capacities[2], 0);
    assert_eq!(refresher.cargo, CargoType::from_base(5));

    // A cargo outside the refit mask leaves the part as it was.
    assert!(!refresher.handle_refit(CargoType::from_base(6), s));
    assert_eq!(calls(), []);
}

/// `CalcPercentVehicleFilled` asserts that a wanted colour has a valid station and a loading
/// order (`vehicle.cpp:1473`), now that its C++ facade no longer does; without a colour the
/// station may be absent.
#[test]
fn percent_filled_asserts_that_a_colour_needs_a_valid_station() {
    crate::services_assert::isolate_test!(isolate_test_record);
    let s = visits(|_, _, _| {});
    // A part without capacity: the colour loop reads no station.
    let v = vehicle(
        VehicleType::VEH_SHIP,
        crate::company_type::CompanyID::from_base(LOCAL),
        order(OrderType::OT_LOADING, 0, 0xFE),
    );

    let mut colour = StringID::from_base(0);
    assert_eq!(percent_filled(v, Some(&mut colour), s), 100);
    assert_eq!(colour, STR_PERCENT_NONE);
    assert_eq!(crate::services_assert::failure_count(), 1);
    assert_eq!(percent_filled(v, None, s), 100);
    assert_eq!(crate::services_assert::failure_count(), 1);
}

/// `Vehicle::LeaveStation` stores `CalcPercentVehicleFilled`'s `uint8_t` in the `int8_t`
/// `trip_occupancy`: 200 cargo in a capacity of 100 is 200%, stored as -56.
#[test]
fn leave_station_stores_the_fill_as_the_signed_trip_occupancy() {
    let s = visits(|shared, _, loading| {
        (shared.station_pool, _) =
            crate::test_kit::TestStations::one(StationID::from_base(5), |_| ());
        loading.cargo = leak(crate::cargo_storage::Services {
            payment: &crate::test_tables::CARGO,
            ..crate::test_tables::CARGO_STORAGE
        });
    });
    // No loading and no unloading: no link refresh, no last loading station.
    let v = vehicle(
        VehicleType::VEH_AIRCRAFT,
        crate::company_type::CompanyID::from_base(LOCAL),
        order(OrderType::OT_LOADING, 0x44, 0xFE),
    );
    v.set_subtype(crate::aircraft::AircraftSubType::AIR_AIRCRAFT.to_underlying());
    v.set_last_station_visited(StationID::from_base(5));
    v.set_cargo_cap(100);
    // SAFETY: The vehicle's own list, a transparent `CargoList`.
    unsafe {
        (*v.cargo().cast::<crate::cargo_storage::CargoList>())
            .fields
            .count = 200;
    }
    assert!(CARGO_PAYMENT_POOL.can_allocate(1));
    v.set_cargo_payment(CargoPayment::create(&crate::test_tables::SHARED, v));
    // SAFETY: The test's live record.
    unsafe { v.fill_percent_te_id_address().write(show_loading()) };
    calls();

    leave_station(v, s);
    // SAFETY: As above.
    let te_id = unsafe { v.fill_percent_te_id_address().read() };
    assert_eq!(te_id, crate::texteff::INVALID_TE_ID);
    assert_eq!(CARGO_PAYMENT_POOL.num_items(), 0);
    assert_eq!(crate::texteff::testing::take(), []);
    assert_eq!(calls(), [Call::MarkDirty(-56)]);
    assert!(v.current_order().is_type(OrderType::OT_LEAVESTATION));
}

/// The halt of `VehicleEnterDepot` (`vehicle.cpp:1623-1639`): it forgets the last loading
/// station and announces the wait to the local company as `AdviceType::VehicleWaiting`
/// advice with `STR_NEWS_TRAIN_IS_WAITING + v->type`, and to the owner's AI as
/// `ScriptEventVehicleWaitingInDepot` whoever the owner is.
#[test]
fn depot_halt_announces_the_wait_to_the_local_company_and_the_owners_ai() {
    use crate::news_func::testing::{Effect, Param, encoded, take};
    use crate::news_type::{NewsFlag, NewsFlags, NewsReference, NewsStyle, NewsType};
    // The halt adds the vehicle to the process-wide autoreplace map.
    crate::services_assert::isolate_test!(isolate_test_record);
    let s = visits(|_, _, _| {});
    take();
    for owner in [LOCAL, LOCAL + 1] {
        let v = vehicle(
            VehicleType::VEH_ROAD,
            crate::company_type::CompanyID::from_base(owner),
            order(OrderType::OT_GOTO_DEPOT, 0, 0xFE),
        );
        v.set_last_loading_station(StationID::from_base(9));
        calls();
        depot_halt(v, VehicleID::from_base(INDEX), s);
        assert_eq!(calls(), []);
        assert_eq!(v.last_loading_station(), StationID::Invalid);
        let mut expected = Vec::new();
        if owner == LOCAL {
            expected.push(Effect::News {
                headline: encoded(
                    STR_NEWS_TRAIN_IS_WAITING.base()
                        + u32::from(VehicleType::VEH_ROAD.to_underlying()),
                    &[Param::N(u64::from(INDEX))],
                ),
                r#type: NewsType::Advice,
                style: NewsStyle::Small,
                flags: NewsFlags::new(&[NewsFlag::InColour, NewsFlag::VehicleParam0]),
                ref1: NewsReference::Vehicle(VehicleID::from_base(INDEX)),
                ref2: NewsReference::None,
                data: None,
                advice_type: AdviceType::VehicleWaiting,
            });
        }
        expected.push(Effect::ScriptEventNew(
            ScriptEvent::vehicle_waiting_in_depot(VehicleID::from_base(INDEX)),
        ));
        assert_eq!(take(), expected, "owner {owner}");
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// The outcome of the depot refit (`vehicle.cpp:1603-1614`): a failure tells the local
/// company with `AdviceType::RefitFailed` advice and `STR_NEWS_ORDER_REFIT_FAILED`; a success
/// with a cost takes the cost from this year's profit (`<< 8`) and shows the local company the
/// cost at the vehicle's position; a success without cost does neither.
#[test]
fn depot_refit_result_tells_the_failure_or_shows_the_cost() {
    use crate::news_func::testing::{Effect, Param, encoded, take};
    use crate::news_type::{NewsFlag, NewsFlags, NewsReference, NewsStyle, NewsType};
    // A failure adds the vehicle to the process-wide autoreplace map.
    crate::services_assert::isolate_test!(isolate_test_record);
    let s = visits(|_, _, _| {});
    let cost = crate::services::Cost(
        std::ptr::NonNull::dangling().as_ptr(),
        s.refit.common.base.cost,
    );
    take();
    for owner in [LOCAL, LOCAL + 1] {
        let v = vehicle(
            VehicleType::VEH_ROAD,
            crate::company_type::CompanyID::from_base(owner),
            order(OrderType::OT_GOTO_DEPOT, 0, 5),
        );
        v.set_profit_this_year(1000);
        calls();

        SUCCEEDED.set(false);
        depot_refit_result(v, VehicleID::from_base(INDEX), cost, s);
        assert_eq!(calls(), []);
        let news = Effect::News {
            headline: encoded(
                STR_NEWS_ORDER_REFIT_FAILED.base(),
                &[Param::N(u64::from(INDEX))],
            ),
            r#type: NewsType::Advice,
            style: NewsStyle::Small,
            flags: NewsFlags::new(&[NewsFlag::InColour, NewsFlag::VehicleParam0]),
            ref1: NewsReference::Vehicle(VehicleID::from_base(INDEX)),
            ref2: NewsReference::None,
            data: None,
            advice_type: AdviceType::RefitFailed,
        };
        assert_eq!(
            take(),
            if owner == LOCAL { vec![news] } else { vec![] },
            "owner {owner}"
        );

        SUCCEEDED.set(true);
        MONEY.set(5);
        crate::viewport::testing::bind();
        crate::session::set_game_mode(crate::openttd::GameMode::GM_NORMAL);
        depot_refit_result(v, VehicleID::from_base(INDEX), cost, s);
        assert_eq!(calls(), []);
        let shown: Vec<_> = crate::texteff::testing::take()
            .into_iter()
            .map(|te| (te.position, te.msg))
            .collect();
        let mut expected = vec![];
        if owner == LOCAL {
            let pt = crate::landscape::remap_coords(21, 22, 23);
            let cost = crate::strings_type::StringParameterData::Integer(5);
            let msg = crate::strings_func::get_encoded_string(
                crate::table::strings::STR_INCOME_FLOAT_COST,
                &[cost],
            );
            expected.push(((pt.x, pt.y), msg));
        }
        assert_eq!(shown, expected, "owner {owner}");
        assert_eq!(v.profit_this_year(), 1000 - (5 << 8));

        MONEY.set(0);
        depot_refit_result(v, VehicleID::from_base(INDEX), cost, s);
        assert_eq!(calls(), []);
        assert_eq!(v.profit_this_year(), 1000 - (5 << 8));
        assert_eq!(take(), []);
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// What the ending children write before they exit with `ENDED`.
const ENDED_MARKER: &str = "openttd-rust test: visits observation point reached";
const ENDED: i32 = 87;

/// `VehicleEnterDepot` for a road vehicle (`vehicle.cpp:1541-1568`): the road vehicle list,
/// then the vehicle's view, the depot's data (the vehicle is not a train) and the depot's
/// window, before the vehicle is hidden, stopped and serviced. The child ends at servicing's
/// first window call, the vehicle's details.
#[test]
fn enter_depot_of_a_road_vehicle_invalidates_its_windows_in_order() {
    #[cfg(test)]
    thread_local! {
        static VEHICLE: Cell<Option<VehicleRef>> = const { Cell::new(None) };
    }
    fn at_service(effect: &Window) {
        if *effect
            != Window::SetWindowDirty(WindowClass::WC_VEHICLE_DETAILS, WindowNumber::from_base(17))
        {
            return;
        }
        let tile = WindowNumber::from_base(0x0123);
        let expected = [
            Window::SetWindowClassesDirty(WindowClass::WC_ROADVEH_LIST),
            Window::SetWindowDirty(WindowClass::WC_VEHICLE_VIEW, WindowNumber::from_base(17)),
            Window::InvalidateWindowData(WindowClass::WC_VEHICLE_DEPOT, tile, 0, false),
            Window::SetWindowDirty(WindowClass::WC_VEHICLE_DEPOT, tile),
        ];
        let windows = crate::window_func::testing::take();
        let v = VEHICLE.get().unwrap();
        let state = (v.vehstatus().test(VehState::Hidden), v.cur_speed());
        if windows == expected && state == (true, 0) {
            eprintln!("{ENDED_MARKER}");
        } else {
            eprintln!("windows {windows:?}, hidden and speed {state:?}");
        }
        std::process::exit(if windows == expected && state == (true, 0) {
            ENDED
        } else {
            1
        });
    }
    crate::services_assert::isolate_test!(isolate_test_ends, ENDED, ENDED_MARKER);
    let s = visits(|_, _, _| {});
    let v = vehicle(
        VehicleType::VEH_ROAD,
        crate::company_type::CompanyID::from_base(LOCAL),
        order(OrderType::OT_NOTHING, 0, 0xFE),
    );
    v.set_cur_speed(30);
    VEHICLE.set(Some(v));
    crate::window_func::testing::take();
    crate::window_func::testing::observe(Some(at_service));
    enter_depot(v, s);
    unreachable!("vehicle servicing marks the details window dirty");
}

/// `VehicleEnterDepot` for a vehicle of no depot-entering type takes the native
/// `NOT_REACHED()` of its type `switch`, before any window call.
#[test]
fn enter_depot_of_an_effect_vehicle_is_not_reached_before_any_window_call() {
    extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
        let windows = crate::window_func::testing::take();
        if windows.is_empty() {
            eprintln!("{ENDED_MARKER}");
            std::process::exit(ENDED);
        }
        eprintln!("windows before NOT_REACHED: {windows:?}");
        std::process::exit(1);
    }
    crate::services_assert::isolate_test!(isolate_test_ends, ENDED, ENDED_MARKER);
    let s = visits(|shared, _, _| shared.not_reached = not_reached);
    // SAFETY: The leaked shared table and this thread's map statics live through the child.
    unsafe { crate::services_assert::bind_test_policy(crate::services_assert::record, s.shared) };
    let v = vehicle(
        VehicleType::VEH_EFFECT,
        crate::company_type::CompanyID::from_base(LOCAL),
        order(OrderType::OT_NOTHING, 0, 0xFE),
    );
    crate::window_func::testing::take();
    enter_depot(v, s);
}

/// `VehicleEnterDepot` asserts that `v == v->First()`, with `First()` the stored link: a null
/// link fails the native assertion rather than ending the process another way.
#[test]
fn enter_depot_asserts_on_a_null_first_link() {
    crate::services_assert::isolate_test!(isolate_test_exit);
    let s = visits(|_, _, _| {});
    let v = vehicle(
        VehicleType::VEH_ROAD,
        crate::company_type::CompanyID::from_base(LOCAL),
        order(OrderType::OT_NOTHING, 0, 0xFE),
    );
    // SAFETY: The test's fresh record.
    unsafe { (*v.0.as_ptr()).first = std::ptr::null_mut() };
    enter_depot(v, s);
    unreachable!("the failed native assertion ends the child");
}
