/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `os/windows/crashlog_win.cpp`: implementation of a crashlogger for Windows.
//!
//! The log is made inside the system's call of a handler. A crash of a section is an exception
//! that [`guard`] ends, unless a frame below handles it first: so the vectored handler, which
//! sees every exception before any frame, passes it on while a section runs.
//!
//! Safety contract, beside that of the parent module: the system passes handlers and window
//! procedures live arguments, and each call of the system reads and writes only the variables it
//! is given, for its own duration. The game's window belongs to the thread that crashed, or the
//! system refuses the call.

use super::{
    CURRENT, CrashLog, after_crash_log_cleanup, dump, make_crash_log, print_crashed_section,
    services,
};
use crate::afterload::signals::saveload_crash_with_missing_newgrfs;
use crate::console::close_console_log_if_active;
use crate::gamelog;
use crate::json::Value;
use crate::library_loader::{close_library, get_symbol, open_library};
use crate::win32::{convert_to_fs, guard};
use std::cell::Cell;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::transmute;
use std::ptr::{NonNull, null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{
    EXCEPTION_ACCESS_VIOLATION, EXCEPTION_ARRAY_BOUNDS_EXCEEDED, EXCEPTION_BREAKPOINT,
    EXCEPTION_DATATYPE_MISALIGNMENT, EXCEPTION_FLT_DENORMAL_OPERAND, EXCEPTION_FLT_DIVIDE_BY_ZERO,
    EXCEPTION_FLT_INEXACT_RESULT, EXCEPTION_FLT_INVALID_OPERATION, EXCEPTION_FLT_OVERFLOW,
    EXCEPTION_FLT_STACK_CHECK, EXCEPTION_FLT_UNDERFLOW, EXCEPTION_GUARD_PAGE,
    EXCEPTION_ILLEGAL_INSTRUCTION, EXCEPTION_IN_PAGE_ERROR, EXCEPTION_INT_DIVIDE_BY_ZERO,
    EXCEPTION_INT_OVERFLOW, EXCEPTION_INVALID_DISPOSITION, EXCEPTION_INVALID_HANDLE,
    EXCEPTION_NONCONTINUABLE_EXCEPTION, EXCEPTION_PRIV_INSTRUCTION, EXCEPTION_SINGLE_STEP,
    EXCEPTION_STACK_OVERFLOW, HANDLE, HWND, LPARAM, MAX_PATH, NTSTATUS, RECT,
    STATUS_HEAP_CORRUPTION, STATUS_UNWIND_CONSOLIDATE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{ANSI_FIXED_FONT, GetStockObject};
use windows_sys::Win32::Media::timeEndPeriod;
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, AddrModeFlat, CONTEXT, EXCEPTION_CONTINUE_EXECUTION,
    EXCEPTION_CONTINUE_SEARCH, EXCEPTION_EXECUTE_HANDLER, EXCEPTION_POINTERS, IMAGEHLP_LINE64,
    IMAGEHLP_MODULE64, IMAGEHLP_SYMBOL64, PFUNCTION_TABLE_ACCESS_ROUTINE64,
    PGET_MODULE_BASE_ROUTINE64, RaiseException, RtlCaptureContext, STACKFRAME64,
    SYMOPT_DEFERRED_LOADS, SYMOPT_FAIL_CRITICAL_ERRORS, SYMOPT_UNDNAME,
    SetUnhandledExceptionFilter,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
use windows_sys::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_AMD64;
use windows_sys::Win32::System::Threading::{
    ExitProcess, GetCurrentProcess, GetCurrentThread, TerminateProcess,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DialogBoxParamW, GWLP_WNDPROC, GetDlgItem, GetSystemMetrics, GetWindowRect,
    HWND_TOPMOST, MB_ICONERROR, MessageBoxW, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SendDlgItemMessageW, SetDlgItemTextW, SetWindowLongPtrW,
    SetWindowPos, ShowCursor, ShowWindow, WM_CLOSE, WM_COMMAND, WM_INITDIALOG, WM_SETFONT,
};
use windows_sys::core::{BOOL, PCSTR, PCWSTR, w};

/// Exception code used for custom abort.
const CUSTOM_ABORT_EXCEPTION: u32 = 0xE121_2012;

/// A map between exception code and its name.
const EXCEPTION_CODE_TO_NAME: [(NTSTATUS, &str); 23] = [
    (EXCEPTION_ACCESS_VIOLATION, "EXCEPTION_ACCESS_VIOLATION"),
    (
        EXCEPTION_ARRAY_BOUNDS_EXCEEDED,
        "EXCEPTION_ARRAY_BOUNDS_EXCEEDED",
    ),
    (EXCEPTION_BREAKPOINT, "EXCEPTION_BREAKPOINT"),
    (
        EXCEPTION_DATATYPE_MISALIGNMENT,
        "EXCEPTION_DATATYPE_MISALIGNMENT",
    ),
    (
        EXCEPTION_FLT_DENORMAL_OPERAND,
        "EXCEPTION_FLT_DENORMAL_OPERAND",
    ),
    (EXCEPTION_FLT_DIVIDE_BY_ZERO, "EXCEPTION_FLT_DIVIDE_BY_ZERO"),
    (EXCEPTION_FLT_INEXACT_RESULT, "EXCEPTION_FLT_INEXACT_RESULT"),
    (
        EXCEPTION_FLT_INVALID_OPERATION,
        "EXCEPTION_FLT_INVALID_OPERATION",
    ),
    (EXCEPTION_FLT_OVERFLOW, "EXCEPTION_FLT_OVERFLOW"),
    (EXCEPTION_FLT_STACK_CHECK, "EXCEPTION_FLT_STACK_CHECK"),
    (EXCEPTION_FLT_UNDERFLOW, "EXCEPTION_FLT_UNDERFLOW"),
    (EXCEPTION_GUARD_PAGE, "EXCEPTION_GUARD_PAGE"),
    (
        EXCEPTION_ILLEGAL_INSTRUCTION,
        "EXCEPTION_ILLEGAL_INSTRUCTION",
    ),
    (EXCEPTION_IN_PAGE_ERROR, "EXCEPTION_IN_PAGE_ERROR"),
    (EXCEPTION_INT_DIVIDE_BY_ZERO, "EXCEPTION_INT_DIVIDE_BY_ZERO"),
    (EXCEPTION_INT_OVERFLOW, "EXCEPTION_INT_OVERFLOW"),
    (
        EXCEPTION_INVALID_DISPOSITION,
        "EXCEPTION_INVALID_DISPOSITION",
    ),
    (EXCEPTION_INVALID_HANDLE, "EXCEPTION_INVALID_HANDLE"),
    (
        EXCEPTION_NONCONTINUABLE_EXCEPTION,
        "EXCEPTION_NONCONTINUABLE_EXCEPTION",
    ),
    (EXCEPTION_PRIV_INSTRUCTION, "EXCEPTION_PRIV_INSTRUCTION"),
    (EXCEPTION_SINGLE_STEP, "EXCEPTION_SINGLE_STEP"),
    (EXCEPTION_STACK_OVERFLOW, "EXCEPTION_STACK_OVERFLOW"),
    (STATUS_UNWIND_CONSOLIDATE, "STATUS_UNWIND_CONSOLIDATE"),
];

/// Information about the encountered exception, which lives until its handler returns.
pub(super) type Cause = *const EXCEPTION_POINTERS;

/// `ImmediateExitProcess`: forcefully try to terminate the application with `exit_code`.
#[expect(unsafe_code, reason = "ends the process")]
fn immediate_exit_process(exit_code: u32) -> ! {
    /* TerminateProcess may fail in some special edge cases; fall back to ExitProcess in this case. */
    // SAFETY: Calls without a precondition.
    unsafe {
        TerminateProcess(GetCurrentProcess(), exit_code);
        ExitProcess(exit_code)
    }
}

/// The code of an exception.
#[expect(unsafe_code, reason = "reads the live exception record")]
fn exception_code(ep: Cause) -> NTSTATUS {
    // SAFETY: The module's contract.
    unsafe { (*(*ep).ExceptionRecord).ExceptionCode }
}

/// `CrashLogWindows::SurveyCrash`: convert system crash reason to JSON.
pub(super) fn survey_crash(ep: Cause, survey: &mut Value) {
    let code = exception_code(ep);
    survey.set("id", code.cast_unsigned().into());
    let name = EXCEPTION_CODE_TO_NAME
        .iter()
        .find(|&&(known, _)| known == code)
        .map_or("Unknown exception code", |&(_, name)| name);
    survey.set("reason", name.into());
}

const MAX_SYMBOL_LEN: usize = 512;
const MAX_FRAMES: usize = 64;

/// A `CONTEXT` where the system's instructions need it: `windows-sys` leaves the alignment out.
#[repr(C, align(16))]
struct Context(CONTEXT);

/// Space for symbol info.
///
/// The total initialised size must be sufficient for a null-terminating char at
/// `sym_info->Name[sym_info->MaxNameLength]`, `SymGetSymFromAddr64` is not required to write a
/// null-terminating char. `sizeof(IMAGEHLP_SYMBOL64)` includes at least one char of the Name
/// buffer.
#[repr(C)]
struct SymbolInfo {
    symbol: IMAGEHLP_SYMBOL64,
    name: [c_char; MAX_SYMBOL_LEN],
}

/// `sizeof(T)` as a member that tells the system the record's version.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the size of a small record into the original's DWORD"
)]
const fn size_of_record<T>() -> u32 {
    size_of::<T>() as u32
}

