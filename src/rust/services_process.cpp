/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_process.cpp Process-lifetime debug, encoded-string, game-text, news, script-event, script-object, text-collation, window and framerate tables bound once for Rust. */
#include "../stdafx.h"
#include "debug_ffi.h"
#include "encoded_adapter.hpp"
#include "framerate_ffi.h"
#include "game_text_table.h"
#include "news_ffi.h"
#include "owned_bytes.h"
#include "script_object_table.h"
#include "service_table_check.hpp"
#include "session_ffi.h"
#include "string_services.h"
#include "string_table.h"
#include "window_ffi.h"
#include "../console_func.h"
#include "../console_type.h"
#include "../debug.h"
#include "../error.h"
#include "../error_func.h"
#include "../framerate_type.h"
#include "../game/game_text.hpp"
#include "../gfx_type.h"
#include "../network/network_func.h"
#include "../network/network_internal.h"
#include "../network/network_type.h"
#include "../newgrf_debug.h"
#include "../news_func.h"
#include "../news_type.h"
#include "../script/api/script_event_types.hpp"
#include "../strings_func.h"
#include "../town.h"
#include "../vehicle_gui.h"
#include "../widgets/station_widget.h"
#include "../widgets/vehicle_widget.h"
#include "../window_func.h"
#include "../window_type.h"
#ifdef _WIN32
#	include "../os/windows/win32.h"
#endif
#ifdef WITH_COCOA
#	include "../os/macosx/string_osx.h"
#endif
#include "../safeguards.h"

static const OpenTTDDebugServices _rust_debug_services{
	.console = &_debug_console_level,
	.desync = &_debug_desync_level,
	.driver = &_debug_driver_level,
	.fontcache = &_debug_fontcache_level,
	.gamelog = &_debug_gamelog_level,
	.grf = &_debug_grf_level,
	.grf_msg = [](int severity, const char *message, size_t size) noexcept { GrfMsgI(severity, std::string(message, size)); },
	.map = &_debug_map_level,
	.misc = &_debug_misc_level,
	.net = &_debug_net_level,
	.oldloader = &_debug_oldloader_level,
	.print = [](const char *category, size_t category_size, int level, const char *message, size_t size) noexcept { DebugPrint({category, category_size}, level, std::string(message, size)); },
	.script = &_debug_script_level,
	.sl = &_debug_sl_level,
	.sprite = &_debug_sprite_level,
	.yapf = &_debug_yapf_level,
};
/* Bound before main, so Rust Debug and GrfMsg see the native levels from the first message. */
[[maybe_unused]] static const bool _rust_debug_bound = (openttd_rust_debug_bind(&_rust_debug_services), true);
#include "abi-visit-OpenTTDDebugServices.hpp"

/** An EncodedString that Rust encoded with GetEncodedStringWithArgs's encoding. */
EncodedString RustEncodedString(std::string_view bytes)
{
	return EncodedString{std::string{bytes}};
}

/** The EncodedString whose bytes a Rust span borrows. */
EncodedString RustEncodedString(OpenTTDByteSpan bytes)
{
	return RustEncodedString({reinterpret_cast<const char *>(bytes.data), bytes.size});
}

/** EncodedString::GetDecodedString of the record's bytes. */
std::string RustEncodedText::GetDecodedString() const
{
	return DecodeEncodedBytes(RustBytesView(*this));
}

/** A copy of the record's text. */
RustEncodedText::operator EncodedString() const
{
	return RustEncodedString(RustBytesView(*this));
}

/** The NewsReference alternative a Rust record names; no C++ variant layout crosses. */
static NewsReference RustNewsReference(const OpenTTDNewsReference &reference) noexcept
{
	switch (reference.index) {
		case 0: return {};
		case 1: return TileIndex{reference.value};
		case 2: return VehicleID{reference.value};
		case 3: return StationID{static_cast<uint16_t>(reference.value)};
		case 4: return IndustryID{static_cast<uint16_t>(reference.value)};
		case 5: return TownID{static_cast<uint16_t>(reference.value)};
		case 6: return EngineID{static_cast<uint16_t>(reference.value)};
		default: NOT_REACHED();
	}
}

