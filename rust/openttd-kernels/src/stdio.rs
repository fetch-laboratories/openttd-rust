/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The C runtime's files (`<stdio.h>`) and `FileHandle` of `fileio_type.h`.
//!
//! Rust opens files with the runtime the C++ readers use, because a `FILE *` passes between
//! the languages, and the mode strings, the text mode of Windows and the buffered position
//! are the runtime's. File names convert as `OTTD2FS` and `FS2OTTD` of `stdafx.h` convert them.
//! A `FILE *` given to a function of this module is open for the call and used by no other
//! thread during it. Each binding of the runtime is declared in the one function that calls it.

use std::ffi::{OsStr, c_int, c_long, c_void};
use std::path::PathBuf;
use std::ptr::NonNull;

/// `SEEK_SET`: it and the two below have these values in every C runtime the game supports.
pub(crate) const SEEK_SET: c_int = 0;
/// `SEEK_CUR`; see [`SEEK_SET`].
pub(crate) const SEEK_CUR: c_int = 1;
/// `SEEK_END`; see [`SEEK_SET`].
pub(crate) const SEEK_END: c_int = 2;

/// `fclose(file)`: whether all that was written to the file reached the system.
///
/// # Safety
/// `file` is open, and nothing uses it afterwards.
#[expect(unsafe_code, reason = "a C runtime call on an open file")]
pub(crate) unsafe fn close_file(file: *mut c_void) -> bool {
    unsafe extern "C" {
        fn fclose(file: *mut c_void) -> c_int;
    }
    // SAFETY: This function's contract.
    unsafe { fclose(file) == 0 }
}

/// `fread(buffer, 1, length, file)` into raw storage, for a record native code also reaches.
///
/// # Safety
/// `file` is open and `buffer` holds `length` writable bytes that no reference covers.
#[expect(unsafe_code, reason = "a C runtime call on an open file")]
pub(crate) unsafe fn read_file(file: *mut c_void, buffer: *mut u8, length: usize) -> usize {
    unsafe extern "C" {
        fn fread(buffer: *mut c_void, size: usize, count: usize, file: *mut c_void) -> usize;
    }
    // SAFETY: This function's contract.
    unsafe { fread(buffer.cast(), 1, length, file) }
}

/// `fwrite(buffer, 1, buffer.len(), file)`: the number of bytes written.
#[expect(unsafe_code, reason = "a C runtime call on an open file")]
fn write_file(file: *mut c_void, buffer: &[u8]) -> usize {
    unsafe extern "C" {
        fn fwrite(buffer: *const c_void, size: usize, count: usize, file: *mut c_void) -> usize;
    }
    // SAFETY: The module's contract: `file` is open; `buffer` is readable for its length.
    unsafe { fwrite(buffer.as_ptr().cast(), 1, buffer.len(), file) }
}

/// `fflush(file)`.
#[expect(unsafe_code, reason = "a C runtime call on an open file")]
pub(crate) fn flush_file(file: *mut c_void) {
    unsafe extern "C" {
        fn fflush(file: *mut c_void) -> c_int;
    }
    // SAFETY: The module's contract: `file` is open.
    unsafe { fflush(file) };
}

