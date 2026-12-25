/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The deletion, crash and depot order bodies over recording tables, against the statements of
//! `vehicle.cpp`. [`tables`] also serves the tests of the controllers that delete or crash.
use super::*;
use crate::company_type::CompanyID;
use crate::services::Services as Shared;
use crate::test_kit::{FAKE_COMMAND_COSTS, FakeCost, TestCompanies, TestStations, leak};
use crate::test_tables as tt;
use crate::vehicle_base::{VehStates, VehicleRecord};
use crate::widgets::vehicle_widget::VehicleViewWidgets;
use std::cell::{Cell, RefCell};

/// The tables the bodies reach from the base vehicle table, whose native slots record.
pub(crate) mod tables {
    use super::*;

    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static ORDERS: Cell<*const crate::orders::Leaves> = const { Cell::new(std::ptr::null()) };
        static VISITS: Cell<*const visits::Services> = const { Cell::new(std::ptr::null()) };
        static SLOT: Cell<fn(&str, VehicleRef)> = const { Cell::new(|_, _| {}) };
    }
    pub(crate) extern "C" fn orders() -> *const crate::orders::Leaves {
        ORDERS.get()
    }
    extern "C" fn visits() -> *const visits::Services {
        VISITS.get()
    }
    macro_rules! slots {
        ($($name:ident),*) => { $(
            extern "C" fn $name(v: VehicleRef) {
                SLOT.get()(stringify!($name), v);
            }
        )* };
    }
    slots!(
        delete_depot_highlight,
        delete_group_highlight,
        destroy,
        hide_filling_percent,
        mark_all_viewports_dirty,
        remove_from_viewport_hash,
        stop_global_follow
    );
    extern "C" fn invalidate_autoreplace_window(_: u16, _: u16) {}

    /// What a test's tables build on.
    pub(crate) struct Parts {
        /// The base vehicle table, whose deletion, order and visit slots are replaced.
        pub(crate) base: VehicleServices,
        pub(crate) clock: &'static crate::timer_game_common::ClockServices,
        pub(crate) shared: &'static Shared,
        pub(crate) groups: &'static crate::fleet::GroupServices,
        pub(crate) identity: &'static crate::company_identity::Services,
        pub(crate) scheduler: crate::vehicle::scheduler::SchedulerServices,
        /// Receives the name and the vehicle of each native call.
        pub(crate) slot: fn(&str, VehicleRef),
    }
    impl Parts {
        /// Parts without companies, groups, controllers or a vehicle pool: enough for a crash.
        pub(crate) fn new(shared: &'static Shared, slot: fn(&str, VehicleRef)) -> Self {
            Self {
                base: tt::VEHICLE,
                clock: &tt::CLOCK,
                shared,
                groups: &tt::FLEET_GROUPS,
                identity: &tt::COMPANY_IDENTITY,
                scheduler: crate::vehicle::scheduler::SchedulerServices::TEST_TABLE,
                slot,
            }
        }
    }

    /// The base vehicle table over `parts`, bound for this thread. The tables that link each
    /// other are leaked, as the process-lifetime ones are.
    pub(crate) fn vehicles(parts: &Parts) -> &'static VehicleServices {
        SLOT.set(parts.slot);
        VISITS.set(leak(visits::Services {
            hide_filling_percent,
            loading: leak(crate::station_service::Loading {
                cargo: leak(crate::cargo_storage::Services {
                    payment: &tt::CARGO,
                    ..tt::CARGO_STORAGE
                }),
                ..tt::STATION_LOADING
            }),
            shared: parts.shared,
            ..tt::VISITS
        }));
        let vehicles = leak(VehicleServices {
            delete_depot_highlight,
            delete_group_highlight,
            destroy,
            maintenance: leak(maintenance::Services {
                clock: parts.clock,
                company: parts.identity,
                group: parts.groups,
                shared: parts.shared,
                transaction: leak(crate::fleet::transactions::Services {
                    invalidate_autoreplace_window,
                    ..tt::FLEET_TRANSACTIONS
                }),
            }),
            mark_all_viewports_dirty,
            orders,
            remove_from_viewport_hash,
            stop_global_follow,
            visits,
            ..parts.base
        });
        bind_scheduler(
            vehicles,
            crate::vehicle::scheduler::SchedulerServices {
                shared: parts.shared,
                vehicle: vehicles,
                ..parts.scheduler
            },
        );
        vehicles
    }

    /// Bind `orders` to a table over `base` and `scheduler`, for a body that reaches the
    /// scheduler's table through the base vehicle table's `orders`.
    pub(crate) fn bind_scheduler(
        base: &'static VehicleServices,
        scheduler: crate::vehicle::scheduler::SchedulerServices,
    ) {
        ORDERS.set(leak(crate::orders::Leaves {
            base,
            scheduler: leak(scheduler),
            ..tt::ORDERS
        }));
    }

    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static RESOLVER: Cell<*const crate::newgrf_vehicle::Services> =
            const { Cell::new(std::ptr::null()) };
    }
    extern "C" fn plain_newgrf() -> *const crate::newgrf_vehicle::Services {
        RESOLVER.get()
    }
    /// The engine of [`train_leaves`]: a road engine without a `NewGRF`.
    pub(crate) const PLAIN_ENGINE: crate::engine_type::EngineID =
        crate::engine_type::EngineID::from_base(0);
    extern "C" fn no_speed_limit(_: crate::road_type::RoadType) -> u16 {
        0
    }
    /// A train table whose ground vehicle table marks the vehicles of [`on_plain_road`] dirty,
    /// calling `viewport` for each part.
    pub(crate) fn train_leaves(
        viewport: extern "C" fn(VehicleRef, bool, bool),
    ) -> &'static crate::train::Leaves {
        let shared: &'static Shared = leak(Shared {
            map: crate::map_func::fixture::statics(),
            movement: leak(crate::movement::MovementServices {
                road_type_speed: no_speed_limit,
                ..tt::MOVEMENT
            }),
            settings: leak(crate::settings_type::SettingAddresses {
                roadveh_slope_steepness: leak(0),
                ..crate::settings_type::SettingAddresses::NULL
            }),
            sprite_groups: crate::saveload::test_codec::test_sprite_groups,
            ..tt::SHARED
        });
        let mut engine = Box::new(crate::engine::Lifecycle::default());
        engine.r#type = VehicleType::VEH_ROAD;
        engine.vehicle_info_type = VehicleType::VEH_ROAD;
        engine.vehicle_info = crate::engine::records::VehicleInfo {
            road: crate::engine::records::RoadVehicleInfo::default(),
        };
        let pool = crate::test_kit::TestEngines::one(PLAIN_ENGINE, Box::into_raw(engine));
        let capabilities =
            leak(crate::engine_capabilities::test_table_with_shared(shared).with_pool(pool));
        RESOLVER.set(leak(
            crate::newgrf_vehicle::TEST_TABLE
                .with_capabilities(capabilities)
                .with_shared(shared),
        ));
        leak(crate::train::Leaves {
            physics: leak(crate::ground_vehicle::Services {
                capabilities,
                vehicle: leak(VehicleServices {
                    engine_pool: pool,
                    newgrf: plain_newgrf,
                    ..tt::VEHICLE
                }),
                viewport,
                ..tt::GROUND_VEHICLE
            }),
            ..tt::TRAIN_LEAVES
        })
    }

    /// Make the road vehicle `v` one of [`PLAIN_ENGINE`] on a road tile of the returned map,
    /// which lives as long as `v` may be marked dirty.
    pub(crate) fn on_plain_road(v: VehicleRef) -> crate::map_func::fixture::TestMap {
        let mut map = crate::map_func::fixture::TestMap::new(6, 6);
        map.fill_tile_type(crate::tile_type::TileType::MP_ROAD);
        v.set_tile(TileIndex::from_base(100));
        v.set_engine_type(PLAIN_ENGINE);
        map
    }

    /// A shared table's `random` that draws `UINT32_MAX`, so that `RandomRange(limit)` gives
    /// `limit - 1`: with it a crash kills every passenger.
    pub(crate) extern "C" fn random_max(_: *mut std::ffi::c_void) -> u32 {
        u32::MAX
    }

    /// Give `v` an order list of its own that holds `order` alone. The test leaks the list.
    #[expect(unsafe_code, reason = "fills the test's own list and links it")]
    pub(crate) fn one_order(v: VehicleRef, order: crate::orders::Order) {
        let list = crate::orders::openttd_rust_order_list_new();
        crate::orders::OrderListRef::of(list)
            .orders()
            .push_back(order);
        // SAFETY: The fresh list, and the test's live record.
        unsafe {
            (*list).num_manual_orders = 1;
            (*list).num_vehicles = 1;
            (*(*v.0.as_ptr()).orders).orders = list;
        }
    }
    /// Give `v` a load of `count` units, which no packet of the test's list backs.
    #[expect(
        unsafe_code,
        reason = "a field-sized store into the test's own cargo list"
    )]
    pub(crate) fn load(v: VehicleRef, count: u32) {
        // SAFETY: The live vehicle's list, a transparent `CargoList`.
        unsafe {
            (*v.cargo().cast::<crate::cargo_storage::CargoList>())
                .fields
                .count = count;
        }
    }

    /// `v->SetNext(next)`, for a test's own records.
    #[expect(unsafe_code, reason = "links the test's own records")]
    pub(crate) fn link(v: VehicleRef, next: VehicleRef) {
        // SAFETY: Both records are the test's own and live.
        unsafe { crate::vehicle_base::set_next(v.0.as_ptr(), next.0.as_ptr()) };
    }
    /// `v->index = index`, for a test's own record.
    #[expect(unsafe_code, reason = "a field-sized store into the test's own record")]
    pub(crate) fn set_index(v: VehicleRef, index: crate::vehicle_type::VehicleID) {
        // SAFETY: The test's own record.
        unsafe { (*v.0.as_ptr()).index = index };
    }

    /// The registry with cargo 0 passengers and cargo 1 mail.
    pub(crate) fn passengers_and_mail() -> crate::cargo_registry::TestCargoRegistry {
        let spec = |class| crate::cargotype::CargoSpec {
            classes: CargoClasses::from_element(class),
            ..crate::cargotype::CargoSpec::DEFAULT
        };
        crate::cargo_registry::TestCargoRegistry::new()
            .spec(0, spec(CargoClass::Passengers))
            .spec(1, spec(CargoClass::Mail))
    }
}

