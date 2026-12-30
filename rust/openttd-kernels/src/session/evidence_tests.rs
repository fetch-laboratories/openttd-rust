/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Pause policy transferred from src/tests/session.cpp. Native aliases, serialized-thread
//! access, native callback reentry and load partial effects remain in that C++ fixture.

use super::{PauseMode, Services};
use crate::strings_type::EncodedString;
use crate::textbuf_gui::QueryCallbackProc;
use crate::window::installed::{RustWindows, install};
use crate::window_func::testing::Effect;
use crate::window_gui::WindowRef;
use crate::window_type::WindowClass;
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
/// `ShowQuery`, which gets the main window as the parent and no focus.
fn query(
    caption: EncodedString,
    message: EncodedString,
    parent: Option<WindowRef>,
    _: Option<QueryCallbackProc>,
    focus: bool,
) {
    assert!(parent.is_none() && !focus);
    let mut observations = OBSERVATIONS.lock().unwrap();
    observations.events.push_str("query,");
    observations.query = (caption.as_bytes().to_vec(), message.as_bytes().to_vec());
}
/// The window calls of `CmdPause`, in the stream with the query.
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
    let success = u8::from(super::cmd_pause(
        services,
        flags,
        super::CmdPause {
            mode,
            pause: paused,
        },
    ));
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
static WINDOWS: RustWindows = RustWindows {
    show_query: query,
    ..crate::news_func::testing::WINDOWS
};
fn services() -> Services {
    install(&WINDOWS);
    Services {
        company: &COMPANY,
        ..crate::test_tables::SESSION
    }
}

extern "C" fn command() -> &'static crate::services::CommandServices {
    extern "C" fn company() -> *const crate::company::Services {
        crate::test_kit::leak(COMPANY)
    }
    const COMMANDS: crate::services::CommandServices = crate::services::CommandServices {
        company,
        ..crate::test_tables::COMMANDS
    };
    &COMMANDS
}

#[test]
fn pause_input_matrix_matches_original_and_callback_order() {
    // The text of a pause change formats in a language of empty strings.
    crate::language::testing::install_empty_strings();
    install(&WINDOWS);
    crate::news_func::testing::take();
    crate::command_post::bind(crate::test_kit::leak(crate::command_post::Services {
        command,
        ..crate::test_tables::COMMAND_POST
    }));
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

/// `GetEncodedString(_sl.error_str, _sl.extra_msg)` of a file in a folder that does not exist.
fn error_detail(saving: bool) -> Vec<u8> {
    use crate::news_func::testing::{Param, encoded};
    use crate::table::strings::{
        STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE, STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE,
    };
    encoded(
        if saving {
            STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE.base()
        } else {
            STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE.base()
        },
        &[Param::S(b"")],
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
/// `SwitchToMode`'s failed `SM_LOAD_GAME` and `SM_LOAD_SCENARIO` show the save/load error
/// critically and its failed `SM_SAVE_GAME` as an error, each with the title and detail of
/// `GetSaveLoadErrorType()` and `GetSaveLoadErrorMessage()` byte for byte, centred, with no
/// extra message or face (`openttd.cpp:1104`, `:1146`, `:1181`).
#[test]
fn failed_switch_loads_and_saves_show_the_save_load_error() {
    use crate::fileio_type::{FiosType, SaveLoadOperation};
    use crate::news_func::testing::take;
    use crate::openttd::{GameMode, SwitchMode};
    // The social plugins are told the size of the map after each switch.
    let map = crate::map_func::fixture::TestMap::new(6, 6);
    let shared = crate::test_kit::leak(*map.shared());
    crate::services_assert::bind_test_services(shared, false);
    crate::language::testing::install_empty_strings();
    let company = crate::test_kit::leak(crate::company::Services {
        finance: crate::test_kit::leak(crate::company::FinanceServices {
            networking: crate::test_tables::const_false0,
            ..crate::test_tables::FINANCE
        }),
        ..crate::test_tables::COMPANY
    });
    let services = Services {
        company,
        is_network_server: Box::into_raw(Box::new(false)),
        shared,
        world: dedicated_world,
        ..crate::test_tables::SESSION
    };
    crate::saveload::test_codec::bind_control(shared);
    // A failed load resets the window system.
    crate::window_func::testing::bind();
    let saved_mode = super::game_mode();
    super::set_game_mode(GameMode::GM_MENU);
    take();
    let session = super::Session::new(&services, std::ptr::null_mut());
    crate::saveload::control::file_to_saveload(|file| {
        let name = b"missing-folder/game.sav".to_vec();
        file.name = crate::industrytype::NativeVec::from_vec(name);
        file.set_mode(FiosType::FIOS_TYPE_FILE, SaveLoadOperation::SLO_LOAD);
    });
    assert_eq!(session.switch_to_mode(SwitchMode::SM_SAVE_GAME), Ok(()));
    // A dedicated server whose first load fails stops, and restores no game before the error.
    assert_eq!(session.switch_to_mode(SwitchMode::SM_LOAD_GAME), Ok(()));
    assert!(crate::openttd::exit_game());
    let shown = take();
    super::set_game_mode(saved_mode);
    let error = |saving: bool, wl: crate::error::WarningLevel| {
        crate::news_func::testing::error_message(
            error_title(saving),
            error_detail(saving),
            wl.to_underlying(),
        )
    };
    let (critical, error_level) = (
        crate::error::WarningLevel::WL_CRITICAL,
        crate::error::WarningLevel::WL_ERROR,
    );
    assert_eq!(shown, [error(true, error_level), error(false, critical)]);
}

/// Whether the driver has output, and how often it was asked.
static SOUND: Mutex<(bool, u32)> = Mutex::new((false, 0));
/// A sound driver that answers from [`SOUND`].
struct Sound;
impl crate::sound_driver::SoundDriver for Sound {
    fn start(&self, _: &[&[u8]]) -> Result<(), std::borrow::Cow<'static, [u8]>> {
        Ok(())
    }
    fn stop(&self) {}
    fn get_name(&self) -> &'static str {
        "test"
    }
    fn has_output(&self) -> bool {
        let mut sound = SOUND.lock().unwrap();
        sound.1 += 1;
        sound.0
    }
}

/// The warning about a fallback sound set needs all three conditions, asks the driver last, and
/// stores the set's name as the configured one.
#[test]
fn a_fallback_sound_set_is_warned_about_when_heard_and_not_chosen() {
    use crate::base_media_base::Set;
    use crate::base_media_sounds::SoundsSet;
    use crate::news_func::testing::{encoded, error_message, take};
    crate::driver::testing::set_sound_driver(&Sound);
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
            crate::base_media_sounds::set_ini_set(if empty { b"" } else { b"Chosen" });
            *SOUND.lock().unwrap() = (output, 0);
            super::Session::warn_about_fallback_sound_set();
            let (asked, name, shown): (u32, &[u8], _) = match (empty, fallback, output) {
                (true, true, true) => (1, b"NoSound", vec![warning.clone()]),
                (true, true, false) => (1, b"", vec![]),
                (true, false, _) => (0, b"", vec![]),
                (false, ..) => (0, b"Chosen", vec![]),
            };
            assert_eq!(SOUND.lock().unwrap().1, asked);
            assert_eq!(crate::base_media_sounds::ini_set(), name);
            assert_eq!(take(), shown);
        }
    }
}

