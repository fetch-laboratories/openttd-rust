/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! IPC mmap monotonic clock offset (`OPENTTD_NET_CLOCK_FILE`).
//!
//! Python opens and mmaps an 8-byte little-endian `i64` file containing the current monotonic
//! offset in seconds. Each game process maps that same file read-only (`MAP_SHARED`) and closes
//! its file descriptor immediately so no extra descriptor leaks into the game.

use std::ffi::{CString, c_char, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicI64, AtomicPtr, Ordering};

use crate::{CLOCK_MONOTONIC, TimeSpec, next, stop};

const O_RDONLY: c_int = 0;
const O_CLOEXEC: c_int = 0x0008_0000;
const PROT_READ: c_int = 1;
const MAP_SHARED: c_int = 1;
const MAP_SIZE: usize = size_of::<AtomicI64>();
const NANOS_PER_SEC: i64 = 1_000_000_000;

/// Read-only shared mapping of an 8-byte little-endian `AtomicI64` offset in seconds.
pub(crate) struct ClockMap {
    ptr: *const AtomicI64,
}

// SAFETY: The mapped page is read-only (`PROT_READ`) and accessed exclusively through atomic loads
// until `Drop` unmaps it (and the global static is never dropped).
#[expect(
    unsafe_code,
    reason = "shares a read-only mmap pointer across threads"
)]
unsafe impl Send for ClockMap {}

// SAFETY: Concurrent atomic reads from the shared read-only mapping are data-race free.
#[expect(
    unsafe_code,
    reason = "shares a read-only mmap pointer across threads"
)]
unsafe impl Sync for ClockMap {}

impl ClockMap {
    /// Open `path` read-only, map its first 8 bytes `MAP_SHARED`, and close the file descriptor.
    #[expect(
        unsafe_code,
        reason = "maps an 8-byte IPC clock file with open/mmap/close"
    )]
    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        unsafe extern "C" {
            fn open(path: *const c_char, oflag: c_int, ...) -> c_int;
            fn close(fd: c_int) -> c_int;
            fn lseek(fd: c_int, offset: i64, whence: c_int) -> i64;
            fn mmap(
                addr: *mut c_void,
                length: usize,
                prot: c_int,
                flags: c_int,
                fd: c_int,
                offset: i64,
            ) -> *mut c_void;
        }
        const SEEK_END: c_int = 2;

        let c_path = CString::new(path.as_os_str().as_bytes())
            .map_err(|err| format!("clock path contains NUL ({err}): {}", path.display()))?;
        // SAFETY: `c_path` is a live NUL-terminated path string.
        let fd = unsafe { open(c_path.as_ptr(), O_RDONLY | O_CLOEXEC) };
        if fd < 0 {
            return Err(format!(
                "cannot open clock file {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }

        // SAFETY: `fd` is an open regular file descriptor; `SEEK_END` queries its byte length.
        let length = unsafe { lseek(fd, 0, SEEK_END) };
        if !usize::try_from(length).is_ok_and(|len| len >= MAP_SIZE) {
            // SAFETY: `fd` is still open and owned by this function.
            let _ = unsafe { close(fd) };
            return Err(format!(
                "clock file {} must be at least {MAP_SIZE} bytes (got {length})",
                path.display()
            ));
        }

        // SAFETY: `fd` is an open readable file of at least 8 bytes, aligned to a page boundary
        // by `mmap`.
        let mapped = unsafe { mmap(std::ptr::null_mut(), MAP_SIZE, PROT_READ, MAP_SHARED, fd, 0) };
        let map_error = std::io::Error::last_os_error();
        // SAFETY: `fd` is owned here; closing it leaves the `MAP_SHARED` mapping intact.
        let _ = unsafe { close(fd) };

        let map_failed = std::ptr::without_provenance_mut(usize::MAX);
        if mapped == map_failed || mapped.is_null() {
            return Err(format!(
                "cannot mmap clock file {}: {map_error}",
                path.display()
            ));
        }

        Ok(Self { ptr: mapped.cast() })
    }

    /// Current monotonic clock offset in seconds.
    #[expect(
        unsafe_code,
        reason = "reads the shared AtomicI64 from the mapped page"
    )]
    pub(crate) fn offset_secs(&self) -> i64 {
        // SAFETY: `self.ptr` is page-aligned (`align_of::<AtomicI64>() == 8`) and mapped
        // `PROT_READ | MAP_SHARED` for at least 8 bytes until `self` is dropped.
        unsafe { (*self.ptr).load(Ordering::Acquire) }
    }
}

