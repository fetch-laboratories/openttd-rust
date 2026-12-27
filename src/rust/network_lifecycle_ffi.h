/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_lifecycle_ffi.h Session connection and server lifecycle native services. */
#ifndef RUST_NETWORK_LIFECYCLE_FFI_H
#define RUST_NETWORK_LIFECYCLE_FFI_H
#include "network_frame_ffi.h"
struct OpenTTDSessionServices;
/** Defined in the generated table header, which only the C++ that fills or calls it includes. */
struct OpenTTDNetworkLifecycleServices;
const OpenTTDNetworkLifecycleServices &GetRustNetworkLifecycleServices() noexcept;
extern "C" {
size_t openttd_rust_parse_full_connection_string(OpenTTDByteSpan connection_string, uint16_t *port) noexcept;
void openttd_rust_network_start_up(const OpenTTDNetworkLifecycleServices *, const OpenTTDNetworkFrameServices *);
void openttd_rust_network_shut_down(const OpenTTDNetworkLifecycleServices *, const OpenTTDNetworkFrameServices *, OpenTTDNetworkActionsStorage *);
void openttd_rust_network_disconnect(const OpenTTDNetworkLifecycleServices *, const OpenTTDNetworkFrameServices *, bool close_admins, OpenTTDNetworkActionsStorage *);
uint8_t openttd_rust_network_connect_game(const OpenTTDNetworkLifecycleServices *, const OpenTTDNetworkFrameServices *, OpenTTDByteSpan connection, uint8_t company, const void * password, void * resolved, OpenTTDNetworkActionsStorage *);
}
#endif /* RUST_NETWORK_LIFECYCLE_FFI_H */
