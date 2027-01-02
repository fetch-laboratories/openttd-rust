/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Env-gated lifecycle hooks for `network-protocol-loopback`, `admin-protocol`, and
//! `simulate --threaded`:
//! - `OPENTTD_NET_LOG_THREADS=1`: logs `THREAD506 started <name>` after `pthread_setname_np`.
//! - `OPENTTD_NET_HOLD_SAVE_DIR=<dir>`: holds `"ottd:savegame"` when `<dir>/hold-save` exists
//!   until `<dir>/save-<n>-release` receives `"release\n"`, and logs `NET574 save awaited` when
//!   `pthread_join` awaits that exact held save thread.
//! - `OPENTTD_NET_HOLD_TICKS_DIR=<dir>`: arms from already-flushed
//!   `<dir>/save/autosave/commands-out.log` (`"Game unpaused"`) at the first stderr `SendSync` of
//!   each candidate frame while `<dir>/hold-ticks` exists, then holds on live frames 4 and 9 via
//!   `<dir>/tick-<1|2>-release`.
//! - `OPENTTD_NET_CLIENT_SYNC_LOG=1`: emits `NET574 synced <F>` after `Receive_SERVER_SYNC` and
//!   `NET574 confirmed <F>` only after the complete trailing `SERVER_MOVE` probe (ordered behind
//!   `FRAME(F+1)` on the TCP stream) has been handled on the game thread and its `GameLoop()`
//!   turn reaches the next `select()`.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

use crate::{stop, write_stderr};

/// Live frames after unpause before hold #1 (`HOLD_TICK`) and between holds (`SECOND_HOLD`).
/// `SECOND_HOLD = 5` flushes four complete frames (`H+1..H+4`) before hold #2 pauses `H+5`,
/// fitting both a first sync attempt (`H+1` + probe `H+2`) and a full split-read retry
/// (`H+3` + probe `H+4`) inside the flushed window.
const HOLD_TICK: u32 = 4;
const SECOND_HOLD: u32 = 5;
/// Synthetic no-op `PACKET_SERVER_MOVE` client-ID base appended right after `FRAME(F+1)` by
/// `tools/simulation/network_proxy.py` (`0x5740_0000 | (F & 0xFFFF)`, `company_id=255`).
const SYNC_PROBE_CLIENT_BASE: u32 = 0x5740_0000;
const SYNC_PROBE_TAG_MASK: u32 = 0xFFFF;

static LOG_THREADS: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("OPENTTD_NET_LOG_THREADS").is_some_and(|v| v == "1"));

static HOLD_SAVE_DIR: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let path = std::env::var_os("OPENTTD_NET_HOLD_SAVE_DIR")?;
    (!path.is_empty()).then(|| PathBuf::from(path))
});

static HOLD_TICKS_DIR: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let path = std::env::var_os("OPENTTD_NET_HOLD_TICKS_DIR")?;
    (!path.is_empty()).then(|| PathBuf::from(path))
});

static CLIENT_SYNC_LOG: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("OPENTTD_NET_CLIENT_SYNC_LOG").is_some_and(|v| v == "1"));

static HELD_SAVES: AtomicU32 = AtomicU32::new(0);
static HELD_SAVE_THREAD: AtomicU64 = AtomicU64::new(0);

/// Whether any `fwrite` observer (`OPENTTD_NET_HOLD_TICKS_DIR` or `OPENTTD_NET_CLIENT_SYNC_LOG`)
/// is active for this process.
pub(crate) fn observes_fwrite() -> bool {
    HOLD_TICKS_DIR.is_some() || *CLIENT_SYNC_LOG
}

/// Whether `OPENTTD_NET_CLIENT_SYNC_LOG=1` is active for this process.
pub(crate) fn client_sync_enabled() -> bool {
    *CLIENT_SYNC_LOG
}

/// Block until `fifo` delivers the line `"release\n"`, aborting on EOF or wrong input.
pub(crate) fn await_release(fifo: &Path) {
    let Ok(file) = File::open(fifo) else {
        stop(&format!("failed to open release FIFO {}", fifo.display()));
    };
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(n) if n > 0 && line.trim_end_matches(['\r', '\n']) == "release" => {}
        _ => stop(&format!("invalid release line from {}", fifo.display())),
    }
}

