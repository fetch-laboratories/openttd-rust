/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file session.cpp Canonical native aliases, pause command reentry, animated tiles and the save/load chunk registry. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../rust/session_ffi.h"
#include "../command_type.h"
#include "../core/backup_type.hpp"
#include "../rust/session_native.hpp"
#include "../rust/framerate_ffi.h"
#include "../saveload/saveload_internal.h"
#include "../animated_tile_map.h"
#include "../rust/clock_ffi.h"
#include "../rust/shared_services_table.h"
#include "../../tools/simulation/session-fixture.hpp"
#include "fixture_map.hpp"
#include <thread>
static uint session_queries;
/** The flags of an executed command, as CmdPause passes their base. */
static const uint16_t session_execute = DoCommandFlags{DoCommandFlag::Execute}.base();
TEST_CASE("Session pause - native aliases and serialized commands")
{
	AutoRestoreBackup<GameMode> mode(_game_mode, _game_mode);
	AutoRestoreBackup<SwitchMode> switching(_switch_mode, _switch_mode);
	AutoRestoreBackup<PauseModes> paused(_pause_mode, _pause_mode);
	const auto *mode_address = &_game_mode;
	const auto *switch_address = &_switch_mode;
	const auto *pause_address = &_pause_mode;
	std::thread first([] { _game_mode = GM_EDITOR; _switch_mode = SM_RELOADGAME; _pause_mode = PauseMode::Normal; }); first.join();
	CHECK(_game_mode == GM_EDITOR); CHECK(_switch_mode == SM_RELOADGAME); CHECK(_pause_mode == PauseMode::Normal);
	std::thread second([&] {
		CHECK(mode_address == &_game_mode); CHECK(switch_address == &_switch_mode); CHECK(pause_address == &_pause_mode);
		CHECK(openttd_rust_session_storage() == &GetRustSessionState());
		CHECK(_game_mode == GM_EDITOR); CHECK(_switch_mode == SM_RELOADGAME); CHECK(_pause_mode == PauseMode::Normal);
	}); second.join();
	auto services = GetRustSessionServices();
	session_queries = 0;
	services.pause_query = [](OpenTTDByteSpan, OpenTTDByteSpan) noexcept { session_queries++; };
	services.pause_change = [](uint8_t, PauseMode) noexcept {};
	_pause_mode = PauseMode::Normal;
	std::thread command([&] { CHECK(openttd_rust_session_pause(&services, session_execute, PauseMode::GameScript, true)); }); command.join();
	CHECK(_pause_mode.base() == 0x21);
	_pause_mode = PauseMode::Error;
	CHECK(openttd_rust_session_pause(&services, session_execute, PauseMode::Normal, false));
	CHECK(_pause_mode == PauseMode::Error); CHECK(session_queries == 1);
}
static const OpenTTDSessionServices *session_reentry;
static bool session_nested;
TEST_CASE("Session pause - native callback sees live state and can reenter")
{
	AutoRestoreBackup<PauseModes> paused(_pause_mode, {});
	auto services = GetRustSessionServices(); session_reentry = &services; session_nested = false;
	services.pause_change = [](uint8_t previous, PauseMode mode) noexcept {
		if (session_nested) { CHECK(previous == 1); CHECK(mode == PauseMode::GameScript); return; }
		CHECK(previous == 0); CHECK(_pause_mode == PauseMode::Normal);
		session_nested = true;
		CHECK(openttd_rust_session_pause(session_reentry, session_execute, PauseMode::GameScript, true));
	};
	CHECK(openttd_rust_session_pause(&services, session_execute, PauseMode::Normal, true));
	CHECK(_pause_mode.base() == 0x21); CHECK(session_nested);
	session_reentry = nullptr;
}
static SaveOrLoadResult session_load_result;
static bool session_dedicated;
TEST_CASE("Session load - original restoration and callback partial effects")
{
	AutoRestoreBackup<GameMode> mode(_game_mode, GM_NORMAL);
	AutoRestoreBackup<SwitchMode> switching(_switch_mode, SM_NONE);
	AutoRestoreBackup<PauseModes> paused(_pause_mode, {});
	struct RestoreExit { bool value; ~RestoreExit() { _exit_game = this->value; } } exit{_exit_game.load()};
	_exit_game = false;
	auto services = GetRustSessionServices();
	static OpenTTDWorldServices world;
	world = *services.world();
	world.dedicated = []() noexcept { return session_dedicated; };
	services.world = []() noexcept -> const OpenTTDWorldServices * { return &world; };
	/* The current file is a savegame load, as SafeLoad asserts. */
	services.load_arguments = [](OpenTTDSessionLoad *) noexcept { return OpenTTDSessionLoadArguments{SLO_LOAD, DFT_GAME_FILE, false}; };
	services.load = [](OpenTTDSessionFrame *, OpenTTDSessionLoad *) noexcept {
		CHECK(_game_mode == GM_EDITOR);
		_game_mode = GM_BOOTSTRAP; _switch_mode = SM_EDITOR; _pause_mode = PauseMode::LinkGraph;
		return session_load_result;
	};
	OpenTTDSessionFrame frame;
	session_dedicated = false; session_load_result = SL_ERROR;
	CHECK_FALSE(openttd_rust_session_safe_load(&services, &frame, nullptr, GM_EDITOR));
	CHECK(_game_mode == GM_NORMAL); CHECK(_switch_mode == SM_EDITOR); CHECK(_pause_mode == PauseMode::LinkGraph);
	session_load_result = SL_OK;
	CHECK(openttd_rust_session_safe_load(&services, &frame, nullptr, GM_EDITOR));
	CHECK(_game_mode == GM_BOOTSTRAP);
	_game_mode = GM_MENU; session_dedicated = true; session_load_result = SL_ERROR;
	CHECK_FALSE(openttd_rust_session_safe_load(&services, &frame, nullptr, GM_EDITOR));
	CHECK(_game_mode == GM_BOOTSTRAP); CHECK(_exit_game.load());
}

