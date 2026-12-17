/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The registry's decisions the scenarios cannot observe, against expectations written from
//! `script_scanner.cpp`, `ai_scanner.cpp` and `game_scanner.cpp`. Shells are distinct
//! addresses the registry never dereferences; the recording leaves free their records.
#![allow(
    unsafe_code,
    reason = "the tests call the exports over their own records"
)]

use super::*;
use crate::company_type::Owner;
use crate::openttd::GameMode;
use crate::script_info::{openttd_rust_script_info_free, openttd_rust_script_info_new};
use std::cell::{Cell, RefCell};

/// A checksum call: its directory, tar file and main script.
type ChecksumCall = (Subdirectory, Vec<u8>, Vec<u8>);

thread_local! {
    /// The shells `info_delete` destroyed, in order, with the two list lengths of the
    /// registry under test at each call.
    static DELETED: RefCell<Vec<(*mut ScriptInfo, usize, usize)>> = const { RefCell::new(Vec::new()) };
    /// The registry the recording leaf observes.
    static OBSERVED: Cell<*const Registry> = const { Cell::new(std::ptr::null()) };
    /// The records of the shells, freed as a shell destructor frees its own.
    static RECORDS: RefCell<Vec<(*mut ScriptInfo, *mut Info)>> = const { RefCell::new(Vec::new()) };
    /// The checksum the recording leaf returns, and its calls' directories and files.
    static CHECKSUM: Cell<MD5Hash> = const { Cell::new([0; 16]) };
    static CHECKSUMS: RefCell<Vec<ChecksumCall>> = const { RefCell::new(Vec::new()) };
    static DEVELOPER_TOOLS: Cell<bool> = const { Cell::new(false) };
}

extern "C" fn delete(shell: *mut ScriptInfo) {
    let registry = OBSERVED.get();
    // SAFETY: The test's registry outlives the call, and no borrow of it is live.
    let lengths = unsafe {
        (
            (*registry).info_list.len(),
            (*registry).info_single_list.len(),
        )
    };
    DELETED.with(|d| d.borrow_mut().push((shell, lengths.0, lengths.1)));
    let record = RECORDS.with(|r| {
        let mut records = r.borrow_mut();
        let index = records.iter().position(|&(s, _)| s == shell).unwrap();
        records.remove(index).1
    });
    // SAFETY: The shell's own record, freed once as its destructor would.
    unsafe { openttd_rust_script_info_free(record) };
}

extern "C" fn checksum(dir: Subdirectory, tar: ByteSpan, main: ByteSpan, out: *mut MD5Hash) {
    // SAFETY: The registry passes live record spans and its own hash.
    unsafe {
        CHECKSUMS.with(|c| {
            c.borrow_mut()
                .push((dir, tar.bytes().to_vec(), main.bytes().to_vec()));
        });
        *out = CHECKSUM.get();
    }
}

fn services() -> Services {
    let shared = Box::leak(Box::new(crate::services::Services {
        settings: Box::leak(Box::new(crate::settings_type::SettingAddresses {
            ai_developer_tools: DEVELOPER_TOOLS.with(Cell::as_ptr).cast_const(),
            ..crate::settings_type::SettingAddresses::NULL
        })),
        ..crate::test_tables::SHARED
    }));
    Services {
        shared,
        info_delete: delete,
        script_checksum: checksum,
    }
}

/// A shell address the registry never dereferences.
fn shell(n: usize) -> *mut ScriptInfo {
    std::ptr::without_provenance_mut(n * 16)
}

/// A record of `kind` for shell `n`, filled as a native constructor fills it.
fn script(n: usize, kind: ScriptInfoKind, name: &[u8], version: i32) -> *mut Info {
    let info = openttd_rust_script_info_new(shell(n), kind.base());
    // SAFETY: The record was just allocated and nothing else reaches it.
    unsafe {
        (*info).name = NativeVec::from_vec(name.to_vec());
        (*info).short_name = NativeVec::from_vec(b"TEST".to_vec());
        (*info).version = version;
        (*info).main_script = NativeVec::from_vec(format!("ai/{n}/main.nut").into_bytes());
        (*info).use_as_random = true;
    }
    RECORDS.with(|r| r.borrow_mut().push((shell(n), info)));
    info
}

fn names(list: &NativeVec<ListEntry>) -> Vec<(Vec<u8>, *mut ScriptInfo)> {
    list.iter()
        // SAFETY: The entries point at the test's live records.
        .map(|entry| (entry.name.to_vec(), unsafe { (*entry.info).shell }))
        .collect()
}

