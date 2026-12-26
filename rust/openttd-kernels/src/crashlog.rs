/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `crashlog.h`/`.cpp`: functions to be called to log a crash. [`system`] is the handler of
//! this system (`os/unix/crashlog_unix.cpp`, `os/windows/crashlog_win.cpp`).
//!
//! # What runs in a crash
//!
//! The handler runs on the thread that crashed, over state that may be damaged. As the
//! original's, it allocates, formats, and takes the locks of the C library: none of this is
//! allowed in a signal handler, and the log cannot be written without it. Its safety is the
//! guard around each section of the log: a second crash costs that section, and the rest is
//! still written. A crash inside the allocator can hang the handler, as it can the original's.
//!
//! Rust adds four rules:
//! - No lock of Rust's standard library for which the original has no counterpart: no
//!   `println!`, no `std::env`, nothing built on first use. Text goes through [`stdio::print`]
//!   to the C runtime's `stdout`, with its buffer. Only the hook of a panic, which runs before
//!   the crash, and [`terminate`] use the standard library's error stream.
//! - No panic by construction: arithmetic on game state wraps, and nothing indexes by it with
//!   a check of its own.
//! - The handler's own state is in process-wide atomics, and the log is an allocation that is
//!   never freed, like the original's `new CrashLogUnix`.
//! - The log is reached by its raw pointer. A section borrows only the value it fills, because
//!   it may never return; what runs after it starts again from the pointer.
//!
//! # Sections
//!
//! [`STEPS`] is `MakeCrashLog` as a list, in the original's order. On Windows a guard returns
//! from a section that crashes. On Unix a handler cannot return, and Rust has no `setjmp`: the
//! inner handler itself continues with the step behind the one that crashed, and ends the
//! process after the last. Each crash moves the list forward, so the handlers nest at most
//! once for each step.
//!
//! Safety contract: the functions of this module run in the handler, one at a time, but for
//! [`initialise_crash_log`], [`init_thread`] and [`set_error_message`]. The table is bound
//! before a crash can reach the handler. Each `SAFETY` line below cites this contract.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows as system;

use crate::error_func::{abort, terminate};
use crate::fileio_func::{fio_fopen_file, personal_dir};
use crate::fileio_type::Subdirectory;
use crate::game_state::{GameState, ServiceSlot};
use crate::industrytype::NativeVec;
use crate::json::Value;
use crate::local_time::DateTime;
use crate::map_func::Map;
use crate::openttd::GameMode;
use crate::services::{ByteSpan, Services as Shared};
use crate::{gamelog, stdio, survey};
use std::ffi::c_void;
use std::panic::PanicHookInfo;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};

crate::abi::service_table! {
    fn abi_service_table;
    /// What the crash log asks of C++. Each slot runs one body of the original, on the thread
    /// that crashed. A survey slot fills the live null [`Value`] it is given.
    "OpenTTDCrashLogServices" ["crash_log"] => pub struct Services {
        /// `VideoDriver::GetInstance() == nullptr || VideoDriver::GetInstance()->HasGUI()`.
        pub has_gui: extern "C" fn() -> u8,
        /// `MakeScreenshot(SC_CRASHLOG, name)`: whether it was made; assigns
        /// `_full_screenshot_path` to the last argument, a `RustVector<uint8_t>`, on success.
        pub make_screenshot: extern "C" fn(ByteSpan, *mut c_void) -> u8,
        /// `SaveOrLoad(filename, SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) == SL_OK`, and
        /// zero for any exception.
        pub save_game: extern "C" fn(ByteSpan) -> u8,
        /// The shared table.
        pub shared: &'static Shared = &crate::test_tables::SHARED,
        /// `CrashLog::AfterCrashLogCleanup`: stop the music, sound and video drivers.
        pub stop_drivers: extern "C" fn(),
        /// `SurveyCompiler`.
        pub survey_compiler: extern "C" fn(*mut c_void),
        /// `SurveyConfiguration`.
        pub survey_configuration: extern "C" fn(*mut c_void),
        /// `SurveyLibraries`.
        pub survey_libraries: extern "C" fn(*mut c_void),
        /// `SurveyOpenTTD`.
        pub survey_openttd: extern "C" fn(*mut c_void),
        /// `SurveyRecentNews`.
        pub survey_recent_news: extern "C" fn(*mut c_void),
        /// `SurveyGameSession`.
        pub survey_session: extern "C" fn(*mut c_void),
        /// `_survey.Transmit(NetworkSurveyHandler::Reason::CRASH, true)`.
        pub transmit_survey: extern "C" fn(),
        /// Breakpad's `WriteMinidump` to the personal directory, then the dump's renaming to
        /// the given name. None in a build without Breakpad.
        pub write_crash_dump: Option<extern "C" fn(ByteSpan) -> u8>,
    }
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
fn services() -> &'static Services {
    // SAFETY: The module's contract.
    unsafe { SERVICES.table() }
}