/* The game's framerate table is bound before main: binding it again returns it, where an
 * unbound game returns null for the discarding table. Retires with framerate_gui.cpp's port. */
TEST_CASE("Session framerate - the game binds the native table")
{
	CHECK(openttd_rust_framerate_bind(&GetRustFramerateServices()) == &GetRustFramerateServices());
}
TEST_CASE("Save/load registry - the Rust list holds each native chunk record once, in the original's order")
{
	/* The records come in the order of the original's tables; the Rust list names every chunk. */
	std::span<const OpenTTDSaveLoadChunk> records = ChunkHandlers();
	std::set<uint32_t> ids;
	std::vector<uint32_t> natives;
	uint8_t native = 0;
	for (size_t i = 0;; i++) {
		uint32_t id = openttd_rust_saveload_chunk_entry(i, &native);
		if (id == 0) break;
		CHECK(ids.insert(id).second);
		if (native != 0) natives.push_back(id);
	}
	REQUIRE(natives.size() == records.size());
	for (size_t i = 0; i < records.size(); i++) CHECK(records[i].id == natives[i]);
}
TEST_CASE("Animated tiles - ordered queue and partial native load publication")
{
	std::vector<uint32_t> saved;
	for (size_t i = 0; i < openttd_rust_animation_count(); ++i) saved.push_back(openttd_rust_animation_at(i));
	auto shared = OpenTTDSharedServices{};
	/* Four tiles: tile 2 is clear and may not animate, the others are houses. */
	const OpenTTDFixtureMap map{1, 4};
	for (uint32_t t = 0; t < 4; ++t) map.base[t].type = (t == 2 ? MP_CLEAR : MP_HOUSE) << 4;
	shared.map = &map.statics;
	auto services = OpenTTDAnimationServices{};
	services.shared = &shared;
	RustAnimationScope scope(services);
	/* The animated-tile state in the low bits of the fixture map's m6. */
	auto state = [&map](uint32_t t) { return static_cast<AnimatedTileState>(GB(map.extended[t].m6, 0, 2)); };
	openttd_rust_animation_initialize();
	for (uint32_t t : {1, 2, 3}) openttd_rust_animation_add(t, false);
	openttd_rust_animation_delete(1, false);
	openttd_rust_animation_add(1, false); // Reactivation keeps its original position.
	CHECK(openttd_rust_animation_count() == 3);
	openttd_rust_animation_delete(2, true);
	CHECK(openttd_rust_animation_at(0) == 1);
	CHECK(openttd_rust_animation_at(1) == 3);
	openttd_rust_animation_delete(1, false); SB(map.extended[3].m6, 0, 2, to_underlying(AnimatedTileState::None));
	{
		SessionFixture unrelated;
		CHECK(unrelated.Run(GM_NORMAL));
		CHECK(openttd_rust_animation_count() == 2);
		CHECK(state(1) == AnimatedTileState::Deleted);
		CHECK(state(3) == AnimatedTileState::None);
	}
	SessionFixture fixture;
	fixture.animate = true;
	auto clock = GetRustClockServices();
	clock.shared = &fixture.shared; // The fixture's settings catalog freezes the calendar.
	fixture.services.clock = &clock;
	fixture.services.check_caches = SessionFixture::Nothing;
	fixture.services.company_begin = SessionFixture::FrameNothing;
	fixture.services.console_exception = [](OpenTTDSessionFrame *) noexcept -> OpenTTDConsoleException * { return nullptr; };
	fixture.services.failed = [](OpenTTDSessionFrame *) noexcept { return false; };
	fixture.services.tick_timer = [](OpenTTDSessionFrame *) noexcept { return false; };
	// Stop at the real tick-timer exception boundary after processing animation.
	CHECK_FALSE(fixture.Run(GM_NORMAL));
	CHECK(openttd_rust_animation_count() == 0);
	{
		SessionFixture after_failure;
		CHECK(after_failure.Run()); // The prior injected failure leaves no storage mode behind.
	}
	try {
		RustAnimationSave loading(true);
		RustAnimationSave::Tiles().resize(3);
		RustAnimationSave::Tiles()[0] = TileIndex{3};
		throw 17; // SlCopy/SlGlobList/SlError unwind entirely on native frames.
	} catch (int) {}
	CHECK(openttd_rust_animation_count() == 3);
	CHECK(openttd_rust_animation_at(0) == 3);
	CHECK(openttd_rust_animation_at(1) == 0);
	CHECK(RustAnimationSave::active == nullptr);
	openttd_rust_animation_initialize();
	for (uint32_t t : {1, 2, 1, 3}) openttd_rust_animation_append(t);
	openttd_rust_animation_afterload_remove_invalid();
	openttd_rust_animation_afterload_set_state();
	CHECK(openttd_rust_animation_count() == 2);
	CHECK(openttd_rust_animation_at(0) == 1);
	CHECK(openttd_rust_animation_at(1) == 3);
	CHECK((state(1) == AnimatedTileState::Animated && state(2) == AnimatedTileState::None && state(3) == AnimatedTileState::Animated));
	openttd_rust_animation_initialize();
	for (uint32_t t : saved) openttd_rust_animation_append(t);
}