/// `stdout` and `stderr` of the C runtime, whose streams `CreateConsole` reopens; the
/// standard library's own would keep the handles from before that.
#[cfg(not(any(windows, target_os = "macos")))]
macro_rules! standard_stream {
    ($(#[$meta:meta])* $function:ident, $name:ident, $index:literal) => {
        $(#[$meta])*
        #[expect(unsafe_code, reason = "a load of the C runtime's stream")]
        pub(crate) fn $function() -> *mut c_void {
            unsafe extern "C" {
                static $name: *mut c_void;
            }
            // SAFETY: The runtime sets the stream before the game starts and never moves it.
            unsafe { $name }
        }
    };
}
/// As above, where the runtime's header names the stream `__stdoutp` or `__stderrp`.
#[cfg(target_os = "macos")]
macro_rules! standard_stream {
    ($(#[$meta:meta])* $function:ident, $name:ident, $index:literal) => {
        $(#[$meta])*
        #[expect(unsafe_code, reason = "a load of the C runtime's stream")]
        pub(crate) fn $function() -> *mut c_void {
            unsafe extern "C" {
                #[link_name = concat!("__", stringify!($name), "p")]
                static STREAM: *mut c_void;
            }
            // SAFETY: The runtime sets the stream before the game starts and never moves it.
            unsafe { STREAM }
        }
    };
}
/// As above, where the runtime's header reaches the streams by their index.
#[cfg(windows)]
macro_rules! standard_stream {
    ($(#[$meta:meta])* $function:ident, $name:ident, $index:literal) => {
        $(#[$meta])*
        #[expect(unsafe_code, reason = "a C runtime call without a precondition")]
        pub(crate) fn $function() -> *mut c_void {
            unsafe extern "C" {
                fn __acrt_iob_func(index: u32) -> *mut c_void;
            }
            // SAFETY: The runtime has a stream of this index.
            unsafe { __acrt_iob_func($index) }
        }
    };
}
standard_stream!(
    /// `stdout`.
    stdout,
    stdout,
    1
);
standard_stream!(
    /// `stderr`.
    stderr,
    stderr,
    2
);

/// `WriteConsoleW` of `text` where `file` is a Windows console, after a flush of what the
/// stream holds; false where it is not one or the console does not take the text.
#[cfg(windows)]
#[expect(unsafe_code, reason = "C runtime and system calls on an open file")]
fn write_console(file: *mut c_void, text: &[u8]) -> bool {
    unsafe extern "C" {
        fn _fileno(file: *mut c_void) -> c_int;
        fn _isatty(fd: c_int) -> c_int;
        fn _get_osfhandle(fd: c_int) -> isize;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WriteConsoleW(
            console: isize,
            buffer: *const u16,
            length: u32,
            written: *mut u32,
            reserved: *mut c_void,
        ) -> c_int;
    }
    // SAFETY: The module's contract: `file` is open.
    let fd = unsafe { _fileno(file) };
    // SAFETY: Any descriptor is an argument of the call.
    if unsafe { _isatty(fd) } == 0 {
        return false;
    }
    flush_file(file);
    let wide: Vec<u16> = String::from_utf8_lossy(text).encode_utf16().collect();
    let length = u32::try_from(wide.len()).unwrap_or(u32::MAX);
    // SAFETY: `fd` is the open console's descriptor, `wide` is readable for `length` units, and
    // the call takes null for the count it would report.
    unsafe {
        WriteConsoleW(
            _get_osfhandle(fd),
            wide.as_ptr(),
            length,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) != 0
    }
}

/// `fmt::print(file, "{}", text)`: write the text by one `fwrite`, or to a Windows console as
/// wide characters; whether the stream took all of it, where `fmt` throws a
/// `std::system_error`.
pub(crate) fn print(file: *mut c_void, text: &[u8]) -> bool {
    #[cfg(windows)]
    if write_console(file, text) {
        return true;
    }
    write_file(file, text) == text.len()
}

/// `fgets(buffer, sizeof(buffer), file)`: the next line, or as much of it as fits with a NUL
/// behind it, up to the first NUL of either; `None` at the end of the file or on an error.
#[expect(unsafe_code, reason = "a C runtime call on an open file")]
pub(crate) fn read_line(file: *mut c_void, buffer: &mut [u8]) -> Option<&[u8]> {
    unsafe extern "C" {
        fn fgets(
            buffer: *mut std::ffi::c_char,
            size: c_int,
            file: *mut c_void,
        ) -> *mut std::ffi::c_char;
    }
    let size = c_int::try_from(buffer.len()).unwrap_or(c_int::MAX);
    // SAFETY: The module's contract: `file` is open; `buffer` is writable for `size` bytes.
    let line = unsafe { fgets(buffer.as_mut_ptr().cast(), size, file) };
    (!line.is_null()).then(|| until_nul(buffer))
}

/// `ferror(file) != 0`: whether a read or a write of the file has failed.
#[expect(unsafe_code, reason = "a C runtime call on an open file")]
pub(crate) fn file_error(file: *mut c_void) -> bool {
    unsafe extern "C" {
        fn ferror(file: *mut c_void) -> c_int;
    }
    // SAFETY: The module's contract: `file` is open.
    unsafe { ferror(file) != 0 }
}

/// `ftell(file)`.
#[expect(unsafe_code, reason = "a C runtime call on an open file")]
pub(crate) fn tell_file(file: *mut c_void) -> c_long {
    unsafe extern "C" {
        fn ftell(file: *mut c_void) -> c_long;
    }
    // SAFETY: The module's contract: `file` is open.
    unsafe { ftell(file) }
}

/// A position of `ftell`, a `long`, stored in a `size_t`.
#[cfg_attr(
    all(target_pointer_width = "64", not(windows)),
    expect(
        clippy::cast_possible_truncation,
        reason = "the original stores ftell's long in a size_t"
    )
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "the original stores ftell's long in a size_t"
)]
pub(crate) const fn position_to_size(position: c_long) -> usize {
    position as usize
}

/// `fseek(file, offset, origin)`, through `_fseeki64` where `stdafx.h` redefines it. The
/// offset has the width the runtime takes, to which the original's `size_t` converts.
#[expect(unsafe_code, reason = "a C runtime call on an open file")]
#[cfg_attr(
    target_pointer_width = "32",
    expect(
        clippy::cast_possible_truncation,
        reason = "the original passes size_t offsets, which convert to the runtime's signed type"
    )
)]
#[expect(
    clippy::cast_possible_wrap,
    reason = "the original passes size_t offsets, which convert to the runtime's signed type"
)]
pub(crate) fn seek_file(file: *mut c_void, offset: usize, origin: c_int) -> c_int {
    unsafe extern "C" {
        #[cfg(not(all(windows, target_pointer_width = "64")))]
        fn fseek(file: *mut c_void, offset: c_long, origin: c_int) -> c_int;
        /// `stdafx.h` defines `fseek` as `_fseeki64` on 64-bit Windows.
        #[cfg(all(windows, target_pointer_width = "64"))]
        fn _fseeki64(file: *mut c_void, offset: i64, origin: c_int) -> c_int;
    }
    // SAFETY: The module's contract: `file` is open.
    #[cfg(not(all(windows, target_pointer_width = "64")))]
    let result = unsafe { fseek(file, offset as c_long, origin) };
    // SAFETY: As above.
    #[cfg(all(windows, target_pointer_width = "64"))]
    let result = unsafe { _fseeki64(file, offset as i64, origin) };
    result
}

