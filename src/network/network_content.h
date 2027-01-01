/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_content.h Part of the network protocol handling content distribution. */

#ifndef NETWORK_CONTENT_H
#define NETWORK_CONTENT_H

#include <cstddef>
#include "core/tcp_content_type.h"
#include "../newgrf_config.h"

extern "C" {
void openttd_rust_show_network_content_list_window(uint8_t type1, uint8_t type2) noexcept;
void openttd_rust_show_missing_content_window(const GRFConfigList *list);
}

inline void ShowNetworkContentListWindow(std::nullptr_t = nullptr, ContentType type1 = CONTENT_TYPE_END, ContentType type2 = CONTENT_TYPE_END)
{
	openttd_rust_show_network_content_list_window(type1, type2);
}

inline void ShowMissingContentWindow(const GRFConfigList &list) { openttd_rust_show_missing_content_window(&list); }

#endif /* NETWORK_CONTENT_H */
