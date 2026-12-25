/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file industry_definition_ffi.h The industry definitions console's entry into the Rust industry definitions. */
#ifndef RUST_INDUSTRY_DEFINITION_FFI_H
#define RUST_INDUSTRY_DEFINITION_FFI_H
#include "../newgrf_badge_type.h"
#include "../industrytype.h"
extern "C" {
/* AddBadgeToSpecs over a file's staged industry or industry-tile specs, for the industry definitions console (tools/kept-fixture-exports.txt). */
uint8_t openttd_rust_industry_file_badge_abi(const GRFFile *, bool, uint32_t);
}
#endif
