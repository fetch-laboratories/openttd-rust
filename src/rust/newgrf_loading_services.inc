/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_loading_services.inc Typed native loading services. */
#include "newgrf_loading_ffi.h"
#include "grf_bindings_table.h"
#include "newgrf_text_table.h"
#include "newgrf_bytereader_services.h"
#include "clock_ffi.h"
#include "engine_ffi.h"
#include "company_adapter.h"
#include "newgrf_act2_ffi.h"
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
/** Each parser catches exactly the DecodeSpecialSprite domain, retaining partial effects. */
static_assert(GLS_FILESCAN == 0 && GLS_SAFETYSCAN == 1 && GLS_LABELSCAN == 2 && GLS_INIT == 3 && GLS_RESERVE == 4 && GLS_ACTIVATION == 5);
static_assert(BASESET_DIR == 7 && NEWGRF_DIR == 8);
static_assert(GCS_UNKNOWN == 0 && GCS_DISABLED == 1 && GCS_NOT_FOUND == 2 && GCS_INITIALISED == 3 && GCS_ACTIVATED == 4);
template <void (*Parser)(ByteReader &)>
static bool ParseGrfAction(const uint8_t *data, size_t size) noexcept
{
	ByteReader reader(data, size);
	try { Parser(reader); return true; } catch (...) { return false; }
}
/** An unported GrfChangeInfoHandler member, which returns false where it threw. */
template <ChangeInfoResult (*Handler)(uint, uint, int, ByteReader &)>
static bool ChangeInfoLeaf(uint32_t first, uint32_t last, int32_t prop, ByteReader *buf, ChangeInfoResult *result) noexcept
{
	try { *result = Handler(first, last, prop, *buf); return true; } catch (...) { return false; }
}
const OpenTTDGrfLoadingServices &GetRustGrfLoadingServices() noexcept
{
	static const OpenTTDGrfLoadingServices services{
		.action2 = &GetRustAction2Services(),
		.airport_classes = &AirportClass::GetServices(),
		.airports = &GetAirportDefinitionServices(),
		.bindings = &GetRustGrfBindingServices(),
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
		.reads = &GetRustByteReaderServices(),
		.roadstop_classes = &RoadStopClass::GetServices(),
		.station_classes = &StationClass::GetServices(),
		.stations = &GetStationDefinitionServices(),
		.text = &GetRustGrfTextServices(),
		.types = &GetRustTypeRegistryServices(),

		.filename = [](const GRFConfig *c) noexcept { return &c->filename; },
		.flags = [](const GRFConfig *c) noexcept { return c->flags.base(); },
		.get_name = [](const GRFConfig *c) noexcept { std::string_view name = c->GetNameView(); return OpenTTDByteSpan{reinterpret_cast<const uint8_t *>(name.data()), name.size()}; },
		.grfid = [](const GRFConfig *c) noexcept { return c->ident.grfid; },
		.info = [](GRFConfig *c) noexcept { return &c->info; },
		.md5sum = [](const GRFConfig *c) noexcept -> OpenTTDByteSpan { return {c->ident.md5sum.data(), c->ident.md5sum.size()}; },
		.name = [](GRFConfig *c) noexcept { return &c->name; },
		.set_flag = [](GRFConfig *c, GRFConfigFlag flag, bool set) noexcept { c->flags.Set(flag, set); },
		.set_grfid = [](GRFConfig *c, uint32_t grfid) noexcept { c->ident.grfid = grfid; },
		.set_status = [](GRFConfig *c, GRFStatus status) noexcept { c->status = status; },
		.status = [](const GRFConfig *c) noexcept { return c->status; },
		.version = [](const GRFConfig *c) noexcept { return c->version; },

		.clear_errors = [](GRFConfig *c) noexcept { c->errors.clear(); },
		.errors_emplace_back = [](GRFConfig *c, StringID severity, uint32_t nfo_line, StringID message) noexcept { return &c->errors.emplace_back(severity, nfo_line, message); },
		.errors_find = [](GRFConfig *c, uint32_t nfo_line) noexcept -> GRFError * { auto it = std::ranges::find(c->errors, nfo_line, &GRFError::nfo_line); return it == std::end(c->errors) ? nullptr : &*it; },
		.set_data = [](GRFError *error, const uint8_t *data, size_t size) noexcept { error->data.assign(reinterpret_cast<const char *>(data), size); },
		.set_param_value = [](GRFError *error, size_t index, uint32_t value) noexcept { error->param_value[index] = value; },

		.get_container_version = [](const SpriteFile *f) noexcept { return f->GetContainerVersion(); },
		.get_pos = [](const SpriteFile *f) noexcept { return f->GetPos(); },
		.read_block = [](SpriteFile *f, uint8_t *data, size_t size) noexcept { f->ReadBlock(data, size); },
		.read_byte = [](SpriteFile *f) noexcept { return f->ReadByte(); },
		.read_dword = [](SpriteFile *f) noexcept { return f->ReadDword(); },
		.read_grf_sprite_offsets = [](SpriteFile *f) noexcept { ReadGRFSpriteOffsets(*f); },
		.read_word = [](SpriteFile *f) noexcept { return f->ReadWord(); },
		.seek_to = [](SpriteFile *f, size_t pos, int mode) noexcept { f->SeekTo(pos, mode); },
		.skip_bytes = [](SpriteFile *f, size_t size) noexcept { f->SkipBytes(size); },
		.skip_sprite_data = [](SpriteFile *f, uint8_t type, uint16_t size) noexcept { return SkipSpriteData(*f, type, size); },

		.add_grf_text_to_list = [](GRFTextWrapper *list, uint8_t langid, uint32_t grfid, bool allow_newlines, const uint8_t *data, size_t size) noexcept { AddGRFTextToList(*list, langid, grfid, allow_newlines, {reinterpret_cast<const char *>(data), size}); },
		.config_at = [](size_t i) noexcept { return i < _grfconfig.size() ? _grfconfig[i].get() : nullptr; },
		.exists = [](const std::string *filename, Subdirectory subdir) noexcept { return FioCheckFileExists(*filename, subdir); },
		.get_file_by_filename = [](const std::string *filename) noexcept { return GetFileByFilename(*filename); },
		.grf_files_clear = []() noexcept { _grf_files.clear(); },
		.grf_files_reserve = [](size_t size) noexcept { _grf_files.reserve(size); },
		.grfconfig_size = []() noexcept { return _grfconfig.size(); },
		.init_file = [](const GRFConfig *c) noexcept { InitNewGRFFile(*c); },
		.open_cached = [](const std::string *filename, Subdirectory subdir, bool palette_remap) noexcept { return &OpenCachedSpriteFile(*filename, subdir, palette_remap); },
		.open_temporary = [](const std::string *filename, Subdirectory subdir, bool palette_remap, void *temporary) noexcept { return &static_cast<std::optional<SpriteFile> *>(temporary)->emplace(*filename, subdir, palette_remap); },
		.std_string_view = [](const std::string *string) noexcept { return OpenTTDByteSpan{reinterpret_cast<const uint8_t *>(string->data()), string->size()}; },
		.user_error = [](const uint8_t *data, size_t size) noexcept { UserError("{}", std::string_view{reinterpret_cast<const char *>(data), size}); },

		.display_opt = []() noexcept { return _display_opt; },
		.set_display_opt = [](uint8_t display_opt) noexcept { _display_opt = display_opt; },
		.set_tick_counter = RustSetTickCounter,

		.badge_change_info = ChangeInfoLeaf<&GrfChangeInfoHandler<GSF_BADGES>::Activation>,
		.bridge_change_info = ChangeInfoLeaf<&GrfChangeInfoHandler<GSF_BRIDGES>::Activation>,
		.canal_change_info = ChangeInfoLeaf<&GrfChangeInfoHandler<GSF_CANALS>::Activation>,
		.cargo_reserve_info = ChangeInfoLeaf<&GrfChangeInfoHandler<GSF_CARGOES>::Reserve>,
		.global_var_change_info = ChangeInfoLeaf<&GrfChangeInfoHandler<GSF_GLOBALVAR>::Activation>,
		.global_var_reserve_info = ChangeInfoLeaf<&GrfChangeInfoHandler<GSF_GLOBALVAR>::Reserve>,
		.graphics_new = ParseGrfAction<&GrfActionHandler<0x05>::Activation>,
		.grf_comment = ParseGrfAction<&GrfActionHandler<0x0C>::Init>,
		.grf_load_error = ParseGrfAction<&GrfActionHandler<0x0B>::Init>,
		.grf_sound = ParseGrfAction<&GrfActionHandler<0x11>::Init>,
		.load_font_glyph = ParseGrfAction<&GrfActionHandler<0x12>::Activation>,
		.new_sprite_set = ParseGrfAction<&GrfActionHandler<0x01>::Activation>,
		.object_change_info = ChangeInfoLeaf<&GrfChangeInfoHandler<GSF_OBJECTS>::Activation>,
		.skip_act1 = ParseGrfAction<&GrfActionHandler<0x01>::FileScan>,
		.skip_act11 = ParseGrfAction<&GrfActionHandler<0x11>::FileScan>,
		.skip_act12 = ParseGrfAction<&GrfActionHandler<0x12>::FileScan>,
		.skip_act5 = ParseGrfAction<&GrfActionHandler<0x05>::FileScan>,
		.skip_act_a = ParseGrfAction<&GrfActionHandler<0x0A>::FileScan>,
		.sound_effect_change_info = ChangeInfoLeaf<&GrfChangeInfoHandler<GSF_SOUNDFX>::Activation>,
		.sprite_replace = ParseGrfAction<&GrfActionHandler<0x0A>::Activation>,
		.static_grf_info = ParseGrfAction<&GrfActionHandler<0x14>::FileScan>,

		.activate_shore = []() noexcept { ActivateOldShore(); },
		.activate_tram_depot = []() noexcept { ActivateOldTramDepot(); },
		.clean_spritegroups = []() noexcept { _spritegroup_pool.CleanPool(); },
		.finalise_badges = []() noexcept { FinaliseBadges(); },
		.finalise_canals = []() noexcept { FinaliseCanals(); },
		.finalise_objects = []() noexcept { FinaliseObjectsArray(); },
		.finalise_prices = []() noexcept { FinalisePriceBaseMultipliers(); },
		.finalise_strings = []() noexcept { FinaliseStringMapping(); },
		.industry_legend = []() noexcept { BuildIndustriesLegend(); },
		.initialize_sounds = []() noexcept { InitializeSoundPool(); },
		.linkstats_legend = []() noexcept { BuildLinkStatsLegend(); },
		.reset_badges = []() noexcept { ResetBadges(); },
		.reset_bridges = []() noexcept { ResetBridges(); },
		.reset_currencies = []() noexcept { ResetCurrencies(); },
		.reset_faces = []() noexcept { ResetFaces(); },
		.reset_objects = []() noexcept { ResetObjects(); },
		.reset_prices = []() noexcept { ResetPriceBaseMultipliers(); },
		.reset_water_features = []() noexcept { _water_feature.fill({}); },
		.sort_industries = []() noexcept { SortIndustryTypes(); },
	};
	return services;
}
#include "abi-visit-OpenTTDAirportDefinitionServices.hpp"
#include "abi-visit-OpenTTDGrfBindingServices.hpp"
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
	return AbiServicesComplete(GetRustAction2Services()) && AbiServicesComplete(s) && AbiServicesComplete(*s.bindings) && AbiServicesComplete(*s.text) && AbiServicesComplete(*s.houses) && AbiServicesComplete(*s.airports) && AbiServicesComplete(*s.station_classes) && AbiServicesComplete(*s.roadstop_classes) && AbiServicesComplete(*s.airport_classes) && AbiServicesComplete(*s.object_classes);
}