static_assert(sizeof(StringParameter) <= sizeof(OpenTTDStringParameterSlot) && alignof(StringParameter) <= alignof(OpenTTDStringParameterSlot));
/** The string parameter a Rust descriptor borrows. */
static StringParameter RustStringParameter(const OpenTTDRustEncodedParameter &parameter) noexcept
{
	switch (parameter.kind) {
		case 0: return std::monostate{};
		case 1: return parameter.value;
		case 2: return std::string_view{reinterpret_cast<const char *>(parameter.bytes), parameter.length};
		default: NOT_REACHED();
	}
}

static void RustSinkString(OpenTTDRustStringSink sink, void *target, std::string_view string) noexcept
{
	sink(target, reinterpret_cast<const uint8_t *>(string.data()), string.size());
}

static_assert(WL_INFO == 0 && WL_WARNING == 1 && WL_ERROR == 2 && WL_CRITICAL == 3);
static_assert(std::is_same_v<std::underlying_type_t<TextColour>, uint16_t> && TC_SILVER == 0x01 && TC_LIGHT_BLUE == 0x0D);
static_assert(CC_DEFAULT == TC_SILVER && CC_WARNING == TC_LIGHT_BLUE);
static_assert(std::is_same_v<std::underlying_type_t<NetworkAction>, uint8_t> && NETWORK_ACTION_JOIN == 0 && NETWORK_ACTION_LEAVE == 1 && NETWORK_ACTION_SERVER_MESSAGE == 2 && NETWORK_ACTION_COMPANY_NEW == 10 && NETWORK_ACTION_KICKED == 11);
static_assert(std::is_same_v<std::underlying_type_t<DestType>, uint8_t> && DESTTYPE_BROADCAST == 0 && DESTTYPE_CLIENT == 2);
static const OpenTTDNewsServices _rust_news_services{
	.add_news_item = [](const OpenTTDAddNewsItemArgs *args) noexcept {
		AddNewsItem(RustEncodedString({reinterpret_cast<const char *>(args->headline), args->headline_length}), static_cast<NewsType>(args->type), static_cast<NewsStyle>(args->style),
			NewsFlags(args->flags), RustNewsReference(args->ref1), RustNewsReference(args->ref2), std::unique_ptr<NewsAllocatedData>(args->data), static_cast<AdviceType>(args->advice_type));
	},
	.assert_encoded = [](uint32_t codepoint, size_t length) noexcept {
		AssertRustEncoded({.bytes = nullptr, .length = 0, .diagnostic_count = 0, .assertion_offset = 0, .assertion_length = length, .assertion_codepoint = codepoint, .apply = 0, .assertion_kind = 2}, {});
	},
	.company_news_company_name = [](const NewsAllocatedData *data, OpenTTDRustStringSink sink, void *target) noexcept { RustSinkString(sink, target, static_cast<const CompanyNewsInformation *>(data)->company_name); },
	.company_news_information = [](uint32_t title, const Company *c, const Company *other) noexcept -> NewsAllocatedData * { return new CompanyNewsInformation(StringID{title}, c, other); },
	.company_news_other_company_name = [](const NewsAllocatedData *data, OpenTTDRustStringSink sink, void *target) noexcept { RustSinkString(sink, target, static_cast<const CompanyNewsInformation *>(data)->other_company_name); },
	.delete_industry_news = [](uint16_t industry) noexcept { DeleteIndustryNews(IndustryID{industry}); },
	.delete_station_news = [](uint16_t station) noexcept { DeleteStationNews(StationID{station}); },
	.delete_vehicle_news = [](uint32_t vehicle, uint8_t advice_type) noexcept { DeleteVehicleNews(VehicleID{vehicle}, static_cast<AdviceType>(advice_type)); },
	.get_string = [](uint32_t string, const OpenTTDRustEncodedParameter *args, OpenTTDStringParameterSlot *slots, size_t count, OpenTTDRustStringSink sink, void *target) noexcept {
		/* The parameter array lives in the caller's stack slots, as MakeParameters builds its array. */
		std::span<StringParameter> params = count == 0 ? std::span<StringParameter>{} : std::span{new (slots) StringParameter[count], count};
		for (size_t i = 0; i < count; ++i) params[i] = RustStringParameter(args[i]);
		RustSinkString(sink, target, GetStringWithArgs(StringID{string}, params));
		std::destroy_n(params.data(), count);
	},
	.iconsole_print = [](uint16_t colour_code, OpenTTDByteSpan string) noexcept {
		IConsolePrint(static_cast<TextColour>(colour_code), std::string_view{reinterpret_cast<const char *>(string.data), string.size});
	},
	.network_server_send_chat = [](uint8_t action, uint8_t type, int32_t dest, OpenTTDByteSpan msg, uint32_t from_id, int64_t data, bool from_admin) noexcept {
		NetworkServerSendChat(static_cast<NetworkAction>(action), static_cast<DestType>(type), dest, {reinterpret_cast<const char *>(msg.data), msg.size}, static_cast<ClientID>(from_id), data, from_admin);
	},
	.network_text_message = [](uint8_t action, uint16_t colour, bool self_send, OpenTTDByteSpan name, OpenTTDByteSpan str, const OpenTTDRustEncodedParameter *data) noexcept {
		NetworkTextMessage(static_cast<NetworkAction>(action), static_cast<TextColour>(colour), self_send, {reinterpret_cast<const char *>(name.data), name.size},
			{reinterpret_cast<const char *>(str.data), str.size}, RustStringParameter(*data));
	},
	.show_error_message = [](OpenTTDByteSpan summary_msg, OpenTTDByteSpan detailed_msg, uint8_t wl, int32_t x, int32_t y, OpenTTDByteSpan extra_msg, uint8_t company) noexcept {
		ShowErrorMessage(RustEncodedString(summary_msg), RustEncodedString(detailed_msg), static_cast<WarningLevel>(wl), x, y, RustEncodedString(extra_msg), CompanyID{company});
	},
	.string_assertions = RUST_ENCODED_STRING_ASSERTIONS,
};
[[maybe_unused]] static const bool _rust_news_bound = (openttd_rust_news_bind(&_rust_news_services), true);
#include "abi-visit-OpenTTDNewsServices.hpp"

