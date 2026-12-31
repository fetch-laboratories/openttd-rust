/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/tcp.cpp`: basic functions to receive and send TCP packets.
//!
//! [`NetworkTCPSocketHandler`] owns the system's socket, the packets that wait to be sent, the
//! packet that is partly received and, in its handler, the streams. The original's
//! `CloseConnection` is virtual, and an override can reach a script or a save. So where the
//! original calls it, a function here returns [`CloseConnection`] and the caller closes by its own.
//!
//! Safety contract: a pointer to a [`NetworkTCPSocketHandler`] names a live record that does not
//! move, because its packets name its handler. The game-state mutex serializes its use. A borrow of
//! the queue or of the partly received packet ends before a debug line, a system call or a return.
//! Each `SAFETY` line below cites this contract.

use crate::debug::{Bytes, debug};
use crate::network_config::TCP_MTU;
use crate::network_core::{self, NetworkSocketHandler};
use crate::os_abstraction::{FdSet, NetworkError, Socket, select};
use crate::packet::{self, State};
use crate::raw_field::record_accessors;
use crate::services_assert::native_assert;
use std::collections::VecDeque;
use std::convert::Infallible;

crate::abi::shared_records! {
    fn abi_record;
    /// `NetworkTCPSocketHandler`: base socket handler for all TCP sockets.
    ///
    /// The fields are dropped in the original's order of destruction, after the socket is closed:
    /// the partly received packet, the queue, and the streams of the handler.
    "OpenTTDNetworkTCPSocketHandler" ["network_tcp"] => pub struct NetworkTCPSocketHandler {
        /// The socket currently connected to.
        pub sock: Socket => "SOCKET",
        /// Can we write to this socket?
        pub writable: bool,
        /// Partially received packet, which only Rust reads.
        pub packet_recv: Option<State> => "std::array<uintptr_t, 7>",
        /// Packets that are awaiting delivery, which only Rust reads.
        pub packet_queue: VecDeque<State> => "std::array<uintptr_t, 4>",
        /// The base `NetworkSocketHandler`.
        pub handler: NetworkSocketHandler,
    }
}

impl NetworkTCPSocketHandler {
    /// Construct a socket handler for a TCP connection. `s` is the just opened TCP connection.
    pub(crate) const fn new(s: Socket) -> Self {
        Self {
            sock: s,
            writable: false,
            packet_recv: None,
            packet_queue: VecDeque::new(),
            handler: NetworkSocketHandler::new(),
        }
    }
}

impl Drop for NetworkTCPSocketHandler {
    fn drop(&mut self) {
        close_socket(self);
    }
}

record_accessors! {
    socket: NetworkTCPSocketHandler => socket;
    /// `sock`: the socket currently connected to.
    both sock, set_sock: Socket;
    /// `writable`: can we write to this socket?
    both writable, set_writable: bool;
}

/// The base `NetworkSocketHandler` of the socket.
#[expect(unsafe_code, reason = "the address of a field of the live record")]
pub(crate) fn handler(socket: *mut NetworkTCPSocketHandler) -> *mut NetworkSocketHandler {
    // SAFETY: The module's contract; no reference is formed.
    unsafe { &raw mut (*socket).handler }
}

/// `SendPacketsState`: the states of sending the packets.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendPacketsState(u8);
crate::enum_type::impl_underlying!(SendPacketsState, u8; to_underlying);
impl SendPacketsState {
    /// The connection got closed.
    pub const SPS_CLOSED: Self = Self(0);
    /// The buffer is still full, so no (parts of) packets could be sent.
    pub const SPS_NONE_SENT: Self = Self(1);
    /// The packets are partly sent; there are more packets to be sent in the queue.
    pub const SPS_PARTLY_SENT: Self = Self(2);
    /// All packets in the queue are sent.
    pub const SPS_ALL_SENT: Self = Self(3);
}

/// The original calls the virtual `CloseConnection` here, which the caller now has to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CloseConnection;

/// `IsConnected`: whether this socket is currently bound to a socket.
pub(crate) fn is_connected(socket: *const NetworkTCPSocketHandler) -> bool {
    sock(socket) != Socket::INVALID_SOCKET
}

/// `CloseSocket`: close the actual socket of the connection.
/// Please make sure `CloseConnection` is called before `CloseSocket`, as otherwise not all
/// resources might be released.
pub(crate) fn close_socket(socket: *mut NetworkTCPSocketHandler) {
    if is_connected(socket) {
        sock(socket).close();
    }
    set_sock(socket, Socket::INVALID_SOCKET);
}

/// `NetworkTCPSocketHandler::CloseConnection`: this will put this socket handler in a close state.
/// It will not actually close the OS socket; use [`close_socket`] for this.
#[expect(unsafe_code, reason = "drops the packets of the live record")]
pub(crate) fn close_connection(socket: *mut NetworkTCPSocketHandler) {
    network_core::mark_closed(handler(socket));
    set_writable(socket, false);

    // SAFETY: The module's contract; dropping a packet frees its bytes and reaches nothing else.
    unsafe {
        (*socket).packet_queue.clear();
        (*socket).packet_recv = None;
    }
}

/// `SendPacket`: this function puts the packet in the send-queue and it is send as soon as
/// possible. This is the next tick, or maybe one tick later if the OS-network-buffer is full).
#[expect(unsafe_code, reason = "appends to the queue of the live record")]
pub(crate) fn send_packet(socket: *mut NetworkTCPSocketHandler, mut packet: State) {
    // SAFETY: The module's contract; the packet's own socket is live, or null.
    unsafe { packet::prepare_to_send(&raw mut packet) };
    #[cfg(test)]
    testing::note(socket, &testing::Event::Queued(&packet));
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { (*socket).packet_queue.push_back(packet) };
}

/// The first packet of the send queue, or null.
#[expect(unsafe_code, reason = "borrows the queue of the live record")]
fn front(socket: *mut NetworkTCPSocketHandler) -> *mut State {
    // SAFETY: The module's contract; the borrow ends here, and the packet stays where it is while
    // nothing changes the queue.
    unsafe { (*socket).packet_queue.front_mut() }.map_or(std::ptr::null_mut(), |p| &raw mut *p)
}

/// `SendPackets`: sends all the buffered packets out for this client. It stops when:
///   1) all packets are send (queue is empty)
///   2) the OS reports back that it can not send any more
///      data right now (full network-buffer, it happens ;))
///   3) sending took too long
///
/// `closing_down` is whether we are closing down the connection, and then the caller never has to
/// close it.
pub(crate) fn send_packets(
    socket: *mut NetworkTCPSocketHandler,
    closing_down: bool,
) -> Result<SendPacketsState, CloseConnection> {
    #[cfg(test)]
    if closing_down {
        testing::note(socket, &testing::Event::ClosingDown);
    }
    let sock = sock(socket);
    send_packets_by(socket, closing_down, |bytes| sock.send(bytes))
}

/// [`send_packets`] with the system's `send`.
#[expect(unsafe_code, reason = "reads the packets of the live record")]
fn send_packets_by(
    socket: *mut NetworkTCPSocketHandler,
    closing_down: bool,
    mut send: impl FnMut(&[u8]) -> isize,
) -> Result<SendPacketsState, CloseConnection> {
    /* We can not write to this socket!! */
    if !writable(socket) {
        return Ok(SendPacketsState::SPS_NONE_SENT);
    }
    if !is_connected(socket) {
        return Ok(SendPacketsState::SPS_CLOSED);
    }

    loop {
        let p = front(socket);
        if p.is_null() {
            return Ok(SendPacketsState::SPS_ALL_SENT);
        }
        // SAFETY: The module's contract; the call reads the packet's bytes, `amount` of which are
        // left, and nothing changes the queue meanwhile.
        let Ok(res) = unsafe {
            packet::transfer_out_with_limit(
                p,
                |data, amount| Ok::<_, Infallible>(send(std::slice::from_raw_parts(data, amount))),
                usize::MAX,
            )
        };
        if res == -1 {
            let mut err = NetworkError::get_last();
            if !err.would_block() {
                /* Something went wrong.. close client! */
                if !closing_down {
                    debug!(net, 0, "Send failed: {}", Bytes(err.as_string()));
                    return Err(CloseConnection);
                }
                return Ok(SendPacketsState::SPS_CLOSED);
            }
            return Ok(SendPacketsState::SPS_PARTLY_SENT);
        }
        if res == 0 {
            /* Client/server has left us :( */
            if !closing_down {
                return Err(CloseConnection);
            }
            return Ok(SendPacketsState::SPS_CLOSED);
        }

        /* Is this packet sent? */
        // SAFETY: The module's contract; the packet is still the first of the queue.
        if unsafe { (*p).remaining() } == 0 {
            /* Go to the next packet */
            // SAFETY: The module's contract; nothing names the packet any more.
            drop(unsafe { (*socket).packet_queue.pop_front() });
        } else {
            return Ok(SendPacketsState::SPS_PARTLY_SENT);
        }
    }
}

/// `ReceivePacket`: receives a packet for the given client; `None` when it didn't receive one.
pub(crate) fn receive_packet(
    socket: *mut NetworkTCPSocketHandler,
) -> Result<Option<State>, CloseConnection> {
    let sock = sock(socket);
    receive_packet_by(socket, |bytes| sock.recv(bytes))
}

/// [`receive_packet`] with the system's `recv`.
#[expect(unsafe_code, reason = "fills the packet of the live record")]
fn receive_packet_by(
    socket: *mut NetworkTCPSocketHandler,
    mut receive: impl FnMut(&mut [u8]) -> isize,
) -> Result<Option<State>, CloseConnection> {
    if !is_connected(socket) {
        return Ok(None);
    }

    let cs = handler(socket);
    let new = || State::new_receive(TCP_MTU, packet::encoded_length_of_packet_size(), cs);
    // SAFETY: The module's contract; the packet stays where it is until it is taken below.
    let p = unsafe { &raw mut *(*socket).packet_recv.get_or_insert_with(new) };

    // SAFETY: The module's contract; the partly received packet of the record, which only this
    // function reaches meanwhile. The same holds for each use of `p` below.
    unsafe {
        /* Read packet size */
        if !(*p).has_packet_size_data() {
            if !read_bytes(p, &mut receive)? {
                return Ok(None);
            }

            /* Parse the size in the received packet and if not valid, close the connection. */
            if !(&mut *p).parse_size() {
                return Err(CloseConnection);
            }
        }

        /* Read rest of packet */
        if !read_bytes(p, &mut receive)? {
            return Ok(None);
        }

        if !packet::prepare_to_read(p) {
            debug!(
                net,
                0, "Invalid packet received (too small / decryption error)"
            );
            return Err(CloseConnection);
        }
        Ok((*socket).packet_recv.take())
    }
}

/// Read until the packet has the bytes it waits for; false when none are left for now.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "fills the caller's packet")]
unsafe fn read_bytes(
    p: *mut State,
    receive: &mut impl FnMut(&mut [u8]) -> isize,
) -> Result<bool, CloseConnection> {
    // SAFETY: The caller's contract, here and below.
    while unsafe { (*p).remaining() } != 0 {
        // SAFETY: The packet's bytes are initialized, and `amount` of them are left to fill.
        let Ok(res) = unsafe {
            packet::transfer_in(p, |data, amount| {
                Ok::<_, Infallible>(receive(std::slice::from_raw_parts_mut(data, amount)))
            })
        };
        if res == -1 {
            let mut err = NetworkError::get_last();
            if !err.would_block() {
                /* Something went wrong... */
                if !err.is_connection_reset() {
                    debug!(net, 0, "Recv failed: {}", Bytes(err.as_string()));
                }
                return Err(CloseConnection);
            }
            /* Connection would block, so stop for now */
            return Ok(false);
        }
        if res == 0 {
            /* Client/server has left */
            return Err(CloseConnection);
        }
    }
    Ok(true)
}

/// `CanSendReceive`: check whether this socket can send or receive something. True when there is
/// something to receive. Sets `writable` if more data can be sent.
pub(crate) fn can_send_receive(socket: *mut NetworkTCPSocketHandler) -> bool {
    native_assert!(is_connected(socket));

    let sock = sock(socket);
    let mut read_fd = FdSet::new([sock]);
    let mut write_fd = FdSet::new([sock]);

    // Don't block at all.
    if select(&mut read_fd, &mut write_fd).is_err() {
        return false;
    }

    set_writable(socket, write_fd.contains(sock));
    read_fd.contains(sock)
}

/// The constructor of C++'s `NetworkTCPSocketHandler`.
///
/// # Safety
/// `socket` is writable storage of the record, which holds none yet.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_tcp_socket_new(
    socket: *mut NetworkTCPSocketHandler,
    s: Socket,
) {
    // SAFETY: The caller's contract.
    unsafe { socket.write(NetworkTCPSocketHandler::new(s)) };
}

/// The destructor of C++'s `NetworkTCPSocketHandler`.
///
/// # Safety
/// `socket` is a live record, which ends here.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_tcp_socket_free(socket: *mut NetworkTCPSocketHandler) {
    // SAFETY: The caller's contract.
    unsafe { std::ptr::drop_in_place(socket) };
}

/// `CanSendReceive` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_tcp_can_send_receive(socket: *mut NetworkTCPSocketHandler) -> u8 {
    u8::from(can_send_receive(socket))
}

/// `NetworkTCPSocketHandler::CloseConnection` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_tcp_close_connection(socket: *mut NetworkTCPSocketHandler) {
    close_connection(socket);
}

/// `CloseSocket` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_tcp_close_socket(socket: *mut NetworkTCPSocketHandler) {
    close_socket(socket);
}

/// `SendPacket` for C++, which leaves `packet` empty.
///
/// # Safety
/// `packet` is a live packet of the caller.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_tcp_send_packet(
    socket: *mut NetworkTCPSocketHandler,
    packet: *mut State,
) {
    // SAFETY: The caller's contract.
    let packet = unsafe { std::ptr::replace(packet, State::new(0, std::ptr::null_mut())) };
    send_packet(socket, packet);
}

/// `SendPackets` for C++: the `SendPacketsState`, or [`CLOSE_CONNECTION`].
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_tcp_send_packets(
    socket: *mut NetworkTCPSocketHandler,
    closing_down: bool,
) -> u8 {
    send_packets(socket, closing_down).map_or(CLOSE_CONNECTION, SendPacketsState::to_underlying)
}

/// `ReceivePacket` for C++: 1 with the packet in `packet`, 0 for none, or [`CLOSE_CONNECTION`].
///
/// # Safety
/// `packet` is writable, and holds no packet yet.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_tcp_receive_packet(
    socket: *mut NetworkTCPSocketHandler,
    packet: *mut State,
) -> u8 {
    match receive_packet(socket) {
        Ok(None) => 0,
        Ok(Some(received)) => {
            // SAFETY: The caller's contract.
            unsafe { packet.write(received) };
            1
        }
        Err(CloseConnection) => CLOSE_CONNECTION,
    }
}

/// `RUST_TCP_CLOSE_CONNECTION`: the answer that asks C++ for its virtual `CloseConnection`.
const CLOSE_CONNECTION: u8 = u8::MAX;

/// What tests, and the fixtures in C++, see of a TCP socket, and a connected one for them.
#[cfg(any(test, feature = "native-test-support"))]
pub(crate) mod testing {
    #[cfg(test)]
    use super::NetworkTCPSocketHandler;
    use crate::os_abstraction::Socket;
    #[cfg(test)]
    use crate::packet::State;
    use std::io::Write as _;
    use std::net::{TcpListener, TcpStream};
    #[cfg(test)]
    use std::sync::Mutex;

    /// What happens to a socket, in the order the code under test does it.
    #[cfg(test)]
    pub(crate) enum Event<'a> {
        /// The packet, ready to be sent, goes into the queue.
        Queued(&'a State),
        /// A last sending starts, whatever is in the queue.
        ClosingDown,
    }

    #[cfg(test)]
    type Observer = fn(*mut NetworkTCPSocketHandler, &Event<'_>);
    #[cfg(test)]
    static OBSERVER: Mutex<Option<Observer>> = Mutex::new(None);

    /// Call `observer` at each event from now on.
    #[cfg(test)]
    pub(crate) fn observe(observer: Observer) {
        *OBSERVER.lock().expect("no observer panicked") = Some(observer);
    }
    #[cfg(test)]
    pub(super) fn note(socket: *mut NetworkTCPSocketHandler, event: &Event<'_>) {
        // The lock ends first: an observer may send.
        let observer = *OBSERVER.lock().expect("no observer panicked");
        if let Some(observer) = observer {
            observer(socket, event);
        }
    }

    /// Both ends of a connection within this machine, on a free port. The first does not block.
    #[cfg(test)]
    pub(crate) fn connection() -> (Socket, TcpStream) {
        start();
        let (stream, peer) = pair();
        (own(stream), peer)
    }
    /// A socket that has received these bytes and whose peer stays connected.
    pub(crate) fn received(bytes: &[u8]) -> Socket {
        start();
        let (stream, mut peer) = pair();
        peer.write_all(bytes).expect("the peer sends");
        let mut seen = vec![0; bytes.len()];
        while stream.peek(&mut seen).expect("the bytes arrive") < bytes.len() {
            std::thread::yield_now();
        }
        // The peer leaves with the process.
        std::mem::forget(peer);
        own(stream)
    }
    /// Winsock, which each process starts itself.
    fn start() {
        crate::network_core::network_core_initialize()
            .then_some(())
            .expect("the system's network");
    }
    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let peer = TcpStream::connect(listener.local_addr().expect("its address"))
            .expect("a connection within this machine");
        (listener.accept().expect("the peer's connection").0, peer)
    }
    fn own(stream: TcpStream) -> Socket {
        #[cfg(unix)]
        let raw = std::os::fd::IntoRawFd::into_raw_fd(stream);
        #[cfg(windows)]
        let raw = usize::try_from(std::os::windows::io::IntoRawSocket::into_raw_socket(stream))
            .expect("a number of the system");
        let socket = Socket::numbered(raw);
        crate::os_abstraction::set_non_blocking(socket)
            .then_some(())
            .expect("a socket that does not block");
        socket
    }
}

#[cfg(test)]
mod tests;