/// The deletion test's front, second part, disaster and station.
const FRONT: VehicleID = VehicleID::from_base(5);
const PART: VehicleID = VehicleID::from_base(6);
const DISASTER: VehicleID = VehicleID::from_base(9);
const STATION: StationID = StationID::from_base(7);
const TILE: TileIndex = TileIndex::from_base(100);
const OWNER: CompanyID = CompanyID::from_base(1);
const UNIT: u16 = 1;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// What the deletion test watches, and what it last read there.
    static WATCHED: Cell<Option<&'static Watched>> = const { Cell::new(None) };
    static SEEN: RefCell<Vec<(&'static str, bool)>> = const { RefCell::new(Vec::new()) };
    static STATION_COMMANDS: Cell<*const crate::station_cmd::CommandServicesTable> =
        const { Cell::new(std::ptr::null()) };
    static COMPANY: Cell<*const crate::company::Services> = const { Cell::new(std::ptr::null()) };
    static STOP: Cell<*mut crate::roadstop_base::RoadStop> = const { Cell::new(std::ptr::null_mut()) };
    static VEHICLES: RefCell<Vec<VehicleRef>> = const { RefCell::new(Vec::new()) };
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    STATION_COMMANDS.get()
}
extern "C" fn company() -> *const crate::company::Services {
    COMPANY.get()
}
extern "C" fn owner() -> u8 {
    OWNER.base()
}
/// `Vehicle::Iterate(from)` over the test's vehicles, in ID order.
extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
    VEHICLES.with_borrow(|all| all.iter().copied().find(|v| v.index().base() >= from))
}
fn drain() -> Vec<String> {
    LOG.with_borrow_mut(std::mem::take)
}
/// A fresh record the test leaks or deletes itself.
#[expect(unsafe_code, reason = "field-sized stores into the fresh record")]
fn vehicle(kind: VehicleType, index: VehicleID) -> VehicleRef {
    let record = VehicleRecord::new(std::ptr::null_mut(), kind);
    // SAFETY: The fresh record.
    unsafe {
        (*record).index = index;
        (*record).owner = OWNER;
    }
    VehicleRef::of(record)
}
/// An engine pool of one aircraft, the engine of a fresh record.
fn hangar_engine() -> *const *const crate::pool::PoolDescriptor {
    let mut engine = Box::new(crate::engine::Lifecycle::default());
    engine.r#type = VehicleType::VEH_AIRCRAFT;
    engine.vehicle_info_type = VehicleType::VEH_AIRCRAFT;
    engine.vehicle_info = crate::engine::records::VehicleInfo {
        aircraft: crate::engine::records::AircraftVehicleInfo::default(),
    };
    crate::test_kit::TestEngines::one(tables::PLAIN_ENGINE, Box::into_raw(engine))
}
/// The command table [`bind_company`] bound.
#[expect(unsafe_code, reason = "the leaked table bound for this thread")]
fn commands() -> &'static crate::services::CommandServices {
    // SAFETY: Bound and leaked by `bind_company`.
    unsafe { &*(*STATION_COMMANDS.get()).command }
}
/// The company table, whose identity holds the owner's company, bound for this thread.
fn bind_company(
    identity: &'static crate::company_identity::Services,
    shared: &Shared,
) -> &'static Shared {
    let shared = leak(Shared {
        station_commands,
        ..*shared
    });
    COMPANY.set(leak(crate::company::Services {
        cost: &FAKE_COMMAND_COSTS,
        identity,
        shared,
        ..tt::COMPANY
    }));
    STATION_COMMANDS.set(leak(crate::station_cmd::CommandServicesTable {
        command: leak(crate::services::CommandServices {
            company,
            cost: &FAKE_COMMAND_COSTS,
            shared,
            ..tt::COMMANDS
        }),
        cost: &FAKE_COMMAND_COSTS,
        ..tt::STATION_COMMANDS
    }));
    shared
}