/// Format `THREAD506 started <name>\n` into a stack buffer (pthread names are at most 15 bytes).
fn write_thread_started(name: &[u8]) {
    const PREFIX: &[u8] = b"THREAD506 started ";
    let mut buf = [0_u8; 64];
    let clamped = name.len().min(buf.len() - PREFIX.len() - 1);
    buf[..PREFIX.len()].copy_from_slice(PREFIX);
    buf[PREFIX.len()..PREFIX.len() + clamped].copy_from_slice(&name[..clamped]);
    buf[PREFIX.len() + clamped] = b'\n';
    write_stderr(&buf[..=(PREFIX.len() + clamped)]);
}

/// Handle a successful `pthread_setname_np(thread, name)`.
pub(crate) fn on_thread_named(thread: u64, name: &[u8]) {
    if *LOG_THREADS {
        write_thread_started(name);
    }
    if let Some(dir) = HOLD_SAVE_DIR.as_deref()
        && name == b"ottd:savegame"
        && std::fs::remove_file(dir.join("hold-save")).is_ok()
    {
        let held = HELD_SAVES.fetch_add(1, Ordering::AcqRel) + 1;
        HELD_SAVE_THREAD.store(thread, Ordering::Release);
        write_stderr(b"NET574 save held\n");
        await_release(&dir.join(format!("save-{held}-release")));
        HELD_SAVE_THREAD.store(0, Ordering::Release);
    }
}

/// Handle a `pthread_join(thread, ...)` call before invoking the real `pthread_join`.
pub(crate) fn on_pthread_join(thread: u64) {
    if HOLD_SAVE_DIR.is_some() && thread != 0 && HELD_SAVE_THREAD.load(Ordering::Acquire) == thread
    {
        write_stderr(b"NET574 save awaited\n");
    }
}

/// Parse an ASCII decimal `u32` at the start of `bytes`, returning `(value, rest)`.
fn parse_u32_prefix(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let text = std::str::from_utf8(&bytes[..digits]).ok()?;
    let value = text.parse::<u32>().ok()?;
    Some((value, &bytes[digits..]))
}

/// Find `needle` inside `haystack`, returning its byte offset.
fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Parse `client[<id>] SendSync(), frame_counter=<F>, sync_seed_1=` from a debug stderr line.
pub(crate) fn parse_send_sync(bytes: &[u8]) -> Option<(u32, u32)> {
    const CLIENT_PREFIX: &[u8] = b"client[";
    const MIDDLE: &[u8] = b"] SendSync(), frame_counter=";
    const TAIL: &[u8] = b", sync_seed_1=";

    let start = find_subslice(bytes, CLIENT_PREFIX)?;
    let (client_id, rest) = parse_u32_prefix(&bytes[start + CLIENT_PREFIX.len()..])?;
    let rest = rest.strip_prefix(MIDDLE)?;
    let (frame, rest) = parse_u32_prefix(rest)?;
    rest.starts_with(TAIL).then_some((client_id, frame))
}

/// Parse `Client::Receive_SERVER_SYNC(): sync_frame=<F>,` from a debug stderr line.
pub(crate) fn parse_receive_sync(bytes: &[u8]) -> Option<u32> {
    const PREFIX: &[u8] = b"Client::Receive_SERVER_SYNC(): sync_frame=";
    let start = find_subslice(bytes, PREFIX)?;
    let (frame, rest) = parse_u32_prefix(&bytes[start + PREFIX.len()..])?;
    rest.starts_with(b",").then_some(frame)
}

/// Parse a synthetic sync-probe `Client::Receive_SERVER_MOVE(): client_id=<id>, company_id=255`
/// stderr line emitted strictly after `FRAME(F+1)` was fully received and handled, returning the
/// low 16-bit frame tag (`F & 0xFFFF`).
pub(crate) fn parse_sync_probe_move(bytes: &[u8]) -> Option<u32> {
    const PREFIX: &[u8] = b"Client::Receive_SERVER_MOVE(): client_id=";
    const SUFFIX: &[u8] = b", company_id=255";
    let start = find_subslice(bytes, PREFIX)?;
    let (client_id, rest) = parse_u32_prefix(&bytes[start + PREFIX.len()..])?;
    if !rest.starts_with(SUFFIX) {
        return None;
    }
    let tag = client_id.checked_sub(SYNC_PROBE_CLIENT_BASE)?;
    (tag <= SYNC_PROBE_TAG_MASK).then_some(tag)
}

