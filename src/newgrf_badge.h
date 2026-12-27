/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_badge.h Functions related to NewGRF badges. */

#ifndef NEWGRF_BADGE_H
#define NEWGRF_BADGE_H

#include "newgrf.h"
#include "newgrf_badge_type.h"
#include "newgrf_commons.h"
#include "stringfilter_type.h"
#include "strings_type.h"
#include "timer/timer_game_calendar.h"

/* Badge, its sprite information and _badges are defined in Rust (newgrf_badge.rs); C++ reads them in place. */
struct SpriteGroup;
#include "rust/rust_vector.h"
#include "rust/call_ffi.h"
#include "rust/owned_bytes.h"
#include "abi-record-newgrf_badge.h"
#include "abi-record-probe.h"

extern "C" RustVector<Badge> *openttd_rust_badge_specs();
extern "C" RustVector<BadgeID> *openttd_rust_badge_classes();
/* GetOrCreateBadge(label).index, for the fixtures that create badges (tools/kept-fixture-exports.txt). */
extern "C" uint32_t openttd_rust_badge_get_or_create(const uint8_t *label, size_t size);

/** List of known badges. */
inline RustVector<Badge> &_badge_specs = *openttd_rust_badge_specs();
/** List of known badge classes. */
inline RustVector<BadgeID> &_badge_classes = *openttd_rust_badge_classes();

/**
 * Get a read-only view of badges.
 * @return Span of badges.
 */
inline std::span<const Badge> GetBadges()
{
	return _badge_specs;
}

/**
 * Get a read-only view of class badge index.
 * @return Span of badges.
 */
inline std::span<const BadgeID> GetClassBadges()
{
	return _badge_classes;
}

/**
 * Get a badge if it exists.
 * @param index Index of badge.
 * @returns Badge with specified index, or nullptr if it does not exist.
 */
inline Badge *GetBadge(BadgeID index)
{
	if (index.base() >= std::size(_badge_specs)) return nullptr;
	return &_badge_specs[index.base()];
}

/**
 * VariableGRFFileProps::GetSpriteGroup of a badge's sprite information.
 * @param props The badge's sprite information.
 * @param feature The feature.
 * @return The sprite group of the feature, or nullptr if not present.
 */
inline const SpriteGroup *GetSpriteGroup(const OpenTTDBadgeGRFProps &props, GrfSpecFeature feature)
{
	auto it = std::ranges::lower_bound(props.spritegroups, feature, std::less{}, &OpenTTDBadgeSpriteGroup::first);
	if (it == std::end(props.spritegroups) || it->first != feature) return nullptr;
	return it->second;
}

PalSpriteID GetBadgeSprite(const Badge &badge, GrfSpecFeature feature, std::optional<TimerGameCalendar::Date> introduction_date, PaletteID remap);

/** A list of badges for one call into Rust. */
inline OpenTTDBadgeSpan RustBadgeSpan(std::span<const BadgeID> badges) { return {badges.data(), badges.size()}; }

/* newgrf_badge.rs makes the list of badges and tests against it. */
extern "C" {
void OPENTTD_RUST_CALL openttd_rust_badge_text_filter_destroy(OpenTTDBadgeTextFilter &text_filter);
uint8_t OPENTTD_RUST_CALL openttd_rust_badge_text_filter_filter(const OpenTTDBadgeTextFilter &text_filter, OpenTTDBadgeSpan badges);
void OPENTTD_RUST_CALL openttd_rust_badge_text_filter_make(OpenTTDBadgeTextFilter &text_filter, OpenTTDStringFilter &filter, uint8_t feature);
}

/** The badges of a feature whose name matches a text. */
class BadgeTextFilter : private OpenTTDBadgeTextFilter {
public:
	/**
	 * Construct a badge text filter.
	 * @param filter string filter.
	 * @param feature feature being used.
	 */
	BadgeTextFilter(StringFilter &filter, GrfSpecFeature feature) : OpenTTDBadgeTextFilter{} { openttd_rust_badge_text_filter_make(*this, filter.Record(), feature); }
	BadgeTextFilter(const BadgeTextFilter &) = delete;
	void operator=(const BadgeTextFilter &) = delete;
	~BadgeTextFilter() { openttd_rust_badge_text_filter_destroy(*this); }

	/** Test if any of the given badges matches the filtered badge list. */
	bool Filter(std::span<const BadgeID> badges) const { return openttd_rust_badge_text_filter_filter(*this, RustBadgeSpan(badges)) != 0; }
};

#endif /* NEWGRF_BADGE_H */
