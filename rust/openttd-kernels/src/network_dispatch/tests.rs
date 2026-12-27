/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What becomes of a received packet, and what a server lets a client send. The C++ test "Network
//! game receive" has the packet whose handler throws.

use super::*;
use crate::company_type::CompanyID;
use crate::network_command::{CommandCallback, CommandQueue};
use crate::network_frame::SocketSync;
use crate::raw_field::read_field;
use crate::test_kit::{leak, leak_mut};
use crate::test_tables as tt;
use std::cell::Cell;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static CLOSES: Cell<u32> = const { Cell::new(0) };
}

/// The time of the last packet that no clock of the test gives.
const BEFORE: i64 = 77;
const OKAY: NetworkRecvStatus = NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
const MALFORMED: NetworkRecvStatus = NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;

/// The tables of a client's or a query's game, and the number of clients it waits for.
fn tables() -> (&'static Session, &'static Network, *const u8) {
    extern "C" fn client_id(_: *mut GameSocket) -> u32 {
        574
    }
    extern "C" fn query_close(_: *mut std::ffi::c_void, status: u8) -> u8 {
        CLOSES.set(CLOSES.get() + 1);
        status
    }
    extern "C" fn failed(_: *mut Frame) -> bool {
        false
    }
    /// The table of commands, in which 255 is none.
    extern "C" fn command() -> &'static crate::services::CommandServices {
        extern "C" fn command_flags(_: u8) -> u16 {
            0
        }
        extern "C" fn command_valid(command: u8) -> bool {
            command != 255
        }
        leak(crate::services::CommandServices {
            command_flags,
            command_valid,
            ..tt::COMMANDS
        })
    }
    crate::command_post::bind(leak(crate::command_post::Services {
        command,
        ..tt::COMMAND_POST
    }));
    // The console prints the warnings of a dropped connection.
    crate::news_func::testing::take();
    let waiting: *mut u8 = leak_mut(17);
    let network = leak(Network {
        client: leak(crate::network_client::Services {
            join_status: leak_mut(0),
            join_waiting: waiting,
            ..crate::network_client::Services::TEST_TABLE
        }),
        command: leak(crate::network_command::Services {
            company: leak(crate::company::Services {
                finance: leak(crate::company::FinanceServices {
                    networking: tt::const_false0,
                    ..tt::FINANCE
                }),
                network_server: tt::const_false0,
                ..tt::COMPANY
            }),
            ..tt::NETWORK_COMMAND
        }),
        dispatch: leak(Services {
            client_id,
            ..tt::NETWORK_DISPATCH
        }),
        query_close,
        ..tt::NETWORK_FRAME
    });
    let session = leak(Session {
        failed,
        ..tt::SESSION
    });
    (session, network, waiting)
}
/// A socket in this role and state.
fn game(role: u8, status: u8) -> *mut GameSocket {
    leak_mut(GameSocket {
        incoming: leak_mut(CommandQueue::EMPTY),
        last_packet_ns: BEFORE,
        role,
        status,
        sync: leak_mut(SocketSync {
            receive_limit: 0,
            last_frame: 0,
            last_frame_server: 0,
            last_token_frame: 0,
            lag_test: 0,
            last_token: 0,
            token: 0,
        }),
        ..socket::test_socket()
    })
}
/// The packet of `CMD_PAUSE` with this number of the command and this callback.
fn pause(command: u16, callback: u8) -> Vec<u8> {
    let mut packet = vec![PacketGameType::PACKET_SERVER_COMMAND.to_underlying(), 255];
    packet.extend(command.to_le_bytes());
    packet.extend(0x1234_u16.to_le_bytes());
    // `CMD_PAUSE(PauseMode::Normal, true)`
    packet.extend([2, 0, 0, 1, callback]);
    packet.extend(u32::MAX.to_le_bytes());
    packet.push(1);
    packet
}

