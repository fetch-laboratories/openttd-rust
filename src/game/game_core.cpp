/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file game_core.cpp Implementation of Game: the facades of the Rust Game Script core (`game.rs`). */

#include "../stdafx.h"
#include "game.hpp"
#include "game_scanner.hpp"
#include "game_instance.hpp"
#include "game_info.hpp"
#include "../script/api/script_object.hpp"
#include "../rust/script_core_ffi.h"

#include "../safeguards.h"

/* static */ void Game::Initialize()
{
	RustScriptFrame([](ScriptUnwind *unwind) { openttd_rust_game_initialize(unwind); });
}

/* static */ void Game::StartNew()
{
	RustScriptFrame([](ScriptUnwind *unwind) { openttd_rust_game_start_new(unwind); });
}

/* static */ void Game::Uninitialize(bool keepConfig)
{
	RustScriptFrame([=](ScriptUnwind *unwind) { openttd_rust_game_uninitialize(unwind, keepConfig); });
}

/* static */ void Game::Pause()
{
	openttd_rust_game_pause();
}

/* static */ void Game::Unpause()
{
	openttd_rust_game_unpause();
}

/* static */ bool Game::IsPaused()
{
	return openttd_rust_game_is_paused() != 0;
}

/* static */ void Game::NewEvent(ScriptEvent *event)
{
	ScriptObjectRef counter(event);
	openttd_rust_game_new_event(event);
}

/* static */ GameInfo *Game::GetInfo()
{
	OpenTTDScriptInfo *info = RustGameCore().info;
	return info == nullptr ? nullptr : static_cast<GameInfo *>(info->shell);
}

/* static */ void Game::Rescan()
{
	RustScriptFrame([](ScriptUnwind *unwind) { openttd_rust_game_rescan(unwind); });
}

/* static */ void Game::Save()
{
	RustScriptFrame([](ScriptUnwind *unwind) { openttd_rust_game_save(unwind); });
}

/* static */ void Game::GetConsoleList(std::string &output, bool newest_only)
{
	Game::GetScannerInfo()->GetConsoleList(output, newest_only);
}

/* static */ void Game::GetConsoleLibraryList(std::string &output)
{
	Game::GetScannerLibrary()->GetConsoleList(output, true);
}

/* static */ const ScriptInfoList *Game::GetInfoList()
{
	return Game::GetScannerInfo()->GetInfoList();
}

/* static */ const ScriptInfoList *Game::GetUniqueInfoList()
{
	return Game::GetScannerInfo()->GetUniqueInfoList();
}

/* static */ GameLibrary *Game::FindLibrary(const std::string &library, int version)
{
	return Game::GetScannerLibrary()->FindLibrary(library, version);
}

/* static */ GameInstance *Game::GetInstance()
{
	OpenTTDScriptHost *host = RustGameCore().instance;
	return host == nullptr ? nullptr : static_cast<GameInstance *>(host->instance);
}

/* static */ void Game::ResetInstance()
{
	openttd_rust_game_reset_instance();
}

/**
 * Check whether we have an Game (library) with the exact characteristics as ci.
 * @param ci the characteristics to search on (shortname and md5sum)
 * @param md5sum whether to check the MD5 checksum
 * @return true iff we have an Game (library) matching.
 */
/* static */ bool Game::HasGame(const ContentInfo &ci, bool md5sum)
{
	return Game::GetScannerInfo()->HasScript(ci, md5sum);
}

/* static */ bool Game::HasGameLibrary(const ContentInfo &ci, bool md5sum)
{
	return Game::GetScannerLibrary()->HasScript(ci, md5sum);
}

/* static */ GameScannerInfo *Game::GetScannerInfo()
{
	return static_cast<GameScannerInfo *>(RustGameCore().scanner_info);
}
/* static */ GameScannerLibrary *Game::GetScannerLibrary()
{
	return static_cast<GameScannerLibrary *>(RustGameCore().scanner_library);
}
