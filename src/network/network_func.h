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
#include "../rust/owned_bytes.h"
#include "../rust/string_services.h"

extern "C" ClientID _network_own_client_id; ///< Our client identifier; Rust's (network_client.rs), used in place.

void NetworkBackgroundLoop();
using NetworkCompanyStatsArray = TypedIndexContainer<std::array<NetworkCompanyStats, MAX_COMPANIES>, CompanyID>;
inline NetworkCompanyStatsArray NetworkGetCompanyStats()
{
	NetworkCompanyStatsArray stats{};
	openttd_rust_network_company_stats(stats.data());
	return stats;
}

/** The client's connection (network_client.rs). */
struct MyClient {
	/** Whether the client is actually connected (and in the game). */
	static bool IsConnected() { return openttd_rust_network_client_is_connected() != 0; }
};
inline void NetworkClientRequestMove(CompanyID company) { openttd_rust_network_client_request_move(company.base()); }


/*** Commands ran by the server ***/
inline bool NetworkCanJoinCompany(CompanyID company_id) { return openttd_rust_network_can_join_company(company_id.base()) != 0; }
inline void NetworkServerDoMove(ClientID client_id, CompanyID company_id) { openttd_rust_network_server_do_move(client_id, company_id.base()); }


#endif /* NETWORK_FUNC_H */
