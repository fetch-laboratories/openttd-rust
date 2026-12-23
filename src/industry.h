/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file industry.h Base of all industries. */

#ifndef INDUSTRY_H
#define INDUSTRY_H

#include "misc/history_type.hpp"
#include "newgrf_storage.h"
#include "subsidy_type.h"
#include "industry_map.h"
#include "industrytype.h"
#include "tilearea_type.h"
#include "station_base.h"
#include "timer/timer_game_calendar.h"
#include "timer/timer_game_economy.h"
#include "rust/industry_adapter.hpp"
#include "rust/station_catchment_ffi.h"
#include "rust/owned_bytes.h"
#include "rust/pool.hpp"

static const TimerGameEconomy::Year PROCESSING_INDUSTRY_ABANDONMENT_YEARS{5}; ///< If a processing industry doesn't produce for this many consecutive economy years, it may close.

/*
 * Production level maximum, minimum and default values.
 * It is not a value been really used in order to change, but rather an indicator
 * of how the industry is behaving.
 */
static constexpr uint8_t PRODLEVEL_CLOSURE = 0x00; ///< signal set to actually close the industry
static constexpr uint8_t PRODLEVEL_MINIMUM = 0x04; ///< below this level, the industry is set to be closing
static constexpr uint8_t PRODLEVEL_DEFAULT = 0x10; ///< default level set when the industry is created
static constexpr uint8_t PRODLEVEL_MAXIMUM = 0x80; ///< the industry is running at full speed

/**
 * Flags to control/override the behaviour of an industry.
 * These flags are controlled by game scripts.
 */
enum class IndustryControlFlag : uint8_t {
	/** When industry production change is evaluated, rolls to decrease are ignored. */
	NoProductionDecrease = 0,
	/** When industry production change is evaluated, rolls to increase are ignored. */
	NoProductionIncrease = 1,
	/**
	 * Industry can not close regardless of production level or time since last delivery.
	 * This does not prevent a closure already announced. */
	NoClosure = 2,
	/** Indicates that the production level of the industry is externally controlled. */
	ExternalProdLevel = 3,
	End,
};
using IndustryControlFlags = EnumBitSet<IndustryControlFlag, uint8_t, IndustryControlFlag::End>;

#include "abi-record-industry_history.h"
#include "abi-record-industry.h"
#include "rust/history_adapter.hpp"
/* Industry, the internal data of a functional industry, is defined in Rust (industry/record.rs). */

/** The pool with all industries: Rust's, read in place. */
inline const RustPoolView<Industry, IndustryID> _industry_pool{openttd_rust_industry_pool()};

/** Percentage of the production that was transported, as a fraction of 255. */
inline uint8_t PctTransported(const IndustryProducedHistory &history)
{
	if (history.production == 0) return 0;
	return ClampTo<uint8_t>(history.transported * 256 / history.production);
}

/**
 * Safely get a produced cargo slot, or an empty data if the slot does not exist.
 * @param i The industry.
 * @param slot produced cargo slot to retrieve.
 * @return the real slot, or an empty slot.
 */
inline const IndustryProducedCargo &GetProduced(const Industry *i, size_t slot)
{
	static const IndustryProducedCargo empty{.cargo = INVALID_CARGO, .waiting = 0, .rate = 0, .history = {}};
	return slot < i->produced.size() ? i->produced[slot] : empty;
}

/**
 * Safely get an accepted cargo slot, or an empty data if the slot does not exist.
 * @param i The industry.
 * @param slot accepted cargo slot to retrieve.
 * @return the real slot, or an empty slot.
 */
inline const IndustryAcceptedCargo &GetAccepted(const Industry *i, size_t slot)
{
	static const IndustryAcceptedCargo empty{.cargo = INVALID_CARGO, .waiting = 0, .accumulated_waiting = 0, .last_accepted = {}, .history = nullptr};
	return slot < i->accepted.size() ? i->accepted[slot] : empty;
}

/**
 * Get produced cargo slot for a specific cargo type.
 * @param i The industry.
 * @param cargo CargoType to find.
 * @return Iterator pointing to produced cargo slot if it exists, or the end iterator.
 */
inline const IndustryProducedCargo *GetCargoProduced(const Industry *i, CargoType cargo)
{
	if (!IsValidCargoType(cargo)) return std::end(i->produced);
	return std::ranges::find(i->produced, cargo, &IndustryProducedCargo::cargo);
}

