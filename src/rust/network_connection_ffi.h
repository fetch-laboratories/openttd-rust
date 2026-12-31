/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_connection_ffi.h Admission and map protocol entries. */
#ifndef RUST_NETWORK_CONNECTION_FFI_H
#define RUST_NETWORK_CONNECTION_FFI_H
#include "network_frame_ffi.h"
/** Defined in the generated table header, which only the C++ that fills or calls it includes. */
struct OpenTTDNetworkConnectionServices;
const OpenTTDNetworkConnectionServices &GetRustNetworkConnectionServices() noexcept;
#endif