extern "C" fn dedicated() -> bool {
    true
}
extern "C" fn dedicated_world() -> *const crate::genworld::WorldServices {
    const DEDICATED: crate::genworld::WorldServices = crate::genworld::WorldServices {
        dedicated,
        ..crate::test_tables::WORLD
    };
    &DEDICATED
}

/// A dedicated server whose first load, from the menu, fails closes instead of generating a
/// world. The load is of a file that does not exist.
#[test]
fn a_dedicated_server_exits_when_its_first_load_fails() {
    use crate::fileio_type::{DetailedFileType, SaveLoadOperation, Subdirectory};
    use crate::openttd::GameMode;
    let map = crate::map_func::fixture::TestMap::new(6, 6);
    crate::services_assert::bind_test_services(map.shared(), false);
    crate::language::testing::install_empty_strings();
    crate::saveload::test_codec::bind_control(map.shared());
    let services = Services {
        world: dedicated_world,
        ..crate::test_tables::SESSION
    };
    super::set_game_mode(GameMode::GM_MENU);
    assert!(!crate::openttd::exit_game());
    let session = super::Session::new(&services, std::ptr::null_mut());
    let input = super::LoadInput::File {
        filename: b"missing-folder/game.sav".to_vec(),
        fop: SaveLoadOperation::SLO_LOAD,
        dft: DetailedFileType::DFT_GAME_FILE,
        subdir: Subdirectory::NO_DIRECTORY,
    };
    assert_eq!(session.safe_load(input, GameMode::GM_NORMAL), Ok(false));
    assert!(crate::openttd::exit_game());
}

/// A request of a scan is refused while another waits or runs, whichever kind each is. The scan
/// takes its callback once, and the next request is taken again.
#[test]
fn a_scan_request_waits_for_the_one_before_it() {
    use super::{Frame, NewGRFScanCallback, ScanRequest, Session, request_newgrf_scan};
    use crate::openttd::set_exit_game;
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicU32, Ordering};
    static SCANNED: AtomicU32 = AtomicU32::new(0);
    extern "C" fn scanned(_: *mut Frame, callback: *mut NewGRFScanCallback) -> bool {
        assert_eq!(callback, NonNull::dangling().as_ptr());
        assert!(!request_newgrf_scan(None), "the scan still runs");
        SCANNED.fetch_add(1, Ordering::Relaxed);
        // The loop then goes no further than the scan.
        set_exit_game(true);
        true
    }
    crate::services_assert::isolate_test!(isolate_test_record);
    crate::gfxinit::testing::install_default();
    let services = Services {
        newgrfs_scanned: scanned,
        ..crate::test_tables::SESSION
    };
    let session = Session::new(&services, std::ptr::null_mut());
    super::set_game_mode(crate::openttd::GameMode::GM_MENU);

    // The callback of Rust checks and counts what `scanned` does.
    let rust = || {
        ScanRequest::Rust(Box::new(|session: &Session<'_>| {
            super::complete(scanned(session.frame(), NonNull::dangling().as_ptr()))
        }))
    };
    let native = || ScanRequest::Native(NonNull::dangling());
    for (count, request) in [(1, native()), (2, rust()), (3, native())] {
        set_exit_game(false);
        assert!(request_newgrf_scan(Some(request)));
        assert!(!request_newgrf_scan(Some(rust())));
        assert!(!request_newgrf_scan(Some(native())));
        assert!(!request_newgrf_scan(None));
        assert_eq!(session.game_loop(), Ok(()));
        assert_eq!(SCANNED.load(Ordering::Relaxed), count);
    }
    // A scan without a callback runs none of those before it.
    set_exit_game(true);
    assert!(request_newgrf_scan(None));
    assert_eq!(session.game_loop(), Ok(()));
    assert_eq!(SCANNED.load(Ordering::Relaxed), 3);
}
