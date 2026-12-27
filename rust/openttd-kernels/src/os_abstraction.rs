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
//! Safety contract: a [`Socket`] is a number that the system checks, so a call with a closed one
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
        IPV6_V6ONLY, NI_NUMERICHOST, SO_BROADCAST, SO_ERROR, SO_REUSEPORT as REUSE_PORT,
        SOCK_DGRAM, SOCK_STREAM, SOL_SOCKET, TCP_NODELAY, accept, addrinfo, bind,
        close as closesocket, connect, fd_set, freeaddrinfo, getaddrinfo, getnameinfo, getpeername,
        getsockname, getsockopt, listen, recv, recvfrom, select, send, sendto, setsockopt,
        sockaddr, sockaddr_in, sockaddr_in6, sockaddr_storage, socket, socklen_t, timeval,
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

    /// `FD_SETSIZE`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "the original passes the small constant as an `int`"
    )]
    pub(crate) const FD_SETSIZE: std::ffi::c_int = libc::FD_SETSIZE as std::ffi::c_int;

    /// `FD_SET(sock, set)`.
    #[expect(unsafe_code, reason = "the system's macro over a set of the caller")]
    pub(crate) fn fd_set_insert(sock: RawSocket, set: &mut fd_set) {
        // SAFETY: The module's contract; the call checks the number against the set's size.
        unsafe { libc::FD_SET(sock, set) };
    }
    /// `FD_ISSET(sock, set)`.
    #[expect(unsafe_code, reason = "the system's macro over a set of the caller")]
    pub(crate) fn fd_set_contains(sock: RawSocket, set: &fd_set) -> bool {
        // SAFETY: As above.
        unsafe { libc::FD_ISSET(sock, set) }
    }
}