/// Test 4: a developer-only Game Script enters the unique list only with the developer
/// tools on; both enter the list of all scripts.
#[test]
fn developer_only_scripts_enter_the_unique_list_with_the_tools() {
    let s = services();
    for tools in [false, true] {
        DEVELOPER_TOOLS.set(tools);
        let mut registry = Registry::new(ScriptInfoKind::GAME_INFO);
        OBSERVED.set(&raw const registry);
        let info = script(1, ScriptInfoKind::GAME_INFO, b"Dev", 2);
        // SAFETY: The record is live and unregistered.
        unsafe { (*info).is_developer_only = true };
        // SAFETY: As above.
        assert!(unsafe { registry.register_script(&s, info) });
        assert_eq!(names(&registry.info_list), [(b"Dev.2".to_vec(), shell(1))]);
        let unique = if tools {
            vec![(b"Dev".to_vec(), shell(1))]
        } else {
            vec![]
        };
        assert_eq!(names(&registry.info_single_list), unique);
        registry.reset(&s);
    }
}

/// Test 5: the content ID is the short name's first four bytes, little-endian; without
/// `md5sum` it matches by ID alone, with no checksum; with it the files' checksum decides.
#[test]
fn same_script_by_id_and_checksum() {
    let s = services();
    let info = script(2, ScriptInfoKind::AI_INFO, b"Name", 1);
    // SAFETY: The record is live.
    let record = unsafe { &mut *info };
    record.short_name = NativeVec::from_vec(b"ABCD".to_vec());
    record.tar_file = NativeVec::from_vec(b"t.tar".to_vec());
    let mut ci = ContentInfo {
        r#type: 0,
        id: 0,
        filesize: 0,
        unique_id: 0x4443_4241,
        md5sum: [7; 16],
        state: 0,
        upgrade: false,
    };
    CHECKSUMS.with(|c| c.borrow_mut().clear());
    assert!(is_same_script(
        &s,
        &ci,
        false,
        record,
        Subdirectory::BASESET_DIR
    ));
    assert!(CHECKSUMS.with(|c| c.borrow().is_empty()));
    CHECKSUM.set([7; 16]);
    assert!(is_same_script(
        &s,
        &ci,
        true,
        record,
        Subdirectory::NEWGRF_DIR
    ));
    CHECKSUM.set([8; 16]);
    assert!(!is_same_script(
        &s,
        &ci,
        true,
        record,
        Subdirectory::NEWGRF_DIR
    ));
    assert_eq!(
        CHECKSUMS.with(|c| c.borrow().clone()),
        vec![
            (
                Subdirectory::NEWGRF_DIR,
                b"t.tar".to_vec(),
                b"ai/2/main.nut".to_vec()
            );
            2
        ]
    );
    ci.unique_id = 0x4443_4242;
    assert!(!is_same_script(
        &s,
        &ci,
        false,
        record,
        Subdirectory::BASESET_DIR
    ));
    // A short name of more than four bytes uses its first four.
    record.short_name = NativeVec::from_vec(b"ABCDE".to_vec());
    ci.unique_id = 0x4443_4241;
    assert!(is_same_script(
        &s,
        &ci,
        false,
        record,
        Subdirectory::BASESET_DIR
    ));
    RECORDS.with(|r| r.borrow_mut().clear());
    // SAFETY: The record is the test's own.
    unsafe { openttd_rust_script_info_free(info) };
}

/// Test 6: in the menu, or with no AI usable as random, the dummy is chosen with no draw.
#[test]
fn random_ai_falls_back_to_the_dummy_without_a_draw() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let s = services();
    let saved_mode = crate::session::game_mode();
    let state = crate::script_object::get_randomizer(Owner::OWNER_NONE);
    // SAFETY: The process-wide state, serialized by the lock.
    let saved_state = unsafe { *state };
    // SAFETY: As above.
    unsafe { (*state).state = [1, 2] };

    let mut registry = Registry::new(ScriptInfoKind::AI_INFO);
    OBSERVED.set(&raw const registry);
    registry.info_dummy = shell(9);
    let info = script(3, ScriptInfoKind::AI_INFO, b"Plain", 1);
    // SAFETY: The record is live and unregistered.
    unsafe { (*info).use_as_random = false };
    // SAFETY: As above.
    assert!(unsafe { registry.register_script(&s, info) });

    crate::session::set_game_mode(GameMode::GM_MENU);
    assert_eq!(crate::ai_scanner::select_random_ai(&registry), shell(9));
    crate::session::set_game_mode(GameMode::GM_NORMAL);
    assert_eq!(crate::ai_scanner::select_random_ai(&registry), shell(9));
    // SAFETY: As above.
    assert_eq!(unsafe { (*state).state }, [1, 2], "no draw");

    // Two usable AIs: the draw scales over the two in the unique list's order.
    let second = script(4, ScriptInfoKind::AI_INFO, b"Alpha", 1);
    let third = script(5, ScriptInfoKind::AI_INFO, b"Zulu", 1);
    // SAFETY: As above.
    unsafe {
        assert!(registry.register_script(&s, second));
        assert!(registry.register_script(&s, third));
    }
    // `Randomizer::Next` from [1, 2] gives `rotr(1, 3) - 1` = 0x1FFFFFFF: below half of
    // the range, so the first of the two, Alpha.
    assert_eq!(crate::ai_scanner::select_random_ai(&registry), shell(4));

    registry.info_dummy = std::ptr::null_mut();
    registry.reset(&s);
    crate::session::set_game_mode(saved_mode);
    // SAFETY: As above.
    unsafe { *state = saved_state };
}