/// `CrashLog::message`: error message coming from `FatalError(format, ...)`.
static MESSAGE: GameState<Vec<u8>> = GameState::new(Vec::new());
/// `CrashLogUnix::current` and `CrashLogWindows::current`: points to the current crash log.
static CURRENT: AtomicPtr<CrashLog> = AtomicPtr::new(null_mut());
/// `try_execute_active`, with what is active: the index of the step whose section runs, or
/// [`NO_SECTION`].
static SECTION: AtomicUsize = AtomicUsize::new(NO_SECTION);
const NO_SECTION: usize = usize::MAX;

/// The version of the schema of the JSON information.
const CRASHLOG_SURVEY_VERSION: u32 = 1;
/// What a section that crashed holds.
const CRASHED: &str = "crashed while gathering information";

/// `CrashLog`: helper class for creating crash logs.
struct CrashLog {
    /// What the system says of the crash.
    cause: system::Cause,
    survey: Value,
    crashlog_filename: Vec<u8>,
    crashdump_filename: Vec<u8>,
    savegame_filename: Vec<u8>,
    screenshot_filename: Vec<u8>,
}

impl CrashLog {
    /// Make the log of this crash and the current one.
    fn start(cause: system::Cause) -> *mut Self {
        let log = Box::into_raw(Box::new(Self {
            cause,
            survey: Value::Null,
            crashlog_filename: Vec::new(),
            crashdump_filename: Vec::new(),
            savegame_filename: Vec::new(),
            screenshot_filename: Vec::new(),
        }));
        CURRENT.store(log, Ordering::SeqCst);
        log
    }

    /// Whether a section runs.
    fn try_execute_active() -> bool {
        !CURRENT.load(Ordering::SeqCst).is_null() && SECTION.load(Ordering::SeqCst) != NO_SECTION
    }
}

/// Borrow the log for `body`, which runs no section.
#[expect(unsafe_code, reason = "a borrow of the log, which is never freed")]
fn with<R>(log: *mut CrashLog, body: impl FnOnce(&mut CrashLog) -> R) -> R {
    // SAFETY: The module's contract: a borrow whose section crashed is never used again.
    body(unsafe { &mut *log })
}

/// `survey[key]` of a value that is null or an object.
fn member<'a>(survey: &'a mut Value, key: &str) -> &'a mut Value {
    survey
        .member(key.as_bytes())
        .expect("the log's root, info and game are objects")
}

/// `fmt::print` of a text.
fn print(text: &[u8]) {
    // Nothing can report that the standard output does not take the text.
    let _ = stdio::print(stdio::stdout(), text);
}

/// `fmt::print("{}{}{}", before, value, after)`.
fn print_value(before: &str, value: &[u8], after: &str) {
    print(&[before.as_bytes(), value, after.as_bytes()].concat());
}

/// `CrashLog::CreateFileName`: create a timestamped filename, with the extension `ext` and,
/// if `with_dir`, behind the personal directory.
#[expect(unsafe_code, reason = "the static name, which only the handler uses")]
fn create_file_name(ext: &str, with_dir: bool) -> Vec<u8> {
    static CRASHNAME: GameState<String> = GameState::new(String::new());
    // SAFETY: The module's contract; the borrow ends with the function.
    let crashname = unsafe { &mut *CRASHNAME.get() };
    if crashname.is_empty() {
        *crashname = format!("crash{}", DateTime::utc().digits());
    }
    let dir = if with_dir { personal_dir() } else { b"" };
    [dir, crashname.as_bytes(), ext.as_bytes()].concat()
}