/// The state a deletion's steps change without a native call.
struct Watched {
    front: VehicleRef,
    part: VehicleRef,
    disaster: VehicleRef,
    station: *mut crate::base_station_base::BaseStation,
    company: CompanyRef,
}
/// Each step's effect, in the order of the steps.
#[expect(unsafe_code, reason = "reads the live stop, station and disaster")]
fn effects(w: &Watched) -> Vec<(&'static str, bool)> {
    let road = VehicleType::VEH_ROAD;
    // SAFETY: The test's live records; each read ends with its statement.
    unsafe {
        vec![
            (
                "dequeued",
                crate::station_service::loading_vehicles_size(w.station) == 0,
            ),
            ("unpaid", w.front.cargo_payment().is_null()),
            (
                "engine uncounted",
                w.company
                    .group_all(road)
                    .get_num_engines(w.front.engine_type())
                    == 0,
            ),
            (
                "vehicle uncounted",
                w.company.group_all(road).num_vehicle() == 0,
            ),
            ("unit free", w.company.freeunits(road).next_id() == UNIT),
            ("stop left", (*(*STOP.get()).entries).east.occupied == 0),
            (
                "disaster released",
                crate::disaster::DisasterVehicle::of(w.disaster).state() == 0,
            ),
            ("unloaded", (*w.front.cargo()).total_count() == 0),
            (
                "unlinked",
                w.front.next().is_none() && w.part.previous().is_none(),
            ),
            ("off the tile", w.front.hash_tile_current().is_null()),
        ]
    }
}
/// Record a call, after the effects that appeared since the last one.
fn log(call: String) {
    if let Some(w) = WATCHED.get() {
        let now = effects(w);
        SEEN.with_borrow_mut(|seen| {
            for (before, after) in seen.iter().zip(&now) {
                if before.1 != after.1 {
                    LOG.with_borrow_mut(|l| l.push(format!("= {}", after.0)));
                }
            }
            *seen = now;
        });
    }
    LOG.with_borrow_mut(|l| l.push(call));
}
fn log_slot(name: &str, v: VehicleRef) {
    log(format!("{name} {}", v.index().base()));
    if name == "destroy" {
        if WATCHED.get().is_some_and(|w| w.front == v) {
            WATCHED.set(None);
        }
        // A step after this one would name no vehicle.
        // The handle is dead in the game: the test only makes its use visible.
        tables::set_index(v, VehicleID::Invalid);
    }
}
fn log_window(effect: &crate::window_func::testing::Effect) {
    use crate::window_func::testing::Effect as W;
    log(match *effect {
        W::CloseWindowById(cls, number, true, 0) => {
            format!("close {} {}", cls.to_underlying(), number.base())
        }
        W::DeleteNewGRFInspectWindow(feature, index) => {
            format!("inspect {} {index}", feature.to_underlying())
        }
        W::InvalidateWindowClassesData(cls, 0, false) => format!("list {}", cls.to_underlying()),
        W::InvalidateWindowData(cls, number, 0, false) => {
            format!("invalidate {} {}", cls.to_underlying(), number.base())
        }
        W::SetWindowClassesDirty(cls) => format!("classes {}", cls.to_underlying()),
        W::SetWindowDirty(cls, number) => {
            format!("dirty {} {}", cls.to_underlying(), number.base())
        }
        W::SetWindowWidgetDirty(cls, number, widget) => {
            format!("widget {} {} {widget}", cls.to_underlying(), number.base())
        }
        other => panic!("unexpected window call {other:?}"),
    });
}
fn log_news(effect: &crate::news_func::testing::Effect) {
    use crate::news_func::testing::Effect as N;
    log(match effect {
        N::DeleteVehicleNews(id, advice) => format!("news {id} {advice}"),
        N::ScriptEventNew(event) => format!("event {:?} {}", event.r#type, event.vehicle),
        N::News { advice_type, .. } => format!("advice {}", advice_type.to_underlying()),
        other => panic!("unexpected news call {other:?}"),
    });
}
/// Record this thread's window and news calls from here on, until the guard drops.
struct Recording;
impl Recording {
    fn start() -> Self {
        crate::window_func::testing::take();
        crate::news_func::testing::take();
        drain();
        crate::window_func::testing::observe(Some(log_window));
        crate::news_func::testing::observe(Some(log_news));
        Self
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        crate::window_func::testing::observe(None);
        crate::news_func::testing::observe(None);
    }
}

static FAILED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
extern "C" fn record_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    FAILED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
fn failures() -> u32 {
    FAILED.load(std::sync::atomic::Ordering::Relaxed)
}

/// A drive-through bus stop on [`TILE`], bound as the station's one stop.
fn build_drive_through(shared: &Shared) {
    // Station type Bus, gfx 4.
    let world = crate::map_func::World::new(shared);
    let _ = world.types.set_m5(TILE, 4);
    let _ = world.types.set_m6(
        TILE,
        crate::station_type::StationType::Bus.to_underlying() << 3,
    );
    assert!(crate::roadstop_base::ROADSTOP_POOL.can_allocate(1));
    STOP.set(crate::roadstop_base::RoadStop::create(shared, TILE));
}
/// Give `front` what its deletion takes back: cargo, a payment, its place in the stop and the
/// station's queue, the disaster that targets it, and its unit number and counts.
#[expect(
    unsafe_code,
    reason = "stores to the test's own stop, station and road vehicle"
)]
fn load_at_stop(
    front: VehicleRef,
    station: *mut crate::base_station_base::BaseStation,
    c: CompanyRef,
    shared: &Shared,
) {
    assert!(crate::cargopacket::CARGOPACKET_POOL.can_allocate(1));
    let packet = crate::cargopacket::CargoPacket::create(
        shared,
        STATION,
        3,
        crate::source_type::Source {
            id: crate::source_type::SourceID::from_base(0),
            r#type: crate::source_type::SourceType::Industry,
        },
    );
    // SAFETY: The test's live cargo list and packet, stop, road owner and station.
    unsafe {
        VehicleCargoList::append(
            front.cargo(),
            packet,
            crate::cargopacket::MoveToAction::MTA_KEEP,
        );
        (*STOP.get()).entries = Box::into_raw(Box::default());
        (*(*STOP.get()).entries).east.occupied = 8;
        crate::road::set_state(
            front.road(),
            RoadVehicleStates::RVSB_IN_DT_ROAD_STOP.to_underlying(),
        );
        crate::road::set_disaster_vehicle(front.road(), DISASTER);
        crate::station_service::loading_vehicles_push_back(station, front.0.as_ptr());
    }
    assert!(crate::cargo_payment::CARGO_PAYMENT_POOL.can_allocate(1));
    front.set_cargo_payment(CargoPayment::create(shared, front));
    let road = VehicleType::VEH_ROAD;
    c.freeunits(road).use_id(UNIT);
    c.group_all(road).set_num_vehicle(1);
    c.group_default(road).set_num_vehicle(1);
    c.group_all(road).add_num_engines(front.engine_type(), 1);
    c.group_default(road)
        .add_num_engines(front.engine_type(), 1);
}
/// The steps of the deletion test, in the original's order.
fn deletion_steps() -> Vec<String> {
    let list = WindowClass::WC_ROADVEH_LIST.to_underlying();
    let depot = WindowClass::WC_VEHICLE_DEPOT.to_underlying();
    let order = AdviceType::Order.to_underlying();
    let all = AdviceType::Invalid.to_underlying();
    let feature = crate::newgrf::GrfSpecFeature::GSF_ROADVEHICLES.to_underlying();
    let close = |cls: WindowClass| format!("close {} 5", cls.to_underlying());
    [
        // PreDestructor of the front.
        "= dequeued".into(),
        "hide_filling_percent 5".into(),
        "= unpaid".into(),
        "= engine uncounted".into(),
        "= vehicle uncounted".into(),
        "delete_group_highlight 5".into(),
        "= unit free".into(),
        "= stop left".into(),
        "= disaster released".into(),
        format!("invalidate {depot} 100"),
        close(WindowClass::WC_VEHICLE_VIEW),
        close(WindowClass::WC_VEHICLE_ORDERS),
        close(WindowClass::WC_VEHICLE_REFIT),
        close(WindowClass::WC_VEHICLE_DETAILS),
        close(WindowClass::WC_VEHICLE_TIMETABLE),
        format!("dirty {} 1", WindowClass::WC_COMPANY.to_underlying()),
        format!("list {list}"),
        "= unloaded".into(),
        format!("news 5 {order}"),
        "delete_depot_highlight 5".into(),
        "stop_global_follow 5".into(),
        // ~Vehicle of the front, which deletes the second part whole.
        "mark_all_viewports_dirty 5".into(),
        "= unlinked".into(),
        format!("invalidate {depot} 100"),
        format!("list {list}"),
        format!("news 6 {order}"),
        "delete_depot_highlight 6".into(),
        "stop_global_follow 6".into(),
        "mark_all_viewports_dirty 6".into(),
        "remove_from_viewport_hash 6".into(),
        format!("news 6 {all}"),
        format!("inspect {feature} 6"),
        "destroy 6".into(),
        "= off the tile".into(),
        "remove_from_viewport_hash 5".into(),
        format!("news 5 {all}"),
        format!("inspect {feature} 5"),
        "destroy 5".into(),
    ]
    .into()
}

