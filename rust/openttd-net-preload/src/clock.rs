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

#[cfg(test)]
use std::ffi::CString;
use std::ffi::{c_char, c_int, c_long, c_void};
#[cfg(test)]
use std::os::unix::ffi::OsStrExt;
#[cfg(test)]
use std::path::Path;
use std::sync::atomic::{AtomicI64, AtomicPtr, Ordering};

use crate::{CLOCK_MONOTONIC, TimeSpec, write_stderr};

const O_RDONLY: c_int = 0;
const O_CLOEXEC: c_int = 0x0008_0000;
const PROT_READ: c_int = 1;
const MAP_SHARED: c_int = 1;
const MAP_SIZE: usize = size_of::<AtomicI64>();
/// Linux x86-64 `SYS_clock_gettime` (`asm/unistd_64.h`).
const SYS_CLOCK_GETTIME: c_long = 228;
pub(crate) const NANOS_PER_SEC: i64 = 1_000_000_000;

/// Sentinel stored in [`CLOCK_PTR`] when `OPENTTD_NET_CLOCK_FILE` is unset or empty.
const CLOCK_DISABLED: *mut AtomicI64 = std::ptr::without_provenance_mut(1);

/// Map an 8-byte little-endian `AtomicI64` file at `c_path` without allocating on the heap.
///
/// # Safety
/// `c_path` must be a live NUL-terminated path string.
#[expect(
    unsafe_code,
    reason = "maps an 8-byte IPC clock file directly via POSIX open/lseek/mmap/close"
)]
unsafe fn map_clock_cstr(c_path: *const c_char) -> Result<*mut AtomicI64, &'static str> {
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

    // SAFETY: Caller guarantees `c_path` is a live NUL-terminated string.
    let fd = unsafe { open(c_path, O_RDONLY | O_CLOEXEC) };
    if fd < 0 {
        return Err("cannot open clock file");
    }

    // SAFETY: `fd` is an open regular file descriptor; `SEEK_END` queries its byte length.
    let length = unsafe { lseek(fd, 0, SEEK_END) };
    if !usize::try_from(length).is_ok_and(|len| len >= MAP_SIZE) {
        // SAFETY: `fd` is still open and owned by this function.
        let _ = unsafe { close(fd) };
        return Err("clock file must be at least 8 bytes");
    }

    // SAFETY: `fd` is an open readable file of at least 8 bytes, aligned to a page boundary
    // by `mmap`.
    let mapped = unsafe { mmap(std::ptr::null_mut(), MAP_SIZE, PROT_READ, MAP_SHARED, fd, 0) };
    // SAFETY: `fd` is owned here; closing it leaves the `MAP_SHARED` mapping intact.
    let _ = unsafe { close(fd) };

    let map_failed = std::ptr::without_provenance_mut(usize::MAX);
    if mapped == map_failed || mapped.is_null() {
        return Err("cannot mmap clock file");
    }
    Ok(mapped.cast())
}

/// Read-only shared mapping of an 8-byte little-endian `AtomicI64` offset in seconds.
#[cfg(test)]
pub(crate) struct ClockMap {
    ptr: *const AtomicI64,
}

