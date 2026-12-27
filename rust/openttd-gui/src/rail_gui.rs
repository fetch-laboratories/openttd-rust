/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for railroads (`rail_gui.cpp`): the list of rail types. The rest is still C++.

use crate::dropdown::show_drop_down_list;
use crate::newgrf_badge_gui::{
    BadgedType, make_drop_down_list_badge_icon_item, make_drop_down_list_badge_item,
};
use openttd_kernels::gui_api::{
    CompanyRef, Dimension, DropDownList, DropDownOptions, GUIBadgeClasses, WidgetID, WindowRecord,
    WindowRef, get_company_rail_types, get_rail_type_info, get_rail_types, get_sprite_size,
    get_string, gui_zoom, local_company, make_drop_down_list_string_item, maxdim, rail_build_cost,
    type_availability,
};
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::rail_type::RailType;
use openttd_kernels::services_assert::shared;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_NONE, STR_REPLACE_ALL_RAILTYPE, STR_TOOLBAR_RAILTYPE_VELOCITY,
};
use openttd_kernels::type_registry::{iterate_sorted_railtypes, railtypes_hidden_mask};
use std::rc::Rc;

/// `GetRailTypeDropDownList`: create a drop down list for all the rail types of the local company.
///
/// `for_replacement` is whether this list is for the replacement window, and `all_option` whether to
/// add an 'all types' item; both are off by default in the original.
#[must_use]
pub(crate) fn get_rail_type_drop_down_list(
    for_replacement: bool,
    all_option: bool,
) -> DropDownList {
    let services = type_availability(shared());
    let c = CompanyRef::from_id(local_company(shared()));

    /* Find the used railtypes. */
    let (avail_railtypes, mut used_railtypes) = if for_replacement {
        (
            get_company_rail_types(services, c.index(), false),
            get_rail_types(services, false),
        )
    } else {
        (c.avail_railtypes(), get_rail_types(services, true))
    };

    let mut list = DropDownList::new();
    let no_type = i32::from(RailType::INVALID_RAILTYPE.to_underlying());

    if all_option {
        let all = get_string(STR_REPLACE_ALL_RAILTYPE, []);
        list.push(make_drop_down_list_string_item(all, no_type, false, false));
    }

    let mut d = Dimension::default();
    /* Get largest icon size, to ensure text is aligned on each menu item. */
    if !for_replacement {
        used_railtypes = used_railtypes.reset(railtypes_hidden_mask());
        for rt in iterate_sorted_railtypes().filter(|&rt| used_railtypes.test(rt)) {
            let icon = get_rail_type_info(rt).build_x_rail();
            d = maxdim(d, get_sprite_size(icon, gui_zoom()).0);
        }
    }

    /* Shared list so that each item can take ownership. */
    let badge_class_list = Rc::new(GUIBadgeClasses::new(GrfSpecFeature::GSF_RAILTYPES));

    /* If it's not used ever, don't show it to the user. */
    for rt in iterate_sorted_railtypes().filter(|&rt| used_railtypes.test(rt)) {
        let rti = get_rail_type_info(rt);
        let wearer = BadgedType::Rail(rt);
        let masked = !avail_railtypes.test(rt);

        if for_replacement {
            let str = get_string(rti.replace_text(), []);
            let item = make_drop_down_list_badge_item(&badge_class_list, wearer, str, masked);
            list.push(item);
        } else {
            let str = if rti.max_speed() > 0 {
                let name = Integer(rti.menu_text().base().into());
                let speed = Integer(rti.max_speed().into());
                get_string(STR_TOOLBAR_RAILTYPE_VELOCITY, [name, speed])
            } else {
                get_string(rti.menu_text(), [])
            };
            list.push(make_drop_down_list_badge_icon_item(
                &badge_class_list,
                wearer,
                rail_build_cost(rt),
                (d, rti.build_x_rail()),
                str,
                masked,
            ));
        }
    }

    if list.is_empty() {
        /* Empty dropdowns are not allowed */
        let none = get_string(STR_NONE, []);
        list.push(make_drop_down_list_string_item(none, no_type, true, false));
    }

    list
}

/// `ShowDropDownList(w, GetRailTypeDropDownList(for_replacement, for_replacement), ...)`, for the
/// C++ windows: the replacement window alone offers all types.
///
/// # Safety
/// `w` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_rail_type_drop_down_list(
    w: *mut WindowRecord,
    for_replacement: bool,
    selected: i32,
    button: WidgetID,
    width: u32,
    options: DropDownOptions,
) {
    let list = get_rail_type_drop_down_list(for_replacement, for_replacement);
    show_drop_down_list(WindowRef::new(w), list, selected, button, width, options);
}
