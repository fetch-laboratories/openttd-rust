/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The bodies whose results no scenario can show, against tables written from `gamelog.cpp`.
//! Each test holds `GLOBAL_LOCK`, which serializes the process-wide log.
use super::*;
use crate::industrytype::NativeVec;
use crate::newgrf_config::{clear_grf_config_list, new_config};

/// Empty the log and end any action, also one that a failed test left.
#[expect(unsafe_code, reason = "the log, under the test's lock")]
pub(crate) fn clear() {
    // SAFETY: The caller holds `GLOBAL_LOCK`; the borrow ends with the statement.
    unsafe { (*data()).action.clear() };
    write_field!(GAMELOG.get(), has_current_action, false);
    write_field!(GAMELOG.get(), action_type, GamelogActionType::GLAT_NONE);
}

/// The logged actions: the type of each and its changes.
pub(crate) fn logged() -> Vec<(GamelogActionType, Vec<LoggedChange>)> {
    let action = |la: &LoggedAction| (la.at, la.change.clone());
    actions().iter().map(action).collect()
}

/// The tick of each logged action.
pub(crate) fn ticks() -> Vec<u64> {
    actions().iter().map(|la| la.tick).collect()
}

/// The changes that `f` logs in an action of type `at`, in an empty log.
fn log(at: GamelogActionType, f: impl FnOnce()) -> Vec<LoggedChange> {
    clear();
    start_action(at);
    f();
    stop_action();
    let mut actions = logged();
    clear();
    match actions.pop() {
        None => Vec::new(),
        Some((logged_at, changes)) => {
            assert_eq!((logged_at, actions.len()), (at, 0));
            changes
        }
    }
}

extern "C" fn tick() -> u64 {
    0x1_2345_6789
}

const SERVICES: Services = Services {
    tick_counter: tick,
    ..crate::test_tables::SHARED
};

/// A config of the file `grfid`, whose checksum is `md5` repeated.
fn config(grfid: u8, md5: u8) -> GRFConfig {
    let mut c = GRFConfig::new(NativeVec::from_vec(vec![grfid]));
    c.ident = GRFIdentifier {
        grfid: grfid.into(),
        md5sum: [md5; crate::md5::MD5_HASH_BYTES],
    };
    c
}

/// `GRFUpdate` from the list `old` to the list `new`.
fn update(old: Vec<GRFConfig>, new: Vec<GRFConfig>) -> Vec<LoggedChange> {
    let [mut old, mut new] = [old, new].map(|configs| {
        let configs: Vec<_> = configs.into_iter().map(new_config).collect();
        GRFConfigList::from_vec(configs)
    });
    let changes = log(GamelogActionType::GLAT_GRF, || {
        grf_update(&SERVICES, &raw const old, &raw const new);
    });
    clear_grf_config_list(&raw mut old);
    clear_grf_config_list(&raw mut new);
    changes
}

/// The table of the original's loop: `+n` moves down, `-n` up.
#[test]
fn grf_update_logs_what_the_original_loop_does() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let add = |grfid| LoggedChange::GRFAdd(config(grfid, 0).ident);
    let remove = |grfid: u8| {
        LoggedChange::GRFRemoved(LoggedChangeGRFRemoved {
            grfid: grfid.into(),
        })
    };
    let moved = |grfid: u8, offset| {
        LoggedChange::GRFMoved(LoggedChangeGRFMoved {
            grfid: grfid.into(),
            offset,
        })
    };
    let cases: [(&[u8], &[u8], Vec<LoggedChange>); 8] = [
        (b"A", b"AB", vec![add(b'B')]),
        (b"AB", b"B", vec![remove(b'A')]),
        (b"AB", b"BA", vec![moved(b'A', 1), add(b'A')]),
        (b"ABC", b"CAB", vec![moved(b'C', -2), remove(b'C')]),
        (b"ABC", b"BCA", vec![moved(b'A', 2), add(b'A')]),
        (b"ABCD", b"CABD", vec![moved(b'C', -2)]),
        (b"ABCD", b"BCAD", vec![moved(b'A', 2)]),
        (
            b"ABC",
            b"CBA",
            vec![moved(b'A', 2), moved(b'B', 1), add(b'B'), add(b'A')],
        ),
    ];
    for (old, new, expected) in cases {
        let configs = |list: &[u8]| list.iter().map(|&grfid| config(grfid, 0)).collect();
        assert_eq!(update(configs(old), configs(new)), expected);
    }

    let mut parameters = config(b'A', 1);
    parameters.param = NativeVec::from_vec(vec![7]);
    let changed = LoggedChangeGRFParameterChanged {
        grfid: u32::from(b'A'),
    };
    assert_eq!(
        update(vec![config(b'A', 0)], vec![parameters]),
        [
            LoggedChange::GRFChanged(config(b'A', 1).ident),
            LoggedChange::GRFParameterChanged(changed)
        ]
    );

    let (mut fixed, mut missing) = (config(b'A', 0), config(b'B', 0));
    fixed.flags.set(GRFConfigFlag::Static);
    missing.status = GRFStatus::GCS_NOT_FOUND;
    assert_eq!(update(vec![fixed, missing], vec![]), []);
}

