/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Stuff related to the (main) toolbar (`toolbar_gui.h`): what the toolbars change in the game and in
//! what is drawn. The windows are in `openttd-gui`.

use crate::command_post;
use crate::game_state::GameState;
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::linkgraph_schedule;
use crate::math::clamp;
use crate::services_assert::shared;
use crate::settings_type::{settings_client, settings_game};
use crate::timer_game_calendar::{self, CalendarTime, CalendarYear, convert_ymd_to_date};
use crate::timer_game_common::economy_date;
use crate::timer_game_economy::{self, EconomyDate};
use crate::vehicle_base::vehicles;
use crate::viewport::{
    draw_bounding_boxes, draw_dirty_blocks, set_draw_bounding_boxes, set_draw_dirty_blocks,
};
use crate::widget::draw::{draw_widget_outlines, set_draw_widget_outlines};

/// `_toolbar_width`: width of the toolbar, shared by statusbar. The toolbar stores it.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_toolbar_width")]
static TOOLBAR_WIDTH: GameState<u32> = GameState::new(0);

/// `_toolbar_width`.
#[expect(unsafe_code, reason = "one load of the module's static")]
#[must_use]
pub fn toolbar_width() -> u32 {
    // SAFETY: The contract of `game_state.rs`; the load takes no reference.
    unsafe { TOOLBAR_WIDTH.get().read() }
}

/// Store `_toolbar_width`.
#[expect(unsafe_code, reason = "one store to the module's static")]
pub fn set_toolbar_width(width: u32) {
    // SAFETY: The contract of `game_state.rs`; the store takes no reference.
    unsafe { TOOLBAR_WIDTH.get().write(width) };
}

/// Switch what is drawn for the developers of `NewGRF`s, over its static.
fn toggle_drawing(drawn: fn() -> bool, set_drawn: fn(bool)) {
    // Always allow to toggle them off
    if settings_client().gui.newgrf_developer_tools.get() || drawn() {
        set_drawn(!drawn());
        mark_whole_screen_dirty();
    }
}

/// `ToggleBoundingBoxes`: toggle drawing of sprites' bounding boxes. It has only an effect when
/// `newgrf_developer_tools` are active.
pub fn toggle_bounding_boxes() {
    toggle_drawing(draw_bounding_boxes, set_draw_bounding_boxes);
}

/// `ToggleDirtyBlocks`: toggle drawing of the dirty blocks. It has only an effect when
/// `newgrf_developer_tools` are active.
pub fn toggle_dirty_blocks() {
    toggle_drawing(draw_dirty_blocks, set_draw_dirty_blocks);
}

/// `ToggleWidgetOutlines`: toggle drawing of widget outlines. It has only an effect when
/// `newgrf_developer_tools` are active.
pub fn toggle_widget_outlines() {
    toggle_drawing(draw_widget_outlines, set_draw_widget_outlines);
}

/// `SetStartingYear`: set the starting year for a scenario.
pub fn set_starting_year(year: CalendarYear) {
    let starting_year = clamp(year, CalendarTime::MIN_YEAR, CalendarTime::MAX_YEAR);
    settings_game()
        .game_creation
        .starting_year
        .set(starting_year);
    let new_calendar_date = convert_ymd_to_date(starting_year, 0, 1);
    let new_economy_date = EconomyDate::from_base(new_calendar_date.base());

    // We must set both Calendar and Economy dates to keep them in sync. Calendar first.
    timer_game_calendar::set_date(new_calendar_date, 0);

    // If you open a savegame as a scenario, there may already be link graphs and/or vehicles. These
    // use economy date.
    let schedule = (command_post::services().session)().schedule();
    linkgraph_schedule::shift_dates(schedule, new_economy_date - economy_date());
    for v in vehicles(shared()) {
        v.shift_dates(new_economy_date - economy_date());
    }

    // Only change the date after changing cached values above.
    timer_game_economy::set_date(new_economy_date, 0);
}

/// `ToggleBoundingBoxes`, for the main window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_toggle_bounding_boxes() {
    toggle_bounding_boxes();
}

/// `ToggleDirtyBlocks`, for the main window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_toggle_dirty_blocks() {
    toggle_dirty_blocks();
}

/// `ToggleWidgetOutlines`, for the main window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_toggle_widget_outlines() {
    toggle_widget_outlines();
}
