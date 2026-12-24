/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file oldloader_ffi.h The Rust reader of TTO, TTD and TTDPatch savegames and the old loader's map parts. */
#ifndef RUST_OLDLOADER_FFI_H
#define RUST_OLDLOADER_FFI_H
#include <stddef.h>
#include <stdint.h>
#include "call_ffi.h"

struct LoadgameState;
struct OldChunks;
struct OpenTTDEngineServices;
struct OpenTTDOldLoaderServices;

/** What an OldChunks procedure, the main procedures' frames and openttd_rust_oldloader_load_chunk return. */
enum : uint8_t {
	OPENTTD_RUST_OLD_CHUNK_DONE = 0, ///< The procedure returned true.
	OPENTTD_RUST_OLD_CHUNK_FAILED = 1, ///< The procedure returned false.
	OPENTTD_RUST_OLD_CHUNK_THREW = 2, ///< The procedure threw; its frame caught and discarded the exception.
};

extern "C" {
/* LoadOldSaveGame after the facade opened the file (null when it did not): the StringID the facade passes to SetSaveLoadError, STR_NULL when the game loaded. */
uint32_t OPENTTD_RUST_CALL openttd_rust_oldloader_load(const OpenTTDOldLoaderServices *services, void *file, const char *name, size_t name_length);
/* GetOldSaveGameName on the open file: sink(target, ...) receives the name. */
void OPENTTD_RUST_CALL openttd_rust_oldloader_save_game_name(void *file, void (OPENTTD_RUST_CALL *sink)(void *target, const uint8_t *bytes, size_t length) noexcept, void *target);
/* The ReadByte facade's body: 1 with the value, 0 where the original throws. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_read_byte(LoadgameState *ls, uint8_t *value);
/* The LoadChunk facade's body: an OPENTTD_RUST_OLD_CHUNK_* status. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_chunk(LoadgameState *ls, void *base, const OldChunks *chunks);
void OPENTTD_RUST_CALL openttd_rust_oldloader_fix_ttd_map_array(LoadgameState *ls);
/* 1 when converted, 0 when FixTTOMapArray returns false. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_fix_tto_map_array(LoadgameState *ls);
/* 1 when converted, 0 when FixTTOEngines returns false. */
uint8_t openttd_rust_oldloader_fix_tto_engines(const OpenTTDEngineServices *services);
/* main_chunk's engine procedures, with no native frame. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_engine(LoadgameState *ls, int num);
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_engine_name(LoadgameState *ls, int num);
/* main_chunk's industry procedure, with no native frame. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_industry(LoadgameState *ls, int num);
/* main_chunk's station procedure, with no native frame. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_station(LoadgameState *ls, int num);
/* main_chunk's town and depot procedures, with no native frame. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_town(LoadgameState *ls, int num);
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_depot(LoadgameState *ls, int num);
/* FixTTDDepots and FixOldTowns. */
void OPENTTD_RUST_CALL openttd_rust_oldloader_fix_ttd_depots(LoadgameState *ls);
void OPENTTD_RUST_CALL openttd_rust_oldloader_fix_old_towns(LoadgameState *ls);
/* main_chunk's company procedure, with no native frame, and FixTTOCompanies. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_company(LoadgameState *ls, int num);
void OPENTTD_RUST_CALL openttd_rust_oldloader_fix_tto_companies(LoadgameState *ls);
/* main_chunk's subsidy procedure, with no native frame. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_subsidy(LoadgameState *ls, int num);
/* main_chunk's vehicle procedure, with no native frame. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_vehicle(LoadgameState *ls, int num);
/* FixOldVehicles. */
void OPENTTD_RUST_CALL openttd_rust_oldloader_fix_old_vehicles(LoadgameState *ls);
/* main_chunk's map procedures, with no native frame. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_order(LoadgameState *ls, int num);
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_map_part1(LoadgameState *ls, int num);
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_map_part2(LoadgameState *ls, int num);
/* main_chunk's custom string and TTDPatch extra chunk procedures, with no native frame. */
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_old_custom_string(LoadgameState *ls, int index);
uint8_t OPENTTD_RUST_CALL openttd_rust_oldloader_load_ttdpatch_extra_chunks(LoadgameState *ls, int num);
}

#endif /* RUST_OLDLOADER_FFI_H */
