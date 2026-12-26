/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file services_settings.cpp The native bodies that the settings of Rust (settings.rs) reach, bound before main. */
#include "../stdafx.h"
#include "../error.h"
#include "../genworld.h"
#include "../ini_type.h"
#include "../linkgraph/linkgraphschedule.h"
#include "../network/network.h"
#include "../network/network_func.h"
#include "../newgrf_badge_config.h"
#include "../order_func.h"
#include "../picker_func.h"
#include "../rail_gui.h"
#include "../smallmap_gui.h"
#include "../timer/timer_game_calendar.h"
#include "../town.h"
#include "../train.h"
#include "../vehicle_base.h"
#include "../viewport_func.h"
#include "../widget_type.h"
#include "../window_func.h"
#include "clock_ffi.h"
#include "command_cost_services.h"
#include "company_adapter.h"
#include "company_services.h"
#include "engine_loading_ffi.h"
#include "network_lifecycle_ffi.h"
#include "owned_bytes.h"
#include "service_table_check.hpp"
#include "session_ffi.h"
#include "settings_table_ffi.h"
#include "vehicle_transaction_ffi.h"
#include "abi-visit-OpenTTDSettingServices.hpp"

#include "../safeguards.h"

/** Call a validation of a name, a RustVector<uint8_t>, which may change the name also when it refuses. */
static uint8_t ValidateSettingName(bool (*validate)(std::string &), void *bytes) noexcept
{
	auto *name = static_cast<RustVector<uint8_t> *>(bytes);
	std::string text{RustBytesView(*name)};
	bool valid = validate(text);
	RustBytesAssign(*name, text);
	return valid;
}

const OpenTTDSettingServices &GetRustSettingServices() noexcept
{
	static const OpenTTDSettingServices services{
		.badge_class_load_config = [](const OpenTTDIniLoadFile *ini) noexcept { BadgeClassLoadConfig(static_cast<const IniFile &>(*ini)); },
		.badge_class_save_config = [](OpenTTDIniLoadFile *ini) noexcept { BadgeClassSaveConfig(static_cast<IniFile &>(*ini)); },
		.build_land_legend = []() noexcept { BuildLandLegend(); },
		.clock = &GetRustClockServices(),
		.company = &GetRustCompanyServices(),
		.constrain_all_viewports_zoom = []() noexcept { ConstrainAllViewportsZoom(); },
		.engines = &GetRustEngineLoadingServices(),
		.network = &GetRustNetworkLifecycleServices(),
		.network_server_send_config_update = []() noexcept { NetworkServerSendConfigUpdate(); },
		.network_update_client_name = [](OpenTTDByteSpan client_name) noexcept { NetworkUpdateClientName(std::string{RustByteSpanView(client_name)}); },
		.network_update_server_game_type = []() noexcept { NetworkUpdateServerGameType(); },
		.network_validate_client_name = [](void *client_name) noexcept { return ValidateSettingName(NetworkValidateClientName, client_name); },
		.network_validate_server_name = [](void *server_name) noexcept { return ValidateSettingName(NetworkValidateServerName, server_name); },
		.picker_load_config = [](const OpenTTDIniLoadFile *ini) noexcept { PickerLoadConfig(static_cast<const IniFile &>(*ini)); },
		.picker_save_config = [](OpenTTDIniLoadFile *ini) noexcept { PickerSaveConfig(static_cast<IniFile &>(*ini)); },
		.position_main_toolbar = []() noexcept { PositionMainToolbar(nullptr); },
		.position_network_chat_window = []() noexcept { PositionNetworkChatWindow(nullptr); },
		.position_news_message = []() noexcept { PositionNewsMessage(nullptr); },
		.position_statusbar = []() noexcept { PositionStatusbar(nullptr); },
		.reset_signal_variant = []() noexcept { ResetSignalVariant(); },
		.schedule = &LinkGraphSchedule::services,
		.schedule_error_message = [](OpenTTDByteSpan summary_msg, OpenTTDByteSpan detailed_msg) noexcept { ScheduleErrorMessage(ErrorMessageData{RustEncodedString(summary_msg), RustEncodedString(detailed_msg)}); },
		.session = []() noexcept { return &GetRustSessionServices(); },
		.shared = &GetRustSharedServices(),
		.transactions = &GetRustVehicleTransactionServices(),
		.update_all_town_virt_coords = []() noexcept { UpdateAllTownVirtCoords(); },
	};
	return services;
}
/* Bound before main: the crash handler describes settings too. */
[[maybe_unused]] static const bool _rust_settings_bound = (openttd_rust_settings_bind(&GetRustSettingServices()), true);
bool CheckAbi_settings() { return AbiServicesComplete(GetRustSettingServices()); }
static_assert(DEF_SERVINT_DAYS_TRAINS == 150 && DEF_SERVINT_DAYS_ROADVEH == 150 && DEF_SERVINT_DAYS_AIRCRAFT == 100 && DEF_SERVINT_DAYS_SHIPS == 360 && MIN_SERVINT_DAYS == 30 && MAX_SERVINT_DAYS == 800);
static_assert(MIN_SERVINT_MINUTES == 1 && MAX_SERVINT_MINUTES == 30);
static_assert(DEF_SERVINT_PERCENT == 50 && MIN_SERVINT_PERCENT == 5 && MAX_SERVINT_PERCENT == 90 && AM_ORIGINAL == 0 && CCF_TRACK.base() == 0);
static_assert(CalendarTime::DEF_MINUTES_PER_YEAR == 12 && CalendarTime::FROZEN_MINUTES_PER_YEAR == 0 && CalendarTime::MAX_MINUTES_PER_YEAR == 10080);
