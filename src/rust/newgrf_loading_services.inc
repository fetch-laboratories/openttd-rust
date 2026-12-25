/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_loading_services.inc Typed native loading services. */
#include "newgrf_loading_table.h"
#include "newgrf_text_table.h"
#include "../newgrf/newgrf_internal.h"
#include "clock_ffi.h"
#include "engine_ffi.h"
#include "company_adapter.h"
#include "house_definition_table.h"
#include "station_definition_table.h"
#include "industry_definition_ffi.h"
#include "type_registry_ffi.h"
#include "newgrf_global_ffi.h"
#include "generic_ffi.h"
#include "../sound_func.h"
#include "../string_func.h"
#include "services_newgrf.h"
#include "environment_services.h"
#include "service_table_check.hpp"
#include "../video/video_driver.hpp"
/** Each parser catches exactly the DecodeSpecialSprite domain, retaining partial effects. */
static_assert(GLS_FILESCAN == 0 && GLS_SAFETYSCAN == 1 && GLS_LABELSCAN == 2 && GLS_INIT == 3 && GLS_RESERVE == 4 && GLS_ACTIVATION == 5);
static_assert(BASESET_DIR == 7 && NEWGRF_DIR == 8);
static_assert(GCS_UNKNOWN == 0 && GCS_DISABLED == 1 && GCS_NOT_FOUND == 2 && GCS_INITIALISED == 3 && GCS_ACTIVATED == 4);
const OpenTTDGrfLoadingServices &GetRustGrfLoadingServices() noexcept
{
	static const OpenTTDGrfLoadingServices services{
		.clocks = &GetRustClockServices(),
		.engine = &GetRustEngineLoadingServices(),
		.engines = &EngineServices(),
		.finance = &GetRustCompanyFinanceServices(),
		.generic = &GetRustGenericServices(),
		.houses = &GetHouseDefinitionServices(),
		.industry = &GetIndustryDefinitionServices(),
		.objects = &GetRustObjectServices(),
		.stations = &GetStationDefinitionServices(),
		.text = &GetRustGrfTextServices(),
		.types = &GetRustTypeRegistryServices(),

		.set_unicode_glyph = [](FontSize size, char32_t key, SpriteID sprite) noexcept { SetUnicodeGlyph(size, key, sprite); },

		.game_loop_pause = []() noexcept { VideoDriver::GetInstance()->GameLoopPause(); },
		.update_newgrf_scan_status = [](uint32_t num, const uint8_t *name, size_t size) noexcept { UpdateNewGRFScanStatus(num, std::string{reinterpret_cast<const char *>(name), size}); },
		.user_error = [](const uint8_t *data, size_t size) noexcept { UserError("{}", std::string_view{reinterpret_cast<const char *>(data), size}); },

		.display_opt = []() noexcept { return _display_opt; },
		.set_display_opt = [](uint8_t display_opt) noexcept { _display_opt = display_opt; },
		.set_tick_counter = RustSetTickCounter,

		.add_badge_classes_to_configuration = []() noexcept { AddBadgeClassesToConfiguration(); },
		.industry_legend = []() noexcept { BuildIndustriesLegend(); },
		.linkstats_legend = []() noexcept { BuildLinkStatsLegend(); },
		.reset_currencies = []() noexcept { ResetCurrencies(); },
		.snd_copy_to_pool = []() noexcept { SndCopyToPool(); },
		.sort_industries = []() noexcept { SortIndustryTypes(); },
	};
	return services;
}
#include "abi-visit-OpenTTDGrfLoadingServices.hpp"
#include "abi-visit-OpenTTDGrfTextServices.hpp"
#include "abi-visit-OpenTTDTypeRegistryServices.hpp"
bool CheckAbi_grf_loading()
{
	const auto &s = GetRustGrfLoadingServices();
	return AbiServicesComplete(s) && AbiServicesComplete(*s.text) && AbiServicesComplete(*s.types);
}
