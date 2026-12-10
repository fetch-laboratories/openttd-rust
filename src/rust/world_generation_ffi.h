/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file world_generation_ffi.h Complete world-generation lifecycle boundary. */
#ifndef RUST_WORLD_GENERATION_FFI_H
#define RUST_WORLD_GENERATION_FFI_H
#include "landscape_generation_ffi.h"
#include "town_founding_ffi.h"
#include "industry_ffi.h"
#include "object_ffi.h"
#include "engine_ffi.h"
#include "disaster_ffi.h"
#include "clock_ffi.h"
struct OpenTTDWorldFrame;
struct OpenTTDWorldSetupFrame;
struct OpenTTDSessionServices;
struct OpenTTDSessionFrame;
struct OpenTTDWorldLandscape { OpenTTDGenerationFrame *frame; const OpenTTDHeightmapInput *decoder; };
struct OpenTTDWorldTown { OpenTTDTownFoundingFrame *frame; OpenTTDTownNameFrame *names; const OpenTTDRoadCommandContext *road; };
struct OpenTTDWorldObject { OpenTTDCommandCost *out, *tmp, *aux; };
/* All calls are serialized by the game-state mutex. Progress may yield; no map
 * descriptor or owner borrow spans it. Ordinary native exceptions stay in the
 * call-local frame; Rust returns before a non-abort exception is rethrown. */
struct OpenTTDWorldServices {
	/* Tables. */
	const OpenTTDDisasterServices *disasters;
	const OpenTTDEngineServices *engines;
	const OpenTTDIndustryServices *industry;
	const OpenTTDIndustryGenerationServices *industry_generation;
	const OpenTTDLandscapeGenerationServices *landscape;
	const OpenTTDObjectServices *objects;
	const OpenTTDTownFoundingServices *town;

	/* Leaves: one call to a native body or one member operation on a C++ global. */
	void (*advance_tick)() noexcept OPENTTD_SERVICE_DEFAULT(advance_tick);
	void (*busy)(bool) noexcept OPENTTD_SERVICE_DEFAULT(busy);
	void (*close_windows)() noexcept OPENTTD_SERVICE_DEFAULT(close_windows);
	void (*count_land)() noexcept OPENTTD_SERVICE_DEFAULT(count_land);
	bool (*dedicated)() noexcept OPENTTD_SERVICE_DEFAULT(dedicated);
	bool (*exit_game)() noexcept OPENTTD_SERVICE_DEFAULT(exit_game);
	void (*hide_windows)() noexcept OPENTTD_SERVICE_DEFAULT(hide_windows);
	uint32_t (*interactive_random)() noexcept OPENTTD_SERVICE_DEFAULT(interactive_random);
	bool (*modal)() noexcept OPENTTD_SERVICE_DEFAULT(modal);
	void (*place_cursor)() noexcept OPENTTD_SERVICE_DEFAULT(place_cursor);
	void (*prepare_progress)() noexcept OPENTTD_SERVICE_DEFAULT(prepare_progress);
	void (*random_seed)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(random_seed);
	void (*randomizers)() noexcept OPENTTD_SERVICE_DEFAULT(randomizers);
	void (*reset_object)() noexcept OPENTTD_SERVICE_DEFAULT(reset_object);
	void (*reset_windows)() noexcept OPENTTD_SERVICE_DEFAULT(reset_windows);
	bool (*script_exists)() noexcept OPENTTD_SERVICE_DEFAULT(script_exists);
	bool (*script_sleeping)() noexcept OPENTTD_SERVICE_DEFAULT(script_sleeping);
	void (*scroll)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(scroll);
	void (*set_exit)() noexcept OPENTTD_SERVICE_DEFAULT(set_exit);
	void (*set_modal)(bool) noexcept OPENTTD_SERVICE_DEFAULT(set_modal);
	void (*setup_windows)() noexcept OPENTTD_SERVICE_DEFAULT(setup_windows);
	void (*show_error)() noexcept OPENTTD_SERVICE_DEFAULT(show_error);
	void (*show_grf_error)() noexcept OPENTTD_SERVICE_DEFAULT(show_grf_error);
	void (*show_progress)() noexcept OPENTTD_SERVICE_DEFAULT(show_progress);
	void (*show_windows)() noexcept OPENTTD_SERVICE_DEFAULT(show_windows);
	void (*startup_companies)() noexcept OPENTTD_SERVICE_DEFAULT(startup_companies);
	void (*string_widths)() noexcept OPENTTD_SERVICE_DEFAULT(string_widths);
	void (*unshow_error)() noexcept OPENTTD_SERVICE_DEFAULT(unshow_error);