/// `FileHandle`: an open file, closed when dropped.
#[derive(Debug)]
pub(crate) struct FileHandle(NonNull<c_void>);

// SAFETY: The handle alone owns its `FILE`, which the C runtime lets any thread use.
#[expect(unsafe_code, reason = "the C runtime's streams belong to no thread")]
unsafe impl Send for FileHandle {}

impl FileHandle {
    /// `FileHandle::Open(filename, mode)`: open the file with the UTF-8 name `filename`, which
    /// ends at a NUL as a C string does; `None` when the runtime cannot.
    #[expect(unsafe_code, reason = "a C runtime call on two terminated strings")]
    pub(crate) fn open(filename: &[u8], mode: &[u8]) -> Option<Self> {
        unsafe extern "C" {
            #[cfg(not(windows))]
            fn fopen(
                filename: *const std::ffi::c_char,
                mode: *const std::ffi::c_char,
            ) -> *mut c_void;
            #[cfg(windows)]
            fn _wfopen(filename: *const u16, mode: *const u16) -> *mut c_void;
        }
        #[cfg(windows)]
        let file = {
            // Windows also requires mode to be wchar_t.
            let filename = ottd2fs_terminated(filename);
            let mode = ottd2fs_terminated(mode);
            // SAFETY: Both strings are terminated and live for the call.
            unsafe { _wfopen(filename.as_ptr(), mode.as_ptr()) }
        };
        #[cfg(not(windows))]
        let file = {
            let filename = c_string(filename);
            let mode = c_string(mode);
            // SAFETY: Both strings are terminated and live for the call.
            unsafe { fopen(filename.as_ptr(), mode.as_ptr()) }
        };
        NonNull::new(file).map(Self)
    }