/// `delete v` of a loading road vehicle in a drive-through stop that a small UFO targets, with a
/// second part: each statement of `PreDestructor` and `~Vehicle` once and in its order, the next
/// vehicle's whole deletion inside the front's, and the shell freed last for each.
#[test]
fn a_deletion_runs_each_step_once_and_frees_the_shell_last() {
    if crate::services_assert::isolate_test_check(
        "vehicle::lifecycle::tests::a_deletion_runs_each_step_once_and_frees_the_shell_last",
        record_failure,
    ) {
        return;
    }
    let road = VehicleType::VEH_ROAD;
    let _cargo = tables::passengers_and_mail();
    let mut map = crate::map_func::fixture::TestMap::new(6, 6);
    map.fill_tile_type(crate::tile_type::TileType::MP_STATION);
    map.set_m2(TILE, STATION.base());
    let mut stations = TestStations::new();
    let station = stations.add(STATION, |_| ());
    let companies = TestCompanies::new().leak();
    let c = companies.add(OWNER, |_| {});
    let identity = companies.identity(&tt::COMPANY_IDENTITY);
    let _identity = crate::test_kit::install_company_identity(identity);
    let shared = bind_company(
        identity,
        &Shared {
            company_identity: crate::test_kit::company_identity,
            local_company: owner,
            map: crate::map_func::fixture::statics(),
            random: tables::random_max,
            station_pool: stations.slot(),
            ..tt::SHARED
        },
    );
    build_drive_through(shared);
    crate::base_station_base::set_bus_stops(station, STOP.get());

    let front = vehicle(road, FRONT);
    let part = vehicle(road, PART);
    let ufo = vehicle(VehicleType::VEH_DISASTER, DISASTER);
    ufo.set_subtype(crate::disaster_vehicle::DisasterSubType::ST_SMALL_UFO.to_underlying());
    crate::disaster::DisasterVehicle::of(ufo).set_state(1);
    let mut pool = crate::test_kit::TestPool::<VehicleID, VehicleRecord, std::ffi::c_void>::new(16);
    for v in [front, part, ufo] {
        let index = usize::try_from(v.index().base()).unwrap();
        pool.insert(
            index,
            std::ptr::without_provenance_mut(index + 1),
            v.0.as_ptr(),
        );
    }
    let aircraft = leak(crate::aircraft::Leaves {
        shared,
        vehicle: &tt::VEHICLE,
        ..tt::AIRCRAFT_LEAVES
    });
    let scheduler = crate::vehicle::scheduler::SchedulerServices {
        aircraft,
        disaster: leak(crate::disaster::Services {
            aircraft,
            shared,
            vehicles: &tt::VEHICLE,
            ..tt::DISASTER
        }),
        pool: pool.descriptor_slot(),
        ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
    };
    let vs = tables::vehicles(&tables::Parts {
        identity,
        groups: leak(crate::fleet::GroupServices {
            shared,
            ..tt::FLEET_GROUPS
        }),
        scheduler,
        ..tables::Parts::new(shared, log_slot)
    });

    for v in [front, part] {
        v.set_tile(TILE);
        v.set_engine_type(crate::engine_type::EngineID::from_base(3));
        v.set_direction(crate::direction_type::Direction::DIR_NE);
    }
    tables::link(front, part);
    front.set_subtype(crate::ground_vehicle::set_front_engine(0));
    part.set_subtype(crate::ground_vehicle::set_articulated_part(0));
    front.gcache().set_cached_total_length(8);
    front.set_unitnumber(UNIT);
    front.set_last_station_visited(STATION);
    crate::vehicle::occupancy::update_position(front, shared.map());
    load_at_stop(front, station, c, shared);

    let recording = Recording::start();
    let watched = leak(Watched {
        front,
        part,
        disaster: ufo,
        station,
        company: c,
    });
    SEEN.set(effects(watched));
    assert!(
        SEEN.with_borrow(|s| s.iter().all(|e| !e.1)),
        "every step has work"
    );
    WATCHED.set(Some(watched));
    delete_vehicle(front, vs);
    drop(recording);

    assert_eq!(drain(), deletion_steps());
    assert_eq!(failures(), 0);
}

