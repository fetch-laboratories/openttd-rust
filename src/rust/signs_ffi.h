/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file signs_ffi.h Sign command and pool boundary. */
#ifndef RUST_SIGNS_FFI_H
#define RUST_SIGNS_FFI_H
#include "byte_span_ffi.h"
#include "command_cost_ffi.h"
struct OpenTTDSignServices;
struct RustPoolCore;
struct Sign;
const OpenTTDSignServices &GetRustSignServices() noexcept;
extern "C" {
void openttd_rust_sign_delete(Sign *);
RustPoolCore *openttd_rust_sign_pool();
}
#endif /* RUST_SIGNS_FFI_H */
