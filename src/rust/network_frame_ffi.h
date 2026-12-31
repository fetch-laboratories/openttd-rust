/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_frame_ffi.h Rust network frame, sync, ack and lag decisions; packets and sockets stay native. */
#ifndef RUST_NETWORK_FRAME_FFI_H
#define RUST_NETWORK_FRAME_FFI_H
#include "service_defaults.hpp"
#include "packet_ffi.h"
#include "network_command_ffi.h"
struct OpenTTDSessionFrame;
struct OpenTTDNetworkConnectionServices;
struct OpenTTDNetworkClientServices;
struct OpenTTDNetworkLifecycleServices;
#include "../newgrf_badge_type.h"
#include "abi-record-probe.h"
/** What the frame protocol calls of the admins, and the other network tables. */
struct OpenTTDNetworkFrameServices;
const OpenTTDNetworkFrameServices &GetRustNetworkFrameServices() noexcept;
extern "C" {
OpenTTDNetworkFrameState *openttd_rust_network_frame_storage();
}
/** The Rust frame state. */
inline OpenTTDNetworkFrameState &GetRustNetworkFrameState() noexcept
{
	static auto *state = openttd_rust_network_frame_storage();
	return *state;
}
#endif /* RUST_NETWORK_FRAME_FFI_H */