type SymInitialize = unsafe extern "system" fn(HANDLE, PCSTR, BOOL) -> BOOL;
type SymSetOptions = unsafe extern "system" fn(u32) -> u32;
type SymCleanup = unsafe extern "system" fn(HANDLE) -> BOOL;
type StackWalk64 = unsafe extern "system" fn(
    u32,
    HANDLE,
    HANDLE,
    *mut STACKFRAME64,
    *mut c_void,
    *const c_void,
    PFUNCTION_TABLE_ACCESS_ROUTINE64,
    PGET_MODULE_BASE_ROUTINE64,
    *const c_void,
) -> BOOL;
type SymGetModuleInfo64 = unsafe extern "system" fn(HANDLE, u64, *mut IMAGEHLP_MODULE64) -> BOOL;
type SymGetSymFromAddr64 =
    unsafe extern "system" fn(HANDLE, u64, *mut u64, *mut IMAGEHLP_SYMBOL64) -> BOOL;
type SymGetLineFromAddr64 =
    unsafe extern "system" fn(HANDLE, u64, *mut u32, *mut IMAGEHLP_LINE64) -> BOOL;

/// `ProcPtrs`: the functions of `dbghelp.dll` that the stack walk calls.
struct ProcPtrs {
    sym_initialize: SymInitialize,
    sym_set_options: SymSetOptions,
    sym_cleanup: SymCleanup,
    stack_walk64: StackWalk64,
    sym_function_table_access64: PFUNCTION_TABLE_ACCESS_ROUTINE64,
    sym_get_module_base64: PGET_MODULE_BASE_ROUTINE64,
    sym_get_module_info64: SymGetModuleInfo64,
    sym_get_sym_from_addr64: SymGetSymFromAddr64,
    sym_get_line_from_addr64: SymGetLineFromAddr64,
}

