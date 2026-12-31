/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

// What is ported from Breakpad is under this license:
//
// Copyright 2006 Google LLC
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are
// met:
//
//     * Redistributions of source code must retain the above copyright
// notice, this list of conditions and the following disclaimer.
//     * Redistributions in binary form must reproduce the above
// copyright notice, this list of conditions and the following disclaimer
// in the documentation and/or other materials provided with the
// distribution.
//     * Neither the name of Google LLC nor the names of its
// contributors may be used to endorse or promote products derived from
// this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
// "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
// LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
// A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
// OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
// LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
// DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
// THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
// (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
// OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

//! `CrashLog::WriteCrashDump` on Windows, where Breakpad had the system write the dump.
//!
//! This is `google_breakpad::ExceptionHandler::WriteMinidump`
//! (`client/windows/handler/exception_handler.cc`). A thread made for it calls the system, so
//! that the stack of the one that asks stands still. As in the original, the dump names the place
//! that asks for it, and not the crash.
//!
//! Safety contract, beside that of the parent module: the thread that asks waits until the other
//! has ended, so what its frame holds lives as long as both use it. Each call of the system
//! reads and writes only the variables it is given, for its own duration.

use super::windows::{Context, size_of_record};
use crate::library_loader::{close_library, get_symbol, open_library};
use crate::stdio::ottd2fs_terminated;
use std::ffi::c_void;
use std::mem::transmute;
use std::ptr::{NonNull, null, null_mut, with_exposed_provenance};
use windows_sys::Win32::Foundation::{
    CloseHandle, FALSE, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    STATUS_NONCONTINUABLE_EXCEPTION, TRUE,
};
use windows_sys::Win32::Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL};
use windows_sys::Win32::System::Diagnostics::Debug;
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, EXCEPTION_POINTERS, EXCEPTION_RECORD, MINIDUMP_CALLBACK_INFORMATION,
    MINIDUMP_CALLBACK_INPUT, MINIDUMP_CALLBACK_OUTPUT, MINIDUMP_CALLBACK_OUTPUT_0,
    MINIDUMP_CALLBACK_OUTPUT_0_0, MINIDUMP_CALLBACK_OUTPUT_0_1, MINIDUMP_EXCEPTION_INFORMATION,
    MINIDUMP_TYPE, MINIDUMP_USER_STREAM, MINIDUMP_USER_STREAM_INFORMATION, MiniDumpNormal,
    RtlCaptureContext,
};
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, VirtualQueryEx};
use windows_sys::Win32::System::Threading::{
    CreateThread, GetCurrentProcess, GetCurrentThreadId, GetProcessId, INFINITE,
    WaitForSingleObject,
};
use windows_sys::core::{BOOL, GUID};

type MiniDumpWriteDump = unsafe extern "system" fn(
    HANDLE,
    u32,
    HANDLE,
    MINIDUMP_TYPE,
    *const MINIDUMP_EXCEPTION_INFORMATION,
    *const MINIDUMP_USER_STREAM_INFORMATION,
    *const MINIDUMP_CALLBACK_INFORMATION,
) -> BOOL;

/// `MD_BREAKPAD_INFO_STREAM`: the type of the stream that holds a [`BreakpadInfo`].
const BREAKPAD_INFO_STREAM: u32 = 0x4767_0001;

/// `MD_BREAKPAD_INFO_VALID_DUMP_THREAD_ID`.
const VALID_DUMP_THREAD_ID: u32 = 1 << 0;
/// `MD_BREAKPAD_INFO_VALID_REQUESTING_THREAD_ID`.
const VALID_REQUESTING_THREAD_ID: u32 = 1 << 1;

/// `MDRawBreakpadInfo`: which threads wrote the dump and asked for it, for those who read it.
#[repr(C)]
struct BreakpadInfo {
    /// Whether each of the two is valid, a bit for each.
    validity: u32,
    dump_thread_id: u32,
    requesting_thread_id: u32,
}

