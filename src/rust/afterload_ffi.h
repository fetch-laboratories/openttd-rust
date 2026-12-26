/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file afterload_ffi.h The table of the Rust bodies of AfterLoadGame and ReloadNewGRFData, and the second for its C++ callers. */
#ifndef RUST_AFTERLOAD_FFI_H
#define RUST_AFTERLOAD_FFI_H
#include "services_ffi.h"
struct OpenTTDAfterLoadServices;
const OpenTTDAfterLoadServices &GetRustAfterLoadServices() noexcept;
extern "C" {
/* ReloadNewGRFData: the message of the SlErrorCorrupt it reached, or null. */
const char *openttd_rust_reload_newgrf_data(const OpenTTDAfterLoadServices *);
}
#endif /* RUST_AFTERLOAD_FFI_H */
