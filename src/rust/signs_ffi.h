/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file signs_ffi.h Sign pool boundary. */
#ifndef RUST_SIGNS_FFI_H
#define RUST_SIGNS_FFI_H
struct RustPoolCore;
struct Sign;
extern "C" {
void openttd_rust_sign_delete(Sign *);
RustPoolCore *openttd_rust_sign_pool();
}
#endif /* RUST_SIGNS_FFI_H */
