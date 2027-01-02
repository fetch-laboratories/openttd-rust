/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file depot_ffi.h Depot pool boundary. */
#ifndef RUST_DEPOT_FFI_H
#define RUST_DEPOT_FFI_H
#include <cstdint>
struct RustPoolCore;
extern "C" {
RustPoolCore *openttd_rust_depot_pool();
}
#endif /* RUST_DEPOT_FFI_H */
