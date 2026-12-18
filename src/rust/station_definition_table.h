/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_definition_table.h The native input of the Rust station definitions; only the C++ that fills or calls it includes this header. */
#ifndef RUST_STATION_DEFINITION_TABLE_H
#define RUST_STATION_DEFINITION_TABLE_H
#include "../sprite.h"
struct GRFFile;
/** Rust owns the station and road-stop specs; the original station layouts stay native. Calls hold the game-state mutex. */
struct OpenTTDStationDefinitionServices {
	const DrawTileSpriteSpan *origin; ///< _station_display_datas_rail, the eight original layouts of property 09.
};
const OpenTTDStationDefinitionServices &GetStationDefinitionServices() noexcept;
extern "C" uint8_t openttd_rust_road_stop_file_badge(const GRFFile *, uint32_t);
extern "C" uint8_t openttd_rust_station_file_badge(const GRFFile *, uint32_t);
#endif /* RUST_STATION_DEFINITION_TABLE_H */