/// One step of `CrashLog::MakeCrashLog`.
enum Step {
    /// Statements that no guard protects.
    Plain(fn(*mut CrashLog)),
    /// `TryExecute(name, run)`, and what the original does with its result.
    Section {
        name: &'static str,
        run: fn(*mut CrashLog) -> bool,
        finish: fn(*mut CrashLog, bool),
    },
    /// A section of `FillCrashLog`, which fills one value of the log.
    Survey {
        name: &'static str,
        /// The member of the log that holds the value, or nothing for the log itself.
        parent: &'static str,
        /// The member to fill.
        key: &'static str,
        /// The member that says so if the section crashed.
        failed: &'static str,
        fill: fn(&mut Value),
    },
}

/// A [`Step::Survey`] whose name is also that of the member it fills.
const fn survey(parent: &'static str, name: &'static str, fill: fn(&mut Value)) -> Step {
    Step::Survey {
        name,
        parent,
        key: name,
        failed: name,
        fill,
    }
}

/// `CrashLog::MakeCrashLog`: makes the crash log, writes it to a file and then subsequently
/// tries to make a crash dump and crash savegame. It prints information like paths to the
/// console.
static STEPS: &[Step] = &[
    Step::Plain(begin_crash_log),
    survey("", "stacktrace", |survey| {
        let cause = with(CURRENT.load(Ordering::SeqCst), |log| log.cause);
        system::survey_stacktrace(cause, survey);
    }),
    survey("", "session", |survey| {
        (services().survey_session)(std::ptr::from_mut(survey).cast());
    }),
    survey("info", "os", survey::survey_os),
    survey("info", "openttd", |survey| {
        (services().survey_openttd)(std::ptr::from_mut(survey).cast());
    }),
    survey("info", "configuration", |survey| {
        (services().survey_configuration)(std::ptr::from_mut(survey).cast());
    }),
    survey("info", "font", survey::survey_font),
    survey("info", "compiler", |survey| {
        (services().survey_compiler)(std::ptr::from_mut(survey).cast());
    }),
    survey("info", "libraries", |survey| {
        (services().survey_libraries)(std::ptr::from_mut(survey).cast());
    }),
    survey("info", "plugins", survey::survey_plugins),
    Step::Plain(survey_game_companies),
    // The original's slip: it marks "libraries", and what the section filled stays.
    Step::Survey {
        name: "timers",
        parent: "game",
        key: "timers",
        failed: "libraries",
        fill: survey::survey_timers,
    },
    survey("game", "companies", |survey| {
        survey::survey_companies(survey, services().shared);
    }),
    // The original marks another member than the one it fills.
    Step::Survey {
        name: "settings",
        parent: "game",
        key: "settings_changed",
        failed: "settings",
        fill: |survey| survey::survey_settings(survey, true),
    },
    survey("game", "grfs", survey::survey_grfs),
    survey("game", "game_script", survey::survey_game_script),
    survey("game", "gamelog", survey::survey_gamelog),
    survey("game", "news", |survey| {
        (services().survey_recent_news)(std::ptr::from_mut(survey).cast());
    }),
    Step::Plain(|_| {
        print(b"Crash log generated.\n\n");
        print(b"Crash in summary:\n");
    }),
    Step::Section {
        name: "crashlog",
        run: |log| {
            print_crash_log(log);
            true
        },
        finish: |_, _| {},
    },
    Step::Plain(|_| print(b"Writing crash log to disk...\n")),
    Step::Section {
        name: "crashlog",
        run: write_crash_log,
        finish: |log, written| {
            with(log, |log| {
                if written {
                    print_value(
                        "Crash log written to ",
                        &log.crashlog_filename,
                        ". Please add this file to any bug reports.\n\n",
                    );
                } else {
                    print(b"Writing crash log failed. Please attach the output above to any bug reports.\n\n");
                    log.crashlog_filename = b"(failed to write crash log)".to_vec();
                }
            });
        },
    },
    Step::Plain(|_| print(b"Writing crash dump to disk...\n")),
    Step::Section {
        name: "crashdump",
        run: write_crash_dump,
        finish: |log, written| {
            with(log, |log| {
                if written {
                    print_value(
                        "Crash dump written to ",
                        &log.crashdump_filename,
                        ". Please add this file to any bug reports.\n\n",
                    );
                } else {
                    print(b"Writing crash dump failed.\n\n");
                    log.crashdump_filename = b"(failed to write crash dump)".to_vec();
                }
            });
        },
    },
    Step::Plain(|_| print(b"Writing crash savegame...\n")),
    Step::Section {
        name: "savegame",
        run: write_savegame,
        finish: |log, written| {
            with(log, |log| {
                if written {
                    print_value(
                        "Crash savegame written to ",
                        &log.savegame_filename,
                        ". Please add this file and the last (auto)save to any bug reports.\n\n",
                    );
                } else {
                    print(b"Writing crash savegame failed. Please attach the last (auto)save to any bug reports.\n\n");
                    log.savegame_filename = b"(failed to write crash savegame)".to_vec();
                }
            });
        },
    },
    Step::Plain(|_| print(b"Writing crash screenshot...\n")),
    Step::Section {
        name: "screenshot",
        run: write_screenshot,
        finish: |log, written| {
            with(log, |log| {
                if written {
                    print_value(
                        "Crash screenshot written to ",
                        &log.screenshot_filename,
                        ". Please add this file to any bug reports.\n\n",
                    );
                } else {
                    print(b"Writing crash screenshot failed.\n\n");
                    log.screenshot_filename = b"(failed to write crash screenshot)".to_vec();
                }
            });
        },
    },
    Step::Section {
        name: "survey",
        run: |_| {
            send_survey();
            true
        },
        finish: |_, _| {},
    },
];

