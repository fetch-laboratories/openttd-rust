/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

// What is ported from Breakpad is under this license:
//
// Copyright 2010 Google LLC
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

//! `CrashLog::WriteCrashDump` with Breakpad: the dump of a crash on Linux.
//!
//! The writer is the installed library's, which `CMake` finds and the feature `breakpad` names.
//! What `google_breakpad::ExceptionHandler` does around it is here
//! (`client/linux/handler/exception_handler.cc`, `WriteMinidump` and `GenerateDump`): no process
//! can stop and read itself, so a child that `clone` makes writes the dump of its parent. As in
//! the original, the dump names the place that asks for it, and not the crash.
//!
//! Safety contract, beside that of the parent module: a call of the system reads and writes
//! only the variables it is given, for its own duration.

use crate::stdio::c_string;
use libc::{_libc_fpstate, c_int, c_void, pid_t, ucontext_t};
use std::ffi::{CStr, c_char};
use std::mem::{MaybeUninit, offset_of};
use std::ptr::{from_ref, null_mut};

/// `MD_EXCEPTION_CODE_LIN_DUMP_REQUESTED`: the "signal" of a dump that no signal caused.
const DUMP_REQUESTED: u32 = 0xFFFF_FFFF;
/// The bytes of the child's stack. Too much is no problem, and too little would be: Breakpad has
/// 16,000, but a crash of the child also runs the handler of this module on it.
const CHILD_STACK_SIZE: usize = 0x1_0000;

/// The members of `siginfo_t` that a dump reads.
#[repr(C)]
struct SigInfo {
    si_signo: u32,
    _si_errno: c_int,
    _si_code: c_int,
    si_addr: u64,
    _rest: [u64; 13],
}

/// `google_breakpad::ExceptionHandler::CrashContext`.
#[repr(C)]
struct CrashContext {
    siginfo: SigInfo,
    /// The crashing thread.
    tid: pid_t,
    context: ucontext_t,
    float_state: _libc_fpstate,
}

// The writer refuses a record of another size, but cannot see where the members are.
const _: () = assert!(
    size_of::<SigInfo>() == size_of::<libc::siginfo_t>()
        && offset_of!(SigInfo, si_addr) == 16
        && offset_of!(CrashContext, tid) == 128
        && offset_of!(CrashContext, context) == 136
        && offset_of!(CrashContext, float_state) == 1104
        && size_of::<CrashContext>() == 1616
);

/// The library's one function that the game calls.
macro_rules! breakpad_functions {
    ($($functions:tt)*) => {
        #[expect(unsafe_code, reason = "Breakpad's C++ function, by its symbol")]
        unsafe extern "C" {
            $($functions)*
        }
    };
}
breakpad_functions! {
    /// `bool google_breakpad::WriteMinidump(const char *, pid_t, const void *, size_t, bool,
    /// uintptr_t, bool)`. Its name holds the types of its arguments, so a library that declares
    /// others fails at the link. A C++ `bool` is a byte of 0 or 1.
    #[link_name = "_ZN15google_breakpad13WriteMinidumpEPKciPKvmbmb"]
    fn write_minidump_of(
        minidump_path: *const c_char,
        crashing_process: pid_t,
        blob: *const c_void,
        blob_size: usize,
        skip_stacks_if_mapping_unreferenced: bool,
        principal_mapping_address: usize,
        sanitize_stacks: bool,
    ) -> u8;
}

/// `ExceptionHandler::ThreadArgument`: what the child knows.
struct ThreadArgument {
    /// The crashing process.
    pid: pid_t,
    path: *const c_char,
    context: *const CrashContext,
    /// The two ends of a pipe.
    fdes: [c_int; 2],
}

/// `HANDLE_EINTR`: repeat a system call that a signal interrupts.
fn handle_eintr<T: PartialEq + From<i8>>(mut call: impl FnMut() -> T) -> T {
    loop {
        let result = call();
        if result != T::from(-1)
            || std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR)
        {
            return result;
        }
    }
}

/// `ExceptionHandler::ThreadEntry`: the child, whose memory is a copy of its parent's. It
/// allocates nothing.
#[expect(unsafe_code, reason = "the entry of a cloned process")]
extern "C" fn thread_entry(argument: *mut c_void) -> c_int {
    // SAFETY: The module's contract: the parent waits in the frame that holds the argument, and
    // a descriptor that is none makes a call fail and nothing else.
    unsafe {
        let argument = &*argument.cast::<ThreadArgument>();
        // This allows us to fail if the parent dies while waiting for the continue signal.
        libc::close(argument.fdes[1]);
        // Block here until the crashing process unblocks us when we're allowed to use ptrace.
        let mut message = 0_u8;
        let r = handle_eintr(|| libc::read(argument.fdes[0], (&raw mut message).cast(), 1));
        if r == -1 {
            log_error(c"ExceptionHandler::WaitForContinueSignal sys_read failed:");
        }
        libc::close(argument.fdes[0]);

        let written = write_minidump_of(
            argument.path,
            argument.pid,
            argument.context.cast(),
            size_of::<CrashContext>(),
            false,
            0,
            false,
        );
        c_int::from(written == 0)
    }
}

