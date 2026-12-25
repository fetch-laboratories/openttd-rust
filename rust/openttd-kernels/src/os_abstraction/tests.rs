/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of error codes and texts, on errors that real sockets give.

use super::{NetworkError, Socket, get_socket_error, last_error, set_non_blocking};
use crate::address::NetworkAddress;
use crate::os_abstraction::system::{self, AF_INET, SOCK_STREAM};
use std::ffi::c_int;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

/// Store what the system's last error is, as a failing call does.
#[expect(unsafe_code, reason = "stores this thread's last error")]
pub(crate) fn set_last_error(error: c_int) {
    #[cfg(unix)]
    // SAFETY: `errno` of this thread.
    unsafe {
        *libc::__errno_location() = error;
    }
    #[cfg(windows)]
    // SAFETY: The call takes a number.
    unsafe {
        windows_sys::Win32::Networking::WinSock::WSASetLastError(error);
    }
}

/// The error of `connect` to `port` of this machine, on a socket that does not block.
#[expect(unsafe_code, reason = "a system call over the address of a record")]
fn connect(sock: Socket, port: u16) -> NetworkError {
    #[cfg(unix)]
    use libc::connect;
    #[cfg(windows)]
    use windows_sys::Win32::Networking::WinSock::connect;
    let mut address = NetworkAddress::new(b"127.0.0.1", port, AF_INET);
    let length = system::socklen(address.get_address_length());
    // SAFETY: The record holds an address of this length.
    let result = unsafe { connect(sock.raw(), (&raw const address.address).cast(), length) };
    let error = NetworkError::get_last();
    assert_eq!(result, -1, "a connect that does not block is not done");
    error
}

fn kinds(error: &NetworkError) -> [bool; 4] {
    [
        error.has_error(),
        error.would_block(),
        error.is_connection_reset(),
        error.is_connect_in_progress(),
    ]
}

/// Each question about an error, asked of the error a real socket gives.
#[test]
fn real_sockets_give_errors_of_each_kind() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let port = listener.local_addr().expect("its address").port();

    // Nothing to read.
    let mut client = TcpStream::connect(("127.0.0.1", port)).expect("a client");
    client.set_nonblocking(true).expect("a mode");
    let error = client.read(&mut [0]).expect_err("nothing was sent");
    let error = NetworkError::new(error.raw_os_error().expect("a system error"));
    assert_eq!(kinds(&error), [true, true, false, cfg!(windows)]);

    // A peer that closes with data unread resets the connection.
    let (peer, _) = listener.accept().expect("the client");
    client.write_all(b"unread").expect("room to send");
    peer.set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a mode");
    peer.peek(&mut [0]).expect("the data");
    drop(peer);
    client.set_nonblocking(false).expect("a mode");
    let error = client.read(&mut [0]).expect_err("the reset");
    let error = NetworkError::new(error.raw_os_error().expect("a system error"));
    assert_eq!(kinds(&error), [true, false, true, false]);

    // A connect is in progress, and refused once nobody listens.
    drop(listener);
    let sock = Socket::open(AF_INET, SOCK_STREAM, 0);
    assert!(set_non_blocking(sock));
    let error = connect(sock, port);
    assert_eq!(kinds(&error), [true, cfg!(windows), false, true]);
    let deadline = Instant::now() + Duration::from_secs(10);
    let error = loop {
        let error = get_socket_error(sock);
        if error.has_error() {
            break error;
        }
        assert!(Instant::now() < deadline, "the connect is not refused");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(kinds(&error), [true, false, false, false]);
    assert_eq!(
        std::io::Error::from_raw_os_error(error.error).kind(),
        std::io::ErrorKind::ConnectionRefused
    );
    sock.close();
}

/// A closed socket has no error to give.
#[test]
fn an_error_that_cannot_be_read_has_its_own_text() {
    crate::network_core::openttd_rust_network_core_initialize();
    let mut error = get_socket_error(Socket::INVALID_SOCKET);
    assert_eq!(error.error, -1);
    assert_eq!(error.as_string(), b"Could not get error for socket");
}

/// `strerror(code)`.
#[cfg(unix)]
#[expect(unsafe_code, reason = "reads the system's static text")]
fn strerror(code: c_int) -> Vec<u8> {
    // SAFETY: The text is copied before another call of this process's one thread.
    unsafe { std::ffi::CStr::from_ptr(libc::strerror(code)) }
        .to_bytes()
        .to_vec()
}

/// The texts are the system's own: on Linux `strerror`'s, and on Windows those of `std` with the
/// line end it cuts off.
#[test]
fn texts_are_the_systems() {
    #[cfg(unix)]
    let codes = [0, libc::ECONNREFUSED, libc::EAGAIN, libc::EADDRINUSE, 9999];
    #[cfg(windows)]
    let codes = [10061, 10035, 10048];
    for code in codes {
        #[cfg(unix)]
        let expected = strerror(code);
        #[cfg(windows)]
        let expected = {
            let error = std::io::Error::from_raw_os_error(code);
            [
                crate::fileio_func::error_message(&error).as_bytes(),
                b"\r\n",
            ]
            .concat()
        };
        assert_eq!(NetworkError::new(code).as_string(), expected, "{code}");
    }
    #[cfg(windows)]
    assert_eq!(
        NetworkError::new(0x1234_5678).as_string(),
        b"Unknown error 305419896"
    );
}

/// The last error is read as the failing call left it.
#[test]
fn the_last_error_is_the_systems() {
    set_last_error(super::CONNECTION_RESET);
    assert_eq!(last_error(), super::CONNECTION_RESET);
    assert!(NetworkError::get_last().is_connection_reset());
}
