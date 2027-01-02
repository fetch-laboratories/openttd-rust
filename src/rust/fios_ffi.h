/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file fios_ffi.h Savegame title callback export kept for the #736 session-console fixture (`fios.rs`). */
#ifndef RUST_FIOS_FFI_H
#define RUST_FIOS_FFI_H
#include "../fileio_type.h"
#include "byte_span_ffi.h"
#include "string_sink_ffi.h"
extern "C" {
void openttd_rust_fios_get_savegame_list_callback(SaveLoadOperation fop, OpenTTDByteSpan file, OpenTTDByteSpan ext, FiosType *type, OpenTTDRustStringSink sink, void *title);
}
#endif /* RUST_FIOS_FFI_H */
