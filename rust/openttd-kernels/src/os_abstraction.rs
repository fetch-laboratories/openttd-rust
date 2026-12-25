/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/os_abstraction.h`/`.cpp`: network stuff has many things that need to be
//! implemented per system: sockets, their options and their errors.
//!
//! Every system call is the C interface's own, because `std::net` differs from the original in
//! what players see: its lookup flags, socket options, address and error texts.
//!
//! Safety contract: a [`SOCKET`] is a number that the system checks, so a call with a closed one
//! fails and touches no memory. Each call reads or writes only the buffers it is given, for its
//! own duration. Each `SAFETY` line below cites this contract.

use crate::industrytype::NativeVec;
use crate::services::ByteSpan;
use std::ffi::c_int;

/// The system's names for what this and `address.rs` call, in the types of the C interface.
#[cfg(unix)]
pub(crate) mod system {
    pub(crate) use libc::{
        AF_INET, AF_INET6, AF_UNSPEC, AI_ADDRCONFIG, AI_PASSIVE, IPPROTO_IPV6, IPPROTO_TCP,
        IPV6_V6ONLY, NI_NUMERICHOST, SO_ERROR, SO_REUSEPORT as REUSE_PORT, SOCK_DGRAM, SOCK_STREAM,
        SOL_SOCKET, TCP_NODELAY, addrinfo, bind, close as closesocket, freeaddrinfo, getaddrinfo,
        getnameinfo, getpeername, getsockname, getsockopt, listen, setsockopt, sockaddr,
        sockaddr_in, sockaddr_in6, sockaddr_storage, socket, socklen_t,
    };
    /// What `SOCKET` is in C.
    pub(crate) type RawSocket = std::ffi::c_int;
    /// `INVALID_SOCKET`.
    pub(crate) const INVALID_SOCKET: RawSocket = -1;
    /// What `getsockopt` and `setsockopt` take an option's value as.
    pub(crate) type OptionValue = std::ffi::c_void;

    /// `(int)length`.
    pub(crate) const fn length(length: socklen_t) -> std::ffi::c_int {
        length.cast_signed()
    }
    /// `(socklen_t)length`.
    pub(crate) const fn socklen(length: std::ffi::c_int) -> socklen_t {
        length.cast_unsigned()
    }
    /// `(int)runp->ai_addrlen`.
    pub(crate) const fn entry_length(runp: &addrinfo) -> std::ffi::c_int {
        length(runp.ai_addrlen)
    }
}

/// The system's names for what this and `address.rs` call, in the types of the C interface.
#[cfg(windows)]
pub(crate) mod system {
    use std::ffi::c_int;
    use windows_sys::Win32::Networking::WinSock;
    // Windows has no SO_REUSEPORT, but for our usecases SO_REUSEADDR does the same job.
    pub(crate) use windows_sys::Win32::Networking::WinSock::{
        ADDRINFOA as addrinfo, INVALID_SOCKET, IPPROTO_IPV6, IPPROTO_TCP, IPV6_V6ONLY, SO_ERROR,
        SO_REUSEADDR as REUSE_PORT, SOCK_DGRAM, SOCK_STREAM, SOCKADDR as sockaddr,
        SOCKADDR_IN as sockaddr_in, SOCKADDR_IN6 as sockaddr_in6,
        SOCKADDR_STORAGE as sockaddr_storage, SOCKET as RawSocket, SOL_SOCKET, TCP_NODELAY, bind,
        closesocket, freeaddrinfo, getaddrinfo, getnameinfo, getpeername, getsockname, getsockopt,
        listen, setsockopt, socket, socklen_t,
    };
    /// `AF_UNSPEC`.
    pub(crate) const AF_UNSPEC: c_int = WinSock::AF_UNSPEC as c_int;
    /// `AF_INET`.
    pub(crate) const AF_INET: c_int = WinSock::AF_INET as c_int;
    /// `AF_INET6`.
    pub(crate) const AF_INET6: c_int = WinSock::AF_INET6 as c_int;
    /// `AI_ADDRCONFIG`.
    pub(crate) const AI_ADDRCONFIG: c_int = WinSock::AI_ADDRCONFIG.cast_signed();
    /// `AI_PASSIVE`.
    pub(crate) const AI_PASSIVE: c_int = WinSock::AI_PASSIVE.cast_signed();
    /// `NI_NUMERICHOST`.
    pub(crate) const NI_NUMERICHOST: c_int = WinSock::NI_NUMERICHOST.cast_signed();
    /// What `getsockopt` and `setsockopt` take an option's value as.
    pub(crate) type OptionValue = u8;

    /// `(int)length`.
    pub(crate) const fn length(length: socklen_t) -> c_int {
        length
    }
    /// `(socklen_t)length`.
    pub(crate) const fn socklen(length: c_int) -> socklen_t {
        length
    }
    /// `(int)runp->ai_addrlen`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "the original's cast of an address's length"
    )]
    pub(crate) const fn entry_length(runp: &addrinfo) -> c_int {
        runp.ai_addrlen as c_int
    }
}

/// `SOCKET`: a socket of the system.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Socket(system::RawSocket);

impl Socket {
    /// `INVALID_SOCKET`.
    pub(crate) const INVALID_SOCKET: Self = Self(system::INVALID_SOCKET);

    /// `socket(family, socktype, protocol)`: open a socket, or `INVALID_SOCKET`.
    #[expect(unsafe_code, reason = "a system call without pointers")]
    pub(crate) fn open(family: c_int, socktype: c_int, protocol: c_int) -> Self {
        // SAFETY: The module's contract.
        Self(unsafe { system::socket(family, socktype, protocol) })
    }

    /// The socket of the system with this number.
    #[cfg(test)]
    pub(crate) const fn from_raw(raw: system::RawSocket) -> Self {
        Self(raw)
    }

    /// The system's number of this socket.
    pub(crate) const fn raw(self) -> system::RawSocket {
        self.0
    }

    /// `closesocket(sock)`.
    #[expect(unsafe_code, reason = "a system call without pointers")]
    pub(crate) fn close(self) {
        // SAFETY: The module's contract.
        unsafe { system::closesocket(self.0) };
    }

    /// `setsockopt(sock, level, option, &value, sizeof(value))` for a value of type `int`;
    /// whether it succeeded.
    #[expect(unsafe_code, reason = "a system call over a local value")]
    pub(crate) fn set_option(self, level: c_int, option: c_int, value: c_int) -> bool {
        let value = (&raw const value).cast::<system::OptionValue>();
        // SAFETY: The module's contract; `value` is readable for its size.
        unsafe { system::setsockopt(self.0, level, option, value, INT_LENGTH) == 0 }
    }
}

/// `sizeof(int)` as a socket option's length.
const INT_LENGTH: system::socklen_t = system::socklen(int_size_of::<c_int>());

/// `(int)sizeof(T)`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original passes the size of a small record as an `int`"
)]
pub(crate) const fn int_size_of<T>() -> c_int {
    size_of::<T>() as c_int
}

crate::abi::shared_records! {
    fn abi_record;
    /// Abstraction of a network error where all implementation details of the error codes are
    /// encapsulated in this record and the abstraction layer.
    #[derive(Debug)]
    "OpenTTDNetworkError" ["network_address"] => pub struct NetworkError {
        /// The underlying error number from errno or `WSAGetLastError`.
        pub error: i32,
        /// The string representation of the error (set on first call to `AsString`).
        pub message: NativeVec<u8> => "RustVector<uint8_t>",
    }
}

#[cfg(unix)]
pub(crate) use libc::{
    ECONNRESET as CONNECTION_RESET, EINPROGRESS as CONNECT_IN_PROGRESS, EWOULDBLOCK as WOULD_BLOCK,
};
#[cfg(windows)]
pub(crate) use windows_sys::Win32::Networking::WinSock::{
    WSAECONNRESET as CONNECTION_RESET, WSAEWOULDBLOCK as CONNECT_IN_PROGRESS,
    WSAEWOULDBLOCK as WOULD_BLOCK,
};

impl NetworkError {
    /// Construct the network error with the given error code. Its message is determined
    /// automatically based on the error number.
    fn new(error: c_int) -> Self {
        Self {
            error,
            message: NativeVec::new(),
        }
    }

    /// `HasError`: check whether an error was actually set.
    pub(crate) fn has_error(&self) -> bool {
        self.error != 0
    }

    /// `WouldBlock`: check whether this error describes that the operation would block.
    pub(crate) fn would_block(&self) -> bool {
        // EWOULDBLOCK and EAGAIN, either of which POSIX.1 allows, are the same on Linux.
        self.error == WOULD_BLOCK
    }

    /// `IsConnectionReset`: check whether this error describes a connection reset.
    pub(crate) fn is_connection_reset(&self) -> bool {
        self.error == CONNECTION_RESET
    }

    /// `IsConnectInProgress`: check whether this error describes a connect is in progress.
    pub(crate) fn is_connect_in_progress(&self) -> bool {
        self.error == CONNECT_IN_PROGRESS
    }

    /// `AsString`: get the string representation of the error message.
    pub(crate) fn as_string(&mut self) -> &[u8] {
        if self.message.is_empty() {
            self.message = NativeVec::from_vec(error_text(self.error));
        }
        &self.message
    }

    /// `GetLast`: get the last network error.
    pub(crate) fn get_last() -> Self {
        Self::new(last_error())
    }
}

/// `errno`.
#[cfg(unix)]
fn last_error() -> c_int {
    std::io::Error::last_os_error()
        .raw_os_error()
        .unwrap_or_default()
}

/// `WSAGetLastError()`.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call without arguments")]
fn last_error() -> c_int {
    // SAFETY: The module's contract.
    unsafe { windows_sys::Win32::Networking::WinSock::WSAGetLastError() }
}

/// `strerror(error)`, by the variant that shares no buffer between threads.
#[cfg(unix)]
#[expect(unsafe_code, reason = "a system call over a local buffer")]
fn error_text(error: c_int) -> Vec<u8> {
    let mut buffer = [0_u8; 512];
    // SAFETY: The module's contract; the buffer is writable for its length.
    unsafe { libc::strerror_r(error, buffer.as_mut_ptr().cast(), buffer.len()) };
    crate::stdio::until_nul(&buffer).to_vec()
}

/// `FormatMessage` for `error`, or `Unknown error` with its number.
#[cfg(windows)]
fn error_text(error: c_int) -> Vec<u8> {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS,
    };
    format_message(
        FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
        std::ptr::null_mut(),
        error.cast_unsigned(),
    )
    .unwrap_or_else(|| format!("Unknown error {error}").into_bytes())
}

/// `FormatMessage(flags, module, code, ...)` in the default language; `None` where it fails.
///
/// `module` is null or a loaded module that stays loaded.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call over a local buffer")]
fn format_message(
    flags: u32,
    module: windows_sys::Win32::Foundation::HMODULE,
    code: u32,
) -> Option<Vec<u8>> {
    use std::os::windows::ffi::OsStringExt;
    /// `MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT)`.
    const DEFAULT_LANGUAGE: u32 = 1 << 10;

    let mut buffer = [0_u16; 512];
    // SAFETY: The module's contract; the buffer is writable for its length, and the flags
    // `FROM_SYSTEM` and `IGNORE_INSERTS` make the call read no arguments.
    let length = unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::FormatMessageW(
            flags,
            module.cast_const().cast(),
            code,
            DEFAULT_LANGUAGE,
            buffer.as_mut_ptr(),
            int_size_of::<[u16; 512]>().cast_unsigned() / 2,
            std::ptr::null(),
        )
    };
    if length == 0 {
        return None;
    }
    let text = buffer.split(|&unit| unit == 0).next().unwrap_or_default();
    Some(crate::stdio::fs2ottd(&std::ffi::OsString::from_wide(text)))
}

/// `gai_strerror(error)`.
#[cfg(unix)]
#[expect(unsafe_code, reason = "reads the system's static text")]
pub(crate) fn gai_strerror(error: c_int) -> Vec<u8> {
    // SAFETY: The module's contract; the system returns a static text for every number.
    unsafe { std::ffi::CStr::from_ptr(libc::gai_strerror(error)) }
        .to_bytes()
        .to_vec()
}

/// `gai_strerror(error)`, which on Windows is an inline function of the system's header, so that
/// no library exports it.
#[cfg(windows)]
pub(crate) fn gai_strerror(error: c_int) -> Vec<u8> {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS,
    };
    /// `FORMAT_MESSAGE_MAX_WIDTH_MASK`: no line end but those the text itself has.
    const FORMAT_MESSAGE_MAX_WIDTH_MASK: u32 = 0xFF;
    format_message(
        FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS | FORMAT_MESSAGE_MAX_WIDTH_MASK,
        std::ptr::null_mut(),
        error.cast_unsigned(),
    )
    .unwrap_or_default()
}

/// `SetNonBlocking`: try to set the socket into non-blocking mode; whether it succeeded.
#[cfg(unix)]
#[expect(unsafe_code, reason = "a system call over a local value")]
pub(crate) fn set_non_blocking(d: Socket) -> bool {
    let mut nonblocking: c_int = 1;
    // SAFETY: The module's contract; `FIONBIO` reads one `int`.
    unsafe { libc::ioctl(d.0, libc::FIONBIO, &raw mut nonblocking) == 0 }
}

/// `SetNonBlocking`: try to set the socket into non-blocking mode; whether it succeeded.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call over a local value")]
pub(crate) fn set_non_blocking(d: Socket) -> bool {
    use windows_sys::Win32::Networking::WinSock::{FIONBIO, ioctlsocket};
    let mut nonblocking = 1;
    // SAFETY: The module's contract; `FIONBIO` reads one `u_long`.
    unsafe { ioctlsocket(d.0, FIONBIO, &raw mut nonblocking) == 0 }
}

/// `SetNoDelay`: try to set the socket to not delay sending; whether it succeeded.
pub(crate) fn set_no_delay(d: Socket) -> bool {
    d.set_option(system::IPPROTO_TCP, system::TCP_NODELAY, 1)
}

/// `SetReusePort`: try to set the socket to reuse ports; whether it succeeded.
pub(crate) fn set_reuse_port(d: Socket) -> bool {
    d.set_option(system::SOL_SOCKET, system::REUSE_PORT, 1)
}

/// `GetSocketError`: get the error from a socket, if any.
#[expect(unsafe_code, reason = "a system call over local values")]
pub(crate) fn get_socket_error(d: Socket) -> NetworkError {
    let mut err: c_int = 0;
    let mut len = INT_LENGTH;
    let value = (&raw mut err).cast::<system::OptionValue>();
    // SAFETY: The module's contract; `value` is writable for `len` bytes.
    let result = unsafe {
        system::getsockopt(
            d.0,
            system::SOL_SOCKET,
            system::SO_ERROR,
            value,
            &raw mut len,
        )
    };
    if result != 0 {
        return NetworkError {
            error: -1,
            message: NativeVec::from_vec(b"Could not get error for socket".to_vec()),
        };
    }

    NetworkError::new(err)
}

/// `NetworkError::AsString` for C++; the span lasts as long as the error.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_error_as_string(error: &mut NetworkError) -> ByteSpan {
    ByteSpan::of(error.as_string())
}

/// `NetworkError::~NetworkError` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_error_free(error: &mut NetworkError) {
    drop(std::mem::take(&mut error.message));
}

/// `NetworkError::GetLast` for C++, stored in `error`, which holds none yet.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_error_get_last(error: &mut NetworkError) {
    *error = NetworkError::get_last();
}

/// `NetworkError::HasError` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_error_has_error(error: &NetworkError) -> u8 {
    u8::from(error.has_error())
}

/// `NetworkError::IsConnectInProgress` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_error_is_connect_in_progress(error: &NetworkError) -> u8 {
    u8::from(error.is_connect_in_progress())
}

/// `SetNonBlocking` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_set_non_blocking(d: Socket) -> u8 {
    u8::from(set_non_blocking(d))
}

/// `SetNoDelay` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_set_no_delay(d: Socket) -> u8 {
    u8::from(set_no_delay(d))
}

/// `SetReusePort` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_set_reuse_port(d: Socket) -> u8 {
    u8::from(set_reuse_port(d))
}

/// `GetSocketError` for C++, stored in `error`, which holds none yet.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_get_socket_error(d: Socket, error: &mut NetworkError) {
    *error = get_socket_error(d);
}

#[cfg(test)]
pub(crate) mod tests;