/// An action takes a place in the log, and its tick, at its first change; `Emergency` ends an
/// action in progress, and its entry alone makes `TestEmergency` true.
#[test]
fn an_action_is_allocated_at_its_first_change() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    clear();
    // Without an action a change is dropped.
    change(&SERVICES, LoggedChange::EmergencySave);
    start_action(GamelogActionType::GLAT_SETTING);
    assert_eq!(logged(), []);
    setting(&SERVICES, b"a.b", -1, 2);
    setting(&SERVICES, b"\xFF", 0, i32::MIN);
    assert!(!test_emergency());
    emergency(&SERVICES);
    assert!(test_emergency());

    let setting = |name: &[u8], oldval, newval| {
        LoggedChange::SettingChanged(LoggedChangeSettingChanged {
            name: name.to_vec(),
            oldval,
            newval,
        })
    };
    assert_eq!(
        logged(),
        [
            (
                GamelogActionType::GLAT_SETTING,
                vec![setting(b"a.b", -1, 2), setting(b"\xFF", 0, i32::MIN)]
            ),
            (
                GamelogActionType::GLAT_EMERGENCY,
                vec![LoggedChange::EmergencySave]
            ),
        ]
    );
    assert_eq!(ticks(), [tick(); 2]);
    assert_eq!(action_type(), GamelogActionType::GLAT_NONE);
    clear();
}

/// `GetGamelogRevisionString` and `TestRevision`: a release logs its version and any other
/// build its hash after the letter of its state; a revision is logged unless the last one has
/// the same text, state and `NewGRF` version.
#[test]
fn test_revision_logs_a_revision_unlike_the_last() {
    const RELEASE: RevisionVariables = RevisionVariables {
        newgrf_version: 1 << 19,
        revision: ByteSpan::of(b"15.3"),
        revision_hash: ByteSpan::of(b"0123abcd"),
        revision_modified: 2,
    };
    const BUILD: RevisionVariables = RevisionVariables {
        newgrf_version: 1 << 18,
        ..RELEASE
    };
    extern "C" fn release() -> *const RevisionVariables {
        &RELEASE
    }
    extern "C" fn build() -> *const RevisionVariables {
        &BUILD
    }
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let release = Services {
        revision: release,
        ..SERVICES
    };
    let build = Services {
        revision: build,
        ..SERVICES
    };
    let revision = |text: &[u8], newgrf| LoggedChangeRevision {
        text: text.to_vec(),
        newgrf,
        slver: SaveLoadVersion::SAVEGAME_VERSION.to_underlying(),
        modified: 2,
    };
    let last = revision(b"15.3", 1 << 19);
    let test = |s: &Services, logged: &[&LoggedChangeRevision]| {
        let mut changes = log(GamelogActionType::GLAT_LOAD, || {
            for &rev in logged {
                change(s, LoggedChange::Revision(rev.clone()));
            }
            test_revision(s);
        });
        changes.split_off(logged.len())
    };

    assert_eq!(test(&release, &[]), [LoggedChange::Revision(last.clone())]);
    assert_eq!(
        test(&build, &[&last]),
        [LoggedChange::Revision(revision(b"m0123abcd", 1 << 18))]
    );
    // The savegame version is not compared.
    let older = LoggedChangeRevision {
        slver: 1,
        ..last.clone()
    };
    assert_eq!(test(&release, &[&older]), []);
    let others = [
        LoggedChangeRevision {
            modified: 1,
            ..last.clone()
        },
        LoggedChangeRevision {
            newgrf: 0,
            ..last.clone()
        },
        LoggedChangeRevision {
            text: b"15.4".to_vec(),
            ..last.clone()
        },
    ];
    for other in &others {
        assert_eq!(
            test(&release, &[&last, other]),
            [LoggedChange::Revision(last.clone())]
        );
        assert_eq!(test(&release, &[other, &last]), []);
    }
}

/// `Info` keeps the last revision's version and the largest `modified`, and
/// `GetOverriddenIdentifier` looks in the last action alone, if it is a load.
#[test]
fn info_and_the_overridden_identifier_read_the_log() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    clear();
    let current = config(b'A', 1);
    let overridden = || get_overridden_identifier(&current).md5sum[0];
    let act = |at, changes: Vec<LoggedChange>| {
        start_action(at);
        for lc in changes {
            change(&SERVICES, lc);
        }
        stop_action();
    };
    let read = || {
        let mut values = (0, 0, false);
        info(&mut values.0, &mut values.1, &mut values.2);
        values
    };
    let revision = |newgrf, modified| {
        LoggedChange::Revision(LoggedChangeRevision {
            text: Vec::new(),
            newgrf,
            slver: 0,
            modified,
        })
    };
    assert_eq!((read(), overridden()), ((0, 0, false), 1));
    act(
        GamelogActionType::GLAT_LOAD,
        vec![
            revision(5, 2),
            LoggedChange::GRFChanged(config(b'B', 8).ident),
            LoggedChange::GRFChanged(config(b'A', 9).ident),
        ],
    );
    assert_eq!((read(), overridden()), ((5, 2, false), 9));
    act(
        GamelogActionType::GLAT_GRF,
        vec![
            LoggedChange::GRFChanged(config(b'A', 7).ident),
            LoggedChange::GRFRemoved(LoggedChangeGRFRemoved { grfid: 1 }),
            revision(4, 1),
        ],
    );
    assert_eq!((read(), overridden()), ((4, 2, true), 1));
    clear();
}
