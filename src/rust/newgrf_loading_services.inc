/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_loading_services.inc Typed native loading services. */
#include "newgrf_loading_table.h"
#include "newgrf_text_table.h"
#include "../newgrf/newgrf_internal.h"
#include "clock_ffi.h"
#include "engine_ffi.h"
#include "company_adapter.h"
#include "newgrf_act2_table.h"
#include "industry_definition_ffi.h"
#include "airport_definitions_ffi.h"
#include "type_registry_ffi.h"
#include "newgrf_global_ffi.h"
#include "generic_ffi.h"
#include "../string_func.h"
#include "services_newgrf.h"
#include "cargo_registry_ffi.h"
#include "environment_services.h"
#include "services_map.h"
#include "service_table_check.hpp"
#include "../video/video_driver.hpp"
/** Each parser catches exactly the DecodeSpecialSprite domain, retaining partial effects. */
static_assert(GLS_FILESCAN == 0 && GLS_SAFETYSCAN == 1 && GLS_LABELSCAN == 2 && GLS_INIT == 3 && GLS_RESERVE == 4 && GLS_ACTIVATION == 5);
static_assert(BASESET_DIR == 7 && NEWGRF_DIR == 8);
static_assert(GCS_UNKNOWN == 0 && GCS_DISABLED == 1 && GCS_NOT_FOUND == 2 && GCS_INITIALISED == 3 && GCS_ACTIVATED == 4);
/** LoadNewGRFFile's local std::optional<SpriteFile> fits the storage Rust keeps for it. */
static_assert(sizeof(std::optional<SpriteFile>) <= sizeof(TemporarySpriteFile) && alignof(std::optional<SpriteFile>) <= alignof(TemporarySpriteFile));
const OpenTTDGrfLoadingServices &GetRustGrfLoadingServices() noexcept
{
	static const OpenTTDGrfLoadingServices services{
		.action2 = &GetRustAction2Services(),
		.airport_classes = &AirportClass::GetServices(),
		.airports = &GetAirportDefinitionServices(),
		.cargo = &GetRustCargoRegistryServices(),
		.clocks = &GetRustClockServices(),
		.engine = &GetRustEngineLoadingServices(),
		.engines = &EngineServices(),
		.finance = &GetRustCompanyFinanceServices(),
		.generic = &GetRustGenericServices(),
		.global = &GetRustGlobalVariableServices(),
		.houses = &GetHouseDefinitionServices(),
		.industry = &GetIndustryDefinitionServices(),
		.object_classes = &ObjectClass::GetServices(),
		.roadstop_classes = &RoadStopClass::GetServices(),
		.station_classes = &StationClass::GetServices(),
		.stations = &GetStationDefinitionServices(),
		.text = &GetRustGrfTextServices(),
		.types = &GetRustTypeRegistryServices(),

		.dup_sprite = [](SpriteID old_spr, SpriteID new_spr) noexcept { DupSprite(old_spr, new_spr); },
		.get_container_version = [](const SpriteFile *f) noexcept { return f->GetContainerVersion(); },
		.get_grf_sprite_offset = [](uint32_t id) noexcept { return GetGRFSpriteOffset(id); },
		.get_pos = [](const SpriteFile *f) noexcept { return f->GetPos(); },
		.load_next_sprite = [](SpriteID load_index, SpriteFile *file, uint32_t file_sprite_id) noexcept { return LoadNextSprite(load_index, *file, file_sprite_id); },
		.read_block = [](SpriteFile *f, uint8_t *data, size_t size) noexcept { f->ReadBlock(data, size); },
		.read_byte = [](SpriteFile *f) noexcept { return f->ReadByte(); },
		.read_dword = [](SpriteFile *f) noexcept { return f->ReadDword(); },
		.read_grf_sprite_offsets = [](SpriteFile *f) noexcept { ReadGRFSpriteOffsets(*f); },
		.read_word = [](SpriteFile *f) noexcept { return f->ReadWord(); },
		.seek_to = [](SpriteFile *f, size_t pos, int mode) noexcept { f->SeekTo(pos, mode); },
		.set_unicode_glyph = [](FontSize size, char32_t key, SpriteID sprite) noexcept { SetUnicodeGlyph(size, key, sprite); },
		.skip_bytes = [](SpriteFile *f, size_t size) noexcept { f->SkipBytes(size); },
		.skip_sprite_data = [](SpriteFile *f, uint8_t type, uint16_t size) noexcept { return SkipSpriteData(*f, type, size); },

		.calc_grf_md5sum = [](const uint8_t *filename, size_t size, Subdirectory subdir, MD5Hash *md5sum) noexcept { return CalcGRFMD5Sum({reinterpret_cast<const char *>(filename), size}, subdir, *md5sum); },
		.close_temporary = [](TemporarySpriteFile *storage) noexcept { std::destroy_at(reinterpret_cast<std::optional<SpriteFile> *>(storage)); },
		.exists = [](const uint8_t *filename, size_t size, Subdirectory subdir) noexcept { return FioCheckFileExists({reinterpret_cast<const char *>(filename), size}, subdir); },
		.exit_game = RustExitGame,
		.game_loop_pause = []() noexcept { VideoDriver::GetInstance()->GameLoopPause(); },
		.open_cached = [](const uint8_t *filename, size_t size, Subdirectory subdir, bool palette_remap) noexcept { return &OpenCachedSpriteFile({reinterpret_cast<const char *>(filename), size}, subdir, palette_remap); },
		.open_temporary = [](const uint8_t *filename, size_t size, Subdirectory subdir, bool palette_remap, TemporarySpriteFile *storage) noexcept { return &**std::construct_at(reinterpret_cast<std::optional<SpriteFile> *>(storage), std::in_place, std::string_view{reinterpret_cast<const char *>(filename), size}, subdir, palette_remap); },
		.update_newgrf_scan_status = [](uint32_t num, const uint8_t *name, size_t size) noexcept { UpdateNewGRFScanStatus(num, std::string{reinterpret_cast<const char *>(name), size}); },
		.user_error = [](const uint8_t *data, size_t size) noexcept { UserError("{}", std::string_view{reinterpret_cast<const char *>(data), size}); },

		.display_opt = []() noexcept { return _display_opt; },
		.set_display_opt = [](uint8_t display_opt) noexcept { _display_opt = display_opt; },
		.set_tick_counter = RustSetTickCounter,

		.bind_objects_to_classes = []() noexcept { ObjectSpec::BindToClasses(); },
		.clean_spritegroups = []() noexcept { _spritegroup_pool.CleanPool(); },
		.finalise_badges = []() noexcept { FinaliseBadges(); },
		.industry_legend = []() noexcept { BuildIndustriesLegend(); },
		.initialize_sounds = []() noexcept { InitializeSoundPool(); },
		.linkstats_legend = []() noexcept { BuildLinkStatsLegend(); },
		.reset_badges = []() noexcept { ResetBadges(); },
		.reset_bridges = []() noexcept { ResetBridges(); },
		.reset_currencies = []() noexcept { ResetCurrencies(); },
		.reset_faces = []() noexcept { ResetFaces(); },
		.reset_objects = []() noexcept { ResetObjects(); },
		.set_object_entity_spec = [](ObjectSpec *spec) noexcept { _object_mngr.SetEntitySpec(std::move(*spec)); },
		.sort_industries = []() noexcept { SortIndustryTypes(); },
	};
	return services;
}
#include "abi-visit-OpenTTDAirportDefinitionServices.hpp"
#include "abi-visit-OpenTTDGrfLoadingServices.hpp"
#include "abi-visit-OpenTTDGrfTextServices.hpp"
#include "abi-visit-OpenTTDAction2Services.hpp"
#include "abi-visit-OpenTTDHouseDefinitionServices.hpp"
#include "abi-visit-OpenTTDStationClassServices.hpp"
#include "abi-visit-OpenTTDRoadStopClassServices.hpp"
#include "abi-visit-OpenTTDAirportClassServices.hpp"
#include "abi-visit-OpenTTDObjectClassServices.hpp"
bool CheckAbi_grf_loading()
{
	const auto &s = GetRustGrfLoadingServices();
	return AbiServicesComplete(GetRustAction2Services()) && AbiServicesComplete(s) && AbiServicesComplete(*s.text) && AbiServicesComplete(*s.houses) && AbiServicesComplete(*s.airports) && AbiServicesComplete(*s.station_classes) && AbiServicesComplete(*s.roadstop_classes) && AbiServicesComplete(*s.airport_classes) && AbiServicesComplete(*s.object_classes);
}
