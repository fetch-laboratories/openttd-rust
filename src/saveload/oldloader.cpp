/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file oldloader.cpp Functions for handling of TTO/TTD/TTDP savegames. */

#include "../stdafx.h"
#include "../debug.h"
#include "../strings_type.h"
#include "../fileio_func.h"
#include "saveload_internal.h"
#include "oldloader.h"

#include "table/strings.h"

#include "../rust/oldloader_table.h"
#include "../rust/services_ffi.h"
#include "../rust/service_table_check.hpp"
#include "abi-visit-OpenTTDOldLoaderServices.hpp"

#include "../safeguards.h"

static_assert(OC_SIMPLE == 0 && OC_NULL == 1 && OC_CHUNK == 2 && OC_ASSERT == 3 && OC_TTD == 1 << 4 && OC_TTO == 1 << 5 && OC_END == 0);
static_assert(OC_VAR_I8 == 1 << 8 && OC_VAR_U8 == 2 << 8 && OC_VAR_I16 == 3 << 8 && OC_VAR_U16 == 4 << 8 && OC_VAR_I32 == 5 << 8 && OC_VAR_U32 == 6 << 8 && OC_VAR_I64 == 7 << 8 && OC_VAR_U64 == 8 << 8);
static_assert(OC_FILE_I8 == 1 << 16 && OC_FILE_U8 == 2 << 16 && OC_FILE_I16 == 3 << 16 && OC_FILE_U16 == 4 << 16 && OC_FILE_I32 == 5 << 16 && OC_FILE_U32 == 6 << 16);
static_assert(SGT_TTD == 0 && SGT_TTDP1 == 1 && SGT_TTDP2 == 2 && SGT_TTO == 4 && SGT_INVALID == 0xFF);
static_assert(std::is_same_v<StringID, uint32_t> && STR_NULL == 0);

/**
 * Run LoadTTDMain or LoadTTOMain, an original sequence C++ still owns, for Rust's load, which no exception may cross.
 * @return Whether the procedure returned true or false, or that it threw.
 */
template <bool (*Main)(LoadgameState &ls)>
static uint8_t OPENTTD_RUST_CALL OldMainFrame(LoadgameState *ls) noexcept
{
	try {
		return Main(*ls) ? OPENTTD_RUST_OLD_CHUNK_DONE : OPENTTD_RUST_OLD_CHUNK_FAILED;
	} catch (...) {
		return OPENTTD_RUST_OLD_CHUNK_THREW;
	}
}

static const OpenTTDOldLoaderServices &GetRustOldLoaderServices() noexcept
{
	static const OpenTTDOldLoaderServices services{
		.load_ttd_main = OldMainFrame<LoadTTDMain>,
		.load_tto_main = OldMainFrame<LoadTTOMain>,
		.map_allocate = RustMapAllocate,
		.savegame_type = &_savegame_type,
		.shared = &GetRustSharedServices(),
		.ttdp_version = &_ttdp_version,
	};
	return services;
}
bool CheckAbi_oldloader() { return AbiServicesComplete(GetRustOldLoaderServices()); }

/**
 *
 * Reads a byte from the buffer and decompress if needed
 *
 */
/** Run one of Rust's reader exports; throws where the original's reads throw. */
template <typename T>
static T ReadValue(LoadgameState &ls, uint8_t (OPENTTD_RUST_CALL *read)(LoadgameState *, T *))
{
	T value;
	if (read(&ls, &value) == 0) throw std::exception();
	return value;
}

uint8_t ReadByte(LoadgameState &ls)
{
	return ReadValue(ls, openttd_rust_oldloader_read_byte);
}

uint16_t ReadUint16(LoadgameState &ls)
{
	return ReadValue(ls, openttd_rust_oldloader_read_uint16);
}

uint32_t ReadUint32(LoadgameState &ls)
{
	return ReadValue(ls, openttd_rust_oldloader_read_uint32);
}

/**
 *
 * Loads a chunk from the old savegame
 *
 */
bool LoadChunk(LoadgameState &ls, void *base, const OldChunks *chunks)
{
	switch (openttd_rust_oldloader_load_chunk(&ls, base, chunks)) {
		case OPENTTD_RUST_OLD_CHUNK_DONE: return true;
		case OPENTTD_RUST_OLD_CHUNK_FAILED: return false;
		default: throw std::exception();
	}
}

bool LoadOldSaveGame(std::string_view file)
{
	/* Open file */
	std::optional<FileHandle> f = FioFOpenFile(file, "rb", NO_DIRECTORY);

	StringID error = openttd_rust_oldloader_load(&GetRustOldLoaderServices(), f.has_value() ? static_cast<FILE *>(*f) : nullptr, file.data(), file.size());
	if (error == STR_NULL) return true;

	SetSaveLoadError(error);
	return false;
}

std::string GetOldSaveGameName(std::string_view file)
{
	auto f = FioFOpenFile(file, "rb", NO_DIRECTORY);
	if (!f.has_value()) return {};

	std::string name;
	openttd_rust_oldloader_save_game_name(*f, [](void *target, const uint8_t *bytes, size_t length) noexcept {
		static_cast<std::string *>(target)->assign(reinterpret_cast<const char *>(bytes), length);
	}, &name);
	return name;
}
