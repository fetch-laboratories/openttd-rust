/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file slider_type.h Types related to the horizontal slider widget. */

#ifndef SLIDER_TYPE_H
#define SLIDER_TYPE_H

#include "core/geometry_type.hpp"
#include "gfx_type.h"
#include "rust/slider_ffi.h"

using SliderMarkFunc = std::optional<std::string>(int nmarks, int mark, int value);

/** Call the #SliderMarkFunc that \a context points to, for Rust. */
inline uint8_t CallSliderMarkFunc(const void *context, int32_t nmarks, int32_t mark, int32_t value, OpenTTDRustStringSink sink, void *target) noexcept
{
	SliderMarkFunc *mark_func = *static_cast<SliderMarkFunc *const *>(context);
	const std::optional<std::string> str = mark_func(nmarks, mark, value);
	if (!str.has_value()) return 0;
	sink(target, reinterpret_cast<const uint8_t *>(str->data()), str->size());
	return 1;
}

/**
 * Draw a slider widget with knob at given value
 * @param r Rectangle to draw the widget in
 * @param wedge_colour Colour to draw wedge.
 * @param handle_colour Colour to draw handle.
 * @param text_colour Colour of text.
 * @param min_value Minimum value of slider
 * @param max_value Maximum value of slider
 * @param nmarks Number of marks to display (when mark_func is provided.)
 * @param value Value to put the slider at
 * @param mark_func Callback function to get the text to draw on a mark.
 */
inline void DrawSliderWidget(Rect r, Colours wedge_colour, Colours handle_colour, TextColour text_colour, int min_value, int max_value, int nmarks, int value, SliderMarkFunc *mark_func)
{
	const OpenTTDSlider slider{
		.r = r,
		.min_value = min_value,
		.max_value = max_value,
		.nmarks = nmarks,
		.value = value,
		.text_colour = text_colour,
		.wedge_colour = wedge_colour,
		.handle_colour = handle_colour,
	};
	openttd_rust_draw_slider_widget(&slider, mark_func != nullptr ? CallSliderMarkFunc : nullptr, &mark_func);
}

/**
 * Handle click on a slider widget to change the value
 * @param r      Rectangle of the widget
 * @param pt     Clicked point
 * @param min_value Minimum value of slider
 * @param max_value Maximum value of slider
 * @param nmarks Number of marks displayed. Value will be rounded to nearest mark.
 * @param value[in,out] Value to modify
 * @return       True if the value setting was modified
 */
inline bool ClickSliderWidget(Rect r, Point pt, int min_value, int max_value, int nmarks, int &value)
{
	const int new_value = openttd_rust_click_slider_widget(&r, pt, min_value, max_value, nmarks);
	const bool changed = new_value != value;
	value = new_value;
	return changed;
}

inline bool ClickSliderWidget(Rect r, Point pt, int min_value, int max_value, int nmarks, uint8_t &value)
{
	int tmp_value = value;
	if (!ClickSliderWidget(r, pt, min_value, max_value, nmarks, tmp_value)) return false;
	value = tmp_value;
	return true;
}

#endif /* SLIDER_TYPE_H */
