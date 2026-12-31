/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The transfers of a TCP socket with a chosen answer of the system, and the whole of it over a
//! connection within this machine.

use super::*;
use crate::debug::tests::take;
use crate::os_abstraction::tests::set_last_error;
use crate::os_abstraction::{CONNECTION_RESET, WOULD_BLOCK};
use std::io::{ErrorKind, Read as _, Write as _};
use std::time::Duration;

/// An error that neither would block nor is a reset.
const BROKEN: std::ffi::c_int = 1;
/// The bytes of a packet with four bytes behind its type.
const PACKET: [u8; 7] = [7, 0, 9, 1, 2, 3, 4];

/// What a system call returns when it fails, and leaves as the system's last error.
fn fail(error: std::ffi::c_int) -> isize {
    set_last_error(error);
    -1
}
/// The lines of the category `net` at level 0 since the last call.
fn lines() -> Vec<String> {
    take()
        .into_iter()
        .filter(|(category, level, _)| category == "net" && *level == 0)
        .map(|(_, _, line)| String::from_utf8(line).unwrap())
        .collect()
}
/// A record around this socket, which lives as long as the test.
fn record(sock: Socket) -> *mut NetworkTCPSocketHandler {
    crate::test_kit::leak_mut(NetworkTCPSocketHandler::new(sock))
}
/// A socket of the system that is connected to nothing.
fn unconnected() -> Socket {
    assert!(network_core::network_core_initialize());
    let sock = Socket::open(
        crate::os_abstraction::system::AF_INET,
        crate::os_abstraction::system::SOCK_STREAM,
        0,
    );
    assert_ne!(sock, Socket::INVALID_SOCKET);
    sock
}
/// [`PACKET`] before it is queued.
#[expect(unsafe_code, reason = "names the test's own record")]
fn packet(socket: *mut NetworkTCPSocketHandler) -> State {
    // SAFETY: The record that `record` made.
    let mut p = unsafe { packet::new_outgoing(handler(socket), 9, TCP_MTU) };
    p.send_bytes(&[1, 2, 3, 4]);
    p
}
/// How many packets wait to be sent, and whether one is partly received.
#[expect(unsafe_code, reason = "reads the test's own record")]
fn held(socket: *mut NetworkTCPSocketHandler) -> (usize, bool) {
    // SAFETY: The record that `record` made.
    let socket = unsafe { &*socket };
    (socket.packet_queue.len(), socket.packet_recv.is_some())
}
/// How far the first packet of the queue is sent.
#[expect(unsafe_code, reason = "reads the test's own record")]
fn position(socket: *mut NetworkTCPSocketHandler) -> Option<u16> {
    // SAFETY: The record that `record` made.
    let queue = unsafe { &(*socket).packet_queue };
    queue.front().map(|p| p.position)
}
#[expect(unsafe_code, reason = "reads the test's own packet")]
fn bytes(p: &State) -> &[u8] {
    // SAFETY: The packet's initialized bytes.
    unsafe { std::slice::from_raw_parts(p.data, p.size) }
}

/// A failed read closes the connection; only a reset does so without a message.
#[test]
fn a_reset_closes_without_a_message() {
    take();
    for (error, printed) in [(CONNECTION_RESET, 0), (BROKEN, 1)] {
        let socket = record(unconnected());
        let received = receive_packet_by(socket, |_| fail(error));
        assert_eq!(received.err(), Some(CloseConnection));
        let lines = lines();
        assert_eq!(lines.len(), printed);
        assert!(lines.iter().all(|line| line.starts_with("Recv failed: ")));
    }
}