/// `AppMemory`: a part of the memory that the dump holds beside what the system puts there.
#[derive(Clone, Copy)]
struct AppMemory {
    ptr: u64,
    length: u32,
}

/// What the thread that writes the dump gets, and its answer.
struct Request<'a> {
    minidump_write_dump: MiniDumpWriteDump,
    path: &'a [u16],
    requesting_thread_id: u32,
    exinfo: *mut EXCEPTION_POINTERS,
    written: bool,
}

/// `ExceptionHandler::UpdateNextID`: a new name, from `UuidCreate` of the system's `rpcrt4.dll`,
/// or of zeros without it.
#[expect(unsafe_code, reason = "gives the library's function its type")]
fn next_minidump_id() -> String {
    type UuidCreate = unsafe extern "system" fn(*mut GUID) -> i32;
    let mut id = GUID::from_u128(0);
    if let Ok(rpcrt4) = open_library(b"rpcrt4.dll") {
        if let Ok(function) = get_symbol(rpcrt4, b"UuidCreate") {
            // SAFETY: The module's contract; the type is what `rpcdce.h` declares for the name.
            unsafe { transmute::<NonNull<c_void>, UuidCreate>(function)(&raw mut id) };
        }
        close_library(rpcrt4);
    }
    let [a, b, node @ ..] = id.data4;
    let node = node.map(|byte| format!("{byte:02x}")).concat();
    format!(
        "{:08x}-{:04x}-{:04x}-{a:02x}{b:02x}-{node}",
        id.data1, id.data2, id.data3
    )
}

/// `ExceptionHandler::WriteMinidump`: write a dump of this process to a new file in the directory
/// `dump_path`. Returns the file's name, and whether the system wrote it.
pub(super) fn write_minidump(dump_path: &[u8]) -> (Vec<u8>, bool) {
    let path = [dump_path, b"/", next_minidump_id().as_bytes(), b".dmp"].concat();
    let written = write_minidump_to(&path);
    (path, written)
}

/// `WriteMinidump` and `WriteMinidumpOnHandlerThread`, to a new file at `path`.
#[expect(
    unsafe_code,
    reason = "gives the library's function its type and calls the system over local records"
)]
fn write_minidump_to(path: &[u8]) -> bool {
    /// `kExceptionHandlerThreadInitialStackSize`.
    const STACK_SIZE: usize = 64 * 1024;

    let Ok(dbghelp) = open_library(b"dbghelp.dll") else {
        return false;
    };
    let Ok(function) = get_symbol(dbghelp, b"MiniDumpWriteDump") else {
        close_library(dbghelp);
        return false;
    };

    // Make up an exception record for the current thread and CPU context to make it possible for
    // the crash processor to classify these as do regular crashes, and to make it humane for
    // developers to analyze them.
    let mut exception_record = EXCEPTION_RECORD {
        ExceptionCode: STATUS_NONCONTINUABLE_EXCEPTION,
        ..Default::default()
    };
    let mut exception_context = Context(CONTEXT::default());
    let path = ottd2fs_terminated(path);
    // SAFETY: The module's contract; the type is what `minidumpapiset.h` declares for the name.
    let written = unsafe {
        RtlCaptureContext(&raw mut exception_context.0);
        let mut exinfo = EXCEPTION_POINTERS {
            ExceptionRecord: &raw mut exception_record,
            ContextRecord: &raw mut exception_context.0,
        };
        let mut request = Request {
            minidump_write_dump: transmute::<NonNull<c_void>, MiniDumpWriteDump>(function),
            path: &path,
            requesting_thread_id: GetCurrentThreadId(),
            exinfo: &raw mut exinfo,
            written: false,
        };
        let request = &raw mut request;
        let thread = CreateThread(
            null(),
            STACK_SIZE,
            Some(handler_thread_main),
            request.cast(),
            0,
            null_mut(),
        );
        if !thread.is_null() {
            WaitForSingleObject(thread, INFINITE);
            CloseHandle(thread);
        }
        (*request).written
    };
    close_library(dbghelp);
    written
}

