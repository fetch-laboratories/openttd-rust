/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Hiding system certificate stores under `OPENTTD_GUI_NO_CERTS=1` so HTTP mirror downloads fail
//! synchronously on the game thread and fall back to TCP without spawning `ottd:http` under
//! `RLIMIT_NPROC = 0`.

use std::ffi::{CStr, c_char, c_int, c_uint, c_void};

/// `ENOENT` on Linux.
const ENOENT: c_int = 2;

/// Certificate files and directories probed by `NetworkHTTPInitialize`
/// (`src/network/core/http_curl.cpp` and `rust/openttd-kernels/src/http_curl.rs`).
const CERTIFICATE_PATHS: [&[u8]; 9] = [
    b"/etc/ssl/certs/ca-certificates.crt",
    b"/etc/pki/tls/certs/ca-bundle.crt",
    b"/etc/ssl/ca-bundle.pem",
    b"/etc/pki/tls/cacert.pem",
    b"/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
    b"/etc/ssl/cert.pem",
    b"/etc/ssl/certs",
    b"/etc/pki/tls/certs",
    b"/system/etc/security/cacerts",
];

/// Whether `path` names a system certificate store that should be hidden for this run.
///
/// # Safety
/// `path` must be null or a valid NUL-terminated C string.
#[expect(unsafe_code, reason = "reads the C path passed to a stat call")]
unsafe fn is_hidden(path: *const c_char) -> bool {
    if path.is_null() || std::env::var_os("OPENTTD_GUI_NO_CERTS").is_none_or(|value| value != "1") {
        return false;
    }
    // SAFETY: Caller guarantees `path` is a valid NUL-terminated C string when non-null.
    let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
    CERTIFICATE_PATHS.contains(&bytes)
}

/// Forward `stat` to libc, or report `ENOENT` for hidden certificate paths.
///
/// # Safety
/// `path` and `place` must satisfy the C library's contract for `stat`.
#[expect(unsafe_code, reason = "forwards to the C library's stat function")]
pub(crate) unsafe fn stat(path: *const c_char, place: *mut c_void) -> c_int {
    type Stat = unsafe extern "C" fn(*const c_char, *mut c_void) -> c_int;
    // SAFETY: Caller guarantees `path` is valid for `stat`.
    if unsafe { is_hidden(path) } {
        crate::set_errno(ENOENT);
        return -1;
    }
    // SAFETY: The C library declares `stat` with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, Stat>(crate::next(c"stat")) };
    // SAFETY: Caller guarantees `path` and `place` meet `stat`'s contract.
    unsafe { real(path, place) }
}

/// Forward `stat64` to libc, or report `ENOENT` for hidden certificate paths.
///
/// # Safety
/// `path` and `place` must satisfy the C library's contract for `stat64`.
#[expect(unsafe_code, reason = "forwards to the C library's stat64 function")]
pub(crate) unsafe fn stat64(path: *const c_char, place: *mut c_void) -> c_int {
    type Stat64 = unsafe extern "C" fn(*const c_char, *mut c_void) -> c_int;
    // SAFETY: Caller guarantees `path` is valid for `stat64`.
    if unsafe { is_hidden(path) } {
        crate::set_errno(ENOENT);
        return -1;
    }
    // SAFETY: The C library declares `stat64` with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, Stat64>(crate::next(c"stat64")) };
    // SAFETY: Caller guarantees `path` and `place` meet `stat64`'s contract.
    unsafe { real(path, place) }
}

