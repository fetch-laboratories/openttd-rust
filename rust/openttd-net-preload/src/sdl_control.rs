/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Interactive SDL 2 console/password injection (`OPENTTD_NET_SDL_CMD_FILE`) and Tab fast-forward
//! hold (`OPENTTD_NET_FAST_FORWARD=1`).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

use crate::sdl_quit::SDL_EVENT_SIZE;
use crate::write_stderr;

/// `SDL_KEYDOWN` (`SDL_events.h`).
pub(crate) const SDL_KEYDOWN: u32 = 0x300;
/// `SDL_TEXTINPUT` (`SDL_events.h`).
pub(crate) const SDL_TEXTINPUT: u32 = 0x303;
/// `SDL_SCANCODE_RETURN` (`SDL_scancode.h`).
pub(crate) const SDL_SCANCODE_RETURN: u32 = 40;
/// `SDL_SCANCODE_TAB` (`SDL_scancode.h`).
pub(crate) const SDL_SCANCODE_TAB: usize = 43;
/// `SDL_SCANCODE_GRAVE` (`SDL_scancode.h`).
pub(crate) const SDL_SCANCODE_GRAVE: u32 = 53;
/// `SDLK_RETURN` (`SDL_keycode.h`).
pub(crate) const SDLK_RETURN: i32 = 13;
/// Maximum UTF-8 payload bytes per `SDL_TextInputEvent.text` (`char text[32]`, NUL-terminated).
pub(crate) const SDL_TEXTINPUT_MAX_BYTES: usize = 31;
/// `SDL_NUM_SCANCODES` (`SDL_scancode.h`).
pub(crate) const SDL_NUM_SCANCODES: usize = 512;

static CMD_FILE: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let path = std::env::var_os("OPENTTD_NET_SDL_CMD_FILE")?;
    (!path.is_empty()).then(|| PathBuf::from(path))
});

static FAST_FORWARD: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("OPENTTD_NET_FAST_FORWARD").is_some_and(|v| v == "1"));

static TEXT_INPUT_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Static keyboard state array returned by `SDL_GetKeyboardState` when `OPENTTD_NET_FAST_FORWARD=1`.
static FAST_FORWARD_KEYS: [u8; SDL_NUM_SCANCODES] = {
    let mut keys = [0_u8; SDL_NUM_SCANCODES];
    keys[SDL_SCANCODE_TAB] = 1;
    keys
};

/// Whether `OPENTTD_NET_FAST_FORWARD=1` is active for this process.
pub(crate) fn fast_forward_enabled() -> bool {
    *FAST_FORWARD
}

/// Pointer and length of the synthetic Tab-pressed keyboard state array.
pub(crate) fn fast_forward_keyboard_state() -> (*const u8, usize) {
    (FAST_FORWARD_KEYS.as_ptr(), FAST_FORWARD_KEYS.len())
}

/// Record whether SDL text input is currently active (`SDL_StartTextInput` / `SDL_StopTextInput`).
pub(crate) fn set_text_input_active(active: bool) {
    TEXT_INPUT_ACTIVE.store(active, Ordering::Release);
}

/// Encode an `SDL_KEYDOWN` event (Linux x86-64 layout matching `openttd-gui-input/src/script.rs`).
pub(crate) fn encode_keydown(scancode: u32, keycode: i32, modifiers: u16) -> [u8; SDL_EVENT_SIZE] {
    let mut bytes = [0_u8; SDL_EVENT_SIZE];
    bytes[0..4].copy_from_slice(&SDL_KEYDOWN.to_le_bytes());
    bytes[12] = 1; // SDL_PRESSED
    bytes[16..20].copy_from_slice(&scancode.to_le_bytes());
    bytes[20..24].copy_from_slice(&keycode.to_le_bytes());
    bytes[24..26].copy_from_slice(&modifiers.to_le_bytes());
    bytes
}

/// Encode one NUL-terminated `SDL_TEXTINPUT` chunk (`chunk.len() <= 31`).
pub(crate) fn encode_text_input(chunk: &str) -> [u8; SDL_EVENT_SIZE] {
    let mut bytes = [0_u8; SDL_EVENT_SIZE];
    bytes[0..4].copy_from_slice(&SDL_TEXTINPUT.to_le_bytes());
    let slice = chunk.as_bytes();
    let len = slice.len().min(SDL_TEXTINPUT_MAX_BYTES);
    bytes[12..12 + len].copy_from_slice(&slice[..len]);
    bytes
}

