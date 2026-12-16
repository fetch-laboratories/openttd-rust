/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `CmdSetAutoReplace`'s guards, rule removal and window calls, and `GetNewEngineType`'s
//! assertion and rear-head return. Expectations are `autoreplace_cmd.cpp`'s.
//!
//! The fixture is `fleet/tests.rs`'s group pool, recording cost and window table, with a
//! company table whose identity reaches that group pool and records its company and renewal
//! list lookups, and one engine pool behind the capability and engine tables: the plane 1,
//! the helicopter 2, both buildable by company 0, and the train engine 3.

use super::*;
use crate::company_type::CompanyMask;
use crate::engine_type::AircraftSubTypeBits;
use crate::fleet::tests::{
    COSTS, CURRENT, FINANCES, IDENTITY, RENEWALS, SHARED_TABLE, World, call, calls, execute,
    group_all, group_default, run, table, vehicle,
};
use crate::fleet::{EngineRenewList, GroupServices, OpenTTDEngineRenew, Renew};
use crate::landscape_type::{LandscapeType, LandscapeTypes};
use crate::window_func::testing::{Effect, take};
use std::cell::Cell;
use std::ptr;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// `_local_company`.
    static LOCAL: Cell<CompanyID> = const { Cell::new(CompanyID::from_base(0)) };
    /// `_settings_game.game_creation.landscape`.
    static CLIMATE: u8 = const { LandscapeType::Temperate.to_underlying() };
}

// The company table: the company pool, which holds company 0 only, its renewal list and its
// group pool.
extern "C" fn company_if_valid(index: CompanyID) -> *mut OpenTTDCompany {
    call(format!("company_if_valid {}", index.base()));
    if index == CompanyID::from_base(0) {
        ptr::NonNull::dangling().as_ptr()
    } else {
        ptr::null_mut()
    }
}
extern "C" fn renewal_head(_: *const OpenTTDCompany) -> *mut EngineRenewList {
    call("renewal_head");
    RENEWALS.with(Cell::as_ptr).cast()
}
extern "C" fn local_company() -> u8 {
    LOCAL.get().base()
}
/// A renewal's shell is its owner.
extern "C" fn renew_state(shell: *mut OpenTTDEngineRenew) -> *mut Renew {
    shell.cast()
}
extern "C" fn renew_delete(_: *mut OpenTTDEngineRenew) {
    call("renew_delete");
}
fn groups() -> &'static GroupServices {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static GroupServices = Box::leak(Box::new(GroupServices {
            renew_delete,
            renew_state,
            ..*table()
        }));
    }
    TABLE.with(|t| *t)
}
/// The rule replacing engine 1 in `ALL_GROUP`, alone in the company's renewal list.
fn seed_rule() {
    let rule = Box::leak(Box::new(Renew {
        from: 1,
        to: 2,
        next: ptr::null_mut(),
        group_id: GroupID::ALL_GROUP.base(),
        replace_when_old: false,
    }));
    RENEWALS.set(ptr::from_mut(rule).cast());
}