static_assert(ScriptEvent::ET_SUBSIDY_OFFER == 2 && ScriptEvent::ET_SUBSIDY_OFFER_EXPIRED == 3 && ScriptEvent::ET_SUBSIDY_AWARDED == 4 && ScriptEvent::ET_SUBSIDY_EXPIRED == 5);
static_assert(ScriptEvent::ET_ENGINE_PREVIEW == 6 && ScriptEvent::ET_ENGINE_AVAILABLE == 18);
static_assert(ScriptEvent::ET_VEHICLE_CRASHED == 12 && ScriptEvent::ET_VEHICLE_LOST == 13 && ScriptEvent::ET_VEHICLE_WAITING_IN_DEPOT == 14 && ScriptEvent::ET_VEHICLE_UNPROFITABLE == 15 && ScriptEvent::ET_INDUSTRY_OPEN == 16 && ScriptEvent::ET_INDUSTRY_CLOSE == 17 && ScriptEvent::ET_STATION_FIRST_VEHICLE == 19);
static_assert(ScriptEvent::ET_DISASTER_ZEPPELINER_CRASHED == 20 && ScriptEvent::ET_DISASTER_ZEPPELINER_CLEARED == 21);
static_assert(ScriptEvent::ET_TOWN_FOUNDED == 22 && ScriptEvent::ET_AIRCRAFT_DEST_TOO_FAR == 23 && ScriptEvent::ET_EXCLUSIVE_TRANSPORT_RIGHTS == 27 && ScriptEvent::ET_ROAD_RECONSTRUCTION == 28);
static_assert(ScriptEvent::ET_VEHICLE_AUTOREPLACED == 29);
static_assert(ScriptEvent::ET_GOAL_QUESTION_ANSWER == 26 && ScriptEvent::ET_STORYPAGE_BUTTON_CLICK == 30 && ScriptEvent::ET_STORYPAGE_TILE_SELECT == 31 && ScriptEvent::ET_STORYPAGE_VEHICLE_SELECT == 32);
static_assert(ScriptEvent::ET_COMPANY_RENAMED == 33 && ScriptEvent::ET_PRESIDENT_RENAMED == 34);
static_assert(ScriptEventVehicleCrashed::CRASH_RV_LEVEL_CROSSING == 1 && ScriptEventVehicleCrashed::CRASH_RV_UFO == 2 && ScriptEventVehicleCrashed::CRASH_PLANE_LANDING == 3 && ScriptEventVehicleCrashed::CRASH_AIRCRAFT_NO_AIRPORT == 4);

