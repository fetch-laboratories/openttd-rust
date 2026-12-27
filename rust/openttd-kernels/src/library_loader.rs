/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `library_loader.h`: functions/types related to loading libraries dynamically
//! (`os/unix/library_loader_unix.cpp`, `os/windows/library_loader_win.cpp`).
//!
//! Safety contract: a handle is one that [`open_library`] returned and [`close_library`] has not
//! taken back. Each call of the system reads only the strings it is given, for its own duration.

use crate::news_func::Sink;
use crate::services::ByteSpan;
use std::ffi::c_void;
use std::ptr::NonNull;

/// The text of the last error of the loader on this thread.
#[cfg(unix)]
#[expect(unsafe_code, reason = "reads the loader's string")]
fn get_load_error() -> Vec<u8> {
    // SAFETY: The callers' last call of the loader failed, so there is a string, which lives
    // until the thread's next call.
    unsafe { std::ffi::CStr::from_ptr(libc::dlerror()) }
        .to_bytes()
        .to_vec()
}

/// `GetLoadError`.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call without arguments")]
fn get_load_error() -> Vec<u8> {
    // SAFETY: The module's contract.
    let error_code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
    crate::os_abstraction::system_message(error_code)
        .unwrap_or_else(|| format!("Unknown error {error_code}").into_bytes())
}

/// `LibraryLoader::OpenLibrary`: open the library with the given filename, or its error.
#[cfg(unix)]
#[expect(unsafe_code, reason = "a system call over a local string")]
pub(crate) fn open_library(filename: &[u8]) -> Result<NonNull<c_void>, Vec<u8>> {
    let filename = crate::stdio::c_string(filename);
    // SAFETY: The module's contract. What a library does when it loads is the player's choice.
    let h = unsafe { libc::dlopen(filename.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    NonNull::new(h).ok_or_else(get_load_error)
}

/// `LibraryLoader::OpenLibrary`: open the library with the given filename, or its error.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call over a local string")]
pub(crate) fn open_library(filename: &[u8]) -> Result<NonNull<c_void>, Vec<u8>> {
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
    let filename = crate::stdio::ottd2fs_terminated(filename);
    // SAFETY: The module's contract. What a library does when it loads is the player's choice.
    let h = unsafe { LoadLibraryW(filename.as_ptr()) };
    NonNull::new(h).ok_or_else(get_load_error)
}

/// `LibraryLoader::CloseLibrary`: close the library.
#[expect(unsafe_code, reason = "gives the handle back to the system")]
pub(crate) fn close_library(handle: NonNull<c_void>) {
    // SAFETY: The module's contract.
    #[cfg(unix)]
    unsafe {
        libc::dlclose(handle.as_ptr())
    };
    // SAFETY: The module's contract.
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::Foundation::FreeLibrary(handle.as_ptr())
    };
}

/// `LibraryLoader::GetSymbol`: get a symbol from the library, or the error.
#[expect(unsafe_code, reason = "a system call over a local string")]
pub(crate) fn get_symbol(
    handle: NonNull<c_void>,
    symbol_name: &[u8],
) -> Result<NonNull<c_void>, Vec<u8>> {
    let symbol_name = crate::stdio::c_string(symbol_name);
    // SAFETY: The module's contract.
    #[cfg(unix)]
    let p = unsafe { libc::dlsym(handle.as_ptr(), symbol_name.as_ptr()) };
    // SAFETY: The module's contract.
    #[cfg(windows)]
    let p = unsafe {
        windows_sys::Win32::System::LibraryLoader::GetProcAddress(
            handle.as_ptr(),
            symbol_name.as_ptr().cast(),
        )
    }
    .map_or(std::ptr::null_mut(), |p| p as *mut c_void);
    NonNull::new(p).ok_or_else(get_load_error)
}

/// Pass the address on, or null after its error went to `sink`.
fn or_error(
    result: Result<NonNull<c_void>, Vec<u8>>,
    sink: Sink,
    target: *mut c_void,
) -> *mut c_void {
    match result {
        Ok(address) => address.as_ptr(),
        Err(error) => {
            sink(target, error.as_ptr(), error.len());
            std::ptr::null_mut()
        }
    }
}

/// [`open_library`], for the C++ class of the Windows sources.
///
/// # Safety
/// `filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_open_library(
    filename: ByteSpan,
    sink: Sink,
    target: *mut c_void,
) -> *mut c_void {
    // SAFETY: This function's contract.
    or_error(open_library(unsafe { filename.bytes() }), sink, target)
}

/// [`close_library`], for the C++ class.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_close_library(handle: NonNull<c_void>) {
    close_library(handle);
}

/// [`get_symbol`], for the C++ class.
///
/// # Safety
/// `symbol_name` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_get_library_symbol(
    handle: NonNull<c_void>,
    symbol_name: ByteSpan,
    sink: Sink,
    target: *mut c_void,
) -> *mut c_void {
    // SAFETY: This function's contract.
    let symbol_name = unsafe { symbol_name.bytes() };
    or_error(get_symbol(handle, symbol_name), sink, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A library that every process of this system can load, and a function of it.
    const LIBRARY: (&[u8], &[u8]) = if cfg!(windows) {
        (b"kernel32.dll", b"GetTickCount")
    } else {
        (b"libm.so.6", b"cosf")
    };

    /// `Unknown error {}` of the `DWORD` that `GetLastError` returns. Bit 29 marks a code that the
    /// system defines no text for.
    #[cfg(windows)]
    #[test]
    #[expect(unsafe_code, reason = "stores this thread's last error")]
    fn an_error_without_a_text_has_its_unsigned_number() {
        // SAFETY: The call takes a number.
        unsafe { windows_sys::Win32::Foundation::SetLastError(0xE000_0001) };
        assert_eq!(get_load_error(), b"Unknown error 3758096385");
    }

    #[test]
    fn a_library_opens_and_what_is_missing_has_the_text_of_the_system() {
        let library = open_library(LIBRARY.0).expect("a library of the system");
        get_symbol(library, LIBRARY.1).expect("its function");
        let missing = get_symbol(library, b"no_such_symbol").expect_err("no such function");
        close_library(library);
        let absent = open_library(b"no-such-library").expect_err("no such file");

        let texts = [missing, absent].map(|text| String::from_utf8_lossy(&text).into_owned());
        if cfg!(windows) {
            // The text is in the language of the system.
            assert!(texts.iter().all(|text| !text.is_empty()));
            assert_ne!(texts[0], texts[1]);
        } else {
            assert!(texts[0].ends_with("undefined symbol: no_such_symbol"));
            assert_eq!(
                texts[1],
                "no-such-library: cannot open shared object file: No such file or directory"
            );
        }
    }
}
