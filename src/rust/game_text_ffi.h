/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file game_text_ffi.h The game script's strings, which Rust loads, compiles and holds. */

#ifndef RUST_GAME_TEXT_FFI_H
#define RUST_GAME_TEXT_FFI_H

#include "byte_span_ffi.h"

#ifdef __cplusplus
extern "C" {
#endif

/* A span of a string or a name is valid until the strings are replaced. */

/** Replace the strings by the running game script's. Returns the number of names, 0 without translations. */
size_t openttd_rust_game_text_load_translations(void);
OpenTTDByteSpan openttd_rust_game_text_name(uint32_t id);
/** The encoded string in the current language; its data is null when there is none. */
OpenTTDByteSpan openttd_rust_game_text_string(uint32_t id);
/** Choose the strings of the current language. */
void openttd_rust_game_text_reconsider_language(void);
/** Store the stem of the current language's file, and choose its strings. */
void openttd_rust_game_text_set_language(OpenTTDByteSpan language);

#ifdef __cplusplus
}
#endif

#endif /* RUST_GAME_TEXT_FFI_H */
