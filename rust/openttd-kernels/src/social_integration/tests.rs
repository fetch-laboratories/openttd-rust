/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The plugins here are functions of the tests, behind a table that stands for the native
//! loader. Expectations follow `social_integration.cpp`.

use super::*;
use crate::debug::tests::take;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::map_func::fixture::TestMap;
use crate::rev::RevisionVariables;
use crate::services::Services as Shared;
use crate::test_kit::{TestDir, leak};
use std::ffi::c_uint;
use std::sync::Mutex;

/// What the plugins and the loader were called for.
static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn log(call: String) {
    CALLS.lock().expect("one thread").push(call);
}

fn calls() -> Vec<String> {
    std::mem::take(&mut CALLS.lock().expect("one thread"))
}

/// The plugin `K` of a test: its platform, and what its functions return.
struct Fake {
    platform: &'static CStr,
    init: InitResult,
    /// Whether it gives `OpenTTD` any function.
    api: bool,
    /// `run_callbacks()`.
    stays: u8,
}

const FAKES: [Fake; 7] = {
    const fn fake(platform: &'static CStr, init: InitResult, api: bool, stays: u8) -> Fake {
        Fake {
            platform,
            init,
            api,
            stays,
        }
    }
    [
        fake(c"Steam", InitResult::SUCCESS, true, 2),
        fake(c"sTEAM", InitResult::SUCCESS, true, 1),
        fake(c"Broken", InitResult::FAILED, true, 1),
        fake(c"Absent", InitResult::PLATFORM_NOT_RUNNING, true, 1),
        fake(c"Silent", InitResult::SUCCESS, false, 1),
        fake(c"lower", InitResult::SUCCESS, true, 0),
        fake(c"Mixed", InitResult::SUCCESS, true, 0),
    ]
};

extern "C" fn shutdown_of<const K: usize>() {
    log(format!("{K} shutdown"));
}
extern "C" fn run_callbacks_of<const K: usize>() -> u8 {
    log(format!("{K} run"));
    FAKES[K].stays
}
extern "C" fn menu_of<const K: usize>() {
    log(format!("{K} menu"));
}
extern "C" fn joining_of<const K: usize>() {
    log(format!("{K} joining"));
}
extern "C" fn editor_of<const K: usize>(width: c_uint, height: c_uint) {
    log(format!("{K} editor {width}x{height}"));
}
extern "C" fn single_of<const K: usize>(width: c_uint, height: c_uint) {
    log(format!("{K} singleplayer {width}x{height}"));
}
extern "C" fn multi_of<const K: usize>(width: c_uint, height: c_uint) {
    log(format!("{K} multiplayer {width}x{height}"));
}

#[expect(unsafe_code, reason = "fills the record it is given, as a plugin does")]
unsafe extern "C" fn get_info_of<const K: usize>(info: *mut PluginInfo) {
    let info_of = PluginInfo {
        social_platform: FAKES[K].platform.as_ptr(),
        name: c"A name".as_ptr(),
        version: c"1.2".as_ptr(),
    };
    // SAFETY: The interface's contract.
    unsafe { info.write(info_of) };
}

#[expect(unsafe_code, reason = "fills the record it is given, as a plugin does")]
unsafe extern "C" fn init_of<const K: usize>(
    api: *mut PluginApi,
    info: *const OpenTTDInfo,
) -> InitResult {
    // SAFETY: The interface's contract.
    let version = unsafe { CStr::from_ptr((*info).openttd_version) };
    log(format!("{K} init {}", version.to_str().expect("ASCII")));
    if FAKES[K].api {
        let functions = PluginApi {
            shutdown: Some(shutdown_of::<K>),
            run_callbacks: Some(run_callbacks_of::<K>),
            event_enter_main_menu: Some(menu_of::<K>),
            event_enter_scenario_editor: Some(editor_of::<K>),
            event_enter_singleplayer: Some(single_of::<K>),
            event_enter_multiplayer: Some(multi_of::<K>),
            event_joining_multiplayer: Some(joining_of::<K>),
        };
        // SAFETY: As above.
        unsafe { api.write(functions) };
    }
    FAKES[K].init
}

