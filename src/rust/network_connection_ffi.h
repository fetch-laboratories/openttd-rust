/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_connection_ffi.h Admission and map protocol entries. */
#ifndef RUST_NETWORK_CONNECTION_FFI_H
#define RUST_NETWORK_CONNECTION_FFI_H
#include "network_frame_ffi.h"
#include "auth_ffi.h"
class NetworkAuthenticationHandler;
struct NetworkClientInfo;
struct Packet;
struct PacketWriter;
/** Defined in the generated table header, which only the C++ that fills or calls it includes. */
struct OpenTTDNetworkConnectionServices;
const OpenTTDNetworkConnectionServices &GetRustNetworkConnectionServices() noexcept;
extern "C" {
uint32_t openttd_rust_network_next_client_id();
/** SaveWithFilter for the map of a client: whether it returned SL_OK. It takes the std::shared_ptr<PacketWriter>, which map_release deletes. */
uint8_t openttd_rust_network_save_map(const OpenTTDNetworkConnectionServices *, void *writer);
uint8_t openttd_rust_network_send_error(const OpenTTDNetworkConnectionServices *, const OpenTTDNetworkFrameServices *, OpenTTDNetworkGameSocket *socket, uint8_t error, OpenTTDByteSpan reason, OpenTTDNetworkActionsStorage *);
uint8_t openttd_rust_network_server_close(const OpenTTDNetworkConnectionServices *, const OpenTTDNetworkFrameServices *, OpenTTDNetworkGameSocket *socket, uint8_t result, OpenTTDNetworkActionsStorage *);
}
#endif
