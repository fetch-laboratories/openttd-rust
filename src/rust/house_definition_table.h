/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file house_definition_table.h The native inputs of the Rust house definitions; only the C++ that fills or calls it includes this header. */
#ifndef RUST_HOUSE_DEFINITION_TABLE_H
#define RUST_HOUSE_DEFINITION_TABLE_H
#include "../house.h"
struct GRFFile;
struct OpenTTDHouseResolverServices;
/** Rust owns the specs; the original table stays native. Calls hold the game-state mutex. */
struct OpenTTDHouseDefinitionServices {
	const OpenTTDHouseResolverServices *resolver;
	const HouseSpec *origin;
};
const OpenTTDHouseDefinitionServices &GetHouseDefinitionServices() noexcept;
extern "C" uint8_t openttd_rust_house_file_badge(const OpenTTDHouseDefinitionServices *, const GRFFile *, uint32_t);
#endif /* RUST_HOUSE_DEFINITION_TABLE_H */
