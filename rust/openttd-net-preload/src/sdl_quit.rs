/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Deterministic `SDL_QUIT` trigger for `-vsdl` exit-survey runs (`OPENTTD_NET_SDL_QUIT_FILE`).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// `SDL_QUIT` (`SDL_events.h`).
pub(crate) const SDL_QUIT: u32 = 0x100;
/// `sizeof(SDL_Event)` on Linux x86-64.
pub(crate) const SDL_EVENT_SIZE: usize = 56;

static QUIT_FILE: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let path = std::env::var_os("OPENTTD_NET_SDL_QUIT_FILE")?;
    (!path.is_empty()).then(|| PathBuf::from(path))
});

/// Whether `path` exists without consuming it (for `SDL_PollEvent(NULL)` peeks).
pub(crate) fn has_trigger_at(path: &Path) -> bool {
    path.exists()
}

/// Atomically consume `path` if present, returning `true` at most once per trigger file.
pub(crate) fn take_trigger_at(path: &Path) -> bool {
    std::fs::remove_file(path).is_ok()
}

/// Peek the process-wide `OPENTTD_NET_SDL_QUIT_FILE` trigger.
pub(crate) fn has_quit_trigger() -> bool {
    QUIT_FILE.as_deref().is_some_and(has_trigger_at)
}

/// Consume the process-wide `OPENTTD_NET_SDL_QUIT_FILE` trigger.
pub(crate) fn take_quit_trigger() -> bool {
    QUIT_FILE.as_deref().is_some_and(take_trigger_at)
}

/// Write a zero-initialized `SDL_QuitEvent` into `event`.
///
/// # Safety
/// `event` must be non-null and writable for [`SDL_EVENT_SIZE`] bytes.
#[expect(unsafe_code, reason = "writes an SDL_Event into the caller's buffer")]
pub(crate) unsafe fn write_sdl_quit_event(event: *mut u8) {
    // SAFETY: The caller's contract guarantees `event` is writable for `SDL_EVENT_SIZE` bytes.
    unsafe {
        event.write_bytes(0, SDL_EVENT_SIZE);
        event.cast::<u32>().write_unaligned(SDL_QUIT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn trigger_peeks_without_consuming_and_fires_once() {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "openttd-net-preload-quit-{}-{seq}.flag",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        assert!(!has_trigger_at(&path));
        assert!(!take_trigger_at(&path));

        std::fs::write(&path, b"").expect("touch trigger");
        assert!(has_trigger_at(&path));
        assert!(has_trigger_at(&path), "peek must not consume trigger");
        assert!(take_trigger_at(&path));
        assert!(!has_trigger_at(&path));
        assert!(!take_trigger_at(&path));
    }

    #[test]
    #[expect(unsafe_code, reason = "tests writing SDL_QUIT into a local buffer")]
    fn write_sdl_quit_event_populates_type_and_zeros_rest() {
        let mut buf = [0xFF_u8; SDL_EVENT_SIZE];
        // SAFETY: `buf` is a live mutable array of `SDL_EVENT_SIZE` bytes.
        unsafe { write_sdl_quit_event(buf.as_mut_ptr()) };
        assert_eq!(u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]), SDL_QUIT);
        assert!(buf[4..].iter().all(|&byte| byte == 0));
        assert!(!has_quit_trigger());
        assert!(!take_quit_trigger());
    }
}