/// Only the company vehicle types' destructors call `PreDestructor`, and an effect has neither
/// news nor an inspect window: its deletion calls four services, three when it is hidden.
#[test]
fn an_effect_s_deletion_skips_the_company_and_the_news() {
    let vs = tables::vehicles(&tables::Parts::new(&tt::SHARED, log_slot));
    let _recording = Recording::start();
    let shown = vehicle(VehicleType::VEH_EFFECT, FRONT);
    delete_vehicle(shown, vs);
    assert_eq!(
        drain(),
        [
            "mark_all_viewports_dirty 5",
            "remove_from_viewport_hash 5",
            "destroy 5"
        ]
    );
    let hidden = vehicle(VehicleType::VEH_EFFECT, FRONT);
    hidden.set_vehstatus(VehStates::from_element(VehState::Hidden));
    delete_vehicle(hidden, vs);
    assert_eq!(drain(), ["remove_from_viewport_hash 5", "destroy 5"]);
}

/// `Vehicle::Crash` of a three-part chain: only the first of a primary vehicle stops, every part
/// crashes and is marked, only passengers count, the payment goes, and one draw over
/// `pass + 1` gives the victims.
#[test]
fn a_crash_marks_each_part_counts_the_passengers_and_draws_once() {
    if crate::services_assert::isolate_test_check(
        "vehicle::lifecycle::tests::a_crash_marks_each_part_counts_the_passengers_and_draws_once",
        record_failure,
    ) {
        return;
    }
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static DRAWS: Cell<u32> = const { Cell::new(0) };
        static DRAW: Cell<u32> = const { Cell::new(0) };
    }
    extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
        assert_eq!(
            crate::cargo_payment::CARGO_PAYMENT_POOL.num_items(),
            0,
            "the payment's deletion precedes the draw"
        );
        DRAWS.set(DRAWS.get() + 1);
        DRAW.get()
    }
    let _cargo = tables::passengers_and_mail();
    let shared = leak(Shared {
        random,
        ..tt::SHARED
    });
    let vs = tables::vehicles(&tables::Parts::new(shared, log_slot));
    // `(draw * (30 + 12 + 1)) >> 32`.
    for (draw, victims) in [(0, 0), (0x8000_0000, 21), (u32::MAX, 42)] {
        let parts = [(0, 30), (1, 100), (0, 12)].map(|(cargo, count)| {
            let v = vehicle(VehicleType::VEH_ROAD, FRONT);
            v.set_cargo_type(CargoType::from_base(cargo));
            v.set_tile(TILE);
            tables::load(v, count);
            v
        });
        for pair in parts.windows(2) {
            tables::link(pair[0], pair[1]);
        }
        parts[0].set_subtype(crate::ground_vehicle::set_front_engine(0));
        assert!(crate::cargo_payment::CARGO_PAYMENT_POOL.can_allocate(1));
        parts[0].set_cargo_payment(CargoPayment::create(shared, parts[0]));
        DRAW.set(draw);
        DRAWS.set(0);
        let recording = Recording::start();
        assert_eq!(crash(parts[0], vs), victims);
        drop(recording);
        assert_eq!(DRAWS.get(), 1);
        assert!(parts[0].cargo_payment().is_null());
        let crashed = VehStates::from_element(VehState::Crashed);
        assert_eq!(
            parts.map(VehicleRef::vehstatus),
            [crashed.set(VehState::Stopped), crashed, crashed]
        );
        assert_eq!(
            drain(),
            [
                "mark_all_viewports_dirty 5".to_owned(),
                "mark_all_viewports_dirty 5".to_owned(),
                "mark_all_viewports_dirty 5".to_owned(),
                format!("list {}", WindowClass::WC_ROADVEH_LIST.to_underlying()),
                format!(
                    "widget {} 5 {}",
                    WindowClass::WC_VEHICLE_VIEW.to_underlying(),
                    VehicleViewWidgets::WID_VV_START_STOP.to_underlying()
                ),
                format!(
                    "dirty {} 5",
                    WindowClass::WC_VEHICLE_DETAILS.to_underlying()
                ),
                format!(
                    "dirty {} 100",
                    WindowClass::WC_VEHICLE_DEPOT.to_underlying()
                ),
            ]
        );
    }
    assert_eq!(failures(), 0);
}

