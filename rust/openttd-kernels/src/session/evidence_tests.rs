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
/// A copy of the bytes `span` borrows for the call.
#[allow(unsafe_code, reason = "the borrowed span of the call")]
fn bytes(span: ByteSpan) -> Vec<u8> {
    // SAFETY: `cmd_pause` passes the live bytes of its two encoded strings.
    unsafe { span.bytes() }.to_vec()
}
extern "C" fn query(caption: ByteSpan, message: ByteSpan) {
    let mut observations = OBSERVATIONS.lock().unwrap();
    observations.events.push_str("query,");
    observations.query = (bytes(caption), bytes(message));
}
extern "C" fn changed(previous: u8, mode: PauseMode) {
    write!(
        OBSERVATIONS.lock().unwrap().events,
        "change:{previous}:{},",
        mode.to_underlying()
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
    let success = super::openttd_rust_session_pause_abi(services, flags.base(), mode, paused);
    let observations = OBSERVATIONS.lock().unwrap();
    let events = if observations.events.is_empty() {
        "-"
    } else {
        &observations.events
    };
    format!("{success} {} {events}", super::pause_mode().base())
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
                let selected = PauseMode::from_underlying(value);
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
/// carry no parameters: `SCC_ENCODED_INTERNAL` (U+E001) and the string ID in hexadecimal.
#[test]
fn unsafe_unpause_query_passes_the_two_warning_strings() {
    use crate::table::strings::{STR_NEWGRF_UNPAUSE_WARNING, STR_NEWGRF_UNPAUSE_WARNING_TITLE};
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
            encoded(STR_NEWGRF_UNPAUSE_WARNING_TITLE.base()),
            encoded(STR_NEWGRF_UNPAUSE_WARNING.base()),
        )
    );
}

/// The failed save or load the error leaves report: `_codec.action` chooses the title, as
/// `GetSaveLoadErrorType` does, and the detail carries `_sl.extra_msg` as its parameter.
static SAVING: Mutex<bool> = Mutex::new(false);
/// `GetEncodedString(_sl.error_str, _sl.extra_msg)` of the failed operation.
fn error_detail() -> Vec<u8> {
    use crate::news_func::testing::{Param, encoded};
    use crate::table::strings::STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE;
    encoded(
        STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE.base(),
        &[Param::S(b"opntitle.dat")],
    )
}
/// `GetEncodedString(_codec.action == SLA_SAVE ? STR_ERROR_GAME_SAVE_FAILED :
/// STR_ERROR_GAME_LOAD_FAILED)`.
fn error_title(saving: bool) -> Vec<u8> {
    use crate::table::strings::{STR_ERROR_GAME_LOAD_FAILED, STR_ERROR_GAME_SAVE_FAILED};
    crate::news_func::testing::encoded(
        if saving {
            STR_ERROR_GAME_SAVE_FAILED.base()
        } else {
            STR_ERROR_GAME_LOAD_FAILED.base()
        },
        &[],
    )
}
extern "C" fn error_type(sink: crate::news_func::Sink, target: *mut std::ffi::c_void) {
    let bytes = error_title(*SAVING.lock().unwrap());
    sink(target, bytes.as_ptr(), bytes.len());
}
extern "C" fn error_message(sink: crate::news_func::Sink, target: *mut std::ffi::c_void) {
    let bytes = error_detail();
    sink(target, bytes.as_ptr(), bytes.len());
}
extern "C" fn nothing() {}
extern "C" fn nothing_bool(_: bool) {}
extern "C" fn not_dedicated() -> bool {
    false
}
extern "C" fn no_exception(_: *mut super::Frame) -> bool {
    false
}
extern "C" fn savegame(_: *mut super::Load) -> super::LoadArguments {
    super::LoadArguments {
        fop: crate::fileio_type::SaveLoadOperation::SLO_LOAD,
        dft: crate::fileio_type::DetailedFileType::DFT_GAME_FILE,
        filter: false,
    }
}
extern "C" fn load_failed(
    _: *mut super::Frame,
    _: *mut super::Load,
) -> crate::saveload::SaveOrLoadResult {
    *SAVING.lock().unwrap() = false;
    crate::saveload::SaveOrLoadResult::SL_ERROR
}
extern "C" fn save_failed(_: *mut super::Frame) -> crate::saveload::SaveOrLoadResult {
    *SAVING.lock().unwrap() = true;
    crate::saveload::SaveOrLoadResult::SL_ERROR
}
const WORLD: crate::genworld::WorldServices = crate::genworld::WorldServices {
    reset_windows: nothing,
    dedicated: not_dedicated,
    ..crate::test_tables::WORLD
};
extern "C" fn world() -> *const crate::genworld::WorldServices {
    &WORLD
}