const FUNCTIONS: [(GetInfo, Init); 7] = [
    (get_info_of::<0>, init_of::<0>),
    (get_info_of::<1>, init_of::<1>),
    (get_info_of::<2>, init_of::<2>),
    (get_info_of::<3>, init_of::<3>),
    (get_info_of::<4>, init_of::<4>),
    (get_info_of::<5>, init_of::<5>),
    (get_info_of::<6>, init_of::<6>),
];

/// `RustBytesAssign(error, text)`.
#[expect(unsafe_code, reason = "assigns the caller's live bytes")]
fn assign(error: *mut c_void, text: &str) {
    // SAFETY: The table's contract.
    unsafe { *error.cast::<NativeVec<u8>>() = NativeVec::from_vec(text.into()) };
}

/// The name of a file without its folder and the common end.
#[expect(unsafe_code, reason = "reads the call's bytes")]
fn stem(filename: ByteSpan) -> String {
    // SAFETY: The caller's bytes are live for the call.
    let filename = String::from_utf8(unsafe { filename.bytes() }.to_vec()).expect("UTF-8");
    let name = filename.rsplit(std::path::MAIN_SEPARATOR).next();
    let name = name.and_then(|name| name.strip_suffix(EXTENSION));
    name.expect("a plugin's file").to_owned()
}

/// A handle that is 100 above the plugin's number, or `no-info` and `no-init` as 1 and 2.
extern "C" fn open_library(filename: ByteSpan, error: *mut c_void) -> *mut c_void {
    let name = stem(filename);
    let handle = match name.as_str() {
        "no-info" => 1,
        "no-init" => 2,
        "unloadable" => {
            assign(error, "cannot open");
            return std::ptr::null_mut();
        }
        number => 100 + number.parse::<usize>().expect("a plugin's number"),
    };
    std::ptr::without_provenance_mut(handle)
}

#[expect(unsafe_code, reason = "reads the call's bytes")]
extern "C" fn get_function(
    library: *mut c_void,
    symbol_name: ByteSpan,
    error: *mut c_void,
) -> *mut c_void {
    // SAFETY: The caller's bytes are live for the call.
    let init = match unsafe { symbol_name.bytes() } {
        b"SocialIntegration_v1_GetInfo" => false,
        b"SocialIntegration_v1_Init" => true,
        name => panic!("{}", name.escape_ascii()),
    };
    let (getinfo_func, init_func) = match library.addr() {
        1 => {
            assign(error, "no symbol");
            return std::ptr::null_mut();
        }
        2 if init => {
            assign(error, "no other symbol");
            return std::ptr::null_mut();
        }
        2 => FUNCTIONS[0],
        handle => FUNCTIONS[handle - 100],
    };
    if init {
        init_func as *mut c_void
    } else {
        getinfo_func as *mut c_void
    }
}

extern "C" fn close_library(library: *mut c_void) {
    log(format!("close {}", library.addr()));
}

extern "C" fn revision() -> *const RevisionVariables {
    leak(RevisionVariables {
        newgrf_version: 0,
        revision: ByteSpan {
            size: 4,
            ..ByteSpan::of(b"15.3\0")
        },
        revision_hash: ByteSpan::EMPTY,
        revision_modified: 0,
    })
}

/// Load the plugins of these names in this order: each is in a search path of its own.
fn load(names: &[&str]) {
    let directories: Vec<TestDir> = names.iter().map(|_| TestDir::new()).collect();
    for (directory, name) in directories.iter().zip(names) {
        directory.write(&format!("social_integration/{name}{EXTENSION}"), b"");
    }
    let _paths = TestSearchPaths::new(&directories.iter().collect::<Vec<_>>());
    let services = leak(Services {
        close_library,
        get_function,
        open_library,
        shared: leak(Shared {
            revision,
            ..crate::test_tables::SHARED
        }),
    });
    initialize(services, true);
}

#[expect(unsafe_code, reason = "reads the live plugins")]
fn states() -> Vec<State> {
    // SAFETY: The module's contract.
    get_plugins()
        .map(|plugin| unsafe { (*plugin).state })
        .collect()
}

