/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_loading_table.h The loader's table: the sprite files' and loader leaves Rust's loader calls; only the C++ that fills or calls it includes this header. */
#ifndef RUST_NEWGRF_LOADING_TABLE_H
#define RUST_NEWGRF_LOADING_TABLE_H
#include "newgrf_loading_ffi.h"
#include "../gfx_type.h"
struct OpenTTDObjectServices;
struct OpenTTDGrfTextServices;
struct OpenTTDHouseDefinitionServices;
struct OpenTTDStationDefinitionServices;
struct OpenTTDEngineLoadingServices;
struct OpenTTDIndustryDefinitionServices;
struct OpenTTDAirportDefinitionServices;
struct OpenTTDTypeRegistryServices;
struct OpenTTDGenericServices;
struct OpenTTDEngineServices;
struct OpenTTDClockServices;
struct OpenTTDCompanyFinanceServices;
/** Storage for LoadNewGRFFile's local std::optional<SpriteFile>, which only the leaves open_temporary and close_temporary touch. */
struct alignas(16) TemporarySpriteFile {
	std::byte storage[1024];
};
struct OpenTTDGrfLoadingServices {
	const OpenTTDAirportDefinitionServices *airports;
	const OpenTTDClockServices *clocks;
	const OpenTTDEngineLoadingServices *engine;
	const OpenTTDEngineServices *engines;
	const OpenTTDCompanyFinanceServices *finance;
	const OpenTTDGenericServices *generic;
	const OpenTTDGlobalVariableServices *global;
	const OpenTTDHouseDefinitionServices *houses;
	const OpenTTDIndustryDefinitionServices *industry;
	const OpenTTDObjectServices *objects;
	const OpenTTDStationDefinitionServices *stations;
	const OpenTTDGrfTextServices *text;
	const OpenTTDTypeRegistryServices *types;

	void (*dup_sprite)(SpriteID, SpriteID) noexcept OPENTTD_SERVICE_DEFAULT(dup_sprite);
	uint8_t (*get_container_version)(const SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(get_container_version);
	size_t (*get_grf_sprite_offset)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_grf_sprite_offset);
	bool (*load_next_sprite)(SpriteID, SpriteFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(load_next_sprite);
	void (*read_grf_sprite_offsets)(SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(read_grf_sprite_offsets);
	void (*set_unicode_glyph)(FontSize, char32_t, SpriteID) noexcept OPENTTD_SERVICE_DEFAULT(set_unicode_glyph);
	bool (*skip_sprite_data)(SpriteFile *, uint8_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(skip_sprite_data);

	bool (*calc_grf_md5sum)(const uint8_t *, size_t, Subdirectory, MD5Hash *) noexcept OPENTTD_SERVICE_DEFAULT(calc_grf_md5sum);
	void (*close_temporary)(TemporarySpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(close_temporary);
	void (*game_loop_pause)() noexcept OPENTTD_SERVICE_DEFAULT(game_loop_pause);
	SpriteFile *(*open_cached)(const uint8_t *, size_t, Subdirectory, bool) noexcept OPENTTD_SERVICE_DEFAULT(open_cached);
	SpriteFile *(*open_temporary)(const uint8_t *, size_t, Subdirectory, bool, TemporarySpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(open_temporary);
	void (*update_newgrf_scan_status)(uint32_t, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(update_newgrf_scan_status);
	void (*user_error)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(user_error);

	uint8_t (*display_opt)() noexcept OPENTTD_SERVICE_DEFAULT(display_opt);
	void (*set_display_opt)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_display_opt);
	void (*set_tick_counter)(uint64_t) noexcept OPENTTD_SERVICE_DEFAULT(set_tick_counter);

	void (*add_badge_classes_to_configuration)() noexcept OPENTTD_SERVICE_DEFAULT(add_badge_classes_to_configuration);
	void (*industry_legend)() noexcept OPENTTD_SERVICE_DEFAULT(industry_legend);
	void (*linkstats_legend)() noexcept OPENTTD_SERVICE_DEFAULT(linkstats_legend);
	void (*reset_currencies)() noexcept OPENTTD_SERVICE_DEFAULT(reset_currencies);
	void (*snd_copy_to_pool)() noexcept OPENTTD_SERVICE_DEFAULT(snd_copy_to_pool);
	void (*sort_industries)() noexcept OPENTTD_SERVICE_DEFAULT(sort_industries);
};

#endif
