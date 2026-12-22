/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The group commands' window calls and guards, the native fatal paths of
//! `AddVehicleToGroup` and `SetTrainGroupID`, and `VehicleListIdentifier`'s `To*ID`
//! accessors. Expectations are `group_cmd.cpp`'s and `vehiclelist.h`'s.
//!
//! The fixture is the production group pool, company 0's record, a recording `CommandCost` and
//! window table, and the company and command tables the bodies reach through the shared table.

use super::*;
use crate::company::FinanceServices;
use crate::company_base::FreeUnitIDGenerator;
use crate::company_type::Owner;
use crate::group::fixture::TestGroups;
use crate::test_tables::{
    COMMANDS, COMPANY, COMPANY_IDENTITY, FINANCE, FLEET_GROUPS, ORDERS, SHARED, STATION_COMMANDS,
    VEHICLE,
};
use crate::window_func::testing::{Effect, take};
use std::cell::{Cell, RefCell};
use std::ptr;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The recorded calls, in order.
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// `_current_company`.
    pub(super) static CURRENT: Cell<u8> = const { Cell::new(0) };
    /// The company pool, which holds company 0 only, and its identity table.
    static COMPANIES: &'static crate::company_identity::Services = {
        let companies = crate::test_kit::TestCompanies::new().leak();
        companies.add(CompanyID::from_base(0), |_| {});
        companies.identity(&crate::company_identity::Services {
            groups: &FLEET_GROUPS,
            ..COMPANY_IDENTITY
        })
    };
    /// The vehicle pool's descriptor, which the scheduler table names.
    static VEHICLE_POOL: Cell<*mut crate::pool::PoolDescriptor> = const { Cell::new(ptr::null_mut()) };
    /// Read-only view of the live vehicle pool descriptor.
    static VEHICLE_POOL_VIEW: Cell<*const crate::pool::PoolDescriptor> = const { Cell::new(ptr::null()) };
    /// The live `orders` table whose `scheduler.pool` points at the current `World`'s pool.
    static ORDERS_TABLE: Cell<*const crate::orders::Leaves> = const { Cell::new(ptr::null()) };
    /// Owned vehicle pool fixture for the current `World`.
    static VEHICLE_TEST_POOL: RefCell<
        Option<
            crate::test_kit::TestPool<
                crate::vehicle_type::VehicleID,
                crate::vehicle_base::VehicleRecord,
                std::ffi::c_void,
            >,
        >,
    > = const { RefCell::new(None) };
    /// The group the last guard row's `CmdCreateGroup` or `CmdAddVehicleGroup` returned.
    static ADDED: Cell<GroupID> = const { Cell::new(GroupID::Invalid) };
}

pub(super) fn call(entry: impl Into<String>) {
    CALLS.with_borrow_mut(|c| c.push(entry.into()));
}
pub(super) fn calls() -> Vec<String> {
    CALLS.with_borrow_mut(std::mem::take)
}

/// The descriptor slot of an empty renewal pool.
fn no_renewals() -> *const *const crate::pool::PoolDescriptor {
    crate::test_kit::leak(crate::test_kit::TestPool::<
        EngineRenewID,
        Renew,
        OpenTTDEngineRenew,
    >::new(usize::from(EngineRenewID::End.base())))
    .descriptor_slot()
}

// The company tables.
/// The identity table over the fixture's company pool.
pub(super) fn identity() -> &'static crate::company_identity::Services {
    COMPANIES.with(|c| *c)
}
/// Company 0's record.
fn company() -> crate::company::CompanyRef {
    crate::company::CompanyRef::get(identity(), CompanyID::from_base(0))
}
/// The company's renewal list head.
#[expect(
    unsafe_code,
    reason = "one pointer-sized load of the company's live record"
)]
pub(super) fn renewals() -> EngineRenewList {
    // SAFETY: Company 0's leaked record.
    unsafe { company().renewal_head().read() }
}
/// Set the company's renewal list head.
#[expect(
    unsafe_code,
    reason = "one pointer-sized store into the company's live record"
)]
pub(super) fn set_renewals(head: EngineRenewList) {
    // SAFETY: Company 0's leaked record.
    unsafe { company().renewal_head().write(head) };
}
extern "C" fn company_table() -> *const crate::company::Services {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static crate::company::Services = crate::test_kit::leak(crate::company::Services {
            identity: identity(),
            ..COMPANY
        });
    }
    TABLE.with(|t| *t)
}

pub(super) static COSTS: crate::services::CommandCostServices = crate::test_kit::FAKE_COMMAND_COSTS;