/// `SwitchToMode`'s failed `SM_LOAD_GAME` and `SM_LOAD_SCENARIO` show the save/load error
/// critically and its failed `SM_SAVE_GAME` as an error, each with the title and detail of
/// `GetSaveLoadErrorType()` and `GetSaveLoadErrorMessage()` byte for byte, centred, with no
/// extra message or face (`openttd.cpp:1104`, `:1146`, `:1181`).
#[test]
fn failed_switch_loads_and_saves_show_the_save_load_error() {
    use crate::news_func::testing::take;
    use crate::openttd::{GameMode, SwitchMode};
    // The social plugins are told the size of the map after each switch.
    // Its catalog of client settings is the fixture's.
    let map = crate::map_func::fixture::TestMap::new(6, 6)
        .with_shared(|s| s.settings = &crate::settings_type::SettingAddresses::NULL);
    let shared = crate::test_kit::leak(*map.shared());
    let company = crate::test_kit::leak(crate::company::Services {
        finance: crate::test_kit::leak(crate::company::FinanceServices {
            networking: not_dedicated,
            ..crate::test_tables::FINANCE
        }),
        ..crate::test_tables::COMPANY
    });
    let services = Services {
        shared,
        company,
        world,
        autosave_frequency: nothing_bool,
        reset_session_stats: nothing,
        load_arguments: savegame,
        load: load_failed,
        save: save_failed,
        failed: no_exception,
        get_save_load_error_type: error_type,
        get_save_load_error_message: error_message,
        ..crate::test_tables::SESSION
    };
    let saved_mode = super::game_mode();
    super::set_game_mode(GameMode::GM_MENU);
    take();
    let session = super::Session::new(&services, std::ptr::null_mut());
    for mode in [
        SwitchMode::SM_LOAD_GAME,
        SwitchMode::SM_LOAD_SCENARIO,
        SwitchMode::SM_SAVE_GAME,
    ] {
        assert_eq!(session.switch_to_mode_game(mode), Ok(()));
    }
    let shown = take();
    super::set_game_mode(saved_mode);
    let error = |saving: bool, wl: crate::error::WarningLevel| {
        crate::news_func::testing::error_message(
            error_title(saving),
            error_detail(),
            wl.to_underlying(),
        )
    };
    let (critical, error_level) = (
        crate::error::WarningLevel::WL_CRITICAL,
        crate::error::WarningLevel::WL_ERROR,
    );
    assert_eq!(
        shown,
        [
            error(false, critical),
            error(false, critical),
            error(true, error_level)
        ]
    );
}

/// Whether no sound set is configured, whether the driver has output, and the calls so far.
static SOUND: Mutex<(bool, bool, Vec<String>)> = Mutex::new((false, false, Vec::new()));
extern "C" fn sound_ini_set_empty() -> bool {
    let mut sound = SOUND.lock().unwrap();
    sound.2.push("ini_set".to_owned());
    sound.0
}
extern "C" fn sound_has_output() -> bool {
    let mut sound = SOUND.lock().unwrap();
    sound.2.push("output".to_owned());
    sound.1
}
extern "C" fn set_sound_ini_set(name: ByteSpan) {
    let name = String::from_utf8(bytes(name)).unwrap();
    SOUND.lock().unwrap().2.push(name);
}

/// The warning about a fallback sound set needs all three conditions, asks the driver last, and
/// stores the set's name as the configured one.
#[test]
fn a_fallback_sound_set_is_warned_about_when_heard_and_not_chosen() {
    use crate::base_media_base::Set;
    use crate::base_media_sounds::SoundsSet;
    use crate::news_func::testing::{encoded, error_message, take};
    let services = Services {
        set_sound_ini_set,
        sound_has_output,
        sound_ini_set_empty,
        ..crate::test_tables::SESSION
    };
    let session = super::Session::new(&services, std::ptr::null_mut());
    let warning = error_message(
        encoded(super::STR_WARNING_FALLBACK_SOUNDSET.base(), &[]),
        Vec::new(),
        crate::error::WarningLevel::WL_CRITICAL.to_underlying(),
    );
    take();
    for fallback in [false, true] {
        let mut set = SoundsSet::new();
        set.base.fallback = fallback;
        set.base.name = crate::industrytype::NativeVec::from_vec(b"NoSound".to_vec());
        SoundsSet::media().use_new_set(set);
        for (empty, output) in [(false, true), (true, false), (true, true)] {
            *SOUND.lock().unwrap() = (empty, output, Vec::new());
            session.warn_about_fallback_sound_set();
            let (calls, shown): (&[&str], _) = match (empty, fallback, output) {
                (true, true, true) => (&["ini_set", "output", "NoSound"], vec![warning.clone()]),
                (true, true, false) => (&["ini_set", "output"], vec![]),
                _ => (&["ini_set"], vec![]),
            };
            assert_eq!(SOUND.lock().unwrap().2, calls);
            assert_eq!(take(), shown);
        }
    }
}