const EXECUTE: DoCommandFlags = DoCommandFlags::from_element(DoCommandFlag::Execute);
const SERVICE: DepotCommandFlags = DepotCommandFlags::from_element(DepotCommandFlag::Service);
const HALT: OrderDepotActionFlags = OrderDepotActionFlags::from_element(OrderDepotActionFlag::Halt);
/// The tables of a depot order without airports, stations or a depot to find.
fn depot_tables() -> &'static VehicleServices {
    let companies = TestCompanies::new().leak();
    companies.add(OWNER, |_| {});
    let identity = companies.identity(&tt::COMPANY_IDENTITY);
    let shared = bind_company(
        identity,
        &Shared {
            current_company: owner,
            local_company: owner,
            map: crate::map_func::fixture::statics(),
            station_pool: tt::NO_STATIONS,
            ..tt::SHARED
        },
    );
    crate::newgrf_airport::exchange(leak(crate::newgrf_airport::Services::with_shared(shared)));
    tables::vehicles(&tables::Parts {
        scheduler: crate::vehicle::scheduler::SchedulerServices {
            aircraft: leak(crate::aircraft::Leaves {
                shared,
                vehicle: leak(VehicleServices {
                    engine_pool: hangar_engine(),
                    ..tt::VEHICLE
                }),
                ..tt::AIRCRAFT_LEAVES
            }),
            train: &tt::TRAIN_LEAVES,
            ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
        },
        ..tables::Parts::new(shared, log_slot)
    })
}
/// `v->SendToDepot(flags, command)` with a round trip time to clear.
fn send(
    vs: &VehicleServices,
    v: VehicleRef,
    flags: DoCommandFlags,
    command: DepotCommandFlags,
) -> crate::test_kit::RecordedCost {
    let out = FakeCost::new();
    crate::orders::consist(v).set_round_trip_time(77);
    send_to_depot(
        v,
        SendToDepot { flags, command },
        out.cost(),
        commands(),
        vs,
    );
    out.state()
}
fn trip(v: VehicleRef) -> i32 {
    crate::orders::consist(v).round_trip_time()
}
/// A ship on its way.
fn ship() -> VehicleRef {
    let v = vehicle(VehicleType::VEH_SHIP, FRONT);
    crate::ship_control::Ship::of(v).set_state(crate::track_type::TrackBits::TRACK_BIT_X);
    v
}
fn depot_order(v: VehicleRef, order: OrderDepotTypeFlags, action: OrderDepotActionFlags) {
    crate::orders::current_order(v).make_go_to_depot(
        DestinationID::from_base(4),
        order,
        OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate),
        action,
        CargoType::CARGO_NO_REFIT,
    );
}

