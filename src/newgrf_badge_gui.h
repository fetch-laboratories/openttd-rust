/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_badge_gui.h GUI functions related to NewGRF badges. */

#ifndef NEWGRF_BADGE_GUI_H
#define NEWGRF_BADGE_GUI_H


#include "dropdown_type.h"
#include "newgrf.h"
#include "newgrf_badge.h"
#include "newgrf_badge_type.h"
#include "strings_type.h"
#include "timer/timer_game_calendar.h"
#include "rust/call_ffi.h"

#include "abi-record-newgrf_badge_gui.h"

/* The records of newgrf_badge_gui.rs in the core, and the functions of newgrf_badge_gui.rs in openttd-gui.
 * No entry keeps a pointer. */
extern "C" {
/** \a introduction_date is null for none. */
void OPENTTD_RUST_CALL openttd_rust_draw_badge_column(const Rect *r, int32_t column_group, const OpenTTDGUIBadgeClasses &gui_classes, OpenTTDBadgeSpan badges, uint8_t feature, const TimerGameCalendar::Date *introduction_date, uint32_t remap);
int32_t OPENTTD_RUST_CALL openttd_rust_draw_badge_name_list(const Rect *r, OpenTTDBadgeSpan badges);
void OPENTTD_RUST_CALL openttd_rust_gui_badge_classes_destroy(OpenTTDGUIBadgeClasses &gui_classes);
void OPENTTD_RUST_CALL openttd_rust_gui_badge_classes_make(OpenTTDGUIBadgeClasses &gui_classes, uint8_t feature);
}

/** The classes of badges that a feature uses, with the columns to display. */
class GUIBadgeClasses : public OpenTTDGUIBadgeClasses {
public:
	GUIBadgeClasses() : OpenTTDGUIBadgeClasses{} {}
	explicit GUIBadgeClasses(GrfSpecFeature feature) : OpenTTDGUIBadgeClasses{} { openttd_rust_gui_badge_classes_make(*this, feature); }
	GUIBadgeClasses(const GUIBadgeClasses &) = delete;
	GUIBadgeClasses &operator=(GUIBadgeClasses &&other) { std::swap<OpenTTDGUIBadgeClasses>(*this, other); return *this; }
	~GUIBadgeClasses() { openttd_rust_gui_badge_classes_destroy(*this); }

	inline std::span<const OpenTTDGUIBadgeClass> GetClasses() const { return this->gui_classes; }
	inline std::span<const uint> GetColumnWidths() const { return this->column_widths; }

	/**
	 * Get total width of all columns.
	 * @returns sum of all column widths.
	 */
	inline uint GetTotalColumnsWidth() const { return std::accumulate(std::begin(this->column_widths), std::end(this->column_widths), 0U); }
};

/** Draw names for a list of badge labels, and return the vertical position after drawing is complete. */
inline int DrawBadgeNameList(Rect r, std::span<const BadgeID> badges, GrfSpecFeature) { return openttd_rust_draw_badge_name_list(&r, RustBadgeSpan(badges)); }

/** Draw a badge column group. */
inline void DrawBadgeColumn(Rect r, int column_group, const GUIBadgeClasses &gui_classes, std::span<const BadgeID> badges, GrfSpecFeature feature, std::optional<TimerGameCalendar::Date> introduction_date, PaletteID remap)
{
	openttd_rust_draw_badge_column(&r, column_group, gui_classes, RustBadgeSpan(badges), feature, introduction_date.has_value() ? &*introduction_date : nullptr, remap);
}

#endif /* NEWGRF_BADGE_GUI_H */