/** Construct the native event a Rust record names: each case only constructs its class. */
static ScriptEvent *RustScriptEvent(const OpenTTDScriptEvent &e) noexcept
{
	switch (e.type) {
		case ScriptEvent::ET_SUBSIDY_OFFER: return new ScriptEventSubsidyOffer(SubsidyID{e.subsidy});
		case ScriptEvent::ET_SUBSIDY_OFFER_EXPIRED: return new ScriptEventSubsidyOfferExpired(SubsidyID{e.subsidy});
		case ScriptEvent::ET_SUBSIDY_AWARDED: return new ScriptEventSubsidyAwarded(SubsidyID{e.subsidy});
		case ScriptEvent::ET_SUBSIDY_EXPIRED: return new ScriptEventSubsidyExpired(SubsidyID{e.subsidy});
		case ScriptEvent::ET_ENGINE_PREVIEW: return new ScriptEventEnginePreview(EngineID{e.engine});
		case ScriptEvent::ET_COMPANY_NEW: return new ScriptEventCompanyNew(CompanyID{e.company});
		case ScriptEvent::ET_COMPANY_IN_TROUBLE: return new ScriptEventCompanyInTrouble(CompanyID{e.company});
		case ScriptEvent::ET_COMPANY_ASK_MERGER: return new ScriptEventCompanyAskMerger(CompanyID{e.company}, Money{e.value});
		case ScriptEvent::ET_COMPANY_MERGER: return new ScriptEventCompanyMerger(CompanyID{e.company}, CompanyID{e.other_company});
		case ScriptEvent::ET_COMPANY_BANKRUPT: return new ScriptEventCompanyBankrupt(CompanyID{e.company});
		case ScriptEvent::ET_VEHICLE_CRASHED: return new ScriptEventVehicleCrashed(VehicleID{e.vehicle}, TileIndex{e.tile}, static_cast<ScriptEventVehicleCrashed::CrashReason>(e.crash_reason), e.victims, CompanyID{e.company});
		case ScriptEvent::ET_VEHICLE_LOST: return new ScriptEventVehicleLost(VehicleID{e.vehicle});
		case ScriptEvent::ET_VEHICLE_WAITING_IN_DEPOT: return new ScriptEventVehicleWaitingInDepot(VehicleID{e.vehicle});
		case ScriptEvent::ET_VEHICLE_UNPROFITABLE: return new ScriptEventVehicleUnprofitable(VehicleID{e.vehicle});
		case ScriptEvent::ET_INDUSTRY_OPEN: return new ScriptEventIndustryOpen(IndustryID{e.industry});
		case ScriptEvent::ET_INDUSTRY_CLOSE: return new ScriptEventIndustryClose(IndustryID{e.industry});
		case ScriptEvent::ET_ENGINE_AVAILABLE: return new ScriptEventEngineAvailable(EngineID{e.engine});
		case ScriptEvent::ET_STATION_FIRST_VEHICLE: return new ScriptEventStationFirstVehicle(StationID{e.station}, VehicleID{e.vehicle});
		case ScriptEvent::ET_DISASTER_ZEPPELINER_CRASHED: return new ScriptEventDisasterZeppelinerCrashed(StationID{e.station});
		case ScriptEvent::ET_DISASTER_ZEPPELINER_CLEARED: return new ScriptEventDisasterZeppelinerCleared(StationID{e.station});
		case ScriptEvent::ET_TOWN_FOUNDED: return new ScriptEventTownFounded(TownID{e.town});
		case ScriptEvent::ET_AIRCRAFT_DEST_TOO_FAR: return new ScriptEventAircraftDestTooFar(VehicleID{e.vehicle});
		case ScriptEvent::ET_GOAL_QUESTION_ANSWER: return new ScriptEventGoalQuestionAnswer(e.unique_id, CompanyID{e.company}, static_cast<ScriptGoal::QuestionButton>(e.button));
		case ScriptEvent::ET_EXCLUSIVE_TRANSPORT_RIGHTS: return new ScriptEventExclusiveTransportRights(CompanyID{e.company}, TownID{e.town});
		case ScriptEvent::ET_ROAD_RECONSTRUCTION: return new ScriptEventRoadReconstruction(CompanyID{e.company}, TownID{e.town});
		case ScriptEvent::ET_VEHICLE_AUTOREPLACED: return new ScriptEventVehicleAutoReplaced(VehicleID{e.vehicle}, VehicleID{e.other_vehicle});
		case ScriptEvent::ET_STORYPAGE_BUTTON_CLICK: return new ScriptEventStoryPageButtonClick(CompanyID{e.company}, StoryPageID{e.page}, StoryPageElementID{e.element});
		case ScriptEvent::ET_STORYPAGE_TILE_SELECT: return new ScriptEventStoryPageTileSelect(CompanyID{e.company}, StoryPageID{e.page}, StoryPageElementID{e.element}, TileIndex{e.tile});
		case ScriptEvent::ET_STORYPAGE_VEHICLE_SELECT: return new ScriptEventStoryPageVehicleSelect(CompanyID{e.company}, StoryPageID{e.page}, StoryPageElementID{e.element}, VehicleID{e.vehicle});
		case ScriptEvent::ET_COMPANY_RENAMED: return new ScriptEventCompanyRenamed(CompanyID{e.company}, std::string(reinterpret_cast<const char *>(e.text), e.text_length));
		case ScriptEvent::ET_PRESIDENT_RENAMED: return new ScriptEventPresidentRenamed(CompanyID{e.company}, std::string(reinterpret_cast<const char *>(e.text), e.text_length));
		default: NOT_REACHED();
	}
}

