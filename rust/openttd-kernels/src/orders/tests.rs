//! Tests of `orders.rs`: the order views and writers against `order_base.h`'s layout, the
//! bodies whose effects the harness cannot see (windows, news and the native fatal paths),
//! and the command bodies' native `CommandCost` constructions.
//!
//! The fixture holds a vehicle pool descriptor whose shells are the integers `index + 1`,
//! each with a fresh record, `Consist` and `VehicleOrders`, and one order list record, all on
//! the test's own thread. The order backup pool is the production one, which a test reaches
//! through [`TestBackups`].

use super::{
    CmdBulkChangeTimetable, CmdInsertOrder, CmdSetVehicleOnTime, Consist, Leaves, Order,
    OrderBackup, OrderBackupID, OrderList, OrderView, VehicleOrders, change_timetable,
    check_orders, cmd_bulk_change_timetable, cmd_insert_order, cmd_set_vehicle_on_time,
    current_order, free, is_waiting_for_unbunching, make_dummy, openttd_rust_consist_new,
    openttd_rust_order_list_new, openttd_rust_order_vector_insert, openttd_rust_vehicle_orders_new,
    order_condition_compare, process_conditional_order, remove_from_shared,
};
use crate::cargo_type::CargoType;
use crate::command_type::DoCommandFlags;
use crate::company_type::CompanyID;
use crate::group_type::GroupID;
use crate::order_type::{
    DestinationID, ModifyTimetableFlags, OrderConditionComparator, OrderConditionVariable,
    OrderDepotActionFlag, OrderDepotActionFlags, OrderDepotTypeFlags, OrderLoadType,
    OrderNonStopFlags, OrderType, OrderUnloadType, VehicleOrderID,
};
use crate::pool::{PoolDescriptor, PoolSlot};
use crate::services::{ByteSpan, CommandCost, CommandCostServices, Cost};
use crate::station_type::StationID;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_CAN_T_ADD_ORDER, STR_ERROR_NO_BUOY, STR_ERROR_NO_RAIL_WAYPOINT,
    STR_ERROR_NO_ROAD_WAYPOINT, STR_ERROR_TIMETABLE_NOT_STARTED,
    STR_NEWS_VEHICLE_HAS_DUPLICATE_ENTRY, STR_NEWS_VEHICLE_HAS_TOO_FEW_ORDERS,
    STR_NEWS_VEHICLE_HAS_VOID_ORDER,
};
use crate::test_kit::{ScopedTls, TestPool};
use crate::vehicle::VehicleRef;
use crate::vehicle_base::GroundVehicleSubtypeFlags;
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_gui::VehicleInvalidateWindowData;
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::vehiclelist::{VehicleListIdentifier, VehicleListType};
use crate::window_type::{WindowClass, WindowNumber};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::{self, null_mut};

/// The fixture pool's slot count: indices at or past it are outside the pool.
const SLOTS: usize = 8;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static POOL: Cell<*mut PoolDescriptor> = const { Cell::new(null_mut()) };
    static POOL_VIEW: Cell<*const PoolDescriptor> = const { Cell::new(ptr::null()) };
    static POOL_OWNER: RefCell<Option<TestPool<VehicleID, VehicleRecord, c_void>>> =
        const { RefCell::new(None) };
    static LIST: Cell<*mut OrderList> = const { Cell::new(null_mut()) };
    static INVALIDATED: RefCell<Vec<(u32, i32)>> = const { RefCell::new(Vec::new()) };
    static TICK: Cell<u64> = const { Cell::new(0) };
    /// Each vehicle's name, by index.
    static NAMES: RefCell<[Vec<u8>; SLOTS]> = const { RefCell::new([const { Vec::new() }; SLOTS]) };
    /// The first vehicle `set_name` named, with its service interval at the call.
    static RENAMED: Cell<Option<(usize, u16)>> = const { Cell::new(None) };
    /// `_networking` and `_network_server`.
    static NETWORK: Cell<(bool, bool)> = const { Cell::new((false, false)) };
}

/// The fixture pool's slot `index`.
fn slot(index: usize) -> PoolSlot {
    assert!(index < SLOTS);
    POOL_OWNER.with_borrow(|pool| pool.as_ref().expect("fixture pool").slot(index))
}
extern "C" fn record_from_shell(
    shell: *mut crate::vehicle_base::OpenTTDVehicleShell,
) -> *mut VehicleRecord {
    slot(shell.addr() - 1).record.cast()
}
#[expect(
    unsafe_code,
    reason = "exports a fixture callback over its live records"
)]
unsafe extern "C" fn vehicle_id(v: *mut crate::vehicle_base::VehicleRecord) -> u32 {
    u32::try_from(VehicleRef::of(v).shell().addr() - 1).unwrap()
}
extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
    const TABLE: crate::newgrf_vehicle::Services =
        crate::newgrf_vehicle::TEST_TABLE.with_index(vehicle_id);
    ptr::from_ref(&TABLE)
}
#[expect(
    unsafe_code,
    reason = "exports a fixture callback over its live records"
)]
unsafe extern "C" fn invalidate_vehicle_order(
    v: *mut crate::vehicle_base::OpenTTDVehicleShell,
    data: i32,
) {
    let index = u32::try_from(v.addr() - 1).unwrap();
    INVALIDATED.with_borrow_mut(|i| i.push((index, data)));
}
extern "C" fn vehicle_name(v: *mut ()) -> ByteSpan {
    NAMES.with_borrow(|names| ByteSpan::of(&names[v.addr() - 1]))
}
#[expect(
    unsafe_code,
    reason = "exports a fixture callback over its live records"
)]
extern "C" fn set_vehicle_name(v: *mut (), name: ByteSpan) {
    let index = v.addr() - 1;
    // SAFETY: The caller's live name, copied before anything changes it.
    let name = unsafe { name.bytes() }.to_vec();
    NAMES.with_borrow_mut(|names| names[index] = name);
    // SAFETY: The fixture's live consist.
    let interval =
        unsafe { (*consist(VehicleRef::of(slot(index).record.cast()))).service_interval };
    RENAMED.set(Some((index, interval)));
}
/// `Vehicle::Iterate(from)` over the fixture pool.
extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
    POOL_OWNER.with_borrow(|pool| {
        let pool = pool.as_ref().expect("fixture pool");
        (from as usize..pool.slots_len())
            .map(|index| pool.slot(index).record)
            .find(|record| !record.is_null())
            .map(|record| VehicleRef::of(record.cast()))
    })
}
extern "C" fn networking() -> bool {
    NETWORK.get().0
}
extern "C" fn network_server() -> bool {
    NETWORK.get().1
}
extern "C" fn company_table() -> *const crate::company::Services {
    leak(crate::company::Services {
        finance: leak(crate::company::FinanceServices {
            networking,
            ..crate::test_tables::FINANCE
        }),
        network_server,
        ..crate::test_tables::COMPANY
    })
}
extern "C" fn command_table() -> &'static crate::services::CommandServices {
    leak(crate::services::CommandServices {
        company: company_table,
        ..crate::test_tables::COMMANDS
    })
}
extern "C" fn command_post() -> &'static crate::command_post::Services {
    leak(crate::command_post::Services {
        command: command_table,
        ..crate::test_tables::COMMAND_POST
    })
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    leak(crate::station_cmd::CommandServicesTable {
        cost: &raw const FAKE_COSTS,
        command: command_table(),
        ..crate::test_tables::STATION_COMMANDS
    })
}
static FAKE_COSTS: CommandCostServices = crate::test_kit::FAKE_COMMAND_COSTS;
/// `Group::GetIfValid` over an empty group pool.
extern "C" fn no_group(_: GroupID) -> crate::fleet::GroupRecord {
    crate::fleet::GroupRecord {
        shell: null_mut(),
        group: null_mut(),
        statistics: null_mut(),
        index: 0,
    }
}