    /// The `FILE *`, still owned by this handle.
    pub(crate) fn as_ptr(&self) -> *mut c_void {
        self.0.as_ptr()
    }

    /// The `FILE *`, which the caller now closes.
    pub(crate) fn release(self) -> *mut c_void {
        std::mem::ManuallyDrop::new(self).as_ptr()
    }

    /// Close the file, and tell whether all that was written to it reached the system.
    #[expect(unsafe_code, reason = "closes the file the handle owns")]
    pub(crate) fn close(self) -> bool {
        // SAFETY: The handle gives its open file up, which is closed once.
        unsafe { close_file(self.release()) }
    }

    /// `fread(buffer, 1, buffer.len(), file)`: the number of bytes read.
    #[expect(unsafe_code, reason = "a C runtime call on the open file")]
    pub(crate) fn read(&mut self, buffer: &mut [u8]) -> usize {
        // SAFETY: The handle owns its open file, and `buffer` is writable for its length.
        unsafe { read_file(self.as_ptr(), buffer.as_mut_ptr(), buffer.len()) }
    }

    /// `fread(text.data(), filesize, 1, file)` into a new `std::string` of `filesize` bytes: the
    /// file's contents, or `None` when that one item could not be read whole, as it cannot be
    /// when it is empty.
    pub(crate) fn read_text(&mut self, filesize: usize) -> Option<Vec<u8>> {
        let mut text = Vec::new();
        if text.try_reserve_exact(filesize).is_err() {
            // The size of a directory, which can be opened, is the largest `long`.
            crate::error_func::terminate("basic_string::_M_create");
        }
        text.resize(filesize, 0);
        (filesize != 0 && self.read(&mut text) == filesize).then_some(text)
    }

    /// `feof(file)`: whether a read met the end of the file.
    #[expect(unsafe_code, reason = "a C runtime call on the open file")]
    pub(crate) fn eof(&self) -> bool {
        unsafe extern "C" {
            fn feof(file: *mut c_void) -> c_int;
        }
        // SAFETY: The handle owns its open file.
        unsafe { feof(self.as_ptr()) != 0 }
    }

    /// `fwrite(buffer, 1, buffer.len(), file)`: the number of bytes written.
    pub(crate) fn write(&mut self, buffer: &[u8]) -> usize {
        write_file(self.as_ptr(), buffer)
    }

    /// `clearerr(file)`: forget that a read met the end of the file or failed.
    #[expect(unsafe_code, reason = "a C runtime call on the open file")]
    pub(crate) fn clear_error(&mut self) {
        unsafe extern "C" {
            fn clearerr(file: *mut c_void);
        }
        // SAFETY: The handle owns its open file.
        unsafe { clearerr(self.as_ptr()) };
    }

    /// `ftell(file)`.
    pub(crate) fn tell(&self) -> c_long {
        tell_file(self.as_ptr())
    }

    /// `fseek(file, offset, origin)`.
    pub(crate) fn seek(&mut self, offset: usize, origin: c_int) -> c_int {
        seek_file(self.as_ptr(), offset, origin)
    }
}

impl Drop for FileHandle {
    #[expect(unsafe_code, reason = "closes the file the handle owns")]
    fn drop(&mut self) {
        // SAFETY: The handle owns its open file and closes it once.
        unsafe { close_file(self.as_ptr()) };
    }
}

/// The part of `name` before its first NUL, where `c_str()` ends for the system.
pub(crate) fn until_nul(name: &[u8]) -> &[u8] {
    let end = name.iter().position(|&byte| byte == 0);
    &name[..end.unwrap_or(name.len())]
}

