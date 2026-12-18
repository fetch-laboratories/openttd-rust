/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file oldloader_table.h The old loader's table C++ fills for Rust; only oldloader.cpp includes this header. */
#ifndef RUST_OLDLOADER_TABLE_H
#define RUST_OLDLOADER_TABLE_H
#include "oldloader_ffi.h"
#include "service_defaults.hpp"

enum SavegameType : uint8_t;
struct OpenTTDSharedServices;
/** Map::Allocate, defined with the shared services in services.cpp; false when it threw. */
bool OPENTTD_RUST_CALL RustMapAllocate(uint32_t size_x, uint32_t size_y) noexcept;
/** What the old-savegame reader reaches of C++: two original sequences in their frames, which catch every exception, and the map allocation. */
struct OpenTTDOldLoaderServices {
	uint8_t (OPENTTD_RUST_CALL *load_ttd_main)(LoadgameState *) noexcept OPENTTD_SERVICE_DEFAULT(load_ttd_main);
	uint8_t (OPENTTD_RUST_CALL *load_tto_main)(LoadgameState *) noexcept OPENTTD_SERVICE_DEFAULT(load_tto_main);
	bool (OPENTTD_RUST_CALL *map_allocate)(uint32_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(map_allocate);
	SavegameType *savegame_type; ///< &_savegame_type.
	const OpenTTDSharedServices *shared;
	uint32_t *ttdp_version; ///< &_ttdp_version.
};
#endif /* RUST_OLDLOADER_TABLE_H */
