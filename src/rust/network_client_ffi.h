/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_client_ffi.h Client admission, map and connection native services. */
#ifndef RUST_NETWORK_CLIENT_FFI_H
#define RUST_NETWORK_CLIENT_FFI_H
#include "network_frame_ffi.h"
#include "auth_ffi.h"
#include "rust_vector.h"
class NetworkAuthenticationHandler;
struct OpenTTDSessionServices;
/** Defined in the generated table header, which only the C++ that fills it includes. */
struct OpenTTDNetworkClientServices;
const OpenTTDNetworkClientServices &GetRustNetworkClientServices() noexcept;
extern "C" {
void openttd_rust_network_client_connected(const OpenTTDNetworkClientServices *, const OpenTTDNetworkFrameServices *);
void openttd_rust_network_map_free(RustVector<uint8_t> *buffer);
uint8_t openttd_rust_network_client_close(const OpenTTDNetworkClientServices *, const OpenTTDNetworkFrameServices *, OpenTTDNetworkGameSocket *game, uint8_t result);
uint8_t openttd_rust_network_client_is_connected_abi(const OpenTTDNetworkClientServices *, const OpenTTDNetworkFrameServices *);
extern "C++" inline bool openttd_rust_network_client_is_connected(const OpenTTDNetworkClientServices *a0, const OpenTTDNetworkFrameServices *a1) { return openttd_rust_network_client_is_connected_abi(a0, a1) != 0; }
}
#endif /* RUST_NETWORK_CLIENT_FFI_H */
