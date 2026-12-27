/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_base.h Base core network types and some helper functions to access them. */

#ifndef NETWORK_BASE_H
#define NETWORK_BASE_H

#include "network_type.h"
#include "core/address.h"
#include "../company_type.h"
#include "../timer/timer_game_economy.h"
#include "../rust/network_base_ffi.h"
#include "../rust/owned_bytes.h"
#include "../rust/pool.hpp"
#include "abi-record-network_base.h"
/* NetworkClientInfo, all information known about a client, is defined in Rust (network_base.rs). */

/** The pool with client information: Rust's, read in place. */
inline const RustPoolView<NetworkClientInfo, ClientPoolID> _networkclientinfo_pool{openttd_rust_network_client_info_pool()};

/**
 * Return the CI given it's client-identifier
 * @param client_id the ClientID to search for
 * @return return a pointer to the corresponding NetworkClientInfo struct or nullptr when not found
 */
inline NetworkClientInfo *GetNetworkClientInfo(ClientID client_id) { return openttd_rust_network_client_info_by_id(client_id); }

/**
 * Returns whether the given company can be joined by this client.
 * @param ci The client.
 * @param company_id The id of the company.
 * @return \c true when this company is allowed to join, otherwise \c false.
 */
inline bool CanJoinCompany(const NetworkClientInfo *ci, CompanyID company_id) { return openttd_rust_network_client_info_can_join(ci, company_id.base()) != 0; }

#endif /* NETWORK_BASE_H */
