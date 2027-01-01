/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Crashes of a child process, whose log and exit code the parent reads. The game's own values
//! in the log are the scenario `crash-log-survey`'s.
//!
//! What the handler prints is not seen here: a pipe loses it when the process ends.

use super::*;
use crate::fileio_func::fixture::{TestSearchPaths, set_personal_dir};
use crate::rev::RevisionVariables;
use crate::services::ByteSpan;
use crate::services_assert::test_name;
use crate::test_kit::{TestDir, leak};
use std::process::Command;

/// Names the test whose child a process is.
const CHILD: &str = "OPENTTD_CRASH_LOG_TEST_CHILD";
/// The folder of the child's log.
const FOLDER: &str = "OPENTTD_CRASH_LOG_TEST_FOLDER";
/// What each survey slot fills in, unless a test has it crash.
const FILLED: &str = "filled";
/// The exit code when the handler itself crashed outside its sections.
const SERIOUSLY_WRONG: i32 = if cfg!(windows) { 2 } else { 1 };

/// The cause of a log that no crash made.
#[cfg(unix)]
const NO_CAUSE: system::Cause = 0;
#[cfg(windows)]
const NO_CAUSE: system::Cause = std::ptr::null();

/// How a child ended, and what it left.
struct End {
    code: Option<i32>,
    log: Option<Value>,
    folder: TestDir,
}

/// The value that a slot is to fill.
#[expect(unsafe_code, reason = "the caller's live value")]
fn value<'a>(survey: *mut c_void) -> &'a mut Value {
    // SAFETY: The table's contract.
    unsafe { &mut *survey.cast() }
}
extern "C" fn fill(survey: *mut c_void) {
    *value(survey) = FILLED.into();
}
extern "C" fn revision() -> *const RevisionVariables {
    const TEXT: ByteSpan = ByteSpan::of(FILLED.as_bytes());
    &RevisionVariables {
        build_date: TEXT,
        content_version: TEXT,
        newgrf_version: 0x1A,
        revision: TEXT,
        revision_hash: TEXT,
        revision_modified: 0,
        revision_year: crate::services::ByteSpan::EMPTY,
        revision_tagged: 1,
    }
}
extern "C" fn abort_slot(_: *mut c_void) {
    abort();
}
/// `GetRustCompanyIdentityServices`, which the section of the companies calls first.
extern "C" fn panic_identity() -> *const crate::company_identity::Services {
    panic!("a panic inside a section");
}
extern "C" fn abort_company() -> u8 {
    abort();
}

/// A windowless video driver whose `GetInfoString` triggers an access violation, so the
/// `info.configuration` survey section crashes during a test.
struct CrashingVideoDriver;
impl crate::video_driver::VideoDriver for CrashingVideoDriver {
    fn start(&self, _parm: &[&[u8]]) -> Result<(), std::borrow::Cow<'static, [u8]>> {
        Ok(())
    }
    fn stop(&self) {}
    fn make_dirty(&self, _left: i32, _top: i32, _width: i32, _height: i32) {}
    fn main_loop(&self, _session: &crate::session::Session<'_>) -> crate::session::Outcome {
        Ok(())
    }
    fn change_resolution(&self, _w: i32, _h: i32) -> bool {
        false
    }
    fn toggle_fullscreen(&self, _fullscreen: bool) -> bool {
        false
    }
    fn get_name(&self) -> &'static str {
        "crash-test"
    }
    fn has_gui(&self) -> bool {
        false
    }
    fn get_info_string(&self) -> std::borrow::Cow<'_, [u8]> {
        access_violation();
        std::borrow::Cow::Borrowed(b"")
    }
}

extern "C" fn company() -> u8 {
    3
}

const SERVICES: Services = Services {
    survey_recent_news: fill,
    ..Services::TEST_TABLE
};

/// The shared table of a game without companies.
const SHARED: Shared = Shared {
    company_identity: crate::test_kit::no_companies,
    local_company: company,
    revision,
    ..crate::test_tables::SHARED
};

/// The handler's table over a shared one, with the table that the survey of the settings reads.
fn with_shared(services: &Services, shared: &Shared) -> Services {
    let shared = leak(Shared {
        map: crate::map_func::fixture::statics(),
        ..*shared
    });
    crate::settings_table::SERVICES.exchange(leak(crate::settings_table::Services {
        shared,
        ..crate::test_tables::SETTINGS
    }));
    Services {
        shared,
        ..*services
    }
}

/// A video driver without a window: with one, or with no driver at all, the handler of Windows
/// opens the window of the crash log.
fn windowless_driver() {
    crate::driver::testing::set_windowless_test_video_driver();
}