/// The system's names for what this and `address.rs` call, in the types of the C interface.
#[cfg(windows)]
pub(crate) mod system {
    use std::ffi::c_int;
    use windows_sys::Win32::Networking::WinSock;
    // Windows has no SO_REUSEPORT, but for our usecases SO_REUSEADDR does the same job.
    pub(crate) use windows_sys::Win32::Networking::WinSock::{
        ADDRINFOA as addrinfo, FD_SET as fd_set, INVALID_SOCKET, IPPROTO_IPV6, IPPROTO_TCP,
        IPV6_V6ONLY, SO_BROADCAST, SO_ERROR, SO_REUSEADDR as REUSE_PORT, SOCK_DGRAM, SOCK_STREAM,
        SOCKADDR as sockaddr, SOCKADDR_IN as sockaddr_in, SOCKADDR_IN6 as sockaddr_in6,
        SOCKADDR_STORAGE as sockaddr_storage, SOCKET as RawSocket, SOL_SOCKET, TCP_NODELAY,
        TIMEVAL as timeval, accept, bind, closesocket, connect, freeaddrinfo, getaddrinfo,
        getnameinfo, getpeername, getsockname, getsockopt, listen, recv, recvfrom, select, send,
        sendto, setsockopt, socket, socklen_t,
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

    /// `FD_SETSIZE`, which the system's `select` ignores.
    pub(crate) const FD_SETSIZE: c_int = 64;

    /// `FD_SET(sock, set)`, a macro of the system's header: a set is a list of sockets, and a
    /// full one takes no more.
    pub(crate) fn fd_set_insert(sock: RawSocket, set: &mut fd_set) {
        if fd_set_contains(sock, set) {
            return;
        }
        if let Some(place) = set.fd_array.get_mut(set.fd_count as usize) {
            *place = sock;
            set.fd_count += 1;
        }
    }
    /// `FD_ISSET(sock, set)`.
    pub(crate) fn fd_set_contains(sock: RawSocket, set: &fd_set) -> bool {
        set.fd_array[..set.fd_count as usize].contains(&sock)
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
    #[cfg(any(test, feature = "native-test-support"))]
    pub(crate) const fn from_raw(raw: system::RawSocket) -> Self {
        Self(raw)
    }

    /// The system's number of this socket.
    pub(crate) const fn raw(self) -> system::RawSocket {
        self.0
    }

    /// The socket as a service table passes it: `(intptr_t)sock`.
    #[cfg(unix)]
    pub(crate) const fn to_service(self) -> isize {
        self.0 as isize
    }
    /// The socket as a service table passes it: `(intptr_t)sock`.
    #[cfg(windows)]
    pub(crate) const fn to_service(self) -> isize {
        self.0.cast_signed()
    }

    /// `bind(sock, address, address_length)` to the bytes of an address, or the system's error.
    #[expect(unsafe_code, reason = "a system call over the caller's bytes")]
    pub(crate) fn bind(self, address: &[u8]) -> Result<(), NetworkError> {
        let (name, length) = (address.as_ptr().cast(), address_length(address));
        // SAFETY: The module's contract; `address` is readable for its length.
        let result = unsafe { system::bind(self.0, name, length) };
        if result == 0 {
            Ok(())
        } else {
            Err(NetworkError::get_last())
        }
    }

    /// `connect(sock, address, address_length)` to the bytes of an address, or the system's error.
    #[expect(unsafe_code, reason = "a system call over the caller's bytes")]
    pub(crate) fn connect(self, address: &[u8]) -> Result<(), NetworkError> {
        let (name, length) = (address.as_ptr().cast(), address_length(address));
        // SAFETY: The module's contract; `address` is readable for its length.
        let result = unsafe { system::connect(self.0, name, length) };
        if result == 0 {
            Ok(())
        } else {
            Err(NetworkError::get_last())
        }
    }

    /// `accept(sock, address, address_length)`: the socket of a connection that waits, or
    /// `INVALID_SOCKET`.
    ///
    /// # Safety
    /// `address` is writable for `address_length` bytes.
    #[expect(unsafe_code, reason = "a system call over the caller's buffer")]
    pub(crate) unsafe fn accept(
        self,
        address: *mut system::sockaddr,
        address_length: &mut system::socklen_t,
    ) -> Self {
        // SAFETY: The module's and the caller's contract.
        Self(unsafe { system::accept(self.0, address, address_length) })
    }

    /// `send(sock, buffer, size, 0)`, `SocketSender`: the call's result, on -1 of which the
    /// system's last error is the call's.
    #[cfg(unix)]
    #[expect(unsafe_code, reason = "a system call over the caller's bytes")]
    pub(crate) fn send(self, buffer: &[u8]) -> isize {
        // SAFETY: The module's contract; `buffer` is readable for its length.
        unsafe { system::send(self.0, buffer.as_ptr().cast(), buffer.len(), 0) }
    }
    /// `send(sock, buffer, size, 0)`, `SocketSender`: the call's result, on -1 of which the
    /// system's last error is the call's.
    #[cfg(windows)]
    #[expect(unsafe_code, reason = "a system call over the caller's bytes")]
    pub(crate) fn send(self, buffer: &[u8]) -> isize {
        // SAFETY: The module's contract; `buffer` is readable for its length.
        unsafe { system::send(self.0, buffer.as_ptr(), buffer_length(buffer), 0) as isize }
    }

    /// `recv(sock, buffer, size, 0)`, `SocketReceiver`: the call's result, on -1 of which the
    /// system's last error is the call's.
    #[cfg(unix)]
    #[expect(unsafe_code, reason = "a system call over the caller's buffer")]
    pub(crate) fn recv(self, buffer: &mut [u8]) -> isize {
        // SAFETY: The module's contract; `buffer` is writable for its length.
        unsafe { system::recv(self.0, buffer.as_mut_ptr().cast(), buffer.len(), 0) }
    }
    /// `recv(sock, buffer, size, 0)`, `SocketReceiver`: the call's result, on -1 of which the
    /// system's last error is the call's.
    #[cfg(windows)]
    #[expect(unsafe_code, reason = "a system call over the caller's buffer")]
    pub(crate) fn recv(self, buffer: &mut [u8]) -> isize {
        let size = buffer_length(buffer);
        // SAFETY: The module's contract; `buffer` is writable for its length.
        unsafe { system::recv(self.0, buffer.as_mut_ptr(), size, 0) as isize }
    }

    /// `sendto(sock, buffer, size, 0, address, address_length)` to the bytes of an address: the
    /// call's result, on -1 of which the system's last error is the call's.
    #[cfg(unix)]
    #[expect(unsafe_code, reason = "a system call over the caller's bytes")]
    pub(crate) fn send_to(self, buffer: &[u8], address: &[u8]) -> isize {
        let (data, size) = (buffer.as_ptr().cast(), buffer.len());
        let (name, length) = (address.as_ptr().cast(), address_length(address));
        // SAFETY: The module's contract; both slices are readable for their lengths.
        unsafe { system::sendto(self.0, data, size, 0, name, length) }
    }
    /// `sendto(sock, buffer, size, 0, address, address_length)` to the bytes of an address: the
    /// call's result, on -1 of which the system's last error is the call's.
    #[cfg(windows)]
    #[expect(unsafe_code, reason = "a system call over the caller's bytes")]
    pub(crate) fn send_to(self, buffer: &[u8], address: &[u8]) -> isize {
        let (data, size) = (buffer.as_ptr(), buffer_length(buffer));
        let (name, length) = (address.as_ptr().cast(), address_length(address));
        // SAFETY: The module's contract; both slices are readable for their lengths.
        unsafe { system::sendto(self.0, data, size, 0, name, length) as isize }
    }

    /// `recvfrom(sock, buffer, size, 0, address, address_length)` into `buffer`: the call's result,
    /// on -1 of which the system's last error is the call's.
    ///
    /// # Safety
    /// `address` is writable for `address_length` bytes.
    #[cfg(unix)]
    #[expect(unsafe_code, reason = "a system call over the caller's buffers")]
    pub(crate) unsafe fn recv_from(
        self,
        buffer: &mut [u8],
        address: *mut system::sockaddr,
        address_length: &mut system::socklen_t,
    ) -> isize {
        let (data, size) = (buffer.as_mut_ptr().cast(), buffer.len());
        // SAFETY: The module's and the caller's contract; `buffer` is writable for its length.
        unsafe { system::recvfrom(self.0, data, size, 0, address, address_length) }
    }
    /// `recvfrom(sock, buffer, size, 0, address, address_length)` into `buffer`: the call's result,
    /// on -1 of which the system's last error is the call's.
    ///
    /// # Safety
    /// `address` is writable for `address_length` bytes.
    #[cfg(windows)]
    #[expect(unsafe_code, reason = "a system call over the caller's buffers")]
    pub(crate) unsafe fn recv_from(
        self,
        buffer: &mut [u8],
        address: *mut system::sockaddr,
        address_length: &mut system::socklen_t,
    ) -> isize {
        let (data, size) = (buffer.as_mut_ptr(), buffer_length(buffer));
        // SAFETY: The module's and the caller's contract; `buffer` is writable for its length.
        unsafe { system::recvfrom(self.0, data, size, 0, address, address_length) as isize }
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

/// The length of an address's bytes, at most those of `sockaddr_storage`, as the system takes it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original's cast of an address's length"
)]
const fn address_length(address: &[u8]) -> system::socklen_t {
    system::socklen(address.len() as c_int)
}

/// `static_cast<int>(buffer.size())`, as the system takes the size of a packet's bytes.
#[cfg(windows)]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original's cast of a packet's size"
)]
const fn buffer_length(buffer: &[u8]) -> c_int {
    buffer.len() as c_int
}

