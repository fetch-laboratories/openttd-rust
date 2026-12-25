/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file industry_table.h The industry service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_INDUSTRY_TABLE_H
#define RUST_INDUSTRY_TABLE_H
#include "service_defaults.hpp"
#include "environment_table.h"
#include "industry_ffi.h"
#include "abi-table-industry.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct OpenTTDIndustryGenerationServices {
	bool (*set_progress)(OpenTTDIndustryGenerationContext *, bool, uint32_t) OPENTTD_INDUSTRY_NOEXCEPT OPENTTD_SERVICE_DEFAULT(set_progress);
	bool (*increase_progress)(OpenTTDIndustryGenerationContext *, bool) OPENTTD_INDUSTRY_NOEXCEPT OPENTTD_SERVICE_DEFAULT(increase_progress);
} OpenTTDIndustryGenerationServices;
typedef struct OpenTTDIndustryCostServices {
	void (*zero)(OpenTTDIndustryCost *) OPENTTD_INDUSTRY_NOEXCEPT OPENTTD_SERVICE_DEFAULT(zero);
	void (*error)(OpenTTDIndustryCost *, uint32_t) OPENTTD_INDUSTRY_NOEXCEPT OPENTTD_SERVICE_DEFAULT(error);
	void (*expense_money)(OpenTTDIndustryCost *, uint8_t, int64_t) OPENTTD_INDUSTRY_NOEXCEPT OPENTTD_SERVICE_DEFAULT(expense_money);
	bool (*success)(const OpenTTDIndustryCost *) OPENTTD_INDUSTRY_NOEXCEPT OPENTTD_SERVICE_DEFAULT(success);
} OpenTTDIndustryCostServices;
typedef struct OpenTTDIndustryTilePolicyServices {
	void (*object_in_way)(OpenTTDIndustryCost *, const OpenTTDIndustrySpecHandle *) OPENTTD_INDUSTRY_NOEXCEPT OPENTTD_SERVICE_DEFAULT(object_in_way);
	const OpenTTDCommandServices *command_checks;
} OpenTTDIndustryTilePolicyServices;
/** The industry tile tables and the toffee quarry offset. */
typedef struct OpenTTDIndustryTileServices {
	const OpenTTDSharedServices *shared;
	uint8_t (*toffee_offset)(uint8_t) OPENTTD_INDUSTRY_NOEXCEPT OPENTTD_SERVICE_DEFAULT(toffee_offset);
	const struct OpenTTDIndustryResolverServices *(*resolver)(void) OPENTTD_INDUSTRY_NOEXCEPT OPENTTD_SERVICE_DEFAULT(resolver);
} OpenTTDIndustryTileServices;
#ifdef __cplusplus
}
#endif
#endif /* RUST_INDUSTRY_TABLE_H */
