/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file industry_table.h The industry service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_INDUSTRY_TABLE_H
#define RUST_INDUSTRY_TABLE_H
#include "service_defaults.hpp"
#include "industry_ffi.h"
#include "abi-table-industry.h"
#include "abi-table-industry_tile.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct OpenTTDIndustryTilePolicyServices {
	void (*object_in_way)(OpenTTDIndustryCost *, const OpenTTDIndustrySpecHandle *) OPENTTD_INDUSTRY_NOEXCEPT OPENTTD_SERVICE_DEFAULT(object_in_way);
	const OpenTTDCommandServices *command_checks;
} OpenTTDIndustryTilePolicyServices;
#ifdef __cplusplus
}
#endif
#endif /* RUST_INDUSTRY_TABLE_H */