impl Step {
    /// The body of the section; the value of statements without a guard is of no use.
    #[expect(unsafe_code, reason = "a borrow of the one value the section fills")]
    fn run(&self, log: *mut CrashLog) -> bool {
        match *self {
            Self::Plain(run) => {
                run(log);
                true
            }
            Self::Section { run, .. } => run(log),
            Self::Survey {
                parent, key, fill, ..
            } => {
                let value = with(log, |log| {
                    std::ptr::from_mut(member(Self::parent(log, parent), key))
                });
                // SAFETY: The module's contract: nothing else reaches the value while its
                // section runs, and nothing moves it.
                fill(unsafe { &mut *value });
                true
            }
        }
    }

    /// What follows the section, where `executed` is the result of `TryExecute`.
    fn finish(&self, log: *mut CrashLog, executed: bool) {
        match *self {
            Self::Plain(_) => {}
            Self::Section { finish, .. } => finish(log, executed),
            Self::Survey { parent, failed, .. } => {
                if !executed {
                    with(log, |log| {
                        *member(Self::parent(log, parent), failed) = CRASHED.into();
                    });
                }
            }
        }
    }

    /// The object that a survey's members are of.
    fn parent<'a>(log: &'a mut CrashLog, parent: &str) -> &'a mut Value {
        if parent.is_empty() {
            &mut log.survey
        } else {
            member(&mut log.survey, parent)
        }
    }
}

/// Run the steps from the one at `first`.
fn run_steps(log: *mut CrashLog, first: usize) {
    for (index, step) in STEPS.iter().enumerate().skip(first) {
        if let Step::Plain(run) = step {
            run(log);
            continue;
        }
        SECTION.store(index, Ordering::SeqCst);
        let executed = system::try_execute(|| step.run(log));
        SECTION.store(NO_SECTION, Ordering::SeqCst);
        step.finish(log, executed);
    }
}

/// Say that the running section crashed.
fn print_crashed_section() {
    if let Some(Step::Section { name, .. } | Step::Survey { name, .. }) =
        STEPS.get(SECTION.load(Ordering::SeqCst))
    {
        print_value(
            "Something went wrong when attempting to fill ",
            name.as_bytes(),
            " section of the crash log.\n",
        );
    }
}

