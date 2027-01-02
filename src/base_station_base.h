/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file base_station_base.h Base classes/functions for base stations. */

#ifndef BASE_STATION_BASE_H
#define BASE_STATION_BASE_H

#include "core/pool_type.hpp"
#include "rust/owned_bytes.h"
#include "rust/pool.hpp"
#include "airport.h"
#include "cargo_type.h"
#include "command_type.h"
#include "industry_type.h"
#include "linkgraph/linkgraph_type.h"
#include "viewport_type.h"
#include "station_map.h"
#include "timer/timer_game_calendar.h"
#include "rust/station_service_ffi.h"
#include "rust/station_catchment_ffi.h"

template <typename T>
struct SpecMapping {
	const T *spec = nullptr; ///< Custom spec.
	uint32_t grfid = 0; ///< GRF ID of this custom spec.
	uint16_t localidx = 0; ///< Local ID within GRF of this custom spec.
};

/** StationRect - used to track station spread out rectangle - cheaper than scanning whole map */
struct StationRect : public Rect {};

struct PersistentStorage;

#include "abi-record-base_station.h"

struct BaseStation;

/** The pool of stations and waypoints: Rust's (`base_station_base::STATION_POOL`), read in place. */
inline const RustPoolView<BaseStation, StationID> _station_pool{openttd_rust_station_pool()};

/**
 * Base class for all station-ish types.
 * The members are the Rust record's (`OpenTTDBaseStation` in `base_station_base::STATION_POOL`);
 * this adds no data.
 */
struct BaseStation : OpenTTDBaseStation {
	BaseStation() = delete;
	BaseStation(const BaseStation &) = delete;
	BaseStation &operator=(const BaseStation &) = delete;
	BaseStation(BaseStation &&) = delete;
	BaseStation &operator=(BaseStation &&) = delete;

	/** The members of the station, waypoint, airport and goods entries, read and written in place. */
	OpenTTDBaseStation &Record() { return *this; }
	const OpenTTDBaseStation &Record() const { return *this; }

	static inline bool CanAllocateItem(size_t count = 1)
	{
		return openttd_rust_pool_can_allocate(openttd_rust_station_pool(), count) != 0;
	}

	static inline bool IsValidID(auto index) { return _station_pool.IsValidID(GetRawIndex(index)); }
	static inline BaseStation *Get(auto index) { return _station_pool.Get(GetRawIndex(index)); }
	static inline BaseStation *GetIfValid(auto index) { return _station_pool.GetIfValid(GetRawIndex(index)); }
	static inline size_t GetPoolSize() { return _station_pool.GetPoolSize(); }
	static inline size_t GetNumItems() { return _station_pool.GetNumItems(); }
	static inline RustPoolView<BaseStation, StationID>::IterateWrapper Iterate(size_t from = 0) { return _station_pool.Iterate(from); }

	/**
	 * Get the base station belonging to a specific tile.
	 * @param tile The tile to get the base station from.
	 * @return the station associated with that tile.
	 */
	static inline BaseStation *GetByTile(TileIndex tile)
	{
		return BaseStation::Get(GetStationIndex(tile));
	}

private:
	static constexpr size_t GetRawIndex(size_t index) { return index; }
	template <typename T> requires std::is_base_of_v<PoolIDBase, T>
	static constexpr size_t GetRawIndex(const T &index) { return index.base(); }
};

static_assert(sizeof(BaseStation) == sizeof(OpenTTDBaseStation) && alignof(BaseStation) == alignof(OpenTTDBaseStation));

/**
 * Class defining several overloaded accessors so we don't
 * have to cast base stations that often
 */
template <class T, bool Tis_waypoint>
struct SpecializedStation : public BaseStation {
	static constexpr StationFacilities EXPECTED_FACIL = Tis_waypoint ? StationFacility::Waypoint : StationFacilities{}; ///< Specialized type

	/**
	 * Helper for checking whether the given station is of this type.
	 * @param st the station to check.
	 * @return true if the station is the type we expect it to be.
	 */
	static inline bool IsExpected(const BaseStation *st)
	{
		return st->Record().facilities.Test(StationFacility::Waypoint) == Tis_waypoint;
	}

	/**
	 * Tests whether given index is a valid index for station of this type
	 * @param index tested index
	 * @return is this index valid index of T?
	 */
	static inline bool IsValidID(auto index)
	{
		return BaseStation::IsValidID(index) && IsExpected(BaseStation::Get(index));
	}

	/**
	 * Gets station with given index
	 * @return pointer to station with given index cast to T *
	 */
	static inline T *Get(auto index)
	{
		return (T *)BaseStation::Get(index);
	}

	/**
	 * Returns station if the index is a valid index for this station type
	 * @return pointer to station with given index if it's a station of this type
	 */
	static inline T *GetIfValid(auto index)
	{
		return IsValidID(index) ? Get(index) : nullptr;
	}

	/**
	 * Get the station belonging to a specific tile.
	 * @param tile The tile to get the station from.
	 * @return the station associated with that tile.
	 */
	static inline T *GetByTile(TileIndex tile)
	{
		return GetIfValid(GetStationIndex(tile));
	}

	/**
	 * Converts a BaseStation to SpecializedStation with type checking.
	 * @param st BaseStation pointer
	 * @return pointer to SpecializedStation
	 */
	static inline T *From(BaseStation *st)
	{
		assert(IsExpected(st));
		return (T *)st;
	}

	/** The derived view of a station record, with type checking. */
	static inline T *From(OpenTTDBaseStation *st) { return From(static_cast<BaseStation *>(st)); }

	/**
	 * Converts a const BaseStation to const SpecializedStation with type checking.
	 * @param st BaseStation pointer
	 * @return pointer to SpecializedStation
	 */
	static inline const T *From(const BaseStation *st)
	{
		assert(IsExpected(st));
		return (const T *)st;
	}

	/**
	 * Returns an iterable ensemble of all valid stations of type T
	 * @param from index of the first station to consider
	 * @return an iterable ensemble of all valid stations of type T
	 */
	static RustPoolView<BaseStation, StationID>::DerivedIterateWrapper<T> Iterate(size_t from = 0)
	{
		return _station_pool.IterateDerived<T>(from);
	}
};

#endif /* BASE_STATION_BASE_H */
