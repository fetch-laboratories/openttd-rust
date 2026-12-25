/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_frame_ffi.h Rust network frame, sync, ack and lag decisions; packets and sockets stay native. */
#ifndef RUST_NETWORK_FRAME_FFI_H
#define RUST_NETWORK_FRAME_FFI_H
#include "service_defaults.hpp"
#include "packet_ffi.h"
#include "network_command_ffi.h"
struct OpenTTDSessionFrame;
struct OpenTTDAuthHandler;
class NetworkAuthenticationHandler;
struct OpenTTDNetworkTcpServices;
struct OpenTTDNetworkDispatchServices;
struct OpenTTDNetworkConnectionServices;
struct OpenTTDNetworkClientServices;
struct OpenTTDNetworkLifecycleServices;
#include "../newgrf_badge_type.h"
#include "abi-record-probe.h"
enum class OpenTTDNetworkPoll : uint8_t { Error, Ready, Exception };
/** Native leaves of the frame protocol: `game` is a NetworkGameSocketHandler, `socket` a NetworkClientSocket, packets are owned until sent. */
struct OpenTTDNetworkFrameServices;
const OpenTTDNetworkFrameServices &GetRustNetworkFrameServices() noexcept;
void RustNetworkCompleteActions(OpenTTDSessionFrame *);
extern "C" {
uint8_t openttd_rust_network_game_close(const OpenTTDNetworkFrameServices *, OpenTTDNetworkGameSocket *, OpenTTDNetworkActionsStorage *);
void openttd_rust_network_process_deferred(const OpenTTDNetworkFrameServices *);
void RustDeleteNetworkSocket(void *) noexcept;
void openttd_rust_network_deferred_shutdown(void (*)(void *) noexcept);
void openttd_rust_network_actions_init(OpenTTDNetworkActionsStorage *);
void *openttd_rust_network_actions_save(OpenTTDNetworkActionsStorage *);
void openttd_rust_network_actions_resume(OpenTTDNetworkActionsStorage *);
void openttd_rust_network_actions_drop(OpenTTDNetworkActionsStorage *);
uint8_t openttd_rust_network_actions_result(const OpenTTDNetworkActionsStorage *);
OpenTTDNetworkFrameState *openttd_rust_network_frame_storage();
uint32_t openttd_rust_network_calculate_lag(const OpenTTDNetworkFrameServices *, const OpenTTDNetworkSocketSync *sync);
}
/** The Rust frame state. */
inline OpenTTDNetworkFrameState &GetRustNetworkFrameState() noexcept
{
	static auto *state = openttd_rust_network_frame_storage();
	return *state;
}
#endif /* RUST_NETWORK_FRAME_FFI_H */