/// `Vehicle::SendToDepot` up to the depot search: who may be sent, and an aircraft without a
/// hangar to find.
#[test]
fn send_to_depot_refuses_before_and_after_the_search() {
    if crate::services_assert::isolate_test_check(
        "vehicle::lifecycle::tests::send_to_depot_refuses_before_and_after_the_search",
        record_failure,
    ) {
        return;
    }
    let _map = crate::map_func::fixture::TestMap::new(6, 6);
    let vs = depot_tables();

    // Another company's, a crashed and a stopped vehicle in a depot are refused, in this order,
    // before the unbunching data goes.
    let v = ship();
    v.set_owner(CompanyID::from_base(2));
    v.set_vehstatus(VehStates::from_element(VehState::Crashed));
    let foreign = send(vs, v, EXECUTE, SERVICE);
    assert_eq!(
        foreign.error,
        crate::table::strings::STR_ERROR_OWNED_BY,
        "ownership comes first"
    );
    v.set_owner(OWNER);
    let refused = send(vs, v, EXECUTE, SERVICE);
    assert!(refused.failed && refused.error == StringID::INVALID_STRING_ID);
    v.set_vehstatus(VehStates::from_element(VehState::Stopped));
    crate::ship_control::Ship::of(v).set_state(crate::track_type::TrackBits::TRACK_BIT_DEPOT);
    assert!(send(vs, v, EXECUTE, SERVICE).failed);
    assert_eq!(trip(v), 77);

    // Without a hangar to find, the aircraft keeps its order.
    let v = vehicle(VehicleType::VEH_AIRCRAFT, FRONT);
    v.set_subtype(crate::aircraft::AircraftSubType::AIR_AIRCRAFT.to_underlying());
    v.set_engine_type(tables::PLAIN_ENGINE);
    let missing = send(vs, v, EXECUTE, SERVICE);
    assert_eq!(missing.error, STR_ERROR_CAN_T_SEND_AIRCRAFT_TO_HANGAR);
    assert_eq!(v.current_order().get_type(), OrderType::OT_NOTHING);
    assert_eq!(
        [
            VehicleType::VEH_TRAIN,
            VehicleType::VEH_ROAD,
            VehicleType::VEH_SHIP
        ]
        .map(no_depot),
        [
            STR_ERROR_UNABLE_TO_FIND_ROUTE_TO,
            STR_ERROR_UNABLE_TO_FIND_LOCAL_DEPOT,
            STR_ERROR_UNABLE_TO_FIND_LOCAL_DEPOT
        ]
    );
    assert_eq!(failures(), 0);
}

/// `Vehicle::SendToDepot` with a depot order already there: its change, its cancellation, and
/// what `Execute` alone does.
#[test]
fn send_to_depot_changes_and_cancels_the_order_that_is_there() {
    const PART_OF_ORDERS: OrderDepotTypeFlags =
        OrderDepotTypeFlags::from_element(OrderDepotTypeFlag::PartOfOrders);
    if crate::services_assert::isolate_test_check(
        "vehicle::lifecycle::tests::send_to_depot_changes_and_cancels_the_order_that_is_there",
        record_failure,
    ) {
        return;
    }
    let _map = crate::map_func::fixture::TestMap::new(6, 6);
    let vs = depot_tables();
    let dont_cancel = DepotCommandFlags::from_element(DepotCommandFlag::DontCancel);
    let state = |v: VehicleRef| {
        let order = v.current_order();
        (
            order.get_type(),
            order.get_depot_order_type(),
            order.get_depot_action_type(),
        )
    };
    let _recording = Recording::start();

    // A send of the other kind to the same depot changes the order's action and drops its type.
    for (action, command, changed) in [
        (HALT, SERVICE, OrderDepotActionFlags::EMPTY),
        (OrderDepotActionFlags::EMPTY, DepotCommandFlags::EMPTY, HALT),
        // `DontCancel` does not stop the change.
        (
            HALT,
            SERVICE.with(dont_cancel),
            OrderDepotActionFlags::EMPTY,
        ),
    ] {
        let v = ship();
        depot_order(v, PART_OF_ORDERS, action);
        assert!(send(vs, v, DoCommandFlags::EMPTY, command).succeeded());
        assert_eq!(state(v), (OrderType::OT_GOTO_DEPOT, PART_OF_ORDERS, action));
        assert_eq!(trip(v), 77, "a test run changes nothing");
        assert!(send(vs, v, EXECUTE, command).succeeded());
        assert_eq!(
            state(v),
            (
                OrderType::OT_GOTO_DEPOT,
                OrderDepotTypeFlags::EMPTY,
                changed
            )
        );
        assert_eq!(trip(v), 0);
    }

    // The same kind again cancels the order, unless `DontCancel` is set.
    let v = ship();
    depot_order(v, OrderDepotTypeFlags::EMPTY, HALT);
    assert!(send(vs, v, EXECUTE, dont_cancel).failed);
    assert_eq!(v.current_order().get_type(), OrderType::OT_GOTO_DEPOT);
    assert!(send(vs, v, DoCommandFlags::EMPTY, DepotCommandFlags::EMPTY).succeeded());
    assert_eq!(v.current_order().get_type(), OrderType::OT_GOTO_DEPOT);
    drain();
    assert!(send(vs, v, EXECUTE, DepotCommandFlags::EMPTY).succeeded());
    assert_eq!(v.current_order().get_type(), OrderType::OT_DUMMY);
    let widget = format!(
        "widget {} 5 {}",
        WindowClass::WC_VEHICLE_VIEW.to_underlying(),
        VehicleViewWidgets::WID_VV_START_STOP.to_underlying()
    );
    assert_eq!(drain(), [widget]);

    // A ground vehicle's cancellation also stops the implicit orders.
    let v = vehicle(VehicleType::VEH_ROAD, FRONT);
    v.set_subtype(crate::ground_vehicle::set_front_engine(0));
    depot_order(v, OrderDepotTypeFlags::EMPTY, HALT);
    assert!(send(vs, v, EXECUTE, DepotCommandFlags::EMPTY).succeeded());
    assert_eq!(v.current_order().get_type(), OrderType::OT_DUMMY);
    assert!(crate::bitmath_func::has_bit(
        v.get_ground_vehicle_flags(),
        crate::ground_vehicle::GroundVehicleFlags::GVF_SUPPRESS_IMPLICIT_ORDERS.to_underlying()
    ));

    assert_eq!(failures(), 0);
}

