/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file settings_gui.h Functions for setting GUIs. */

#ifndef SETTING_GUI_H
#define SETTING_GUI_H

#include "gfx_type.h"
#include "dropdown_type.h"
#include "widget_type.h"

/** Width of setting buttons */
#define SETTING_BUTTON_WIDTH  ((int)NWidgetScrollbar::GetHorizontalDimension().width * 2)
/** Height of setting buttons */
#define SETTING_BUTTON_HEIGHT ((int)NWidgetScrollbar::GetHorizontalDimension().height)

/**
 * Draw [<][>] boxes.
 * @param x the x position to draw
 * @param y the y position to draw
 * @param button_colour the colour of the button
 * @param state 0 = none clicked, 1 = first clicked, 2 = second clicked
 * @param clickable_left is the left button clickable?
 * @param clickable_right is the right button clickable?
 */
inline void DrawArrowButtons(int x, int y, Colours button_colour, uint8_t state, bool clickable_left, bool clickable_right) { openttd_rust_draw_arrow_buttons(x, y, button_colour, state, clickable_left, clickable_right); }

/**
 * Draw a dropdown button.
 * @param x the x position to draw
 * @param y the y position to draw
 * @param button_colour the colour of the button
 * @param state true = lowered
 * @param clickable is the button clickable?
 */
inline void DrawDropDownButton(int x, int y, Colours button_colour, bool state, bool clickable) { openttd_rust_draw_drop_down_button(x, y, button_colour, state, clickable); }

/**
 * Draw a toggle button.
 * @param x the x position to draw
 * @param y the y position to draw
 * @param button_colour the colour of the button.
 * @param background background colour.
 * @param state true = lowered
 * @param clickable is the button clickable?
 */
inline void DrawBoolButton(int x, int y, Colours button_colour, Colours background, bool state, bool clickable) { openttd_rust_draw_bool_button(x, y, button_colour, background, state, clickable); }

/** Show the music set drop down list on a window (Rust: `settings_gui/game_options.rs`, #1510). */
inline void ShowMusicSetDropDownList(OpenTTDWindow *w, WidgetID widget) { openttd_rust_show_music_set_drop_down_list(w, widget); }

/* Actually implemented in music_gui.cpp */
void ChangeMusicSet(int index);

#endif /* SETTING_GUI_H */