// The shared and command tables.
extern "C" fn current_company() -> u8 {
    CURRENT.get()
}
/// The finance table over an empty company pool: no company's finances are read.
pub(super) fn finances() -> &'static FinanceServices {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static FinanceServices = crate::test_kit::leak(FinanceServices {
            pool: crate::test_kit::no_company_pool(),
            ..FINANCE
        });
    }
    TABLE.with(|t| *t)
}
extern "C" fn utf8_length(_: *const u8, size: usize) -> usize {
    size
}
extern "C" fn company_identity() -> *const crate::company_identity::Services {
    identity()
}
extern "C" fn screen_dirty() {
    call("screen");
}
extern "C" fn no_vehicle(_: u32) -> Option<VehicleRef> {
    None
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static crate::station_cmd::CommandServicesTable = {
            let command = crate::test_kit::leak(crate::services::CommandServices {
                shared: &SHARED_TABLE,
                finance: finances(),
                company: company_table,
                cost: &COSTS,
                ..COMMANDS
            });
            crate::test_kit::leak(crate::station_cmd::CommandServicesTable {
                cost: &raw const COSTS,
                command,
                ..STATION_COMMANDS
            })
        };
    }
    TABLE.with(|t| ptr::from_ref(*t))
}
pub(super) const SHARED_TABLE: crate::services::Services = crate::services::Services {
    company_identity,
    current_company,
    utf8_length,
    screen_dirty,
    station_commands,
    vehicle_next: no_vehicle,
    ..SHARED
};

fn vehicles() -> &'static VehicleServices {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static VehicleServices = Box::leak(Box::new(VehicleServices {
            newgrf,
            orders: orders_table,
            ..VEHICLE
        }));
    }
    extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
        &crate::newgrf_vehicle::TEST_TABLE
    }
    extern "C" fn orders_table() -> *const crate::orders::Leaves {
        ORDERS_TABLE.get()
    }
    TABLE.with(|t| *t)
}

/// The vehicle selection table, for `GenerateVehicleSortList`, over the fixture's vehicles.
extern "C" fn selection() -> *const crate::vehicle_transactions::SelectionServices {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static crate::vehicle_transactions::SelectionServices =
            Box::leak(Box::new(crate::vehicle_transactions::SelectionServices {
                vehicles: vehicles(),
                shared: &SHARED_TABLE,
                ..crate::test_tables::VEHICLE_SELECTION
            }));
    }
    TABLE.with(|t| ptr::from_ref(*t))
}

/// `new (VehicleID(index)) Vehicle(kind)` in the fixture's vehicle pool, owned by `owner`, a
/// primary front engine or not.
#[allow(unsafe_code, reason = "the fixture's owners, built and read in place")]
fn add_vehicle(index: usize, kind: VehicleType, owner: CompanyID, primary: bool) {
    let subtype = if primary {
        1 << crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_FRONT.to_underlying()
    } else {
        0
    };
    let record = vehicle(kind, subtype).0.as_ptr();
    // SAFETY: The fresh record has no other access in progress.
    unsafe {
        (*record).owner = owner;
    }
    VEHICLE_TEST_POOL.with_borrow_mut(|pool| {
        pool.as_mut().expect("fixture vehicle pool").insert(
            index,
            ptr::without_provenance_mut(index + 1),
            record,
        );
    });
}

/// The group table over the fixture pool.
pub(super) fn table() -> &'static GroupServices {
    Box::leak(Box::new(GroupServices {
        selection,
        shared: &SHARED_TABLE,
        vehicles: vehicles(),
        renew_pool: no_renewals(),
        ..FLEET_GROUPS
    }))
}

/// Add a group of `owner` and `vt` under `parent` to the pool; its index.
fn add_group(groups: &TestGroups, owner: Owner, vt: VehicleType, parent: GroupID) -> GroupID {
    let index = groups
        .add(|g| {
            g.owner = owner;
            g.vehicle_type = vt;
            g.parent = parent;
        })
        .index();
    if parent != GroupID::Invalid {
        GroupRef::get(parent).insert_child(index);
    }
    index
}

/// Reset company 0's statistics and numbers.
#[expect(unsafe_code, reason = "the fixture's record, with no other access")]
fn reset_company() {
    // SAFETY: Company 0's leaked record, borrowed for the stores only.
    let c = unsafe { &mut *company().record() };
    c.group_all = std::array::from_fn(|_| GroupStatistics::default());
    c.group_default = std::array::from_fn(|_| GroupStatistics::default());
    c.freegroups = FreeUnitIDGenerator::default();
}

struct ClearVehiclePool;
impl Drop for ClearVehiclePool {
    fn drop(&mut self) {
        VEHICLE_TEST_POOL.with_borrow_mut(Option::take);
    }
}

/// Address-stable heap allocation that preserves raw-pointer provenance across moves.
struct RawBox<T>(std::ptr::NonNull<T>);
impl<T> RawBox<T> {
    fn new(value: T) -> Self {
        Self(Box::into_non_null(Box::new(value)))
    }
    fn as_ptr(&self) -> *const T {
        self.0.as_ptr().cast_const()
    }
}
impl<T> Drop for RawBox<T> {
    #[expect(
        unsafe_code,
        reason = "reclaims the fixture table allocated via Box::into_non_null after TLS unpublication"
    )]
    fn drop(&mut self) {
        // SAFETY: `self.0` was created by `Box::into_non_null` and is dropped once after all TLS
        // references to it are cleared.
        unsafe { drop(Box::from_raw(self.0.as_ptr())) };
    }
}

