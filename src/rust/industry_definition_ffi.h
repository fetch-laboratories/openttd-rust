/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file industry_definition_ffi.h Native inputs of the Rust industry definitions. */
#ifndef RUST_INDUSTRY_DEFINITION_FFI_H
#define RUST_INDUSTRY_DEFINITION_FFI_H
#include "service_defaults.hpp"
#include "newgrf_bytereader_ffi.h"
#include "../industrytype.h"
struct OpenTTDGrfLoadingServices;
struct OpenTTDSharedServices;
/** Rust owns the specs; the original tables stay native. Calls hold the game-state mutex. */
struct OpenTTDIndustryDefinitionServices {
	const OpenTTDSharedServices *shared;
	const IndustrySpec *origin;
	const IndustryTileSpec *origin_tiles;
};
const OpenTTDIndustryDefinitionServices &GetIndustryDefinitionServices() noexcept;
extern "C" {
uint8_t openttd_rust_industry_file_badge_abi(const GRFFile *, bool, uint32_t);
extern "C++" inline bool openttd_rust_industry_file_badge(const GRFFile *a0, bool a1, BadgeID a2) { return openttd_rust_industry_file_badge_abi(a0, a1, a2.base()) != 0; }
}
#endif
