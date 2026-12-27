/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for building roads (`road_gui.cpp`): the lists of road and tram types. The rest is still
//! C++.

use crate::dropdown::show_drop_down_list;
use crate::newgrf_badge_gui::{
    BadgedType, make_drop_down_list_badge_icon_item, make_drop_down_list_badge_item,
};
use openttd_kernels::gui_api::{
    CompanyRef, Dimension, DropDownList, DropDownListItem, DropDownOptions, GUIBadgeClasses,
    WidgetID, WindowRecord, WindowRef, add_date_introduced_road_types, calendar_date,
    get_company_road_types, get_mask_for_road_tram_type, get_road_type_info, get_road_types,
    get_sprite_size, get_string, gui_zoom, local_company, make_drop_down_list_string_item, maxdim,
    road_build_cost, type_availability,
};
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::road_type::{RoadTramType, RoadTramTypes, RoadType, RoadTypes};
use openttd_kernels::services_assert::shared;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_NONE, STR_REPLACE_ALL_ROADTYPE, STR_TOOLBAR_RAILTYPE_VELOCITY,
};
use openttd_kernels::type_registry::{iterate_sorted_roadtypes, roadtypes_hidden_mask};
use std::rc::Rc;

/// Filter listed road types: those of the asked kinds.
fn filter_road_tram_types(used_roadtypes: RoadTypes, rtts: RoadTramTypes) -> RoadTypes {
    let kinds = [
        (RoadTramTypes::RTTB_ROAD, RoadTramType::RTT_ROAD),
        (RoadTramTypes::RTTB_TRAM, RoadTramType::RTT_TRAM),
    ];
    kinds
        .into_iter()
        .filter(|&(bit, _)| rtts & bit != bit)
        .fold(used_roadtypes, |used, (_, rtt)| {
            used.reset(get_mask_for_road_tram_type(rtt))
        })
}

/// Get largest icon size, to ensure text is aligned on each menu item.
fn largest_icon(used_roadtypes: RoadTypes) -> Dimension {
    let mut d = Dimension::default();
    for rt in iterate_sorted_roadtypes().filter(|&rt| used_roadtypes.test(rt)) {
        let icon = get_road_type_info(rt).build_x_road();
        d = maxdim(d, get_sprite_size(icon, gui_zoom()).0);
    }
    d
}

/// The item of a type in the lists of the toolbars.
fn make_construction_item(
    badge_class_list: &Rc<GUIBadgeClasses>,
    rt: RoadType,
    d: Dimension,
    avail_roadtypes: RoadTypes,
) -> impl DropDownListItem + 'static {
    let rti = get_road_type_info(rt);
    let str = if rti.max_speed() > 0 {
        let name = Integer(rti.menu_text().base().into());
        let speed = Integer((rti.max_speed() / 2).into());
        get_string(STR_TOOLBAR_RAILTYPE_VELOCITY, [name, speed])
    } else {
        get_string(rti.menu_text(), [])
    };
    make_drop_down_list_badge_icon_item(
        badge_class_list,
        BadgedType::Road(rt),
        road_build_cost(rt),
        (d, rti.build_x_road()),
        str,
        !avail_roadtypes.test(rt),
    )
}

