/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_admin.h Server part of the admin network protocol, which is Rust's (network_admin.rs), for its last C++ callers. */

#ifndef NETWORK_ADMIN_H
#define NETWORK_ADMIN_H

#include "network_type.h"
#include "../rust/string_services.h"

extern "C" {
extern AdminID _redirect_console_to_admin; ///< Redirection of the (remote) console to the admin; Rust's (console.rs), read in place.
void openttd_rust_network_admin_game_script(OpenTTDByteSpan json);
}

/** Send GameScript JSON to the admin network (if they did opt in for the respective update). */
inline void NetworkAdminGameScript(std::string_view json) { openttd_rust_network_admin_game_script(RustByteSpan(json)); }

#endif /* NETWORK_ADMIN_H */