/// `CrashLog::MakeCrashLog`, whose body is [`STEPS`].
fn make_crash_log(log: *mut CrashLog) {
    /* Don't keep looping logging crashes. */
    static CRASHLOGGED: AtomicBool = AtomicBool::new(false);
    if CRASHLOGGED.swap(true, Ordering::SeqCst) {
        return;
    }
    run_steps(log, 0);
}

/// The start of `CrashLog::FillCrashLog`.
#[expect(unsafe_code, reason = "the static message")]
fn begin_crash_log(log: *mut CrashLog) {
    print(b"Crash encountered, generating crash log...\n");
    with(log, |log| {
        /* Reminder: this JSON is read in an automated fashion.
         * If any structural changes are applied, please bump the version. */
        log.survey.set("schema", CRASHLOG_SURVEY_VERSION.into());
        let date = format!("{} (UTC)", DateTime::utc().date_and_time());
        log.survey.set("date", date.into());

        let crash = member(&mut log.survey, "crash");
        // SAFETY: The module's contract; the borrow ends with the statement.
        let message = std::mem::take(unsafe { &mut *MESSAGE.get() });
        /* If no internal reason was logged, it must be a crash. */
        if message.is_empty() {
            system::survey_crash(log.cause, crash);
        } else {
            crash.set("reason", Value::String(message));
        }
    });
}

/// The companies of `CrashLog::FillCrashLog`.
fn survey_game_companies(log: *mut CrashLog) {
    with(log, |log| {
        let game = member(&mut log.survey, "game");
        let local_company = (services().shared.local_company)();
        game.set("local_company", u32::from(local_company).into());
        let current_company = crate::company_func::current_company().base();
        game.set("current_company", u32::from(current_company).into());
    });
}

/// `CrashLog::PrintCrashLog`.
#[expect(unsafe_code, reason = "a borrow of the log, which is never freed")]
fn print_crash_log(log: *mut CrashLog) {
    // SAFETY: The module's contract: nothing changes the log while this section runs.
    let survey = unsafe { &(*log).survey };

    print(b"  OpenTTD version:\n");
    let version = survey.at("info").at("openttd").at("version");
    print_value("    Version: ", version.at("revision").string(), "\n");
    print_value("    Hash: ", version.at("hash").string(), "\n");
    print_value("    NewGRF ver: ", version.at("newgrf").string(), "\n");
    print_value("    Content ver: ", version.at("content").string(), "\n");
    print(b"\n");

    print(b"  Crash:\n");
    print_value(
        "    Reason: ",
        survey.at("crash").at("reason").string(),
        "\n",
    );
    print(b"\n");

    print(b"  Stacktrace:\n");
    for line in survey.at("stacktrace").iter() {
        print_value("    ", line.string(), "\n");
    }
    print(b"\n");
}

/// `CrashLog::WriteCrashLog`: write the crash log to a file. The filename will be written to
/// `crashlog_filename`. Returns true when the crash log was successfully written.
fn write_crash_log(log: *mut CrashLog) -> bool {
    with(log, |log| {
        log.crashlog_filename = create_file_name(".json.log", true);

        let filename = &log.crashlog_filename;
        let Some(mut file) = fio_fopen_file(filename, b"w", Subdirectory::NO_DIRECTORY, None)
        else {
            return false;
        };

        let survey_json = dump(&log.survey);
        file.write(&survey_json) == survey_json.len()
    })
}

/// `survey.Dump(4)`, whose exception nothing catches.
fn dump(survey: &Value) -> Vec<u8> {
    survey
        .dump(4)
        .unwrap_or_else(|error| terminate(&error.to_string()))
}

/// `CrashLog::WriteCrashDump`: write the (crash) dump to a file. Sets `crashdump_filename` when
/// there is a successful return. Returns true iff the crashdump was successfully created.
fn write_crash_dump(log: *mut CrashLog) -> bool {
    let Some(write) = services().write_crash_dump else {
        print(b"No method to create a crash.dmp available.\n");
        return false;
    };
    let filename = create_file_name(".dmp", true);
    let written = write(ByteSpan::of(&filename)) != 0;
    with(log, |log| log.crashdump_filename = filename);
    written
}

