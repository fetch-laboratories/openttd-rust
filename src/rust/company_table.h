/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file company_table.h The company and finance service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_COMPANY_TABLE_H
#define RUST_COMPANY_TABLE_H
#include "company_ffi.h"
#include "service_defaults.hpp"

struct CompanySettings;
struct OpenTTDCompanyRecord;
struct RustPoolDescriptor;
/** The finance services the money paths of other owners share. */
struct OpenTTDCompanyFinanceServices {
	void (OPENTTD_RUST_CALL *set_current_company)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_current_company);
	bool (OPENTTD_RUST_CALL *networking)() noexcept OPENTTD_SERVICE_DEFAULT(networking);
	void (OPENTTD_RUST_CALL *invalidate_company_windows)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(invalidate_company_windows);
	const RustPoolDescriptor *const *pool; ///< `&_company_pool.descriptor`.
};

#include "abi-table-company.h"
#endif /* RUST_COMPANY_TABLE_H */
