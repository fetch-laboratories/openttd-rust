/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
/** @file aircraft-range-company.cpp The range probe's one company and its stations, built through the records' typed members. */
#include "stdafx.h"
#include "company_base.h"
#include "station_base.h"

/* aircraft-range.cpp declares its own stand-ins for names these headers bring in, so the
 * records are built in this translation unit and handed over opaque. */

/** Company 0's record: an AI, the only company of the probe's pool. */
OpenTTDCompanyRecord *AircraftRangeAiCompany()
{
	OpenTTDCompanyRecord *record = openttd_rust_company_record_new();
	record->index = CompanyID(0);
	record->is_ai = true;
	return record;
}

/** The record of station id, with an airport, owned by company 0. */
OpenTTDBaseStation *AircraftRangeStation(uint16_t id)
{
	OpenTTDBaseStation *record = openttd_rust_base_station_new();
	record->index = StationID(id);
	record->owner = CompanyID(0);
	record->facilities = StationFacility::Airport;
	return record;
}

/** Give the station record an open 7 by 7 airport of type 0 at tile, facing north. */
void AircraftRangeAirport(OpenTTDBaseStation *record, uint32_t tile)
{
	OpenTTDAirport &airport = record->airport;
	airport.tile = TileIndex{tile};
	airport.w = airport.h = 7;
	airport.type = 0;
	airport.rotation = DIR_N;
	airport.blocks = {};
}
