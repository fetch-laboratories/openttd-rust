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
#include "rust/industry_ffi.h"
#include "rust/station_catchment_ffi.h"
#include "rust/owned_bytes.h"
#include "rust/pool.hpp"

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
/* Industry, the internal data of a functional industry, is defined in Rust (industry/record.rs). */

/** The pool with all industries: Rust's, read in place. */
inline const RustPoolView<Industry, IndustryID> _industry_pool{openttd_rust_industry_pool()};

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

/** Test if the industry accepts a specific cargo. */
inline bool IsCargoAccepted(const Industry *i, CargoType cargo) { return std::ranges::any_of(i->accepted, [&cargo](const auto &a) { return a.cargo == cargo; }); }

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
	return openttd_rust_industry_type_count(type);
}

bool IsTileForestIndustry(TileIndex tile);

extern "C" bool _ignore_industry_restrictions; ///< Whether the scenario editor's fund window ignores the location rules. Rust's static (industry/transaction.rs), stored in place.

const OpenTTDIndustryServices &GetIndustryRustServices();

#endif /* INDUSTRY_H */