impl ProcPtrs {
    /// Look the functions up; `None` if the library lacks one.
    #[expect(unsafe_code, reason = "gives the library's functions their types")]
    fn load(dbghelp: NonNull<c_void>) -> Option<Self> {
        let find = |name: &str| get_symbol(dbghelp, name.as_bytes()).ok();
        // SAFETY: The types are those that `dbghelp.h` declares for these names.
        unsafe {
            Some(Self {
                sym_initialize: transmute::<NonNull<c_void>, SymInitialize>(find("SymInitialize")?),
                sym_set_options: transmute::<NonNull<c_void>, SymSetOptions>(find(
                    "SymSetOptions",
                )?),
                sym_cleanup: transmute::<NonNull<c_void>, SymCleanup>(find("SymCleanup")?),
                stack_walk64: transmute::<NonNull<c_void>, StackWalk64>(find("StackWalk64")?),
                sym_function_table_access64: transmute::<
                    NonNull<c_void>,
                    PFUNCTION_TABLE_ACCESS_ROUTINE64,
                >(find("SymFunctionTableAccess64")?),
                sym_get_module_base64: transmute::<NonNull<c_void>, PGET_MODULE_BASE_ROUTINE64>(
                    find("SymGetModuleBase64")?,
                ),
                sym_get_module_info64: transmute::<NonNull<c_void>, SymGetModuleInfo64>(find(
                    "SymGetModuleInfo64",
                )?),
                sym_get_sym_from_addr64: transmute::<NonNull<c_void>, SymGetSymFromAddr64>(find(
                    "SymGetSymFromAddr64",
                )?),
                sym_get_line_from_addr64: transmute::<NonNull<c_void>, SymGetLineFromAddr64>(find(
                    "SymGetLineFromAddr64",
                )?),
            })
        }
    }

