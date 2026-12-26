/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The IDs of the widgets of every window (`src/widgets`).
//!
//! The build script writes them from the C++ headers, which the scripts' `script_window.hpp` keeps
//! until phase 6. They are plain [`WidgetID`]s, as they are in the original: every callback of a
//! window receives a `WidgetID`, and several windows add an index to one.

use crate::cargo_type::CargoType;
use crate::economy_type::ScoreID;
use crate::textfile_type::TextfileType;
use crate::window_type::{INVALID_WIDGET, WidgetID};
use crate::zoom_type::ZoomLevel;

// What the headers take from others.
const MAX_COMPANIES: WidgetID = crate::company_type::MAX_COMPANIES as WidgetID;
const NUM_CARGO: WidgetID = CargoType::NUM_CARGO.base() as WidgetID;
const SCORE_BEGIN: WidgetID = ScoreID::SCORE_BEGIN.to_underlying() as WidgetID;
const SCORE_END: WidgetID = ScoreID::SCORE_END.to_underlying() as WidgetID;
const TFT_CONTENT_END: WidgetID = TextfileType::TFT_CONTENT_END.to_underlying() as WidgetID;
const ZOOM_LEVEL_MAX: WidgetID = ZoomLevel::Max.to_underlying() as WidgetID;

include!(concat!(env!("OUT_DIR"), "/widgets.rs"));