/// Capacity for the fixture's vehicle pool.
const VEHICLE_POOL_MAX: usize = 16;

/// The fixture world: a fresh pool with, for company 0, the road group 0 and its child 1;
/// the road group 2 of company 1; and the train group 3 of company 0.
pub(super) struct World {
    // Declared before `_orders_owner`, `_scheduler_owner`, and `_pool` so every TLS cell
    // clears before the tables or `TestPool` drop.
    _orders: crate::test_kit::ScopedTls<*const crate::orders::Leaves>,
    _vehicle_pool_view: crate::test_kit::ScopedTls<*const crate::pool::PoolDescriptor>,
    _vehicle_pool: crate::test_kit::ScopedTls<*mut crate::pool::PoolDescriptor>,
    _orders_owner: RawBox<crate::orders::Leaves>,
    _scheduler_owner: RawBox<crate::vehicle::scheduler::SchedulerServices>,
    _pool: ClearVehiclePool,
    /// The production group pool, whose lock the test holds, or whose process it is alone in.
    groups: TestGroups,
}
impl World {
    pub(super) fn new() -> Self {
        let groups = TestGroups::new();
        reset_company();
        CURRENT.set(0);
        set_renewals(ptr::null_mut());
        let pool = crate::test_kit::TestPool::<
            crate::vehicle_type::VehicleID,
            crate::vehicle_base::VehicleRecord,
            std::ffi::c_void,
        >::new(VEHICLE_POOL_MAX);
        let pool_mut = pool.descriptor_mut();
        let pool_view = pool.descriptor();
        let pool_slot = pool.descriptor_slot();
        VEHICLE_TEST_POOL.with_borrow_mut(|slot| *slot = Some(pool));
        let clear_pool = ClearVehiclePool;
        let vehicle_pool = crate::test_kit::ScopedTls::set(&VEHICLE_POOL, pool_mut);
        let vehicle_pool_view = crate::test_kit::ScopedTls::set(&VEHICLE_POOL_VIEW, pool_view);
        let scheduler_owner = RawBox::new(crate::vehicle::scheduler::SchedulerServices {
            pool: pool_slot,
            ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
        });
        let orders_owner = RawBox::new(crate::orders::Leaves {
            scheduler: scheduler_owner.as_ptr(),
            ..ORDERS
        });
        let orders = crate::test_kit::ScopedTls::set(&ORDERS_TABLE, orders_owner.as_ptr());
        add_group(
            &groups,
            CompanyID::from_base(0),
            VehicleType::VEH_ROAD,
            GroupID::Invalid,
        );
        add_group(
            &groups,
            CompanyID::from_base(0),
            VehicleType::VEH_ROAD,
            GroupID::from_base(0),
        );
        add_group(
            &groups,
            CompanyID::from_base(1),
            VehicleType::VEH_ROAD,
            GroupID::Invalid,
        );
        add_group(
            &groups,
            CompanyID::from_base(0),
            VehicleType::VEH_TRAIN,
            GroupID::Invalid,
        );
        take();
        calls();
        World {
            _orders: orders,
            _vehicle_pool_view: vehicle_pool_view,
            _vehicle_pool: vehicle_pool,
            _orders_owner: orders_owner,
            _scheduler_owner: scheduler_owner,
            _pool: clear_pool,
            groups,
        }
    }

    /// Fill the group pool to its maximum with company 1's groups.
    fn fill(&self) {
        while GroupRef::can_allocate_item() {
            add_group(
                &self.groups,
                CompanyID::from_base(1),
                VehicleType::VEH_ROAD,
                GroupID::Invalid,
            );
        }
    }
}
impl Drop for World {
    fn drop(&mut self) {
        take();
        calls();
    }
}

/// Every group's members, name, children and statistics, the company's `group_all` and
/// `group_default` statistics, its group numbers and its renewal list head.
#[expect(unsafe_code, reason = "the fixture's records, read in place")]
fn snapshot() -> Vec<String> {
    // SAFETY: Company 0's leaked record, borrowed for the copy only.
    let c = unsafe { &*company().record() };
    let mut out = vec![
        format!("all {:?}", c.group_all),
        format!("default {:?}", c.group_default),
        format!("numbers {:?}", c.freegroups),
        format!("renewals {:?}", renewals()),
    ];
    out.extend(GroupRef::iterate().map(|g| {
        // SAFETY: A live group, borrowed for the copy only.
        format!("{:?}", unsafe { &*g.0 })
    }));
    out
}