/// `CreateGUID` (`common/linux/guid_creator.cc`): random bytes of the system or, without any, of
/// the C library. The first draw of the latter seeds it.
#[expect(unsafe_code, reason = "system calls over a local buffer")]
fn create_guid() -> [u8; 16] {
    const LENGTH: usize = 16;
    let mut guid = [0_u8; LENGTH];
    // SAFETY: The module's contract.
    unsafe {
        let buf = guid.as_mut_ptr().cast::<c_void>();
        let mut read_bytes = libc::getrandom(buf, LENGTH, libc::GRND_NONBLOCK);
        if read_bytes.cast_unsigned() != LENGTH {
            let fd = libc::open(c"/dev/urandom".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
            read_bytes = -1;
            if fd != -1 {
                read_bytes = handle_eintr(|| libc::read(fd, buf, LENGTH));
                libc::close(fd);
            }
        }
        if read_bytes.cast_unsigned() != LENGTH {
            let time = libc::time(null_mut()).to_le_bytes();
            libc::srand(u32::from_le_bytes([time[0], time[1], time[2], time[3]]));
            guid = guid.map(|_| libc::rand().to_le_bytes()[0]);
        }
    }

    // Put in the version according to RFC 4122.
    guid[7] = guid[7] & 0x0F | 0x40;
    // Put in the variant according to RFC 4122.
    guid[8] = guid[8] & 0x3F | 0x80;
    guid
}

/// `GUIDToString`, whose groups are those of Breakpad and not the usual ones.
fn guid_to_string(guid: [u8; 16]) -> String {
    let [a, b, c, d, e, f, g, h, i @ ..] = guid;
    let [i, j, k, l, m, n, o, p] = i;
    format!(
        "{:08x}-{:04x}-{:04x}-{:08x}-{:08x}",
        u32::from_le_bytes([a, b, c, d]),
        u16::from_le_bytes([e, f]),
        u16::from_le_bytes([g, h]),
        u32::from_le_bytes([i, j, k, l]),
        u32::from_le_bytes([m, n, o, p]),
    )
}

/// `logger::write` of a message, the text of the last error and a line end. It takes no lock.
#[expect(unsafe_code, reason = "C library calls over live strings")]
fn log_error(msg: &CStr) {
    let error = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    // SAFETY: The module's contract; the library's text is terminated.
    unsafe {
        for text in [msg, CStr::from_ptr(libc::strerror(error)), c"\n"] {
            libc::write(
                libc::STDERR_FILENO,
                text.as_ptr().cast(),
                text.count_bytes(),
            );
        }
    }
}

/// `ExceptionHandler::WriteMinidump`: write a dump of this process to a new file in the directory
/// `dump_path`. Returns the file's name, and whether Breakpad wrote it.
pub(super) fn write_minidump(dump_path: &[u8]) -> (Vec<u8>, bool) {
    let guid = guid_to_string(create_guid());
    let path = [dump_path, b"/", guid.as_bytes(), b".dmp"].concat();
    let written = write_minidump_to(&path);
    (path, written)
}

/// The rest of `ExceptionHandler::WriteMinidump`, for a new file at `path`.
#[expect(unsafe_code, reason = "system calls over local variables")]
fn write_minidump_to(path: &[u8]) -> bool {
    let path = c_string(path);
    let mut context = MaybeUninit::<CrashContext>::zeroed();
    // SAFETY: The module's contract: all zeros are such a record. The context's own pointer to
    // the floating point state is into the context, which stays where it is.
    let context = unsafe {
        /* Allow this process to be dumped. */
        libc::prctl(libc::PR_SET_DUMPABLE, 1, 0, 0, 0);

        let context = context.assume_init_mut();
        if libc::getcontext(&raw mut context.context) != 0 {
            return false;
        }
        context.float_state = *context.context.uc_mcontext.fpregs;
        context.tid = libc::gettid();
        /* Add an exception stream to the minidump for better reporting. */
        context.siginfo.si_signo = DUMP_REQUESTED;
        context.siginfo.si_addr =
            context.context.uc_mcontext.gregs[libc::REG_RIP as usize].cast_unsigned();
        &*context
    };
    generate_dump(&path, context)
}

/// `ExceptionHandler::GenerateDump`.
#[expect(unsafe_code, reason = "system calls over local variables")]
fn generate_dump(path: &CStr, context: &CrashContext) -> bool {
    // SAFETY: The module's contract. The child has its own copy of the mapping and of this frame.
    unsafe {
        let stack = libc::mmap(
            null_mut(),
            CHILD_STACK_SIZE,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        if stack == libc::MAP_FAILED {
            return false;
        }

        // We need to explicitly enable ptrace of parent processes on some kernels, but we need to
        // know the PID of the cloned process before we can do this. Create a pipe here which we
        // can use to block the cloned process after creating it, until we have explicitly enabled
        // ptrace. Without a pipe we carry on, as we'll probably still get a useful dump.
        let mut fdes = [-1; 2];
        if libc::pipe(fdes.as_mut_ptr()) == -1 {
            log_error(c"ExceptionHandler::GenerateDump sys_pipe failed:");
            fdes = [-1; 2];
        }
        let mut argument = ThreadArgument {
            pid: libc::getpid(),
            path: path.as_ptr(),
            context: from_ref(context),
            fdes,
        };

        // clone() needs the top-most address.
        let child = libc::clone(
            thread_entry,
            stack.byte_add(CHILD_STACK_SIZE),
            libc::CLONE_FS | libc::CLONE_UNTRACED,
            (&raw mut argument).cast(),
        );
        libc::close(fdes[0]);
        let mut status = 0;
        let mut waited = -1;
        if child != -1 {
            // Allow the child to ptrace us.
            libc::prctl(libc::PR_SET_PTRACER, child, 0, 0, 0);
            if handle_eintr(|| libc::write(fdes[1], c"a".as_ptr().cast(), 1)) == -1 {
                log_error(c"ExceptionHandler::SendContinueSignalToChild sys_write failed:");
            }
            waited = handle_eintr(|| libc::waitpid(child, &raw mut status, libc::__WALL));
            if waited == -1 {
                log_error(c"ExceptionHandler::GenerateDump waitpid failed:");
            }
        }
        libc::close(fdes[1]);
        libc::munmap(stack, CHILD_STACK_SIZE);

        waited != -1 && libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0
    }
}
