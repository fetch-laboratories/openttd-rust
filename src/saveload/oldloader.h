/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file oldloader.h Declarations of structures and functions used in loader of old savegames */

#ifndef OLDLOADER_H
#define OLDLOADER_H

#include "saveload.h"
#include "../tile_type.h"
#include "../town_type.h"
#include "../rust/oldloader_ffi.h"

static const uint BUFFER_SIZE = 4096;

/* OldChunk-Type */
enum OldChunkType : uint32_t {
	OC_SIMPLE    = 0,
	OC_NULL      = 1,
	OC_CHUNK     = 2,
	OC_ASSERT    = 3,
	/* 4 bits allocated (16 max) */

	OC_TTD       = 1 << 4, ///< chunk is valid ONLY for TTD savegames
	OC_TTO       = 1 << 5, ///< -//- TTO (default is neither of these)
	/* 4 bits allocated */

	OC_VAR_I8    = 1 << 8,
	OC_VAR_U8    = 2 << 8,
	OC_VAR_I16   = 3 << 8,
	OC_VAR_U16   = 4 << 8,
	OC_VAR_I32   = 5 << 8,
	OC_VAR_U32   = 6 << 8,
	OC_VAR_I64   = 7 << 8,
	OC_VAR_U64   = 8 << 8,
	/* 8 bits allocated (256 max) */

	OC_FILE_I8   = 1 << 16,
	OC_FILE_U8   = 2 << 16,
	OC_FILE_I16  = 3 << 16,
	OC_FILE_U16  = 4 << 16,
	OC_FILE_I32  = 5 << 16,
	OC_FILE_U32  = 6 << 16,
	/* 8 bits allocated (256 max) */

	OC_INT8      = OC_VAR_I8   | OC_FILE_I8,
	OC_UINT8     = OC_VAR_U8   | OC_FILE_U8,
	OC_INT16     = OC_VAR_I16  | OC_FILE_I16,
	OC_UINT16    = OC_VAR_U16  | OC_FILE_U16,
	OC_INT32     = OC_VAR_I32  | OC_FILE_I32,
	OC_UINT32    = OC_VAR_U32  | OC_FILE_U32,

	OC_TILE      = OC_VAR_U32  | OC_FILE_U16,

	OC_END       = 0, ///< End of the whole chunk, all 32 bits set to zero
};

DECLARE_ENUM_AS_BIT_SET(OldChunkType)

/** An OC_CHUNK procedure: a native one in its OldChunkFrame, or a Rust export; returns an OPENTTD_RUST_OLD_CHUNK_* status. */
typedef uint8_t (OPENTTD_RUST_CALL OldChunkProc)(LoadgameState *ls, int num);
/** An OCL_SVAR entry's member address in its base record; Rust's LoadChunk calls it directly, so it may not throw. */
typedef void *(OPENTTD_RUST_CALL OffsetProc)(void *base) noexcept;

/* LoadgameState (the state of one load, which Rust owns) and OldChunks. */
#include "abi-record-oldloader.h"

/**
 * Run a native OC_CHUNK procedure for Rust's LoadChunk, which no exception may cross.
 * @return Whether the procedure returned true or false, or that it threw.
 */
template <bool (*Proc)(LoadgameState &ls, int num)>
uint8_t OPENTTD_RUST_CALL OldChunkFrame(LoadgameState *ls, int num) noexcept
{
	try {
		return Proc(*ls, num) ? OPENTTD_RUST_OLD_CHUNK_DONE : OPENTTD_RUST_OLD_CHUNK_FAILED;
	} catch (...) {
		return OPENTTD_RUST_OLD_CHUNK_THREW;
	}
}

uint8_t ReadByte(LoadgameState &ls);
Town *OPENTTD_RUST_CALL OldLoaderRemapTown(uint32_t old_town_index, uint32_t fallback) noexcept;
bool LoadChunk(LoadgameState &ls, void *base, const OldChunks *chunks);

bool LoadTTDMain(LoadgameState &ls);
bool LoadTTOMain(LoadgameState &ls);

/* Help:
 *  - OCL_SVAR: load 'type' to offset 'offset' in a struct of type 'base', which must also
 *       be given via base in LoadChunk() as real pointer
 *  - OCL_VAR: load 'type' to a global var
 *  - OCL_END: every struct must end with this
 *  - OCL_NULL: read 'amount' of bytes and send them to /dev/null or something
 *  - OCL_CHUNK: load another proc to load a part of the savegame, 'amount' times
 *  - OCL_RUST_CHUNK: the same with a Rust procedure, which needs no native frame
 *  - OCL_RUST_CCHUNK: OCL_RUST_CHUNK for the savegames of 'type' alone, as OCL_CCHUNK
 *  - OCL_ASSERT: to check if we are really at the place we expect to be.. because old savegames are too binary to be sure ;)
 */
#define OCL_SVAR(type, base, offset)         { type,                 1, nullptr, [] (void *b) noexcept -> void * { return std::addressof(static_cast<base *>(b)->offset); }, nullptr }
#define OCL_VAR(type, amount, pointer)       { type,            amount, pointer, nullptr, nullptr }
#define OCL_END()                            { OC_END,               0, nullptr, nullptr, nullptr }
#define OCL_CNULL(type, amount)              { OC_NULL | type,  amount, nullptr, nullptr, nullptr }
#define OCL_CCHUNK(type, amount, proc)       { OC_CHUNK | type, amount, nullptr, nullptr, &OldChunkFrame<proc> }
#define OCL_RUST_CHUNK(amount, proc)         { OC_CHUNK,        amount, nullptr, nullptr, proc }
#define OCL_RUST_CCHUNK(type, amount, proc)  { OC_CHUNK | type, amount, nullptr, nullptr, proc }
#define OCL_ASSERT(type, size)               { OC_ASSERT | type,     1, (void *)(size_t)size, nullptr, nullptr }
#define OCL_NULL(amount)        OCL_CNULL((OldChunkType)0, amount)
#define OCL_CHUNK(amount, proc) OCL_CCHUNK((OldChunkType)0, amount, proc)

#endif /* OLDLOADER_H */
