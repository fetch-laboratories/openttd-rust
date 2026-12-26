/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The end of a save, on its thread and on the caller, and the names of automatic saves.
#![deny(unsafe_code)]

use super::*;
use crate::control_codes::SCC_RAW_STRING_POINTER;
use crate::news_func::testing::{self as news, Param};
use crate::table::strings::STR_JUST_RAW_STRING;
use crate::window_func::testing::{self as windows, Effect};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;

/// What a [`Writer`] was given: each write with its thread, and a `None` for the finish.
type Written = Arc<Mutex<Vec<(ThreadId, Option<Vec<u8>>)>>>;

/// What runs in place of the first write.
type Hook = Box<dyn FnOnce() -> Result<(), SaveLoadError> + Send>;

/// A debug line: its category, level and text.
type Line = (String, i32, Vec<u8>);

/// A filter that records what it gets, or runs `hook` in place of the first write.
struct Writer {
    written: Written,
    hook: Option<Hook>,
}

impl SaveFilter for Writer {
    fn write(&mut self, buf: &[u8]) -> Result<(), SaveLoadError> {
        if let Some(hook) = self.hook.take() {
            return hook();
        }
        let write = (std::thread::current().id(), Some(buf.to_vec()));
        self.written.lock().unwrap().push(write);
        Ok(())
    }

    fn finish(&mut self) -> Result<(), SaveLoadError> {
        let finish = (std::thread::current().id(), None);
        self.written.lock().unwrap().push(finish);
        Ok(())
    }
}

extern "C" fn playing() -> bool {
    false
}
extern "C" fn exiting() -> bool {
    true
}

/// A save of the bytes 1, 2, 3 in the format `none` that runs `hook` at its first write.
fn job(hook: Option<Hook>, exit_game: extern "C" fn() -> bool) -> (Job, Written) {
    dumper_open();
    for byte in 1..=3 {
        super::super::write_byte(byte);
    }
    let written = Written::default();
    let writer = Writer {
        written: Arc::clone(&written),
        hook,
    };
    let job = Job {
        dump: dumper_take(),
        writer: Box::new(writer),
        format: get_savegame_format(b"none"),
        exit_game,
    };
    (job, written)
}

/// Bind the tables that the end of a save reaches, start one, and forget the effects of that.
fn start_saving() {
    let shared = crate::services::fixture();
    crate::services_assert::bind_test_services(&shared, false);
    crate::gfx_func::cursor::set_test_cursor();
    windows::take();
    let text = crate::language::testing::code(SCC_RAW_STRING_POINTER);
    crate::language::testing::install_strings(&[
        (STR_JUST_RAW_STRING, text),
        (
            STR_ERROR_GAME_SAVE_FAILED,
            "\u{E09D}Game save failed: ".into(),
        ),
        (
            STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE,
            "File not writeable".into(),
        ),
    ]);
    shared_state_saves();
    save_file_start();
    take();
}

/// The codec's action is a save.
fn shared_state_saves() {
    shared(|s| s.action = SaveLoadAction::SLA_SAVE.0);
}

/// The windows' effects, the news' effects and the debug lines since the last call.
fn take() -> (Vec<Effect>, Vec<news::Effect>, Vec<Line>) {
    (windows::take(), news::take(), crate::debug::tests::take())
}

/// `InvalidateWindowData(WC_STATUS_BAR, 0, SBI_SAVELOAD_FINISH)`.
fn finished() -> Effect {
    Effect::InvalidateWindowData(
        WindowClass::WC_STATUS_BAR,
        WindowNumber::from_base(0),
        i32::from(StatusBarInvalidate::SBI_SAVELOAD_FINISH.to_underlying()),
        false,
    )
}

/// `ShowErrorMessage` of a save to a file that is not writeable.
fn not_writeable_window() -> news::Effect {
    news::error_message(
        news::encoded(STR_ERROR_GAME_SAVE_FAILED.base(), &[]),
        news::encoded(
            STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE.base(),
            &[Param::S(b"")],
        ),
        WarningLevel::WL_ERROR.to_underlying(),
    )
}

/// The debug line of the same.
fn not_writeable_line() -> Line {
    let line = b"Game save failed: File not writeable".to_vec();
    ("sl".to_owned(), 0, line)
}

/// A hook that waits for the test's word and then fails with `string`.
fn fail_on_word(string: StringID) -> (Sender<()>, Option<Hook>) {
    let (sender, receiver): (Sender<()>, Receiver<()>) = channel();
    let hook = move || {
        receiver.recv().expect("the test gives the word");
        Err(SaveLoadError::new(string, ""))
    };
    (sender, Some(Box::new(hook)))
}

/// A thread that the system refuses drops its body; the save then runs on the caller, whole.
#[test]
fn a_refused_thread_leaves_the_save_to_the_caller() {
    start_saving();
    let (job, written) = job(None, playing);
    let refuse: Start = |_, body| {
        drop(body);
        None
    };
    assert_eq!(write_save(job, Some(refuse)), SaveOrLoadResult::SL_OK);

    let me = std::thread::current().id();
    let header = [*b"OTTN", (362_u32 << 16).to_be_bytes()].concat();
    assert_eq!(
        *written.lock().unwrap(),
        [(me, Some(header)), (me, Some(vec![1, 2, 3])), (me, None)]
    );
    let line = b"Cannot create savegame thread, reverting to single-threaded mode...".to_vec();
    assert_eq!(
        take(),
        (vec![finished()], vec![], vec![("sl".to_owned(), 1, line)])
    );
    assert!(!save_in_progress());
}

