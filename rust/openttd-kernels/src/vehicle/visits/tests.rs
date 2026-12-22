/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Tests of the station and depot visits. Each fixture vehicle is a fresh record whose shell
//! is the record itself, with its own orders and consist owners; the tables are leaked for
//! the test's thread, and the leaves record what the bodies ask of them.
use super::*;
use crate::cargo_payment::CARGO_PAYMENT_POOL;
use crate::cargo_storage::VehicleCargoList;
use crate::orders::Order;
use crate::vehicle_base::VehicleRecord;
use crate::window_func::testing::Effect as Window;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU32, Ordering};

/// The fixture vehicle's `index`.
const INDEX: u32 = 17;
/// `_local_company`.
const LOCAL: u8 = 3;

/// A call a leaf received, in the order the body made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    /// `GetBestFittingSubType(v, v, cargo)`, with the cargo type stored when it runs.
    BestFittingSubType(u8, u8),
    /// `Engine::DetermineCapacity` reading the vehicle's cargo type, with the cargo type and
    /// subtype stored when it reads it.
    Capacity(u8, u8),
    /// `HideFillingPercent`, with the trip occupancy stored when it runs.
    HideFillingPercent(i8),
    /// `Vehicle::MarkDirty`, with the trip occupancy stored when it runs.
    MarkDirty(i8),
    DeletePayment,
    /// `ShowCostOrIncomeAnimation`, with the vehicle's profit this year when it runs.
    CostAnimation(i32, i32, i32, i64, i64),
}

#[cfg(test)]

thread_local! {
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    static CARGO_LIST: Cell<*const VehicleCargoList> = const { Cell::new(std::ptr::null()) };
    /// The vehicle the last `vehicle` call made.
    static VEHICLE: Cell<*mut VehicleRecord> = const { Cell::new(std::ptr::null_mut()) };
    /// The engine pool, whose engine 0 the refit test's ship is of.
    static ENGINES: RefCell<crate::test_kit::TestEngines> =
        RefCell::new(crate::test_kit::TestEngines::new());
    static RESOLVER: Cell<*const crate::newgrf_vehicle::Services> =
        const { Cell::new(std::ptr::null()) };
    static SUCCEEDED: Cell<bool> = const { Cell::new(false) };
    static MONEY: Cell<i64> = const { Cell::new(0) };
}

fn record(call: Call) {
    CALLS.with(|c| c.borrow_mut().push(call));
}
fn calls() -> Vec<Call> {
    CALLS.take()
}
use crate::test_kit::leak;

// The vehicle resolver's member readers.
unsafe extern "C" fn index(_: *mut VehicleRecord) -> u32 {
    INDEX
}
unsafe extern "C" fn cargo_owner(_: *mut VehicleRecord) -> *const VehicleCargoList {
    CARGO_LIST.get()
}
extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
    RESOLVER.get()
}

// The shell's virtuals.
/// The trip occupancy `v` stores.
#[expect(unsafe_code, reason = "a field-sized load of the test's record")]
fn trip_occupancy(v: VehicleRef) -> i8 {
    // SAFETY: The test's live record.
    unsafe { (*v.0.as_ptr()).trip_occupancy }
}
extern "C" fn mark_dirty(v: VehicleRef) {
    record(Call::MarkDirty(trip_occupancy(v)));
}
/// The engine's sprite group, in which every callback fails. `DetermineCapacity`'s ship
/// capacity property callback records the cargo type and subtype the vehicle has then.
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
    crate::newgrf_spritegroup::ResolverResult::Monostate.into()
}
extern "C" fn no_callback_table() -> *const crate::newgrf_spritegroup::Services {
    leak(crate::newgrf_spritegroup::native_table(no_callback))
}
extern "C" fn best_fitting_sub_type(v: VehicleRef, _: VehicleRef, cargo: CargoType) -> u8 {
    record(Call::BestFittingSubType(
        cargo.base(),
        v.cargo_type().base(),
    ));
    9
}

// The visit table's slot.
extern "C" fn hide_filling_percent(v: VehicleRef) {
    record(Call::HideFillingPercent(trip_occupancy(v)));
}