/// Each answer of `send`, with what it leaves in the queue, whether the connection has to be
/// closed, and that nothing closes or complains while the connection is closing down.
#[test]
fn partial_writes_and_close_requests_preserve_cursor_and_closing_policy() {
    /// `send` takes all.
    const ALL: isize = -2;
    const CLOSE: Result<SendPacketsState, CloseConnection> = Err(CloseConnection);
    let closed = Ok(SendPacketsState::SPS_CLOSED);
    let partly = Ok(SendPacketsState::SPS_PARTLY_SENT);
    take();
    let cases = [
        (
            ALL,
            false,
            false,
            true,
            true,
            Ok(SendPacketsState::SPS_ALL_SENT),
            0,
            1,
            0,
            1,
        ),
        (2, false, false, true, true, partly, 2, 1, 0, 0),
        (-1, false, true, true, true, partly, 0, 1, 0, 0),
        (-1, false, false, true, true, CLOSE, 0, 1, 1, 0),
        (-1, true, false, true, true, closed, 0, 1, 0, 0),
        (0, false, false, true, true, CLOSE, 0, 1, 0, 0),
        (0, true, false, true, true, closed, 0, 1, 0, 0),
        (ALL, false, false, false, true, closed, 0, 0, 0, 0),
        (
            ALL,
            false,
            false,
            true,
            false,
            Ok(SendPacketsState::SPS_NONE_SENT),
            0,
            0,
            0,
            0,
        ),
    ];
    for (result, closing, blocked, valid, writable, expected, cursor, calls, logs, pops) in cases {
        let socket = record(if valid {
            unconnected()
        } else {
            Socket::INVALID_SOCKET
        });
        set_writable(socket, writable);
        send_packet(socket, packet(socket));
        let (mut called, mut output) = (0, Vec::<u8>::new());
        let sent = send_packets_by(socket, closing, |bytes| {
            called += 1;
            let result = match result {
                ALL => bytes.len().cast_signed(),
                -1 => fail(if blocked { WOULD_BLOCK } else { BROKEN }),
                result => result,
            };
            output.extend(&bytes[..usize::try_from(result).unwrap_or(0)]);
            result
        });
        assert_eq!(sent, expected);
        let lines = lines();
        assert_eq!(lines.len(), logs);
        assert!(lines.iter().all(|line| line.starts_with("Send failed: ")));
        assert_eq!((called, held(socket).0), (calls, 1 - pops));
        if let Some(position) = position(socket) {
            assert_eq!(position, cursor);
        }
        assert_eq!(output, PACKET[..output.len()]);
    }
}

/// A packet that arrives in pieces goes on where it stopped; a size that no packet has, and the end
/// of the stream inside a packet, close the connection.
#[test]
fn fragmented_headers_resume_and_invalid_sizes_request_close() {
    let socket = record(unconnected());
    let (mut input, mut limit) = (&PACKET[..], 1);
    let mut receive = |limit: &mut usize| {
        receive_packet_by(socket, |buffer| {
            let count = buffer.len().min(*limit);
            if count == 0 {
                return fail(WOULD_BLOCK);
            }
            let (now, later) = input.split_at(count);
            buffer[..count].copy_from_slice(now);
            input = later;
            *limit -= count;
            count.cast_signed()
        })
    };
    assert!(matches!(receive(&mut limit), Ok(None)));
    assert_eq!(limit, 0);
    assert_eq!(held(socket), (0, true));
    let p = receive(&mut (PACKET.len() - 1)).unwrap().unwrap();
    assert_eq!((bytes(&p), p.position), (&PACKET[..], 2));
    assert_eq!(held(socket), (0, false));

    for input in [&[1, 0][..], &[0, 128], &[7, 0]] {
        let mut input = input;
        let received = receive_packet_by(record(unconnected()), |mut buffer| {
            buffer
                .write(input)
                .inspect(|&count| input = &input[count..])
                .unwrap()
                .cast_signed()
        });
        assert_eq!(received.err(), Some(CloseConnection));
    }
    let nothing = receive_packet_by(record(Socket::INVALID_SOCKET), |_| unreachable!());
    assert!(matches!(nothing, Ok(None)));
}

/// An encrypted packet arrives as it was sent; one whose MAC is wrong closes the connection.
#[test]
#[expect(unsafe_code, reason = "encrypts the test's own packets")]
fn a_wrong_mac_closes_with_a_message() {
    take();
    let [send, receive] = crate::auth::test_streams();
    let sender = record(Socket::INVALID_SOCKET);
    network_core::enable_encryption(handler(sender), std::ptr::null_mut(), send);
    let mut wire = [Vec::new(), Vec::new()];
    for wire in &mut wire {
        let mut p = packet(sender);
        // SAFETY: The test's own packet and record.
        unsafe { packet::prepare_to_send(&raw mut p) };
        wire.extend(bytes(&p));
    }
    let last = wire[1].last_mut().unwrap();
    *last ^= 1;
    let socket = record(testing::received(&wire.concat()));
    network_core::enable_encryption(handler(socket), receive, std::ptr::null_mut());

    let p = receive_packet(socket).unwrap().unwrap();
    assert_eq!(bytes(&p)[usize::from(p.position)..], PACKET[2..]);
    assert_eq!(lines(), [""; 0]);
    assert_eq!(receive_packet(socket).err(), Some(CloseConnection));
    assert_eq!(
        lines(),
        ["Invalid packet received (too small / decryption error)"]
    );
}

