/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file session_services.inc Native leaves for Rust session orchestration. */
#include "service_table_check.hpp"
#include "command_services.h"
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
		.clock = &GetRustClockServices(),
		.company = &GetRustCompanyServices(),
		.engines = &GetRustEngineLoadingServices(),
		.links = &GetRustStationLinks(),
		.network = &GetRustNetworkFrameServices(),
		.schedule = &LinkGraphSchedule::services,
		.shared = &GetRustSharedServices(),
		.station = &GetRustStationServices(),
		.town = &GetRustTownServices(),
		.trees = &GetRustTreeServices(),
		.visits = &GetRustVehicleVisits(),
		.world = []() noexcept { return &GetRustWorldServices(); },

		.is_network_server = &_is_network_server,

		.ask_survey = []() noexcept { ShowNetworkAskSurvey(); },
		.autosave_frequency = [](bool reset) noexcept { ChangeAutosaveFrequency(reset); },
		.fix_title_zoom = []() noexcept { FixTitleGameZoom(); },
		.generate_id = []() noexcept { GenerateSavegameId(); },
		.has_gui = []() noexcept { return VideoDriver::GetInstance()->HasGUI(); },
		.leave_survey = []() noexcept { _survey.Transmit(NetworkSurveyHandler::Reason::LEAVE); },
		.music = []() noexcept { MusicLoop(); },
		.network_available = RustNetworkAvailable,
		.network_background = []() noexcept { NetworkBackgroundLoop(); },
		.news = []() noexcept { NewsLoop(); },
		.pause_change = [](uint8_t prev, PauseMode mode) noexcept { NetworkHandlePauseChange(PauseModes{prev}, mode); },
		.pause_query = RustAskUnsafeUnpause,
		.rail_gui = []() noexcept { InitializeRailGUI(); },
		.reinit_gui_after_toggle_elrail = [](bool disable) noexcept { ReinitGuiAfterToggleElrail(disable); },
		.reset_session_stats = []() noexcept { _game_session_stats.start_time = std::chrono::steady_clock::now(); },
		.road_gui = []() noexcept { InitializeRoadGUI(); },
		.scripts_enabled = []() noexcept {
#ifdef DEBUG_DUMP_COMMANDS
			return false;
#else
			return true;
#endif
		},
		.sound = []() noexcept { SoundDriver::GetInstance()->MainLoop(); },
		.sound_has_output = []() noexcept { return SoundDriver::GetInstance()->HasOutput(); },
		.vehicle_calendar_tables = []() noexcept { return RustVehicleSchedulerTables(); },
		.window_tick = []() noexcept { CallWindowGameTickEvent(); },

		.console_exception = [](OpenTTDSessionFrame *f) noexcept { return reinterpret_cast<OpenTTDConsoleException *>(&f->exception); },
		.failed = [](OpenTTDSessionFrame *f) noexcept { return f->exception != nullptr; },
		.heightmap_screenshot = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [=] { MakeHeightmapScreenshot(_file_to_saveload.name); }); },
		.network_actions = [](OpenTTDSessionFrame *f) noexcept { return &f->network_actions; },
		.newgrfs_scanned = [](OpenTTDSessionFrame *f, NewGRFScanCallback *callback) noexcept { return SessionException(f, [=] { callback->OnNewGRFsScanned(); }); },
		.road_begin = [](OpenTTDSessionFrame *f) noexcept -> const OpenTTDRoadCommandContext * { return &f->road.emplace().view; },
		.road_end = [](OpenTTDSessionFrame *f) noexcept { f->road.reset(); },
		.script_unwind = [](OpenTTDSessionFrame *f) noexcept { return reinterpret_cast<ScriptUnwind *>(&f->exception); },
		.state_frame_begin = [](OpenTTDSessionFrameStorage *storage) noexcept { return new (storage) OpenTTDSessionFrame; },
		.state_frame_end = [](OpenTTDSessionFrame *parent, OpenTTDSessionFrame *f) noexcept { parent->exception = f->exception; std::destroy_at(f); return !parent->exception; },
		.vehicle_end = [](OpenTTDSessionFrame *f) noexcept { f->vehicle.reset(); },
		.vehicle_tick_begin = [](OpenTTDSessionFrame *f) noexcept { auto &costs = f->vehicle.emplace(); return RustVehicleSchedulerTables(RustCommandCost(&costs.refit), RustCommandCost(&costs.temporary), &costs.road); },
		.world_frame_begin = RustWorldFrameBegin,
		.world_frame_end = RustWorldFrameEnd,
		.world_setup_begin = [](OpenTTDSessionFrame *f) noexcept { return &f->setup.emplace(); },
		.world_setup_end = [](OpenTTDSessionFrame *f) noexcept { f->exception = f->setup->cancellation; f->setup.reset(); return !f->exception; },
	};
	return services;
}
bool CheckAbi_session() { return AbiServicesComplete(GetRustSessionServices()); }