/// Split UTF-8 `text` into chunks of at most `SDL_TEXTINPUT_MAX_BYTES` bytes on char boundaries.
pub(crate) fn utf8_chunks(mut text: &str) -> Vec<&str> {
    let mut chunks = Vec::new();
    while !text.is_empty() {
        let mut end = text.len().min(SDL_TEXTINPUT_MAX_BYTES);
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        if end == 0 {
            // Every valid UTF-8 scalar value is at most 4 bytes <= 31.
            break;
        }
        chunks.push(&text[..end]);
        text = &text[end..];
    }
    chunks
}

/// Pending item in the injected SDL event stream.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PendingItem {
    Event([u8; SDL_EVENT_SIZE]),
    Marker(String),
}

/// Parse `<seq> console <text>`, `<seq> password <text>`, or `<seq> exit`.
fn parse_cmd_line(line: &str) -> Option<(&str, &str, &str)> {
    let line = line.trim_end_matches(['\r', '\n']);
    let (seq, rest) = line.split_once(' ')?;
    if seq.is_empty() {
        return None;
    }
    match rest.split_once(' ') {
        Some((kind, payload)) => Some((seq, kind, payload)),
        None => Some((seq, rest, "")),
    }
}

/// Queue of synthetic SDL events expanded from `OPENTTD_NET_SDL_CMD_FILE`.
#[derive(Default)]
struct CommandQueue {
    items: VecDeque<PendingItem>,
}

impl CommandQueue {
    const fn new() -> Self {
        Self {
            items: VecDeque::new(),
        }
    }

    fn enqueue_line(&mut self, line: &str) -> bool {
        let Some((seq, kind, payload)) = parse_cmd_line(line) else {
            return false;
        };
        match kind {
            "password" => {
                for chunk in utf8_chunks(payload) {
                    self.items
                        .push_back(PendingItem::Event(encode_text_input(chunk)));
                }
                self.items.push_back(PendingItem::Event(encode_keydown(
                    SDL_SCANCODE_RETURN,
                    SDLK_RETURN,
                    0,
                )));
                self.items.push_back(PendingItem::Marker(seq.to_owned()));
                true
            }
            "console" => {
                self.items
                    .push_back(PendingItem::Event(encode_keydown(SDL_SCANCODE_GRAVE, 0, 0)));
                for chunk in utf8_chunks(payload) {
                    self.items
                        .push_back(PendingItem::Event(encode_text_input(chunk)));
                }
                self.items.push_back(PendingItem::Event(encode_keydown(
                    SDL_SCANCODE_RETURN,
                    SDLK_RETURN,
                    0,
                )));
                self.items
                    .push_back(PendingItem::Event(encode_keydown(SDL_SCANCODE_GRAVE, 0, 0)));
                self.items.push_back(PendingItem::Marker(seq.to_owned()));
                true
            }
            "exit" => {
                self.items
                    .push_back(PendingItem::Event(encode_keydown(SDL_SCANCODE_GRAVE, 0, 0)));
                for chunk in utf8_chunks("exit") {
                    self.items
                        .push_back(PendingItem::Event(encode_text_input(chunk)));
                }
                self.items.push_back(PendingItem::Event(encode_keydown(
                    SDL_SCANCODE_RETURN,
                    SDLK_RETURN,
                    0,
                )));
                self.items.push_back(PendingItem::Marker(seq.to_owned()));
                true
            }
            _ => false,
        }
    }

    fn maybe_load(&mut self, path: &Path, text_input_active: bool) -> bool {
        if !self.items.is_empty() {
            return false;
        }
        let Ok(content) = std::fs::read_to_string(path) else {
            return false;
        };
        let line = content.lines().next().unwrap_or("");
        let Some((_, kind, _)) = parse_cmd_line(line) else {
            let _ = std::fs::remove_file(path);
            return false;
        };
        // Wait for `WC_QUERY_STRING` to focus its editbox (`SDL_StartTextInput`) before typing
        // the password.
        if kind == "password" && !text_input_active {
            return false;
        }
        if std::fs::remove_file(path).is_err() {
            return false;
        }
        self.enqueue_line(line)
    }

