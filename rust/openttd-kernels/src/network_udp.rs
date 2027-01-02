/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/network_udp.cpp`: this file handles the UDP related communication.
//!
//! This is the `GameServer` <-> `GameClient` communication before the game is being joined.
//!
//! Safety contract: the game-state mutex serializes every access to this module's statics. Their
//! handlers live from [`network_udp_initialize`] to the next [`network_udp_close`], and nothing
//! that handles a packet reaches either. Each `SAFETY` line below cites this contract.

use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::network_internal::get_bind_addresses;
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::udp::{self, NetworkUDPSocketHandler, PacketUDPType, Side};

/// `_network_udp_server`: is the UDP server started?
static NETWORK_UDP_SERVER: GameState<bool> = GameState::new(false);
/// `_network_udp_broadcast`: timeout for the UDP broadcasts.
static NETWORK_UDP_BROADCAST: GameState<u16> = GameState::new(0);

/// `UDPSocket`: the socket, null when not initialized yet, which the static owns.
type UDPSocket = GameState<*mut NetworkUDPSocketHandler>;
/// `_udp_client`: udp client socket
static UDP_CLIENT: UDPSocket = GameState::new(std::ptr::null_mut());
/// `_udp_server`: udp server socket
static UDP_SERVER: UDPSocket = GameState::new(std::ptr::null_mut());

/// The handler of the socket, or null.
#[expect(unsafe_code, reason = "a load of a process-wide static")]
fn handler(socket: &UDPSocket) -> *mut NetworkUDPSocketHandler {
    // SAFETY: The module's contract; one load.
    unsafe { *socket.get() }
}

/// `UDPSocket::CloseSocket`, and `socket = std::make_unique<...>(...)` where `new` is one.
#[expect(unsafe_code, reason = "frees the handler the static owns")]
fn replace(socket: &UDPSocket, new: Option<NetworkUDPSocketHandler>) {
    let new = new.map_or(std::ptr::null_mut(), |new| Box::into_raw(Box::new(new)));
    // SAFETY: The module's contract; one exchange.
    let old = unsafe { std::ptr::replace(socket.get(), new) };
    if !old.is_null() {
        // SAFETY: The static owned the handler, which this function boxed.
        drop(unsafe { Box::from_raw(old) });
    }
}

/// `_network_udp_server = server; _network_udp_broadcast = broadcast`.
#[expect(unsafe_code, reason = "stores of process-wide statics")]
fn set_state(server: bool, broadcast: u16) {
    // SAFETY: The module's contract; two stores.
    unsafe {
        *NETWORK_UDP_SERVER.get() = server;
        *NETWORK_UDP_BROADCAST.get() = broadcast;
    }
}

/// `NetworkUDPBroadCast`: broadcast to all ips.
#[expect(unsafe_code, reason = "sends from the live client handler")]
fn network_udp_broad_cast(socket: *mut NetworkUDPSocketHandler) {
    crate::host::for_each_broadcast_address(|addr| {
        debug!(net, 5, "Broadcasting to {}", Bytes(addr.get_hostname()));

        // SAFETY: The module's contract; the packet ends with this call.
        unsafe {
            let mut p = udp::new_packet(socket, PacketUDPType::PACKET_UDP_CLIENT_FIND_SERVER);
            udp::send_packet(socket, &mut p, addr, true, true);
        }
    });
}

/// `NetworkUDPSearchGame`: find all servers.
#[expect(unsafe_code, reason = "a load of a process-wide static")]
pub fn network_udp_search_game() {
    /* We are still searching.. */
    // SAFETY: The module's contract; one load.
    if unsafe { *NETWORK_UDP_BROADCAST.get() } > 0 {
        return;
    }

    debug!(net, 3, "Searching server");

    network_udp_broad_cast(handler(&UDP_CLIENT));
    // SAFETY: The module's contract; one store.
    unsafe { *NETWORK_UDP_BROADCAST.get() = 300 }; // Stay searching for 300 ticks
}

/// `NetworkUDPInitialize`: initialize the whole UDP bit.
pub(crate) fn network_udp_initialize() {
    /* If not closed, then do it. */
    if !handler(&UDP_SERVER).is_null() {
        network_udp_close();
    }

    debug!(net, 3, "Initializing UDP listeners");
    native_assert!(handler(&UDP_CLIENT).is_null() && handler(&UDP_SERVER).is_null());

    replace(
        &UDP_CLIENT,
        Some(NetworkUDPSocketHandler::new(Side::Client, None)),
    );

    let server = get_bind_addresses(settings_client().network.server_port.get());
    replace(
        &UDP_SERVER,
        Some(NetworkUDPSocketHandler::new(Side::Server, Some(server))),
    );

    set_state(false, 0);
}

/// `NetworkUDPServerListen`: start the listening of the UDP server component.
#[expect(unsafe_code, reason = "opens the live server handler's sockets")]
pub(crate) fn network_udp_server_listen() {
    // SAFETY: The module's contract: initialized, and nothing else borrows the handler.
    let listening = unsafe { (*handler(&UDP_SERVER)).listen() };
    // SAFETY: The module's contract; one store.
    unsafe { *NETWORK_UDP_SERVER.get() = listening };
}

/// `NetworkUDPClose`: close all UDP related stuff.
pub(crate) fn network_udp_close() {
    replace(&UDP_CLIENT, None);
    replace(&UDP_SERVER, None);

    set_state(false, 0);
    debug!(net, 5, "Closed UDP listeners");
}

/// Whether the UDP server is started.
#[expect(unsafe_code, reason = "a load of a process-wide static")]
pub(crate) fn is_udp_server_started() -> bool {
    // SAFETY: The module's contract; one load.
    unsafe { *NETWORK_UDP_SERVER.get() }
}

/// `NetworkBackgroundUDPLoop`: receive the UDP packets.
#[expect(unsafe_code, reason = "receives on a live handler")]
pub(crate) fn network_background_udp_loop() {
    if is_udp_server_started() {
        // SAFETY: The module's contract.
        unsafe { udp::receive_packets(handler(&UDP_SERVER)) };
    } else {
        // SAFETY: As above.
        unsafe { udp::receive_packets(handler(&UDP_CLIENT)) };
        // SAFETY: The module's contract; one load and one store.
        unsafe {
            let broadcast = NETWORK_UDP_BROADCAST.get();
            *broadcast = (*broadcast).saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::address::NetworkAddress;
    use crate::debug::tests::take;
    use crate::network_gamelist;
    use crate::os_abstraction::system::AF_INET;
    use crate::services_assert::isolate_test;
    use std::net::UdpSocket;
    use std::time::Duration;

    #[expect(unsafe_code, reason = "reads the test's own game-list items")]
    fn has_refreshing_item(addr: &[u8]) -> bool {
        network_gamelist::items().any(|item| {
            // SAFETY: Live item of the isolated test's game list; borrow ends with comparison.
            unsafe { (*item).connection_string.as_slice() == addr && (*item).refreshing }
        })
    }

    fn assert_udp_300_turn_throttle(peer: &UdpSocket) {
        let mut buf = [0u8; 64];
        // Drain the remaining initial 300-turn throttle so broadcast counter reaches 0.
        for _ in 0..300 {
            network_background_udp_loop();
        }

        // Turn 0: expired -> sends a broadcast.
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        network_udp_search_game();
        let (n, _) = peer.recv_from(&mut buf).expect("broadcast at turn 0");
        assert_eq!(&buf[..n], &[3, 0, 0]);

        // After 299 turns: counter is 1 -> still throttled, sends nothing.
        for _ in 0..299 {
            network_background_udp_loop();
        }
        network_udp_search_game();
        peer.set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        peer.recv_from(&mut buf)
            .expect_err("turn 299 must not broadcast");

        // After 1 more turn (300 total): counter is 0 -> sends again.
        network_background_udp_loop();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        network_udp_search_game();
        let (n, _) = peer.recv_from(&mut buf).expect("broadcast at turn 300");
        assert_eq!(&buf[..n], &[3, 0, 0]);
    }

    /// Seed the broadcast list with a loopback peer, verify malformed datagrams are logged and
    /// ignored, a valid `PACKET_UDP_SERVER_RESPONSE` queues a game-list query, and broadcasts are
    /// throttled for exactly 300 UDP background turns (replaces retired UDP fixture probes).
    #[test]
    fn udp_discovery_handles_peer_datagrams_and_300_turn_throttle() {
        isolate_test!(isolate_test_record);
        assert!(crate::network_core::network_core_initialize());
        crate::network::set_network_available(true);
        crate::window_func::testing::bind();

        let peer = UdpSocket::bind("127.0.0.1:0").expect("loopback UDP peer");
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let peer_port = peer.local_addr().unwrap().port();

        crate::host::set_broadcast_list_for_test(vec![NetworkAddress::new(
            b"127.0.0.1",
            peer_port,
            AF_INET,
        )]);
        network_udp_initialize();
        take();

        // Two searches back-to-back send only one broadcast packet (`03 00 00`).
        network_udp_search_game();
        network_udp_search_game();

        let mut buf = [0u8; 64];
        let (n, client_addr) = peer.recv_from(&mut buf).expect("first discovery datagram");
        assert_eq!(&buf[..n], &[3, 0, 0]);

        // No second datagram arrives while the 300-turn throttle is active.
        peer.set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        peer.recv_from(&mut buf)
            .expect_err("second search must be throttled");

        // Reply with malformed datagrams and then a valid server response (`03 00 01`).
        for datagram in [
            &[9u8, 0, 1][..], // mismatching size
            &[2, 0],          // too short (<= 2)
            &[3, 0, 7],       // illegal packet type
            &[3, 0, 0],       // CLIENT_FIND_SERVER on client port
            &[3, 0, 1],       // SERVER_RESPONSE
        ] {
            peer.send_to(datagram, client_addr).unwrap();
        }

        // Wait briefly for loopback datagrams to arrive in the kernel socket buffer, then pump.
        let peer_text = format!("127.0.0.1:{peer_port}");
        let mut logs = Vec::new();
        for _ in 0..50 {
            network_background_udp_loop();
            logs.extend(take());
            if logs
                .iter()
                .any(|(_, _, msg)| msg.starts_with(b"Server response from "))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        let has_log = |needle: &str| {
            logs.iter()
                .any(|(cat, _, msg)| cat == "net" && String::from_utf8_lossy(msg).contains(needle))
        };
        for needle in [
            format!("Received a packet with mismatching size from {peer_text} (IPv4)"),
            format!("[udp] Received illegal packet from {peer_text} (IPv4)"),
            format!("[udp] Received packet type 0 on wrong port from {peer_text} (IPv4)"),
            format!("Server response from {peer_text} (IPv4)"),
        ] {
            assert!(has_log(&needle), "missing {needle:?} in logs: {logs:?}");
        }

        // The server response created a refreshing game-list item for the peer.
        assert!(
            has_refreshing_item(peer_text.as_bytes()),
            "expected peer {peer_text} in game list"
        );

        assert_udp_300_turn_throttle(&peer);

        crate::tcp_connect::kill_all();
        network_udp_close();
    }
}
