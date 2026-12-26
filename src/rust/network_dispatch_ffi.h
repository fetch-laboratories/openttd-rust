/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_dispatch_ffi.h Native retained game handlers and packet frame resources. */
#ifndef RUST_NETWORK_DISPATCH_FFI_H
#define RUST_NETWORK_DISPATCH_FFI_H
#include "network_frame_ffi.h"
struct OpenTTDSessionServices;
struct Packet;
/** Defined in the generated table header, which only the C++ that fills it includes. */
struct OpenTTDNetworkDispatchServices;
const OpenTTDNetworkDispatchServices &GetRustNetworkDispatchServices() noexcept;
extern "C" {
void openttd_rust_network_receive_packets(const OpenTTDSessionServices *, const OpenTTDNetworkFrameServices *, OpenTTDNetworkGameSocket *, OpenTTDSessionFrame *, OpenTTDNetworkActionsStorage *);
}
#endif
