/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Playing music via an external player (`music/extmidi.cpp`).
//!
//! # Contract
//!
//! The main thread starts the driver, and the game's side plays its songs, one call at a time. A
//! crash stops it on the thread that crashed, whatever another thread or the same one does here
//! meanwhile. So [`MusicDriver::stop`] neither waits for a lock nor frees memory, and no lock is
//! held while the driver waits for the player to end.

use crate::base_media_music::MusicSongInfo;
use crate::debug::debug;
use crate::driver::{DriverFactory, DriverType, active_driver_name, get_driver_param};
use crate::fileio_func::error_message;
use crate::game_state::GameState;
use crate::midifile::reader::get_smf_file;
use crate::music_driver::MusicDriver;
use crate::stdio::c_string;
use std::ffi::{CStr, CString, c_char, c_int};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// `EXTERNAL_PLAYER`: the default external midi player.
const EXTERNAL_PLAYER: &[u8] = b"timidity";

/// The command of the player and its arguments. There is always one, if an empty one.
static COMMAND_TOKENS: GameState<Vec<CString>> = GameState::new(Vec::new());
/// The file that is to be played next, or empty.
static SONG: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// The process of the player, or -1.
static PID: AtomicI32 = AtomicI32::new(0);

/// The lock of [`SONG`]. A panic aborts, so it is never poisoned.
fn lock_song() -> MutexGuard<'static, Vec<u8>> {
    SONG.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `MusicDriver_ExtMidi`.
struct MusicDriverExtMidi;

/// `FMusicDriver_ExtMidi`: factory for the midi player that uses external players.
pub(crate) fn factory() -> DriverFactory {
    crate::music_driver::factory(3, "extmidi", "External MIDI Driver", &MusicDriverExtMidi)
}

impl MusicDriver for MusicDriverExtMidi {
    fn start(&self, parm: &[&[u8]]) -> Result<(), &'static str> {
        if [DriverType::DT_VIDEO, DriverType::DT_SOUND]
            .into_iter()
            .any(|r#type| active_driver_name(r#type) == Some(b"allegro"))
        {
            return Err("the extmidi driver does not work when Allegro is loaded.");
        }

        let command = get_driver_param(parm, b"cmd").filter(|command| !command.is_empty());
        let command = command.unwrap_or(EXTERNAL_PLAYER);
        COMMAND_TOKENS.put(command.split(|&c| c == b' ').map(c_string).collect());

        lock_song().clear();
        PID.store(-1, Ordering::Relaxed);
        Ok(())
    }

    fn stop(&self) {
        // A thread that holds the lock crashed or lost the race to a crash: no song follows.
        if let Ok(mut song) = SONG.try_lock() {
            song.clear();
        }
        do_stop();
    }

    fn play_song(&self, song: &MusicSongInfo) {
        if let Some(filename) = get_smf_file(song) {
            *lock_song() = filename;
            do_stop();
        }
    }

    fn stop_song(&self) {
        lock_song().clear();
        do_stop();
    }

    fn is_song_playing(&self) -> bool {
        let pid = PID.load(Ordering::Relaxed);
        if pid != -1 && has_ended(pid) {
            PID.store(-1, Ordering::Relaxed);
        }
        if PID.load(Ordering::Relaxed) == -1 {
            let song = std::mem::take(&mut *lock_song());
            if !song.is_empty() {
                do_play(&song);
            }
        }
        PID.load(Ordering::Relaxed) != -1
    }

    fn set_volume(&self, _: u8) {
        debug!(driver, 1, "extmidi: set volume not implemented");
    }
}

/// `waitpid(pid, nullptr, WNOHANG) == pid`: whether the player has ended, which this notes once.
#[expect(unsafe_code, reason = "a system call without memory of ours")]
fn has_ended(pid: c_int) -> bool {
    // SAFETY: The call takes any process and no place for a status.
    unsafe { libc::waitpid(pid, null_mut(), libc::WNOHANG) == pid }
}

/// `MusicDriver_ExtMidi::DoPlay`: start the player with the file `song`.
#[expect(unsafe_code, reason = "forks and reads the driver's state")]
fn do_play(song: &[u8]) {
    let song = c_string(song);
    // SAFETY: The module's contract: only the start of the driver changes the tokens.
    let command_tokens = unsafe { &*COMMAND_TOKENS.get() };
    /* The original lists the parameters in the child. The game has other threads, one of which may
     * hold the allocator's lock at the fork, so here the child gets the list ready. */
    let tokens = command_tokens.iter().map(CString::as_c_str);
    let parameters: Vec<*const c_char> = tokens
        .chain([song.as_c_str()])
        .map(CStr::as_ptr)
        .chain([null()])
        .collect();

    // SAFETY: The child calls only functions that are safe after a fork, and never returns.
    let pid = unsafe { libc::fork() };
    match pid {
        // SAFETY: This is the child, and the list ends with a null pointer behind live strings.
        0 => unsafe { run_player(&parameters) },
        -1 => debug!(
            driver,
            0,
            "extmidi: couldn't fork: {}",
            error_message(&std::io::Error::last_os_error())
        ),
        _ => {}
    }
    PID.store(pid, Ordering::Relaxed);
}

/// The child of the fork: become the player, without the game's input and output.
///
/// # Safety
/// This is a child process of one thread, and `parameters` holds terminated strings and a null
/// pointer after them.
#[expect(unsafe_code, reason = "system calls between fork and exec")]
unsafe fn run_player(parameters: &[*const c_char]) -> ! {
    // SAFETY: This function's contract.
    unsafe {
        libc::close(0);
        let d = libc::open(c"/dev/null".as_ptr(), libc::O_RDONLY);
        if d != -1 && libc::dup2(d, 1) != -1 && libc::dup2(d, 2) != -1 {
            libc::execvp(parameters[0], parameters.as_ptr());
        }
        libc::_exit(1);
    }
}

/// `KillWait`: try to end child process with kill/waitpid for up to 1 second. `pid` is the process
/// ID to end and `signal` the signal type to send. Returns true if the process has been ended.
fn kill_wait(pid: c_int, signal: c_int) -> bool {
    /* First try to stop for about a second;
     * 1 seconds = 1000 milliseconds, 50 ms per cycle => 20 cycles. */
    for _ in 0..20 {
        kill(pid, signal);
        if has_ended(pid) {
            /* It has shut down, so we are done */
            PID.store(-1, Ordering::Relaxed);
            return true;
        }
        /* Wait 50 milliseconds. */
        std::thread::sleep(Duration::from_millis(50));
    }

    false
}

/// `kill(pid, signal)`.
#[expect(unsafe_code, reason = "a system call without memory of ours")]
fn kill(pid: c_int, signal: c_int) {
    // SAFETY: The call takes any process and any signal.
    unsafe { libc::kill(pid, signal) };
}

/// `MusicDriver_ExtMidi::DoStop`.
#[expect(unsafe_code, reason = "a system call without memory of ours")]
fn do_stop() {
    let pid = PID.load(Ordering::Relaxed);
    if pid <= 0 {
        return;
    }

    if kill_wait(pid, libc::SIGINT) {
        return;
    }

    if kill_wait(pid, libc::SIGTERM) {
        return;
    }

    debug!(
        driver,
        0, "extmidi: gracefully stopping failed, trying the hard way"
    );
    /* Gracefully stopping failed. Do it the hard way
     * and wait till the process finally died. */
    kill(pid, libc::SIGKILL);
    // SAFETY: As in `has_ended`.
    unsafe { libc::waitpid(pid, null_mut(), 0) };
    PID.store(-1, Ordering::Relaxed);
}
