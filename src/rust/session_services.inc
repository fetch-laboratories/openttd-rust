/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file session_services.inc Native leaves for Rust session orchestration. */
#include "service_table_check.hpp"
#include "command_services.h"
#include "services_station.h"
#include "services_industry.h"
#include "town_services.h"
#include "network_frame_ffi.h"
#include "engine_loading_ffi.h"
#include "abi-visit-OpenTTDSessionServices.hpp"
static void RustSessionRealtime()
{
	static auto last_time = std::chrono::steady_clock::now();
	auto now = std::chrono::steady_clock::now();
	auto delta = std::chrono::duration_cast<std::chrono::milliseconds>(now - last_time);
	if (delta.count() != 0) {
		TimerManager<TimerGameRealtime>::Elapsed(delta);
		last_time = now;
	}
}
void RustSaveDesyncGame()
{
	std::string name = fmt::format("dmp_cmds_{:08x}_{:08x}.sav", _settings_game.game_creation.generation_seed, TimerGameEconomy::date);
	SaveOrLoad(name, SLO_SAVE, DFT_GAME_FILE, AUTOSAVE_DIR, false);
}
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
		.industry_builder = RustIndustryBuilderState(),
		.links = &GetRustStationLinks(),
		.network = &GetRustNetworkFrameServices(),
		.schedule = &LinkGraphSchedule::services,
		.shared = &GetRustSharedServices(),
		.station = &GetRustStationServices(),
		.town = &GetRustTownServices(),
		.trees = &GetRustTreeServices(),
		.visits = &GetRustVehicleVisits(),
		.world = []() noexcept { return &GetRustWorldServices(); },

		.cursor_fix_at = &_cursor.fix_at,
		.display_opt = &_display_opt,
		.file_to_saveload_abstract = &_file_to_saveload.ftype.abstract,
		.is_network_server = &_is_network_server,
		.newgame_starting_year = reinterpret_cast<int32_t *>(&_settings_newgame.game_creation.starting_year),

		.ask_survey = []() noexcept { ShowNetworkAskSurvey(); },
		.autosave_frequency = [](bool reset) noexcept { ChangeAutosaveFrequency(reset); },
		.check_caches = []() noexcept { CheckCaches(); },
		.check_glyphs = []() noexcept { CheckForMissingGlyphs(); },
		.fallback_sound_warning = []() noexcept { return BaseSounds::ini_set.empty() && BaseSounds::GetUsedSet()->fallback && SoundDriver::GetInstance()->HasOutput(); },
		.fix_title_zoom = []() noexcept { FixTitleGameZoom(); },
		.generate_id = []() noexcept { GenerateSavegameId(); },
		.get_save_load_error_message = [](OpenTTDRustStringSink sink, void *target) noexcept { EncodedString message = GetSaveLoadErrorMessage(); std::string_view bytes = RustEncodedBytes(message); sink(target, reinterpret_cast<const uint8_t *>(bytes.data()), bytes.size()); },
		.get_save_load_error_type = [](OpenTTDRustStringSink sink, void *target) noexcept { EncodedString type = GetSaveLoadErrorType(); std::string_view bytes = RustEncodedBytes(type); sink(target, reinterpret_cast<const uint8_t *>(bytes.data()), bytes.size()); },
		.has_gui = []() noexcept { return VideoDriver::GetInstance()->HasGUI(); },
		.joining_social = []() noexcept { SocialIntegration::EventJoiningMultiplayer(); },
		.kill_ai = []() noexcept { AI::KillAll(); },
		.leave_survey = []() noexcept { _survey.Transmit(NetworkSurveyHandler::Reason::LEAVE); },
		.load_arguments = [](OpenTTDSessionLoad *load) noexcept { return load == nullptr ? OpenTTDSessionLoadArguments{_file_to_saveload.file_op, _file_to_saveload.ftype.detailed, false} : OpenTTDSessionLoadArguments{load->operation, load->type, load->filter != nullptr}; },
		.load_config = []() noexcept { LoadFromConfig(); },
		.music = []() noexcept { MusicLoop(); },
		.network_available = RustNetworkAvailable,
		.network_background = []() noexcept { NetworkBackgroundLoop(); },
		.news = []() noexcept { NewsLoop(); },
		.palette = []() noexcept { DoPaletteAnimations(); },
		.pause_change = [](uint8_t prev, PauseMode mode) noexcept { NetworkHandlePauseChange(PauseModes{prev}, mode); },
		.pause_query = RustAskUnsafeUnpause,
		.process_async_save = []() noexcept { ProcessAsyncSaveFinish(); },
		.publish_old_settings = []() noexcept { _old_vds = _settings_client.company.vehicle; },
		.publish_settings = []() noexcept { _settings_game = _settings_newgame; },
		.rail_gui = []() noexcept { InitializeRailGUI(); },
		.remote_messages = []() noexcept { DebugSendRemoteMessages(); },
		.reset_ai_config = [](uint8_t c) noexcept { _settings_game.script_config.ai[CompanyID(c)].reset(); },
		.reset_file_mode = []() noexcept { _file_to_saveload.SetMode(FIOS_TYPE_INVALID, SLO_INVALID); },
		.reset_game_config = []() noexcept { _settings_game.script_config.game.reset(); },
		.reset_grf = [](bool value) noexcept { ResetGRFConfig(value); },
		.reset_session_stats = []() noexcept { _game_session_stats.start_time = std::chrono::steady_clock::now(); _game_session_stats.savegame_size = std::nullopt; },
		.road_gui = []() noexcept { InitializeRoadGUI(); },
		.scripts_enabled = []() noexcept {
#ifdef DEBUG_DUMP_COMMANDS
			return false;
#else
			return true;
#endif
		},
		.set_company_settings = []() noexcept { Company::Get(CompanyID::Begin())->settings = _settings_client.company; },
		.set_sound_ini_set = []() noexcept { BaseSounds::ini_set = BaseSounds::GetUsedSet()->name; },
		.settings_elrail = [](bool value) noexcept { SettingsDisableElrail(value); },
		.social_callbacks = []() noexcept { SocialIntegration::RunCallbacks(); },
		.social_mode = [](GameMode mode) noexcept { UpdateSocialIntegration(mode); },
		.sound = []() noexcept { SoundDriver::GetInstance()->MainLoop(); },
		.sprite_lru = []() noexcept { IncreaseSpriteLRU(); },
		.vehicle_calendar_tables = []() noexcept { return RustVehicleSchedulerTables(); },
		.window_tick = []() noexcept { CallWindowGameTickEvent(); },

		.ai_script = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [=] { AI::GameLoop(); }); },
		.company_begin = [](OpenTTDSessionFrame *f) noexcept { f->company.emplace(_current_company, OWNER_NONE); },
		.company_restore = [](OpenTTDSessionFrame *f) noexcept { f->company->Restore(); },
		.console_exception = [](OpenTTDSessionFrame *f) noexcept { return reinterpret_cast<OpenTTDConsoleException *>(&f->exception); },
		.console_script = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [=] { IConsoleCmdExec("exec scripts/game_start.scr 0"); }); },
		.desync_save = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, RustSaveDesyncGame); },
		.failed = [](OpenTTDSessionFrame *f) noexcept { return f->exception != nullptr; },
		.game_script = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [=] { Game::GameLoop(); }); },
		.heightmap_screenshot = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [=] { MakeHeightmapScreenshot(_file_to_saveload.name); }); },
		.intro_load = [](OpenTTDSessionFrame *f) noexcept { SaveOrLoadResult result = SL_ERROR; SessionException(f, [&] { result = SaveOrLoad("opntitle.dat", SLO_LOAD, DFT_GAME_FILE, BASESET_DIR); }); return result; },
		.load = [](OpenTTDSessionFrame *f, OpenTTDSessionLoad *load) noexcept { SaveOrLoadResult result = SL_ERROR; SessionException(f, [&] { result = load == nullptr ? SaveOrLoad(_file_to_saveload.name, _file_to_saveload.file_op, _file_to_saveload.ftype.detailed, NO_DIRECTORY) : load->filter == nullptr ? SaveOrLoad(load->filename, load->operation, load->type, load->subdir) : LoadWithFilter(std::move(load->filter)); }); return result; },
		.network_actions = [](OpenTTDSessionFrame *f) noexcept { return &f->network_actions; },
		.post_ai = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [] { Command<CMD_COMPANY_CTRL>::Post(CCA_NEW_AI, CompanyID::Invalid(), CRR_NONE, INVALID_CLIENT_ID); }); },
		.real_time = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [=] { RustSessionRealtime(); }); },
		.road_begin = [](OpenTTDSessionFrame *f) noexcept -> const OpenTTDRoadCommandContext * { return &f->road.emplace().view; },
		.road_end = [](OpenTTDSessionFrame *f) noexcept { f->road.reset(); },
		.save = [](OpenTTDSessionFrame *f) noexcept { SaveOrLoadResult result = SL_ERROR; SessionException(f, [&] { result = SaveOrLoad(_file_to_saveload.name, SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY); }); return result; },
		.scan = [](OpenTTDSessionFrame *f, NewGRFScanCallback *callback) noexcept { return SessionException(f, [=] { ScanNewGRFFiles(callback); }); },
		.state_frame_begin = [](OpenTTDSessionFrameStorage *storage) noexcept { return new (storage) OpenTTDSessionFrame; },
		.state_frame_end = [](OpenTTDSessionFrame *parent, OpenTTDSessionFrame *f) noexcept { parent->exception = f->exception; std::destroy_at(f); return !parent->exception; },
		.tick_timer = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [] { TimerManager<TimerGameTick>::Elapsed(1); }); },
		.tile_loop_begin = [](OpenTTDSessionFrame *f) noexcept -> const OpenTTDGenerationLoop * { return &f->loop.emplace().view; },
		.tile_loop_end = [](OpenTTDSessionFrame *f) noexcept { f->loop.reset(); },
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