    /// The text of the frame at `pc`: its module and address and, if possible, its symbol and
    /// line.
    #[expect(unsafe_code, reason = "calls of the library over local records")]
    fn describe(&self, process: HANDLE, pc: u64) -> Vec<u8> {
        /* Get module name. */
        let mut module = IMAGEHLP_MODULE64 {
            SizeOfStruct: size_of_record::<IMAGEHLP_MODULE64>(),
            ..Default::default()
        };
        // SAFETY: The module's contract; the library terminates the name.
        let mod_name = unsafe {
            if (self.sym_get_module_info64)(process, pc, &raw mut module) == 0 {
                c"???"
            } else {
                CStr::from_ptr(module.ModuleName.as_ptr())
            }
        };

        /* Print module and instruction pointer. */
        let mut message = mod_name.to_bytes().to_vec();
        message.resize(message.len().max(20), b' ');
        message.extend_from_slice(format!(" {pc:X}").as_bytes());

        /* Get symbol name and line info if possible. */
        let mut sym_info = SymbolInfo {
            symbol: IMAGEHLP_SYMBOL64 {
                SizeOfStruct: size_of_record::<IMAGEHLP_SYMBOL64>(),
                MaxNameLength: size_of_record::<[c_char; MAX_SYMBOL_LEN]>(),
                ..Default::default()
            },
            name: [0; MAX_SYMBOL_LEN],
        };
        // Of the whole space, as the name runs from the first member into the second.
        let symbol = (&raw mut sym_info).cast::<IMAGEHLP_SYMBOL64>();
        let mut offset = 0;
        // SAFETY: The module's contract; behind the longest name a zero remains.
        unsafe {
            if (self.sym_get_sym_from_addr64)(process, pc, &raw mut offset, symbol) == 0 {
                return message;
            }
            let name = CStr::from_ptr((&raw const (*symbol).Name).cast());
            message.push(b' ');
            message.extend_from_slice(name.to_bytes());
        }
        message.extend_from_slice(format!(" + {offset}").as_bytes());

        let mut line_offs = 0;
        let mut line = IMAGEHLP_LINE64 {
            SizeOfStruct: size_of_record::<IMAGEHLP_LINE64>(),
            ..Default::default()
        };
        // SAFETY: The module's contract; the library's name lives until its next call.
        unsafe {
            if (self.sym_get_line_from_addr64)(process, pc, &raw mut line_offs, &raw mut line) != 0
            {
                message.extend_from_slice(b" (");
                message.extend_from_slice(CStr::from_ptr(line.FileName.cast()).to_bytes());
                message.extend_from_slice(format!(":{})", line.LineNumber).as_bytes());
            }
        }
        message
    }
}

