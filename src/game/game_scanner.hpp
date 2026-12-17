/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file game_scanner.hpp declarations of the class for Game scanner */

#ifndef GAME_SCANNER_HPP
#define GAME_SCANNER_HPP

#include "../script/script_scanner.hpp"

class GameScannerInfo : public ScriptScanner {
public:
	GameScannerInfo() : ScriptScanner(ScriptInfoKind::GameInfo) {}
	void Initialize() override;

protected:
	std::string_view GetFileName() const override { return PATHSEP "info.nut"; }
	Subdirectory GetDirectory() const override { return GAME_DIR; }
	void RegisterAPI(class Squirrel &engine) override;
};


class GameScannerLibrary : public ScriptScanner {
public:
	GameScannerLibrary() : ScriptScanner(ScriptInfoKind::GameLibrary) {}
	void Initialize() override;

	/**
	 * Find a library in the pool.
	 * @param library The library name to find.
	 * @param version The version the library should have.
	 * @return The library if found, nullptr otherwise.
	 */
	class GameLibrary *FindLibrary(std::string_view library, int version);

protected:
	std::string_view GetFileName() const override { return PATHSEP "library.nut"; }
	Subdirectory GetDirectory() const override { return GAME_LIBRARY_DIR; }
	void RegisterAPI(class Squirrel &engine) override;
};

#endif /* GAME_SCANNER_HPP */
