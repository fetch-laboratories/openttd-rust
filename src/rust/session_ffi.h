/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file session_ffi.h Simulation-session control and named native exception frames. */
#ifndef RUST_SESSION_FFI_H
#define RUST_SESSION_FFI_H
#include "world_generation_ffi.h"
#include "vehicle_ffi.h"
#include "vehicle_scheduler_table.h"
#include "linkgraph_schedule_ffi.h"
#include "../fios.h"
#include "../saveload/saveload.h"
#include "station_service_ffi.h"
#include "vehicle_visits_ffi.h"
#include "news_ffi.h"
#include "../strings_type.h"
struct NewGRFScanCallback;
struct OpenTTDSessionFrame;
struct OpenTTDNetworkActionsStorage;
struct OpenTTDSessionLoad;
struct OpenTTDNetworkFrameServices;
struct OpenTTDEngineLoadingServices;
struct Company;
/* Native objects are placement-constructed here; Rust never interprets the bytes. */
struct alignas(16) OpenTTDSessionFrameStorage { std::byte storage[4096]; };
struct alignas(16) OpenTTDWorldFrameStorage { std::byte storage[8192]; };
/** The parameters of SafeLoad its assertions read: fop, dft and whether lf is set. */
struct OpenTTDSessionLoadArguments { SaveLoadOperation fop; DetailedFileType dft; bool filter; };
/* Serialized entries; native resource/exception frames live on their callers' stacks.
 * No state access spans a callback, progress yield, reset or network reentry. The
 * groups are the tables, the addresses, the leaves and the frame's services. */
struct OpenTTDSessionServices {
	const OpenTTDClockServices *clock;
	const OpenTTDCompanyServices *company;
	const OpenTTDEngineLoadingServices *engines;
	OpenTTDIndustryBuilder *industry_builder;
	const OpenTTDStationLinks *links;
	const OpenTTDNetworkFrameServices *network;
	const OpenTTDScheduleServices *schedule;
	const OpenTTDSharedServices *shared;
	const OpenTTDStationServices *station;
	const OpenTTDTownLeaves *town;
	const OpenTTDTreeServices *trees;
	const OpenTTDVehicleVisits *visits;
	const OpenTTDWorldServices *(*world)() noexcept OPENTTD_SERVICE_DEFAULT(world);

	bool *cursor_fix_at;
	const uint8_t *display_opt;
	const AbstractFileType *file_to_saveload_abstract;
	bool *is_network_server;
	int32_t *newgame_starting_year;