/// `CrashLogWindows::SurveyStacktrace`: convert stacktrace to JSON.
#[expect(unsafe_code, reason = "walks the stack from the exception's context")]
pub(super) fn survey_stacktrace(ep: Cause, survey: &mut Value) {
    let dbghelp = open_library(b"dbghelp.dll").ok();
    let proc = dbghelp.and_then(ProcPtrs::load);

    *survey = Value::Array(Vec::new());

    /* Try to load the functions from the DLL, if that fails because of a too old dbghelp.dll, just skip it. */
    if let Some(proc) = proc {
        /* Initialize symbol handler. */
        // SAFETY: A call without a precondition.
        let process = unsafe { GetCurrentProcess() };
        // SAFETY: The module's contract.
        unsafe {
            (proc.sym_initialize)(process, null(), 1);
            /* Load symbols only when needed, fail silently on errors, demangle symbol names. */
            (proc.sym_set_options)(
                SYMOPT_DEFERRED_LOADS | SYMOPT_FAIL_CRITICAL_ERRORS | SYMOPT_UNDNAME,
            );
        }

        /* Copy context record as StackWalk64 may modify it. */
        // SAFETY: The module's contract: the exception's live context.
        let mut ctx = Context(unsafe { *(*ep).ContextRecord });

        /* Initialize starting stack frame from context record. */
        let mut frame = STACKFRAME64::default();
        frame.AddrPC.Offset = ctx.0.Rip;
        frame.AddrFrame.Offset = ctx.0.Rbp;
        frame.AddrStack.Offset = ctx.0.Rsp;
        frame.AddrPC.Mode = AddrModeFlat;
        frame.AddrFrame.Mode = AddrModeFlat;
        frame.AddrStack.Mode = AddrModeFlat;

        /* Walk stack at most MAX_FRAMES deep in case the stack is corrupt. */
        for _ in 0..MAX_FRAMES {
            // SAFETY: The module's contract; the callbacks are the library's own.
            let walked = unsafe {
                (proc.stack_walk64)(
                    IMAGE_FILE_MACHINE_AMD64.into(),
                    process,
                    GetCurrentThread(),
                    &raw mut frame,
                    (&raw mut ctx.0).cast(),
                    null(),
                    proc.sym_function_table_access64,
                    proc.sym_get_module_base64,
                    null(),
                )
            };
            if walked == 0 {
                break;
            }

            if frame.AddrPC.Offset == frame.AddrReturn.Offset {
                survey.push_back("<infinite loop>".into());
                break;
            }

            survey.push_back(Value::String(proc.describe(process, frame.AddrPC.Offset)));
        }

        // SAFETY: The module's contract.
        unsafe { (proc.sym_cleanup)(process) };
    }

    if let Some(dbghelp) = dbghelp {
        close_library(dbghelp);
    }
}

/// `TryExecute`: the result of `section`, or false if it crashed.
pub(super) fn try_execute(mut section: impl FnMut() -> bool) -> bool {
    let mut res = false;
    if guard(|| res = section()) {
        return res;
    }
    print_crashed_section();
    false
}

thread_local! {
    /// `_safe_esp`: stack pointer for use when 'starting' the crash handler. The original's is
    /// `thread_local` too: each thread has a stack of its own.
    static SAFE_ESP: Cell<u64> = const { Cell::new(0) };
}

/// Show a message box of the crash handler.
#[expect(unsafe_code, reason = "a system call over constant strings")]
fn message_box(text: PCWSTR) {
    // SAFETY: The module's contract; the callers pass terminated constants.
    unsafe {
        MessageBoxW(
            null_mut(),
            text,
            w!("Fatal Application Failure"),
            MB_ICONERROR,
        )
    };
}

/// `ExceptionHandler`.
#[expect(
    unsafe_code,
    reason = "a handler of the system, which may send the thread to the dialog"
)]
unsafe extern "system" fn exception_handler(ep: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: The module's contract.
    unsafe {
        /* Restore system timer resolution. */
        timeEndPeriod(1);

        /* Disable our event loop. */
        let procedure = DefWindowProcW as *const () as isize;
        SetWindowLongPtrW(GetActiveWindow(), GWLP_WNDPROC, procedure);
    }

    if !CURRENT.load(Ordering::SeqCst).is_null() {
        after_crash_log_cleanup();
        immediate_exit_process(2);
    }

    if gamelog::test_emergency() {
        message_box(w!(
            "A serious fault condition occurred in the game. The game will shut down.\nAs you loaded an emergency savegame no crash information will be generated.\n"
        ));
        immediate_exit_process(3);
    }

    if saveload_crash_with_missing_newgrfs() {
        message_box(w!(
            "A serious fault condition occurred in the game. The game will shut down.\nAs you loaded an savegame for which you do not have the required NewGRFs\nno crash information will be generated.\n"
        ));
        immediate_exit_process(3);
    }

    let log = CrashLog::start(ep);
    make_crash_log(log);

    /* Close any possible log files */
    close_console_log_if_active();

    let safe_esp = SAFE_ESP.get();
    if (services().has_gui)() != 0 && safe_esp != 0 {
        let show: extern "system" fn() = show_crashlog_window;
        // SAFETY: The module's contract: the system resumes the thread with this context. The
        // stack below the pointer belongs to frames that never run again.
        unsafe {
            let context = (*ep).ContextRecord;
            (*context).Rip = show as *const () as u64;
            (*context).Rsp = safe_esp;
        }
        return EXCEPTION_CONTINUE_EXECUTION;
    }

    after_crash_log_cleanup();
    EXCEPTION_EXECUTE_HANDLER
}

