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

use crate::address::NetworkAddress;
use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::os_abstraction::system::AF_UNSPEC;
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
fn network_udp_search_game() {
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

/// `GetBindAddresses`: get the addresses to bind to. `port` is the port to bind to.
#[expect(unsafe_code, reason = "reads the process-wide list")]
fn get_bind_addresses(port: u16) -> Vec<NetworkAddress> {
    // SAFETY: The module's contract; the borrow ends with the copies.
    let bind_list = unsafe { &*crate::network_internal::NETWORK_BIND_LIST.get() };
    let mut addresses: Vec<_> = bind_list
        .iter()
        .map(|iter| NetworkAddress::new(iter, port, AF_UNSPEC))
        .collect();

    /* No address, so bind to everything. */
    if addresses.is_empty() {
        addresses.push(NetworkAddress::new(b"", port, AF_UNSPEC));
    }
    addresses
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
fn network_background_udp_loop() {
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

/// `NetworkUDPSearchGame` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_udp_search_game() {
    network_udp_search_game();
}

/// `NetworkBackgroundUDPLoop` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_background_udp_loop() {
    network_background_udp_loop();
}