	/* The frame's services, which catch into the frame or hold native storage for one phase. */
	bool (*callback)(OpenTTDWorldFrame *, GWDoneProc *) noexcept OPENTTD_SERVICE_DEFAULT(callback);
	bool (*company_valid)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(company_valid);
	uint8_t (*exception_kind)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(exception_kind);
	bool (*increase_progress)(OpenTTDWorldFrame *, GenWorldProgress) noexcept OPENTTD_SERVICE_DEFAULT(increase_progress);
	OpenTTDIndustryGenerationContext * (*industry_begin)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(industry_begin);
	void (*industry_end)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(industry_end);
	bool (*initialize)(OpenTTDWorldSetupFrame *, uint32_t, uint32_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(initialize);
	OpenTTDWorldLandscape (*landscape_begin)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(landscape_begin);
	bool (*landscape_end)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(landscape_end);
	bool (*load_sprites)(OpenTTDWorldSetupFrame *) noexcept OPENTTD_SERVICE_DEFAULT(load_sprites);
	OpenTTDWorldObject (*object_begin)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(object_begin);
	void (*object_end)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(object_end);
	void (*restore_company)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(restore_company);
	bool (*save)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(save);
	bool (*script_loop)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(script_loop);
	bool (*script_start)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(script_start);
	bool (*session_end)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(session_end);
	OpenTTDSessionFrame *(*session_frame)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(session_frame);
	bool (*set_progress)(OpenTTDWorldFrame *, GenWorldProgress, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_progress);
	OpenTTDWorldTown (*town_begin)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(town_begin);
	bool (*town_end)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(town_end);
	void (*trash_company)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(trash_company);
	void (*tree_end)(OpenTTDWorldFrame *) noexcept OPENTTD_SERVICE_DEFAULT(tree_end);
};
const OpenTTDWorldServices &GetRustWorldServices() noexcept;
extern "C" {
void openttd_rust_world_request_abort();
uint8_t openttd_rust_world_aborted_abi(const OpenTTDWorldServices *);
extern "C++" inline bool openttd_rust_world_aborted(const OpenTTDWorldServices *a0) { return openttd_rust_world_aborted_abi(a0) != 0; }
uint8_t openttd_rust_world_handle_abort_abi(const OpenTTDWorldServices *, OpenTTDWorldFrame *);
extern "C++" inline bool openttd_rust_world_handle_abort(const OpenTTDWorldServices *a0, OpenTTDWorldFrame *a1) { return openttd_rust_world_handle_abort_abi(a0, a1) != 0; }
uint8_t openttd_rust_generate_world_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *, GenWorldMode, uint32_t, uint32_t, bool, GWDoneProc *const *);
extern "C++" inline bool openttd_rust_generate_world(const OpenTTDSessionServices *a0, OpenTTDSessionFrame *a1, GenWorldMode a2, uint32_t a3, uint32_t a4, bool a5, GWDoneProc *const *a6) { return openttd_rust_generate_world_abi(a0, a1, a2, a3, a4, a5, a6) != 0; }
}
#endif /* RUST_WORLD_GENERATION_FFI_H */