/// Run `item` with stack in use above it, as the game's threads have. Windows takes the context in
/// a dump to be as long as the processor's whole state, 11.5 KB with Intel's AMX, and reads that
/// much from the `CONTEXT` that Breakpad and we keep on the stack. On such a machine the read ran
/// past the end of a test thread's short stack, and the dump failed (#1690).
#[inline(never)]
fn below_used_stack<T>(item: impl FnOnce() -> T) -> T {
    let used = std::hint::black_box([0_u8; 16 * 1024]);
    let result = item();
    std::hint::black_box(&used);
    result
}

/// In the child of the test `name`, install the handler over `services` and run `crash`, which
/// does not return. In the test itself, run the child and return its end.
fn crashed(name: &'static str, services: impl FnOnce() -> Services, crash: fn()) -> End {
    if std::env::var(CHILD).is_ok_and(|child| child == name) {
        let folder = std::env::var_os(FOLDER).expect("the parent's folder");
        std::env::set_current_dir(&folder).expect("the parent's folder");
        // Opening a file needs a search path, even one with a folder in its name.
        std::mem::forget(TestSearchPaths::new(&[&TestDir::new()]));
        set_personal_dir(folder.as_ref());
        windowless_driver();
        super::SERVICES.exchange(leak(services()));
        initialise_crash_log();
        below_used_stack(crash);
        std::process::exit(0);
    }
    let folder = TestDir::new();
    let output = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", name, "--nocapture"])
        .env(CHILD, name)
        .env(FOLDER, folder.path())
        .output()
        .expect("the child runs");
    let logs = files(&folder, "log");
    assert!(logs.len() <= 1, "{logs:?}");
    let log = logs.first().map(|path| {
        let name = path.file_name().expect("a file").to_string_lossy();
        let digits = name.strip_prefix("crash").expect("the name of a log");
        let digits = digits.strip_suffix(".json.log").expect("a log");
        assert!(digits.len() == 14 && digits.bytes().all(|c| c.is_ascii_digit()));
        crate::json::parse(&std::fs::read(path).expect("the log")).expect("JSON")
    });
    End {
        code: output.status.code(),
        log,
        folder,
    }
}

/// The files of a folder with an extension.
fn files(folder: &TestDir, extension: &str) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(folder.path())
        .expect("the folder")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|found| found == extension))
        .collect()
}

/// The members of the log that say their section crashed.
fn crashed_sections(log: &Value) -> Vec<String> {
    let Value::Object(members) = log else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (key, member) in members {
        let key = String::from_utf8_lossy(key);
        if matches!(&**member, Value::String(text) if text == CRASHED.as_bytes()) {
            found.push(key.to_string());
        }
        let inner = crashed_sections(member).into_iter();
        found.extend(inner.map(|section| format!("{key}.{section}")));
    }
    found
}

/// The keys of an object.
fn keys(value: &Value) -> Vec<&str> {
    let Value::Object(members) = value else {
        return Vec::new();
    };
    members
        .keys()
        .map(|key| std::str::from_utf8(key).expect("UTF-8"))
        .collect()
}

/// The reason of the crash.
fn reason(log: &Value) -> String {
    String::from_utf8_lossy(log.at("crash").at("reason").string()).into_owned()
}

#[test]
fn a_crash_by_abort_leaves_the_whole_log() {
    fn item() {}
    let end = crashed(
        test_name(item),
        || with_shared(&SERVICES, &SHARED),
        || abort(),
    );
    assert_eq!(end.code, Some(2));
    // The system writes the dump on Windows, and no test is built with Breakpad.
    let dumps = files(&end.folder, "dmp");
    assert_eq!(dumps.len(), usize::from(cfg!(windows)));
    let log = end.log.expect("a log");
    assert_eq!(crashed_sections(&log), [""; 0]);
    assert_eq!(
        keys(&log),
        [
            "crash",
            "date",
            "game",
            "info",
            "schema",
            "session",
            "stacktrace"
        ]
    );
    let info = [
        "compiler",
        "configuration",
        "font",
        "libraries",
        "openttd",
        "os",
        "plugins",
    ];
    assert_eq!(keys(log.at("info")), info);
    let game = [
        "companies",
        "current_company",
        "game_script",
        "gamelog",
        "grfs",
        "local_company",
        "news",
        "settings_changed",
        "timers",
    ];
    assert_eq!(keys(log.at("game")), game);
    let expected = if cfg!(windows) {
        "Unknown exception code"
    } else {
        "Aborted"
    };
    assert_eq!(reason(&log), expected);

    let trace: Vec<String> = log
        .at("stacktrace")
        .iter()
        .map(|line| String::from_utf8_lossy(line.string()).into_owned())
        .collect();
    assert!(trace.iter().any(|line| !line.is_empty()));
    // A name filled up to 20 characters, and an address.
    let framed = |line: &String| {
        let address = line.get(21..).and_then(|rest| rest.split(' ').next());
        address.is_some_and(|address| u64::from_str_radix(address, 16).is_ok())
    };
    // Not `assert_eq`: the lines name folders of this machine.
    assert!(!cfg!(windows) || trace.iter().any(framed));
}