/// The byte of the packet type does not stay the same under encryption, and an encrypted
/// connection refuses a packet that is not encrypted.
#[test]
#[expect(unsafe_code, reason = "encrypts the test's own packets")]
fn encryption_scrambles_the_type_and_refuses_plain_packets() {
    take();
    let [send, receive] = crate::auth::test_streams();
    let sender = record(Socket::INVALID_SOCKET);
    let plain = |sender| {
        // SAFETY: The record that `record` made.
        let mut p = unsafe { packet::new_outgoing(handler(sender), 9, TCP_MTU) };
        p.send_bytes(&[0; 32]);
        // SAFETY: The test's own packet and record.
        unsafe { packet::prepare_to_send(&raw mut p) };
        p
    };
    let p = plain(sender);
    assert_eq!(bytes(&p)[2], 9);
    let socket = record(testing::received(bytes(&p)));
    network_core::enable_encryption(handler(socket), receive, std::ptr::null_mut());
    assert_eq!(receive_packet(socket).err(), Some(CloseConnection));
    assert_eq!(
        lines(),
        ["Invalid packet received (too small / decryption error)"]
    );

    network_core::enable_encryption(handler(sender), std::ptr::null_mut(), send);
    let types: std::collections::BTreeSet<u8> = (0..10)
        .map(|_| {
            let p = plain(sender);
            bytes(&p)[p.size - 33]
        })
        .collect();
    assert_ne!(types.len(), 1);
}

/// End a record that nothing reads any more.
#[expect(unsafe_code, reason = "ends the test's own record")]
fn drop_record(socket: *mut NetworkTCPSocketHandler) {
    // SAFETY: The record that `record` made, which nothing else drops.
    unsafe { std::ptr::drop_in_place(socket) };
}

/// `CloseConnection` drops both kinds of packets and leaves the socket of the system open, which
/// `CloseSocket` closes, and so does the end of the record.
#[test]
fn a_closed_connection_keeps_its_socket_until_that_is_closed() {
    for end in [close_socket, drop_record] {
        let (sock, mut peer) = testing::connection();
        let socket = record(sock);
        // No byte of a packet waits, and the system takes some.
        assert!(!can_send_receive(socket));
        assert!(writable(socket));
        peer.write_all(&PACKET[..1]).unwrap();
        while !can_send_receive(socket) {
            std::thread::yield_now();
        }
        assert!(matches!(receive_packet(socket), Ok(None)));
        send_packet(socket, packet(socket));
        assert_eq!(held(socket), (1, true));
        assert!(!network_core::has_client_quit(handler(socket)));

        close_connection(socket);
        assert_eq!(held(socket), (0, false));
        assert!(network_core::has_client_quit(handler(socket)));
        assert!(!writable(socket));
        assert!(is_connected(socket));
        let mut read = [0; 8];
        peer.set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let open = peer.read(&mut read).unwrap_err().kind();
        assert!(matches!(open, ErrorKind::WouldBlock | ErrorKind::TimedOut));

        end(socket);
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        assert_eq!(peer.read(&mut read).unwrap(), 0);
    }
}

/// What is queued arrives, in the order of the queue.
#[test]
fn queued_packets_arrive_at_the_peer() {
    let (sock, mut peer) = testing::connection();
    let socket = record(sock);
    for _ in 0..2 {
        send_packet(socket, packet(socket));
    }
    assert_eq!(
        send_packets(socket, false),
        Ok(SendPacketsState::SPS_NONE_SENT)
    );
    assert!(!can_send_receive(socket));
    assert_eq!(
        send_packets(socket, false),
        Ok(SendPacketsState::SPS_ALL_SENT)
    );
    close_socket(socket);
    let mut read = Vec::new();
    peer.read_to_end(&mut read).unwrap();
    assert_eq!(read, [PACKET, PACKET].concat());
}
