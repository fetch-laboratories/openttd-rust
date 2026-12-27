/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The base GUI for all vehicles (`vehicle_gui.cpp`). The rest of it is still C++ (#1511).

use openttd_core::bitmath_func::has_at_most_one_bit;
use openttd_kernels::gui_api::{
    EngineID, Rect, TextStyle, cargo_mask, draw_string_multi_line, engine_capabilities, get_string,
    get_union_of_articulated_refit_masks,
};
use openttd_kernels::strings_type::StringParameterData::{Empty, Integer};
use openttd_kernels::table::strings::{
    STR_JUST_CARGO_LIST, STR_PURCHASE_INFO_ALL_BUT, STR_PURCHASE_INFO_ALL_TYPES,
    STR_PURCHASE_INFO_REFITTABLE_TO,
};

/// `ShowRefitOptionsList`: display list of cargo types of the engine, for the purchase information
/// window. Returns the vertical position below it.
pub(crate) fn show_refit_options_list(left: i32, right: i32, y: i32, engine: EngineID) -> i32 {
    // List of cargo types of this engine
    let cmask = get_union_of_articulated_refit_masks(engine_capabilities(), engine, false).base();
    // List of cargo types available in this climate
    let lmask = cargo_mask().base();

    // Draw nothing if the engine is not refittable
    if has_at_most_one_bit(cmask) {
        return y;
    }

    let refittable_to = |what: openttd_kernels::strings_type::StringID, cargoes| {
        let what = Integer(u64::from(what.base()));
        get_string(STR_PURCHASE_INFO_REFITTABLE_TO, [what, cargoes])
    };
    let str = if cmask == lmask {
        // Engine can be refitted to all types in this climate
        refittable_to(STR_PURCHASE_INFO_ALL_TYPES, Empty)
    } else {
        // Check if we are able to refit to more cargo types and unable to. If
        // so, invert the cargo types to list those that we can't refit to.
        let others = cmask ^ lmask;
        if others.count_ones() < cmask.count_ones() && others.count_ones() <= 7 {
            refittable_to(STR_PURCHASE_INFO_ALL_BUT, Integer(others))
        } else {
            refittable_to(STR_JUST_CARGO_LIST, Integer(cmask))
        }
    };

    let r = Rect {
        left,
        top: y,
        right,
        bottom: i32::MAX,
    };
    draw_string_multi_line(r, &str, TextStyle::DEFAULT)
}
