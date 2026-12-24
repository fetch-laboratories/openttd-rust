/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file town.h Base of the town class. */

#ifndef TOWN_H
#define TOWN_H

#include "misc/history_type.hpp"
#include "viewport_type.h"
#include "timer/timer_game_tick.h"
#include "town_map.h"
#include "subsidy_type.h"
#include "newgrf_storage.h"
#include "cargotype.h"
#include "house.h"
#include "rust/town_ffi.h"
#include "rust/station_catchment_ffi.h"
#include "rust/owned_bytes.h"
#include "rust/pool.hpp"

static const uint CUSTOM_TOWN_NUMBER_DIFFICULTY  = 4; ///< value for custom town number in difficulty settings
static const uint CUSTOM_TOWN_MAX_NUMBER = 5000;  ///< this is the maximum number of towns a user can specify in customisation

static const uint TOWN_GROWTH_WINTER = 0xFFFFFFFE; ///< The town only needs this cargo in the winter (any amount)
static const uint TOWN_GROWTH_DESERT = 0xFFFFFFFF; ///< The town needs the cargo for growth when on desert (any amount)
static const uint16_t TOWN_GROWTH_RATE_NONE = 0xFFFF; ///< Special value for Town::growth_rate to disable town growth.
static const uint16_t MAX_TOWN_GROWTH_TICKS = 930; ///< Max amount of original town ticks that still fit into uint16_t, about equal to UINT16_MAX / TOWN_GROWTH_TICKS but slightly less to simplify calculations

/** Flags controlling various town behaviours. */
enum class TownFlag : uint8_t {
	IsGrowing = 0, ///< Conditions for town growth are met. Grow according to Town::growth_rate.
	HasChurch = 1, ///< There can be only one church by town.
	HasStadium = 2, ///< There can be only one stadium by town.
	CustomGrowth = 3, ///< Growth rate is controlled by GS.
};

using TownFlags = EnumBitSet<TownFlag, uint8_t>;

#include "abi-record-town_history.h"
#include "abi-record-town.h"
#include "rust/history_adapter.hpp"
/* Town, the town data structure, is defined in Rust (town/record.rs). */

/** The pool with all towns: Rust's, read in place. */
inline const RustPoolView<Town, TownID> _town_pool{openttd_rust_town_pool()};

/** Percentage of the supply that was transported, as a fraction of 255. */
inline uint8_t PctTransported(const TownSuppliedHistory &history)
{
	if (history.production == 0) return 0;
	return ClampTo<uint8_t>(history.transported * 256 / history.production);
}

/**
 * Get the supplied cargo slot of a town for a specific cargo type.
 * @param t The town.
 * @param cargo CargoType to find.
 * @return Iterator pointing to the supplied cargo slot if it exists, or the end iterator.
 */
inline const TownSuppliedCargo *GetCargoSupplied(const Town *t, CargoType cargo)
{
	if (!IsValidCargoType(cargo)) return std::end(t->supplied);
	auto it = std::ranges::lower_bound(t->supplied, cargo, std::less{}, &TownSuppliedCargo::cargo);
	return it == std::end(t->supplied) || it->cargo != cargo ? std::end(t->supplied) : it;
}

/** Get the percentage of the last month's supply of a cargo that was transported, as a fraction of 255. */
inline uint8_t GetPercentTransported(const Town *t, CargoType cargo_type)
{
	auto it = GetCargoSupplied(t, cargo_type);
	return it == std::end(t->supplied) ? 0 : PctTransported(it->history[LAST_MONTH]);
}

/**
 * Calculate the max town noise.
 * The value is counted using the population divided by the content of the
 * entry in town_noise_population corresponding to the town's tolerance.
 * @param t The town.
 * @return the maximum noise level the town will tolerate.
 */
inline uint16_t MaxTownNoise(const Town *t)
{
	if (t->cache.population == 0) return 0; // no population? no noise

	/* 3 is added (the noise of the lowest airport), so the  user can at least build a small airfield. */
	return ClampTo<uint16_t>((t->cache.population / _settings_game.economy.town_noise_population[_settings_game.difficulty.town_council_tolerance]) + 3);
}

/** The name of the town: its custom name, or its generated name, resolved when it is not cached. The view lasts until either changes. */
inline std::string_view GetTownCachedName(const Town *t)
{
	auto name = openttd_rust_town_cached_name(const_cast<Town *>(t));
	return {reinterpret_cast<const char *>(name.data), name.size};
}

