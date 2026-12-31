//! Tests of the Game Script core against `game_core.cpp`: the client and missing-instance
//! returns, the collection tick, the deity company around the frame, a raise, the save and
//! the reset of the instance. The fixture is the AI core's.

use super::*;
use crate::ai::tests::Fixture;
use crate::company_func::current_company;
use crate::network::{set_network_server, set_networking};
use crate::script_instance::tests::{raise, take};

/// Give the core a running instance's host.
#[expect(unsafe_code, reason = "stores the host in the core")]
pub(crate) fn running() -> *mut Host {
    let host = crate::script_instance::tests::test_host();
    // SAFETY: The module's contract; the process runs one test.
    unsafe { (*CORE.get()).instance = host };
    // SAFETY: As above.
    unsafe { (*CORE.get()).frame_counter = 0 };
    host
}

/// The tick runs only for a running instance off a network client, as the deity company,
/// and collects every 256 ticks after the restore; a raise returns before the collection.
#[test]
#[expect(unsafe_code, reason = "sets the host's fields and the core's counter")]
fn game_loop_runs_as_deity_and_collects_every_256_ticks() {
    let _fixture = Fixture::new();
    assert_eq!(game_loop(std::ptr::null_mut()), Ok(()));
    assert_eq!(take(), [""; 0], "no instance");
    let host = running();
    // SAFETY: The test's live host.
    unsafe { (*host).is_started = true };
    set_networking(true);
    assert_eq!(game_loop(std::ptr::null_mut()), Ok(()));
    assert_eq!(take(), [""; 0], "a client");
    set_network_server(true);
    crate::script_instance::tests::on_call(Some(|name| {
        let expected = if name == "game_loop" {
            CompanyID::OWNER_DEITY.base()
        } else {
            0x10
        };
        assert_eq!(
            current_company().base(),
            expected,
            "the tick as the deity, the collection after"
        );
    }));
    for _ in 0..256 {
        assert_eq!(game_loop(std::ptr::null_mut()), Ok(()));
    }
    crate::script_instance::tests::on_call(None);
    let calls = take();
    assert_eq!(calls.iter().filter(|&&c| c == "game_loop").count(), 256);
    assert_eq!(calls.last(), Some(&"collect_garbage"));
    assert_eq!(current_company().base(), 0x10);

    // SAFETY: Serialized by the fixture.
    unsafe { (*CORE.get()).frame_counter = 255 };
    raise("game_loop");
    assert_eq!(game_loop(std::ptr::null_mut()), Err(Raised));
    assert_eq!(take(), ["game_loop"]);
    assert_eq!(
        current_company().base(),
        0x10,
        "the backup restores on the raise"
    );
    reset_instance();
    assert_eq!(take(), ["instance_delete"]);
    assert!(instance().is_null());
}

/// A client or a missing instance saves empty, one zero byte; a server saves the instance
/// as the deity, whose `Save` frame writes nothing here.
#[test]
fn save_and_pause_follow_the_instance() {
    let _fixture = Fixture::new();
    let codec = crate::saveload::test_codec::TestCodec::new(
        crate::saveload::SaveLoadVersion::SAVEGAME_VERSION,
    );
    let save = || codec.write(super::save);
    assert_eq!(save(), (Ok(()), vec![0]));
    assert_eq!(take(), [""; 0]);
    assert!(!is_paused());
    pause();
    assert_eq!(take(), [""; 0], "no instance to pause");
    running();
    set_networking(true);
    assert_eq!(save(), (Ok(()), vec![0]));
    assert_eq!(take(), [""; 0]);
    set_networking(false);
    assert_eq!(save(), (Ok(()), vec![]));
    assert_eq!(take(), ["save"]);
    pause();
    assert_eq!(take(), ["decrease_ops"]);
    assert!(is_paused());
    unpause();
    assert!(!is_paused());
    reset_instance();
    take();
}
