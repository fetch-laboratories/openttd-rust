/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf.h Base for the NewGRF implementation. */

#ifndef NEWGRF_H
#define NEWGRF_H

#include "cargotype.h"
#include "rail_type.h"
#include "road_type.h"
#include "fileio_type.h"
#include "newgrf_badge_type.h"
#include "newgrf_callbacks.h"
#include "newgrf_text_type.h"

/**
 * List of different canal 'features'.
 * Each feature gets an entry in the canal spritegroup table
 */
enum CanalFeature : uint8_t {
	CF_WATERSLOPE,
	CF_LOCKS,
	CF_DIKES,
	CF_ICON,
	CF_DOCKS,
	CF_RIVER_SLOPE,
	CF_RIVER_EDGE,
	CF_RIVER_GUI,
	CF_BUOY,
	CF_END,
};

enum GrfLoadingStage : uint8_t {
	GLS_FILESCAN,
	GLS_SAFETYSCAN,
	GLS_LABELSCAN,
	GLS_INIT,
	GLS_RESERVE,
	GLS_ACTIVATION,
	GLS_END,
};

DECLARE_INCREMENT_DECREMENT_OPERATORS(GrfLoadingStage)

enum class GrfMiscBit : uint8_t {
	DesertTreesFields = 0, // Unsupported.
	DesertPavedRoads = 1,
	FieldBoundingBox = 2, // Unsupported.
	TrainWidth32Pixels = 3, ///< Use 32 pixels per train vehicle in depot gui and vehicle details. Never set in the global variable; @see GRFFile::traininfo_vehicle_width
	AmbientSoundCallback = 4,
	CatenaryOn3rdTrack = 5, // Unsupported.
	SecondRockyTileSet = 6,
};

using GrfMiscBits = EnumBitSet<GrfMiscBit, uint8_t>;

enum GrfSpecFeature : uint8_t {
	GSF_TRAINS,
	GSF_ROADVEHICLES,
	GSF_SHIPS,
	GSF_AIRCRAFT,
	GSF_STATIONS,
	GSF_CANALS,
	GSF_BRIDGES,
	GSF_HOUSES,
	GSF_GLOBALVAR,
	GSF_INDUSTRYTILES,
	GSF_INDUSTRIES,
	GSF_CARGOES,
	GSF_SOUNDFX,
	GSF_AIRPORTS,
	GSF_SIGNALS,
	GSF_OBJECTS,
	GSF_RAILTYPES,
	GSF_AIRPORTTILES,
	GSF_ROADTYPES,
	GSF_TRAMTYPES,
	GSF_ROADSTOPS,
	GSF_BADGES,
	GSF_END,

	GSF_DEFAULT = GSF_END, ///< Unspecified feature, default badge
	GSF_FAKE_TOWNS = GSF_END, ///< Fake town GrfSpecFeature for NewGRF debugging (parent scope)
	GSF_FAKE_END,             ///< End of the fake features

	GSF_ORIGINAL_STRINGS = 0x48,

	GSF_INVALID = 0xFF,       ///< An invalid spec feature
};
using GrfSpecFeatures = EnumBitSet<GrfSpecFeature, uint32_t, GrfSpecFeature::GSF_END>;

static const uint32_t INVALID_GRFID = 0xFFFFFFFF;


enum ShoreReplacement : uint8_t {
	SHORE_REPLACE_NONE,       ///< No shore sprites were replaced.
	SHORE_REPLACE_ACTION_5,   ///< Shore sprites were replaced by Action5.
	SHORE_REPLACE_ACTION_A,   ///< Shore sprites were replaced by ActionA (using grass tiles for the corner-shores).
	SHORE_REPLACE_ONLY_NEW,   ///< Only corner-shores were loaded by Action5 (openttd(w/d).grf only).
};

enum TramReplacement : uint8_t {
	TRAMWAY_REPLACE_DEPOT_NONE,       ///< No tram depot graphics were loaded.
	TRAMWAY_REPLACE_DEPOT_WITH_TRACK, ///< Electrified depot graphics with tram track were loaded.
	TRAMWAY_REPLACE_DEPOT_NO_TRACK,   ///< Electrified depot graphics without tram track were loaded.
};

/* GRFFile, the dynamic data of a loaded NewGRF, with CanalProperties and GRFLoadedFeatures are defined in Rust (newgrf.rs). */
struct StationSpec;
struct HouseSpec;
struct ObjectSpec;
struct AirportSpec;
struct AirportTileSpec;
struct RoadStopSpec;
struct GRFConfig;
#include "economy_type.h"
#include "rust/rust_vector.h"
#include "abi-record-newgrf_file.h"

extern "C" OpenTTDGRFFiles openttd_rust_grf_files();
extern "C" GRFLoadedFeatures *openttd_rust_loaded_newgrf_features();
extern "C" GrfMiscBits *openttd_rust_misc_grf_features();

/** Miscellaneous GRF features, set by Action 0x0D, parameter 0x9E */
inline GrfMiscBits &_misc_grf_features = *openttd_rust_misc_grf_features();

/**
 * Check for grf miscellaneous bits
 * @param bit The bit to check.
 * @return Whether the bit is set.
 */
inline bool HasGrfMiscBit(GrfMiscBit bit)
{
	return _misc_grf_features.Test(bit);
}

/* Indicates which are the newgrf features currently loaded ingame */
inline GRFLoadedFeatures &_loaded_newgrf_features = *openttd_rust_loaded_newgrf_features();

void LoadNewGRFFile(GRFConfig &config, GrfLoadingStage stage, Subdirectory subdir, bool temporary);
void LoadNewGRF(SpriteID load_index, uint num_baseset);
void ReloadNewGRFData(); // in saveload/afterload.cpp
void ResetNewGRFData();
void ResetPersistentNewGRFData();

void GrfMsgI(int severity, const std::string &msg);
#define GrfMsg(severity, format_string, ...) do { if ((severity) == 0 || _debug_grf_level >= (severity)) GrfMsgI(severity, fmt::format(FMT_STRING(format_string) __VA_OPT__(,) __VA_ARGS__)); } while (false)

/**
 * All loaded GRF files, valid until the loader next resets or adds a file.
 * @return The files.
 */
inline std::span<const GRFFile> GetAllGRFFiles()
{
	OpenTTDGRFFiles files = openttd_rust_grf_files();
	return {files.data, files.size};
}

StringID MapGRFStringID(uint32_t grfid, GRFStringID str);
void ShowNewGRFError();

#endif /* NEWGRF_H */