/// Name the fixture vehicle `index`.
pub(crate) fn set_name(index: usize, name: &[u8]) {
    NAMES.with_borrow_mut(|names| names[index] = name.to_vec());
}
/// `v->index` of a fixture vehicle's shell, for the codec's reference saving.
pub(crate) extern "C" fn shell_index(shell: *const c_void) -> u32 {
    u32::try_from(shell.addr() - 1).unwrap()
}
/// The record of the fixture vehicle `index`, for the codec's pointer fixing.
pub(crate) extern "C" fn record_at(index: usize) -> *mut c_void {
    slot(index).record
}

/// `_networking` and `_network_server` for the orders tables this thread's fixtures make.
pub(crate) fn set_network(networking: bool, server: bool) {
    NETWORK.set((networking, server));
}

/// The process-wide order backup pool for one test: it holds [`crate::town::tests::GLOBAL_LOCK`]
/// and empties the pool when it ends. A test that also takes the codec makes this first.
#[must_use]
pub(crate) struct TestBackups {
    pool: crate::pool::TypedPool<OrderBackupID, OrderBackup, OrderBackup>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl TestBackups {
    pub(crate) fn new() -> Self {
        let lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Self {
            pool: super::ORDER_BACKUP_POOL.view(),
            _lock: lock,
        }
    }
    /// The slot and backup of each live backup.
    #[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
    pub(crate) fn live(&self) -> Vec<(usize, *mut OrderBackup)> {
        // SAFETY: The lock serializes the never-freed pool.
        unsafe { self.pool.iter() }
            .map(|(slot, _, ob)| (slot, ob))
            .collect()
    }
    /// Empty the pool, keeping the lock: a test that holds the codec must not take it again.
    #[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
    pub(crate) fn clear(&mut self) {
        for (slot, ob) in self.live() {
            // SAFETY: A live backup. Its member names its slot again, so that deleting a loaded
            // backup passes the assertion `deleting_a_loaded_backup_past_slot_0_asserts` tests.
            unsafe { (*ob).index = OrderBackupID::from_base(u8::try_from(slot).unwrap()) };
        }
        super::ORDER_BACKUP_POOL.clean();
    }
    /// The live backup in `slot`.
    #[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
    pub(crate) fn at(&self, slot: usize) -> &OrderBackup {
        let live = self.live();
        let &(_, ob) = live.iter().find(|&&(s, _)| s == slot).expect("live backup");
        // SAFETY: A live backup, which the test changes only through later calls.
        unsafe { &*ob }
    }
}

impl Drop for TestBackups {
    fn drop(&mut self) {
        self.clear();
    }
}

extern "C" fn tick_counter() -> u64 {
    TICK.get()
}
extern "C" fn local_company() -> u8 {
    0
}

use crate::test_kit::leak;

/// `OrderReviewSystem` 2: check every vehicle's orders.
static ORDER_REVIEW_SYSTEM: u8 = 2;

/// Restores the previous `POOL_OWNER` entry on drop, dropping the current `TestPool`.
struct ScopedPool(Option<TestPool<VehicleID, VehicleRecord, c_void>>);

impl ScopedPool {
    fn install(pool: TestPool<VehicleID, VehicleRecord, c_void>) -> Self {
        Self(POOL_OWNER.with_borrow_mut(|slot| slot.replace(pool)))
    }
}

impl Drop for ScopedPool {
    fn drop(&mut self) {
        let restored = self.0.take();
        let _dropped = POOL_OWNER.with_borrow_mut(|slot| std::mem::replace(slot, restored));
    }
}

/// Active orders fixture; keeps `POOL` and `POOL_VIEW` cleared before `TestPool` drops.
#[must_use]
pub(crate) struct Fixture {
    pub(crate) leaves: &'static Leaves,
    // Declared before `_pool_owner` so TLS pointers restore before `TestPool` drops.
    _pool_view: ScopedTls<*const PoolDescriptor>,
    _pool: ScopedTls<*mut PoolDescriptor>,
    _pool_owner: ScopedPool,
}

/// The thread's fixture: an empty pool of `SLOTS` slots, a fresh order list, and the
/// orders table over them. The pool is owned by the returned [`Fixture`]; table owners are leaked.
pub(crate) fn leaves() -> Fixture {
    let pool = TestPool::<VehicleID, VehicleRecord, c_void>::new(SLOTS);
    let pool_mut = pool.descriptor_mut();
    let pool_view = pool.descriptor();
    let pool_slot = pool.descriptor_slot();
    let pool_owner = ScopedPool::install(pool);
    let pool_guard = ScopedTls::set(&POOL, pool_mut);
    let pool_view_guard = ScopedTls::set(&POOL_VIEW, pool_view);
    let scheduler = leak(crate::vehicle::scheduler::SchedulerServices {
        pool: pool_slot,
        ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
    });
    LIST.set(openttd_rust_order_list_new());
    INVALIDATED.with_borrow_mut(Vec::clear);
    NAMES.set([const { Vec::new() }; SLOTS]);
    RENAMED.set(None);
    NETWORK.set((false, false));
    let shared = leak(crate::services::Services {
        local_company,
        tick_counter,
        command_post,
        station_commands,
        vehicle_next,
        settings: leak(crate::settings_type::SettingAddresses {
            order_review_system: &raw const ORDER_REVIEW_SYSTEM,
            ..crate::settings_type::SettingAddresses::NULL
        }),
        ..crate::test_tables::SHARED
    });
    let maintenance = leak(crate::vehicle::maintenance::Services {
        shared,
        group: leak(crate::fleet::GroupServices {
            group_get_if_valid: no_group,
            ..crate::test_tables::FLEET_GROUPS
        }),
        ..crate::test_tables::MAINTENANCE
    });
    let base = leak(crate::vehicle::VehicleServices {
        maintenance,
        newgrf,
        record_from_shell,
        ..crate::test_tables::VEHICLE
    });
    let leaves = leak(Leaves {
        base,
        invalidate_vehicle_order,
        scheduler,
        vehicle_transactions: leak(crate::vehicle_transactions::TransactionServices {
            shared,
            groups: leak(crate::fleet::GroupServices {
                vehicles: base,
                ..crate::test_tables::FLEET_GROUPS
            }),
            name: vehicle_name,
            set_name: set_vehicle_name,
            ..crate::test_tables::VEHICLE_TRANSACTION
        }),
        ..crate::test_tables::ORDERS
    });
    Fixture {
        leaves,
        _pool_view: pool_view_guard,
        _pool: pool_guard,
        _pool_owner: pool_owner,
    }
}

/// `new (VehicleID(index)) Vehicle(kind)` in the fixture pool, a front engine of company 0
/// with its consist and order owners.
#[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
pub(crate) fn vehicle(index: usize, kind: VehicleType) -> VehicleRef {
    let record = VehicleRecord::new(ptr::without_provenance_mut(index + 1), kind);
    // SAFETY: The fresh record has no other access in progress.
    unsafe {
        (*record).consist = openttd_rust_consist_new();
        (*record).orders = openttd_rust_vehicle_orders_new();
        (*record).first = record;
    }
    POOL_OWNER.with_borrow_mut(|pool| {
        pool.as_mut().expect("fixture pool").insert(
            index,
            ptr::without_provenance_mut(index + 1),
            record,
        );
    });
    let v = VehicleRef::of(record.cast());
    v.set_subtype(1 << GroundVehicleSubtypeFlags::GVSF_FRONT.to_underlying());
    v.set_owner(CompanyID::from_base(0));
    v
}
pub(crate) fn consist(v: VehicleRef) -> *mut Consist {
    super::consist(v).0
}
fn orders(v: VehicleRef) -> *mut VehicleOrders {
    super::vehicle_orders(v)
}
/// Link `vehicles`, in order, as the shared chain of the fixture list.
#[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
pub(crate) fn share(vehicles: &[VehicleRef]) {
    let list = LIST.get();
    // SAFETY: The fixture's live owners, with no other access live.
    unsafe {
        (*list).num_vehicles = u32::try_from(vehicles.len()).unwrap();
        (*list).first_shared = vehicles[0].shell();
        for (i, v) in vehicles.iter().enumerate() {
            let o = orders(*v);
            (*o).orders = list;
            (*o).previous_shared = if i == 0 {
                null_mut()
            } else {
                vehicles[i - 1].shell()
            };
            (*o).next_shared = vehicles.get(i + 1).map_or(null_mut(), |n| n.shell());
        }
    }
}
/// Append `order` to the fixture list's orders, counting a manual order as `InsertOrderAt`
/// counts it; each test sets the durations it reads.
#[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
pub(crate) fn push(order: Order) {
    let list = LIST.get();
    // SAFETY: The fixture's live list; the order is copied in.
    unsafe {
        let vector = &raw mut (*list).orders;
        openttd_rust_order_vector_insert(vector, (*vector).length, &raw const order);
        if !view(&order).is_type(OrderType::OT_IMPLICIT) {
            (*list).num_manual_orders += 1;
        }
    }
}
fn order_with(edit: impl FnOnce(super::OrderRef)) -> Order {
    let mut order = Order::default();
    edit(order.edit());
    order
}
#[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
fn view(o: &Order) -> OrderView<'_> {
    // SAFETY: A reference names a live, initialized order.
    unsafe { OrderView::of(o) }
}

