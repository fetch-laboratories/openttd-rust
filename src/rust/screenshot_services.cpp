/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file screenshot_services.cpp What the screenshots of Rust (`screenshot.rs`) call in C++. */
#include "../stdafx.h"
#include "../smallmap_gui.h"
#include "../tile_type.h"
#include "screenshot_table.h"
#include "service_table_check.hpp"
#include "../safeguards.h"

static const OpenTTDScreenshotServices _rust_screenshot_services{
	.small_map_owner_pixels = [](uint32_t tile, uint8_t type) noexcept -> uint32_t {
		return GetSmallMapOwnerPixels(TileIndex{tile}, static_cast<TileType>(type), IncludeHeightmap::Never);
	},
};
[[maybe_unused]] static const bool _rust_screenshot_bound = (openttd_rust_screenshot_bind(&_rust_screenshot_services), true);
#include "abi-visit-OpenTTDScreenshotServices.hpp"
bool CheckAbi_screenshot() { return AbiServicesComplete(_rust_screenshot_services); }
