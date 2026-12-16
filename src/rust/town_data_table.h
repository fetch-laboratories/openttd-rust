/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file town_data_table.h The town-data import table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_TOWN_DATA_TABLE_H
#define RUST_TOWN_DATA_TABLE_H
#include "town_data_ffi.h"

/* Every JSON operation, including parse exceptions, completes inside load or
 * feature; the commands raise no ordinary exception. */
struct OpenTTDTownDataServices {
	void (*expand)(uint16_t, uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(expand);
	uint8_t (*feature)(OpenTTDTownDataFrame *, size_t, OpenTTDTownDataFeature *) noexcept OPENTTD_SERVICE_DEFAULT(feature);
	uint16_t (*found)(const OpenTTDTownDataFrame *, uint32_t, TownSize, bool, TownLayout, bool, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(found);
	const OpenTTDTownFoundingServices *founding;
	bool (*load)(OpenTTDTownDataFrame *) noexcept OPENTTD_SERVICE_DEFAULT(load);
	OpenTTDByteSpan (*name)(const OpenTTDTownDataFrame *) noexcept OPENTTD_SERVICE_DEFAULT(name);
	void (*place_sign)(uint32_t, const OpenTTDTownDataFrame *) noexcept OPENTTD_SERVICE_DEFAULT(place_sign);
	const OpenTTDSharedServices *shared;
};
#endif /* RUST_TOWN_DATA_TABLE_H */