/// Server live-tick hold state machine driven strictly by unbuffered stderr `SendSync` lines
/// and already-flushed `save/autosave/commands-out.log` `"Game unpaused"` arming.
#[derive(Default)]
struct TickHoldState {
    armed: bool,
    holds: u32,
    live_frames: u32,
    checked_unpause_frame: Option<u32>,
    current_frame: Option<u32>,
    first_client: Option<u32>,
    frame_counted: bool,
}

impl TickHoldState {
    const fn new() -> Self {
        Self {
            armed: false,
            holds: 0,
            live_frames: 0,
            checked_unpause_frame: None,
            current_frame: None,
            first_client: None,
            frame_counted: false,
        }
    }

    fn on_send_sync(&mut self, dir: &Path, client_id: u32, frame: u32) -> Option<(u32, PathBuf)> {
        if self.holds >= 2 {
            return None;
        }
        if !self.armed {
            if self.checked_unpause_frame == Some(frame) {
                return None;
            }
            self.checked_unpause_frame = Some(frame);
            let flag = dir.join("hold-ticks");
            if !flag.exists() {
                return None;
            }
            let log_bytes = std::fs::read(dir.join("save/autosave/commands-out.log")).ok()?;
            find_subslice(&log_bytes, b"Game unpaused")?;
            let _ = std::fs::remove_file(&flag);
            self.armed = true;
            self.live_frames = 0;
            self.current_frame = None;
            self.first_client = None;
            self.frame_counted = false;
        }

        if self.current_frame != Some(frame) {
            self.current_frame = Some(frame);
            self.first_client = Some(client_id);
            self.frame_counted = false;
            return None;
        }
        if !self.frame_counted && self.first_client != Some(client_id) {
            self.frame_counted = true;
            self.live_frames += 1;
            if self.live_frames == HOLD_TICK || self.live_frames == HOLD_TICK + SECOND_HOLD {
                self.holds += 1;
                let hold = self.holds;
                if self.holds >= 2 {
                    self.armed = false;
                }
                return Some((frame, dir.join(format!("tick-{hold}-release"))));
            }
        }
        None
    }
}

static TICK_HOLD: Mutex<TickHoldState> = Mutex::new(TickHoldState::new());

/// Client sync turn-completion phases across stderr `Receive_SERVER_SYNC`, trailing
/// `Receive_SERVER_MOVE` probe completion, and game-thread `select()` calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ClientSyncPhase {
    #[default]
    Idle,
    SeenSync(u32),
    WaitProbe(u32),
    ProbeHandled(u32),
}

impl ClientSyncPhase {
    fn on_receive_sync(&mut self, frame: u32) {
        *self = Self::SeenSync(frame);
    }

    fn on_probe_move(&mut self, probe_tag: u32) {
        if let Self::WaitProbe(frame) = *self
            && (frame & SYNC_PROBE_TAG_MASK) == probe_tag
        {
            *self = Self::ProbeHandled(frame);
        }
    }

    fn on_select_before(&mut self) -> Option<String> {
        match *self {
            Self::SeenSync(frame) => {
                *self = Self::WaitProbe(frame);
                Some(format!("NET574 synced {frame}\n"))
            }
            Self::ProbeHandled(frame) => {
                *self = Self::Idle;
                Some(format!("NET574 confirmed {frame}\n"))
            }
            Self::Idle | Self::WaitProbe(_) => None,
        }
    }
}

static CLIENT_SYNC: Mutex<ClientSyncPhase> = Mutex::new(ClientSyncPhase::Idle);

/// Process a completed stderr `fwrite` slice.
pub(crate) fn on_stderr_write(bytes: &[u8]) {
    if let Some(dir) = HOLD_TICKS_DIR.as_deref()
        && let Some((client_id, frame)) = parse_send_sync(bytes)
    {
        let hold = TICK_HOLD
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .on_send_sync(dir, client_id, frame);
        if let Some((held_frame, fifo)) = hold {
            write_stderr(format!("NET574 held {held_frame}\n").as_bytes());
            await_release(&fifo);
        }
    }
    if *CLIENT_SYNC_LOG {
        if let Some(frame) = parse_receive_sync(bytes) {
            CLIENT_SYNC
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .on_receive_sync(frame);
        } else if let Some(probe_tag) = parse_sync_probe_move(bytes) {
            CLIENT_SYNC
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .on_probe_move(probe_tag);
        }
    }
}