/// Run `command` on a fresh recording cost; its error message, or `None` for success.
pub(super) fn run(command: impl FnOnce(Cost<'_>)) -> Option<u32> {
    let cost = crate::test_kit::FakeCost::new();
    command(cost.cost());
    let state = cost.state();
    (!state.succeeded()).then_some(state.error.base())
}

pub(super) fn execute() -> DoCommandFlags {
    DoCommandFlags::from_element(DoCommandFlag::Execute)
}

/// `VehicleListIdentifier(VL_GROUP_LIST, ROAD, 0).ToWindowNumber()`: `type << 23 | vtype
/// << 26` for company 0.
pub(super) const ROAD_GROUP_LIST: WindowNumber = WindowNumber::from_base((4 << 23) | (1 << 26));

/// Evidence 1: `CmdCreateGroup`, `CmdAlterGroup` in both modes, `CmdSetGroupFlag` and
/// `CmdDeleteGroup` with `DoCommandFlag::Execute` make the original's window calls, each with
/// its class, number and data; without `Execute` each makes none.
/// Records whether group 0 is live at each window close.
fn record_close(effect: &Effect) {
    if let Effect::CloseWindowById(..) = effect {
        call(format!(
            "close {}",
            GroupRef::is_valid_id(GroupID::from_base(0))
        ));
    }
}
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "the five commands' calls, with and without Execute"
)]
fn group_command_windows() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let w = table();
    let list = WindowClass::WC_ROADVEH_LIST;
    let road = WindowNumber::from_base(i32::from(VehicleType::VEH_ROAD.to_underlying()));
    let alter = [
        Effect::InvalidateWindowData(WindowClass::WC_REPLACE_VEHICLE, road, 1, false),
        Effect::InvalidateWindowData(list, ROAD_GROUP_LIST, 0, false),
        Effect::InvalidateWindowData(
            WindowClass::WC_COMPANY_COLOUR,
            WindowNumber::from_base(0),
            1,
            false,
        ),
        Effect::InvalidateWindowClassesData(WindowClass::WC_VEHICLE_VIEW, 0, false),
        Effect::InvalidateWindowClassesData(WindowClass::WC_VEHICLE_DETAILS, 0, false),
    ];
    for flags in [DoCommandFlags::from_base(0), execute()] {
        let executed = flags.test(DoCommandFlag::Execute);
        let expect = |effects: &[Effect]| {
            if executed {
                effects.to_vec()
            } else {
                Vec::new()
            }
        };
        let _world = World::new();

        let mut id = GroupID::Invalid;
        let create = CmdCreateGroup {
            vt: VehicleType::VEH_ROAD,
            parent_group: GroupID::Invalid,
        };
        assert_eq!(
            run(|cost| id = cmd_create_group(w, cost, flags, create)),
            None
        );
        assert_eq!(
            id,
            if executed {
                GroupID::from_base(4)
            } else {
                GroupID::Invalid
            }
        );
        assert_eq!(
            take(),
            expect(&[
                Effect::InvalidateWindowData(list, ROAD_GROUP_LIST, 0, false),
                Effect::InvalidateWindowData(
                    WindowClass::WC_COMPANY_COLOUR,
                    WindowNumber::from_base(0),
                    1,
                    false
                ),
            ])
        );

        let rename = CmdAlterGroup {
            mode: AlterGroupMode::Rename,
            group_id: GroupID::from_base(0),
            parent_id: GroupID::Invalid,
            text: b"Express",
        };
        assert_eq!(run(|cost| cmd_alter_group(w, cost, flags, rename)), None);
        assert_eq!(take(), expect(&alter));

        let set_parent = CmdAlterGroup {
            mode: AlterGroupMode::SetParent,
            group_id: GroupID::from_base(1),
            parent_id: GroupID::Invalid,
            text: b"",
        };
        assert_eq!(
            run(|cost| cmd_alter_group(w, cost, flags, set_parent)),
            None
        );
        assert_eq!(take(), expect(&alter));

        let flag = CmdSetGroupFlag {
            group_id: GroupID::from_base(0),
            flag: GroupFlag::ReplaceProtection,
            value: true,
            recursive: false,
        };
        assert_eq!(run(|cost| cmd_set_group_flag(w, cost, flags, flag)), None);
        assert_eq!(
            take(),
            expect(&[
                Effect::SetWindowDirty(list, ROAD_GROUP_LIST),
                Effect::InvalidateWindowData(WindowClass::WC_REPLACE_VEHICLE, road, 0, false),
            ])
        );

        let delete = CmdDeleteGroup {
            group_id: GroupID::from_base(0),
        };
        // The window closes before the group's deletion.
        calls();
        crate::window_func::testing::observe(Some(record_close));
        assert_eq!(run(|cost| cmd_delete_group(w, cost, flags, delete)), None);
        crate::window_func::testing::observe(None);
        assert_eq!(calls(), if executed { vec!["close true"] } else { vec![] });
        assert_eq!(
            take(),
            expect(&[
                // The nested `CmdRemoveAllVehiclesGroup`'s execution.
                Effect::InvalidateWindowData(list, ROAD_GROUP_LIST, 0, false),
                Effect::CloseWindowById(WindowClass::WC_REPLACE_VEHICLE, road, true, 0),
                Effect::InvalidateWindowData(list, ROAD_GROUP_LIST, 0, false),
                Effect::InvalidateWindowData(
                    WindowClass::WC_COMPANY_COLOUR,
                    WindowNumber::from_base(0),
                    1,
                    false
                ),
            ])
        );
        assert_eq!(GroupRef::is_valid_id(GroupID::from_base(0)), !executed);
    }
}

