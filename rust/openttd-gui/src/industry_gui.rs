/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUIs related to industries (`industry_gui.cpp`): the window that funds or builds them, that of
//! one industry, the directory, and the industry chain window. The texts of `NewGRF` callbacks,
//! the types sorted by name, the displayed industry set for the smallmap, and what the scenario
//! editor does to all industries stand in `industry_gui.rs` of the core.

mod chain;
mod directory;
mod funding;
mod view;

pub(crate) use chain::{INDUSTRY_CARGOES_DESC, show_industry_cargoes_window};
pub(crate) use directory::{INDUSTRY_DIRECTORY_DESC, show_industry_directory};
pub(crate) use funding::{BUILD_INDUSTRY_DESC, show_build_industry_window};
pub(crate) use view::{INDUSTRY_VIEW_DESC, show_industry_view_window};
