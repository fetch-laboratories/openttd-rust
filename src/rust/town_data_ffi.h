/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file town_data_ffi.h Town-data import (`town/import.rs`), over the caller's founding frame and road context. */
#ifndef RUST_TOWN_DATA_FFI_H
#define RUST_TOWN_DATA_FFI_H
#include "town_founding_ffi.h"
struct OpenTTDSignServices;
extern "C" void openttd_rust_load_town_data(const OpenTTDTownFoundingServices *founding, const OpenTTDSignServices *signs, const OpenTTDRoadCommandContext *road, OpenTTDTownFoundingFrame *frame, OpenTTDByteSpan filename, uint8_t rotation);
#endif /* RUST_TOWN_DATA_FFI_H */