static const OpenTTDScriptEventServices _rust_script_event_services{
	.add_ref = [](ScriptEvent *event) noexcept { event->AddRef(); },
	.create_event = [](const OpenTTDScriptEvent *event) noexcept { ScriptEvent *e = RustScriptEvent(*event); e->AddRef(); return e; },
	.release_event = [](ScriptEvent *event) noexcept { event->Release(); },
};
[[maybe_unused]] static const bool _rust_script_event_bound = (openttd_rust_script_event_bind(&_rust_script_event_services), true);
const OpenTTDScriptEventServices &GetRustScriptEventServices() noexcept { return _rust_script_event_services; }
#include "abi-visit-OpenTTDScriptEventServices.hpp"

static const OpenTTDGameTextServices _rust_game_text_services{
	.string_name = [](uint32_t id) noexcept { const std::string &name = GetGameStringName(StringIndexInTab(id)); return OpenTTDByteSpan{reinterpret_cast<const uint8_t *>(name.data()), name.size()}; },
	.string_params = [](uint32_t id, size_t *count) noexcept { const StringParams &params = GetGameStringParams(StringIndexInTab(id)); *count = params.size(); return params.data(); },
};
/* Bound before main, so the script text encoder reads the game strings from the first script. */
[[maybe_unused]] static const bool _rust_game_text_bound = (openttd_rust_game_text_bind(&_rust_game_text_services), true);
#include "abi-visit-OpenTTDGameTextServices.hpp"

static const OpenTTDScriptObjectServices _rust_script_object_services{
	.add_ref = [](ScriptObject *object) noexcept { object->AddRef(); },
	.release = [](ScriptObject *object) noexcept { object->Release(); },
};
/* Bound before main, so a script object's owner can release its references from the first script. */
[[maybe_unused]] static const bool _rust_script_object_bound = (openttd_rust_script_object_bind(&_rust_script_object_services), true);
#include "abi-visit-OpenTTDScriptObjectServices.hpp"

static const OpenTTDStringServices _rust_string_services{
	.os_string_compare = []([[maybe_unused]] OpenTTDByteSpan s1, [[maybe_unused]] OpenTTDByteSpan s2) noexcept -> int32_t {
#if defined(_WIN32)
		return OTTDStringCompare(RustByteSpanView(s1), RustByteSpanView(s2));
#elif defined(WITH_COCOA)
		return MacOSStringCompare(RustByteSpanView(s1), RustByteSpanView(s2));
#else
		return 0;
#endif
	},
	.os_string_contains = []([[maybe_unused]] OpenTTDByteSpan str, [[maybe_unused]] OpenTTDByteSpan value, [[maybe_unused]] bool case_insensitive) noexcept -> int32_t {
#if defined(_WIN32)
		return Win32StringContains(RustByteSpanView(str), RustByteSpanView(value), case_insensitive);
#elif defined(WITH_COCOA)
		return MacOSStringContains(RustByteSpanView(str), RustByteSpanView(value), case_insensitive);
#else
		return -1;
#endif
	},
};
[[maybe_unused]] static const bool _rust_string_bound = (openttd_rust_string_bind(&_rust_string_services), true);
#include "abi-visit-OpenTTDStringServices.hpp"

