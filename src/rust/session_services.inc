/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file session_services.inc Native leaves for Rust session orchestration. */
#include "service_table_check.hpp"
#include "command_services.h"
#include "disaster_ffi.h"
#include "services_station.h"
#include "environment_services.h"
#include "network_frame_ffi.h"
#include "engine_loading_ffi.h"
#include "abi-visit-OpenTTDSessionServices.hpp"
/** The encoded bytes of an EncodedString, which Rust reads as its own encoded string. */
std::string_view RustEncodedBytes(const EncodedString &string) noexcept
{
	return string.string;
}
const OpenTTDSessionServices &GetRustSessionServices() noexcept
{
	static const OpenTTDSessionServices services{
		.ask_survey = []() noexcept { ShowNetworkAskSurvey(); },
		.clock = &GetRustClockServices(),
		.company = &GetRustCompanyServices(),
		.console_exception = [](OpenTTDSessionFrame *f) noexcept { return reinterpret_cast<OpenTTDConsoleException *>(&f->exception); },
		.disaster = &DisasterServices(),
		.engines = &GetRustEngineLoadingServices(),
		.failed = [](OpenTTDSessionFrame *f) noexcept { return f->exception != nullptr; },
		.fix_title_zoom = []() noexcept { FixTitleGameZoom(); },
		.is_network_server = &_is_network_server,
		.leave_survey = []() noexcept { _survey.Transmit(NetworkSurveyHandler::Reason::LEAVE); },
		.links = &GetRustStationLinks(),
		.music = []() noexcept { MusicLoop(); },
		.network = &GetRustNetworkFrameServices(),
		.network_actions = [](OpenTTDSessionFrame *f) noexcept { return &f->network_actions; },
		.network_background = []() noexcept { NetworkBackgroundLoop(); },
		.newgrfs_scanned = [](OpenTTDSessionFrame *f, NewGRFScanCallback *callback) noexcept { return SessionException(f, [=] { callback->OnNewGRFsScanned(); }); },
		.news = []() noexcept { NewsLoop(); },
		.pause_change = [](uint8_t prev, uint8_t mode) noexcept { NetworkHandlePauseChange(PauseModes{prev}, PauseMode{mode}); },
		.pause_query = RustAskUnsafeUnpause,
		.rail_gui = []() noexcept { InitializeRailGUI(); },
		.reinit_gui_after_toggle_elrail = [](bool disable) noexcept { ReinitGuiAfterToggleElrail(disable); },
		.road_begin = [](OpenTTDSessionFrame *f) noexcept -> const OpenTTDRoadCommandContext * { return &f->road.emplace().view; },
		.road_end = [](OpenTTDSessionFrame *f) noexcept { f->road.reset(); },
		.road_gui = []() noexcept { InitializeRoadGUI(); },
		.schedule = &LinkGraphSchedule::services,
		.script_unwind = [](OpenTTDSessionFrame *f) noexcept { return reinterpret_cast<ScriptUnwind *>(&f->exception); },
		.scripts_enabled = []() noexcept {
#ifdef DEBUG_DUMP_COMMANDS
			return false;
#else
			return true;
#endif
		},
		.shared = &GetRustSharedServices(),
		.state_frame_begin = [](OpenTTDSessionFrameStorage *storage) noexcept { return new (storage) OpenTTDSessionFrame; },
		.state_frame_end = [](OpenTTDSessionFrame *parent, OpenTTDSessionFrame *f) noexcept { parent->exception = f->exception; std::destroy_at(f); return !parent->exception; },
		.station = &GetRustStationServices(),
		.subsidy = &GetRustSubsidyServices(),
		.town = &GetRustTownServices(),
		.trees = &GetRustTreeServices(),
		.vehicle_calendar_tables = []() noexcept { return RustVehicleSchedulerTables(); },
		.vehicle_end = [](OpenTTDSessionFrame *f) noexcept { f->vehicle.reset(); },
		.vehicle_tick_begin = [](OpenTTDSessionFrame *f) noexcept { auto &costs = f->vehicle.emplace(); return RustVehicleSchedulerTables(RustCommandCost(&costs.refit), RustCommandCost(&costs.temporary), &costs.road); },
		.visits = &GetRustVehicleVisits(),
		.world = []() noexcept { return &GetRustWorldServices(); },
		.world_frame_begin = RustWorldFrameBegin,
		.world_frame_end = RustWorldFrameEnd,
	};
	return services;
}
bool CheckAbi_session() { return AbiServicesComplete(GetRustSessionServices()); }
