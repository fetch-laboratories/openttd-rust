/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `CmdSetAutoReplace`'s guards and window calls, and `GetNewEngineType`'s assertion and
//! rear-head return. Expectations are `autoreplace_cmd.cpp`'s.
//!
//! The fixture is `fleet/tests.rs`'s group pool, recording cost and window table, with a
//! company table whose identity reaches that group pool, a recording company and engine
//! lookup, and an engine table whose lookup resolves no engine.

use super::*;
use crate::fleet::tests::{
    COSTS, CURRENT, FINANCES, IDENTITY, RENEWALS, ROAD_GROUP_LIST, SHARED_TABLE, World, call,
    calls, execute, group_all, group_default, run, table, vehicle,
};
use crate::window_func::testing::{Effect, take};
use std::cell::Cell;
use std::ptr;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// `_local_company`.
    static LOCAL: Cell<u8> = const { Cell::new(0) };
}

// The company table: the company pool, which holds company 0 only, and its group pool.
extern "C" fn company_if_valid(index: CompanyID) -> *mut OpenTTDCompany {
    call(format!("company_if_valid {}", index.0));
    if index == CompanyID(0) {
        ptr::NonNull::dangling().as_ptr()
    } else {
        ptr::null_mut()
    }
}
extern "C" fn local_company() -> u8 {
    LOCAL.get()
}
extern "C" fn resolve(id: u16) -> crate::engine::EngineRef {
    call(format!("buildable {id}"));
    crate::engine::EngineRef {
        shell: ptr::null(),
        state: ptr::null_mut(),
        id,
        kind: VehicleType::VEH_ROAD,
    }
}
extern "C" fn engines() -> *const crate::engine::Services {
    const TABLE: crate::engine::Services = crate::engine::Services {
        resolve,
        ..crate::test_tables::ENGINE
    };
    &TABLE
}
extern "C" fn company_table() -> *const crate::company::Services {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static crate::company::Services =
            Box::leak(Box::new(crate::company::Services {
                identity: Box::leak(Box::new(crate::company_identity::Services {
                    company_if_valid,
                    groups: table(),
                    ..IDENTITY
                })),
                shared: Box::leak(Box::new(crate::services::Services {
                    local_company,
                    ..SHARED_TABLE
                })),
                engines,
                group_all,
                group_default,
                ..crate::test_tables::COMPANY
            }));
    }
    TABLE.with(|t| ptr::from_ref(*t))
}

// The engine pool: road engines 1 and 2 and the train engine 3.
fn engine_record(id: u16) -> *const crate::engine::Lifecycle {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static ENGINES: [&'static crate::engine::Lifecycle; 3] = [1, 2, 3].map(|id| {
            let e = Box::leak(Box::new(crate::engine::Lifecycle::default()));
            e.r#type = if id == 3 {
                VehicleType::VEH_TRAIN
            } else {
                VehicleType::VEH_ROAD
            };
            &*e
        });
    }
    match id {
        1..=3 => ENGINES.with(|e| ptr::from_ref(e[usize::from(id - 1)])),
        _ => ptr::null(),
    }
}
extern "C" fn engine_if_valid(id: u16) -> *const crate::engine::Lifecycle {
    call(format!("engine_if_valid {id}"));
    engine_record(id)
}
extern "C" fn engine(id: u16) -> *const crate::engine::Lifecycle {
    call(format!("engine {id}"));
    engine_record(id)
}
extern "C" fn invalidate_autoreplace_window(e: u16, id_g: u16) {
    call(format!("invalidate_autoreplace_window {e} {id_g}"));
}

/// The transaction table over the fixture's tables.
fn services() -> Services {
    let commands: &'static crate::services::CommandServices =
        Box::leak(Box::new(crate::services::CommandServices {
            company: company_table,
            finance: &FINANCES,
            cost: &COSTS,
            shared: &SHARED_TABLE,
            ..crate::test_tables::COMMANDS
        }));
    let mut capabilities = crate::engine_capabilities::TEST_TABLE;
    capabilities.engine = engine;
    capabilities.engine_if_valid = engine_if_valid;
    Services {
        capabilities: Box::leak(Box::new(capabilities)),
        commands,
        invalidate_autoreplace_window,
        ..crate::test_tables::FLEET_TRANSACTIONS
    }
}

fn set_auto_replace(
    w: &Services,
    flags: DoCommandFlags,
    id_g: GroupID,
    old_engine_type: u16,
    new_engine_type: EngineID,
) -> Option<u32> {
    run(|cost| {
        cmd_set_auto_replace(
            w,
            cost,
            flags,
            CmdSetAutoReplace {
                id_g,
                old_engine_type: EngineID(old_engine_type),
                new_engine_type,
                when_old: false,
            },
        );
    })
}