impl Drop for ClockMap {
    #[expect(unsafe_code, reason = "unmaps the mapping created by ClockMap::open")]
    fn drop(&mut self) {
        unsafe extern "C" {
            fn munmap(addr: *mut c_void, length: usize) -> c_int;
        }
        // SAFETY: `self.ptr` came from `mmap` with length `MAP_SIZE`.
        let _ = unsafe { munmap(self.ptr.cast_mut().cast(), MAP_SIZE) };
    }
}

static CLOCK_MAP: LazyLock<Option<ClockMap>> = LazyLock::new(|| {
    let path = std::env::var_os("OPENTTD_NET_CLOCK_FILE")?;
    if path.is_empty() {
        return None;
    }
    Some(ClockMap::open(Path::new(&path)).unwrap_or_else(|message| stop(&message)))
});

static REAL_CLOCK_GETTIME: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// Current process-wide monotonic offset in seconds (`0` when `OPENTTD_NET_CLOCK_FILE` is unset).
pub(crate) fn offset_secs() -> i64 {
    CLOCK_MAP.as_ref().map_or(0, ClockMap::offset_secs)
}

/// Call the real C library `clock_gettime`, bypassing any offset from `OPENTTD_NET_CLOCK_FILE`.
#[expect(
    unsafe_code,
    reason = "calls the real C library clock_gettime through RTLD_NEXT"
)]
pub(crate) fn real_clock_gettime(clock: c_int, tp: *mut TimeSpec) -> c_int {
    type ClockGetTime = extern "C" fn(c_int, *mut TimeSpec) -> c_int;
    let mut ptr = REAL_CLOCK_GETTIME.load(Ordering::Acquire);
    if ptr.is_null() {
        ptr = next(c"clock_gettime");
        REAL_CLOCK_GETTIME.store(ptr, Ordering::Release);
    }
    // SAFETY: The C library declares `clock_gettime` with this exact signature.
    let real = unsafe { std::mem::transmute::<*mut c_void, ClockGetTime>(ptr) };
    real(clock, tp)
}

/// Real unshifted `CLOCK_MONOTONIC` timestamp in nanoseconds.
pub(crate) fn real_monotonic_nanos() -> i64 {
    let mut tp = TimeSpec::default();
    if real_clock_gettime(CLOCK_MONOTONIC, &raw mut tp) != 0 {
        return 0;
    }
    tp.tv_sec
        .saturating_mul(NANOS_PER_SEC)
        .saturating_add(tp.tv_nsec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::{Seek, SeekFrom, Write};
    use std::sync::atomic::AtomicU64;

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_path(tag: &str) -> std::path::PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "openttd-net-preload-clock-{}-{}-{tag}.bin",
            std::process::id(),
            seq
        ))
    }

    #[test]
    fn mmap_clock_observes_live_writes_and_survives_unlink() {
        let path = temp_path("live");
        let mut writer = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&path)
            .expect("create clock file");
        writer.write_all(&0_i64.to_le_bytes()).expect("write 0");
        writer.flush().expect("flush");

        let map = ClockMap::open(&path).expect("map clock");
        assert_eq!(map.offset_secs(), 0);

        for value in [3_i64, 31, 61, -5] {
            writer.seek(SeekFrom::Start(0)).expect("seek");
            writer
                .write_all(&value.to_le_bytes())
                .expect("write offset");
            writer.flush().expect("flush");
            assert_eq!(map.offset_secs(), value);
        }

        // Unlinking confirms the mapping does not re-open the path and keeps working after close.
        std::fs::remove_file(&path).expect("unlink");
        assert_eq!(map.offset_secs(), -5);
        drop(map);
    }

    #[test]
    fn mmap_clock_rejects_short_and_missing_files() {
        let missing = temp_path("missing");
        let _ = std::fs::remove_file(&missing);
        let _ = ClockMap::open(&missing).err().expect("missing file fails");

        let short = temp_path("short");
        std::fs::write(&short, [0_u8; 4]).expect("write short file");
        let result = ClockMap::open(&short);
        let _ = std::fs::remove_file(&short);
        let _ = result.err().expect("short file fails");
    }

    #[test]
    fn real_monotonic_and_default_offset_work() {
        assert_eq!(offset_secs(), 0);
        let t1 = real_monotonic_nanos();
        let t2 = real_monotonic_nanos();
        assert!(t1 > 0);
        assert!(t2 >= t1);
    }
}
