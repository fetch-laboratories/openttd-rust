/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_loading_table.h The loader's table: the sprite files' and loader leaves Rust's loader calls; only the C++ that fills or calls it includes this header. */
#ifndef RUST_NEWGRF_LOADING_TABLE_H
#define RUST_NEWGRF_LOADING_TABLE_H
#include "newgrf_loading_ffi.h"
#include "../gfx_type.h"
struct ObjectSpec;
struct OpenTTDGrfTextServices;
struct OpenTTDHouseDefinitionServices;
struct OpenTTDEngineLoadingServices;
struct OpenTTDIndustryDefinitionServices;
struct OpenTTDAirportDefinitionServices;
struct OpenTTDTypeRegistryServices;
struct OpenTTDGenericServices;
struct OpenTTDCargoRegistryServices;
struct OpenTTDEngineServices;
struct OpenTTDAction2Services;
struct OpenTTDClockServices;
struct OpenTTDCompanyFinanceServices;
/** Storage for LoadNewGRFFile's local std::optional<SpriteFile>, which only the leaves open_temporary and close_temporary touch. */
struct alignas(16) TemporarySpriteFile {
	std::byte storage[1024];
};
struct OpenTTDGrfLoadingServices {
	const OpenTTDAction2Services *action2;
	const OpenTTDAirportClassServices *airport_classes;
	const OpenTTDAirportDefinitionServices *airports;
	const OpenTTDCargoRegistryServices *cargo;
	const OpenTTDClockServices *clocks;
	const OpenTTDEngineLoadingServices *engine;
	const OpenTTDEngineServices *engines;
	const OpenTTDCompanyFinanceServices *finance;
	const OpenTTDGenericServices *generic;
	const OpenTTDGlobalVariableServices *global;
	const OpenTTDHouseDefinitionServices *houses;
	const OpenTTDIndustryDefinitionServices *industry;
	const OpenTTDObjectClassServices *object_classes;
	const OpenTTDRoadStopClassServices *roadstop_classes;
	const OpenTTDStationClassServices *station_classes;
	const OpenTTDStationDefinitionServices *stations;
	const OpenTTDGrfTextServices *text;
	const OpenTTDTypeRegistryServices *types;

	void (*dup_sprite)(SpriteID, SpriteID) noexcept OPENTTD_SERVICE_DEFAULT(dup_sprite);
	uint8_t (*get_container_version)(const SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(get_container_version);
	size_t (*get_grf_sprite_offset)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_grf_sprite_offset);
	size_t (*get_pos)(const SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(get_pos);
	bool (*load_next_sprite)(SpriteID, SpriteFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(load_next_sprite);
	void (*read_block)(SpriteFile *, uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(read_block);
	uint8_t (*read_byte)(SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(read_byte);
	uint32_t (*read_dword)(SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(read_dword);
	void (*read_grf_sprite_offsets)(SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(read_grf_sprite_offsets);
	uint16_t (*read_word)(SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(read_word);
	void (*seek_to)(SpriteFile *, size_t, int) noexcept OPENTTD_SERVICE_DEFAULT(seek_to);
	void (*set_unicode_glyph)(FontSize, char32_t, SpriteID) noexcept OPENTTD_SERVICE_DEFAULT(set_unicode_glyph);
	void (*skip_bytes)(SpriteFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(skip_bytes);
	bool (*skip_sprite_data)(SpriteFile *, uint8_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(skip_sprite_data);

	bool (*calc_grf_md5sum)(const uint8_t *, size_t, Subdirectory, MD5Hash *) noexcept OPENTTD_SERVICE_DEFAULT(calc_grf_md5sum);
	void (*close_temporary)(TemporarySpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(close_temporary);
	bool (*exists)(const uint8_t *, size_t, Subdirectory) noexcept OPENTTD_SERVICE_DEFAULT(exists);
	bool (*exit_game)() noexcept OPENTTD_SERVICE_DEFAULT(exit_game);
	void (*game_loop_pause)() noexcept OPENTTD_SERVICE_DEFAULT(game_loop_pause);
	SpriteFile *(*open_cached)(const uint8_t *, size_t, Subdirectory, bool) noexcept OPENTTD_SERVICE_DEFAULT(open_cached);
	SpriteFile *(*open_temporary)(const uint8_t *, size_t, Subdirectory, bool, TemporarySpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(open_temporary);
	void (*update_newgrf_scan_status)(uint32_t, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(update_newgrf_scan_status);
	void (*user_error)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(user_error);

	uint8_t (*display_opt)() noexcept OPENTTD_SERVICE_DEFAULT(display_opt);
	void (*set_display_opt)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_display_opt);
	void (*set_tick_counter)(uint64_t) noexcept OPENTTD_SERVICE_DEFAULT(set_tick_counter);

	void (*bind_objects_to_classes)() noexcept OPENTTD_SERVICE_DEFAULT(bind_objects_to_classes);
	void (*clean_spritegroups)() noexcept OPENTTD_SERVICE_DEFAULT(clean_spritegroups);
	void (*finalise_badges)() noexcept OPENTTD_SERVICE_DEFAULT(finalise_badges);
	void (*industry_legend)() noexcept OPENTTD_SERVICE_DEFAULT(industry_legend);
	void (*initialize_sounds)() noexcept OPENTTD_SERVICE_DEFAULT(initialize_sounds);
	void (*linkstats_legend)() noexcept OPENTTD_SERVICE_DEFAULT(linkstats_legend);
	void (*reset_badges)() noexcept OPENTTD_SERVICE_DEFAULT(reset_badges);
	void (*reset_bridges)() noexcept OPENTTD_SERVICE_DEFAULT(reset_bridges);
	void (*reset_currencies)() noexcept OPENTTD_SERVICE_DEFAULT(reset_currencies);
	void (*reset_faces)() noexcept OPENTTD_SERVICE_DEFAULT(reset_faces);
	void (*reset_objects)() noexcept OPENTTD_SERVICE_DEFAULT(reset_objects);
	void (*set_object_entity_spec)(ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(set_object_entity_spec);
	void (*sort_industries)() noexcept OPENTTD_SERVICE_DEFAULT(sort_industries);
};

#endif
