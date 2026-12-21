/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
/** @file aircraft-range-company.cpp The range probe's one company, built through the record's typed members. */
#include "stdafx.h"
#include "company_base.h"

/* aircraft-range.cpp declares its own stand-ins for names company_base.h brings in, so the
 * company record is built in this translation unit and handed over opaque. */

/** Company 0's record: an AI, the only company of the probe's pool. */
OpenTTDCompanyRecord *AircraftRangeAiCompany()
{
	OpenTTDCompanyRecord *record = openttd_rust_company_record_new();
	record->index = CompanyID(0);
	record->is_ai = true;
	return record;
}