/// A client that leaves cancels the save without a word. Any other failure is told to the player
/// once the main side takes the outcome, and not before.
#[test]
fn a_threaded_failure_shows_when_its_outcome_is_taken() {
    start_saving();
    let (word, hook) = fail_on_word(STR_NETWORK_ERROR_LOSTCONNECTION);
    let (lost, _) = job(hook, playing);
    assert_eq!(
        write_save(lost, Some(START_THREAD)),
        SaveOrLoadResult::SL_OK
    );
    word.send(()).expect("the thread waits");
    assert_eq!(wait_till_saved(), Ok(()));
    assert_eq!(take(), (vec![finished()], vec![], vec![]));
    assert!(!save_in_progress());

    save_file_start();
    take();
    let (word, hook) = fail_on_word(STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE);
    let (failed, _) = job(hook, playing);
    assert_eq!(
        write_save(failed, Some(START_THREAD)),
        SaveOrLoadResult::SL_OK
    );
    process_async_save_finish();
    assert_eq!(take(), (vec![], vec![], vec![]));
    word.send(()).expect("the thread waits");
    while save_in_progress() {
        std::thread::yield_now();
        process_async_save_finish();
    }
    assert_eq!(
        take(),
        (
            vec![finished()],
            vec![not_writeable_window()],
            vec![not_writeable_line()]
        )
    );
}

/// The window reads the codec's action when it opens: after a load has begun, it says that
/// loading failed.
#[test]
fn a_late_window_names_the_action_of_its_time() {
    start_saving();
    let (word, hook) = fail_on_word(STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE);
    let (failed, _) = job(hook, playing);
    write_save(failed, Some(START_THREAD));
    shared(|s| s.action = SaveLoadAction::SLA_LOAD.0);
    word.send(()).expect("the thread waits");
    assert_eq!(wait_till_saved(), Ok(()));
    let title = news::encoded(STR_ERROR_GAME_LOAD_FAILED.base(), &[]);
    let (_, shown, _) = take();
    assert!(
        matches!(&*shown, [news::Effect::ShowErrorMessage { summary_msg, .. }] if *summary_msg == title),
        "{shown:?}"
    );
}

/// A failure while the game exits prints its line, and neither finish procedure runs.
#[test]
fn a_failure_at_exit_leaves_the_save_in_progress() {
    start_saving();
    let (word, hook) = fail_on_word(STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE);
    let (job, _) = job(hook, exiting);
    write_save(job, Some(START_THREAD));
    word.send(()).expect("the thread waits");
    assert_eq!(wait_till_saved(), Ok(()));
    assert_eq!(take(), (vec![], vec![], vec![not_writeable_line()]));
    assert!(save_in_progress());
}

/// The crash handler of the save thread wants an emergency save. The thread cannot wait for
/// itself, so both entries fail at once, also while the main side waits for the thread.
#[test]
fn the_save_thread_does_not_wait_for_itself() {
    start_saving();
    let (word, receiver) = channel();
    let (answers, answered) = channel();
    let hook = move || {
        receiver.recv().expect("the test gives the word");
        // The main side goes into its wait. It has no way to tell from there.
        std::thread::sleep(std::time::Duration::from_millis(50));
        let save = save_game(b"crash.sav", Subdirectory::NO_DIRECTORY, false);
        let answer = (wait_till_saved(), save);
        answers.send(answer).expect("the test reads");
        Ok(())
    };
    let (job, _) = job(Some(Box::new(hook)), playing);
    write_save(job, Some(START_THREAD));
    word.send(()).expect("the thread waits");
    assert_eq!(wait_till_saved(), Ok(()));
    assert_eq!(
        answered.try_recv(),
        Ok((Err(OnSaveThread), SaveOrLoadResult::SL_ERROR))
    );
    // The identity goes with the thread.
    assert!(!save_thread::on_save_thread());
}

/// An autosave rotates its number; `keep_all_autosave` takes the game's default name instead,
/// without the characters that a file name cannot have.
#[test]
fn an_automatic_save_has_a_number_or_the_default_name() {
    start_saving();
    save_file_done();
    crate::language::testing::install_strings(&[(
        STR_SAVEGAME_NAME_SPECTATOR,
        b"Spectator: 1/2".to_vec(),
    )]);
    crate::saveload::test_codec::bind_control(&crate::services::fixture());
    let mut counter = FiosNumberedSaveName {
        prefix: NativeVec::from_vec(b"autosave".to_vec()),
        number: 3,
    };
    let gui = &settings_client().gui;
    gui.max_num_autosaves.set(5);
    crate::debug::tests::take();
    crate::debug::set_debug_string(b"sl=2", |_| panic!("the level parses"));
    let mut name = |keep_all: bool| {
        gui.keep_all_autosave.set(keep_all);
        do_auto_or_netsave(&mut counter);
        let (_, _, lines) = take();
        lines
            .into_iter()
            .map(|(_, _, line)| line)
            .find(|line| line.starts_with(b"Autosaving"))
    };
    let line = |name: &str| Some(format!("Autosaving to '{name}'").into_bytes());
    assert_eq!(name(false), line("autosave4.sav"));
    assert_eq!(name(false), line("autosave0.sav"));
    assert_eq!(name(true), line("Spectator_ 1_2-autosave.sav"));
}
