/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What `os/unix/unix.cpp` and `os/windows/win32.cpp` say of folders and drives.
//!
//! Safety contract: a call of the system reads and writes only the local buffers it is given.

use super::FiosItems;
use std::path::Path;

/// `FiosIsRoot`: whether the path is a root directory.
pub(super) fn fios_is_root(path: &[u8]) -> bool {
    if cfg!(windows) {
        path.len() == 3 // C:\...
    } else {
        path == b"/"
    }
}

/// `FiosGetDrives`: add the drives to the list, of which this system has none.
#[cfg(unix)]
pub(super) const fn fios_get_drives(_: &mut FiosItems) {}

/// `FiosGetDrives`: add the drives to the list.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call over a local buffer")]
pub(super) fn fios_get_drives(file_list: &mut FiosItems) {
    use crate::fileio_type::FiosType;
    use crate::industrytype::NativeVec;
    use crate::table::strings::STR_JUST_RAW_STRING;
    use windows_sys::Win32::Storage::FileSystem::GetLogicalDriveStringsW;

    const SIZE: u32 = 256;
    let mut drives = [0_u16; SIZE as usize];
    // SAFETY: The module's contract; the buffer holds as many units as it is said to.
    unsafe { GetLogicalDriveStringsW(SIZE, drives.as_mut_ptr()) };
    for s in drives.split(|&unit| unit == 0) {
        // An empty string ends the list.
        let Some(&letter) = s.first() else {
            break;
        };
        let name = [letter.to_le_bytes()[0], b':'];
        file_list.push(super::FiosItem {
            r#type: FiosType::FIOS_TYPE_DRIVE,
            mtime: 0,
            title: super::encoded(STR_JUST_RAW_STRING, &name),
            name: NativeVec::from_vec(name.to_vec()),
        });
    }
}

/// `FiosIsHiddenFile`: whether the file or folder with this full path is hidden.
#[cfg(unix)]
pub(super) fn fios_is_hidden_file(path: &Path) -> bool {
    let path = crate::stdio::fs2ottd(path.as_os_str());
    let filename = path.rsplit(|&c| c == b'/').next().unwrap_or_default();
    filename.starts_with(b".")
}

/// `FiosIsHiddenFile`: whether the file or folder with this full path is hidden.
#[cfg(windows)]
#[expect(unsafe_code, reason = "system calls over a local string")]
pub(super) fn fios_is_hidden_file(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, GetFileAttributesW,
    };

    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: The module's contract. A file without attributes has every bit set.
    let attributes = without_disk_message(|| unsafe { GetFileAttributesW(path.as_ptr()) });
    attributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
}

/// `FiosGetDiskFreeSpace`: the free bytes where `path` is, if the system knows.
#[cfg(unix)]
#[expect(unsafe_code, reason = "a system call over a local string and record")]
pub(super) fn fios_get_disk_free_space(path: &[u8]) -> Option<u64> {
    let path = crate::stdio::c_string(path);
    let mut s = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: The module's contract.
    if unsafe { libc::statvfs(path.as_ptr(), s.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: The call succeeded, and filled the record.
    let s = unsafe { s.assume_init_ref() };
    #[allow(
        clippy::useless_conversion,
        reason = "the members are as wide as long, which has 32 bits on some systems"
    )]
    let (size, free) = (u64::from(s.f_frsize), u64::from(s.f_bavail));
    Some(size.wrapping_mul(free))
}

/// `FiosGetDiskFreeSpace`: the free bytes where `path` is, if the system knows.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call over a local string and number")]
pub(super) fn fios_get_disk_free_space(path: &[u8]) -> Option<u64> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let path = crate::stdio::ottd2fs_terminated(path);
    let mut bytes_free = 0;
    let retval = without_disk_message(|| {
        // SAFETY: The module's contract; the last two results are not asked for.
        unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &raw mut bytes_free, null_mut(), null_mut()) }
    });
    (retval != 0).then_some(bytes_free)
}

/// Call the system with its 'no-disk' message box disabled.
#[cfg(windows)]
#[expect(unsafe_code, reason = "system calls without a precondition")]
fn without_disk_message<R>(call: impl FnOnce() -> R) -> R {
    use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetErrorMode};
    // SAFETY: The module's contract.
    let sem = unsafe { SetErrorMode(SEM_FAILCRITICALERRORS) };
    let result = call();
    // SAFETY: The module's contract. This restores the previous setting.
    unsafe { SetErrorMode(sem) };
    result
}