/// Exit code of [`ends_unreachable`]'s child at the bound native `NOT_REACHED`.
const NOT_REACHED_EXIT: i32 = 87;
/// What the bound native `NOT_REACHED` writes before it ends the child.
const NOT_REACHED_MARKER: &str = "openttd-rust test: orders reached the native NOT_REACHED";

/// Run `body` in a child of this test binary whose native `NOT_REACHED` callback is bound
/// to write a marker and exit, and require the child to end through that callback.
#[expect(unsafe_code, reason = "binds the leaked fixture table in the child")]
fn ends_unreachable(name: &str, body: impl FnOnce()) {
    extern "C" fn record_not_reached(_: *const u8, _: usize, _: u32) {
        eprintln!("{NOT_REACHED_MARKER}");
        std::process::exit(NOT_REACHED_EXIT);
    }
    extern "C" fn abort_on_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        std::process::abort();
    }
    if crate::services_assert::isolate_test_ends(name, NOT_REACHED_EXIT, NOT_REACHED_MARKER) {
        return;
    }
    // `assert_with` reads only `assertions` of the bound map statics.
    let map = leak(crate::map_func::MapStatics {
        base: ptr::null(),
        extended: ptr::null(),
        size: ptr::null(),
        log_x: ptr::null(),
        log_y: ptr::null(),
        assertions: true,
    });
    let shared = leak(crate::services::Services {
        not_reached: record_not_reached,
        map,
        ..crate::test_tables::SHARED
    });
    // SAFETY: The leaked map statics live through the child's last assertion.
    unsafe { crate::services_assert::bind_test_policy(abort_on_failure, shared) };
    body();
    // Reaching this line would mean the unreachable path returned.
    std::process::exit(0);
}

/// `Vehicle::IsWaitingForUnbunching` past its depot assertion: a vehicle sharing a
/// two-order list whose previous order is its unbunching depot order waits while its next
/// departure is still ahead, and does not wait once that tick comes or without a shared list.
#[test]
#[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
fn is_waiting_for_unbunching_follows_the_shared_list_and_departure_time() {
    let fixture = leaves();
    let s = fixture.leaves;
    let v = vehicle(0, VehicleType::VEH_ROAD);
    let other = vehicle(1, VehicleType::VEH_ROAD);
    share(&[v, other]);
    push(order_with(|o| {
        o.make_go_to_depot(
            DestinationID::from_base(0),
            OrderDepotTypeFlags::from_base(0),
            OrderNonStopFlags::from_base(0),
            OrderDepotActionFlags::from_element(OrderDepotActionFlag::Unbunch),
            CargoType::CARGO_NO_REFIT,
        );
    }));
    push(order_with(|o| {
        o.make_go_to_station(StationID::from_base(1));
    }));
    TICK.set(100);
    let c = consist(v);
    // SAFETY: Each write is to the fixture's leaked owners, with no other access live.
    unsafe {
        // The second order is current, so the previous one is the unbunching depot order.
        (*c).cur_implicit_order_index = 1;
        (*c).depot_unbunching_next_departure = 101;
    }
    assert!(is_waiting_for_unbunching(v, s));
    // SAFETY: As above.
    unsafe { (*c).depot_unbunching_next_departure = 100 };
    assert!(!is_waiting_for_unbunching(v, s));
    // SAFETY: As above.
    unsafe {
        (*c).depot_unbunching_next_departure = 101;
        (*LIST.get()).num_vehicles = 1;
    };
    assert!(!is_waiting_for_unbunching(v, s));
    // SAFETY: As above.
    unsafe { (*LIST.get()).num_vehicles = 2 };
    assert!(is_waiting_for_unbunching(v, s));
}

/// `Order::AssignOrder` copies each of the seven members of the source order.
#[test]
fn assign_order_copies_every_member() {
    let source = Order {
        r#type: 0x15,
        flags: 0x26,
        dest: 0x3456,
        refit_cargo: 7,
        wait_time: 0x1234,
        travel_time: 0x2345,
        max_speed: 0x3456,
    };
    let mut target = Order::default();
    target.edit().assign_order(view(&source));
    let fields = |o: &Order| {
        (
            o.r#type,
            o.flags,
            o.dest,
            o.refit_cargo,
            o.wait_time,
            o.travel_time,
            o.max_speed,
        )
    };
    assert_eq!(fields(&target), fields(&source));
}

