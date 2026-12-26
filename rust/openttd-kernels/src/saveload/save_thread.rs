/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The end of a save, from `saveload.cpp`: compressing and writing the savegame, on the thread
//! `ottd:savegame` if possible, or on the caller.
//!
//! The thread owns its [`Job`] and touches no game state but the exit flag, which is atomic. It
//! drops the job before it publishes the [`Outcome`], from which the main side finishes the save
//! under the game-state mutex. No lock is held over a join.
#![deny(unsafe_code)]

use super::saveload_filter::{SaveFilter, SaveLoadError, SaveLoadFormat};
use super::{Dump, SaveLoadVersion};
use crate::game_state::GameState;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, TryLockError};
use std::thread::{JoinHandle, ThreadId};

/// What is left of a save once the game is in memory.
pub(super) struct Job {
    /// What `_sl.dumper` holds.
    pub(super) dump: Dump,
    /// `_sl.sf`: filter to write the savegame to.
    pub(super) writer: Box<dyn SaveFilter>,
    /// The savegame format, and its compression level.
    pub(super) format: (&'static SaveLoadFormat, u8),
    /// `_exit_game`.
    pub(super) exit_game: extern "C" fn() -> bool,
}

impl Job {
    /// `SaveFileToDisk` to its `ClearSaveLoadState`: we have written our stuff to memory, now
    /// write it to file!
    pub(super) fn run(self) -> Result<(), SaveLoadError> {
        let Self {
            dump, mut writer, ..
        } = self;
        let (format, compression) = self.format;
        let init_write = format.init_write.expect("GetSavegameFormat's is writeable");
        let version = u32::from(SaveLoadVersion::SAVEGAME_VERSION.0) << 16;
        let mut hdr = [0; 8];
        hdr[..4].copy_from_slice(&format.tag);
        hdr[4..].copy_from_slice(&version.to_be_bytes());
        writer.write(&hdr)?;

        let mut writer = init_write(writer, compression)?;
        dump.flush(&mut *writer)
    }
}

/// How a threaded save ended.
pub(super) struct Outcome {
    /// Whether the savegame is written.
    pub(super) result: Result<(), SaveLoadError>,
    /// `_exit_game` when it ended.
    pub(super) exiting: bool,
}

/// `_save_thread`, with where the thread publishes its outcome.
struct SaveThread {
    thread: JoinHandle<()>,
    outcome: Arc<OnceLock<Outcome>>,
}

/// The thread we're using to compress and write a savegame.
static SAVE_THREAD: GameState<Option<SaveThread>> = GameState::new(None);

/// The identity of the thread in [`SAVE_THREAD`], which that thread sets before it does anything
/// else and the main side clears after the join. It stands apart from the handle, so that the
/// thread itself can ask in its crash handler. The lock is held for one store or read alone.
static SAVE_THREAD_ID: Mutex<Option<ThreadId>> = Mutex::new(None);

fn set_save_thread_id(id: Option<ThreadId>) {
    *SAVE_THREAD_ID
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = id;
}

/// Whether the caller is the save thread, which then crashed: only its crash handler can ask. It
/// must not wait for itself, and it holds no game-state mutex.
pub(super) fn on_save_thread() -> bool {
    // A crash handler must not wait for a lock.
    let id = match SAVE_THREAD_ID.try_lock() {
        Ok(id) => *id,
        Err(TryLockError::Poisoned(id)) => *id.into_inner(),
        Err(TryLockError::WouldBlock) => None,
    };
    id.is_some_and(|id| id == std::thread::current().id())
}

/// Starts a thread of a name with a body, or returns `None` and drops the body.
pub(super) type Start = fn(&'static str, Box<dyn FnOnce() + Send>) -> Option<JoinHandle<()>>;

/// Run `job` on a new thread, which `start` starts. If the system starts none, the job comes back
/// for the caller to run.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(super) fn start_save_thread(job: Job, start: Start) -> Result<(), Job> {
    // A refused thread drops its body, so the body only shares the job until it runs.
    let slot = Arc::new(Mutex::new(Some(job)));
    let outcome = Arc::new(OnceLock::new());
    let take =
        |slot: &Mutex<Option<Job>>| slot.lock().unwrap_or_else(PoisonError::into_inner).take();
    let body = {
        let (slot, outcome) = (Arc::clone(&slot), Arc::clone(&outcome));
        move || {
            set_save_thread_id(Some(std::thread::current().id()));
            let job = take(&slot).expect("a thread that runs has its job");
            let exit_game = job.exit_game;
            let result = job.run();
            let exiting = exit_game();
            // Nothing else sets the outcome.
            let _ = outcome.set(Outcome { result, exiting });
        }
    };
    match start("ottd:savegame", Box::new(body)) {
        Some(thread) => {
            // SAFETY: The module's contract: the main side alone uses the global, under the
            // game-state mutex.
            unsafe { *SAVE_THREAD.get() = Some(SaveThread { thread, outcome }) };
            Ok(())
        }
        None => Err(take(&slot).expect("a refused thread leaves the job")),
    }
}

/// `_save_thread.joinable()`, and if `ended` also whether the thread has published its outcome:
/// then take the record.
#[expect(unsafe_code, reason = "accesses of the serialized global")]
fn take_save_thread(ended: bool) -> Option<SaveThread> {
    // SAFETY: As in `start_save_thread`; the borrow ends with the function.
    let save_thread = unsafe { &mut *SAVE_THREAD.get() };
    save_thread.take_if(|save_thread| !ended || save_thread.outcome.get().is_some())
}

/// `_save_thread.join()`.
fn join(thread: JoinHandle<()>) {
    thread.join().expect("the save thread does not unwind");
    set_save_thread_id(None);
}

/// `ProcessAsyncSaveFinish`: once the save thread has ended its save, `finish` the save with its
/// outcome and join the thread.
pub(super) fn process_save_thread(finish: impl FnOnce(&Outcome)) {
    let Some(SaveThread { thread, outcome }) = take_save_thread(true) else {
        return;
    };
    if let Some(outcome) = outcome.get() {
        finish(outcome);
    }
    join(thread);
}

/// `WaitTillSaved`: wait until the save thread, if any, has ended, and `finish` the save with its
/// outcome.
pub(super) fn wait_for_save_thread(finish: impl FnOnce(&Outcome)) {
    let Some(SaveThread { thread, outcome }) = take_save_thread(false) else {
        return;
    };
    join(thread);

    /* Make sure every other state is handled properly as well. */
    if let Some(outcome) = outcome.get() {
        finish(outcome);
    }
}
