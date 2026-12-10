/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_loading_ffi.h Canonical loading-state aliases. */
#ifndef RUST_NEWGRF_LOADING_FFI_H
#define RUST_NEWGRF_LOADING_FFI_H
#include "newgrf_global_ffi.h"
#include "station_definitions_ffi.h"
#include "newgrf_class_ffi.h"
#include "../newgrf_config.h"
#include "../road_type.h"
#include "byte_span_ffi.h"
struct SpriteGroup;
struct GRFFile;
struct GRFConfig;
class SpriteFile;
enum GrfLoadingStage : uint8_t;
enum GrfSpecFeature : uint8_t;
enum ChangeInfoResult : uint8_t;
class ByteReader;
struct OpenTTDByteReaderServices;
struct OpenTTDGrfProcessingState {
	GrfLoadingStage stage;
	SpriteID spriteid;
	SpriteFile *file;
	GRFFile *grffile;
	GRFConfig *grfconfig;
	uint32_t nfo_line;
	int32_t skip_sprites;
	std::array<const SpriteGroup *, 256> spritegroups;
};
extern "C" {
OpenTTDGrfProcessingState *openttd_rust_grf_execution();
void openttd_rust_grf_add_sets(uint8_t, uint32_t, uint32_t, uint32_t, uint32_t);
uint8_t openttd_rust_grf_has_sets_abi(uint8_t);
extern "C++" inline bool openttd_rust_grf_has_sets(uint8_t a0) { return openttd_rust_grf_has_sets_abi(a0) != 0; }
uint8_t openttd_rust_grf_has_set_abi(uint8_t, uint32_t);
extern "C++" inline bool openttd_rust_grf_has_set(uint8_t a0, uint32_t a1) { return openttd_rust_grf_has_set_abi(a0, a1) != 0; }
uint32_t openttd_rust_grf_set_sprite(uint8_t, uint32_t);
uint32_t openttd_rust_grf_set_size(uint8_t, uint32_t);
}
struct OpenTTDGrfBindingServices;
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
	const OpenTTDGrfBindingServices *bindings;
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
	void (*set_data)(GRFError *, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(set_data);
	void (*set_param_value)(GRFError *, size_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_param_value);

	uint8_t (*get_container_version)(const SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(get_container_version);
	size_t (*get_pos)(const SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(get_pos);
	void (*read_block)(SpriteFile *, uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(read_block);
	uint8_t (*read_byte)(SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(read_byte);
	uint32_t (*read_dword)(SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(read_dword);
	void (*read_grf_sprite_offsets)(SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(read_grf_sprite_offsets);
	uint16_t (*read_word)(SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(read_word);
	void (*seek_to)(SpriteFile *, size_t, int) noexcept OPENTTD_SERVICE_DEFAULT(seek_to);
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
	bool (*graphics_new)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(graphics_new);
	bool (*grf_comment)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_comment);
	bool (*grf_load_error)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_load_error);
	bool (*grf_sound)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_sound);
	bool (*load_font_glyph)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(load_font_glyph);
	bool (*new_sprite_set)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(new_sprite_set);
	bool (*object_change_info)(uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *) noexcept OPENTTD_SERVICE_DEFAULT(object_change_info);
	bool (*skip_act1)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(skip_act1);
	bool (*skip_act11)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(skip_act11);
	bool (*skip_act12)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(skip_act12);
	bool (*skip_act5)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(skip_act5);
	bool (*skip_act_a)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(skip_act_a);
	bool (*sound_effect_change_info)(uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *) noexcept OPENTTD_SERVICE_DEFAULT(sound_effect_change_info);
	bool (*sprite_replace)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(sprite_replace);
	bool (*static_grf_info)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(static_grf_info);

	void (*activate_shore)() noexcept OPENTTD_SERVICE_DEFAULT(activate_shore);
	void (*activate_tram_depot)() noexcept OPENTTD_SERVICE_DEFAULT(activate_tram_depot);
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
extern "C" {
void openttd_rust_grf_unsafe(const OpenTTDGrfLoadingServices *);
GRFError *openttd_rust_grf_disable(const OpenTTDGrfLoadingServices *, StringID, GRFConfig *);
void openttd_rust_grf_load(const OpenTTDGrfLoadingServices *, SpriteID, uint32_t);
void openttd_rust_grf_reset(const OpenTTDGrfLoadingServices *);
uint8_t openttd_rust_grf_reserved_sprite_abi(const OpenTTDGrfLoadingServices *, SpriteID, uint16_t);
extern "C++" inline bool openttd_rust_grf_reserved_sprite(const OpenTTDGrfLoadingServices *a0, SpriteID a1, uint16_t a2) { return openttd_rust_grf_reserved_sprite_abi(a0, a1, a2) != 0; }
void openttd_rust_grf_load_file(const OpenTTDGrfLoadingServices *, GRFConfig *, GrfLoadingStage, Subdirectory, void *);
uint8_t openttd_rust_grf_change_info_reserve(const OpenTTDGrfLoadingServices *, GrfSpecFeature, uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *);
uint8_t openttd_rust_grf_change_info_activation(const OpenTTDGrfLoadingServices *, GrfSpecFeature, uint32_t, uint32_t, int32_t, ByteReader *, ChangeInfoResult *);
}
const OpenTTDGrfLoadingServices &GetRustGrfLoadingServices() noexcept;
#endif
