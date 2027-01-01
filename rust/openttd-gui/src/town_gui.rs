/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUIs related to towns (`town_gui.cpp`): local authority, town view (game and scenario editor),
//! town directory, and found town. The house picker stands in `house_picker_gui.rs`, and the
//! command callbacks and editor multi-town generation stand in `town_gui.rs` of the core.

mod authority;
mod directory;
mod found;
mod view;

pub(crate) use authority::TOWN_AUTHORITY_DESC;
pub(crate) use directory::{TOWN_DIRECTORY_DESC, show_town_directory};
pub(crate) use found::{FOUND_TOWN_DESC, show_found_town_window};
pub(crate) use view::{TOWN_EDITOR_VIEW_DESC, TOWN_GAME_VIEW_DESC, show_town_view_window};
