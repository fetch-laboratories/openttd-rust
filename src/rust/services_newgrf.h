/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_newgrf.h Shared NewGRF leaves for synchronous Rust services. */
#ifndef RUST_SERVICES_NEWGRF_H
#define RUST_SERVICES_NEWGRF_H
#include "../command_type.h"
#include "newgrf_class_ffi.h"
#include "abi-record-probe.h"
#include "../newgrf.h"
#include "../newgrf_commons.h"
#include "../newgrf_debug.h"
#include "../newgrf_sound.h"
#include "../debug.h"
#include "../newgrf_house.h"
#include "../house.h"
#include "../town_map.h"
#include "../newgrf_spritegroup.h"
#include "../industrytype.h"
#include "../newgrf_badge.h"
#include "../newgrf_railtype.h"
#include "../newgrf_roadtype.h"
#include "../town.h"
#include "../newgrf_config.h"
#include "../newgrf/newgrf_internal.h"
#include "../rev.h"
inline void RustGRFPlayTileSound(const GRFFile *file, uint16_t sound, uint32_t tile) noexcept { PlayTileSound(file, sound, TileIndex{tile}); }
inline int32_t RustHouseAge(uint32_t tile) noexcept { return GetHouseAge(TileIndex{tile}).base(); }
inline uint8_t RustHouseRandomBits(uint32_t tile) noexcept { return GetHouseRandomBits(TileIndex{tile}); }
inline uint8_t RustHouseRandomTriggers(uint32_t tile) noexcept { return GetHouseRandomTriggers(TileIndex{tile}).base(); }

/* These synchronous field reads borrow live native objects. Callers retain
 * the original non-null resolver/file preconditions; nothing is cached. */
template <typename Spec>
inline bool RustSpecHasSpriteGroups(const Spec *spec) noexcept { return spec->grf_prop.HasSpriteGroups(); }

inline uint32_t RustNewGRFVersion() noexcept { return _openttd_newgrf_version; }

template <typename Spec>
inline OpenTTDBadgeSpan RustSpecBadgeView(const Spec *spec) noexcept { return {spec->badges.data(), spec->badges.size()}; }

/* Preserve native default-livery and nullable-file translation behavior. */
inline uint32_t RustCompanyInfo(uint8_t owner, const Livery *livery) noexcept { return GetCompanyInfo(CompanyID(owner), livery); }


/* Native frame address only; Rust retains common/feature scope selection. */
inline ScopeResolver *RustResolverBaseScope(ResolverObject *resolver, uint8_t, uint8_t) noexcept { return &resolver->default_scope; }

template <typename Spec> inline uint16_t RustSpecLocalID(const Spec *spec) noexcept { return spec->grf_prop.local_id; }


inline void RustCloseNewGRFInspect(GrfSpecFeature feature, uint32_t index) noexcept { DeleteNewGRFInspectWindow(feature, index); }

#endif /* RUST_SERVICES_NEWGRF_H */