/// `GetRoadTypeDropDownList`: create a drop down list for the road types of the kinds `rtts`, of
/// the local company.
///
/// `for_replacement` is whether this list is for the replacement window, and `all_option` whether to
/// add an 'all types' item; both are off by default in the original.
#[must_use]
pub(crate) fn get_road_type_drop_down_list(
    rtts: RoadTramTypes,
    for_replacement: bool,
    all_option: bool,
) -> DropDownList {
    let services = type_availability(shared());
    let c = CompanyRef::from_id(local_company(shared()));

    /* Find the used roadtypes. */
    let (avail_roadtypes, used_roadtypes) = if for_replacement {
        (
            get_company_road_types(services, c.index(), false),
            get_road_types(services, false),
        )
    } else {
        (c.avail_roadtypes(), get_road_types(services, true))
    };

    let mut used_roadtypes = filter_road_tram_types(used_roadtypes, rtts);

    let mut list = DropDownList::new();
    let no_type = i32::from(RoadType::INVALID_ROADTYPE.to_underlying());

    if all_option {
        let all = get_string(STR_REPLACE_ALL_ROADTYPE, []);
        list.push(make_drop_down_list_string_item(all, no_type, false, false));
    }

    let mut d = Dimension::default();
    if !for_replacement {
        used_roadtypes = used_roadtypes.reset(roadtypes_hidden_mask());
        d = largest_icon(used_roadtypes);
    }

    /* Shared list so that each item can take ownership. */
    let badge_class_list = Rc::new(GUIBadgeClasses::new(GrfSpecFeature::GSF_ROADTYPES));

    /* If it's not used ever, don't show it to the user. */
    for rt in iterate_sorted_roadtypes().filter(|&rt| used_roadtypes.test(rt)) {
        if for_replacement {
            let str = get_string(get_road_type_info(rt).replace_text(), []);
            let wearer = BadgedType::Road(rt);
            let masked = !avail_roadtypes.test(rt);
            let item = make_drop_down_list_badge_item(&badge_class_list, wearer, str, masked);
            list.push(item);
        } else {
            let item = make_construction_item(&badge_class_list, rt, d, avail_roadtypes);
            list.push(item);
        }
    }

    if list.is_empty() {
        /* Empty dropdowns are not allowed */
        let none = get_string(STR_NONE, []);
        list.push(make_drop_down_list_string_item(none, no_type, true, false));
    }

    list
}

/// `GetScenRoadTypeDropDownList`: create a drop down list for the road types of the kinds `rtts`,
/// for the scenario editor.
#[must_use]
pub(crate) fn get_scen_road_type_drop_down_list(rtts: RoadTramTypes) -> DropDownList {
    let services = type_availability(shared());
    let avail_roadtypes = get_road_types(services, false);
    let avail_roadtypes = add_date_introduced_road_types(avail_roadtypes, calendar_date());
    let used_roadtypes = get_road_types(services, true);

    /* Filter listed road types */
    let used_roadtypes = used_roadtypes.reset(roadtypes_hidden_mask());
    let used_roadtypes = filter_road_tram_types(used_roadtypes, rtts);

    let mut list = DropDownList::new();

    /* If it's not used ever, don't show it to the user. */
    let d = largest_icon(used_roadtypes);

    /* Shared list so that each item can take ownership. */
    let badge_class_list = Rc::new(GUIBadgeClasses::new(GrfSpecFeature::GSF_ROADTYPES));

    for rt in iterate_sorted_roadtypes().filter(|&rt| used_roadtypes.test(rt)) {
        let item = make_construction_item(&badge_class_list, rt, d, avail_roadtypes);
        list.push(item);
    }

    if list.is_empty() {
        /* Empty dropdowns are not allowed */
        let none = get_string(STR_NONE, []);
        list.push(make_drop_down_list_string_item(none, -1, true, false));
    }

    list
}

/// `ShowDropDownList(w, GetRoadTypeDropDownList(rtts, for_replacement, for_replacement), ...)`, for
/// the C++ windows: the replacement window alone offers all types.
///
/// # Safety
/// `w` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_road_type_drop_down_list(
    w: *mut WindowRecord,
    rtts: RoadTramTypes,
    for_replacement: bool,
    selected: i32,
    button: WidgetID,
    width: u32,
    options: DropDownOptions,
) {
    let list = get_road_type_drop_down_list(rtts, for_replacement, for_replacement);
    show_drop_down_list(WindowRef::new(w), list, selected, button, width, options);
}

/// `ShowDropDownList(w, GetScenRoadTypeDropDownList(rtts), ...)`, for the C++ toolbar.
///
/// # Safety
/// `w` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_scen_road_type_drop_down_list(
    w: *mut WindowRecord,
    rtts: RoadTramTypes,
    selected: i32,
    button: WidgetID,
    width: u32,
    options: DropDownOptions,
) {
    let list = get_scen_road_type_drop_down_list(rtts);
    show_drop_down_list(WindowRef::new(w), list, selected, button, width, options);
}