/// `VectoredExceptionHandler`.
#[expect(unsafe_code, reason = "a handler of the system")]
unsafe extern "system" fn vectored_exception_handler(ep: *mut EXCEPTION_POINTERS) -> i32 {
    if CrashLog::try_execute_active() {
        return EXCEPTION_CONTINUE_SEARCH;
    }

    let code = exception_code(ep);
    if code == STATUS_HEAP_CORRUPTION
        || code == EXCEPTION_STACK_OVERFLOW
        || code.cast_unsigned() == CUSTOM_ABORT_EXCEPTION
    {
        // SAFETY: This handler's own argument.
        return unsafe { exception_handler(ep) };
    }

    EXCEPTION_CONTINUE_SEARCH
}

/// Have [`custom_abort`] take the C runtime's abort signal.
#[expect(unsafe_code, reason = "a C runtime call on a handler of this module")]
fn intercept_abort() {
    unsafe extern "C" {
        fn signal(signum: c_int, handler: extern "C" fn(c_int)) -> usize;
    }
    const SIGABRT: c_int = 22;
    // SAFETY: The handler has the type that the runtime calls.
    unsafe { signal(SIGABRT, custom_abort) };
}

/// `CustomAbort`.
///
/// The runtime restores the signal's default before it calls a handler. In the original only the
/// crash itself aborts: an error inside a section is a C++ exception there, which the guard ends.
/// Here such an error and a panic abort too, so the handler registers itself again; the process
/// would otherwise end before the log is written.
#[expect(unsafe_code, reason = "a system call without a precondition")]
extern "C" fn custom_abort(_: c_int) {
    intercept_abort();
    // SAFETY: The exception has no arguments.
    unsafe { RaiseException(CUSTOM_ABORT_EXCEPTION, 0, 0, null()) };
}

/// `CrashLog::InitialiseCrashLog`.
#[expect(unsafe_code, reason = "installs the handlers of this module")]
pub(super) fn initialise_crash_log() {
    unsafe extern "C" {
        fn _set_abort_behavior(flags: u32, mask: u32) -> u32;
    }
    const WRITE_ABORT_MSG: u32 = 1;

    init_thread();

    /* SIGABRT is not an unhandled exception, so we need to intercept it. */
    intercept_abort();
    // SAFETY: Calls without a precondition, on handlers of the types that the system calls.
    unsafe {
        /* Don't show abort message as we will get the crashlog window anyway. */
        _set_abort_behavior(0, WRITE_ABORT_MSG);
        SetUnhandledExceptionFilter(Some(exception_handler));
        AddVectoredExceptionHandler(1, Some(vectored_exception_handler));
    }
}

/// `CrashLog::InitThread`.
#[expect(unsafe_code, reason = "a system call over a local record")]
pub(super) fn init_thread() {
    let mut ctx = Context(CONTEXT::default());
    // SAFETY: The module's contract; the record is aligned as the system needs it.
    unsafe { RtlCaptureContext(&raw mut ctx.0) };

    /* The stack pointer for AMD64 must always be 16-byte aligned inside a
     * function. As we are simulating a function call with the safe ESP value,
     * we need to subtract 8 for the imaginary return address otherwise stack
     * alignment would be wrong in the called function. */
    SAFE_ESP.set(ctx.0.Rsp.wrapping_sub(8));
}

