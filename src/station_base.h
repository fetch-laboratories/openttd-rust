/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_base.h Base classes/functions for stations. */

#ifndef STATION_BASE_H
#define STATION_BASE_H

#include "core/flatset_type.hpp"
#include "core/random_func.hpp"
#include "base_station_base.h"
#include "newgrf_airport.h"
#include "cargopacket.h"
#include "newgrf_storage.h"
#include "bitmap_type.h"
#include "rust/station_queue.hpp"

static const uint8_t INITIAL_STATION_RATING = 175;
static const uint8_t MAX_STATION_RATING = 255;

#include "rust/cargo_flow.hpp"

/**
 * The cargo packets and flows of a single cargo at a station. The other station stats for
 * the cargo are in the station record's `goods` (`station_base.rs`).
 */
struct GoodsEntry {
	using State = GoodsEntryState; ///< Status of this cargo for the station.
	using States = GoodsEntryStates;

	struct GoodsEntryData {
		StationCargoList cargo{}; ///< The cargo packets of cargo waiting in this station
		FlowStatMap flows{}; ///< Planned flows through this station.

		bool IsEmpty() const
		{
			return this->cargo.TotalCount() == 0 && this->flows.empty();
		}
	};

	/**
	 * Test if this goods entry has optional cargo packet/flow data.
	 * @returns true iff optional data is present.
	 */
	[[debug_inline]] inline bool HasData() const { return this->data != nullptr; }

	/**
	 * Clear optional cargo packet/flow data.
	 */
	void ClearData() { this->data.reset(); }

	/**
	 * Get optional cargo packet/flow data.
	 * @pre HasData()
	 * @returns cargo packet/flow data.
	 */
	[[debug_inline]] inline const GoodsEntryData &GetData() const
	{
		assert(this->HasData());
		return *this->data;
	}

	/**
	 * Get non-const optional cargo packet/flow data.
	 * @pre HasData()
	 * @returns non-const cargo packet/flow data.
	 */
	[[debug_inline]] inline GoodsEntryData &GetData()
	{
		assert(this->HasData());
		return *this->data;
	}

	/**
	 * Get optional cargo packet/flow data. The data is create if it is not already present.
	 * @returns cargo packet/flow data.
	 */
	inline GoodsEntryData &GetOrCreateData()
	{
		if (!this->HasData()) this->data = std::make_unique<GoodsEntryData>();
		return *this->data;
	}

	/**
	 * Returns sum of cargo still available for loading at the station.
	 * (i.e. not counting cargo which is already reserved for loading)
	 * @return Cargo on board the vehicle.
	 */
	inline uint AvailableCount() const
	{
		return this->HasData() ? this->GetData().cargo.AvailableCount() : 0;
	}

	/**
	 * Returns total count of cargo at the station, including
	 * cargo which is already reserved for loading.
	 * @return Total cargo count.
	 */
	inline uint TotalCount() const
	{
		return this->HasData() ? this->GetData().cargo.TotalCount() : 0;
	}

private:
	std::unique_ptr<GoodsEntryData> data = nullptr; ///< Optional cargo packet and flow data.
};

/**
 * Does this cargo have a rating at this station?
 * @param ge The record of the cargo at the station.
 * @return true if the cargo has a rating, i.e. cargo has been moved to the station.
 */
inline bool HasRating(const OpenTTDGoodsEntry &ge)
{
	return ge.status.Test(GoodsEntry::State::Rating);
}

/** Station data structure */
struct Station final : SpecializedStation<Station, false> {
public:
	RoadStop *GetPrimaryRoadStop(RoadStopType type) const
	{
		return type == RoadStopType::Bus ? this->Record().bus_stops : this->Record().truck_stops;
	}

	BitmapTileArea catchment_tiles{openttd_rust_station_catchment_tiles(this->record)};
	RustStationLoadingQueue loading_vehicles{this->record};
	std::array<GoodsEntry, NUM_CARGO> goods{};

	RustIndustryList industries_near{this->record};

	Station(TileIndex tile = INVALID_TILE);
	~Station();


	void MarkTilesDirty(bool cargo_change) const;

	void UpdateVirtCoord() override;

	static void RecomputeCatchmentForAll();

	uint GetCatchmentRadius() const;

	inline bool TileIsInCatchment(TileIndex tile) const
	{
		return this->catchment_tiles.HasTile(tile);
	}

	inline bool TileBelongsToRailStation(TileIndex tile) const override
	{
		return IsRailStationTile(tile) && GetStationIndex(tile) == this->index;
	}

	inline bool TileBelongsToRoadStop(TileIndex tile) const
	{
		return IsStationRoadStopTile(tile) && GetStationIndex(tile) == this->index;
	}

	inline bool TileBelongsToAirport(TileIndex tile) const
	{
		return IsAirportTile(tile) && GetStationIndex(tile) == this->index;
	}

};

/** The tile area of a station's airport. */
inline TileArea GetStationAirportArea(const Station *st)
{
	const OpenTTDAirport &airport = st->Record().airport;
	return TileArea(airport.tile, airport.w, airport.h);
}

/** The AirportSpec of a station's airport, or the dummy AirportSpec if there is no airport. */
inline const AirportSpec *GetStationAirportSpec(const Station *st) { return openttd_rust_station_airport_get_spec(st->record); }

/**
 * Get the first tile of the given hangar of a station's airport.
 * @param st The station.
 * @param hangar_num The hangar to get the location of.
 * @pre hangar_num < GetStationNumHangars(st).
 * @return A tile with the given hangar.
 */
inline TileIndex GetStationHangarTile(const Station *st, uint hangar_num) { return TileIndex{openttd_rust_station_airport_get_hangar_tile(st->record, hangar_num)}; }

/**
 * Get the hangar number of the hangar at a specific tile of a station's airport.
 * @param st The station.
 * @param tile The tile to query.
 * @pre IsHangarTile(tile).
 * @return The hangar number of the hangar at the given tile.
 */
inline uint GetStationHangarNum(const Station *st, TileIndex tile) { return openttd_rust_station_airport_get_hangar_num(st->record, tile.base()); }

/** Get the number of hangars on a station's airport. */
inline uint GetStationNumHangars(const Station *st) { return openttd_rust_station_airport_get_num_hangars(st->record); }

/** Iterator to iterate over all tiles belonging to an airport. */
class AirportTileIterator : public OrthogonalTileIterator {
private:
	const Station *st = nullptr; ///< The station the airport is a part of.

public:
	/**
	 * Construct the iterator.
	 * @param st Station the airport is part of.
	 */
	AirportTileIterator(const Station *st) : OrthogonalTileIterator(GetStationAirportArea(st)), st(st)
	{
		if (!st->TileBelongsToAirport(this->tile)) ++(*this);
	}

	inline TileIterator& operator ++() override
	{
		this->OrthogonalTileIterator::operator++();
		while (this->tile != INVALID_TILE && !st->TileBelongsToAirport(this->tile)) {
			this->OrthogonalTileIterator::operator++();
		}
		return *this;
	}

	std::unique_ptr<TileIterator> Clone() const override
	{
		return std::make_unique<AirportTileIterator>(*this);
	}
};



#endif /* STATION_BASE_H */
