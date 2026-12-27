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
#include "rust/string_services.h"

#include "abi-record-newgrf_badge_gui.h"

/* The records of newgrf_badge_gui.rs in the core, and the functions of newgrf_badge_gui.rs in openttd-gui.
 * No entry keeps a pointer. */
extern "C" {
void OPENTTD_RUST_CALL openttd_rust_add_badge_dropdown_filters(OpenTTDWindow *w, int32_t container_id, int32_t widget, uint8_t colour, uint8_t feature, OpenTTDBadgeFilters *filters);
void OPENTTD_RUST_CALL openttd_rust_badge_filters_destroy(OpenTTDBadgeFilters &filters);
uint8_t OPENTTD_RUST_CALL openttd_rust_badge_filters_filter(const OpenTTDBadgeFilters &filters, OpenTTDBadgeSpan badges);
/** \a introduction_date is null for none. */
void OPENTTD_RUST_CALL openttd_rust_draw_badge_column(const Rect *r, int32_t column_group, const OpenTTDGUIBadgeClasses &gui_classes, OpenTTDBadgeSpan badges, uint8_t feature, const TimerGameCalendar::Date *introduction_date, uint32_t remap);
int32_t OPENTTD_RUST_CALL openttd_rust_draw_badge_name_list(const Rect *r, OpenTTDBadgeSpan badges);
void OPENTTD_RUST_CALL openttd_rust_get_badge_filter_string(const OpenTTDBadgeFilters &filters, int32_t widget, void (*append)(void *, const uint8_t *, size_t), void *result);
void OPENTTD_RUST_CALL openttd_rust_gui_badge_classes_destroy(OpenTTDGUIBadgeClasses &gui_classes);
void OPENTTD_RUST_CALL openttd_rust_gui_badge_classes_make(OpenTTDGUIBadgeClasses &gui_classes, uint8_t feature);
uint8_t OPENTTD_RUST_CALL openttd_rust_handle_badge_configuration_drop_down_click(uint8_t feature, uint32_t columns, int32_t result, int32_t click_result, OpenTTDBadgeFilters &choices);
void OPENTTD_RUST_CALL openttd_rust_replace_badge_configuration_list(OpenTTDWindow *w, const OpenTTDGUIBadgeClasses &gui_classes, uint32_t columns, const StringID *column_separators, size_t separator_count, uint8_t bg_colour);
void OPENTTD_RUST_CALL openttd_rust_select_badge_filter(OpenTTDBadgeFilters &filters, int32_t widget, int32_t index);
void OPENTTD_RUST_CALL openttd_rust_show_badge_configuration_list(OpenTTDWindow *w, const OpenTTDGUIBadgeClasses &gui_classes, uint32_t columns, const StringID *column_separators, size_t separator_count, uint8_t bg_colour, int32_t button);
void OPENTTD_RUST_CALL openttd_rust_show_badge_filter_list(OpenTTDWindow *w, const OpenTTDBadgeFilters &filters, int32_t widget, uint32_t palette);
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

/** The row of badge filters of a window, with its choices. */
class BadgeFilters : public OpenTTDBadgeFilters {
public:
	BadgeFilters() : OpenTTDBadgeFilters{} {}
	BadgeFilters(const BadgeFilters &) = delete;
	void operator=(const BadgeFilters &) = delete;
	~BadgeFilters() { openttd_rust_badge_filters_destroy(*this); }

	/** Whether a widget is one of the filters. */
	inline bool IsFilter(WidgetID widget) const { return IsInsideMM(widget, this->first, this->last); }

	/** Get the text of a filter. */
	inline std::string GetStringParameter(WidgetID widget) const
	{
		std::string result;
		openttd_rust_get_badge_filter_string(*this, widget, RustStringAppend, &result);
		return result;
	}

	/** Show the drop down list of badges of a filter, whose sprites are remapped by \a palette. */
	inline void ShowDropDownList(Window *w, WidgetID widget, PaletteID palette) const { openttd_rust_show_badge_filter_list(w, *this, widget, palette); }

	/** Take the choice of a filter's list: a badge, or any if it is negative. */
	inline void Select(WidgetID widget, int index) { openttd_rust_select_badge_filter(*this, widget, index); }
};

/** Tests badges against the choices of the filters. */
class BadgeDropdownFilter {
public:
	BadgeDropdownFilter(const BadgeFilters &conf) : badges(conf) {}

	/** Test if all chosen badges are present in the provided list. */
	bool Filter(std::span<const BadgeID> badges) const { return openttd_rust_badge_filters_filter(this->badges, RustBadgeSpan(badges)) != 0; }

private:
	const BadgeFilters &badges;
};

/** Draw names for a list of badge labels, and return the vertical position after drawing is complete. */
inline int DrawBadgeNameList(Rect r, std::span<const BadgeID> badges, GrfSpecFeature) { return openttd_rust_draw_badge_name_list(&r, RustBadgeSpan(badges)); }

/** Draw a badge column group. */
inline void DrawBadgeColumn(Rect r, int column_group, const GUIBadgeClasses &gui_classes, std::span<const BadgeID> badges, GrfSpecFeature feature, std::optional<TimerGameCalendar::Date> introduction_date, PaletteID remap)
{
	openttd_rust_draw_badge_column(&r, column_group, gui_classes, RustBadgeSpan(badges), feature, introduction_date.has_value() ? &*introduction_date : nullptr, remap);
}

/** Show the configuration of the badge classes of a window below its widget \a button. */
inline void ShowBadgeClassConfigurationList(Window *w, const GUIBadgeClasses &badge_class, uint columns, std::span<const StringID> column_separators, Colours bg_colour, WidgetID button)
{
	openttd_rust_show_badge_configuration_list(w, badge_class, columns, column_separators.data(), column_separators.size(), bg_colour, button);
}

/** Give the open configuration of a window its new state. */
inline void ReplaceBadgeClassConfigurationList(Window *w, const GUIBadgeClasses &badge_class, uint columns, std::span<const StringID> column_separators, Colours bg_colour)
{
	openttd_rust_replace_badge_configuration_list(w, badge_class, columns, column_separators.data(), column_separators.size(), bg_colour);
}

/** Handle the badge configuration drop down selection, and return whether the caller should reinitialise their widgets. */
inline bool HandleBadgeConfigurationDropDownClick(GrfSpecFeature feature, uint columns, int result, int click_result, BadgeFilters &choices)
{
	return openttd_rust_handle_badge_configuration_drop_down_click(feature, columns, result, click_result, choices) != 0;
}

/** Add badge drop down filter widgets to a container. The first gets the ID after \a widget. */
inline void AddBadgeDropdownFilters(Window *window, WidgetID container_id, WidgetID widget, Colours colour, GrfSpecFeature feature, BadgeFilters &filters)
{
	openttd_rust_add_badge_dropdown_filters(window, container_id, widget, colour, feature, &filters);
}

#endif /* NEWGRF_BADGE_GUI_H */