fn engine_shared() -> &'static crate::services::Services {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static crate::services::Services =
            Box::leak(Box::new(crate::services::Services {
                settings: Box::leak(Box::new(crate::settings_type::SettingAddresses {
                    landscape: CLIMATE.with(ptr::from_ref),
                    ..crate::settings_type::SettingAddresses::NULL
                })),
                ..SHARED_TABLE
            }));
    }
    TABLE.with(|t| *t)
}
fn engine_table() -> &'static crate::engine::Services {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static crate::engine::Services =
            Box::leak(Box::new(crate::engine::Services {
                shared: engine_shared(),
                capabilities: capabilities_table(),
                ..crate::test_tables::ENGINE
            }));
    }
    TABLE.with(|t| *t)
}
extern "C" fn engines() -> *const crate::engine::Services {
    engine_table()
}
extern "C" fn company_table() -> *const crate::company::Services {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static crate::company::Services =
            Box::leak(Box::new(crate::company::Services {
                identity: Box::leak(Box::new(crate::company_identity::Services {
                    company_if_valid,
                    groups: groups(),
                    renewal_head,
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

// The engine pool.
fn engine_record(id: EngineID) -> *const crate::engine::Lifecycle {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static ENGINES: [&'static crate::engine::Lifecycle; 3] = [1, 2, 3].map(|id| {
            let e = Box::leak(Box::new(crate::engine::Lifecycle::default()));
            if id == 3 {
                e.r#type = VehicleType::VEH_TRAIN;
                e.vehicle_info_type = VehicleType::VEH_TRAIN;
            } else {
                e.r#type = VehicleType::VEH_AIRCRAFT;
                e.vehicle_info_type = VehicleType::VEH_AIRCRAFT;
                // The aircraft member of the fresh record's union.
                e.vehicle_info.aircraft.subtype = if id == 1 { AircraftSubTypeBits::AIR_CTOL.to_underlying() } else { AircraftSubTypeBits::AIR_HELI.to_underlying() };
                // Available to company 0 and introduced in the fixture's climate.
                e.company_avail = CompanyMask::default().set(CompanyID::from_base(0)).base();
                e.info.climates = LandscapeTypes::from_element(LandscapeType::Temperate).base();
                e.info.string_id = 0;
            }
            &*e
        });
    }
    match id.base() {
        1..=3 => ENGINES.with(|e| ptr::from_ref(e[usize::from(id.base() - 1)])),
        _ => ptr::null(),
    }
}
extern "C" fn engine_if_valid(id: u16) -> *const crate::engine::Lifecycle {
    call(format!("engine_if_valid {id}"));
    engine_record(EngineID::from_base(id))
}
extern "C" fn engine(id: u16) -> *const crate::engine::Lifecycle {
    call(format!("engine {id}"));
    engine_record(EngineID::from_base(id))
}
extern "C" fn invalidate_autoreplace_window(e: u16, id_g: u16) {
    call(format!("invalidate_autoreplace_window {e} {id_g}"));
}

/// The capability table over the engine pool.
fn capabilities_table() -> &'static crate::engine_capabilities::Services {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static crate::engine_capabilities::Services = {
            let mut capabilities = crate::engine_capabilities::TEST_TABLE;
            capabilities.engine = engine;
            capabilities.engine_if_valid = engine_if_valid;
            capabilities.shared = engine_shared();
            Box::leak(Box::new(capabilities))
        };
    }
    TABLE.with(|t| *t)
}

/// The transaction table over the fixture's tables.
#[allow(unsafe_code, reason = "the fixture's process-lifetime company table")]
fn services() -> Services {
    let commands: &'static crate::services::CommandServices =
        Box::leak(Box::new(crate::services::CommandServices {
            company: company_table,
            finance: &FINANCES,
            cost: &COSTS,
            // SAFETY: The company table lives for the process.
            shared: unsafe { &*company_table() }.shared,
            ..crate::test_tables::COMMANDS
        }));
    Services {
        capabilities: capabilities_table(),
        commands,
        invalidate_autoreplace_window,
        ..crate::test_tables::FLEET_TRANSACTIONS
    }
}

fn set_auto_replace(
    w: &Services,
    flags: DoCommandFlags,
    id_g: GroupID,
    old_engine_type: EngineID,
    new_engine_type: EngineID,
) -> Option<u32> {
    run(|cost| {
        cmd_set_auto_replace(
            w,
            cost,
            flags,
            CmdSetAutoReplace {
                id_g,
                old_engine_type,
                new_engine_type,
                when_old: false,
            },
        );
    })
}

/// Evidence 1: each guard of `CmdSetAutoReplace` returns `CMD_ERROR` at its place, shown by
/// the lookups it did not reach, without reaching the company's renewal list. The removal of
/// a rule succeeds and makes the original's window calls with `Execute`, the autoreplace
/// window's only for the local company; without `Execute` it keeps the rule and makes none.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "the seven guard rows and the three removal rows"
)]
fn cmd_set_auto_replace_guards_and_windows() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let _world = World::new();
    let w = services();
    let error = Some(crate::strings_type::StringID::INVALID_STRING_ID.base());
    let all = format!("get_if_valid {}", GroupID::ALL_GROUP.base());

    // An invalid current company: no group lookup.
    CURRENT.set(9);
    assert_eq!(
        set_auto_replace(
            &w,
            execute(),
            GroupID::ALL_GROUP,
            EngineID::from_base(1),
            EngineID::from_base(2)
        ),
        error
    );
    assert_eq!(calls(), ["company_if_valid 9"]);
    CURRENT.set(0);

    // A valid group of another company: no engine lookup.
    assert_eq!(
        set_auto_replace(
            &w,
            execute(),
            GroupID::from_base(2),
            EngineID::from_base(1),
            EngineID::from_base(2)
        ),
        error
    );
    assert_eq!(calls(), ["company_if_valid 0", "get_if_valid 2"]);

    // An invalid group that is neither `ALL_GROUP` nor `DEFAULT_GROUP`: no engine lookup.
    assert_eq!(
        set_auto_replace(
            &w,
            execute(),
            GroupID::from_base(9),
            EngineID::from_base(1),
            EngineID::from_base(2)
        ),
        error
    );
    assert_eq!(calls(), ["company_if_valid 0", "get_if_valid 9"]);

    // An invalid old engine.
    assert_eq!(
        set_auto_replace(
            &w,
            execute(),
            GroupID::ALL_GROUP,
            EngineID::from_base(7),
            EngineID::from_base(2)
        ),
        error
    );
    assert_eq!(
        calls(),
        ["company_if_valid 0", all.as_str(), "engine_if_valid 7"]
    );

    // A train group for an aircraft engine.
    assert_eq!(
        set_auto_replace(
            &w,
            execute(),
            GroupID::from_base(3),
            EngineID::from_base(1),
            EngineID::from_base(2)
        ),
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
        set_auto_replace(
            &w,
            execute(),
            GroupID::ALL_GROUP,
            EngineID::from_base(1),
            EngineID::from_base(50)
        ),
        error
    );
    assert_eq!(
        calls(),
        [
            "company_if_valid 0",
            all.as_str(),
            "engine_if_valid 1",
            "engine 1",
            "engine_if_valid 50"
        ]
    );

    // A buildable new engine that `CheckAutoreplaceValidity` rejects: a helicopter for a
    // plane. The buildability read precedes the rejection, and the renewal list is not
    // reached.
    assert_eq!(
        set_auto_replace(
            &w,
            execute(),
            GroupID::ALL_GROUP,
            EngineID::from_base(1),
            EngineID::from_base(2)
        ),
        error
    );
    assert_eq!(
        calls(),
        [
            "company_if_valid 0",
            all.as_str(),
            "engine_if_valid 1",
            "engine 1",
            "engine_if_valid 2",
            "engine_if_valid 1",
            "engine_if_valid 2",
            "engine 1",
            "engine 2",
            "engine_if_valid 2"
        ]
    );
    assert!(RENEWALS.get().is_null());
    assert_eq!(take(), []);
    // The rejection is the plane and helicopter's, not the buildability's.
    assert!(crate::engine::is_engine_buildable(
        engine_table(),
        EngineID::from_base(2),
        VehicleType::VEH_AIRCRAFT,
        CompanyID::from_base(0)
    ));
    assert_eq!(calls(), ["engine_if_valid 2"]);

    // `EngineID::Invalid` removes the rule through the company's renewal list.
    let aircraft = WindowNumber::from_base(i32::from(VehicleType::VEH_AIRCRAFT.to_underlying()));
    // `VehicleListIdentifier(VL_GROUP_LIST, AIRCRAFT, 0).ToWindowNumber()`.
    let group_list = Effect::SetWindowDirty(
        WindowClass::WC_AIRCRAFT_LIST,
        WindowNumber::from_base((4 << 23) | (3 << 26)),
    );
    let invalidate = format!(
        "invalidate_autoreplace_window 1 {}",
        GroupID::ALL_GROUP.base()
    );
    let remove = |flags| {
        seed_rule();
        let rule = RENEWALS.get();
        let result = set_auto_replace(
            &w,
            flags,
            GroupID::ALL_GROUP,
            EngineID::from_base(1),
            EngineID::Invalid,
        );
        let effects = calls()
            .into_iter()
            .filter(|c| c == "renewal_head" || c == "renew_delete" || c.starts_with("invalidate"))
            .collect::<Vec<_>>();
        // The list head after the command: null once the only rule is removed, else the rule.
        let head = RENEWALS.get();
        (result, head == rule, head.is_null(), effects, take())
    };
    assert_eq!(
        remove(execute()),
        (
            None,
            false,
            true,
            vec![
                "renewal_head".to_owned(),
                "renew_delete".to_owned(),
                invalidate
            ],
            vec![
                Effect::SetWindowDirty(WindowClass::WC_REPLACE_VEHICLE, aircraft),
                group_list,
            ]
        )
    );
    LOCAL.set(CompanyID::from_base(5));
    assert_eq!(
        remove(execute()),
        (
            None,
            false,
            true,
            vec!["renewal_head".to_owned(), "renew_delete".to_owned()],
            vec![group_list]
        )
    );
    LOCAL.set(CompanyID::from_base(0));
    assert_eq!(
        remove(DoCommandFlags::EMPTY),
        (
            None,
            true,
            false,
            vec!["renewal_head".to_owned()],
            Vec::new()
        )
    );
    RENEWALS.set(ptr::null_mut());
}