/// Called on the game-loop thread just before `select()` executes.
pub(crate) fn on_game_select_before() {
    let marker = CLIENT_SYNC
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .on_select_before();
    if let Some(line) = marker {
        write_stderr(line.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "openttd-net-preload-{tag}-{}-{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("save/autosave")).expect("create temp autosave dir");
        dir
    }

    #[test]
    fn parses_send_sync_and_receive_sync_lines() {
        // Verbatim lines captured from pinned OpenTTD 15.3 with `-d net=9,desync=1`.
        const REAL_SEND_SYNC: &[u8] =
            b"[2027-01-02 13:59:54] dbg: [net:9] client[2] SendSync(), frame_counter=45, sync_seed_1=1058554203\n";
        const REAL_RECV_SYNC: &[u8] =
            b"[2027-01-02 13:59:54] dbg: [net:9] Client::Receive_SERVER_SYNC(): sync_frame=45, sync_seed_1=1058554203\n";
        const REAL_RECV_MOVE_SPEC: &[u8] =
            b"[2027-01-02 14:00:31] dbg: [net:9] Client::Receive_SERVER_MOVE(): client_id=2, company_id=255\n";
        const REAL_RECV_MOVE_COMP: &[u8] =
            b"[2027-01-02 14:00:30] dbg: [net:9] Client::Receive_SERVER_MOVE(): client_id=2, company_id=0\n";

        assert_eq!(parse_send_sync(REAL_SEND_SYNC), Some((2, 45)));
        assert_eq!(
            parse_send_sync(&REAL_SEND_SYNC.replace_once_for_test(b"SendSync()", b"SendFrame()")),
            None
        );
        assert_eq!(parse_receive_sync(REAL_RECV_SYNC), Some(45));
        assert_eq!(
            parse_receive_sync(&REAL_RECV_SYNC.replace_once_for_test(b"sync_frame=", b"other=")),
            None
        );

        let probe_line = REAL_RECV_MOVE_SPEC.replace_once_for_test(
            b"client_id=2,",
            format!("client_id={},", SYNC_PROBE_CLIENT_BASE + 45).as_bytes(),
        );
        assert_eq!(parse_sync_probe_move(&probe_line), Some(45));
        // Real non-probe client IDs and non-spectator company IDs must not match.
        assert_eq!(parse_sync_probe_move(REAL_RECV_MOVE_SPEC), None);
        assert_eq!(parse_sync_probe_move(REAL_RECV_MOVE_COMP), None);
        let wrong_company = REAL_RECV_MOVE_COMP.replace_once_for_test(
            b"client_id=2,",
            format!("client_id={},", SYNC_PROBE_CLIENT_BASE + 45).as_bytes(),
        );
        assert_eq!(parse_sync_probe_move(&wrong_company), None);
    }

    trait ReplaceSliceExt {
        fn replace_once_for_test(&self, needle: &[u8], replacement: &[u8]) -> Vec<u8>;
    }

    impl ReplaceSliceExt for [u8] {
        fn replace_once_for_test(&self, needle: &[u8], replacement: &[u8]) -> Vec<u8> {
            let pos = find_subslice(self, needle).expect("needle present in captured line");
            let mut out = Vec::with_capacity(self.len() - needle.len() + replacement.len());
            out.extend_from_slice(&self[..pos]);
            out.extend_from_slice(replacement);
            out.extend_from_slice(&self[pos + needle.len()..]);
            out
        }
    }

    #[test]
    fn tick_hold_arms_from_flushed_commands_log_and_holds_frames_4_and_9() {
        // Verbatim `commands-out.log` excerpts captured from OpenTTD loading `padhattan-ridge-2000.sav`.
        const PAUSED_LOG: &str = concat!(
            "[2027-01-02 13:59:01] save: 000b26de; 2c; srv.sav\n",
            "[2027-01-02 13:59:01] cmd: 000b26de; 2c; ff; 00000047; 00000000; 0100 (CmdPause)\n",
        );
        const UNPAUSED_LOG: &str = concat!(
            "[2027-01-02 13:59:01] save: 000b26de; 2c; srv.sav\n",
            "[2027-01-02 13:59:01] cmd: 000b26de; 2c; ff; 00000047; 00000000; 0100 (CmdPause)\n",
            "[2027-01-02 13:59:03] cmd: 000b26de; 2c; ff; 00000047; 00000000; 0000 (CmdPause)\n",
            "[2027-01-02 13:59:03] msg: 000b26de; 2c; \u{200e}*** Game unpaused (manual)\n",
        );

        let dir = temp_dir("tick-hold");
        let flag = dir.join("hold-ticks");
        let log = dir.join("save/autosave/commands-out.log");
        std::fs::write(&flag, b"").expect("touch hold-ticks");
        std::fs::write(&log, PAUSED_LOG).expect("write paused log");

        let mut state = TickHoldState::new();
        // Paused frame 45: no "Game unpaused" yet -> must not arm or remove hold-ticks.
        assert_eq!(state.on_send_sync(&dir, 2, 45), None);
        assert_eq!(state.on_send_sync(&dir, 3, 45), None);
        assert!(flag.exists());

        // Frame 46: unpause ran before SendSync and flushed commands-out.log.
        std::fs::write(&log, UNPAUSED_LOG).expect("write unpaused log");
        assert_eq!(state.on_send_sync(&dir, 2, 46), None);
        assert!(!flag.exists(), "hold-ticks flag removed upon arming");
        // Duplicate client id on same frame must not double-count.
        assert_eq!(state.on_send_sync(&dir, 2, 46), None);
        assert_eq!(state.on_send_sync(&dir, 3, 46), None); // live_frames = 1

        for f in 47..=48 {
            assert_eq!(state.on_send_sync(&dir, 2, f), None);
            assert_eq!(state.on_send_sync(&dir, 3, f), None);
        }
        // Frame 49 = live_frames 4 -> tick-1-release.
        assert_eq!(state.on_send_sync(&dir, 2, 49), None);
        assert_eq!(
            state.on_send_sync(&dir, 3, 49),
            Some((49, dir.join("tick-1-release")))
        );

        // Frames 50..=53 are flushed (4 frames: H+1..H+4) before hold #2 pauses frame 54 (H+5).
        for f in 50..=53 {
            assert_eq!(state.on_send_sync(&dir, 2, f), None);
            assert_eq!(state.on_send_sync(&dir, 3, f), None);
        }
        // Frame 54 = live_frames 9 -> tick-2-release, then disarmed.
        assert_eq!(state.on_send_sync(&dir, 2, 54), None);
        assert_eq!(
            state.on_send_sync(&dir, 3, 54),
            Some((54, dir.join("tick-2-release")))
        );
        // Further frames never trigger a 3rd hold.
        assert_eq!(state.on_send_sync(&dir, 2, 55), None);
        assert_eq!(state.on_send_sync(&dir, 3, 55), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn client_sync_phase_emits_synced_and_confirmed_across_select_probe() {
        let mut phase = ClientSyncPhase::Idle;
        assert_eq!(phase.on_select_before(), None);
        phase.on_probe_move(50);
        assert_eq!(phase, ClientSyncPhase::Idle);

        phase.on_receive_sync(50);
        assert_eq!(
            phase.on_select_before().as_deref(),
            Some("NET574 synced 50\n")
        );
        // Partial TCP reads trigger repeated select() calls without confirming 50.
        assert_eq!(phase.on_select_before(), None);
        assert_eq!(phase.on_select_before(), None);
        assert_eq!(phase, ClientSyncPhase::WaitProbe(50));

        // A mismatched probe tag does not advance WaitProbe(50).
        phase.on_probe_move(49);
        assert_eq!(phase, ClientSyncPhase::WaitProbe(50));
        assert_eq!(phase.on_select_before(), None);

        // Complete FRAME(51) + trailing probe SERVER_MOVE handled -> ProbeHandled(50).
        phase.on_probe_move(50);
        assert_eq!(phase, ClientSyncPhase::ProbeHandled(50));

        // Next game-thread select after client_game_loop(51) finishes confirms 50.
        assert_eq!(
            phase.on_select_before().as_deref(),
            Some("NET574 confirmed 50\n")
        );
        assert_eq!(phase, ClientSyncPhase::Idle);

        // If a new sync arrives directly while waiting, it replaces the phase cleanly.
        phase.on_receive_sync(52);
        phase.on_receive_sync(53);
        assert_eq!(
            phase.on_select_before().as_deref(),
            Some("NET574 synced 53\n")
        );
    }

    #[test]
    fn defaults_cover_disabled_paths() {
        assert!(!observes_fwrite());
        assert!(!client_sync_enabled());
        on_thread_named(123, b"ottd:game");
        on_pthread_join(123);
        on_stderr_write(b"plain line\n");
        on_game_select_before();
    }
}
