/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_type.h Types related to stations. */

#ifndef STATION_TYPE_H
#define STATION_TYPE_H

#include "core/pool_type.hpp"
#include "tilearea_type.h"

using StationID = PoolID<uint16_t, struct StationIDTag, 64000, 0xFFFF>;
static constexpr StationID NEW_STATION{0xFFFD};
static constexpr StationID ADJACENT_STATION{0xFFFE};

using RoadStopID = PoolID<uint16_t, struct RoadStopIDTag, 64000, 0xFFFF>;

struct BaseStation;
struct Station;
struct RoadStop;
struct StationSpec;
struct Waypoint;

/** Station types */
enum class StationType : uint8_t {
	Rail,
	Airport,
	Truck,
	Bus,
	Oilrig,
	Dock,
	Buoy,
	RailWaypoint,
	RoadWaypoint,
	End,
};

/** Types of RoadStops */
enum class RoadStopType : uint8_t {
	Bus, ///< A standard stop for buses
	Truck, ///< A standard stop for trucks
	End, ///< End of valid types
};

/** The facilities a station might be having */
enum class StationFacility : uint8_t {
	Train     = 0, ///< Station with train station
	TruckStop = 1, ///< Station with truck stops
	BusStop   = 2, ///< Station with bus stops
	Airport   = 3, ///< Station with an airport
	Dock      = 4, ///< Station with a dock
	Waypoint  = 7, ///< Station is a waypoint
};
using StationFacilities = EnumBitSet<StationFacility, uint8_t>;

/** Fake 'facility' to allow toggling display of recently-removed station signs. */
static constexpr StationFacility STATION_FACILITY_GHOST{6};

/** The vehicles that may have visited a station */
enum StationHadVehicleOfType : uint8_t {
	HVOT_NONE     = 0,      ///< Station has seen no vehicles
	HVOT_TRAIN    = 1 << 1, ///< Station has seen a train
	HVOT_BUS      = 1 << 2, ///< Station has seen a bus
	HVOT_TRUCK    = 1 << 3, ///< Station has seen a truck
	HVOT_AIRCRAFT = 1 << 4, ///< Station has seen an aircraft
	HVOT_SHIP     = 1 << 5, ///< Station has seen a ship

	HVOT_WAYPOINT = 1 << 6, ///< Station is a waypoint (NewGRF only!)
};
DECLARE_ENUM_AS_BIT_SET(StationHadVehicleOfType)

/** Randomisation triggers for stations and roadstops */
enum class StationRandomTrigger : uint8_t {
	NewCargo, ///< Trigger station on new cargo arrival.
	CargoTaken, ///< Trigger station when cargo is completely taken.
	VehicleArrives, ///< Trigger platform when train arrives.
	VehicleDeparts, ///< Trigger platform when train leaves.
	VehicleLoads, ///< Trigger platform when train loads/unloads.
	PathReservation, ///< Trigger platform when train reserves path.
};
using StationRandomTriggers = EnumBitSet<StationRandomTrigger, uint8_t>;

/** Animation triggers for stations and roadstops. */
enum class StationAnimationTrigger : uint8_t {
	Built, ///< Trigger tile when built.
	NewCargo, ///< Trigger station on new cargo arrival.
	CargoTaken, ///< Trigger station when cargo is completely taken.
	VehicleArrives, ///< Trigger platform when train arrives.
	VehicleDeparts, ///< Trigger platform when train leaves.
	VehicleLoads, ///< Trigger platform when train loads/unloads.
	AcceptanceTick, ///< Trigger station every 250 ticks.
	TileLoop, ///< Trigger in the periodic tile loop.
	PathReservation, ///< Trigger platform when train reserves path.
	End
};
using StationAnimationTriggers = EnumBitSet<StationAnimationTrigger, uint16_t>;

/** Status of a cargo at a station, see GoodsEntry::State. */
enum class GoodsEntryState : uint8_t {
	/**
	 * Set when the station accepts the cargo currently for final deliveries.
	 * It is updated every STATION_ACCEPTANCE_TICKS ticks by checking surrounding tiles for acceptance >= 8/8.
	 */
	Acceptance = 0,

	/**
	 * This indicates whether a cargo has a rating at the station.
	 * Set when cargo was ever waiting at the station.
	 * It is set when cargo supplied by surrounding tiles is moved to the station, or when
	 * arriving vehicles unload/transfer cargo without it being a final delivery.
	 *
	 * This flag is cleared after 255 * STATION_RATING_TICKS of not having seen a pickup.
	 */
	Rating = 1,

	/**
	 * Set when a vehicle ever delivered cargo to the station for final delivery.
	 * This flag is never cleared.
	 */
	EverAccepted = 2,

	/**
	 * Set when cargo was delivered for final delivery last month.
	 * This flag is set to the value of State::CurrentMonth at the start of each month.
	 */
	LastMonth = 3,

	/**
	 * Set when cargo was delivered for final delivery this month.
	 * This flag is reset on the beginning of every month.
	 */
	CurrentMonth = 4,

	/**
	 * Set when cargo was delivered for final delivery during the current STATION_ACCEPTANCE_TICKS interval.
	 * This flag is reset every STATION_ACCEPTANCE_TICKS ticks.
	 */
	AcceptedBigtick = 5,
};
using GoodsEntryStates = EnumBitSet<GoodsEntryState, uint8_t>;

/** Animation triggers for airport tiles */
enum class AirportAnimationTrigger : uint8_t {
	Built, ///< Triggered when the airport is built (for all tiles at the same time).
	TileLoop, ///< Triggered in the periodic tile loop.
	NewCargo, ///< Triggered when new cargo arrives at the station (for all tiles at the same time).
	CargoTaken, ///< Triggered when a cargo type is completely removed from the station (for all tiles at the same time).
	AcceptanceTick, ///< Triggered every 250 ticks (for all tiles at the same time).
	AirplaneTouchdown, ///< Triggered when an airplane (not a helicopter) touches down at the airport (for single tile).
};
using AirportAnimationTriggers = EnumBitSet<AirportAnimationTrigger, uint8_t>;

/* The different catchment area sizes. */
static constexpr uint CA_NONE = 0; ///< Catchment when the station has no facilities
static constexpr uint CA_BUS = 3; ///< Catchment for bus stops with "modified catchment" enabled
static constexpr uint CA_TRUCK = 3; ///< Catchment for truck stops with "modified catchment" enabled
static constexpr uint CA_TRAIN = 4; ///< Catchment for train stations with "modified catchment" enabled
static constexpr uint CA_DOCK = 5; ///< Catchment for docks with "modified catchment" enabled

static constexpr uint CA_UNMODIFIED = 4; ///< Catchment for all stations with "modified catchment" disabled

static constexpr uint MAX_CATCHMENT = 10; ///< Maximum catchment for airports with "modified catchment" enabled

static const uint MAX_LENGTH_STATION_NAME_CHARS = 32; ///< The maximum length of a station name in characters including '\0'


#endif /* STATION_TYPE_H */