/// Each packet's result, how far its handler reads, the wait and the queue that it changes, and the
/// closes. A socket that has quit keeps the time of its last packet.
#[test]
#[expect(unsafe_code, reason = "reads the test's own records")]
fn a_packet_reaches_the_handler_of_its_role() {
    use role::{CLIENT, QUERY};
    let wait = || vec![PacketGameType::PACKET_SERVER_WAIT.to_underlying(), 42];
    let (session, s, waiting) = tables();
    let cases = [
        (wait(), 6, CLIENT, false, OKAY, 4, 42, 0, 0),
        // The command 327 narrows to `CMD_PAUSE`.
        (pause(327, 0), 8, CLIENT, false, OKAY, 18, 17, 0, 1),
        (pause(71, 0), 0, CLIENT, false, MALFORMED, 3, 17, 0, 0),
        // An invalid command still consumes the frame and `my_cmd`.
        (pause(255, 0), 8, CLIENT, false, MALFORMED, 11, 17, 0, 0),
        (pause(71, 255), 8, CLIENT, false, MALFORMED, 18, 17, 0, 0),
        (wait(), 0, CLIENT, false, MALFORMED, 3, 17, 0, 0),
        (vec![255, 42], 0, QUERY, false, MALFORMED, 3, 17, 1, 0),
        (wait(), 0, QUERY, true, MALFORMED, 2, 17, 1, 0),
    ];
    for (n, (content, status, role, quit, result, consumed, waits, closes, queued)) in
        cases.into_iter().enumerate()
    {
        // SAFETY: The counter that `tables` leaked.
        unsafe { waiting.cast_mut().write(17) };
        CLOSES.set(0);
        let game = game(role, status);
        if quit {
            crate::network_core::mark_closed(socket::base(game));
        }
        let mut p = State::new(crate::network_config::TCP_MTU, socket::base(game));
        p.send_uint16(0);
        p.send_bytes(&content);
        // SAFETY: The test's own packet.
        unsafe {
            packet::prepare_to_send(&raw mut p);
            assert!(packet::prepare_to_read(&raw mut p));
        }
        let got = handle_packet(session, s, game, &raw mut p, std::ptr::null_mut());
        assert_eq!((got, p.position), (result, consumed), "case {n}");
        // SAFETY: As above.
        assert_eq!((unsafe { *waiting }, CLOSES.get()), (waits, closes));
        assert_eq!(socket::last_packet(game) == BEFORE, quit);
        let queue = socket::incoming(game);
        assert_eq!(read_field!(queue, size), queued, "case {n}");
        if queued != 0 {
            // SAFETY: The queue's one command.
            let cp = unsafe { &*(*queue).data };
            assert_eq!(cp.cmd.to_underlying(), 71);
            assert_eq!(cp.company, CompanyID::from_base(255));
            assert_eq!(cp.err_msg.base(), 0x1234);
            assert_eq!((cp.frame, cp.my_cmd), (u32::MAX, true));
            assert_eq!(cp.callback, CommandCallback::NONE);
            // SAFETY: The initialized bytes of the command's arguments.
            let data = unsafe { std::slice::from_raw_parts(cp.data.data, cp.data.size) };
            assert_eq!(data, [0, 1]);
        }
    }
}

/// A server reads nothing from a client without credit. With any, it reads a whole packet, whose size
/// may take the credit below zero.
#[test]
fn a_server_reads_a_packet_for_any_credit() {
    let (session, s, _) = tables();
    let game = game(role::SERVER, 0);
    let wait = [4, 0, PacketGameType::PACKET_SERVER_WAIT.to_underlying(), 42];
    let received = crate::network_tcp::testing::received(&wait);
    tcp::set_sock(socket::tcp(game), received);
    let receive = || receive_packets(session, s, game, std::ptr::null_mut());
    let credit = || read_field!(socket::sync(game), receive_limit);

    assert_eq!(receive(), Ok(OKAY));
    assert_eq!((credit(), socket::last_packet(game)), (0, BEFORE));

    write_field!(socket::sync(game), receive_limit, 1);
    // It was not read before, and is nothing that a server receives.
    assert_eq!(receive(), Ok(MALFORMED));
    assert_eq!(credit(), 1_usize.wrapping_sub(wait.len()));
    assert_ne!(socket::last_packet(game), BEFORE);
}
