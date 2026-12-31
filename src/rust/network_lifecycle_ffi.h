/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_lifecycle_ffi.h Session connection and server lifecycle, which Rust owns (network_lifecycle.rs). */
#ifndef RUST_NETWORK_LIFECYCLE_FFI_H
#define RUST_NETWORK_LIFECYCLE_FFI_H
#include "network_frame_ffi.h"
struct OpenTTDSessionServices;
extern "C" {
void openttd_rust_network_disconnect(const OpenTTDNetworkFrameServices *, bool close_admins);
void openttd_rust_network_background_loop(const OpenTTDSessionServices *, OpenTTDSessionFrame *);
void openttd_rust_network_sockets_shutdown();
}
#endif /* RUST_NETWORK_LIFECYCLE_FFI_H */
