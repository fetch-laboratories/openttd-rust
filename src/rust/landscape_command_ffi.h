/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file landscape_command_ffi.h Whole landscape transaction owner. */
#ifndef RUST_LANDSCAPE_COMMAND_FFI_H
#define RUST_LANDSCAPE_COMMAND_FFI_H
#include "tile_owner_ffi.h"
#include "trees_ffi.h"
#include "abi-table-landscape_tile.h"
/* Immutable tables and stack costs outlive synchronous serialized calls. Native
 * leaves neither throw nor retain pointers. No VM/save service is invoked. */
struct OpenTTDLandscapeCommandServices {
	const OpenTTDCommandServices *commands;
	const OpenTTDCommandCostServices *costs;
	void (*mark_dirty_height)(uint32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(mark_dirty_height);
	const OpenTTDSharedServices *shared;
	const OpenTTDLandscapeTileServices *tile_procs;
};
const OpenTTDLandscapeCommandServices &GetRustLandscapeCommandServices() noexcept;
#endif /* RUST_LANDSCAPE_COMMAND_FFI_H */