/// Forward `statx` to libc, or report `ENOENT` for hidden certificate paths.
///
/// # Safety
/// `path` and `place` must satisfy the C library's contract for `statx`.
#[expect(unsafe_code, reason = "forwards to the C library's statx function")]
pub(crate) unsafe fn statx(
    dirfd: c_int,
    path: *const c_char,
    flags: c_int,
    mask: c_uint,
    place: *mut c_void,
) -> c_int {
    type Statx = unsafe extern "C" fn(c_int, *const c_char, c_int, c_uint, *mut c_void) -> c_int;
    // SAFETY: Caller guarantees `path` is valid for `statx`.
    if unsafe { is_hidden(path) } {
        crate::set_errno(ENOENT);
        return -1;
    }
    // SAFETY: The C library declares `statx` with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, Statx>(crate::next(c"statx")) };
    // SAFETY: Caller guarantees all arguments meet `statx`'s contract.
    unsafe { real(dirfd, path, flags, mask, place) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::path::Path;

    const AT_FDCWD: c_int = -100;
    const STATX_BASIC_STATS: c_uint = 0x7FF;

    #[expect(unsafe_code, reason = "calls the stat family interposers under test")]
    fn call_all(path: &CStr) -> [(c_int, Option<i32>); 3] {
        let mut buf = [0_u64; 32];
        let ptr = buf.as_mut_ptr().cast::<c_void>();
        // SAFETY: `path` is NUL-terminated and `buf` is 256 bytes and 8-byte aligned, covering
        // `struct stat` (144 B) on x86-64.
        let r_stat = unsafe { stat(path.as_ptr(), ptr) };
        let e_stat = std::io::Error::last_os_error().raw_os_error();
        // SAFETY: `path` is NUL-terminated and `buf` is 256 bytes and 8-byte aligned, covering
        // `struct stat64` (144 B) on x86-64.
        let r_stat64 = unsafe { stat64(path.as_ptr(), ptr) };
        let e_stat64 = std::io::Error::last_os_error().raw_os_error();
        // SAFETY: `path` is NUL-terminated and `buf` is 256 bytes and 8-byte aligned, covering
        // `struct statx` (256 B) on x86-64.
        let r_statx = unsafe { statx(AT_FDCWD, path.as_ptr(), 0, STATX_BASIC_STATS, ptr) };
        let e_statx = std::io::Error::last_os_error().raw_os_error();
        [(r_stat, e_stat), (r_stat64, e_stat64), (r_statx, e_statx)]
    }

    #[expect(
        unsafe_code,
        reason = "modifies process env in an isolated test process"
    )]
    #[test]
    fn hides_certificate_paths_when_enabled_and_passes_others_through() {
        // SAFETY: Each Cargo test runs in its own process (`tools/test_processes.py`).
        unsafe { std::env::set_var("OPENTTD_GUI_NO_CERTS", "1") };

        for path in CERTIFICATE_PATHS {
            let cpath = CString::new(path).expect("certificate path has no NUL");
            for (rc, err) in call_all(&cpath) {
                assert_eq!(rc, -1, "expected failure for {cpath:?}");
                assert_eq!(err, Some(ENOENT), "expected ENOENT for {cpath:?}");
            }
        }

        // Non-certificate paths always pass through even when hiding is enabled.
        for (rc, _) in call_all(c"/etc") {
            assert_eq!(rc, 0, "expected /etc to pass through");
        }
    }

    #[expect(
        unsafe_code,
        reason = "modifies process env in an isolated test process"
    )]
    #[test]
    fn passes_certificate_paths_through_when_unset_or_zero() {
        let existing = CERTIFICATE_PATHS
            .iter()
            .copied()
            .find(|p| Path::new(std::str::from_utf8(p).expect("utf-8")).exists())
            .expect("host has at least one standard Linux certificate path");
        let cpath = CString::new(existing).expect("certificate path has no NUL");

        // SAFETY: Each Cargo test runs in its own process (`tools/test_processes.py`).
        unsafe { std::env::remove_var("OPENTTD_GUI_NO_CERTS") };
        for (rc, _) in call_all(&cpath) {
            assert_eq!(rc, 0, "expected pass-through when unset for {cpath:?}");
        }

        // SAFETY: Each Cargo test runs in its own process (`tools/test_processes.py`).
        unsafe { std::env::set_var("OPENTTD_GUI_NO_CERTS", "0") };
        for (rc, _) in call_all(&cpath) {
            assert_eq!(rc, 0, "expected pass-through when 0 for {cpath:?}");
        }
    }
}