/// `OrderList::MoveOrder` rotates the moved order to its new place in both directions, as
/// `std::rotate` over the original's vector does, and leaves the list unchanged for an equal
/// pair or an index at or past the order count.
#[test]
fn move_order_rotates_the_order_into_place_both_ways() {
    let _fixture = leaves();
    for i in 0..6 {
        push(order_with(|o| {
            o.make_go_to_station(StationID::from_base(i));
        }));
    }
    let list = super::OrderListRef::of(LIST.get());
    let destinations = || -> Vec<u16> {
        (0..list.len())
            .map(|i| list.order(i).view().get_destination().base())
            .collect()
    };
    list.move_order(VehicleOrderID::from_base(1), VehicleOrderID::from_base(4));
    assert_eq!(destinations(), [0, 2, 3, 4, 1, 5]);
    list.move_order(VehicleOrderID::from_base(4), VehicleOrderID::from_base(1));
    assert_eq!(destinations(), [0, 1, 2, 3, 4, 5]);
    list.move_order(VehicleOrderID::from_base(5), VehicleOrderID::from_base(0));
    assert_eq!(destinations(), [5, 0, 1, 2, 3, 4]);
    list.move_order(VehicleOrderID::from_base(2), VehicleOrderID::from_base(2));
    list.move_order(VehicleOrderID::from_base(6), VehicleOrderID::from_base(0));
    list.move_order(VehicleOrderID::from_base(0), VehicleOrderID::from_base(6));
    assert_eq!(destinations(), [5, 0, 1, 2, 3, 4]);
}

/// The `OrderView` getters, on orders whose fields are all distinct, against `order_base.h`'s
/// bit layouts: the unload type is bits 0-2 of `flags`, the load type bits 4-6, the
/// wait-timetabled flag bit 3 (`wait_time > 0` for a conditional order), and the skip-to
/// order of a conditional order is the whole `flags` byte.
mod order_view_getter_tests {
    use super::{CargoType, Order, OrderLoadType, OrderUnloadType, VehicleOrderID, view};

    fn order(r#type: u8, flags: u8, refit_cargo: u8, wait_time: u16) -> Order {
        Order {
            r#type,
            flags,
            dest: 0x1234,
            refit_cargo,
            wait_time,
            travel_time: 888,
            max_speed: 999,
        }
    }

    #[test]
    fn a_station_order_decodes_its_flags_and_refit() {
        // OT_GOTO_STATION with non-stop bits; full load (2 << 4), wait timetabled (bit 3),
        // unload (1); refit to cargo 5.
        let o = order(0x41, 0x29, 5, 777);
        let v = view(&o);
        assert_eq!(v.unload_type(), OrderUnloadType::from_underlying(1));
        assert_eq!(v.load_type(), OrderLoadType::from_underlying(2));
        assert!(v.is_refit());
        assert!(!v.is_auto_refit());
        assert_eq!(v.refit_cargo(), CargoType::from_base(5));
        assert_eq!(v.condition_skip_to_order(), VehicleOrderID::from_base(0x29));
        assert!(v.is_wait_timetabled());
        assert_eq!(v.timetabled_wait(), 777);
        assert!(v.can_leave_with_cargo(false));
    }

    #[test]
    fn a_conditional_order_takes_its_wait_from_the_wait_time() {
        // OT_CONDITIONAL: bit 3 is part of the skip-to order, not the wait flag.
        let timetabled = order(7, 0x0A, 0xFD, 300);
        assert!(view(&timetabled).is_wait_timetabled());
        assert_eq!(view(&timetabled).timetabled_wait(), 300);
        assert_eq!(
            view(&timetabled).condition_skip_to_order(),
            VehicleOrderID::from_base(0x0A)
        );
        let untimed = order(7, 0x0A, 0xFD, 0);
        assert!(!view(&untimed).is_wait_timetabled());
        assert_eq!(view(&untimed).timetabled_wait(), 0);
        // The station order's bit 3 clear: not timetabled, whatever its wait time.
        assert_eq!(view(&order(1, 0x21, 0, 500)).timetabled_wait(), 0);
    }

    #[test]
    fn refit_cargo_values_decode_as_refit_and_auto_refit() {
        for (refit, is_refit, auto) in [
            (0, true, false),
            (63, true, false),
            (64, false, false),
            (0xFD, true, true),
            (0xFE, false, false),
            (0xFF, false, false),
        ] {
            let o = order(1, 0, refit, 0);
            assert_eq!(view(&o).is_refit(), is_refit, "refit cargo {refit}");
            assert_eq!(view(&o).is_auto_refit(), auto, "refit cargo {refit}");
            assert_eq!(view(&o).refit_cargo(), CargoType::from_base(refit));
        }
    }

    #[test]
    fn can_leave_with_cargo_follows_the_load_and_unload_types() {
        // (flags, has_cargo, expected): no load is 4 << 4; unload 1, transfer 2, no unload 4.
        for (flags, has_cargo, expected) in [
            (0x00, false, true),
            (0x40, false, false),
            (0x40, true, true),
            (0x41, true, false),
            (0x42, true, false),
            (0x44, true, true),
            (0x21, true, true),
        ] {
            let o = order(1, flags, 0xFE, 0);
            assert_eq!(
                view(&o).can_leave_with_cargo(has_cargo),
                expected,
                "flags {flags:#x}, has cargo {has_cargo}"
            );
        }
    }
}

/// `Order::Free` and `Order::MakeDummy` on a vehicle's current order write only the fields
/// `order_cmd.cpp` names: `Free` the type, flags and destination; `MakeDummy` the type and
/// flags. Every field starts with a distinct value, so a whole-order store fails.
#[test]
fn free_and_make_dummy_write_only_the_original_fields() {
    fn fields(o: Order) -> [u32; 7] {
        [
            o.r#type.into(),
            o.flags.into(),
            o.dest.into(),
            o.refit_cargo.into(),
            o.wait_time.into(),
            o.travel_time.into(),
            o.max_speed.into(),
        ]
    }
    let _fixture = leaves();
    let v = vehicle(0, VehicleType::VEH_TRAIN);
    let full = Order {
        r#type: 0x12,
        flags: 0x34,
        dest: 0x5678,
        refit_cargo: 0x9a,
        wait_time: 0xbcde,
        travel_time: 0xf012,
        max_speed: 0x3456,
    };
    current_order(v).copy_assign(full);
    free(v);
    assert_eq!(
        fields(current_order(v).view().copied()),
        [
            OrderType::OT_NOTHING.to_underlying().into(),
            0,
            0,
            0x9a,
            0xbcde,
            0xf012,
            0x3456
        ]
    );
    current_order(v).copy_assign(full);
    make_dummy(v);
    assert_eq!(
        fields(current_order(v).view().copied()),
        [
            OrderType::OT_DUMMY.to_underlying().into(),
            0,
            0x5678,
            0x9a,
            0xbcde,
            0xf012,
            0x3456
        ]
    );
}

