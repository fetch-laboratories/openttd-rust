/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file industry_ffi.h Canonical industry storage and periodic control. */
#ifndef RUST_INDUSTRY_FFI_H
#define RUST_INDUSTRY_FFI_H
struct GRFFile;
struct OpenTTDSubsidyServices;
struct OpenTTDIndustryResolverServices;
#include "command_services_ffi.h"
#include <stddef.h>
#include <stdbool.h>
#include <stdint.h>
#include "byte_span_ffi.h"
#include "services_ffi.h"
#include "command_services_ffi.h"
#ifdef __cplusplus
extern "C" {
#endif
struct Industry;
struct RustPoolCore;
typedef struct IndustryTileSpec OpenTTDIndustryTileSpec;
struct IndustrySpec;
typedef struct OpenTTDIndustryBuilder OpenTTDIndustryBuilder;
typedef struct OpenTTDIndustryBuildFields {
	uint32_t probability;
	uint8_t min_number;
	uint16_t target_count, max_wait, wait_count;
} OpenTTDIndustryBuildFields;
typedef struct OpenTTDIndustryBuilderFields {
	OpenTTDIndustryBuildFields builddata[240];
	uint32_t wanted_inds, daily_counter, daily_increment, sound_tile;
	uint8_t sound_ctr;
} OpenTTDIndustryBuilderFields;
typedef struct OpenTTDIndustrySlots { void *data; size_t size; } OpenTTDIndustrySlots;
RustPoolCore *openttd_rust_industry_pool(void);
/* `delete industry`, for the scenario editor's remove-all button. */
void openttd_rust_industry_delete(Industry *industry);
/* Borrowed until the industry's name is cleared or filled again. */
OpenTTDByteSpan openttd_rust_industry_cached_name(Industry *industry);
void openttd_rust_industry_clear_cached_names(void);
OpenTTDIndustrySlots openttd_rust_industry_registry_view(OpenTTDIndustryBuilder *owner, uint8_t type);
void openttd_rust_industry_registry_insert(OpenTTDIndustryBuilder *owner, uint8_t type, uint16_t id);
void openttd_rust_industry_registry_erase(OpenTTDIndustryBuilder *owner, uint8_t type, uint16_t id);
void openttd_rust_industry_registry_clear(OpenTTDIndustryBuilder *owner, uint8_t type);
OpenTTDIndustryBuilder *openttd_rust_industry_builder_new(void);
void openttd_rust_industry_builder_destroy(OpenTTDIndustryBuilder *owner);
OpenTTDIndustryBuilderFields *openttd_rust_industry_builder_fields(OpenTTDIndustryBuilder *owner);

/** Map facts constant for one entry; landscape is the original enum value. */
typedef struct OpenTTDIndustryMap {
	uint32_t size_x, size_y;
	uint8_t landscape;
} OpenTTDIndustryMap;
/** Snow and ground for clear tiles; ground and grown (at least TreeGrowthStage::Grown) for tree tiles; no height. */
typedef struct OpenTTDIndustryFarmTile {
	uint8_t type, snow, ground, grown;
} OpenTTDIndustryFarmTile;
#ifdef __cplusplus
#	define OPENTTD_INDUSTRY_NOEXCEPT noexcept
#else
#	define OPENTTD_INDUSTRY_NOEXCEPT
#endif
typedef struct OpenTTDIndustryServices OpenTTDIndustryServices;
uint8_t openttd_rust_industry_forest_abi(uint32_t, const OpenTTDIndustryServices *);
extern "C++" inline bool openttd_rust_industry_forest(uint32_t a0, const OpenTTDIndustryServices *a1) { return openttd_rust_industry_forest_abi(a0, a1) != 0; }
uint8_t openttd_rust_industry_spec_raw_abi(const IndustrySpec *);
extern "C++" inline bool openttd_rust_industry_spec_raw(const IndustrySpec *a0) { return openttd_rust_industry_spec_raw_abi(a0) != 0; }
uint8_t openttd_rust_industry_spec_processing_abi(const IndustrySpec *);
extern "C++" inline bool openttd_rust_industry_spec_processing(const IndustrySpec *a0) { return openttd_rust_industry_spec_processing_abi(a0) != 0; }
uint8_t openttd_rust_industry_original_economy_abi(const IndustrySpec *, const OpenTTDSharedServices *shared);
extern "C++" inline bool openttd_rust_industry_original_economy(const IndustrySpec *a0, const OpenTTDSharedServices *a1) { return openttd_rust_industry_original_economy_abi(a0, a1) != 0; }
int64_t openttd_rust_industry_construction_cost(const IndustrySpec *, const OpenTTDSharedServices *shared);
IndustrySpec *openttd_rust_industry_specs();
IndustryTileSpec *openttd_rust_industry_tile_specs();


/** Minimal destruction map facts, queried at the original observation point. */
typedef struct OpenTTDIndustryCleanupTile { uint16_t industry; uint8_t type; bool oilrig; } OpenTTDIndustryCleanupTile;
struct OpenTTDWaterRestorationServices;
struct OpenTTDIndustryLifecycleServices;
void openttd_rust_industry_randomise_tile(uint32_t, uint8_t, Industry *, const OpenTTDIndustryServices *, const OpenTTDIndustryLifecycleServices *);
void openttd_rust_industry_randomise(Industry *, uint8_t, uint32_t, const OpenTTDIndustryServices *, const OpenTTDIndustryLifecycleServices *);
uint8_t openttd_rust_industry_animate_tile_abi(uint32_t, uint8_t, uint32_t, const OpenTTDIndustryServices *);
extern "C++" inline bool openttd_rust_industry_animate_tile(uint32_t a0, uint8_t a1, uint32_t a2, const OpenTTDIndustryServices *a3) { return openttd_rust_industry_animate_tile_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_industry_animate_abi(const Industry *, uint8_t, uint32_t, const OpenTTDIndustryServices *);
extern "C++" inline bool openttd_rust_industry_animate(const Industry *a0, uint8_t a1, uint32_t a2, const OpenTTDIndustryServices *a3) { return openttd_rust_industry_animate_abi(a0, a1, a2, a3) != 0; }
typedef struct OpenTTDIndustrySpecHandle OpenTTDIndustrySpecHandle;
typedef struct OpenTTDIndustryGenerationContext OpenTTDIndustryGenerationContext;
typedef struct OpenTTDIndustryGenerationServices OpenTTDIndustryGenerationServices;
uint8_t openttd_rust_industry_generate_abi(OpenTTDIndustryBuilder *, OpenTTDIndustryGenerationContext *, const OpenTTDIndustryServices *, const OpenTTDIndustryGenerationServices *);
extern "C++" inline bool openttd_rust_industry_generate(OpenTTDIndustryBuilder *a0, OpenTTDIndustryGenerationContext *a1, const OpenTTDIndustryServices *a2, const OpenTTDIndustryGenerationServices *a3) { return openttd_rust_industry_generate_abi(a0, a1, a2, a3) != 0; }
typedef struct OpenTTDTownHandle OpenTTDTownHandle;
typedef struct OpenTTDIndustryLayoutHandle OpenTTDIndustryLayoutHandle;
typedef struct OpenTTDIndustryCargoLists { uint8_t produced[16], accepted[16]; } OpenTTDIndustryCargoLists;
typedef struct OpenTTDIndustryLayoutTile { int16_t x, y; uint16_t gfx; } OpenTTDIndustryLayoutTile;
typedef struct OpenTTDIndustryConstructionRequest {
	const OpenTTDIndustryLayoutHandle *layout;
	const OpenTTDTownHandle *town;
	size_t layout_index;
	uint32_t tile, size_x, size_y;
	uint16_t random_bits;
	uint8_t type, founder;
} OpenTTDIndustryConstructionRequest;
typedef struct OpenTTDIndustryConstructionServices OpenTTDIndustryConstructionServices;
void openttd_rust_industry_farm(const Industry *industry, const OpenTTDIndustryServices *services);
void openttd_rust_industry_recompute(Industry *industry);
void openttd_rust_industry_build_type_reset(OpenTTDIndustryBuildFields *fields);
/** Native stack cost operations consumed by industry policy. */
#ifdef __cplusplus
typedef class CommandCost OpenTTDIndustryCost;
#else
typedef struct CommandCost OpenTTDIndustryCost;
#endif
typedef struct OpenTTDIndustryCostServices OpenTTDIndustryCostServices;
typedef struct OpenTTDIndustryTilePolicyServices OpenTTDIndustryTilePolicyServices;
uint8_t openttd_rust_industry_set_flags_command_abi(uint16_t id, uint16_t flags, uint8_t value, const OpenTTDSharedServices *);
extern "C++" inline bool openttd_rust_industry_set_flags_command(uint16_t a0, uint16_t a1, uint8_t a2, const OpenTTDSharedServices *a3) { return openttd_rust_industry_set_flags_command_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_industry_set_production_command_abi(uint16_t id, uint16_t flags, uint8_t level, bool show_news, OpenTTDByteSpan custom_news, const OpenTTDSharedServices *, const OpenTTDIndustryServices *);
extern "C++" inline bool openttd_rust_industry_set_production_command(uint16_t a0, uint16_t a1, uint8_t a2, bool a3, OpenTTDByteSpan a4, const OpenTTDSharedServices *a5, const OpenTTDIndustryServices *a6) { return openttd_rust_industry_set_production_command_abi(a0, a1, a2, a3, a4, a5, a6) != 0; }
uint8_t openttd_rust_industry_set_exclusivity_command_abi(uint16_t id, uint16_t flags, uint8_t company, bool consumer, const OpenTTDSharedServices *);
extern "C++" inline bool openttd_rust_industry_set_exclusivity_command(uint16_t a0, uint16_t a1, uint8_t a2, bool a3, const OpenTTDSharedServices *a4) { return openttd_rust_industry_set_exclusivity_command_abi(a0, a1, a2, a3, a4) != 0; }
uint8_t openttd_rust_industry_set_text_command_abi(uint16_t id, uint16_t flags, OpenTTDByteSpan text, const OpenTTDSharedServices *);
extern "C++" inline bool openttd_rust_industry_set_text_command(uint16_t a0, uint16_t a1, OpenTTDByteSpan a2, const OpenTTDSharedServices *a3) { return openttd_rust_industry_set_text_command_abi(a0, a1, a2, a3) != 0; }
void openttd_rust_industry_build_reset(OpenTTDIndustryBuilder *builder, const OpenTTDIndustryServices *services);
void openttd_rust_industry_trim(Industry *industry);
struct OpenTTDIndustrySpecHandle;
void openttd_rust_industry_production_callback(Industry *industry, int reason, const OpenTTDIndustryServices *services);
/** Consumed immutable tile acceptance properties, not a live industry view. */
typedef struct OpenTTDIndustryTileAcceptance {
	uint8_t cargo[16];
	int8_t amount[16];
	bool accepts_all, accepts_callback, amount_callback;
} OpenTTDIndustryTileAcceptance;
typedef struct OpenTTDIndustryTileServices OpenTTDIndustryTileServices;
void openttd_rust_industry_tile_acceptance(uint32_t tile, uint32_t *acceptance, uint64_t *always_accepted, const OpenTTDIndustryTileServices *);
/** Industry-owned scratch value, matching the actual shared cleared-object entry. */
typedef struct OpenTTDIndustryConflictKinds { uint8_t kinds[3]; } OpenTTDIndustryConflictKinds;
typedef struct OpenTTDIndustryTransactionServices OpenTTDIndustryTransactionServices;
/** Stack-only immutable service context; no live owner observation. */
typedef struct OpenTTDIndustryTransactionContext {
	OpenTTDIndustryMap map;
	OpenTTDIndustryBuilder *builder;
	const OpenTTDIndustryServices *production;
	const OpenTTDIndustryGenerationServices *generation;
	const OpenTTDIndustryConstructionServices *construction;
	const OpenTTDIndustryTileServices *tiles;
	const OpenTTDCommandServices *command_checks;
	const OpenTTDIndustryCostServices *costs;
	const OpenTTDIndustryTransactionServices *transaction;
} OpenTTDIndustryTransactionContext;
void openttd_rust_industry_build(OpenTTDIndustryCost *, uint32_t tile, uint8_t type, uint16_t flags, uint32_t first_layout, bool fund, uint32_t seed, const OpenTTDIndustryTransactionContext *);
void openttd_rust_industry_location_check(OpenTTDIndustryCost *, uint32_t tile, uint8_t type, size_t layout, uint32_t random, uint16_t bits, uint8_t founder, uint8_t creation, const OpenTTDIndustryTransactionContext *);
void openttd_rust_industry_shape_check(OpenTTDIndustryCost *, uint32_t tile, uint32_t current, const OpenTTDIndustryTileSpec *, uint8_t type, uint16_t gfx, size_t layout, uint16_t bits, uint8_t founder, uint8_t creation, const OpenTTDIndustryTransactionContext *);
#ifdef __cplusplus
}
#endif
#ifdef __cplusplus
const OpenTTDIndustryTileServices &GetIndustryTileServices() noexcept;
const OpenTTDIndustryTilePolicyServices &GetIndustryTilePolicyServices() noexcept;
const OpenTTDIndustryCostServices &GetIndustryCostServices() noexcept;
const OpenTTDIndustryGenerationServices &GetIndustryGenerationServices();
const OpenTTDIndustryConstructionServices &GetIndustryConstructionServices();
#endif
#endif