    fn has_ready_event(&self, path: &Path, text_input_active: bool) -> bool {
        if self
            .items
            .iter()
            .any(|item| matches!(item, PendingItem::Event(_)))
        {
            return true;
        }
        let Ok(content) = std::fs::read_to_string(path) else {
            return false;
        };
        let line = content.lines().next().unwrap_or("");
        match parse_cmd_line(line) {
            Some((_, "password", _)) => text_input_active,
            Some((_, "console" | "exit", _)) => true,
            _ => false,
        }
    }

    fn poll(
        &mut self,
        path: &Path,
        text_input_active: bool,
    ) -> (Vec<String>, Option<[u8; SDL_EVENT_SIZE]>) {
        let mut markers = Vec::new();
        loop {
            while let Some(PendingItem::Marker(_)) = self.items.front() {
                if let Some(PendingItem::Marker(seq)) = self.items.pop_front() {
                    markers.push(seq);
                }
            }
            if let Some(PendingItem::Event(bytes)) = self.items.pop_front() {
                return (markers, Some(bytes));
            }
            if !self.maybe_load(path, text_input_active) {
                return (markers, None);
            }
        }
    }
}

static QUEUE: Mutex<CommandQueue> = Mutex::new(CommandQueue::new());

/// Peek whether `OPENTTD_NET_SDL_CMD_FILE` has an event ready for `SDL_PollEvent(NULL)`.
pub(crate) fn has_pending_event() -> bool {
    let Some(path) = CMD_FILE.as_deref() else {
        return false;
    };
    let text_active = TEXT_INPUT_ACTIVE.load(Ordering::Acquire);
    QUEUE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .has_ready_event(path, text_active)
}