/// `order_base.h` packs `type` as type (bits 0-3), stop location (4-5) and non-stop flags
/// (6-7), and `flags` as depot order type or unload type (0-2), depot action type (3-6) and
/// load type (4-6). The expectations are those fields of distinct stored values, so a getter
/// reading the wrong field or bits fails.
#[test]
fn view_getters_decode_the_original_bit_layout() {
    let order = Order {
        r#type: 0b1011_0110,
        flags: 0b1101_1010,
        dest: 0x1234,
        refit_cargo: 7,
        wait_time: 0x2345,
        travel_time: 0x3456,
        max_speed: 0x4567,
    };
    let view = view(&order);
    assert_eq!(view.get_type(), OrderType::from_underlying(6));
    assert_eq!(view.get_non_stop_type(), OrderNonStopFlags::from_base(2));
    assert_eq!(
        view.get_depot_order_type(),
        OrderDepotTypeFlags::from_base(2)
    );
    assert_eq!(
        view.get_depot_action_type(),
        OrderDepotActionFlags::from_base(11)
    );
    assert_eq!(view.get_destination(), DestinationID::from_base(0x1234));
    assert_eq!(view.get_destination().base(), 0x1234);
    assert_eq!(view.max_speed(), 0x4567);
    // Load type 5 is neither `FullLoad` (2) nor `FullLoadAny` (3).
    assert!(!view.is_full_load());
    let copy = view.copied();
    assert_eq!(
        (
            copy.r#type,
            copy.flags,
            copy.dest,
            copy.refit_cargo,
            copy.wait_time,
            copy.travel_time,
            copy.max_speed
        ),
        (0b1011_0110, 0b1101_1010, 0x1234, 7, 0x2345, 0x3456, 0x4567)
    );
}

#[test]
fn view_full_load_is_load_type_two_or_three() {
    for (flags, full) in [
        (0x20, true),
        (0x30, true),
        (0x40, false),
        (0x10, false),
        (0x0f, false),
    ] {
        let order = Order {
            flags,
            ..Order::default()
        };
        assert_eq!(view(&order).is_full_load(), full, "flags {flags:#x}");
    }
}

/// One native `CommandCost` error constructor call.
#[derive(Debug, PartialEq, Eq)]
enum Constructed {
    /// `CommandCost(msg)`.
    Error(u32),
    /// `CommandCost(msg, extra_msg)`.
    ErrorExtra(u32, u32),
}
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static CONSTRUCTED: RefCell<Vec<Constructed>> = const { RefCell::new(Vec::new()) };
}
extern "C" fn cost_error(_: *mut CommandCost, msg: u32) {
    CONSTRUCTED.with(|c| c.borrow_mut().push(Constructed::Error(msg)));
}
extern "C" fn cost_error_extra(_: *mut CommandCost, msg: u32, extra_msg: u32) {
    CONSTRUCTED.with(|c| c.borrow_mut().push(Constructed::ErrorExtra(msg, extra_msg)));
}
extern "C" fn cost_zero(_: *mut CommandCost) {}
extern "C" fn cost_success(_: *const CommandCost) -> bool {
    true
}
static COSTS: CommandCostServices = CommandCostServices {
    zero: cost_zero,
    error: cost_error,
    error_extra: cost_error_extra,
    success: cost_success,
    ..crate::test_tables::COMMAND_COSTS
};
extern "C" fn current_company() -> u8 {
    0
}
extern "C" fn company() -> *const crate::company::Services {
    const SHARED: crate::services::Services = crate::services::Services {
        current_company,
        ..crate::test_tables::SHARED
    };
    const COMPANY: crate::company::Services = crate::company::Services {
        shared: &SHARED,
        ..crate::test_tables::COMPANY
    };
    &COMPANY
}
/// Order entries write the original's `CommandCost` at their returns: `CMD_ERROR` as
/// `CommandCost(INVALID_STRING_ID)` (`CmdBulkChangeTimetable` of a vehicle outside the
/// pool), a single string (`CmdSetVehicleOnTime` before the timetable starts) and
/// `CmdInsertOrder`'s three waypoint returns, whose message and extra message take the
/// original's positions.
#[test]
fn order_errors_construct_the_original_command_costs() {
    let fixture = leaves();
    let base = fixture.leaves;
    let station_commands = leak(crate::station_cmd::CommandServicesTable {
        cost: &raw const COSTS,
        command: leak(crate::services::CommandServices {
            company,
            ..crate::test_tables::COMMANDS
        }),
        ..crate::test_tables::STATION_COMMANDS
    });
    let (station_pool, _) = crate::test_kit::TestStations::one(StationID::from_base(0), |st| {
        use crate::station_type::{StationFacilities, StationFacility};
        crate::base_station_base::add_facilities(
            st,
            StationFacilities::from_element(StationFacility::Waypoint),
        );
    });
    let s = leak(Leaves {
        base: leak(crate::vehicle::VehicleServices {
            maintenance: leak(crate::vehicle::maintenance::Services {
                shared: leak(crate::services::Services {
                    station_pool,
                    ..*base.shared()
                }),
                ..*base.maintenance()
            }),
            ..*base.base
        }),
        station_commands,
        ..*base
    });
    let train = vehicle(0, VehicleType::VEH_TRAIN);
    vehicle(1, VehicleType::VEH_ROAD);
    vehicle(2, VehicleType::VEH_SHIP);
    share(&[train]);
    let cost = Cost(ptr::NonNull::dangling().as_ptr(), &COSTS);
    let flags = DoCommandFlags::EMPTY;
    CONSTRUCTED.with(|c| c.borrow_mut().clear());
    cmd_bulk_change_timetable(
        s,
        cost,
        flags,
        CmdBulkChangeTimetable {
            veh: VehicleID::from_base(u32::try_from(SLOTS).unwrap()),
            mtf: ModifyTimetableFlags::MTF_WAIT_TIME,
            data: 0,
        },
    );
    cmd_set_vehicle_on_time(
        s,
        cost,
        flags,
        CmdSetVehicleOnTime {
            veh: VehicleID::from_base(0),
            apply_to_group: false,
        },
    );
    let order = order_with(|o| o.make_go_to_waypoint(StationID::from_base(0)));
    for veh in 0..3 {
        cmd_insert_order(
            s,
            cost,
            flags,
            CmdInsertOrder {
                veh: VehicleID::from_base(veh),
                sel_ord: VehicleOrderID::from_base(0),
                new_order: view(&order),
            },
        );
    }
    assert_eq!(
        CONSTRUCTED.with(RefCell::take),
        [
            Constructed::Error(StringID::INVALID_STRING_ID.base()),
            Constructed::Error(STR_ERROR_TIMETABLE_NOT_STARTED.base()),
            Constructed::ErrorExtra(
                STR_ERROR_CAN_T_ADD_ORDER.base(),
                STR_ERROR_NO_RAIL_WAYPOINT.base()
            ),
            Constructed::ErrorExtra(
                STR_ERROR_CAN_T_ADD_ORDER.base(),
                STR_ERROR_NO_ROAD_WAYPOINT.base()
            ),
            Constructed::ErrorExtra(STR_ERROR_CAN_T_ADD_ORDER.base(), STR_ERROR_NO_BUOY.base()),
        ]
    );
}

