/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_lifecycle_ffi.h Session connection and server lifecycle native services. */
#ifndef RUST_NETWORK_LIFECYCLE_FFI_H
#define RUST_NETWORK_LIFECYCLE_FFI_H
#include "network_frame_ffi.h"
struct OpenTTDSessionServices;
struct OpenTTDNetworkLifecycleServices;
const OpenTTDNetworkLifecycleServices &GetRustNetworkLifecycleServices() noexcept;
extern "C" {
void openttd_rust_network_initialize(const OpenTTDNetworkLifecycleServices *, const OpenTTDNetworkFrameServices *, bool close_admins);
void openttd_rust_network_disconnect(const OpenTTDNetworkLifecycleServices *, const OpenTTDNetworkFrameServices *, bool close_admins, OpenTTDNetworkActionsStorage *);
uint8_t openttd_rust_network_connect_game(const OpenTTDNetworkLifecycleServices *, const OpenTTDNetworkFrameServices *, const OpenTTDSessionServices * session, OpenTTDByteSpan connection, uint8_t company, const void * password, void * resolved, OpenTTDNetworkActionsStorage *);
}
#endif /* RUST_NETWORK_LIFECYCLE_FFI_H */
