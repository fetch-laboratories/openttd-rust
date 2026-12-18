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
struct OpenTTDGrfLoadingServices;
extern "C" {
void openttd_rust_grf_load(const OpenTTDGrfLoadingServices *, SpriteID, uint32_t);
void openttd_rust_grf_reset(const OpenTTDGrfLoadingServices *);
void openttd_rust_grf_load_file(const OpenTTDGrfLoadingServices *, GRFConfig *, GrfLoadingStage, Subdirectory, bool);
uint8_t openttd_rust_fill_grf_details(const OpenTTDGrfLoadingServices *, GRFConfig *, bool, Subdirectory);
uint8_t openttd_rust_grf_scanner_add_file(const OpenTTDGrfLoadingServices *, OpenTTDByteSpan, uint32_t *);
void openttd_rust_grf_config_set_suitable_palette(const struct OpenTTDSharedServices *, GRFConfig *);
void openttd_rust_update_newgrf_config_palette(const struct OpenTTDSharedServices *);
uint8_t openttd_rust_grf_change_info_reserve(const OpenTTDGrfLoadingServices *, GrfSpecFeature, uint32_t, uint32_t, int32_t, const uint8_t *, size_t, ChangeInfoResult *, size_t *);
uint8_t openttd_rust_grf_change_info_activation(const OpenTTDGrfLoadingServices *, GrfSpecFeature, uint32_t, uint32_t, int32_t, const uint8_t *, size_t, ChangeInfoResult *, size_t *);
}
const OpenTTDGrfLoadingServices &GetRustGrfLoadingServices() noexcept;
#endif