/// `OrderConditionCompare`: each of the eight comparators against the original's switch.
#[test]
fn order_condition_compare_follows_each_comparator() {
    use OrderConditionComparator as C;
    for (variable, value) in [(3, 3), (2, 3), (4, 3), (0, 0), (0, 5), (-1, 0)] {
        let expected = [
            (C::Equal, variable == value),
            (C::NotEqual, variable != value),
            (C::LessThan, variable < value),
            (C::LessThanOrEqual, variable <= value),
            (C::MoreThan, variable > value),
            (C::MoreThanOrEqual, variable >= value),
            (C::IsTrue, variable != 0),
            (C::IsFalse, variable == 0),
        ];
        for (occ, result) in expected {
            assert_eq!(
                order_condition_compare(occ, variable, value),
                result,
                "{occ:?} {variable} {value}"
            );
        }
    }
}

/// `default: NOT_REACHED()` for a comparator past `OCC_IS_FALSE`.
#[test]
fn order_condition_compare_past_is_false_is_not_reached() {
    ends_unreachable(
        "orders::tests::order_condition_compare_past_is_false_is_not_reached",
        || {
            order_condition_compare(OrderConditionComparator::End, 0, 0);
        },
    );
}

fn conditional(variable: OrderConditionVariable, skip_to: u8) -> Order {
    order_with(|o| {
        o.make_conditional(VehicleOrderID::from_base(skip_to));
        o.set_condition_variable(variable);
        o.set_condition_comparator(OrderConditionComparator::Equal);
    })
}

/// `ProcessConditionalOrder`: `OCV_UNCONDITIONALLY` returns the skip-to order, and an order
/// that is not conditional returns `INVALID_VEH_ORDER_ID` before any read of the vehicle,
/// whose record here holds no consist or order owners.
#[test]
fn process_conditional_order_returns_the_skip_to_order_or_none() {
    let fixture = leaves();
    let s = fixture.leaves;
    let record = VehicleRecord::new(ptr::without_provenance_mut(1), VehicleType::VEH_TRAIN);
    let v = VehicleRef::of(record.cast());
    let unconditional = conditional(OrderConditionVariable::Unconditionally, 3);
    assert_eq!(
        process_conditional_order(view(&unconditional), v, s),
        VehicleOrderID::from_base(3)
    );
    for order in [
        order_with(|o| o.make_go_to_station(StationID::from_base(4))),
        order_with(super::OrderRef::make_dummy),
        Order::default(),
    ] {
        assert_eq!(
            process_conditional_order(view(&order), v, s),
            VehicleOrderID::INVALID_VEH_ORDER_ID
        );
    }
}

/// `default: NOT_REACHED()` for `OCV_END`, the first variable with no arm.
#[test]
fn process_conditional_order_past_the_last_variable_is_not_reached() {
    ends_unreachable(
        "orders::tests::process_conditional_order_past_the_last_variable_is_not_reached",
        || {
            let fixture = leaves();
            let s = fixture.leaves;
            let v = vehicle(0, VehicleType::VEH_TRAIN);
            let order = conditional(OrderConditionVariable::End, 1);
            process_conditional_order(view(&order), v, s);
        },
    );
}

/// `ChangeTimetable` with `MTF_WAIT_TIME` writes the list's order and its durations, then,
/// for each shared vehicle, its `current_order` only where `cur_real_order_index` is the
/// order and `current_order` equals it, and dirties each vehicle's timetable window.
#[test]
#[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
fn change_timetable_updates_only_matching_current_orders() {
    let fixture = leaves();
    let s = fixture.leaves;
    let matching = vehicle(0, VehicleType::VEH_TRAIN);
    let other_order = vehicle(1, VehicleType::VEH_TRAIN);
    let other_index = vehicle(2, VehicleType::VEH_TRAIN);
    share(&[matching, other_order, other_index]);
    let target = order_with(|o| {
        o.make_go_to_station(StationID::from_base(5));
        o.set_wait_time(20);
        o.set_wait_timetabled(true);
    });
    push(order_with(|o| {
        o.make_go_to_station(StationID::from_base(4));
    }));
    push(target);
    for (v, index, current) in [
        (matching, 1, target),
        (
            other_order,
            1,
            order_with(|o| o.make_go_to_station(StationID::from_base(6))),
        ),
        (other_index, 0, target),
    ] {
        // SAFETY: The fixture's owners, with no other access live.
        unsafe { (*consist(v)).cur_real_order_index = index };
        current_order(v).copy_assign(current);
    }
    crate::window_func::testing::take();
    change_timetable(
        matching,
        VehicleOrderID::from_base(1),
        50,
        ModifyTimetableFlags::MTF_WAIT_TIME,
        true,
        s,
    );
    let wait = |v| {
        let o = current_order(v).view();
        (o.wait_time(), o.is_wait_timetabled())
    };
    assert_eq!(wait(matching), (50, true));
    assert_eq!(wait(other_order), (0, false));
    assert_eq!(wait(other_index), (20, true));
    let list = super::order_list(matching).unwrap();
    assert_eq!(list.order(1).view().wait_time(), 50);
    // SAFETY: The fixture's list.
    let (total, timetable) = unsafe {
        (
            (*LIST.get()).total_duration,
            (*LIST.get()).timetable_duration,
        )
    };
    assert_eq!((total, timetable), (30, 30));
    assert_eq!(
        crate::window_func::testing::take(),
        (0..3)
            .map(|i| crate::window_func::testing::Effect::SetWindowDirty(
                WindowClass::WC_VEHICLE_TIMETABLE,
                WindowNumber::from_base(i)
            ))
            .collect::<Vec<_>>()
    );
}

/// `default: NOT_REACHED()` for a flag past `MTF_TRAVEL_SPEED`.
#[test]
fn change_timetable_past_the_last_flag_is_not_reached() {
    ends_unreachable(
        "orders::tests::change_timetable_past_the_last_flag_is_not_reached",
        || {
            let fixture = leaves();
            let s = fixture.leaves;
            let v = vehicle(0, VehicleType::VEH_TRAIN);
            share(&[v]);
            push(order_with(|o| {
                o.make_go_to_station(StationID::from_base(4));
            }));
            change_timetable(
                v,
                VehicleOrderID::from_base(0),
                1,
                ModifyTimetableFlags::MTF_END,
                true,
                s,
            );
        },
    );
}

/// The shared-orders window number of a list whose first vehicle is `first`.
fn shared_window(first: u32) -> WindowNumber {
    VehicleListIdentifier {
        r#type: VehicleListType::VL_SHARED_ORDERS,
        vtype: VehicleType::VEH_TRAIN,
        company: CompanyID::from_base(0),
        index: first,
    }
    .to_window_number()
}

