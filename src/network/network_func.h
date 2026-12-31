/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_func.h Network functions used by other parts of OpenTTD. */

#ifndef NETWORK_FUNC_H
#define NETWORK_FUNC_H

/**
 * Uncomment the following define to enable command replaying.
 * See docs/desync.md for details.
 */
// #define DEBUG_DUMP_COMMANDS
// #define DEBUG_FAILED_DUMP_COMMANDS

#include "network_type.h"
#include "../core/convertible_through_base.hpp"
#include "../console_type.h"
#include "../gfx_type.h"
#include "../openttd.h"
#include "../company_type.h"
#include "../string_func.h"
#include "../string_type.h"
#include "../rust/network_base_ffi.h"
#include "../rust/network_game_ffi.h"
#include "../rust/owned_bytes.h"
#include "../rust/string_services.h"

extern "C" ClientID _network_own_client_id; ///< Our client identifier; Rust's (network_client.rs), used in place.

/* Rust owns the lists (network_internal.rs); they are read in place. */
extern "C" {
extern RustVector<RustVector<uint8_t>> _network_bind_list; ///< The addresses to bind on.
extern RustVector<RustVector<uint8_t>> _network_host_list; ///< The servers we know.
extern RustVector<RustVector<uint8_t>> _network_ban_list; ///< The banned clients.
}

inline bool NetworkValidateOurClientName() { return openttd_rust_network_validate_our_client_name() != 0; }
/** Trims the server name in place, also when it refuses it; Rust checks what is left. */
inline bool NetworkValidateServerName(std::string &server_name)
{
	StrTrimInPlace(server_name);
	return openttd_rust_network_validate_server_name(RustByteSpan(server_name)) != 0;
}
inline void NetworkUpdateServerGameType() { openttd_rust_network_update_server_game_type(); }
inline bool NetworkCompanyHasClients(CompanyID company) { return openttd_rust_network_company_has_clients(company.base()) != 0; }
void NetworkDisconnect(bool close_admins = true);
void NetworkBackgroundLoop();
using NetworkCompanyStatsArray = TypedIndexContainer<std::array<NetworkCompanyStats, MAX_COMPANIES>, CompanyID>;
inline NetworkCompanyStatsArray NetworkGetCompanyStats()
{
	NetworkCompanyStatsArray stats{};
	openttd_rust_network_company_stats(stats.data());
	return stats;
}

/** Joins the server at \a connection_string, as \a default_company if that names none; without the password that it needs, the player is asked. */
inline bool NetworkClientConnectGame(std::string_view connection_string, CompanyID default_company, std::string_view join_server_password = {}) { return openttd_rust_network_connect_game(RustByteSpan(connection_string), default_company.base(), RustByteSpan(join_server_password)) != 0; }
/** The client's connection (network_client.rs). */
struct MyClient {
	/** Whether the client is actually connected (and in the game). */
	static bool IsConnected() { return openttd_rust_network_client_is_connected() != 0; }
};
inline void NetworkClientRequestMove(CompanyID company) { openttd_rust_network_client_request_move(company.base()); }
inline void NetworkClientSendChat(NetworkAction action, DestType type, int dest, std::string_view msg, int64_t data = 0) { openttd_rust_network_client_send_chat(action, type, dest, RustByteSpan(msg), data); }
inline bool NetworkClientPreferTeamChat(const NetworkClientInfo *cio) { return openttd_rust_network_client_prefer_team_chat(cio) != 0; }
inline uint NetworkMaxCompaniesAllowed() { return openttd_rust_network_max_companies_allowed(); }
inline bool NetworkMaxCompaniesReached() { return openttd_rust_network_max_companies_reached() != 0; }


/*** Commands ran by the server ***/
inline bool NetworkCanJoinCompany(CompanyID company_id) { return openttd_rust_network_can_join_company(company_id.base()) != 0; }
inline void NetworkServerDoMove(ClientID client_id, CompanyID company_id) { openttd_rust_network_server_do_move(client_id, company_id.base()); }
inline void NetworkServerSendChat(NetworkAction action, DestType type, int dest, std::string_view msg, ClientID from_id, int64_t data = 0, bool from_admin = false) { openttd_rust_network_server_send_chat(action, type, dest, RustByteSpan(msg), from_id, data, from_admin); }

inline void NetworkServerKickClient(ClientID client_id, std::string_view reason) { openttd_rust_network_server_kick_client(client_id, RustByteSpan(reason)); }
inline uint NetworkServerKickOrBanIP(ClientID client_id, bool ban, std::string_view reason) { return openttd_rust_network_server_kick_or_ban_client_ip(client_id, ban, RustByteSpan(reason)); }
inline uint NetworkServerKickOrBanIP(std::string_view ip, bool ban, std::string_view reason) { return openttd_rust_network_server_kick_or_ban_ip(RustByteSpan(ip), ban, RustByteSpan(reason)); }

void NetworkInitChatMessage();
void NetworkReInitChatBoxSize();
void CDECL NetworkAddChatMessage(TextColour colour, uint duration, std::string_view message);
void NetworkUndrawChatMessage();


#endif /* NETWORK_FUNC_H */
