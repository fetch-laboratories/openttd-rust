/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file saveload_internal.h Declaration of functions used in more save/load files */

#ifndef SAVELOAD_INTERNAL_H
#define SAVELOAD_INTERNAL_H

#include "../company_manager_face.h"
#include "../order_base.h"
#include "../engine_type.h"
#include "../zoom_type.h"
#include "saveload.h"
#include "../rust/saveload_ffi.h"
#include "abi-record-misc_sl.h"

extern "C" OpenTTDSavedScrollPosition *openttd_rust_saved_scrollpos();
extern "C" uint8_t *openttd_rust_age_cargo_skip_counter();

/** Initialize the old names table memory. */
inline void InitializeOldNames() { openttd_rust_old_names_initialize(); }

/**
 * Remap a string ID from the old format to the new format
 * @param s StringID that requires remapping
 * @return translated ID
 */
inline StringID RemapOldStringID(StringID s) { return openttd_rust_old_string_remap(s); }

/**
 * Copy and convert old custom names to UTF-8.
 * @param id the StringID of the custom name to clone.
 * @return the clones custom name.
 */
inline std::string CopyFromOldName(StringID id)
{
	std::string result;
	openttd_rust_old_name_copy(id, &result, [](void *result, const uint8_t *data, size_t length) noexcept { static_cast<std::string *>(result)->assign(reinterpret_cast<const char *>(data), length); });
	return result;
}

/**
 * Free the memory of the old names array.
 * Should be called once the old names have all been converted.
 */
inline void ResetOldNames() { openttd_rust_old_names_reset(); }

std::span<const OpenTTDSaveLoadChunk> ChunkHandlers();

void ResetOldWaypoints();
void MoveBuoysToWaypoints();
void MoveWaypointsToBaseStations();

void AfterLoadVehiclesPhase1(bool part_of_load);
void AfterLoadVehiclesPhase2(bool part_of_load);
void FixupTrainLengths();
void AfterLoadStations();
void AfterLoadRoadStops();
void AfterLoadStoryBook();
void AfterLoadLinkGraphs();
void AfterLoadCompanyStats();
void UpdateHousesAndTowns();

void UpdateOldAircraft();

void SaveViewportBeforeSaveGame();
void ResetViewportAfterLoadGame();

void ConvertOldMultiheadToNew();
void ConnectMultiheadedTrains();

void ResetTempEngineData();
Engine *GetTempDataEngine(EngineID index);
void CopyTempEngineData();

/* Keep track of current game position; Rust stores it (saveload/misc_sl.rs). */
#define _saved_scrollpos_x (openttd_rust_saved_scrollpos()->x)
#define _saved_scrollpos_y (openttd_rust_saved_scrollpos()->y)
#define _saved_scrollpos_zoom (openttd_rust_saved_scrollpos()->zoom)

/** Skip aging of cargo? Used before savegame version 162. Rust stores it (saveload/misc_sl.rs). */
#define _age_cargo_skip_counter (*openttd_rust_age_cargo_skip_counter())

extern SavegameType _savegame_type;
extern uint32_t _ttdp_version;

CompanyManagerFace ConvertFromOldCompanyManagerFace(uint32_t face);

Order UnpackOldOrder(uint16_t packed);

#endif /* SAVELOAD_INTERNAL_H */
