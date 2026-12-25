/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file console_ffi.h Rust's console (console.rs, console_func.rs) and NewGRF profiler (newgrf_profiling.rs) for their C++ callers. */
#ifndef RUST_CONSOLE_FFI_H
#define RUST_CONSOLE_FFI_H
#include "byte_span_ffi.h"
#include "string_sink_ffi.h"
#include <string_view>
struct OpenTTDConsoleException;
/** The bytes of a string, which the span borrows. */
inline OpenTTDByteSpan ConsoleSpan(std::string_view string) { return {reinterpret_cast<const uint8_t *>(string.data()), string.size()}; }
extern "C" {
void openttd_rust_console_alias_register(OpenTTDByteSpan name, OpenTTDByteSpan cmd);
uint8_t openttd_rust_console_close_log();
uint8_t openttd_rust_console_cmd_exec(OpenTTDByteSpan command_string, uint32_t recurse_count, OpenTTDConsoleException *exception);
void openttd_rust_console_cmd_register(OpenTTDByteSpan name, const void *proc, uint8_t (*hook)(bool));
void openttd_rust_console_free();
void openttd_rust_console_init();
void openttd_rust_console_print(uint16_t colour_code, OpenTTDByteSpan string);
void openttd_rust_console_suggestions(OpenTTDByteSpan query, OpenTTDRustStringSink sink, void *target);
void openttd_rust_newgrf_profilers_clear();
void openttd_rust_newgrf_profilers_finish_all();
}
#endif /* RUST_CONSOLE_FFI_H */