/// Evidence 2: `GetNewEngineType` on the rear head of a dual-headed engine returns
/// `EngineID::Invalid()` with a successful cost before any table of the renewal or the
/// engines: every table of this transaction table is unreachable.
#[test]
fn get_new_engine_type_rear_head() {
    let w = crate::test_tables::FLEET_TRANSACTIONS;
    let rear = vehicle(
        VehicleType::VEH_TRAIN,
        crate::ground_vehicle::set_multiheaded(0),
    );
    let mut e = EngineID::from_base(5);
    assert_eq!(
        run(|cost| {
            cost.error(crate::strings_type::StringID::from_base(1));
            e = get_new_engine_type(&w, cost, rear, ptr::null(), true);
        }),
        None
    );
    assert_eq!(e, EngineID::Invalid);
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
    // `SetArticulatedPart`, which has no port, is `SetBit(subtype, GVSF_ARTICULATED_PART)`.
    let mut subtype = 0;
    let part = vehicle(
        VehicleType::VEH_TRAIN,
        crate::bitmath_func::set_bit8(
            &mut subtype,
            crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_ARTICULATED_PART.to_underlying(),
        ),
    );
    run(|cost| {
        get_new_engine_type(&w, cost, part, ptr::null(), true);
    });
    unreachable!("the assertion ends the child");
}