// The shared table.
extern "C" fn local_company() -> u8 {
    LOCAL
}
extern "C" fn cost_animation(x: i32, y: i32, z: i32, cost: i64) {
    let profit = VehicleRef::of(VEHICLE.get()).profit_this_year();
    record(Call::CostAnimation(x, y, z, cost, profit));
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
        cost_animation,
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
        crate::newgrf_vehicle::test_table_with_members(index, cargo_owner)
            .with_capabilities(resolver_capabilities)
            .with_sprite_groups(no_callback_table),
    );
    RESOLVER.set(resolver);
    let vehicles = leak(crate::vehicle::VehicleServices {
        engine_pool: ENGINES.with_borrow(crate::test_kit::TestEngines::slot),
        maintenance: leak(crate::vehicle::maintenance::Services {
            mark_dirty,
            ..crate::test_tables::MAINTENANCE
        }),
        newgrf,
        ..crate::test_tables::VEHICLE
    });
    let orders = leak(crate::orders::Leaves {
        base: vehicles,
        ..crate::test_tables::ORDERS
    });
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
        get_best_fitting_sub_type: best_fitting_sub_type,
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
        hide_filling_percent,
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
    // SAFETY: The fresh record and owners; the test owns them.
    unsafe {
        (*record).shell = record.cast();
        (*record).orders = crate::orders::openttd_rust_vehicle_orders_new();
        (*record).consist = crate::orders::openttd_rust_consist_new();
        (*record).owner = owner;
        (*record).tile = crate::tile_type::TileIndex::from_base(0x0123);
        (*record).x_pos = 21;
        (*record).y_pos = 22;
        (*record).z_pos = 23;
    }
    let v = VehicleRef::of(record);
    // SAFETY: The fresh owner's current order starts here.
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

static FAILED_CHECKS: AtomicU32 = AtomicU32::new(0);
extern "C" fn count_failed_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    FAILED_CHECKS.fetch_add(1, Ordering::Relaxed);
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
    let _lock = crate::newgrf_spritegroup::temp_store_lock();
    let s = visits(|_, _, _| {});
    let engine = crate::engine::openttd_rust_engine_new();
    // A ship engine carrying cargo 1, with capacity 40 and no callbacks.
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
    assert_eq!(
        calls(),
        [Call::BestFittingSubType(5, 5), Call::Capacity(5, 9)]
    );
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
    extern "C" fn no_station(_: u16) -> *mut BaseStation {
        std::ptr::null_mut()
    }
    if crate::services_assert::isolate_test_check(
        "vehicle::visits::tests::percent_filled_asserts_that_a_colour_needs_a_valid_station",
        count_failed_check,
    ) {
        return;
    }
    let s = visits(|_, station, _| station.get = no_station);
    CARGO_LIST.set(crate::cargo_storage::VehicleCargoList::of(Box::into_raw(
        Box::new(crate::cargo_storage::CargoList::new(true)),
    )));
    // A part without capacity: the colour loop reads no station.
    let v = vehicle(
        VehicleType::VEH_SHIP,
        crate::company_type::CompanyID::from_base(LOCAL),
        order(OrderType::OT_LOADING, 0, 0xFE),
    );

    let mut colour = StringID::from_base(0);
    assert_eq!(percent_filled(v, Some(&mut colour), s), 100);
    assert_eq!(colour, STR_PERCENT_NONE);
    assert_eq!(FAILED_CHECKS.load(Ordering::Relaxed), 1);
    assert_eq!(percent_filled(v, None, s), 100);
    assert_eq!(FAILED_CHECKS.load(Ordering::Relaxed), 1);
}

