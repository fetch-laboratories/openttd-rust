/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file services_industry.h Canonical native industry town association. */
#ifndef RUST_SERVICES_INDUSTRY_H
#define RUST_SERVICES_INDUSTRY_H
#include "../industry.h"
#include "../newgrf_industrytiles.h"
#include "services_ffi.h"
#include "../industry_map.h"
inline Industry *RustIndustryByTile(uint32_t tile) noexcept { return GetIndustryByTile(TileIndex{tile}); }
inline uint16_t RustIndustryTileIndex(uint32_t tile) noexcept { return GetIndustryIndex(TileIndex{tile}).base(); }
inline void RustResetIndustryConstruction(uint32_t tile) noexcept { ResetIndustryConstructionStage(TileIndex{tile}); }
#endif /* RUST_SERVICES_INDUSTRY_H */
