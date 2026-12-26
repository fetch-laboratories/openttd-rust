/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_command_ffi.h Rust network command queues. */
#ifndef RUST_NETWORK_COMMAND_FFI_H
#define RUST_NETWORK_COMMAND_FFI_H
#include "service_defaults.hpp"
#include "byte_span_ffi.h"
struct OpenTTDCompanyServices;
struct OpenTTDCommandServices;
struct OpenTTDNetworkFrameServices;
struct OpenTTDNetworkSocketSync;
#include "../newgrf_badge_type.h"
#include "abi-record-probe.h"
/** Defined in network_command_table.h, which only the C++ that fills or copies it includes. */
struct OpenTTDNetworkCommandServices;
const OpenTTDNetworkCommandServices &GetRustNetworkCommandServices() noexcept;
extern "C" {
void openttd_rust_network_send_command(const OpenTTDNetworkCommandServices *, uint8_t cmd, uint32_t err_msg, uint8_t callback, uint8_t company, OpenTTDByteSpan data);
void openttd_rust_command_queue_free(OpenTTDCommandQueue *);
}
#endif /* RUST_NETWORK_COMMAND_FFI_H */