#[test]
fn a_panic_is_a_crash_whose_reason_is_its_text() {
    fn item() {}
    let end = crashed(
        test_name(item),
        || with_shared(&SERVICES, &SHARED),
        || panic!("the {} of the panic", "text"),
    );
    assert_eq!(end.code, Some(2));
    let reason = reason(&end.log.expect("a log"));
    let place = reason
        .strip_prefix("Panic at ")
        .and_then(|reason| reason.strip_suffix(": the text of the panic"));
    let place = place.expect("the place and the text").replace('\\', "/");
    assert!(place.contains("src/crashlog/tests.rs:"), "{place}");
}

/// The crash itself aborts too: on Windows the runtime then forgets the handler of the signal,
/// and an abort inside a section would end the process.
#[test]
fn a_section_that_crashes_is_marked_and_the_others_follow() {
    fn item() {}
    static CRASHING_DRIVER: CrashingVideoDriver = CrashingVideoDriver;
    let services = || {
        crate::driver::testing::set_video_driver(&CRASHING_DRIVER);
        Services {
            survey_recent_news: abort_slot,
            ..with_shared(
                &SERVICES,
                &Shared {
                    company_identity: panic_identity,
                    ..SHARED
                },
            )
        }
    };
    let end = crashed(test_name(item), services, || abort());
    assert_eq!(end.code, Some(2));
    let log = end.log.expect("a log");
    assert_eq!(
        crashed_sections(&log),
        ["game.companies", "game.news", "info.configuration"]
    );
    let version = log.at("info").at("openttd").at("version");
    assert_eq!(version.at("revision").string(), FILLED.as_bytes());
    let company = log.at("game").at("local_company");
    assert!(matches!(company, Value::NumberUnsigned(3)));
}

/// The local company is read between two sections.
#[test]
fn a_crash_outside_every_section_ends_the_handler() {
    fn item() {}
    let end = crashed(
        test_name(item),
        || {
            let shared = Shared {
                local_company: abort_company,
                ..SHARED
            };
            with_shared(&SERVICES, &shared)
        },
        || abort(),
    );
    assert_eq!(end.code, Some(SERIOUSLY_WRONG));
    assert!(end.log.is_none());
}

/// The section of the first thread cannot go on from the stack of the second.
#[cfg(unix)]
#[test]
fn a_crash_of_another_thread_inside_a_section_ends_the_handler() {
    fn item() {}
    extern "C" fn crash_elsewhere(_: *mut c_void) {
        let _ = std::thread::spawn(access_violation).join();
    }
    let services = || Services {
        survey_recent_news: crash_elsewhere,
        ..with_shared(&SERVICES, &SHARED)
    };
    let end = crashed(test_name(item), services, || abort());
    assert_eq!(end.code, Some(SERIOUSLY_WRONG));
    assert!(end.log.is_none());
}

/// Every member that says so when its section crashed, in the original's order and with the
/// original's two slips: `timers` marks another section, and `settings` a member of its own.
#[test]
fn each_section_marks_the_member_that_the_original_marks() {
    let expected = [
        ("stacktrace", "stacktrace"),
        ("session", "session"),
        ("os", "info.os"),
        ("openttd", "info.openttd"),
        ("configuration", "info.configuration"),
        ("font", "info.font"),
        ("compiler", "info.compiler"),
        ("libraries", "info.libraries"),
        ("plugins", "info.plugins"),
        ("timers", "game.libraries"),
        ("companies", "game.companies"),
        ("settings", "game.settings"),
        ("grfs", "game.grfs"),
        ("game_script", "game.game_script"),
        ("gamelog", "game.gamelog"),
        ("news", "game.news"),
    ];
    let surveys = STEPS.iter().filter_map(|step| match step {
        Step::Survey { name, .. } => Some((step, *name)),
        _ => None,
    });
    let marked: Vec<_> = surveys
        .map(|(step, name)| {
            let log = CrashLog::start(NO_CAUSE);
            step.finish(log, false);
            (name, with(log, |log| crashed_sections(&log.survey)))
        })
        .collect();
    let expected = expected.map(|(name, member)| (name, vec![member.to_owned()]));
    assert_eq!(marked, expected);
}

/// The file in the child's folder that names the thread that crashes.
#[cfg(windows)]
const THREAD: &str = "thread.txt";

