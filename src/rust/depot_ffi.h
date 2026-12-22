/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file depot_ffi.h Depot command and pool boundary. */
#ifndef RUST_DEPOT_FFI_H
#define RUST_DEPOT_FFI_H
#include "byte_span_ffi.h"
#include "command_cost_ffi.h"
struct OpenTTDDepotServices;
struct OpenTTDOrdersLeaves;
struct RustPoolCore;
struct Depot;
extern "C" {
void openttd_rust_depot_delete(Depot *, const OpenTTDOrdersLeaves *);
Depot *openttd_rust_depot_new(uint16_t);
RustPoolCore *openttd_rust_depot_pool();
void openttd_rust_depot_rename(const OpenTTDDepotServices *, OpenTTDCommandCost *, uint16_t, uint16_t, OpenTTDByteSpan);
}
const OpenTTDDepotServices &GetRustDepotServices() noexcept;
#endif /* RUST_DEPOT_FFI_H */
