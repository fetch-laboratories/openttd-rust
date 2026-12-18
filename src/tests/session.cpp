/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file session.cpp Canonical native aliases, pause command reentry and the save/load chunk registry. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../rust/session_ffi.h"
#include "../command_type.h"
#include "../core/backup_type.hpp"
#include "../rust/session_native.hpp"
#include "../rust/framerate_ffi.h"
#include "../saveload/saveload_internal.h"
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