static_assert(WC_GOAL_QUESTION == 13 && WC_TOWN_AUTHORITY == 22 && WC_VEHICLE_DETAILS == 23 && WC_VEHICLE_REFIT == 24 && WC_VEHICLE_ORDERS == 25 && WC_VEHICLE_TIMETABLE == 27);
static_assert(WC_COMPANY_COLOUR == 28 && WC_SELECT_STATION == 30 && WC_TOWN_DIRECTORY == 32 && WC_SIGN_LIST == 36 && WC_GOALS_LIST == 38 && WC_STORY_BOOK == 39);
static_assert(WC_STATION_LIST == 40 && WC_TRAINS_LIST == 41 && WC_ROADVEH_LIST == 42 && WC_SHIPS_LIST == 43 && WC_AIRCRAFT_LIST == 44 && WC_TOWN_VIEW == 45);
static_assert(WC_VEHICLE_VIEW == 46 && WC_STATION_VIEW == 47 && WC_VEHICLE_DEPOT == 48 && WC_INDUSTRY_VIEW == 50 && WC_COMPANY == 51 && WC_BUILD_VEHICLE == 54);
static_assert(WC_BUILD_TOOLBAR == 3 && WC_REPLACE_VEHICLE == 26);
static_assert(WC_SCRIPT_SETTINGS == 19 && WC_SCRIPT_LIST == 37 && WC_SCRIPT_DEBUG == 99);
static_assert(WC_MAIN_TOOLBAR == 1 && WC_BUILD_INDUSTRY == 62 && WC_CLIENT_LIST == 68 && WC_NETWORK_STATUS_WINDOW == 69 && WC_SEND_NETWORK_MSG == 72 && WC_COMPANY_LEAGUE == 81);
static_assert(WC_INDUSTRY_PRODUCTION == 84 && WC_TOWN_CARGO_GRAPH == 85 && WC_ENGINE_PREVIEW == 88 && WC_GAME_OPTIONS == 91 && WN_NETWORK_STATUS_WINDOW_JOIN == 0);
static_assert(WC_SMALLMAP == 8 && WC_INCOME_GRAPH == 76 && WC_OPERATING_PROFIT == 77 && WC_DELIVERED_CARGO == 78 && WC_PERFORMANCE_HISTORY == 79 && WC_COMPANY_VALUE == 80 && WC_LINKGRAPH_LEGEND == 102);
static_assert(std::is_same_v<WidgetID, int32_t> && std::is_same_v<std::underlying_type_t<WindowClass>, uint16_t> && std::is_same_v<std::underlying_type_t<WindowNumberEnum>, uint8_t>);
static_assert(TDIWD_POPULATION_CHANGE == 1 && TDIWD_FORCE_RESORT == 2);
static_assert(VIWD_CONSIST_CHANGED == -3);
static_assert(WID_SV_CLOSE_AIRPORT == 11);
static_assert(WID_VV_START_STOP == 2 && WID_VV_REFIT == 7);

