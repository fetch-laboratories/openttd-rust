/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for league tables (`league_gui.cpp`). The windows are still C++ (#1515).

use openttd_kernels::gui_api::{
    iterate_league_tables, show_performance_league_table, show_script_league_table,
};

/// `ShowFirstLeagueTable`: open the first league table of a script, or that of the game if there is
/// none.
pub(crate) fn show_first_league_table() {
    if let Some(table) = iterate_league_tables().next() {
        show_script_league_table(table.index());
    } else {
        show_performance_league_table();
    }
}