/// A guard row: its name, its command, whether the pool is full and the result.
type Row = (&'static str, Command, bool, Option<u32>);

/// One guard row's command, run without `DoCommandFlag::Execute`.
#[derive(Clone, Copy)]
enum Command {
    Create(VehicleType, GroupID),
    Delete(GroupID),
    Alter(AlterGroupMode, GroupID, GroupID, &'static [u8]),
    Add(GroupID, VehicleID, VehicleListIdentifier),
    Shared(GroupID, VehicleType),
    Remove(GroupID),
    Livery(GroupID, Colours),
    Flag(GroupID, GroupFlag),
}
fn dispatch(w: &GroupServices, cost: Cost<'_>, command: Command) {
    let none = DoCommandFlags::from_base(0);
    match command {
        Command::Create(vt, parent_group) => {
            ADDED.set(cmd_create_group(
                w,
                cost,
                none,
                CmdCreateGroup { vt, parent_group },
            ));
        }
        Command::Delete(group_id) => cmd_delete_group(w, cost, none, CmdDeleteGroup { group_id }),
        Command::Alter(mode, group_id, parent_id, text) => cmd_alter_group(
            w,
            cost,
            none,
            CmdAlterGroup {
                mode,
                group_id,
                parent_id,
                text,
            },
        ),
        Command::Add(group_id, veh_id, vli) => {
            ADDED.set(cmd_add_vehicle_group(
                w,
                cost,
                none,
                CmdAddVehicleGroup {
                    group_id,
                    veh_id,
                    add_shared: false,
                    vli,
                },
            ));
        }
        Command::Shared(id_g, r#type) => {
            cmd_add_shared_vehicle_group(w, cost, none, CmdAddSharedVehicleGroup { id_g, r#type });
        }
        Command::Remove(group_id) => {
            cmd_remove_all_vehicles_group(w, cost, none, CmdRemoveAllVehiclesGroup { group_id });
        }
        Command::Livery(group_id, colour) => cmd_set_group_livery(
            w,
            cost,
            none,
            CmdSetGroupLivery {
                group_id,
                primary: true,
                colour,
            },
        ),
        Command::Flag(group_id, flag) => cmd_set_group_flag(
            w,
            cost,
            none,
            CmdSetGroupFlag {
                group_id,
                flag,
                value: true,
                recursive: true,
            },
        ),
    }
}

/// Evidence 2: each guard of the eight commands gives its own result, read from the recorded
/// cost, and changes no group or statistics field.
#[test]
#[allow(clippy::too_many_lines, reason = "one table row for each guard")]
fn group_command_guards() {
    const ERROR: Option<u32> = Some(crate::strings_type::StringID::INVALID_STRING_ID.base());
    const RECURSION: Option<u32> = Some(STR_ERROR_GROUP_CAN_T_SET_PARENT_RECURSION.base());
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let w = table();
    let invalid = GroupID::from_base(9);
    let none = GroupID::Invalid;
    let road = VehicleType::VEH_ROAD;
    let effect = VehicleType::VEH_EFFECT;
    let (rename, set_parent) = (AlterGroupMode::Rename, AlterGroupMode::SetParent);
    let name31: &'static [u8] = &[b'a'; 31];
    let name32: &'static [u8] = &[b'a'; 32];
    // `VehicleListIdentifier{}`, the shared orders of the absent vehicle 9 and of vehicle 0,
    // and company 0's ships.
    let no_list = VehicleListIdentifier::default();
    let shared_list = VehicleListIdentifier {
        r#type: VehicleListType::VL_SHARED_ORDERS,
        vtype: road,
        company: CompanyID::from_base(0),
        index: 9,
    };
    let own_list = VehicleListIdentifier {
        r#type: VehicleListType::VL_SHARED_ORDERS,
        vtype: road,
        company: CompanyID::from_base(0),
        index: 0,
    };
    let ship_list = VehicleListIdentifier {
        r#type: VehicleListType::VL_STANDARD,
        vtype: VehicleType::VEH_SHIP,
        company: CompanyID::from_base(0),
        index: 0,
    };
    let rows: &[Row] = &[
        // `CmdCreateGroup`.
        (
            "create unbuildable",
            Command::Create(effect, GroupID::from_base(0)),
            false,
            ERROR,
        ),
        (
            "create full pool",
            Command::Create(road, GroupID::from_base(0)),
            true,
            ERROR,
        ),
        (
            "create other company's parent",
            Command::Create(road, GroupID::from_base(2)),
            false,
            ERROR,
        ),
        (
            "create other type's parent",
            Command::Create(road, GroupID::from_base(3)),
            false,
            ERROR,
        ),
        (
            "create",
            Command::Create(road, GroupID::from_base(0)),
            false,
            None,
        ),
        // `CmdDeleteGroup`.
        ("delete invalid", Command::Delete(invalid), false, ERROR),
        (
            "delete other company's",
            Command::Delete(GroupID::from_base(2)),
            false,
            ERROR,
        ),
        // `CmdAlterGroup`.
        (
            "alter invalid",
            Command::Alter(rename, invalid, none, b"x"),
            false,
            ERROR,
        ),
        (
            "alter other company's",
            Command::Alter(rename, GroupID::from_base(2), none, b"x"),
            false,
            ERROR,
        ),
        (
            "rename 32 characters",
            Command::Alter(rename, GroupID::from_base(0), none, name32),
            false,
            ERROR,
        ),
        (
            "rename 31 characters",
            Command::Alter(rename, GroupID::from_base(0), none, name31),
            false,
            None,
        ),
        (
            "rename empty",
            Command::Alter(rename, GroupID::from_base(0), none, b""),
            false,
            None,
        ),
        (
            "parent of other company",
            Command::Alter(
                set_parent,
                GroupID::from_base(0),
                GroupID::from_base(2),
                b"",
            ),
            false,
            ERROR,
        ),
        (
            "parent of other type",
            Command::Alter(
                set_parent,
                GroupID::from_base(0),
                GroupID::from_base(3),
                b"",
            ),
            false,
            ERROR,
        ),
        (
            "parent is the group",
            Command::Alter(
                set_parent,
                GroupID::from_base(0),
                GroupID::from_base(0),
                b"",
            ),
            false,
            RECURSION,
        ),
        (
            "parent is a descendant",
            Command::Alter(
                set_parent,
                GroupID::from_base(0),
                GroupID::from_base(1),
                b"",
            ),
            false,
            RECURSION,
        ),
        (
            "parent unchanged",
            Command::Alter(
                set_parent,
                GroupID::from_base(1),
                GroupID::from_base(0),
                b"",
            ),
            false,
            None,
        ),
        (
            "mode past SetParent",
            Command::Alter(
                AlterGroupMode::from_underlying(2),
                GroupID::from_base(0),
                none,
                b"",
            ),
            false,
            ERROR,
        ),
        // `CmdAddVehicleGroup`.
        (
            "add to invalid group",
            Command::Add(invalid, VehicleID::from_base(0), no_list),
            false,
            ERROR,
        ),
        // Vehicle 9 is not in the pool.
        (
            "add invalid vehicle",
            Command::Add(GroupID::DEFAULT_GROUP, VehicleID::from_base(9), no_list),
            false,
            ERROR,
        ),
        (
            "add rejected list",
            Command::Add(GroupID::DEFAULT_GROUP, VehicleID::Invalid, shared_list),
            false,
            ERROR,
        ),
        (
            "add empty list",
            Command::Add(GroupID::DEFAULT_GROUP, VehicleID::Invalid, ship_list),
            false,
            ERROR,
        ),
        // A command that ignored the list and looked up the invalid vehicle would fail.
        (
            "add shared list",
            Command::Add(GroupID::from_base(0), VehicleID::Invalid, own_list),
            false,
            None,
        ),
        (
            "add other company's vehicle",
            Command::Add(GroupID::DEFAULT_GROUP, VehicleID::from_base(1), no_list),
            false,
            ERROR,
        ),
        (
            "add vehicle not primary",
            Command::Add(GroupID::DEFAULT_GROUP, VehicleID::from_base(2), no_list),
            false,
            ERROR,
        ),
        (
            "add to other company's group",
            Command::Add(GroupID::from_base(2), VehicleID::from_base(0), no_list),
            false,
            ERROR,
        ),
        (
            "add to other type's group",
            Command::Add(GroupID::from_base(3), VehicleID::from_base(0), no_list),
            false,
            ERROR,
        ),
        // `CmdCreateGroup`'s failure is the command's: no allocation check passes.
        (
            "add to new group, full pool",
            Command::Add(GroupID::NEW_GROUP, VehicleID::from_base(0), no_list),
            true,
            ERROR,
        ),
        (
            "add to own group",
            Command::Add(GroupID::from_base(0), VehicleID::from_base(0), no_list),
            false,
            None,
        ),
        // `CmdAddSharedVehicleGroup`.
        (
            "shared invalid group",
            Command::Shared(invalid, road),
            false,
            ERROR,
        ),
        (
            "shared unbuildable",
            Command::Shared(GroupID::from_base(0), effect),
            false,
            ERROR,
        ),
        (
            "shared",
            Command::Shared(GroupID::from_base(0), road),
            false,
            None,
        ),
        // `CmdRemoveAllVehiclesGroup`.
        ("remove invalid", Command::Remove(invalid), false, ERROR),
        (
            "remove other company's",
            Command::Remove(GroupID::from_base(2)),
            false,
            ERROR,
        ),
        // `CmdSetGroupLivery`.
        (
            "livery invalid",
            Command::Livery(invalid, Colours::COLOUR_END),
            false,
            ERROR,
        ),
        (
            "livery other company's",
            Command::Livery(GroupID::from_base(2), Colours::from_underlying(0)),
            false,
            ERROR,
        ),
        (
            "livery COLOUR_END",
            Command::Livery(GroupID::from_base(0), Colours::COLOUR_END),
            false,
            ERROR,
        ),
        (
            "livery INVALID_COLOUR",
            Command::Livery(GroupID::from_base(0), Colours::INVALID_COLOUR),
            false,
            None,
        ),
        // `CmdSetGroupFlag`.
        (
            "flag invalid",
            Command::Flag(invalid, GroupFlag::ReplaceProtection),
            false,
            ERROR,
        ),
        (
            "flag other company's",
            Command::Flag(GroupID::from_base(2), GroupFlag::ReplaceProtection),
            false,
            ERROR,
        ),
        (
            "flag past ReplaceWagonRemoval",
            Command::Flag(GroupID::from_base(0), GroupFlag::from_underlying(2)),
            false,
            ERROR,
        ),
        (
            "flag",
            Command::Flag(GroupID::from_base(0), GroupFlag::ReplaceWagonRemoval),
            false,
            None,
        ),
    ];
    for &(name, command, full, result) in rows {
        let world = World::new();
        // Company 0's primary road vehicle 0, company 1's road vehicle 1 and company 0's road
        // vehicle 2, which is not primary.
        add_vehicle(0, road, CompanyID::from_base(0), true);
        add_vehicle(1, road, CompanyID::from_base(1), true);
        add_vehicle(2, road, CompanyID::from_base(0), false);
        ADDED.set(GroupID::from_base(1));
        if full {
            world.fill();
        }
        let before = snapshot();
        assert_eq!(run(|cost| dispatch(w, cost, command)), result, "{name}");
        assert_eq!(snapshot(), before, "{name}");
        // Without `Execute` no group is made.
        if let Command::Create(..) = command {
            assert_eq!(ADDED.get(), GroupID::Invalid, "{name}");
        }
        // The returned group: `GroupID::Invalid` for each error, and the target otherwise.
        if let Command::Add(group_id, ..) = command {
            let expected = if result.is_some() {
                GroupID::Invalid
            } else {
                group_id
            };
            assert_eq!(ADDED.get(), expected, "{name}");
        }
    }

    // `SetParent` with an invalid parent ID selects the root.
    let _world = World::new();
    let set_root = CmdAlterGroup {
        mode: set_parent,
        group_id: GroupID::from_base(1),
        parent_id: invalid,
        text: b"",
    };
    assert_eq!(
        run(|cost| cmd_alter_group(w, cost, execute(), set_root)),
        None
    );
    assert_eq!(
        GroupRef::get(GroupID::from_base(1)).parent(),
        GroupID::Invalid
    );
    assert!(
        GroupRef::get(GroupID::from_base(0))
            .children()
            .next()
            .is_none()
    );
}

/// A fixture vehicle record of `kind` with `subtype`, owned by company 0 and in no group.
#[allow(unsafe_code, reason = "the fixture's owners, built and read in place")]
pub(super) fn vehicle(kind: VehicleType, subtype: u8) -> VehicleRef {
    let record = crate::vehicle_base::VehicleRecord::new(ptr::null_mut(), kind);
    // Its orders part, alone in its shared order chain.
    let orders = Box::leak(Box::new(crate::orders::VehicleOrders {
        current_order: std::mem::MaybeUninit::new(crate::orders::Order::default()),
        orders: ptr::null_mut(),
        next_shared: ptr::null_mut(),
        previous_shared: ptr::null_mut(),
    }));
    // SAFETY: The fresh record.
    unsafe {
        (*record).owner = CompanyID::from_base(0);
        (*record).subtype = subtype;
        (*record).orders = orders;
    }
    VehicleRef::of(record)
}
const NOT_REACHED_EXIT: i32 = 87;
const NOT_REACHED_MARKER: &str = "openttd-rust test: fleet reached the native NOT_REACHED";

/// Evidence 3: `AddVehicleToGroup` on an effect vehicle ends at the native unreachable path.
#[test]
#[allow(unsafe_code, reason = "the fixture's owners, built and read in place")]
fn add_vehicle_to_group_of_an_effect_is_not_reached() {
    extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
        eprintln!("{NOT_REACHED_MARKER}");
        std::process::exit(NOT_REACHED_EXIT);
    }
    extern "C" fn holds(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        panic!("a native assertion failed");
    }
    if crate::services_assert::isolate_test_ends(
        "fleet::tests::add_vehicle_to_group_of_an_effect_is_not_reached",
        NOT_REACHED_EXIT,
        NOT_REACHED_MARKER,
    ) {
        return;
    }
    let _world = World::new();
    let shared = Box::leak(Box::new(crate::services::Services {
        not_reached,
        map: crate::map_func::fixture::statics(),
        ..SHARED_TABLE
    }));
    // SAFETY: The leaked shared table and this thread's map statics live through the child.
    unsafe { crate::services_assert::bind_test_policy(holds, shared) };
    let w = Box::leak(Box::new(GroupServices {
        vehicles: Box::leak(Box::new(VehicleServices {
            maintenance: Box::leak(Box::new(crate::vehicle::maintenance::Services {
                ..crate::test_tables::MAINTENANCE
            })),
            ..*vehicles()
        })),
        ..*table()
    }));
    add_vehicle_to_group(
        w,
        vehicle(VehicleType::VEH_EFFECT, 0),
        GroupID::from_base(0),
    );
    unreachable!("NOT_REACHED ends the child");
}

/// Evidence 3: `SetTrainGroupID` on a wagon returns before its assertion for an invalid group
/// that is not `DEFAULT_GROUP`, and fails the assertion for a valid group.
#[test]
fn set_train_group_id_of_a_wagon_fails_the_assertion() {
    if crate::services_assert::isolate_test_exit(
        "fleet::tests::set_train_group_id_of_a_wagon_fails_the_assertion",
    ) {
        return;
    }
    let _world = World::new();
    let w = table();
    let wagon = vehicle(VehicleType::VEH_TRAIN, 0);
    set_train_group_id(w, wagon, GroupID::from_base(9));
    assert_eq!(wagon.group_id(), GroupID::DEFAULT_GROUP);
    set_train_group_id(w, wagon, GroupID::from_base(3));
    unreachable!("the assertion ends the child");
}

/// Evidence 4: each `To*ID` returns the index for its own list type.
#[test]
fn vehicle_list_identifier_to_id() {
    let of = |r#type| VehicleListIdentifier {
        r#type,
        vtype: VehicleType::VEH_ROAD,
        company: CompanyID::from_base(0),
        index: 0x1_0005,
    };
    assert_eq!(
        of(VehicleListType::VL_STANDARD).to_company_id(),
        CompanyID::from_base(5)
    );
    assert_eq!(
        of(VehicleListType::VL_DEPOT_LIST).to_destination_id(),
        crate::order_type::DestinationID::from_base(5)
    );
    assert_eq!(
        of(VehicleListType::VL_GROUP_LIST).to_group_id(),
        GroupID::from_base(5)
    );
    assert_eq!(
        of(VehicleListType::VL_STATION_LIST).to_station_id(),
        crate::station_type::StationID::from_base(5)
    );
    assert_eq!(
        of(VehicleListType::VL_SHARED_ORDERS).to_vehicle_id(),
        VehicleID::from_base(0x1_0005)
    );
}

/// Evidence 4: a `To*ID` of another list type fails the native assertion: `accessor` on a
/// list of `kind`, in the isolated child `name`; true in the parent.
fn to_id_of_another_type(
    name: &str,
    kind: VehicleListType,
    accessor: fn(&VehicleListIdentifier),
) -> bool {
    if crate::services_assert::isolate_test_exit(name) {
        return true;
    }
    let vli = VehicleListIdentifier {
        r#type: kind,
        vtype: VehicleType::VEH_ROAD,
        company: CompanyID::from_base(0),
        index: 5,
    };
    accessor(&vli);
    unreachable!("the assertion ends the child");
}
#[test]
fn to_company_id_of_another_type_fails_the_assertion() {
    to_id_of_another_type(
        "fleet::tests::to_company_id_of_another_type_fails_the_assertion",
        VehicleListType::VL_GROUP_LIST,
        |vli| {
            let _ = vli.to_company_id();
        },
    );
}
#[test]
fn to_destination_id_of_another_type_fails_the_assertion() {
    to_id_of_another_type(
        "fleet::tests::to_destination_id_of_another_type_fails_the_assertion",
        VehicleListType::VL_STATION_LIST,
        |vli| {
            let _ = vli.to_destination_id();
        },
    );
}
#[test]
fn to_group_id_of_another_type_fails_the_assertion() {
    to_id_of_another_type(
        "fleet::tests::to_group_id_of_another_type_fails_the_assertion",
        VehicleListType::VL_STANDARD,
        |vli| {
            let _ = vli.to_group_id();
        },
    );
}
#[test]
fn to_station_id_of_another_type_fails_the_assertion() {
    to_id_of_another_type(
        "fleet::tests::to_station_id_of_another_type_fails_the_assertion",
        VehicleListType::VL_DEPOT_LIST,
        |vli| {
            let _ = vli.to_station_id();
        },
    );
}
#[test]
fn to_vehicle_id_of_another_type_fails_the_assertion() {
    to_id_of_another_type(
        "fleet::tests::to_vehicle_id_of_another_type_fails_the_assertion",
        VehicleListType::VL_GROUP_LIST,
        |vli| {
            let _ = vli.to_vehicle_id();
        },
    );
}