/// `_economy_vehicles_yearly`: a primary vehicle at least two years old that lost money reaches
/// its owner's AI, and the player's news when the vehicle is theirs and the setting is on; each
/// primary vehicle's profit moves to last year.
#[test]
fn a_new_year_reports_the_losses_and_moves_the_profits() {
    static WARN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    extern "C" fn days(_: bool) -> bool {
        false
    }
    if crate::services_assert::isolate_test_check(
        "vehicle::lifecycle::tests::a_new_year_reports_the_losses_and_moves_the_profits",
        record_failure,
    ) {
        return;
    }
    let companies = TestCompanies::new().leak();
    companies.add(OWNER, |_| {});
    companies.add(CompanyID::from_base(2), |_| {});
    let identity = companies.identity(&tt::COMPANY_IDENTITY);
    let _identity = crate::test_kit::install_company_identity(identity);
    let shared = bind_company(
        identity,
        &Shared {
            company_identity: crate::test_kit::company_identity,
            local_company: owner,
            settings: leak(crate::settings_type::SettingAddresses {
                vehicle_income_warn: WARN.as_ptr(),
                ..crate::settings_type::SettingAddresses::NULL
            }),
            vehicle_next,
            ..tt::SHARED
        },
    );
    let vs = tables::vehicles(&tables::Parts {
        clock: leak(crate::timer_game_common::ClockServices {
            using_wallclock_units: days,
            ..tt::CLOCK
        }),
        identity,
        groups: leak(crate::fleet::GroupServices {
            shared,
            ..tt::FLEET_GROUPS
        }),
        ..tables::Parts::new(shared, log_slot)
    });
    let two_years = VEHICLE_PROFIT_MIN_AGE.base();
    // The owner, the age and this year's profit, in 1/256.
    let cases = [
        (OWNER, two_years, -257),
        (OWNER, two_years - 1, -257),
        (OWNER, two_years, 256),
        (CompanyID::from_base(2), two_years, -1),
    ];
    for warn in [false, true] {
        WARN.store(warn, std::sync::atomic::Ordering::Relaxed);
        let vehicles: Vec<_> = (0..)
            .zip(cases)
            .map(|(id, (owner, age, profit))| {
                let v = vehicle(VehicleType::VEH_SHIP, VehicleID::from_base(id));
                v.set_owner(owner);
                v.set_economy_age(crate::timer_game_economy::EconomyDate::from_base(age));
                v.set_profit_this_year(profit);
                v
            })
            .collect();
        // Not a primary vehicle: nothing of it changes.
        let shadow = vehicle(VehicleType::VEH_EFFECT, VehicleID::from_base(4));
        shadow.set_profit_this_year(-9);
        VEHICLES.set([vehicles.clone(), vec![shadow]].concat());
        let recording = Recording::start();
        economy_vehicles_yearly(vs);
        drop(recording);
        let details = WindowClass::WC_VEHICLE_DETAILS.to_underlying();
        let unprofitable = crate::script_event::ScriptEventType::ET_VEHICLE_UNPROFITABLE;
        let event = |id| format!("event {unprofitable:?} {id}");
        let advice = AdviceType::VehicleUnprofitable.to_underlying();
        let mut expected: Vec<_> = warn
            .then(|| format!("advice {advice}"))
            .into_iter()
            .collect();
        expected.extend([
            event(0),
            format!("dirty {details} 0"),
            format!("dirty {details} 1"),
            format!("dirty {details} 2"),
            event(3),
            format!("dirty {details} 3"),
        ]);
        expected.extend(
            [
                WindowClass::WC_TRAINS_LIST,
                WindowClass::WC_SHIPS_LIST,
                WindowClass::WC_ROADVEH_LIST,
                WindowClass::WC_AIRCRAFT_LIST,
            ]
            .map(|cls| format!("classes {}", cls.to_underlying())),
        );
        assert_eq!(drain(), expected, "warn {warn}");
        for (v, (_, _, profit)) in vehicles.iter().zip(cases) {
            assert_eq!((v.profit_last_year(), v.profit_this_year()), (profit, 0));
        }
        assert_eq!(shadow.profit_this_year(), -9);
    }
    VEHICLES.take();
    assert_eq!(failures(), 0);
}