/**
 * Get the town of the given tile (Town::GetByTile).
 * @param tile the tile to get the town from, a house or a road
 * @return the town
 */
inline Town *GetTownByTile(TileIndex tile) { return _town_pool.Get(GetTownIndex(tile).base()); }

/** Make the town a savegame holds in slot @a index, or raise the pool's corrupt-save error. */
inline Town *MakeTownAtIndex(TownID index)
{
	Town *t = openttd_rust_town_new_at(index.base());
	if (t == nullptr) {
		if (index >= TownID::End()) SlErrorCorruptFmt("Town index {} out of range ({})", index.base(), TownID::End().base());
		SlErrorCorruptFmt("Town index {} already in use", index.base());
	}
	return t;
}

void UpdateTownVirtCoord(Town *t);

uint32_t GetWorldPopulation();

void UpdateAllTownVirtCoords();
inline void ClearAllTownCachedNames() { openttd_rust_town_clear_cached_names(); }
void ShowTownViewWindow(TownID town);
void ExpandTown(Town *t);

void RebuildTownKdtree();

/** Settings for town council attitudes. */
enum TownCouncilAttitudes {
	TOWN_COUNCIL_LENIENT    = 0,
	TOWN_COUNCIL_TOLERANT   = 1,
	TOWN_COUNCIL_HOSTILE    = 2,
	TOWN_COUNCIL_PERMISSIVE = 3,
};

/**
 * Action types that a company must ask permission for to a town authority.
 * @see CheckforTownRating
 */
enum class TownRatingCheckType : uint8_t {
	RoadRemove, ///< Removal of a road owned by the town.
	TunnelBridgeRemove, ///< Removal of a tunnel or bridge owned by the town.
	End,
};

/** Special values for town list window for the data parameter of #InvalidateWindowData. */
enum TownDirectoryInvalidateWindowData {
	TDIWD_FORCE_REBUILD,
	TDIWD_POPULATION_CHANGE,
	TDIWD_FORCE_RESORT,
};

CommandCost CheckforTownRating(DoCommandFlags flags, Town *t, TownRatingCheckType type);



Town *CalcClosestTownFromTile(TileIndex tile, uint threshold = UINT_MAX);


/** Town actions of a company. */
enum class TownAction : uint8_t {
	AdvertiseSmall, ///< Small advertising campaign.
	AdvertiseMedium, ///< Medium advertising campaign.
	AdvertiseLarge, ///< Large advertising campaign.
	RoadRebuild, ///< Rebuild the roads.
	BuildStatue, ///< Build a statue.
	FundBuildings, ///< Fund new buildings.
	BuyRights, ///< Buy exclusive transport rights.
	Bribe, ///< Try to bribe the council.
	End,
};
using TownActions = EnumBitSet<TownAction, uint8_t>;

DECLARE_INCREMENT_DECREMENT_OPERATORS(TownAction);

void UpdateTownMaxPass(Town *t);
void UpdateTownRadius(Town *t);
CommandCost CheckIfAuthorityAllowsNewStation(TileIndex tile, DoCommandFlags flags);
Town *ClosestTownFromTile(TileIndex tile, uint threshold);
void ChangeTownRating(Town *t, int add, int max, DoCommandFlags flags);
HouseZone GetTownRadiusGroup(const Town *t, TileIndex tile);
void SetTownRatingTestMode(bool mode);
TownActions GetMaskOfTownActions(CompanyID cid, const Town *t);
uint GetDefaultTownsForMapSize();
bool GenerateTowns(TownLayout layout, std::optional<uint> number = std::nullopt);
const CargoSpec *FindFirstCargoWithTownAcceptanceEffect(TownAcceptanceEffect effect);
CargoArray GetAcceptedCargoOfHouse(const HouseSpec *hs);

uint8_t GetTownActionCost(TownAction action);

/*
 * Converts original town ticks counters to plain game ticks. Note that
 * tick 0 is a valid tick so actual amount is one more than the counter value.
 */
inline uint16_t TownTicksToGameTicks(uint16_t ticks)
{
	return (std::min(ticks, MAX_TOWN_GROWTH_TICKS) + 1) * Ticks::TOWN_GROWTH_TICKS - 1;
}


RoadType GetTownRoadType();
std::span<const DrawBuildingsTileStruct> GetTownDrawTileData();

#endif /* TOWN_H */