/* The crash log GUI */

static EXPANDED: AtomicBool = AtomicBool::new(false);

/// `_crash_desc`, before the names of the four files, each on a line of its own.
const CRASH_DESC: &str = "\
A serious fault condition occurred in the game. The game will shut down.
Please send crash.json.log, crash.dmp, and crash.sav to the developers.
This will greatly help debugging.

https://github.com/OpenTTD/OpenTTD/issues

";

const EXPAND_TEXTS: [PCWSTR; 2] = [w!("S&how report >>"), w!("&Hide report <<")];

/// The controls of the dialog, resource 100 of `ottdres.rc`.
const ID_DESCRIPTION: c_int = 10;
const ID_CRASHLOG: c_int = 11;
const ID_CLOSE: WPARAM = 12;
const ID_EXPAND: c_int = 15;

/// `SetWndSize`.
#[expect(unsafe_code, reason = "system calls on the live dialog")]
fn set_wnd_size(wnd: HWND, mode: c_int) {
    let mut r = RECT::default();
    let mut r2 = RECT::default();

    // SAFETY: The module's contract.
    unsafe {
        GetWindowRect(wnd, &raw mut r);
        SetDlgItemTextW(wnd, ID_EXPAND, EXPAND_TEXTS[usize::from(mode == 1)]);

        if mode >= 0 {
            GetWindowRect(GetDlgItem(wnd, ID_CRASHLOG), &raw mut r2);
            let mut offs = r2.bottom.wrapping_sub(r2.top).wrapping_add(10);
            if mode == 0 {
                offs = offs.wrapping_neg();
            }
            SetWindowPos(
                wnd,
                HWND_TOPMOST,
                0,
                0,
                r.right.wrapping_sub(r.left),
                r.bottom.wrapping_sub(r.top).wrapping_add(offs),
                SWP_NOMOVE | SWP_NOZORDER,
            );
        } else {
            let (width, height) = (r.right.wrapping_sub(r.left), r.bottom.wrapping_sub(r.top));
            SetWindowPos(
                wnd,
                HWND_TOPMOST,
                GetSystemMetrics(SM_CXSCREEN).wrapping_sub(width) / 2,
                GetSystemMetrics(SM_CYSCREEN).wrapping_sub(height) / 2,
                0,
                0,
                SWP_NOSIZE,
            );
        }
    }
}

/// Put `text` behind the `used` units of `buffer`, with a terminator behind it, as far as they
/// fit; the units used then.
fn append(buffer: &mut [u16], used: usize, text: impl Iterator<Item = u16>) -> usize {
    let mut end = used;
    for unit in text {
        if end + 1 >= buffer.len() {
            break;
        }
        buffer[end] = unit;
        end += 1;
    }
    if let Some(terminator) = buffer.get_mut(end) {
        *terminator = 0;
    }
    end
}

