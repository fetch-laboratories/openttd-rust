/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The airport and airport tile specs a fixture reads, in both roles. The original's
 * are C++ records behind AirportSpec::Get and AirportTileSpec::Get; the candidate's
 * are Rust records behind newgrf_airport.h's and newgrf_airporttiles.h's inline accessors.
 */
#ifndef AIRPORT_SPEC_FIXTURE_HPP
#define AIRPORT_SPEC_FIXTURE_HPP
#include "newgrf_airport.h"
#include "newgrf_airporttiles.h"
#ifndef WITH_RUST
inline const AirportSpec *GetAirportSpec(uint8_t type) { return AirportSpec::Get(type); }
inline const AirportTileSpec *GetAirportTileSpec(StationGfx gfx) { return AirportTileSpec::Get(gfx); }
#endif
#endif /* AIRPORT_SPEC_FIXTURE_HPP */