/// `Vehicle::RemoveFromShared`: with one vehicle left, the shared-orders window of the
/// vehicle type's list class and the old first's number is closed and the remaining vehicle's
/// orders invalidated; when the first vehicle leaves a longer list, that window is
/// invalidated with the new first's index and bit 31.
#[test]
#[allow(clippy::cast_possible_wrap, reason = "the original's `int` data")]
#[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
fn remove_from_shared_closes_or_renumbers_the_shared_orders_window() {
    use crate::window_func::testing::{Effect, take};
    let fixture = leaves();
    let s = fixture.leaves;
    let first = vehicle(0, VehicleType::VEH_TRAIN);
    let second = vehicle(1, VehicleType::VEH_TRAIN);
    share(&[first, second]);
    take();
    remove_from_shared(second, s);
    assert_eq!(
        take(),
        [Effect::CloseWindowById(
            WindowClass::WC_TRAINS_LIST,
            shared_window(0),
            true,
            0
        )]
    );
    assert_eq!(
        INVALIDATED.with_borrow_mut(std::mem::take),
        [(
            0,
            VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying()
        )]
    );
    // SAFETY: The fixture's owners.
    unsafe {
        assert!((*orders(second)).next_shared.is_null());
        assert!((*orders(second)).previous_shared.is_null());
        assert!((*orders(first)).next_shared.is_null());
        assert_eq!((*LIST.get()).num_vehicles, 1);
    }

    drop(fixture);
    let fixture = leaves();
    let s = fixture.leaves;
    let first = vehicle(2, VehicleType::VEH_TRAIN);
    let second = vehicle(3, VehicleType::VEH_TRAIN);
    let third = vehicle(4, VehicleType::VEH_TRAIN);
    share(&[first, second, third]);
    take();
    remove_from_shared(first, s);
    let data = (3u32 | (1 << 31)) as i32;
    assert_eq!(
        take(),
        [Effect::InvalidateWindowData(
            WindowClass::WC_TRAINS_LIST,
            shared_window(2),
            data,
            false
        )]
    );
    assert!(INVALIDATED.with_borrow(Vec::is_empty));
    // SAFETY: The fixture's owners.
    unsafe {
        assert_eq!((*LIST.get()).first_shared, second.shell());
        assert!((*orders(second)).previous_shared.is_null());
        assert_eq!((*LIST.get()).num_vehicles, 2);
    }
}

/// `VehicleListIdentifier::ToWindowNumber`: `c << 28 | type << 23 | vtype << 26 | index`,
/// with `OWNER_NONE` packed as `0xF`.
#[test]
#[allow(
    clippy::cast_possible_wrap,
    reason = "the original's `int` window number"
)]
fn to_window_number_packs_the_original_fields() {
    let number = |list_type, vtype, company, index| {
        VehicleListIdentifier {
            r#type: list_type,
            vtype,
            company,
            index,
        }
        .to_window_number()
        .base()
    };
    let expected =
        |c: u32, t: u32, vt: u32, index: u32| (c << 28 | t << 23 | vt << 26 | index) as i32;
    assert_eq!(
        number(
            VehicleListType::VL_SHARED_ORDERS,
            VehicleType::VEH_ROAD,
            CompanyID::from_base(3),
            77
        ),
        expected(3, 1, 1, 77)
    );
    assert_eq!(
        number(
            VehicleListType::VL_STATION_LIST,
            VehicleType::VEH_TRAIN,
            crate::company_type::Owner::OWNER_NONE,
            5
        ),
        expected(
            0xF,
            u32::from(VehicleListType::VL_STATION_LIST.to_underlying()),
            0,
            5
        )
    );
    let last = VehicleListType::from_underlying(VehicleListType::VLT_END.to_underlying() - 1);
    assert_eq!(
        number(
            last,
            VehicleType::VEH_AIRCRAFT,
            CompanyID::from_base(14),
            (1 << 20) - 1
        ),
        expected(14, u32::from(last.to_underlying()), 3, (1 << 20) - 1)
    );
}

/// `ToWindowNumber`'s `assert(this->index < (1 << 20))`.
#[test]
fn to_window_number_asserts_an_index_past_twenty_bits() {
    if crate::services_assert::isolate_test_exit(
        "orders::tests::to_window_number_asserts_an_index_past_twenty_bits",
    ) {
        return;
    }
    let _ = VehicleListIdentifier {
        r#type: VehicleListType::VL_SHARED_ORDERS,
        vtype: VehicleType::VEH_TRAIN,
        company: CompanyID::from_base(0),
        index: 1 << 20,
    }
    .to_window_number();
}

/// `CheckOrders` news for the first shared vehicle of company 0 on a twentieth day: a dummy
/// order, a duplicate first and last order, or a single order; none for a vehicle that is not
/// the first shared one.
#[test]
fn check_orders_posts_the_original_advice() {
    use crate::news_func::testing::{Effect, Param, encoded, take};
    use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle, NewsType};
    let news = |message: StringID, index: u32| Effect::News {
        headline: encoded(message.base(), &[Param::N(u64::from(index))]),
        r#type: NewsType::Advice,
        style: NewsStyle::Small,
        flags: NewsFlags::new(&[NewsFlag::InColour, NewsFlag::VehicleParam0]),
        ref1: NewsReference::Vehicle(VehicleID::from_base(index)),
        ref2: NewsReference::None,
        data: None,
        advice_type: AdviceType::Order,
    };
    let waypoint = |id| order_with(|o| o.make_go_to_waypoint(StationID::from_base(id)));
    for (index, orders, message) in [
        (
            0,
            vec![waypoint(1), order_with(super::OrderRef::make_dummy)],
            STR_NEWS_VEHICLE_HAS_VOID_ORDER,
        ),
        (
            1,
            vec![waypoint(1), waypoint(2), waypoint(1)],
            STR_NEWS_VEHICLE_HAS_DUPLICATE_ENTRY,
        ),
        (2, vec![waypoint(1)], STR_NEWS_VEHICLE_HAS_TOO_FEW_ORDERS),
    ] {
        let fixture = leaves();
        let s = fixture.leaves;
        let first = vehicle(index, VehicleType::VEH_TRAIN);
        let second = vehicle(index + 1, VehicleType::VEH_TRAIN);
        share(&[first, second]);
        for order in orders {
            push(order);
        }
        take();
        check_orders(second, s);
        assert_eq!(take(), []);
        check_orders(first, s);
        assert_eq!(take(), [news(message, u32::try_from(index).unwrap())]);
    }
}

