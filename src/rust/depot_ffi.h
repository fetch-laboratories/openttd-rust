/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file depot_ffi.h Depot command and pool boundary. */
#ifndef RUST_DEPOT_FFI_H
#define RUST_DEPOT_FFI_H
#include "byte_span_ffi.h"
#include "command_cost_ffi.h"
struct OpenTTDDepotServices;
struct RustPoolCore;
extern "C" {
RustPoolCore *openttd_rust_depot_pool();
}
const OpenTTDDepotServices &GetRustDepotServices() noexcept;
#endif /* RUST_DEPOT_FFI_H */
