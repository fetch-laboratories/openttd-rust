/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What becomes of a received packet, and what a server lets a client send.

use super::*;
use crate::company_type::CompanyID;
use crate::network_command::CommandCallback;
use crate::network_gamelist::{network_game_list_add_item, refreshing, set_refreshing};
use crate::network_type::ClientID;
use crate::settings_type::settings_client;
use crate::test_kit::leak;
use crate::test_tables as tt;
use std::cell::Cell;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// Whether a console command has thrown into the frame.
    static THROWN: Cell<bool> = const { Cell::new(false) };
}

/// The time of the last packet that no clock of the test gives.
const BEFORE: i64 = 77;
const OKAY: NetworkRecvStatus = NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
const MALFORMED: NetworkRecvStatus = NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;

/// The server that a query of the test asks.
const SERVER: &[u8] = b"127.0.0.1:1";

/// The tables of a client's or a query's game.
fn tables() -> (&'static Session, &'static Network) {
    extern "C" fn failed(_: *mut Frame) -> bool {
        THROWN.get()
    }
    extern "C" fn console_exception(
        _: *mut Frame,
    ) -> *mut crate::timer_game_common::ConsoleException {
        std::ptr::null_mut()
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
    let network = leak(Network {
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
        ..tt::NETWORK_FRAME
    });
    let session = leak(Session {
        console_exception,
        failed,
        ..tt::SESSION
    });
    (session, network)
}
/// A new socket in this role and state, whose last packet came at [`BEFORE`].
fn game(role: u8, status: u8) -> *mut GameSocket {
    let game = match role {
        role::SERVER => crate::network_server::testing::client(574),
        role::CLIENT => crate::network_client::testing::client(
            crate::network_client::ServerStatus::STATUS_INACTIVE,
        ),
        _ => {
            let (connection, peer) = crate::network_tcp::testing::connection();
            // The peer stays with the process.
            std::mem::forget(peer);
            crate::network_query::testing::query(connection, SERVER)
        }
    };
    socket::set_status(game, status);
    socket::set_last_packet(game, BEFORE);
    game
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
/// close of a query, which ends its server's refresh. A socket that has quit keeps the time of its last packet.
#[test]
#[expect(unsafe_code, reason = "reads the test's own records")]
fn a_packet_reaches_the_handler_of_its_role() {
    use role::{CLIENT, QUERY};
    let wait = || vec![PacketGameType::PACKET_SERVER_WAIT.to_underlying(), 42];
    let (session, s) = tables();
    let cases = [
        (wait(), 6, CLIENT, false, OKAY, 4, 42, false, 0),
        // The command 327 narrows to `CMD_PAUSE`.
        (pause(327, 0), 8, CLIENT, false, OKAY, 18, 17, false, 1),
        (pause(71, 0), 0, CLIENT, false, MALFORMED, 3, 17, false, 0),
        // An invalid command still consumes the frame and `my_cmd`.
        (pause(255, 0), 8, CLIENT, false, MALFORMED, 11, 17, false, 0),
        (
            pause(71, 255),
            8,
            CLIENT,
            false,
            MALFORMED,
            18,
            17,
            false,
            0,
        ),
        (wait(), 0, CLIENT, false, MALFORMED, 3, 17, false, 0),
        (vec![255, 42], 0, QUERY, false, MALFORMED, 3, 17, true, 0),
        (wait(), 0, QUERY, true, MALFORMED, 2, 17, true, 0),
    ];
    for (n, (content, status, role, quit, result, consumed, waits, closes, queued)) in
        cases.into_iter().enumerate()
    {
        crate::network_client::testing::set_join_waiting(17);
        let item = network_game_list_add_item(SERVER);
        set_refreshing(item, true);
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
        let waiting = crate::network_client::testing::join_waiting();
        assert_eq!((waiting, !refreshing(item)), (waits, closes), "case {n}");
        assert_eq!(socket::last_packet(game) == BEFORE, quit);
        // SAFETY: The live socket's queue.
        let queue = unsafe { &*socket::incoming(game) };
        assert_eq!(queue.len(), queued, "case {n}");
        if let [cp] = queue.as_slice() {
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
    let (session, s) = tables();
    let game = game(role::SERVER, 0);
    write_field!(socket::sync(game), receive_limit, 0);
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

/// An encrypted remote console command that throws: the exception skips the end of the console's
/// redirection, and nothing else happens to the client.
#[test]
#[expect(unsafe_code, reason = "encrypts and sends the test's own packet")]
fn a_console_command_that_throws_leaves_its_redirection() {
    fn exec(
        _: &[&[u8]],
        _: *mut crate::timer_game_common::ConsoleException,
    ) -> Result<bool, crate::console::Threw> {
        THROWN.set(true);
        Err(crate::console::Threw)
    }
    let (session, s) = tables();
    crate::console::cmd_register(
        b"exec",
        crate::console::IConsoleCmdProc::RustCaller(exec),
        None,
    );
    let password = crate::industrytype::NativeVec::from_vec(b"574".to_vec());
    settings_client().network.rcon_password.set(password);

    let [send, receive] = crate::auth::test_streams();
    let sender = crate::network_core::test_socket();
    crate::network_core::enable_encryption(sender, std::ptr::null_mut(), send);
    // SAFETY: The test's own packet, whose socket lives as long as the process.
    let wire = unsafe {
        let rcon = PacketGameType::PACKET_CLIENT_RCON.to_underlying();
        let mut p = packet::new_outgoing(sender, rcon, crate::network_config::COMPAT_MTU);
        p.send_string(b"574");
        p.send_string(b"exec");
        packet::prepare_to_send(&raw mut p);
        std::slice::from_raw_parts(p.data, p.size).to_vec()
    };
    let game = game(
        role::SERVER,
        crate::network_server::ClientStatus::STATUS_ACTIVE.to_underlying(),
    );
    tcp::set_sock(
        socket::tcp(game),
        crate::network_tcp::testing::received(&wire),
    );
    crate::network_core::enable_encryption(socket::base(game), receive, std::ptr::null_mut());
    write_field!(socket::sync(game), receive_limit, 100);

    let result = receive_packets(session, s, game, std::ptr::null_mut());
    assert_eq!(result, Err(()));
    assert_eq!(
        crate::console::redirect_console_to_client(),
        ClientID::from_underlying(574)
    );
    assert_ne!(socket::last_packet(game), BEFORE);
    assert_eq!(read_field!(socket::sync(game), receive_limit), 72);
    assert!(!crate::network_frame::socket_has_quit(game));
    assert!(tcp::is_connected(socket::tcp(game)));
}