/// `CrashLog::WriteSavegame`: write the (crash) savegame to a file. The filename will be written
/// to `savegame_filename`. Returns true when the crash save was successfully made.
fn write_savegame(log: *mut CrashLog) -> bool {
    /* If the map doesn't exist, saving will fail too. If the map got
     * initialised, there is a big chance the rest is initialised too. */
    if !Map::is_initialized(services().shared) {
        return false;
    }

    gamelog::emergency();

    let filename = create_file_name(".sav", true);
    with(log, |log| log.savegame_filename.clone_from(&filename));

    /* Don't do a threaded saveload. */
    (services().save_game)(ByteSpan::of(&filename)) != 0
}

/// `CrashLog::WriteScreenshot`: write the (crash) screenshot to a file. The filename will be
/// written to `screenshot_filename`. Returns whether the crash screenshot could be made.
fn write_screenshot(log: *mut CrashLog) -> bool {
    /* Don't draw when we have invalid screen size */
    let screen = crate::gfx_func::screen::screen();
    if screen.width < 1 || screen.height < 1 || screen.dst_ptr.is_null() {
        return false;
    }

    let filename = create_file_name("", false);
    let mut path = NativeVec::<u8>::new();
    let res = (services().make_screenshot)(ByteSpan::of(&filename), (&raw mut path).cast()) != 0;
    if res {
        with(log, |log| log.screenshot_filename = path.to_vec());
    }
    res
}

/// `CrashLog::SendSurvey`: send the survey result, noting it was a crash.
fn send_survey() {
    if crate::session::game_mode() == GameMode::GM_NORMAL {
        (services().transmit_survey)();
    }
}

/// `CrashLog::AfterCrashLogCleanup`: try to close the sound/video stuff so it doesn't keep
/// lingering around incorrect video states or so, e.g. keeping dpmi disabled.
fn after_crash_log_cleanup() {
    (services().stop_drivers)();
}

/// `CrashLog::SetErrorMessage`: sets a message for the error message handler.
#[expect(unsafe_code, reason = "a store to the static message")]
fn set_error_message(message: Vec<u8>) {
    // SAFETY: As in the original, the thread that ends the game is alone in setting it.
    unsafe { *MESSAGE.get() = message };
}

/// The reason in the log of a crash by a panic.
fn panic_message(info: &PanicHookInfo<'_>) -> String {
    let text = info.payload_as_str().unwrap_or("of another type");
    match info.location() {
        Some(place) => format!("Panic at {}:{}: {text}", place.file(), place.line()),
        None => format!("Panic: {text}"),
    }
}

/// Make every panic a crash that the handler logs. Rust's own runtime would end the process
/// without the text in the log and, on Windows, without a log at all.
#[expect(unsafe_code, reason = "a load of the static message")]
fn hook_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        // SAFETY: As for `set_error_message`; the borrow ends with the statement.
        if unsafe { &*MESSAGE.get() }.is_empty() {
            set_error_message(panic_message(info).into_bytes());
        }
        abort()
    }));
}

/// `CrashLog::InitialiseCrashLog`: initialiser for crash logs; do the appropriate things so
/// crashes are handled by our crash handler instead of returning straight to the OS.
fn initialise_crash_log(services: &'static Services) {
    SERVICES.exchange(services);
    hook_panics();
    system::initialise_crash_log();
}

/// `CrashLog::InitThread`: prepare crash log handler for a newly started thread.
pub(crate) fn init_thread() {
    system::init_thread();
}

/// [`initialise_crash_log`], which `main` calls first.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_crash_log_initialise(services: &'static Services) {
    initialise_crash_log(services);
}

/// [`init_thread`], for the threads that C++ starts.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_crash_log_init_thread() {
    init_thread();
}

/// [`set_error_message`].
///
/// # Safety
/// `message` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_crash_log_set_error_message(message: ByteSpan) {
    // SAFETY: This function's contract.
    set_error_message(unsafe { message.bytes() }.to_vec());
}

#[cfg(test)]
mod tests;
