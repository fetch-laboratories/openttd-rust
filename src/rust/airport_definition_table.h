/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file airport_definition_table.h The native inputs of the Rust airport definitions; only the C++ that fills or calls it includes this header. */
#ifndef RUST_AIRPORT_DEFINITION_TABLE_H
#define RUST_AIRPORT_DEFINITION_TABLE_H
#include "../newgrf_airport.h"
/** Rust owns the specs; the default tables stay native constants, which Rust clones. Calls hold the game-state mutex. */
struct OpenTTDAirportDefinitionServices {
	const AirportSpec *origin; ///< `_origin_airport_specs`, of NEW_AIRPORT_OFFSET specs.
	const AirportTileSpec *origin_tiles; ///< `_origin_airporttile_specs`, of NEW_AIRPORTTILE_OFFSET specs.
};
const OpenTTDAirportDefinitionServices &GetAirportDefinitionServices() noexcept;
#endif /* RUST_AIRPORT_DEFINITION_TABLE_H */