#[cfg(test)]
impl ClockMap {
    /// Open `path` read-only, map its first 8 bytes `MAP_SHARED`, and close the file descriptor.
    #[expect(unsafe_code, reason = "delegates to map_clock_cstr on a live CString")]
    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        let c_path = CString::new(path.as_os_str().as_bytes())
            .map_err(|err| format!("clock path contains NUL ({err}): {}", path.display()))?;
        // SAFETY: `c_path` is a live NUL-terminated path string.
        let ptr = unsafe { map_clock_cstr(c_path.as_ptr()) }
            .map_err(|reason| format!("{reason}: {}", path.display()))?;
        Ok(Self { ptr })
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

#[cfg(test)]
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

/// Process-wide mapped clock pointer: null = uninitialized, [`CLOCK_DISABLED`] = unset,
/// otherwise a live `PROT_READ | MAP_SHARED` page mapping that stays mapped for process exit.
static CLOCK_PTR: AtomicPtr<AtomicI64> = AtomicPtr::new(std::ptr::null_mut());

/// Initialize [`CLOCK_PTR`] without allocating on the heap or calling `dlsym`, because `ASan`'s
/// allocator calls `clock_gettime` via `MonotonicNanoTime()` from inside `malloc`/`free`.
#[expect(
    unsafe_code,
    reason = "reads getenv and maps the IPC clock file with zero heap allocation"
)]
fn init_clock_ptr() -> *mut AtomicI64 {
    unsafe extern "C" {
        fn getenv(name: *const c_char) -> *const c_char;
        fn munmap(addr: *mut c_void, length: usize) -> c_int;
    }
    // SAFETY: NUL-terminated static string; glibc `getenv` scans `environ` without allocating.
    let raw = unsafe { getenv(c"OPENTTD_NET_CLOCK_FILE".as_ptr()) };
    // SAFETY: Non-null `raw` points to a NUL-terminated environment value.
    let empty = raw.is_null() || unsafe { *raw } == 0;
    let target = if empty {
        CLOCK_DISABLED
    } else {
        // SAFETY: `raw` is a live NUL-terminated environment value string.
        match unsafe { map_clock_cstr(raw) } {
            Ok(mapped) => mapped,
            Err(reason) => {
                write_stderr(b"net-preload: OPENTTD_NET_CLOCK_FILE: ");
                write_stderr(reason.as_bytes());
                write_stderr(b"\n");
                std::process::abort();
            }
        }
    };
    match CLOCK_PTR.compare_exchange(
        std::ptr::null_mut(),
        target,
        Ordering::AcqRel,
        Ordering::Acquire,
    ) {
        Ok(_) => target,
        Err(existing) => {
            if target != CLOCK_DISABLED {
                // SAFETY: Lost the one-time init race; unmap our duplicate mapping.
                let _ = unsafe { munmap(target.cast(), MAP_SIZE) };
            }
            existing
        }
    }
}

/// Current process-wide monotonic offset in seconds (`0` when `OPENTTD_NET_CLOCK_FILE` is unset).
///
/// Must not allocate on the heap or call `dlsym` because `ASan` calls `clock_gettime` while holding
/// internal allocator locks.
#[expect(
    unsafe_code,
    reason = "reads the shared AtomicI64 from the mapped page"
)]
pub(crate) fn offset_secs() -> i64 {
    let mut ptr = CLOCK_PTR.load(Ordering::Acquire);
    if ptr.is_null() {
        ptr = init_clock_ptr();
    }
    if ptr == CLOCK_DISABLED {
        return 0;
    }
    // SAFETY: `ptr` came from `map_clock_cstr` (`MAP_SIZE` bytes, page-aligned, never unmapped).
    unsafe { (*ptr).load(Ordering::Acquire) }
}

/// Call the kernel's `clock_gettime` directly via `SYS_clock_gettime`, bypassing any offset from
/// `OPENTTD_NET_CLOCK_FILE` and avoiding `dlsym` (which re-enters `ASan`'s allocator during
/// `MonotonicNanoTime()`).
#[expect(
    unsafe_code,
    reason = "invokes Linux SYS_clock_gettime directly without dlsym or heap allocation"
)]
pub(crate) fn real_clock_gettime(clock: c_int, tp: *mut TimeSpec) -> c_int {
    unsafe extern "C" {
        fn syscall(number: c_long, ...) -> c_long;
    }
    // SAFETY: Linux `SYS_clock_gettime(clockid_t, struct timespec *)` returns 0 or -1 (`errno`).
    let rc = unsafe { syscall(SYS_CLOCK_GETTIME, c_long::from(clock), tp) };
    if rc == 0 { 0 } else { -1 }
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