/// `fd_set`: the sockets [`select`] or [`select_write`] asks about, and afterwards those that are ready.
pub(crate) struct FdSet(system::fd_set);

impl FdSet {
    /// `FD_ZERO(&set)`, and `FD_SET(sock, &set)` for each of `sockets`.
    #[expect(unsafe_code, reason = "zeroes a record of the system")]
    pub(crate) fn new(sockets: impl IntoIterator<Item = Socket>) -> Self {
        // SAFETY: Zero is a valid value of each field of `fd_set`, and the empty set.
        let mut set = unsafe { std::mem::zeroed() };
        for sock in sockets {
            system::fd_set_insert(sock.0, &mut set);
        }
        Self(set)
    }

    /// `FD_SET(sock, &set)`.
    pub(crate) fn insert(&mut self, sock: Socket) {
        system::fd_set_insert(sock.0, &mut self.0);
    }

    /// `FD_ISSET(sock, &set)`.
    pub(crate) fn contains(&self, sock: Socket) -> bool {
        system::fd_set_contains(sock.0, &self.0)
    }
}

/// `select(FD_SETSIZE, &read_fd, &write_fd, nullptr, &tv)` without waiting: leaves in the sets the
/// sockets that can be read and written to, and returns their number, or the system's error.
pub(crate) fn select(read_fd: &mut FdSet, write_fd: &mut FdSet) -> Result<c_int, NetworkError> {
    select_sets(Some(read_fd), write_fd)
}

/// `select(FD_SETSIZE, nullptr, &write_fd, nullptr, &tv)` without waiting: leaves in `write_fd`
/// the sockets that can be written to, and returns their number, or the system's error.
pub(crate) fn select_write(write_fd: &mut FdSet) -> Result<c_int, NetworkError> {
    select_sets(None, write_fd)
}

/// The call of [`select`] and [`select_write`].
#[expect(unsafe_code, reason = "a system call over local records")]
fn select_sets(read_fd: Option<&mut FdSet>, write_fd: &mut FdSet) -> Result<c_int, NetworkError> {
    let mut tv = system::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    let read_fd = read_fd.map_or(std::ptr::null_mut(), |set| &raw mut set.0);
    // SAFETY: The module's contract; the sets and the time are writable for the call.
    let n = unsafe {
        system::select(
            system::FD_SETSIZE,
            read_fd,
            &raw mut write_fd.0,
            std::ptr::null_mut(),
            &raw mut tv,
        )
    };
    if n < 0 {
        Err(NetworkError::get_last())
    } else {
        Ok(n)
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

/// `FormatMessage` for `error`, or `Unknown error` with its number, which is an `int` here.
#[cfg(windows)]
fn error_text(error: c_int) -> Vec<u8> {
    system_message(error.cast_unsigned())
        .unwrap_or_else(|| format!("Unknown error {error}").into_bytes())
}

/// `FormatMessage` for the system's error `code`; `None` where it has no text.
#[cfg(windows)]
pub(crate) fn system_message(code: u32) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS,
    };
    format_message(
        FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
        std::ptr::null_mut(),
        code,
    )
}

/// `FormatMessage(flags, module, code, ...)` in the default language; `None` where it fails.
///
/// `module` is null or a loaded module that stays loaded.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call over a local buffer")]
pub(crate) fn format_message(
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

/// `setsockopt(s, SOL_SOCKET, SO_BROADCAST, ...)`: let the socket send to broadcast addresses;
/// whether it succeeded.
pub(crate) fn set_broadcast(d: Socket) -> bool {
    d.set_option(system::SOL_SOCKET, system::SO_BROADCAST, 1)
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

#[cfg(test)]
pub(crate) mod tests;