/// Each way a plugin fails to load, with its state and its line in the log, and that a plugin
/// that is not running is never called again but closed.
#[test]
#[expect(unsafe_code, reason = "reads a live plugin")]
fn a_plugin_has_the_state_of_the_step_that_failed() {
    take();
    load(&["0", "1", "2", "3", "unloadable", "no-info", "no-init"]);
    assert_eq!(
        states(),
        [
            State::RUNNING,
            State::DUPLICATE,
            State::FAILED,
            State::PLATFORM_NOT_RUNNING,
            State::FAILED,
            State::UNSUPPORTED_API,
            State::UNSUPPORTED_API,
        ]
    );
    let lines: Vec<_> = take()
        .into_iter()
        .map(|(_, _, line)| String::from_utf8(line).expect("UTF-8"))
        .filter(|line| !line.starts_with("Failed to validate signature: file not found: "))
        .collect();
    let line = |name: &str, text: &str| format!("[Social Integration: {name}{EXTENSION}] {text}");
    assert_eq!(
        lines,
        [
            line("1", "Another plugin for sTEAM is already loaded"),
            line("2", "Failed to initialize"),
            line("unloadable", "Failed to load library: cannot open"),
            line(
                "no-info",
                "Failed to find symbol SocialPlugin_v1_GetInfo: no symbol"
            ),
            line(
                "no-init",
                "Failed to find symbol SocialPlugin_v1_Init: no other symbol"
            ),
        ]
    );

    let texts = |index| {
        let plugin = get_plugins().nth(index).expect("a plugin");
        // SAFETY: The module's contract.
        let plugin = unsafe { &*plugin };
        [&plugin.social_platform, &plugin.name, &plugin.version]
            .map(|text| String::from_utf8(text.to_vec()).expect("UTF-8"))
    };
    assert_eq!(texts(1), ["sTEAM", "A name", "1.2"]);
    assert_eq!(texts(4), ["unknown", "", ""]);

    assert_eq!(calls(), ["0 init 15.3", "2 init 15.3", "3 init 15.3"]);
    run_callbacks();
    shutdown();
    assert_eq!(
        calls(),
        [
            "0 run",
            "0 shutdown",
            "close 100",
            "close 101",
            "close 102",
            "close 103",
            "close 1",
            "close 2",
        ]
    );
    assert_eq!(states(), []);
}

extern "C" fn networking() -> bool {
    true
}
extern "C" fn no_networking() -> bool {
    false
}

/// A plugin that gives no functions is skipped. One that asks to be unloaded is not shut down.
#[test]
fn events_reach_the_running_plugins_until_one_asks_to_be_unloaded() {
    load(&["0", "4", "5"]);
    calls();
    let map = TestMap::new(7, 6);
    let update = |networking, mode| update_social_integration(map.shared(), networking, mode);
    event_joining_multiplayer();
    update(no_networking, GameMode::GM_BOOTSTRAP);
    update(no_networking, GameMode::GM_EDITOR);
    update(no_networking, GameMode::GM_NORMAL);
    update(networking, GameMode::GM_NORMAL);
    assert_eq!(
        calls(),
        [
            "0 joining",
            "5 joining",
            "0 menu",
            "5 menu",
            "0 editor 128x64",
            "5 editor 128x64",
            "0 singleplayer 128x64",
            "5 singleplayer 128x64",
            "0 multiplayer 128x64",
            "5 multiplayer 128x64",
        ]
    );

    let platforms = || with_loaded_platforms(|platforms| platforms.clone().into_iter().collect());
    let loaded: Vec<Vec<u8>> = platforms();
    assert_eq!(loaded, [&b"lower"[..], b"silent", b"steam"]);
    run_callbacks();
    assert_eq!(calls(), ["0 run", "5 run"]);
    assert_eq!(states(), [State::RUNNING, State::RUNNING, State::UNLOADED]);
    let loaded: Vec<Vec<u8>> = platforms();
    assert_eq!(loaded, [&b"silent"[..], b"steam"]);

    run_callbacks();
    update(no_networking, GameMode::GM_MENU);
    shutdown();
    assert_eq!(
        calls(),
        [
            "0 run",
            "0 menu",
            "0 shutdown",
            "close 100",
            "close 104",
            "close 105"
        ]
    );
}

/// The set of platforms holds names in lower case, and unloading takes the name as given out.
#[test]
fn an_unloaded_plugin_with_capitals_in_its_name_keeps_its_platform_taken() {
    load(&["5", "6"]);
    run_callbacks();
    assert_eq!(states(), [State::UNLOADED, State::UNLOADED]);
    let loaded: Vec<Vec<u8>> =
        with_loaded_platforms(|platforms| platforms.iter().cloned().collect());
    assert_eq!(loaded, [b"mixed"]);
}
