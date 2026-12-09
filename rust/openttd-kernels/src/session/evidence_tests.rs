/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Pause policy transferred from src/tests/session.cpp. Native aliases, serialized-thread
//! access, native callback reentry and load partial effects remain in that C++ fixture.

use super::{PauseMode, Services};
use crate::services::ByteSpan;
use crate::window_func::testing::Effect;
use crate::window_type::WindowClass;
use std::fmt::Write as _;
use std::sync::Mutex;

struct Observations {
    networking: bool,
    events: String,
    /// The caption and message bytes of the last query.
    query: (Vec<u8>, Vec<u8>),
}
static OBSERVATIONS: Mutex<Observations> = Mutex::new(Observations {
    networking: false,
    events: String::new(),
    query: (Vec::new(), Vec::new()),
});

// Rust-only service mocks; no caller returns from these callbacks to C++.
extern "C" fn networking() -> bool {
    OBSERVATIONS.lock().unwrap().networking
}
extern "C" fn query(caption: ByteSpan, message: ByteSpan) {
    let bytes = |span: ByteSpan| {
        // SAFETY: `cmd_pause` passes the live bytes of its two encoded strings.
        #[allow(unsafe_code, reason = "the borrowed span of the call")]
        unsafe {
            std::slice::from_raw_parts(span.data, span.size).to_vec()
        }
    };
    let mut observations = OBSERVATIONS.lock().unwrap();
    observations.events.push_str("query,");
    observations.query = (bytes(caption), bytes(message));
}
extern "C" fn changed(previous: u8, mode: PauseMode) {
    write!(
        OBSERVATIONS.lock().unwrap().events,
        "change:{previous}:{},",
        mode.0
    )
    .unwrap();
}
/// The window calls of `CmdPause`, in the stream with the pause change.
fn window(effect: &Effect) {
    let Effect::SetWindowDirty(class, _) = effect else {
        return;
    };
    let event = match *class {
        WindowClass::WC_STATUS_BAR => "status,",
        WindowClass::WC_MAIN_TOOLBAR => "toolbar,",
        _ => "other,",
    };
    OBSERVATIONS.lock().unwrap().events.push_str(event);
}

fn observe(services: &Services, mode: PauseMode, paused: bool, execute: bool) -> String {
    OBSERVATIONS.lock().unwrap().events.clear();
    let flags = if execute {
        crate::command_type::DoCommandFlags::from_element(
            crate::command_type::DoCommandFlag::Execute,
        )
    } else {
        crate::command_type::DoCommandFlags::EMPTY
    };
    let success = super::openttd_rust_session_pause_abi(services, flags.0, mode, paused);
    let observations = OBSERVATIONS.lock().unwrap();
    let events = if observations.events.is_empty() {
        "-"
    } else {
        &observations.events
    };
    format!("{success} {} {events}", super::pause_mode().0)
}

const FINANCE: crate::company::FinanceServices = crate::company::FinanceServices {
    networking,
    ..crate::test_tables::FINANCE
};
const COMPANY: crate::company::Services = crate::company::Services {
    finance: &FINANCE,
    ..crate::test_tables::COMPANY
};
fn services() -> Services {
    Services {
        company: &COMPANY,
        pause_query: query,
        pause_change: changed,
        ..crate::test_tables::SESSION
    }
}

#[test]
fn pause_input_matrix_matches_original_and_callback_order() {
    let _lock = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    crate::window_func::testing::take();
    crate::window_func::testing::observe(Some(window));
    let saved_pause = super::pause_mode();
    let services = services();
    let oracle = crate::oracle::parse(include_str!("pause-oracle.txt"));
    let mut actual = Vec::new();
    // Retiring fixture order: network, all underlying PauseMode values, execute.
    for network in [false, true] {
        for value in 0..=u8::MAX {
            for execute in [false, true] {
                OBSERVATIONS.lock().unwrap().networking = network;
                super::set_pause_mode(crate::openttd::PauseModes::from_element(
                    PauseMode::CommandDuringPause,
                ));
                let selected = PauseMode(value);
                let mut output = observe(&services, selected, true, execute);
                let valid = value < 7 && (network || (value != 2 && value != 4));
                if valid && execute {
                    output.push_str(" | ");
                    output.push_str(&observe(&services, selected, false, true));
                }
                actual.push((
                    format!("network={network},value={value},execute={execute}"),
                    output,
                ));
            }
        }
    }
    let compared = crate::oracle::check(&oracle, "pause", actual);
    super::set_pause_mode(crate::openttd::PauseModes::from_element(PauseMode::Error));
    let query_result = observe(&services, PauseMode::Normal, false, true);
    super::set_pause_mode(saved_pause);
    crate::window_func::testing::observe(None);
    crate::window_func::testing::take();
    assert_eq!(compared, 1024);
    assert_eq!(
        crate::oracle::check(&oracle, "query", [("unsafe unpause".into(), query_result)]),
        1
    );
}

/// An executed `Normal` unpause while `PauseMode::Error` is set asks `ShowQuery` with the
/// encodings of `STR_NEWGRF_UNPAUSE_WARNING_TITLE` and `STR_NEWGRF_UNPAUSE_WARNING`, which
/// carry no parameters: `SCC_ENCODED` and the string ID in hexadecimal.
#[test]
fn unsafe_unpause_query_passes_the_two_warning_strings() {
    use crate::table::strings::{STR_NEWGRF_UNPAUSE_WARNING, STR_NEWGRF_UNPAUSE_WARNING_TITLE};
    let _lock = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    crate::window_func::testing::take();
    let saved_pause = super::pause_mode();
    let services = services();
    super::set_pause_mode(crate::openttd::PauseModes::from_element(PauseMode::Error));
    OBSERVATIONS.lock().unwrap().query = (Vec::new(), Vec::new());
    observe(&services, PauseMode::Normal, false, true);
    super::set_pause_mode(saved_pause);
    crate::window_func::testing::take();
    let encoded = |id: u32| {
        let mut bytes = "\u{E001}".as_bytes().to_vec();
        bytes.extend(format!("{id:x}").bytes());
        bytes
    };
    assert_eq!(
        OBSERVATIONS.lock().unwrap().query,
        (
            encoded(u32::from(STR_NEWGRF_UNPAUSE_WARNING_TITLE.0)),
            encoded(u32::from(STR_NEWGRF_UNPAUSE_WARNING.0)),
        )
    );
}
