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
void openttd_rust_sign_delete(Sign *, const OpenTTDSignServices *);
Sign *openttd_rust_sign_new(uint16_t);
RustPoolCore *openttd_rust_sign_pool();
uint16_t openttd_rust_sign_place(const OpenTTDSignServices *, OpenTTDCommandCost *, uint16_t, uint32_t, OpenTTDByteSpan);
void openttd_rust_sign_rename(const OpenTTDSignServices *, OpenTTDCommandCost *, uint16_t, uint16_t, OpenTTDByteSpan);
void openttd_rust_sign_move(const OpenTTDSignServices *, OpenTTDCommandCost *, uint16_t, uint16_t, uint32_t);
uint8_t openttd_rust_company_can_edit_sign_abi(const OpenTTDSignServices *, const Sign *);
extern "C++" inline bool openttd_rust_company_can_edit_sign(const OpenTTDSignServices *a0, const Sign *a1) { return openttd_rust_company_can_edit_sign_abi(a0, a1) != 0; }
}
#endif /* RUST_SIGNS_FFI_H */