	void (*ask_survey)() noexcept OPENTTD_SERVICE_DEFAULT(ask_survey);
	void (*autosave_frequency)(bool) noexcept OPENTTD_SERVICE_DEFAULT(autosave_frequency);
	void (*check_caches)() noexcept OPENTTD_SERVICE_DEFAULT(check_caches);
	void (*check_glyphs)() noexcept OPENTTD_SERVICE_DEFAULT(check_glyphs);
	bool (*fallback_sound_warning)() noexcept OPENTTD_SERVICE_DEFAULT(fallback_sound_warning);
	void (*fix_title_zoom)() noexcept OPENTTD_SERVICE_DEFAULT(fix_title_zoom);
	void (*generate_id)() noexcept OPENTTD_SERVICE_DEFAULT(generate_id);
	void (*get_save_load_error_message)(OpenTTDRustStringSink, void *) noexcept OPENTTD_SERVICE_DEFAULT(get_save_load_error_message);
	void (*get_save_load_error_type)(OpenTTDRustStringSink, void *) noexcept OPENTTD_SERVICE_DEFAULT(get_save_load_error_type);
	bool (*has_gui)() noexcept OPENTTD_SERVICE_DEFAULT(has_gui);
	void (*joining_social)() noexcept OPENTTD_SERVICE_DEFAULT(joining_social);
	void (*kill_ai)() noexcept OPENTTD_SERVICE_DEFAULT(kill_ai);
	void (*leave_survey)() noexcept OPENTTD_SERVICE_DEFAULT(leave_survey);
	OpenTTDSessionLoadArguments (*load_arguments)(OpenTTDSessionLoad *) noexcept OPENTTD_SERVICE_DEFAULT(load_arguments);
	void (*load_config)() noexcept OPENTTD_SERVICE_DEFAULT(load_config);
	void (*music)() noexcept OPENTTD_SERVICE_DEFAULT(music);
	bool (*network_available)() noexcept OPENTTD_SERVICE_DEFAULT(network_available);
	void (*network_background)() noexcept OPENTTD_SERVICE_DEFAULT(network_background);
	void (*news)() noexcept OPENTTD_SERVICE_DEFAULT(news);
	void (*palette)() noexcept OPENTTD_SERVICE_DEFAULT(palette);
	void (*pause_change)(uint8_t, PauseMode) noexcept OPENTTD_SERVICE_DEFAULT(pause_change);
	void (*pause_query)(OpenTTDByteSpan, OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(pause_query);
	void (*process_async_save)() noexcept OPENTTD_SERVICE_DEFAULT(process_async_save);
	void (*publish_old_settings)() noexcept OPENTTD_SERVICE_DEFAULT(publish_old_settings);
	void (*publish_settings)() noexcept OPENTTD_SERVICE_DEFAULT(publish_settings);
	void (*rail_gui)() noexcept OPENTTD_SERVICE_DEFAULT(rail_gui);
	void (*remote_messages)() noexcept OPENTTD_SERVICE_DEFAULT(remote_messages);
	void (*reset_ai_config)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(reset_ai_config);
	void (*reset_file_mode)() noexcept OPENTTD_SERVICE_DEFAULT(reset_file_mode);
	void (*reset_game_config)() noexcept OPENTTD_SERVICE_DEFAULT(reset_game_config);
	void (*reset_grf)(bool) noexcept OPENTTD_SERVICE_DEFAULT(reset_grf);
	void (*reset_session_stats)() noexcept OPENTTD_SERVICE_DEFAULT(reset_session_stats);
	void (*road_gui)() noexcept OPENTTD_SERVICE_DEFAULT(road_gui);
	bool (*scripts_enabled)() noexcept OPENTTD_SERVICE_DEFAULT(scripts_enabled);
	void (*set_company_settings)(Company *) noexcept OPENTTD_SERVICE_DEFAULT(set_company_settings);
	void (*set_sound_ini_set)() noexcept OPENTTD_SERVICE_DEFAULT(set_sound_ini_set);
	void (*settings_elrail)(bool) noexcept OPENTTD_SERVICE_DEFAULT(settings_elrail);
	void (*social_callbacks)() noexcept OPENTTD_SERVICE_DEFAULT(social_callbacks);
	void (*social_mode)(GameMode) noexcept OPENTTD_SERVICE_DEFAULT(social_mode);
	void (*sound)() noexcept OPENTTD_SERVICE_DEFAULT(sound);
	void (*sprite_lru)() noexcept OPENTTD_SERVICE_DEFAULT(sprite_lru);
	OpenTTDVehicleSchedulerTables (*vehicle_calendar_tables)() noexcept OPENTTD_SERVICE_DEFAULT(vehicle_calendar_tables);
	void (*window_tick)() noexcept OPENTTD_SERVICE_DEFAULT(window_tick);

	bool (*ai_script)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(ai_script);
	void (*company_begin)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(company_begin);
	void (*company_restore)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(company_restore);
	OpenTTDConsoleException * (*console_exception)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(console_exception);
	bool (*console_script)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(console_script);
	bool (*desync_save)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(desync_save);
	bool (*failed)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(failed);
	bool (*game_script)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(game_script);
	bool (*heightmap_screenshot)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(heightmap_screenshot);
	SaveOrLoadResult (*intro_load)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(intro_load);
	SaveOrLoadResult (*load)(OpenTTDSessionFrame *, OpenTTDSessionLoad *) noexcept OPENTTD_SERVICE_DEFAULT(load);
	OpenTTDNetworkActionsStorage *(*network_actions)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(network_actions);
	bool (*post_ai)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(post_ai);
	bool (*real_time)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(real_time);
	const OpenTTDRoadCommandContext *(*road_begin)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(road_begin);
	void (*road_end)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(road_end);
	SaveOrLoadResult (*save)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(save);
	bool (*scan)(OpenTTDSessionFrame *, NewGRFScanCallback *) noexcept OPENTTD_SERVICE_DEFAULT(scan);
	OpenTTDSessionFrame *(*state_frame_begin)(OpenTTDSessionFrameStorage *) noexcept OPENTTD_SERVICE_DEFAULT(state_frame_begin);
	bool (*state_frame_end)(OpenTTDSessionFrame *, OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(state_frame_end);
	bool (*tick_timer)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(tick_timer);
	const OpenTTDGenerationLoop * (*tile_loop_begin)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(tile_loop_begin);
	void (*tile_loop_end)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(tile_loop_end);
	void (*vehicle_end)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(vehicle_end);
	OpenTTDVehicleSchedulerTables (*vehicle_tick_begin)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(vehicle_tick_begin);
	OpenTTDWorldFrame *(*world_frame_begin)(OpenTTDWorldFrameStorage *) noexcept OPENTTD_SERVICE_DEFAULT(world_frame_begin);
	bool (*world_frame_end)(OpenTTDSessionFrame *, OpenTTDWorldFrame *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(world_frame_end);
	OpenTTDWorldSetupFrame *(*world_setup_begin)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(world_setup_begin);
	bool (*world_setup_end)(OpenTTDSessionFrame *) noexcept OPENTTD_SERVICE_DEFAULT(world_setup_end);

};
const OpenTTDSessionServices &GetRustSessionServices() noexcept;
EncodedString RustEncodedString(std::string_view bytes);
std::string_view RustEncodedBytes(const EncodedString &string) noexcept;
void RustAskUnsafeUnpause(OpenTTDByteSpan caption, OpenTTDByteSpan message) noexcept;
void RustSaveDesyncGame();
OpenTTDWorldFrame *RustWorldFrameBegin(OpenTTDWorldFrameStorage *) noexcept;
bool RustWorldFrameEnd(OpenTTDSessionFrame *, OpenTTDWorldFrame *, uint8_t) noexcept;
OpenTTDVehicleSchedulerTables RustVehicleSchedulerTables(OpenTTDCommandCost *refit = nullptr, OpenTTDCommandCost *temporary = nullptr, OpenTTDRoadCommandSlot *road_slot = nullptr) noexcept;
extern "C" {
uint8_t openttd_rust_session_generate_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *, GenWorldMode, uint32_t, uint32_t, bool, GWDoneProc *const *);
extern "C++" inline bool openttd_rust_session_generate(const OpenTTDSessionServices *a0, OpenTTDSessionFrame *a1, GenWorldMode a2, uint32_t a3, uint32_t a4, bool a5, GWDoneProc *const *a6) { return openttd_rust_session_generate_abi(a0, a1, a2, a3, a4, a5, a6) != 0; }
uint8_t openttd_rust_session_intro_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *, bool);
extern "C++" inline bool openttd_rust_session_intro(const OpenTTDSessionServices *a0, OpenTTDSessionFrame *a1, bool a2) { return openttd_rust_session_intro_abi(a0, a1, a2) != 0; }
void openttd_rust_session_settings(const OpenTTDSessionServices *);
uint8_t openttd_rust_session_switch_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *, SwitchMode);
extern "C++" inline bool openttd_rust_session_switch(const OpenTTDSessionServices *a0, OpenTTDSessionFrame *a1, SwitchMode a2) { return openttd_rust_session_switch_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_session_safe_load_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *, OpenTTDSessionLoad *, GameMode);
extern "C++" inline bool openttd_rust_session_safe_load(const OpenTTDSessionServices *a0, OpenTTDSessionFrame *a1, OpenTTDSessionLoad *a2, GameMode a3) { return openttd_rust_session_safe_load_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_session_state_loop_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *);
extern "C++" inline bool openttd_rust_session_state_loop(const OpenTTDSessionServices *a0, OpenTTDSessionFrame *a1) { return openttd_rust_session_state_loop_abi(a0, a1) != 0; }
uint8_t openttd_rust_session_game_loop_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *);
extern "C++" inline bool openttd_rust_session_game_loop(const OpenTTDSessionServices *a0, OpenTTDSessionFrame *a1) { return openttd_rust_session_game_loop_abi(a0, a1) != 0; }
uint8_t openttd_rust_session_scan_abi(NewGRFScanCallback *);
extern "C++" inline bool openttd_rust_session_scan(NewGRFScanCallback *a0) { return openttd_rust_session_scan_abi(a0) != 0; }
uint8_t openttd_rust_session_pause_abi(const OpenTTDSessionServices *, uint16_t, PauseMode, bool);
extern "C++" inline bool openttd_rust_session_pause(const OpenTTDSessionServices *a0, uint16_t a1, PauseMode a2, bool a3) { return openttd_rust_session_pause_abi(a0, a1, a2, a3) != 0; }
}
#endif