/**
 * Get accepted cargo slot for a specific cargo type.
 * @param i The industry.
 * @param cargo CargoType to find.
 * @return Iterator pointing to accepted cargo slot if it exists, or the end iterator.
 */
inline const IndustryAcceptedCargo *GetCargoAccepted(const Industry *i, CargoType cargo)
{
	if (!IsValidCargoType(cargo)) return std::end(i->accepted);
	return std::ranges::find(i->accepted, cargo, &IndustryAcceptedCargo::cargo);
}

/** Test if the industry accepts any cargo. */
inline bool IsCargoAccepted(const Industry *i) { return std::ranges::any_of(i->accepted, [](const auto &a) { return IsValidCargoType(a.cargo); }); }

/** Test if the industry produces any cargo. */
inline bool IsCargoProduced(const Industry *i) { return std::ranges::any_of(i->produced, [](const auto &p) { return IsValidCargoType(p.cargo); }); }

/** Test if the industry accepts a specific cargo. */
inline bool IsCargoAccepted(const Industry *i, CargoType cargo) { return std::ranges::any_of(i->accepted, [&cargo](const auto &a) { return a.cargo == cargo; }); }

/** Test if the industry produces a specific cargo. */
inline bool IsCargoProduced(const Industry *i, CargoType cargo) { return std::ranges::any_of(i->produced, [&cargo](const auto &p) { return p.cargo == cargo; }); }

/**
 * Get the industry of the given tile (Industry::GetByTile).
 * @param tile the tile to get the industry from
 * @pre IsTileType(t, MP_INDUSTRY)
 * @return the industry
 */
inline Industry *GetIndustryByTile(TileIndex tile) { return _industry_pool.Get(GetIndustryIndex(tile).base()); }

/**
 * Get the count of industries for this type.
 * @param type IndustryType to query
 * @pre type < NUM_INDUSTRYTYPES
 */
inline uint16_t GetIndustryTypeCount(IndustryType type)
{
	assert(type < NUM_INDUSTRYTYPES);
	return static_cast<uint16_t>(RustIndustryRegistry{type}.size());
}

/** The name of the industry, resolved when it is not cached. The view lasts until the names are cleared. */
inline std::string_view GetIndustryCachedName(const Industry *i)
{
	auto name = openttd_rust_industry_cached_name(const_cast<Industry *>(i));
	return {reinterpret_cast<const char *>(name.data), name.size};
}

void PlantRandomFarmField(const Industry *i);

bool IsTileForestIndustry(TileIndex tile);

/** Data for managing the number of industries of a single industry type. */
struct IndustryTypeBuildData {
	uint32_t probability;  ///< Relative probability of building this industry.
	uint8_t   min_number;   ///< Smallest number of industries that should exist (either \c 0 or \c 1).
	uint16_t target_count; ///< Desired number of industries of this type.
	uint16_t max_wait;     ///< Starting number of turns to wait (copied to #wait_count).
	uint16_t wait_count;   ///< Number of turns to wait before trying to build again.

	void Reset();

};

/**
 * Data for managing the number and type of industries in the game.
 */
struct IndustryBuildData {
	RustIndustryBuilderOwner owner{openttd_rust_industry_builder_new(), openttd_rust_industry_builder_destroy};
	OpenTTDIndustryBuilderFields &Fields() const { return *openttd_rust_industry_builder_fields(this->owner.get()); }
	IndustryTypeBuildData *builddata = reinterpret_cast<IndustryTypeBuildData *>(this->Fields().builddata);
	uint32_t &wanted_inds = this->Fields().wanted_inds;
	uint32_t &daily_counter = this->Fields().daily_counter;
	uint32_t &daily_increment = this->Fields().daily_increment;
	uint32_t &sound_tile = this->Fields().sound_tile;
	uint8_t &sound_ctr = this->Fields().sound_ctr;

	void Reset();


};

extern IndustryBuildData _industry_builder;


/** Special values for the industry list window for the data parameter of #InvalidateWindowData. */
enum IndustryDirectoryInvalidateWindowData : uint8_t {
	IDIWD_FORCE_REBUILD,
	IDIWD_PRODUCTION_CHANGE,
	IDIWD_FORCE_RESORT,
};

void TrimIndustryAcceptedProduced(Industry *ind);
const OpenTTDIndustryServices &GetIndustryRustServices();
const OpenTTDIndustryLifecycleServices &GetIndustryLifecycleRustServices();

#endif /* INDUSTRY_H */
