/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_loading_table.h The loader's table: the configs', errors', sprite files' and loader leaves Rust's loader calls; only the C++ that fills or calls it includes this header. */
#ifndef RUST_NEWGRF_LOADING_TABLE_H
#define RUST_NEWGRF_LOADING_TABLE_H
#include "newgrf_loading_ffi.h"
#include "../gfx_type.h"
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
	const OpenTTDByteReaderServices *reads;
	const OpenTTDRoadStopClassServices *roadstop_classes;
	const OpenTTDStationClassServices *station_classes;
	const OpenTTDStationDefinitionServices *stations;
	const OpenTTDGrfTextServices *text;
	const OpenTTDTypeRegistryServices *types;

	const std::string *(*filename)(const GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(filename);
	uint8_t (*flags)(const GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(flags);
	OpenTTDByteSpan (*get_name)(const GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(get_name);
	uint32_t (*grfid)(const GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(grfid);
	GRFTextWrapper *(*info)(GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(info);
	OpenTTDByteSpan (*md5sum)(const GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(md5sum);
	GRFTextWrapper *(*name)(GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(name);
	void (*set_flag)(GRFConfig *, GRFConfigFlag, bool) noexcept OPENTTD_SERVICE_DEFAULT(set_flag);
	void (*set_grfid)(GRFConfig *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_grfid);
	void (*set_status)(GRFConfig *, GRFStatus) noexcept OPENTTD_SERVICE_DEFAULT(set_status);
	GRFStatus (*status)(const GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(status);
	uint32_t (*version)(const GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(version);

	void (*clear_errors)(GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(clear_errors);
	GRFError *(*errors_emplace_back)(GRFConfig *, StringID, uint32_t, StringID) noexcept OPENTTD_SERVICE_DEFAULT(errors_emplace_back);
	GRFError *(*errors_find)(GRFConfig *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(errors_find);
	size_t (*param_value_size)(const GRFError *) noexcept OPENTTD_SERVICE_DEFAULT(param_value_size);
	void (*set_custom_message)(GRFError *, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(set_custom_message);
	void (*set_data)(GRFError *, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(set_data);
	void (*set_message)(GRFError *, StringID) noexcept OPENTTD_SERVICE_DEFAULT(set_message);
	void (*set_param_value)(GRFError *, size_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_param_value);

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

	void (*add_grf_text_to_list)(GRFTextWrapper *, uint8_t, uint32_t, bool, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(add_grf_text_to_list);
	GRFConfig *(*config_at)(size_t) noexcept OPENTTD_SERVICE_DEFAULT(config_at);
	bool (*exists)(const std::string *, Subdirectory) noexcept OPENTTD_SERVICE_DEFAULT(exists);
	GRFFile *(*get_file_by_filename)(const std::string *) noexcept OPENTTD_SERVICE_DEFAULT(get_file_by_filename);
	void (*grf_files_clear)() noexcept OPENTTD_SERVICE_DEFAULT(grf_files_clear);
	void (*grf_files_reserve)(size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_files_reserve);
	size_t (*grfconfig_size)() noexcept OPENTTD_SERVICE_DEFAULT(grfconfig_size);
	void (*init_file)(const GRFConfig *) noexcept OPENTTD_SERVICE_DEFAULT(init_file);
	SpriteFile *(*open_cached)(const std::string *, Subdirectory, bool) noexcept OPENTTD_SERVICE_DEFAULT(open_cached);
	SpriteFile *(*open_temporary)(const std::string *, Subdirectory, bool, void *) noexcept OPENTTD_SERVICE_DEFAULT(open_temporary);
	OpenTTDByteSpan (*std_string_view)(const std::string *) noexcept OPENTTD_SERVICE_DEFAULT(std_string_view);
	void (*user_error)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(user_error);

	uint8_t (*display_opt)() noexcept OPENTTD_SERVICE_DEFAULT(display_opt);
	void (*set_display_opt)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_display_opt);
	void (*set_tick_counter)(uint64_t) noexcept OPENTTD_SERVICE_DEFAULT(set_tick_counter);

	bool (*badge_change_info)(uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *) noexcept OPENTTD_SERVICE_DEFAULT(badge_change_info);
	bool (*bridge_change_info)(uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *) noexcept OPENTTD_SERVICE_DEFAULT(bridge_change_info);
	bool (*canal_change_info)(uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *) noexcept OPENTTD_SERVICE_DEFAULT(canal_change_info);
	bool (*cargo_reserve_info)(uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *) noexcept OPENTTD_SERVICE_DEFAULT(cargo_reserve_info);
	bool (*global_var_change_info)(uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *) noexcept OPENTTD_SERVICE_DEFAULT(global_var_change_info);
	bool (*global_var_reserve_info)(uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *) noexcept OPENTTD_SERVICE_DEFAULT(global_var_reserve_info);
	bool (*object_change_info)(uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *) noexcept OPENTTD_SERVICE_DEFAULT(object_change_info);
	bool (*sound_effect_change_info)(uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *) noexcept OPENTTD_SERVICE_DEFAULT(sound_effect_change_info);
	bool (*static_grf_info)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(static_grf_info);

	void (*clean_spritegroups)() noexcept OPENTTD_SERVICE_DEFAULT(clean_spritegroups);
	void (*finalise_badges)() noexcept OPENTTD_SERVICE_DEFAULT(finalise_badges);
	void (*finalise_canals)() noexcept OPENTTD_SERVICE_DEFAULT(finalise_canals);
	void (*finalise_objects)() noexcept OPENTTD_SERVICE_DEFAULT(finalise_objects);
	void (*finalise_prices)() noexcept OPENTTD_SERVICE_DEFAULT(finalise_prices);
	void (*finalise_strings)() noexcept OPENTTD_SERVICE_DEFAULT(finalise_strings);
	void (*industry_legend)() noexcept OPENTTD_SERVICE_DEFAULT(industry_legend);
	void (*initialize_sounds)() noexcept OPENTTD_SERVICE_DEFAULT(initialize_sounds);
	void (*linkstats_legend)() noexcept OPENTTD_SERVICE_DEFAULT(linkstats_legend);
	void (*reset_badges)() noexcept OPENTTD_SERVICE_DEFAULT(reset_badges);
	void (*reset_bridges)() noexcept OPENTTD_SERVICE_DEFAULT(reset_bridges);
	void (*reset_currencies)() noexcept OPENTTD_SERVICE_DEFAULT(reset_currencies);
	void (*reset_faces)() noexcept OPENTTD_SERVICE_DEFAULT(reset_faces);
	void (*reset_objects)() noexcept OPENTTD_SERVICE_DEFAULT(reset_objects);
	void (*reset_prices)() noexcept OPENTTD_SERVICE_DEFAULT(reset_prices);
	void (*reset_water_features)() noexcept OPENTTD_SERVICE_DEFAULT(reset_water_features);
	void (*sort_industries)() noexcept OPENTTD_SERVICE_DEFAULT(sort_industries);
};

#endif
