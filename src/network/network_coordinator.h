/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_coordinator.h The Game Coordinator's client, which is Rust's (network_coordinator.rs), for the windows (#1519). */

#ifndef NETWORK_COORDINATOR_H
#define NETWORK_COORDINATOR_H

#include "../rust/owned_bytes.h"
#include "../rust/string_services.h"

/** The type of connection the Game Coordinator can detect we have. */
enum ConnectionType : uint8_t {
	CONNECTION_TYPE_UNKNOWN,  ///< The Game Coordinator hasn't informed us yet what type of connection we have.
	CONNECTION_TYPE_ISOLATED, ///< The Game Coordinator failed to find a way to connect to your server. Nobody will be able to join.
	CONNECTION_TYPE_DIRECT,   ///< The Game Coordinator can directly connect to your server.
	CONNECTION_TYPE_STUN,     ///< The Game Coordinator can connect to your server via a STUN request.
	CONNECTION_TYPE_TURN,     ///< The Game Coordinator needs you to connect to a relay.
};

extern "C" {
extern ConnectionType _network_server_connection_type;       ///< What type of connection the Game Coordinator detected we are on; read in place.
extern RustVector<uint8_t> _network_server_invite_code; ///< Our invite code as indicated by the Game Coordinator; read in place.
void openttd_rust_network_coordinator_connect_failure(OpenTTDByteSpan token, uint8_t tracking_number) noexcept;
void openttd_rust_network_coordinator_get_listing() noexcept;
void openttd_rust_network_coordinator_start_turn_connection(OpenTTDByteSpan token) noexcept;
}

/** The connection to the Game Coordinator. */
inline constexpr struct ClientNetworkCoordinatorSocketHandler {
	void ConnectFailure(std::string_view token, uint8_t tracking_number) const { openttd_rust_network_coordinator_connect_failure(RustByteSpan(token), tracking_number); }
	void GetListing() const { openttd_rust_network_coordinator_get_listing(); }
	void StartTurnConnection(std::string_view token) const { openttd_rust_network_coordinator_start_turn_connection(RustByteSpan(token)); }
} _network_coordinator_client;

#endif /* NETWORK_COORDINATOR_H */
