/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file landscape_command_ffi.h Whole landscape transaction owner. */
#ifndef RUST_LANDSCAPE_COMMAND_FFI_H
#define RUST_LANDSCAPE_COMMAND_FFI_H
#include "tile_owner_ffi.h"
#include "trees_ffi.h"
struct OpenTTDLandscapeTileServices {
	const OpenTTDIndustryCostServices *industry_costs;
	const OpenTTDIndustryGenerationServices *industry_generation;
	const OpenTTDIndustryTilePolicyServices *industry_policy;
	const OpenTTDTileOwnerServices *owners;
	const OpenTTDTreeServices *trees;
};
/* Immutable tables and stack costs outlive synchronous serialized calls. Native
 * leaves neither throw nor retain pointers. No VM/save service is invoked. */
struct OpenTTDLandscapeCommandServices {
	const OpenTTDCommandServices *commands;
	const OpenTTDCommandCostServices *costs;
	void (*mark_dirty_height)(uint32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(mark_dirty_height);
	const OpenTTDSharedServices *shared;
	const OpenTTDLandscapeTileServices *tile_procs;
	bool (*tunnel_in_way)(uint32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(tunnel_in_way);
};
const OpenTTDLandscapeCommandServices &GetRustLandscapeCommandServices() noexcept;
extern "C" {
void openttd_rust_landscape_clear(const OpenTTDLandscapeCommandServices *, OpenTTDCommandCost *, uint32_t, uint16_t);
int64_t openttd_rust_landscape_clear_area(const OpenTTDLandscapeCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint32_t, uint32_t, bool, uint16_t);
uint32_t openttd_rust_landscape_terraform(const OpenTTDLandscapeCommandServices *, OpenTTDCommandCost *, uint32_t, uint8_t, bool, uint16_t);
uint32_t openttd_rust_landscape_level(const OpenTTDLandscapeCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint32_t, uint32_t, bool, uint8_t, uint16_t, int64_t *);
}
#endif /* RUST_LANDSCAPE_COMMAND_FFI_H */
