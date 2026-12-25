/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_loading_table.h The loader's table: the loader leaves Rust's loader calls; only the C++ that fills or calls it includes this header. */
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
struct OpenTTDTypeRegistryServices;
struct OpenTTDGenericServices;
struct OpenTTDEngineServices;
struct OpenTTDClockServices;
struct OpenTTDCompanyFinanceServices;
struct OpenTTDGrfLoadingServices {
	const OpenTTDClockServices *clocks;
	const OpenTTDEngineLoadingServices *engine;
	const OpenTTDEngineServices *engines;
	const OpenTTDCompanyFinanceServices *finance;
	const OpenTTDGenericServices *generic;
	const OpenTTDHouseDefinitionServices *houses;
	const OpenTTDIndustryDefinitionServices *industry;
	const OpenTTDObjectServices *objects;
	const OpenTTDStationDefinitionServices *stations;
	const OpenTTDGrfTextServices *text;
	const OpenTTDTypeRegistryServices *types;

	void (*set_unicode_glyph)(FontSize, char32_t, SpriteID) noexcept OPENTTD_SERVICE_DEFAULT(set_unicode_glyph);

	void (*game_loop_pause)() noexcept OPENTTD_SERVICE_DEFAULT(game_loop_pause);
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
