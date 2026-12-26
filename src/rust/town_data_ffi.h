/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file town_data_ffi.h Town-data import (`town/import.rs`). */
#ifndef RUST_TOWN_DATA_FFI_H
#define RUST_TOWN_DATA_FFI_H
#include "byte_span_ffi.h"
extern "C" void openttd_rust_load_town_data(OpenTTDByteSpan filename, uint8_t rotation);
#endif /* RUST_TOWN_DATA_FFI_H */
