/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_internal.h Variables and function used internally. */

#ifndef NETWORK_INTERNAL_H
#define NETWORK_INTERNAL_H

#include "network_coordinator.h"
#include "network_func.h"
#include "core/tcp_game.h"

#include "../command_type.h"
#include "../command_func.h"
#include "../misc/endian_buffer.hpp"
#include "../strings_type.h"
#include "../rust/network_frame_ffi.h"
#include "../rust/string_services.h"

inline uint32_t &_frame_counter_server = GetRustNetworkFrameState().frame_counter_server; ///< The frame_counter of the server, if in network-mode
inline uint32_t &_frame_counter_max = GetRustNetworkFrameState().frame_counter_max; ///< To where we may go with our clients
inline uint32_t &_frame_counter = GetRustNetworkFrameState().frame_counter; ///< The current frame.

inline uint32_t &_last_sync_frame = GetRustNetworkFrameState().last_sync_frame; ///< Used in the server to store the last time a sync packet was sent to clients.

inline uint32_t &_sync_seed_1 = GetRustNetworkFrameState().sync_seed_1; ///< Seed to compare during sync checks.
inline uint32_t &_sync_seed_2 = GetRustNetworkFrameState().sync_seed_2; ///< Second part of the seed.
inline uint32_t &_sync_frame = GetRustNetworkFrameState().sync_frame; ///< The frame to perform the sync check.
inline bool &_network_first_time = GetRustNetworkFrameState().network_first_time; ///< Whether we have finished joining or not.
/* Variable available for clients. */
extern "C" RustVector<uint8_t> _network_server_name; ///< The current name of the server you are on; Rust's (network_client.rs), read in place.

#endif /* NETWORK_INTERNAL_H */
