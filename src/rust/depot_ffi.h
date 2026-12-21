/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file depot_ffi.h Depot naming owner boundary; records and names stay in the native pool. */
#ifndef RUST_DEPOT_FFI_H
#define RUST_DEPOT_FFI_H
#include "byte_span_ffi.h"
#include "command_cost_ffi.h"
struct OpenTTDSharedServices;
struct OpenTTDCommandServices;
struct OpenTTDRailCommandServices;
struct Depot;
#include "abi-table-depot.h"
extern "C" {
void openttd_rust_depot_rename(const OpenTTDDepotServices *, OpenTTDCommandCost *, uint16_t, uint16_t, OpenTTDByteSpan);
}
const OpenTTDDepotServices &GetRustDepotServices() noexcept;
#endif /* RUST_DEPOT_FFI_H */
