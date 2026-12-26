/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file afterload_ffi.h The Rust bodies of AfterLoadGame and ReloadNewGRFData, for their C++ callers. */
#ifndef RUST_AFTERLOAD_FFI_H
#define RUST_AFTERLOAD_FFI_H
#include "services_ffi.h"
#include "abi-record-afterload_result.h"
struct OpenTTDAfterLoadServices;
struct OpenTTDRoadCommandSlot;
struct OpenTTDTileOwnerContext;
struct ScriptUnwind;
/** OpenTTDAfterLoadResult::status: how AfterLoadGame ends. */
enum : uint8_t {
	OPENTTD_RUST_AFTER_LOAD_DONE = 0, ///< It returns true.
	OPENTTD_RUST_AFTER_LOAD_RETURN_FALSE = 1, ///< It returns false, after SetSaveLoadError(string) unless that is STR_NULL.
	OPENTTD_RUST_AFTER_LOAD_CORRUPT = 2, ///< SlErrorCorrupt(message).
	OPENTTD_RUST_AFTER_LOAD_ERROR = 3, ///< SlError(string).
	OPENTTD_RUST_AFTER_LOAD_RAISED = 4, ///< A script raised into the caller's exception slot.
};
const OpenTTDAfterLoadServices &GetRustAfterLoadServices() noexcept;
extern "C" {
/* AfterLoadGame, past the installation of the signal handlers. */
OpenTTDAfterLoadResult openttd_rust_after_load_game(const OpenTTDAfterLoadServices *, const OpenTTDTileOwnerContext *, OpenTTDRoadCommandSlot *, ScriptUnwind *);
/* ReloadNewGRFData: the message of the SlErrorCorrupt it reached, or null. */
const char *openttd_rust_reload_newgrf_data(const OpenTTDAfterLoadServices *);
/* The signal handlers that explain a crash of AfterLoadGame. */
void openttd_rust_reset_signal_handlers();
void openttd_rust_set_signal_handlers();
}
#endif /* RUST_AFTERLOAD_FFI_H */
