/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_tcp_ffi.h Common TCP transfer leaves and native continuation results. */
#ifndef RUST_NETWORK_TCP_FFI_H
#define RUST_NETWORK_TCP_FFI_H
#include "byte_span_ffi.h"
#include "packet_ffi.h"
#include "../newgrf_badge_type.h"
#include "abi-record-probe.h"
class NetworkTCPSocketHandler;
struct Packet;
/** Defined in the generated table header, which only the C++ that fills or calls it includes. */
struct OpenTTDNetworkTcpServices;
enum class OpenTTDTcpSend : uint8_t { Closed, None, Partly, All, Close };
enum class OpenTTDTcpReceive : uint8_t { None, Close, Ready };
const OpenTTDNetworkTcpServices &GetRustNetworkTcpServices() noexcept;
extern "C" {
OpenTTDTcpSend openttd_rust_tcp_send(const OpenTTDNetworkTcpServices *, NetworkTCPSocketHandler *, bool);
OpenTTDTcpReceive openttd_rust_tcp_receive(const OpenTTDNetworkTcpServices *, NetworkTCPSocketHandler *);
}
#endif /* RUST_NETWORK_TCP_FFI_H */