/// Evidence 1: each guard of `CmdSetAutoReplace` returns `CMD_ERROR` at its place, shown by
/// the lookups it did not reach, with no rule written; the removal makes the original's
/// window calls with `Execute`, the autoreplace window's only for the local company.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "the seven guard rows and the three removal rows"
)]
fn cmd_set_auto_replace_guards_and_windows() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let _world = World::new();
    let w = services();
    let error = Some(crate::strings_type::INVALID_STRING_ID);

    // An invalid current company: no group lookup.
    CURRENT.set(9);
    assert_eq!(
        set_auto_replace(&w, execute(), GroupID(0), 1, EngineID(2)),
        error
    );
    assert_eq!(calls(), ["company_if_valid 9"]);
    CURRENT.set(0);

    // A valid group of another company: no engine lookup.
    assert_eq!(
        set_auto_replace(&w, execute(), GroupID(2), 1, EngineID(2)),
        error
    );
    assert_eq!(calls(), ["company_if_valid 0", "get_if_valid 2"]);

    // An invalid group that is neither `ALL_GROUP` nor `DEFAULT_GROUP`: no engine lookup.
    assert_eq!(
        set_auto_replace(&w, execute(), GroupID(9), 1, EngineID(2)),
        error
    );
    assert_eq!(calls(), ["company_if_valid 0", "get_if_valid 9"]);

    // An invalid old engine.
    assert_eq!(
        set_auto_replace(&w, execute(), GroupID::ALL_GROUP, 7, EngineID(2)),
        error
    );
    assert_eq!(
        calls(),
        [
            "company_if_valid 0",
            format!("get_if_valid {}", GroupID::ALL_GROUP.0).as_str(),
            "engine_if_valid 7"
        ]
    );

    // A train group for a road engine.
    assert_eq!(
        set_auto_replace(&w, execute(), GroupID(3), 1, EngineID(2)),
        error
    );
    assert_eq!(
        calls(),
        [
            "company_if_valid 0",
            "get_if_valid 3",
            "engine_if_valid 1",
            "engine 1"
        ]
    );

    // A new engine that names no engine: no validity check.
    assert_eq!(
        set_auto_replace(&w, execute(), GroupID(0), 1, EngineID(50)),
        error
    );
    assert_eq!(
        calls(),
        [
            "company_if_valid 0",
            "get_if_valid 0",
            "engine_if_valid 1",
            "engine 1",
            "engine_if_valid 50"
        ]
    );

    // A valid new engine that `CheckAutoreplaceValidity` rejects, as no company can build
    // it: no renewal written.
    assert_eq!(
        set_auto_replace(&w, execute(), GroupID(0), 1, EngineID(2)),
        error
    );
    assert_eq!(
        calls(),
        [
            "company_if_valid 0",
            "get_if_valid 0",
            "engine_if_valid 1",
            "engine 1",
            "engine_if_valid 2",
            "engine_if_valid 1",
            "engine_if_valid 2",
            "engine 1",
            "engine 2",
            "buildable 2"
        ]
    );
    assert!(RENEWALS.get().is_null());
    assert_eq!(take(), []);

    // `EngineID::INVALID` removes the rule: the window calls follow with `Execute`.
    let road = WindowNumber(i32::from(VehicleType::VEH_ROAD.0));
    let group_list = Effect::SetWindowDirty(WindowClass::WC_ROADVEH_LIST, ROAD_GROUP_LIST);
    let remove = |flags| {
        set_auto_replace(&w, flags, GroupID(0), 1, EngineID::INVALID);
        let invalidated = calls()
            .into_iter()
            .filter(|c| c.starts_with("invalidate_autoreplace_window"))
            .collect::<Vec<_>>();
        (take(), invalidated)
    };
    assert_eq!(
        remove(execute()),
        (
            vec![
                Effect::SetWindowDirty(WindowClass::WC_REPLACE_VEHICLE, road),
                group_list,
            ],
            vec!["invalidate_autoreplace_window 1 0".to_owned()]
        )
    );
    LOCAL.set(5);
    assert_eq!(remove(execute()), (vec![group_list], Vec::new()));
    LOCAL.set(0);
    assert_eq!(remove(DoCommandFlags(0)), (Vec::new(), Vec::new()));
}

/// Evidence 2: `GetNewEngineType` on the rear head of a dual-headed engine returns
/// `EngineID::Invalid()` with a successful cost before any table of the renewal or the
/// engines: every table of this transaction table is unreachable.
#[test]
fn get_new_engine_type_rear_head() {
    let w = crate::test_tables::FLEET_TRANSACTIONS;
    let rear = vehicle(
        VehicleType::VEH_TRAIN,
        1 << crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_MULTIHEADED.0,
    );
    let mut e = EngineID(5);
    assert_eq!(
        run(|cost| {
            cost.error(1);
            e = get_new_engine_type(&w, cost, rear, ptr::null(), true);
        }),
        None
    );
    assert_eq!(e, EngineID::INVALID);
}

/// Evidence 2: `GetNewEngineType` on an articulated part of a train fails its assertion.
#[test]
fn get_new_engine_type_assertion() {
    if crate::services_assert::isolate_test_exit(
        "fleet::transactions::tests::get_new_engine_type_assertion",
    ) {
        return;
    }
    let w = crate::test_tables::FLEET_TRANSACTIONS;
    let part = vehicle(
        VehicleType::VEH_TRAIN,
        1 << crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_ARTICULATED_PART.0,
    );
    run(|cost| {
        get_new_engine_type(&w, cost, part, ptr::null(), true);
    });
    unreachable!("the assertion ends the child");
}
