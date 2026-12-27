/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `os/windows/win32.cpp`: implementation of MS Windows system calls.

use std::ffi::c_void;
use windows_sys::Win32::Globalization::{CP_UTF8, MultiByteToWideChar};

/// `convert_to_fs`: convert from `OpenTTD`'s encoding to that of the environment in UNICODE.
/// `OpenTTD` encoding is UTF8, local is wide. `src` is the string that will be converted and
/// `dst_buf` the buffer that will receive the converted string. Returns the start of `dst_buf`;
/// if conversion fails the string is of zero-length.
#[expect(unsafe_code, reason = "a system call over two live buffers")]
pub(crate) fn convert_to_fs(src: &[u8], dst_buf: &mut [u16]) -> *const u16 {
    let size = i32::try_from(src.len()).unwrap_or(i32::MAX);
    let room = i32::try_from(dst_buf.len().saturating_sub(1)).unwrap_or(i32::MAX);
    // SAFETY: Both buffers are live for the lengths given.
    let len =
        unsafe { MultiByteToWideChar(CP_UTF8, 0, src.as_ptr(), size, dst_buf.as_mut_ptr(), room) };
    if let Some(end) = dst_buf.get_mut(usize::try_from(len).unwrap_or(0)) {
        *end = 0;
    }

    dst_buf.as_ptr()
}

/// The function that [`guard`] enters: it calls `body(data)` and returns 0, or
/// the code of a structured exception that no frame below handled and that ended the call, with
/// bit 32 set. The scope entry and its filter, the
/// constant `EXCEPTION_EXECUTE_HANDLER`, are what the compiler of the original makes of
/// `__try` and `__except`; Rust has no form of them.
macro_rules! define_seh_guard {
    () => {
        #[expect(unsafe_code, reason = "the frame of a structured exception handler")]
        const _: () = {
            // An attribute on `global_asm!` itself has no effect, and a block cannot hold it.
            mod frame {
                std::arch::global_asm!(
                    ".def openttd_seh_guard",
                    ".scl 2",
                    ".type 32",
                    ".endef",
                    ".text",
                    ".globl openttd_seh_guard",
                    ".p2align 4",
                    "openttd_seh_guard:",
                    ".seh_proc openttd_seh_guard",
                    "sub rsp, 40",
                    ".seh_stackalloc 40",
                    ".seh_endprologue",
                    ".Lopenttd_seh_guard_begin:",
                    "mov rax, rcx",
                    "mov rcx, rdx",
                    "call rax",
                    // The address the call returns to is inside the guarded range.
                    "nop",
                    ".Lopenttd_seh_guard_end:",
                    "xor eax, eax",
                    "add rsp, 40",
                    "ret",
                    // The unwinder leaves the exception's code in eax.
                    ".Lopenttd_seh_guard_except:",
                    "mov eax, eax",
                    "bts rax, 32",
                    "add rsp, 40",
                    "ret",
                    ".seh_handler __C_specific_handler, @unwind, @except",
                    ".seh_handlerdata",
                    ".long 1",
                    ".long .Lopenttd_seh_guard_begin@IMGREL",
                    ".long .Lopenttd_seh_guard_end@IMGREL",
                    ".long 1",
                    ".long .Lopenttd_seh_guard_except@IMGREL",
                    ".text",
                    ".seh_endproc",
                );
            }
        };
    };
}
define_seh_guard!();

/// `__try { body(); } __except (EXCEPTION_EXECUTE_HANDLER) {}`: `body` returned, or what
/// `GetExceptionCode()` gives in the handler. An exception that it raises, as by an access
/// violation, ends it where it is, and nothing it owns is dropped.
#[expect(unsafe_code, reason = "calls the body through the guard's frame")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetExceptionCode()'s DWORD is the low half of what the frame returns"
)]
pub(crate) fn guard<F: FnMut()>(mut body: F) -> Result<(), u32> {
    unsafe extern "C-unwind" {
        fn openttd_seh_guard(
            body: unsafe extern "C-unwind" fn(*mut c_void),
            data: *mut c_void,
        ) -> u64;
    }
    /// Call the closure at `data`.
    ///
    /// # Safety
    /// `data` is a live `F` that nothing else uses.
    unsafe extern "C-unwind" fn call<F: FnMut()>(data: *mut c_void) {
        // SAFETY: This function's contract.
        unsafe { (*data.cast::<F>())() }
    }
    // SAFETY: The guard passes the closure of this frame to the function of its type.
    let ended = unsafe { openttd_seh_guard(call::<F>, (&raw mut body).cast()) };
    if ended == 0 {
        return Ok(());
    }
    Err(ended as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
    use windows_sys::Win32::System::Diagnostics::Debug::RaiseException;

    /// `RaiseException(code, 0, 0, nullptr)`.
    #[expect(unsafe_code, reason = "a system call without a precondition")]
    fn raise(code: u32) {
        // SAFETY: It has no arguments.
        unsafe { RaiseException(code, 0, 0, std::ptr::null()) };
    }

    #[test]
    fn a_guard_returns_from_every_exception_and_works_again() {
        const CPP_EXCEPTION: u32 = 0xE06D_7363;
        let mut calls = 0;
        assert_eq!(guard(|| calls += 1), Ok(()));
        // A code of 0 differs from a normal end too.
        for code in [EXCEPTION_ACCESS_VIOLATION.cast_unsigned(), CPP_EXCEPTION, 0] {
            let mut returned = false;
            let guarded = guard(|| {
                raise(code);
                returned = true;
            });
            assert_eq!(guarded, Err(code));
            assert!(!returned);
            // An inner guard takes the exception, and the outer one sees a normal end.
            let inner = guard(|| assert_eq!(guard(|| raise(code)), Err(code)));
            assert_eq!(inner, Ok(()));
        }
        assert_eq!(guard(|| calls += 1), Ok(()));
        assert_eq!(calls, 2);
    }

    #[test]
    fn a_text_is_converted_where_it_fits() {
        let mut buffer = [7_u16; 4];
        convert_to_fs("a\u{e4}".as_bytes(), &mut buffer);
        assert_eq!(buffer, [0x61, 0xE4, 0, 7]);
        convert_to_fs(b"abcd", &mut buffer);
        assert_eq!(buffer[0], 0);
    }
}