/// Emit any completed action markers and return the next injected `SDL_Event`, if any.
pub(crate) fn next_event() -> Option<[u8; SDL_EVENT_SIZE]> {
    let path = CMD_FILE.as_deref()?;
    let text_active = TEXT_INPUT_ACTIVE.load(Ordering::Acquire);
    let (markers, event) = QUEUE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .poll(path, text_active);
    for seq in markers {
        write_stderr(format!("NET574 action {seq}\n").as_bytes());
    }
    event
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_file(tag: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "openttd-net-preload-{tag}-{}-{seq}.cmd",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn encodes_keydown_textinput_and_utf8_chunks() {
        let grave = encode_keydown(SDL_SCANCODE_GRAVE, 0, 0);
        assert_eq!(
            u32::from_le_bytes(grave[0..4].try_into().unwrap()),
            SDL_KEYDOWN
        );
        assert_eq!(grave[12], 1);
        assert_eq!(
            u32::from_le_bytes(grave[16..20].try_into().unwrap()),
            SDL_SCANCODE_GRAVE
        );
        assert_eq!(i32::from_le_bytes(grave[20..24].try_into().unwrap()), 0);

        let ret = encode_keydown(SDL_SCANCODE_RETURN, SDLK_RETURN, 0);
        assert_eq!(
            u32::from_le_bytes(ret[16..20].try_into().unwrap()),
            SDL_SCANCODE_RETURN
        );
        assert_eq!(
            i32::from_le_bytes(ret[20..24].try_into().unwrap()),
            SDLK_RETURN
        );

        // 30 ASCII bytes + 3-byte UTF-8 char ('€') must split before '€' to stay <= 31 bytes.
        let text = format!("{}€end", "a".repeat(30));
        let chunks = utf8_chunks(&text);
        assert_eq!(chunks, vec!["a".repeat(30).as_str(), "€end"]);
        for chunk in &chunks {
            assert!(chunk.len() <= SDL_TEXTINPUT_MAX_BYTES);
            let ev = encode_text_input(chunk);
            assert_eq!(
                u32::from_le_bytes(ev[0..4].try_into().unwrap()),
                SDL_TEXTINPUT
            );
            assert_eq!(&ev[12..12 + chunk.len()], chunk.as_bytes());
            assert_eq!(ev[12 + chunk.len()], 0);
        }
    }

    #[test]
    fn console_and_exit_expand_events_and_emit_marker_after_return() {
        let path = temp_file("console");
        let mut queue = CommandQueue::new();

        // Console command longer than 31 bytes -> GRAVE + 2 TEXTINPUT + RETURN + GRAVE + Marker.
        let long_cmd = "say \"this command exceeds thirty-one bytes easily\"";
        std::fs::write(&path, format!("7 console {long_cmd}\n")).expect("write console cmd");
        assert!(queue.has_ready_event(&path, false));

        let mut events = Vec::new();
        let mut markers = Vec::new();
        loop {
            let (m, ev) = queue.poll(&path, false);
            markers.extend(m);
            match ev {
                Some(bytes) => events.push(bytes),
                None => break,
            }
        }
        assert!(!path.exists());
        assert_eq!(markers, vec!["7"]);
        assert_eq!(events.len(), 5);
        assert_eq!(events[0], encode_keydown(SDL_SCANCODE_GRAVE, 0, 0));
        assert_eq!(
            u32::from_le_bytes(events[1][0..4].try_into().unwrap()),
            SDL_TEXTINPUT
        );
        assert_eq!(
            u32::from_le_bytes(events[2][0..4].try_into().unwrap()),
            SDL_TEXTINPUT
        );
        assert_eq!(
            events[3],
            encode_keydown(SDL_SCANCODE_RETURN, SDLK_RETURN, 0)
        );
        assert_eq!(events[4], encode_keydown(SDL_SCANCODE_GRAVE, 0, 0));

        // Exit omits trailing GRAVE.
        std::fs::write(&path, "8 exit\n").expect("write exit cmd");
        events.clear();
        markers.clear();
        loop {
            let (m, ev) = queue.poll(&path, false);
            markers.extend(m);
            match ev {
                Some(bytes) => events.push(bytes),
                None => break,
            }
        }
        assert_eq!(markers, vec!["8"]);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0], encode_keydown(SDL_SCANCODE_GRAVE, 0, 0));
        assert_eq!(events[1], encode_text_input("exit"));
        assert_eq!(
            events[2],
            encode_keydown(SDL_SCANCODE_RETURN, SDLK_RETURN, 0)
        );
    }

    #[test]
    fn password_waits_for_text_input_active_before_consuming_file() {
        let path = temp_file("password");
        let mut queue = CommandQueue::new();
        std::fs::write(&path, "12 password door574\n").expect("write password cmd");

        // Inactive text input must not consume cmd file.
        assert!(!queue.has_ready_event(&path, false));
        assert_eq!(queue.poll(&path, false), (Vec::new(), None));
        assert!(path.exists());

        // Active text input consumes cmd file and queues TEXTINPUT + RETURN + Marker.
        assert!(queue.has_ready_event(&path, true));
        let (m1, e1) = queue.poll(&path, true);
        assert_eq!(m1, Vec::<String>::new());
        assert_eq!(e1, Some(encode_text_input("door574")));
        assert!(!path.exists());

        let (m2, e2) = queue.poll(&path, true);
        assert_eq!(m2, Vec::<String>::new());
        assert_eq!(
            e2,
            Some(encode_keydown(SDL_SCANCODE_RETURN, SDLK_RETURN, 0))
        );

        let (m3, e3) = queue.poll(&path, false);
        assert_eq!(m3, vec!["12"]);
        assert_eq!(e3, None);
    }

    #[test]
    #[expect(unsafe_code, reason = "views the static fast-forward key array")]
    fn fast_forward_keyboard_state_sets_tab_only() {
        assert!(!fast_forward_enabled());
        assert!(!has_pending_event());
        assert_eq!(next_event(), None);
        set_text_input_active(true);
        assert!(TEXT_INPUT_ACTIVE.load(Ordering::Acquire));
        set_text_input_active(false);
        assert!(!TEXT_INPUT_ACTIVE.load(Ordering::Acquire));

        let (ptr, len) = fast_forward_keyboard_state();
        assert_eq!(len, SDL_NUM_SCANCODES);
        // SAFETY: `FAST_FORWARD_KEYS` is a static `[u8; SDL_NUM_SCANCODES]`.
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        assert_eq!(slice[SDL_SCANCODE_TAB], 1);
        assert_eq!(slice.iter().filter(|&&b| b != 0).count(), 1);
    }
}