/// `ExceptionHandler::ExceptionHandlerThreadMain`, for its one request.
#[expect(unsafe_code, reason = "the entry of a thread of the system")]
unsafe extern "system" fn handler_thread_main(request: *mut c_void) -> u32 {
    // SAFETY: The module's contract: the thread that asks only waits.
    let request = unsafe { &mut *request.cast::<Request<'_>>() };
    request.written = write_minidump_with_exception(request);
    0
}

/// Say in a test why the call failed, which Breakpad keeps to itself: the test sees one `false`.
fn report_error(call: &str) {
    if cfg!(test) {
        eprintln!("{call}: {}", std::io::Error::last_os_error());
    }
}

/// `ExceptionHandler::WriteMinidumpWithExceptionForProcess`, of this process.
#[expect(unsafe_code, reason = "system calls over local records")]
fn write_minidump_with_exception(request: &Request<'_>) -> bool {
    // SAFETY: The module's contract; the path is terminated.
    unsafe {
        let process = GetCurrentProcess();
        let dump_file = CreateFileW(
            request.path.as_ptr(),
            GENERIC_WRITE,
            0, // no sharing
            null(),
            CREATE_NEW, // fail if exists
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        );
        if dump_file == INVALID_HANDLE_VALUE {
            report_error("CreateFileW");
            return false;
        }

        let except_info = MINIDUMP_EXCEPTION_INFORMATION {
            ThreadId: request.requesting_thread_id,
            ExceptionPointers: request.exinfo,
            ClientPointers: FALSE,
        };

        // Add an MDRawBreakpadInfo stream to the minidump, to provide additional information
        // about the exception handler to the Breakpad processor.
        let mut breakpad_info = BreakpadInfo {
            validity: VALID_DUMP_THREAD_ID | VALID_REQUESTING_THREAD_ID,
            dump_thread_id: GetCurrentThreadId(),
            requesting_thread_id: request.requesting_thread_id,
        };
        let mut user_stream = MINIDUMP_USER_STREAM {
            Type: BREAKPAD_INFO_STREAM,
            BufferSize: size_of_record::<BreakpadInfo>(),
            Buffer: (&raw mut breakpad_info).cast(),
        };
        let user_streams = MINIDUMP_USER_STREAM_INFORMATION {
            UserStreamCount: 1,
            UserStreamArray: &raw mut user_stream,
        };

        let mut memory = instruction_memory(process, (*(*request.exinfo).ContextRecord).Rip);
        let callback = MINIDUMP_CALLBACK_INFORMATION {
            CallbackRoutine: Some(minidump_write_dump_callback),
            CallbackParam: (&raw mut memory).cast(),
        };

        let success = (request.minidump_write_dump)(
            process,
            GetProcessId(process),
            dump_file,
            MiniDumpNormal,
            &raw const except_info,
            &raw const user_streams,
            &raw const callback,
        ) == TRUE;
        if !success {
            report_error("MiniDumpWriteDump");
        }

        CloseHandle(dump_file);
        success
    }
}

/// Older versions of `DbgHelp.dll` don't correctly put the memory around the faulting
/// instruction pointer into the minidump. [`minidump_write_dump_callback`] will ensure that it
/// gets included.
#[expect(unsafe_code, reason = "a system call over a local record")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "reinterpret_cast<LPCVOID>(instruction_pointer)"
)]
fn instruction_memory(process: HANDLE, instruction_pointer: u64) -> Option<AppMemory> {
    // Find a memory region of 256 bytes centered on the faulting instruction pointer.
    const IP_MEMORY_SIZE: u64 = 256;
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: The module's contract: the address is only looked up.
    let found = unsafe {
        VirtualQueryEx(
            process,
            with_exposed_provenance(instruction_pointer as usize),
            &raw mut info,
            size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    if found == 0 || info.State != MEM_COMMIT {
        return None;
    }
    // Attempt to get 128 bytes before and after the instruction pointer, but settle for
    // whatever's available up to the boundaries of the memory region.
    let region = info.BaseAddress.addr() as u64;
    let base = region.max(instruction_pointer.wrapping_sub(IP_MEMORY_SIZE / 2));
    let end_of_range = region
        .wrapping_add(info.RegionSize as u64)
        .min(instruction_pointer.wrapping_add(IP_MEMORY_SIZE / 2));
    let length = u32::try_from(end_of_range.wrapping_sub(base)).ok()?;
    Some(AppMemory { ptr: base, length })
}

/// `ExceptionHandler::MinidumpWriteDumpCallback`. `context` is the memory still to include.
#[expect(unsafe_code, reason = "a callback of the system over its records")]
unsafe extern "system" fn minidump_write_dump_callback(
    context: *mut c_void,
    callback_input: *const MINIDUMP_CALLBACK_INPUT,
    callback_output: *mut MINIDUMP_CALLBACK_OUTPUT,
) -> BOOL {
    // SAFETY: The module's contract: the system passes live records, whose members have no
    // alignment, and the context of `write_minidump_with_exception`.
    unsafe {
        match (*callback_input).CallbackType.cast_signed() {
            Debug::MemoryCallback => {
                let Some(memory) = (*context.cast::<Option<AppMemory>>()).take() else {
                    return FALSE;
                };
                // Include the specified memory region.
                (*callback_output).Anonymous = MINIDUMP_CALLBACK_OUTPUT_0 {
                    Anonymous1: MINIDUMP_CALLBACK_OUTPUT_0_0 {
                        MemoryBase: memory.ptr,
                        MemorySize: memory.length,
                    },
                };
                TRUE
            }
            // Include all modules and all threads.
            Debug::IncludeModuleCallback
            | Debug::ModuleCallback
            | Debug::IncludeThreadCallback
            | Debug::ThreadCallback => TRUE,
            // Stop receiving cancel callbacks.
            Debug::CancelCallback => {
                (*callback_output).Anonymous = MINIDUMP_CALLBACK_OUTPUT_0 {
                    Anonymous2: MINIDUMP_CALLBACK_OUTPUT_0_1 {
                        CheckCancel: FALSE,
                        Cancel: FALSE,
                    },
                };
                TRUE
            }
            // Ignore other callback types.
            _ => FALSE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Newer libraries put the same bytes into a dump by themselves, so no dump shows this.
    #[test]
    #[expect(unsafe_code, reason = "calls the callback as the system does")]
    fn the_callback_gives_the_memory_around_the_instruction_once() {
        // The middle of a page of this program's code: the memory is cut at the start of the page,
        // and the linker may put a function there.
        let instruction = (write_minidump_to as *const () as u64 & !0xFFF) + 0x800;
        // SAFETY: A call without a precondition.
        let mut memory = instruction_memory(unsafe { GetCurrentProcess() }, instruction);
        let input = MINIDUMP_CALLBACK_INPUT {
            CallbackType: 5, // MemoryCallback
            ..Default::default()
        };
        let mut ask = || {
            let mut output = MINIDUMP_CALLBACK_OUTPUT::default();
            // SAFETY: The records are live, and the member read is the one of this type.
            unsafe {
                let answer = minidump_write_dump_callback(
                    (&raw mut memory).cast(),
                    &raw const input,
                    &raw mut output,
                );
                let region = output.Anonymous.Anonymous1;
                (answer, region.MemoryBase, region.MemorySize)
            }
        };
        assert_eq!(ask(), (1, instruction - 128, 256));
        assert_eq!(ask().0, 0);
        assert!(instruction_memory(std::ptr::null_mut(), instruction).is_none());
    }
}