/// `Vehicle::LeaveStation` stores `CalcPercentVehicleFilled`'s `uint8_t` in the `int8_t`
/// `trip_occupancy`: 200 cargo in a capacity of 100 is 200%, stored as -56.
#[test]
fn leave_station_stores_the_fill_as_the_signed_trip_occupancy() {
    extern "C" fn get_payment(_: VehicleRef) -> *mut CargoPayment {
        PAYMENT.get()
    }
    /// The store by which the deleted payment clears its front's link.
    extern "C" fn set_payment(front: *mut VehicleRecord, payment: *mut CargoPayment) {
        assert_eq!(front, VEHICLE.get());
        assert!(payment.is_null());
        PAYMENT.set(payment);
        record(Call::DeletePayment);
    }
    extern "C" fn no_station(_: u16) -> *mut BaseStation {
        std::ptr::null_mut()
    }
    #[cfg(test)]
    thread_local! {
        static STATE: Cell<*mut crate::station_service::Service> =
            const { Cell::new(std::ptr::null_mut()) };
        /// The vehicle's `cargo_payment`.
        static PAYMENT: Cell<*mut CargoPayment> = const { Cell::new(std::ptr::null_mut()) };
    }
    extern "C" fn station(id: u16) -> crate::station_service::LoadingStation {
        assert_eq!(id, 5);
        crate::station_service::LoadingStation {
            native: std::ptr::NonNull::dangling().as_ptr(),
            base: std::ptr::NonNull::dangling().as_ptr(),
            state: STATE.get(),
        }
    }
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    STATE.set(crate::station_service::create());
    let s = visits(|_, world, loading| {
        world.get = no_station;
        world.station = station;
        loading.cargo = leak(crate::cargo_storage::Services {
            payment: leak(crate::cargo_payment::Services {
                set_payment,
                ..crate::test_tables::CARGO
            }),
            ..crate::test_tables::CARGO_STORAGE
        });
        loading.get_payment = get_payment;
    });
    let list = Box::into_raw(Box::new(crate::cargo_storage::CargoList::new(true)));
    // SAFETY: The fresh list; the test owns it.
    unsafe { (*list).fields.count = 200 };
    CARGO_LIST.set(crate::cargo_storage::VehicleCargoList::of(list));
    // No loading and no unloading: no link refresh, no last loading station.
    let v = vehicle(
        VehicleType::VEH_SHIP,
        crate::company_type::CompanyID::from_base(LOCAL),
        order(OrderType::OT_LOADING, 0x44, 0xFE),
    );
    v.set_last_station_visited(StationID::from_base(5));
    v.set_cargo_cap(100);
    assert!(CARGO_PAYMENT_POOL.can_allocate(1));
    PAYMENT.set(CargoPayment::create(&crate::test_tables::SHARED, v));
    calls();

    leave_station(v, s);
    assert_eq!(CARGO_PAYMENT_POOL.num_items(), 0);
    assert_eq!(
        calls(),
        [
            Call::DeletePayment,
            Call::HideFillingPercent(0),
            Call::MarkDirty(-56),
        ]
    );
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
    if crate::services_assert::isolate_test_check(
        "vehicle::visits::tests::depot_halt_announces_the_wait_to_the_local_company_and_the_owners_ai",
        count_failed_check,
    ) {
        return;
    }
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
    assert_eq!(FAILED_CHECKS.load(Ordering::Relaxed), 0);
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
    if crate::services_assert::isolate_test_check(
        "vehicle::visits::tests::depot_refit_result_tells_the_failure_or_shows_the_cost",
        count_failed_check,
    ) {
        return;
    }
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
        depot_refit_result(v, VehicleID::from_base(INDEX), cost, s);
        let mut expected = vec![];
        if owner == LOCAL {
            // The profit is stored before the animation.
            expected.push(Call::CostAnimation(21, 22, 23, 5, 1000 - (5 << 8)));
        }
        assert_eq!(calls(), expected, "owner {owner}");
        assert_eq!(v.profit_this_year(), 1000 - (5 << 8));

        MONEY.set(0);
        depot_refit_result(v, VehicleID::from_base(INDEX), cost, s);
        assert_eq!(calls(), []);
        assert_eq!(v.profit_this_year(), 1000 - (5 << 8));
        assert_eq!(take(), []);
    }
    assert_eq!(FAILED_CHECKS.load(Ordering::Relaxed), 0);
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
    if crate::services_assert::isolate_test_ends(
        "vehicle::visits::tests::enter_depot_of_a_road_vehicle_invalidates_its_windows_in_order",
        ENDED,
        ENDED_MARKER,
    ) {
        return;
    }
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
    if crate::services_assert::isolate_test_ends(
        "vehicle::visits::tests::enter_depot_of_an_effect_vehicle_is_not_reached_before_any_window_call",
        ENDED,
        ENDED_MARKER,
    ) {
        return;
    }
    let s = visits(|shared, _, _| shared.not_reached = not_reached);
    // SAFETY: The leaked shared table and this thread's map statics live through the child.
    unsafe { crate::services_assert::bind_test_policy(count_failed_check, s.shared) };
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
    if crate::services_assert::isolate_test_exit(
        "vehicle::visits::tests::enter_depot_asserts_on_a_null_first_link",
    ) {
        return;
    }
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
