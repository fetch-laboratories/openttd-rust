/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_client_ffi.h What the client of a server calls of the windows, and the password that one gives. */
#ifndef RUST_NETWORK_CLIENT_FFI_H
#define RUST_NETWORK_CLIENT_FFI_H
#include "network_frame_ffi.h"
#include "byte_span_ffi.h"
/** Defined in the generated table header, which only the C++ that fills it includes. */
struct OpenTTDNetworkClientServices;
const OpenTTDNetworkClientServices &GetRustNetworkClientServices() noexcept;
extern "C" {
void openttd_rust_network_client_reply_password(OpenTTDByteSpan password);
}
#endif /* RUST_NETWORK_CLIENT_FFI_H */