/// `name` as a C string, which ends at the first NUL.
pub(crate) fn c_string(name: &[u8]) -> std::ffi::CString {
    std::ffi::CString::new(until_nul(name)).unwrap_or_default()
}

/// `OTTD2FS(name)`: a name in the encoding of the file system, which is the same bytes, and
/// ends at the first NUL as the system reads it.
#[cfg(unix)]
pub(crate) fn ottd2fs(name: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(OsStr::from_bytes(until_nul(name)))
}

/// `FS2OTTD(name)`: a name of the file system in the game's encoding, which is the same bytes.
#[cfg(unix)]
pub(crate) fn fs2ottd(name: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    name.as_bytes().to_vec()
}

/// `CP_UTF8`.
#[cfg(windows)]
const CP_UTF8: u32 = 65001;

/// `OTTD2FS(name)` with the conversion of the system, whose replacement of malformed bytes
/// file names must share with the C++ side; empty where it fails.
#[cfg(windows)]
#[expect(unsafe_code, reason = "two system calls over live buffers")]
fn ottd2fs_wide(name: &[u8]) -> Vec<u16> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MultiByteToWideChar(
            code_page: u32,
            flags: u32,
            multi_byte: *const u8,
            multi_byte_length: c_int,
            wide: *mut u16,
            wide_length: c_int,
        ) -> c_int;
    }
    let name = until_nul(name);
    let name_len = c_int::try_from(name.len()).unwrap_or(c_int::MAX);
    // SAFETY: `name` is readable for `name_len` bytes, and a length of zero asks for the size.
    let len = unsafe {
        MultiByteToWideChar(CP_UTF8, 0, name.as_ptr(), name_len, std::ptr::null_mut(), 0)
    };
    let mut wide = vec![0; usize::try_from(len).unwrap_or(0)];
    if len > 0 {
        // SAFETY: As above, and `wide` is writable for `len` units.
        unsafe { MultiByteToWideChar(CP_UTF8, 0, name.as_ptr(), name_len, wide.as_mut_ptr(), len) };
    }
    wide
}

/// `OTTD2FS(name).c_str()`.
#[cfg(windows)]
pub(crate) fn ottd2fs_terminated(name: &[u8]) -> Vec<u16> {
    let mut wide = ottd2fs_wide(name);
    wide.push(0);
    wide
}

/// `OTTD2FS(name)` as a path.
#[cfg(windows)]
pub(crate) fn ottd2fs(name: &[u8]) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_wide(&ottd2fs_wide(name)))
}

/// `FS2OTTD(name)`: the UTF-8 form of a wide name; empty where the conversion fails.
#[cfg(windows)]
#[expect(unsafe_code, reason = "two system calls over live buffers")]
pub(crate) fn fs2ottd(name: &OsStr) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WideCharToMultiByte(
            code_page: u32,
            flags: u32,
            wide: *const u16,
            wide_length: c_int,
            multi_byte: *mut u8,
            multi_byte_length: c_int,
            default_char: *const u8,
            used_default_char: *mut c_int,
        ) -> c_int;
    }
    let name: Vec<u16> = name.encode_wide().collect();
    let name_len = c_int::try_from(name.len()).unwrap_or(c_int::MAX);
    let convert = |output: *mut u8, length: c_int| {
        // SAFETY: `name` is readable for `name_len` units, and `output` is writable for
        // `length` bytes; a length of zero asks for the size.
        unsafe {
            WideCharToMultiByte(
                CP_UTF8,
                0,
                name.as_ptr(),
                name_len,
                output,
                length,
                std::ptr::null(),
                std::ptr::null_mut(),
            )
        }
    };
    let len = convert(std::ptr::null_mut(), 0);
    let mut utf8 = vec![0; usize::try_from(len).unwrap_or(0)];
    if len > 0 {
        convert(utf8.as_mut_ptr(), len);
    }
    utf8
}

#[cfg(test)]
mod tests;