static const OpenTTDWindowServices _rust_window_services{
	.close_window_by_class = [](uint16_t cls, int32_t data) noexcept { CloseWindowByClass(static_cast<WindowClass>(cls), data); },
	.close_window_by_id = [](uint16_t cls, int32_t number, bool force, int32_t data) noexcept { CloseWindowById(static_cast<WindowClass>(cls), number, force, data); },
	.delete_newgrf_inspect_window = [](uint8_t feature, uint32_t index) noexcept { DeleteNewGRFInspectWindow(static_cast<GrfSpecFeature>(feature), index); },
	.invalidate_newgrf_inspect_window = [](uint8_t feature, uint32_t index) noexcept { InvalidateNewGRFInspectWindow(static_cast<GrfSpecFeature>(feature), index); },
	.invalidate_window_classes_data = [](uint16_t cls, int32_t data, bool gui_scope) noexcept { InvalidateWindowClassesData(static_cast<WindowClass>(cls), data, gui_scope); },
	.invalidate_window_data = [](uint16_t cls, int32_t number, int32_t data, bool gui_scope) noexcept { InvalidateWindowData(static_cast<WindowClass>(cls), number, data, gui_scope); },
	.set_window_classes_dirty = [](uint16_t cls) noexcept { SetWindowClassesDirty(static_cast<WindowClass>(cls)); },
	.set_window_dirty = [](uint16_t cls, int32_t number) noexcept { SetWindowDirty(static_cast<WindowClass>(cls), number); },
	.set_window_widget_dirty = [](uint16_t cls, int32_t number, int32_t widget_index) noexcept { SetWindowWidgetDirty(static_cast<WindowClass>(cls), number, widget_index); },
};
[[maybe_unused]] static const bool _rust_window_bound = (openttd_rust_window_bind(&_rust_window_services), true);
#include "abi-visit-OpenTTDWindowServices.hpp"
static_assert(PFE_GAMELOOP == 0 && PFE_GL_ECONOMY == 1 && PFE_GL_TRAINS == 2 && PFE_GL_ROADVEHS == 3 && PFE_GL_SHIPS == 4 && PFE_GL_AIRCRAFT == 5 && PFE_GL_LANDSCAPE == 6 && PFE_GL_LINKGRAPH == 7 && PFE_ALLSCRIPTS == 12 && PFE_GAMESCRIPT == 13 && PFE_AI0 == 14);
static_assert(sizeof(PerformanceMeasurer) == sizeof(OpenTTDPerformanceMeasurer) && alignof(PerformanceMeasurer) == alignof(OpenTTDPerformanceMeasurer));
static_assert(sizeof(PerformanceAccumulator) == sizeof(OpenTTDPerformanceAccumulator) && alignof(PerformanceAccumulator) == alignof(OpenTTDPerformanceAccumulator));

static const OpenTTDFramerateServices _rust_framerate_services{
	.accumulator_begin = [](OpenTTDPerformanceAccumulator *storage, uint8_t elem) noexcept { new (storage) PerformanceAccumulator(static_cast<PerformanceElement>(elem)); },
	.accumulator_end = [](OpenTTDPerformanceAccumulator *storage) noexcept { reinterpret_cast<PerformanceAccumulator *>(storage)->~PerformanceAccumulator(); },
	.accumulator_reset = [](uint8_t elem) noexcept { PerformanceAccumulator::Reset(static_cast<PerformanceElement>(elem)); },
	.measurer_begin = [](OpenTTDPerformanceMeasurer *storage, uint8_t elem) noexcept { new (storage) PerformanceMeasurer(static_cast<PerformanceElement>(elem)); },
	.measurer_end = [](OpenTTDPerformanceMeasurer *storage) noexcept { reinterpret_cast<PerformanceMeasurer *>(storage)->~PerformanceMeasurer(); },
	.measurer_paused = [](uint8_t elem) noexcept { PerformanceMeasurer::Paused(static_cast<PerformanceElement>(elem)); },
	.measurer_set_inactive = [](uint8_t elem) noexcept { PerformanceMeasurer::SetInactive(static_cast<PerformanceElement>(elem)); },
};
const OpenTTDFramerateServices &GetRustFramerateServices() noexcept { return _rust_framerate_services; }
[[maybe_unused]] static const bool _rust_framerate_bound = (openttd_rust_framerate_bind(&_rust_framerate_services), true);
#include "abi-visit-OpenTTDFramerateServices.hpp"
/** The tables bound once for the process. */
bool CheckAbi_debug() { return AbiServicesComplete(_rust_debug_services) && AbiServicesComplete(_rust_framerate_services) && AbiServicesComplete(_rust_game_text_services) && AbiServicesComplete(_rust_news_services) && AbiServicesComplete(_rust_script_event_services) && AbiServicesComplete(_rust_script_object_services) && AbiServicesComplete(_rust_string_services) && AbiServicesComplete(_rust_window_services); }