/// The little-endian number at `at`.
#[cfg(windows)]
fn number(dump: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(dump[at..at + 4].try_into().expect("four bytes"))
}

/// The little-endian address at `at`.
#[cfg(windows)]
fn address(dump: &[u8], at: usize) -> u64 {
    u64::from(number(dump, at)) | u64::from(number(dump, at + 4)) << 32
}

/// Where the stream of a type is in a minidump.
#[cfg(windows)]
fn stream(dump: &[u8], kind: u32) -> usize {
    let directory = number(dump, 12) as usize;
    (0..number(dump, 8) as usize)
        .map(|entry| directory + 12 * entry)
        .find(|&entry| number(dump, entry) == kind)
        .map(|entry| number(dump, entry + 8) as usize)
        .expect("the dump has the stream")
}

/// The dump of the system's own library, by the layout of `minidumpapiset.h`.
#[cfg(windows)]
#[test]
fn a_crash_leaves_a_dump_beside_the_log() {
    fn item() {}
    #[expect(unsafe_code, reason = "a system call without arguments")]
    fn crash() {
        // SAFETY: It has no precondition.
        let thread = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        std::fs::write(THREAD, thread.to_string()).expect("the child's folder");
        abort();
    }
    /// `ThreadListStream`.
    const THREADS: u32 = 3;
    /// `ModuleListStream`.
    const MODULES: u32 = 4;
    /// `MemoryListStream`.
    const MEMORY: u32 = 5;
    /// `ExceptionStream`.
    const EXCEPTION: u32 = 6;
    /// `SystemInfoStream`.
    const SYSTEM: u32 = 7;
    let end = crashed(test_name(item), || with_shared(&SERVICES, &SHARED), crash);
    assert_eq!(end.code, Some(2));
    let (logs, dumps) = (files(&end.folder, "log"), files(&end.folder, "dmp"));
    assert_eq!((logs.len(), dumps.len()), (1, 1));
    let log = logs[0].file_name().expect("a file").to_string_lossy();
    let dump = dumps[0].file_name().expect("a file").to_string_lossy();
    assert_eq!(log.strip_suffix(".json.log"), dump.strip_suffix(".dmp"));

    let thread = std::fs::read_to_string(end.folder.path().join(THREAD)).expect("the thread");
    let thread: u32 = thread.parse().expect("a number");
    let dump = std::fs::read(&dumps[0]).expect("the dump");
    assert!(dump.starts_with(b"MDMP"));
    let threads = stream(&dump, THREADS);
    let mut listed = (0..number(&dump, threads) as usize).map(|i| threads + 4 + 48 * i);
    assert!(listed.any(|at| number(&dump, at) == thread));
    assert_ne!(number(&dump, stream(&dump, MODULES)), 0);
    stream(&dump, SYSTEM);
    let exception = stream(&dump, EXCEPTION);
    assert_eq!(number(&dump, exception), thread);
    // STATUS_NONCONTINUABLE_EXCEPTION.
    assert_eq!(number(&dump, exception + 8), 0xC000_0025);
    // The instruction pointer of the context that the exception names, and memory that holds it.
    let context = number(&dump, exception + 164) as usize;
    let instruction = address(&dump, context + 0xF8);
    let memory = stream(&dump, MEMORY);
    let mut ranges = (0..number(&dump, memory) as usize).map(|i| memory + 4 + 16 * i);
    assert!(ranges.any(|at| {
        let start = address(&dump, at);
        (start..start + u64::from(number(&dump, at + 8))).contains(&instruction)
    }));
    // MD_BREAKPAD_INFO_STREAM.
    let info = stream(&dump, 0x4767_0001);
    assert_eq!(number(&dump, info), 3);
    assert_ne!(number(&dump, info + 4), thread);
    assert_eq!(number(&dump, info + 8), thread);
}

/// Windows renames no file to a name that is taken, and the original does not ask.
#[cfg(windows)]
#[test]
fn a_dump_whose_name_is_taken_keeps_its_first_one() {
    let folder = TestDir::new();
    set_personal_dir(folder.path());
    let log = CrashLog::start(NO_CAUSE);
    let write = || below_used_stack(|| write_crash_dump(log));
    assert!(write());
    let first = files(&folder, "dmp");
    assert_eq!(first.len(), 1);
    std::fs::write(&first[0], b"old").expect("the first dump");

    assert!(write());
    assert_eq!(std::fs::read(&first[0]).expect("the first dump"), b"old");
    let mut dumps = files(&folder, "dmp");
    dumps.retain(|dump| *dump != first[0]);
    assert_eq!(dumps.len(), 1);
    assert_eq!(dumps[0].file_stem().expect("a name").len(), 36);

    set_personal_dir(&folder.path().join("none"));
    assert!(!write());
}