/// `std::vector<Order>`: 300 appended orders move to a new allocation exactly where the
/// target's standard library grows, an insertion copies a source that is one of the vector's
/// own orders, an erase and a rotation leave the values of a `Vec` model, and a cleared vector
/// keeps its allocation and shows default orders when it is resized again.
#[test]
#[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
fn order_vector_grows_and_edits_as_the_standard_vector() {
    // libstdc++ and libc++ double the capacity; the MSVC library adds half of it.
    #[cfg(target_env = "msvc")]
    let growth = [1, 2, 3, 4, 6, 9, 13, 19, 28, 42, 63, 94, 141, 211, 316];
    #[cfg(not(target_env = "msvc"))]
    let growth = [1, 2, 4, 8, 16, 32, 64, 128, 256, 512];
    let low_byte = |value: u16| value.to_le_bytes()[0];
    // Every member differs from order to order.
    let order = |id: u16| Order {
        r#type: low_byte(id),
        flags: low_byte(id >> 1),
        dest: id,
        refit_cargo: low_byte(id >> 2),
        wait_time: id + 1,
        travel_time: id + 2,
        max_speed: id + 3,
    };
    let fields = |o: &Order| {
        (
            (o.r#type, o.flags, o.dest, o.refit_cargo),
            (o.wait_time, o.travel_time, o.max_speed),
        )
    };
    let assert_holds = |orders: &super::Vector, model: &[Order]| {
        assert_eq!(orders.length, model.len());
        for (index, expected) in model.iter().enumerate() {
            // SAFETY: An index below the length names a live stored order.
            let stored = unsafe { &*orders.data().add(index) };
            assert_eq!(fields(stored), fields(expected), "order {index}");
        }
    };

    let mut orders = super::Vector::new();
    let mut model = Vec::new();
    for id in 0..300 {
        let before = orders.data();
        // SAFETY: The test's own vector and order.
        unsafe { openttd_rust_order_vector_insert(&raw mut orders, orders.length, &order(id)) };
        model.push(order(id));
        // The append that needs a new capacity, and no other, moves the orders.
        let grows = model.len() == 1 || growth.contains(&(model.len() - 1));
        assert_eq!(orders.data() != before, grows, "append {id}");
        let capacity = growth.iter().copied().find(|&c| c >= model.len());
        assert_eq!(Some(orders.capacity), capacity, "append {id}");
    }
    assert_holds(&orders, &model);

    // Fill the capacity, so that the aliased insertion also reallocates.
    // SAFETY: As above; the source is a live order of the vector, which the export copies.
    unsafe {
        while orders.length < orders.capacity {
            openttd_rust_order_vector_insert(&raw mut orders, orders.length, &order(999));
            model.push(order(999));
        }
        let before = orders.data();
        let source = orders.data().add(7).cast_const();
        openttd_rust_order_vector_insert(&raw mut orders, 2, source);
        model.insert(2, order(7));
        assert_ne!(orders.data(), before);
        assert_holds(&orders, &model);
        orders.erase(1);
        model.remove(1);
        orders.rotate(2, 9);
        model[2..=9].rotate_left(1);
        assert_holds(&orders, &model);

        let allocation = orders.data();
        orders.resize(0);
        orders.resize(2);
        assert_eq!(orders.data(), allocation);
        for index in 0..2 {
            assert!(view(&*allocation.add(index)).equals(view(&Order::default())));
        }
    }
}

/// `OrderBackup`'s name: a backup takes the vehicle's; a restore clears it when another
/// vehicle has the same name by then, and assigns it to the vehicle before the other consist
/// properties, whose service interval the assignment therefore still sees unchanged.
#[test]
#[expect(unsafe_code, reason = "reads and writes the fixture's live records")]
fn a_backup_carries_the_name_unless_another_vehicle_took_it() {
    for (taken, expected) in [(false, &b"Flying Scotsman"[..]), (true, &b""[..])] {
        let backups = TestBackups::new();
        let fixture = leaves();
        let s = fixture.leaves;
        let v = vehicle(0, VehicleType::VEH_TRAIN);
        let rebuilt = vehicle(1, VehicleType::VEH_TRAIN);
        let tile = crate::tile_type::TileIndex::from_base(77);
        v.set_tile(tile);
        rebuilt.set_tile(tile);
        // The group is gone by the restore, whose group command then refuses it.
        v.set_group_id(GroupID::from_base(7));
        NAMES.with_borrow_mut(|names| names[0] = b"Flying Scotsman".to_vec());
        // SAFETY: The fixture's live consists.
        unsafe {
            (*consist(v)).service_interval = 150;
            (*consist(rebuilt)).service_interval = 50;
        }

        super::order_backup_backup(v, 9, s);
        assert_eq!(backups.at(0).name, b"Flying Scotsman");
        assert_eq!(backups.at(0).tile, tile);

        // The sold vehicle's name is free again, or the third vehicle has it.
        NAMES.with_borrow_mut(|names| names[0].clear());
        vehicle(2, VehicleType::VEH_TRAIN);
        if taken {
            NAMES.with_borrow_mut(|names| names[2] = b"Flying Scotsman".to_vec());
        }
        // The group command runs nested, as from the rebuild's command.
        crate::command::openttd_rust_command_enter();
        super::order_backup_restore(rebuilt, 9, s);
        crate::command::openttd_rust_command_leave();

        assert_eq!(NAMES.with_borrow(|names| names[1].clone()), expected);
        assert_eq!(RENAMED.get(), Some((1, 50)));
        // SAFETY: As above.
        assert_eq!(unsafe { (*consist(rebuilt)).service_interval }, 150);
        assert_eq!(backups.live(), []);
    }
}

/// `PoolItem::operator delete`'s assertion: a loaded backup's `index` is 0, so deleting one
/// that sits in slot 1 stops at the native assertion.
#[test]
fn deleting_a_loaded_backup_past_slot_0_asserts() {
    if crate::services_assert::isolate_test_exit(
        "orders::tests::deleting_a_loaded_backup_past_slot_0_asserts",
    ) {
        return;
    }
    let ob = super::allocate_order_backup_at(OrderBackupID::from_base(1)).unwrap();
    ob.delete();
}

/// A build without assertions frees a loaded backup's own slot, not the slot 0 its `index`
/// names, and the pool is one for the process: the backups one thread loaded are seen and
/// deleted by the next serialized thread.
#[test]
fn a_loaded_backup_frees_its_own_slot_from_another_thread() {
    extern "C" fn unused_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        std::process::abort();
    }
    if crate::services_assert::isolate_test_check(
        "orders::tests::a_loaded_backup_frees_its_own_slot_from_another_thread",
        unused_check,
    ) {
        return;
    }
    // Before the pool's first use, which copies the policy.
    crate::services_assert::bind_test_table(crate::test_tables::SHARED.not_reached, false);
    let users = || -> Vec<(usize, u32)> {
        super::iterate_order_backups()
            .map(|ob| (ob.slot, ob.user()))
            .collect()
    };
    for (slot, user) in [(0, 7), (1, 8)] {
        super::allocate_order_backup_at(OrderBackupID::from_base(slot))
            .unwrap()
            .set_user(user);
    }

    // Spawn and join serialize the pool as the game-state mutex does.
    std::thread::spawn(move || {
        assert_eq!(users(), [(0, 7), (1, 8)]);
        let second = super::iterate_order_backups().nth(1).unwrap();
        assert_eq!(second.index(), OrderBackupID::Begin);
        second.delete();
    })
    .join()
    .unwrap();

    assert_eq!(users(), [(0, 7)]);
    let reused = super::allocate_order_backup_at(OrderBackupID::from_base(1)).unwrap();
    assert_eq!(reused.user(), 0);
    reused.delete();
    assert_eq!(users(), [(0, 7)]);
}
