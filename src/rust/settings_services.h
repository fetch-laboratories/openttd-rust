/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file settings_services.h Shared native setting definitions consumed by game ports. */
#ifndef RUST_SETTINGS_SERVICES_H
#define RUST_SETTINGS_SERVICES_H
#include "services_road.h"
#include "byte_span_ffi.h"
#include "../settings_type.h"
#include "../road.h"
#include "../openttd.h"

inline OpenTTDByteSpan RustNetworkClientName() noexcept
{
	const auto &name = _settings_client.network.client_name;
	return {reinterpret_cast<const uint8_t *>(name.data()), name.size()};
}
inline OpenTTDByteSpan RustNetworkLastJoined() noexcept
{
	const auto &name = _settings_client.network.last_joined;
	return {reinterpret_cast<const uint8_t *>(name.data()), name.size()};
}
inline void RustNetworkSetLastJoined(OpenTTDByteSpan connection) noexcept
{
	_settings_client.network.last_joined.assign(reinterpret_cast<const char *>(connection.data), connection.size);
}
inline bool RustNetworkAdminAuthenticationConfigured() noexcept { return _settings_client.network.AdminAuthenticationConfigured(); }
#endif /* RUST_SETTINGS_SERVICES_H */