/// Test 7: a reset empties both lists before the first script goes and destroys the
/// scripts in registration order; a new dummy is stored before the old one goes.
#[test]
fn reset_and_dummy_destroy_in_the_original_order() {
    let s = services();
    let mut registry = Registry::new(ScriptInfoKind::AI_INFO);
    OBSERVED.set(&raw const registry);
    DELETED.with(|d| d.borrow_mut().clear());
    for (n, name) in [(10, &b"Zeta"[..]), (11, b"alpha"), (12, b"Mid")] {
        let info = script(n, ScriptInfoKind::AI_INFO, name, 1);
        // SAFETY: The record is live and unregistered.
        assert!(unsafe { registry.register_script(&s, info) });
    }
    // The list is in `CaseInsensitiveComparator` order, not registration order.
    assert_eq!(
        names(&registry.info_list),
        [
            (b"alpha.1".to_vec(), shell(11)),
            (b"Mid.1".to_vec(), shell(12)),
            (b"Zeta.1".to_vec(), shell(10)),
        ]
    );
    registry.reset(&s);
    assert_eq!(
        DELETED.with(|d| d.borrow().clone()),
        [(shell(10), 0, 0), (shell(11), 0, 0), (shell(12), 0, 0)]
    );

    DELETED.with(|d| d.borrow_mut().clear());
    let first = script(13, ScriptInfoKind::AI_INFO, b"Dummy", 1);
    let second = script(14, ScriptInfoKind::AI_INFO, b"Dummy", 1);
    let registry_ptr = &raw mut registry;
    // SAFETY: The registry is live, and the shells are no registry's.
    unsafe {
        crate::ai_scanner::set_dummy_ai(registry_ptr, &s, (*first).shell);
        crate::ai_scanner::set_dummy_ai(registry_ptr, &s, (*second).shell);
        assert_eq!((*registry_ptr).info_dummy, shell(14));
        crate::ai_scanner::set_dummy_ai(registry_ptr, &s, std::ptr::null_mut());
    }
    assert_eq!(
        DELETED.with(|d| d.borrow().iter().map(|e| e.0).collect::<Vec<_>>()),
        [shell(13), shell(14)]
    );
}

/// Test 8: `FindInfo` returns nothing for an empty list or an empty name, and otherwise
/// finds the latest, the exact key and the highest loadable version.
#[test]
fn find_info_lookups() {
    let s = services();
    let mut registry = Registry::new(ScriptInfoKind::AI_INFO);
    OBSERVED.set(&raw const registry);
    assert!(registry.find_info(b"Name", -1, false).is_null());
    for (n, version, min) in [(20, 1, 1), (21, 3, 2), (22, 4, 4)] {
        let info = script(n, ScriptInfoKind::AI_INFO, b"Name", version);
        // SAFETY: The record is live and unregistered.
        unsafe { (*info).min_loadable_version = min };
        // SAFETY: As above.
        assert!(unsafe { registry.register_script(&s, info) });
    }
    let found = |name: &[u8], version, exact| shell_of(registry.find_info(name, version, exact));
    assert_eq!(found(b"", -1, false), None);
    assert_eq!(
        found(b"name", -1, false),
        Some(shell(22)),
        "the unique list"
    );
    assert_eq!(found(b"NAME", 3, true), Some(shell(21)), "the exact key");
    assert_eq!(found(b"Name", 2, true), None);
    assert_eq!(
        found(b"name", 2, false),
        Some(shell(21)),
        "3 loads 2; 4 does not"
    );
    assert_eq!(found(b"Name", 5, false), None);
    registry.reset(&s);
}

fn shell_of(info: *mut Info) -> Option<*mut ScriptInfo> {
    // SAFETY: A non-null result is a live record.
    (!info.is_null()).then(|| unsafe { (*info).shell })
}

/// fmt's width estimate: a wide code point counts two, an invalid byte one, and a
/// truncated sequence at the end one per byte.
#[test]
fn width_estimate_follows_fmt() {
    assert_eq!(compute_width(b""), 0);
    assert_eq!(compute_width(b"Plain AI"), 8);
    assert_eq!(compute_width("\u{e9}t\u{e9}".as_bytes()), 3);
    assert_eq!(compute_width("\u{4e2d}\u{6587}".as_bytes()), 4);
    assert_eq!(compute_width(b"ab\xff"), 3);
    assert_eq!(compute_width(b"abcd\xe4\xb8"), 6);
}