/// `WM_INITDIALOG` of `CrashDialogFunc`.
#[expect(
    unsafe_code,
    reason = "borrows the log and the system's pages, and calls the system on the live dialog"
)]
fn init_dialog(wnd: HWND) {
    const FILENAME_COUNT: usize = 4;
    const FILENAME_BUF_LENGTH: usize = MAX_PATH as usize + 1;
    const CRASH_DESC_BUF_LENGTH: usize =
        CRASH_DESC.len() + (FILENAME_BUF_LENGTH + 1) * FILENAME_COUNT + 1;

    // SAFETY: The parent module's contract: the log is complete, and nothing changes it now.
    let log = unsafe { &*CURRENT.load(Ordering::SeqCst) };
    let crashlog = dump(&log.survey);
    /* Reserve extra space for LF to CRLF conversion. */
    let newlines = crashlog.iter().filter(|&&c| c == b'\n').count();
    let crashlog_length = crashlog.len() + 1 + newlines;

    /* We need to put the crash-log in a separate buffer because the default
     * buffer in MB_TO_WIDE is not large enough (512 chars).
     * Use VirtualAlloc to allocate pages for the buffer to avoid overflowing the stack.
     * Avoid the heap in case the crash is because the heap became corrupted. */
    let wide_length = CRASH_DESC_BUF_LENGTH + crashlog_length + FILENAME_BUF_LENGTH;
    let total_length = wide_length * size_of::<u16>() + crashlog_length;
    // SAFETY: The module's contract. The pages are zeros and aligned for every type, hold the
    // wide buffer with the bytes behind it, and are never freed.
    let (wide, crashlog_dos_nl) = unsafe {
        let raw_buffer = VirtualAlloc(
            null(),
            total_length,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        )
        .cast::<u16>();
        if raw_buffer.is_null() {
            return;
        }
        (
            std::slice::from_raw_parts_mut(raw_buffer, wide_length),
            std::slice::from_raw_parts_mut(
                raw_buffer.add(wide_length).cast::<u8>(),
                crashlog_length,
            ),
        )
    };
    let (crash_desc_buf, wide) = wide.split_at_mut(CRASH_DESC_BUF_LENGTH);
    let (crashlog_buf, filename_buf) = wide.split_at_mut(crashlog_length);

    /* Convert unix -> dos newlines because the edit box only supports that properly. */
    let mut length = 0;
    for &c in &crashlog {
        if c == b'\n' {
            crashlog_dos_nl[length] = b'\r';
            length += 1;
        }
        crashlog_dos_nl[length] = c;
        length += 1;
    }

    let mut used = append(crash_desc_buf, 0, CRASH_DESC.encode_utf16());
    for filename in [
        &log.crashlog_filename,
        &log.crashdump_filename,
        &log.savegame_filename,
        &log.screenshot_filename,
    ] {
        convert_to_fs(filename, filename_buf);
        let name = filename_buf.iter().copied().take_while(|&unit| unit != 0);
        used = append(crash_desc_buf, used, name.chain([u16::from(b'\n')]));
    }

    // SAFETY: The module's contract; both texts are terminated.
    unsafe {
        SetDlgItemTextW(wnd, ID_DESCRIPTION, crash_desc_buf.as_ptr());
        let text = convert_to_fs(&crashlog_dos_nl[..length], crashlog_buf);
        SetDlgItemTextW(wnd, ID_CRASHLOG, text);
        let font = GetStockObject(ANSI_FIXED_FONT) as WPARAM;
        SendDlgItemMessageW(wnd, ID_CRASHLOG, WM_SETFONT, font, 0);
    }
    set_wnd_size(wnd, -1);
}

/// `CrashDialogFunc`.
#[expect(unsafe_code, reason = "a window procedure of the system")]
unsafe extern "system" fn crash_dialog_func(
    wnd: HWND,
    msg: u32,
    w_param: WPARAM,
    _: LPARAM,
) -> isize {
    const EXPAND: WPARAM = ID_EXPAND as WPARAM;
    match msg {
        WM_INITDIALOG => {
            init_dialog(wnd);
            return 1;
        }
        WM_COMMAND => {
            match w_param {
                ID_CLOSE => {
                    after_crash_log_cleanup();
                    immediate_exit_process(2);
                }
                // Expand window to show crash-message
                EXPAND => {
                    let expanded = !EXPANDED.fetch_xor(true, Ordering::SeqCst);
                    set_wnd_size(wnd, expanded.into());
                }
                _ => {}
            }
            return 1;
        }
        WM_CLOSE => {
            after_crash_log_cleanup();
            immediate_exit_process(2);
        }
        _ => {}
    }

    0
}

/// `ShowCrashlogWindow`, where the system resumes the thread that crashed. No call led here, so
/// it has nowhere to return to; the dialog ends the process.
#[expect(unsafe_code, reason = "shows the dialog of the game's resources")]
extern "system" fn show_crashlog_window() {
    /// `MAKEINTRESOURCE(100)`.
    const DIALOG: PCWSTR = std::ptr::without_provenance(100);
    // SAFETY: The module's contract.
    unsafe {
        ShowCursor(1);
        ShowWindow(GetActiveWindow(), SW_HIDE);
        DialogBoxParamW(
            GetModuleHandleW(null()),
            DIALOG,
            null_mut(),
            Some(crash_dialog_func),
            0,
        );
    }
}
