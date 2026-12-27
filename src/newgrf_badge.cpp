 /*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_badge.cpp Functionality for NewGRF badges. */

#include "stdafx.h"
#include "newgrf.h"
#include "newgrf_badge.h"
#include "newgrf_badge_type.h"
#include "rust/services_ffi.h"
#include "timer/timer_game_calendar.h"

#include "safeguards.h"

extern "C" OpenTTDBadgeSprite openttd_rust_badge_sprite(const OpenTTDSharedServices *, const Badge *, uint8_t, uint8_t, int32_t, uint32_t);

/**
 * Get sprite for the given badge.
 * @param badge Badge being queried.
 * @param feature GRF feature being used.
 * @param introduction_date Introduction date of the item, if it has one.
 * @param remap Palette remap to use if the flag is company-coloured.
 * @returns Custom sprite to draw, or \c 0 if not available.
 */
PalSpriteID GetBadgeSprite(const Badge &badge, GrfSpecFeature feature, std::optional<TimerGameCalendar::Date> introduction_date, PaletteID remap)
{
	OpenTTDBadgeSprite ps = openttd_rust_badge_sprite(&GetRustSharedServices(), &badge, feature, introduction_date.has_value() ? 1 : 0, introduction_date.has_value() ? introduction_date->base() : 0, remap);
	return {ps.sprite, ps.pal};
}
