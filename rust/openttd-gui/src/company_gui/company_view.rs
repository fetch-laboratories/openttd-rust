/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Company overview window (`company_gui.cpp`).

use super::buy_company::show_buy_company_dialog;
use super::infrastructure::show_company_infrastructure;
use super::{do_select_company_manager_face, show_company_livery_window};
use crate::misc_gui::show_query_string;
use crate::rail_gui::pip;
use crate::viewport_gui::show_extra_viewport_window;
use openttd_kernels::company_type::{
    CompanyID, MAX_LENGTH_COMPANY_NAME_CHARS, MAX_LENGTH_PRESIDENT_NAME_CHARS,
};
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::group_type::GroupID;
use openttd_kernels::gui_api::{
    CmdBuildObject, CmdGiveMoney, CmdRenameCompany, CmdRenamePresident, CommandCallback,
    CompanyRef, HighLightStyle, IntervalTimer, NWidContainerFlag, NWidContainerFlags, NWidgetPart,
    PAL_NONE, Point, PostedCommand, QueryStringFlag, QueryStringFlags, Rect, RustWindowDesc,
    SPR_CURSOR_HQ, SPR_GRADIENT, SPR_VEH_BUS_SW_VIEW, SZSP_NONE, TextStyle, VehicleType,
    WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags,
    WindowHandler, WindowPosition, WindowRef, allocate_window_desc_front, centre_bounds,
    ctrl_pressed, draw_company_manager_face, draw_sprite, draw_string, draw_string_multi_line,
    get_company_palette, get_currency, get_height, get_param_max_value, get_scaled_sprite_size,
    get_sprite_size, get_string, get_string_bounding_box, get_string_height,
    get_string_id_bounding_box, gui_zoom, local_company, mark_whole_screen_dirty, maxdim,
    network_can_join_company, network_client_request_move, network_server, network_server_do_move,
    networking, new_window, parse_u64_clamped, reset_object_to_place, scroll_main_window_to_tile,
    set_object_to_place_wnd, set_tile_select_size, settings_game, shift_pressed,
    using_wallclock_units,
};
use openttd_kernels::network_type::ClientID;
use openttd_kernels::object_type::ObjectType;
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_COMPANY_NAME, STR_COMPANY_VIEW_AIRCRAFT, STR_COMPANY_VIEW_BUILD_HQ_BUTTON,
    STR_COMPANY_VIEW_BUILD_HQ_TOOLTIP, STR_COMPANY_VIEW_CAPTION,
    STR_COMPANY_VIEW_COLOUR_SCHEME_BUTTON, STR_COMPANY_VIEW_COLOUR_SCHEME_TITLE,
    STR_COMPANY_VIEW_COLOUR_SCHEME_TOOLTIP, STR_COMPANY_VIEW_COMPANY_NAME_BUTTON,
    STR_COMPANY_VIEW_COMPANY_NAME_QUERY_CAPTION, STR_COMPANY_VIEW_COMPANY_NAME_TOOLTIP,
    STR_COMPANY_VIEW_COMPANY_VALUE, STR_COMPANY_VIEW_GIVE_MONEY_BUTTON,
    STR_COMPANY_VIEW_GIVE_MONEY_QUERY_CAPTION, STR_COMPANY_VIEW_GIVE_MONEY_TOOLTIP,
    STR_COMPANY_VIEW_HOSTILE_TAKEOVER_BUTTON, STR_COMPANY_VIEW_HOSTILE_TAKEOVER_TOOLTIP,
    STR_COMPANY_VIEW_INAUGURATED_TITLE, STR_COMPANY_VIEW_INAUGURATED_TITLE_WALLCLOCK,
    STR_COMPANY_VIEW_INFRASTRUCTURE, STR_COMPANY_VIEW_INFRASTRUCTURE_AIRPORT,
    STR_COMPANY_VIEW_INFRASTRUCTURE_BUTTON, STR_COMPANY_VIEW_INFRASTRUCTURE_NONE,
    STR_COMPANY_VIEW_INFRASTRUCTURE_RAIL, STR_COMPANY_VIEW_INFRASTRUCTURE_ROAD,
    STR_COMPANY_VIEW_INFRASTRUCTURE_STATION, STR_COMPANY_VIEW_INFRASTRUCTURE_TOOLTIP,
    STR_COMPANY_VIEW_INFRASTRUCTURE_WATER, STR_COMPANY_VIEW_JOIN, STR_COMPANY_VIEW_JOIN_TOOLTIP,
    STR_COMPANY_VIEW_NEW_FACE_BUTTON, STR_COMPANY_VIEW_NEW_FACE_TOOLTIP,
    STR_COMPANY_VIEW_PRESIDENT_MANAGER_TITLE, STR_COMPANY_VIEW_PRESIDENT_NAME_BUTTON,
    STR_COMPANY_VIEW_PRESIDENT_NAME_TOOLTIP, STR_COMPANY_VIEW_PRESIDENT_S_NAME_QUERY_CAPTION,
    STR_COMPANY_VIEW_RELOCATE_HQ, STR_COMPANY_VIEW_RELOCATE_HQ_TOOLTIP,
    STR_COMPANY_VIEW_ROAD_VEHICLES, STR_COMPANY_VIEW_SHIPS, STR_COMPANY_VIEW_TRAINS,
    STR_COMPANY_VIEW_VEHICLES_NONE, STR_COMPANY_VIEW_VEHICLES_TITLE,
    STR_COMPANY_VIEW_VIEW_HQ_BUTTON, STR_COMPANY_VIEW_VIEW_HQ_TOOLTIP,
    STR_ERROR_CAN_T_BUILD_COMPANY_HEADQUARTERS, STR_ERROR_CAN_T_CHANGE_COMPANY_NAME,
    STR_ERROR_CAN_T_CHANGE_PRESIDENT, STR_ERROR_CAN_T_GIVE_MONEY, STR_NULL, STR_PRESIDENT_NAME,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_alignment, set_fill,
    set_minimal_size, set_minimal_text_lines, set_padding_all, set_pip, set_pip_ratio,
    set_string_tip,
};
use openttd_kernels::widgets::{
    WID_C_BUILD_HQ, WID_C_CAPTION, WID_C_COLOUR_SCHEME, WID_C_COMPANY_JOIN, WID_C_COMPANY_NAME,
    WID_C_DESC_COLOUR_SCHEME, WID_C_DESC_COLOUR_SCHEME_EXAMPLE, WID_C_DESC_COMPANY_VALUE,
    WID_C_DESC_INAUGURATION, WID_C_DESC_INFRASTRUCTURE, WID_C_DESC_INFRASTRUCTURE_COUNTS,
    WID_C_DESC_VEHICLE, WID_C_DESC_VEHICLE_COUNTS, WID_C_FACE, WID_C_FACE_TITLE, WID_C_GIVE_MONEY,
    WID_C_HOSTILE_TAKEOVER, WID_C_NEW_FACE, WID_C_PRESIDENT_NAME, WID_C_RELOCATE_HQ,
    WID_C_SELECT_BUTTONS, WID_C_SELECT_GIVE_MONEY, WID_C_SELECT_HOSTILE_TAKEOVER,
    WID_C_SELECT_MULTIPLAYER, WID_C_SELECT_RELOCATE, WID_C_SELECT_VIEW_BUILD_HQ, WID_C_VIEW_HQ,
    WID_C_VIEW_INFRASTRUCTURE,
};
use std::cell::Cell;

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_COMPANY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_C_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0), set_padding_all(4),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_C_FACE), set_minimal_size(92, 119), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_C_FACE_TITLE), set_fill(1, 1), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
            end_container(),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_C_DESC_INAUGURATION), set_fill(1, 0),
                        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                            nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_C_DESC_COLOUR_SCHEME), set_string_tip(STR_COMPANY_VIEW_COLOUR_SCHEME_TITLE, STR_NULL),
                            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_C_DESC_COLOUR_SCHEME_EXAMPLE), set_minimal_size(30, 0), set_fill(1, 1),
                        end_container(),
                        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_C_DESC_VEHICLE), set_string_tip(STR_COMPANY_VIEW_VEHICLES_TITLE, STR_NULL), set_alignment(StringAlignment::SA_LEFT.with(StringAlignment::SA_TOP)),
                            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_C_DESC_VEHICLE_COUNTS), set_minimal_text_lines(4, 0, FontSize::FS_NORMAL), set_fill(1, 1),
                        end_container(),
                    end_container(),
                    ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_C_SELECT_VIEW_BUILD_HQ),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_C_VIEW_HQ), set_string_tip(STR_COMPANY_VIEW_VIEW_HQ_BUTTON, STR_COMPANY_VIEW_VIEW_HQ_TOOLTIP),
                            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_C_BUILD_HQ), set_string_tip(STR_COMPANY_VIEW_BUILD_HQ_BUTTON, STR_COMPANY_VIEW_BUILD_HQ_TOOLTIP),
                        end_container(),
                        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_C_SELECT_RELOCATE),
                            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_C_RELOCATE_HQ), set_string_tip(STR_COMPANY_VIEW_RELOCATE_HQ, STR_COMPANY_VIEW_RELOCATE_HQ_TOOLTIP),
                            ncontainer(WidgetType::NWID_SPACER),
                        end_container(),
                    end_container(),
                end_container(),

                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_C_DESC_COMPANY_VALUE), set_fill(1, 0),

                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_C_DESC_INFRASTRUCTURE), set_string_tip(STR_COMPANY_VIEW_INFRASTRUCTURE, STR_NULL), set_alignment(StringAlignment::SA_LEFT.with(StringAlignment::SA_TOP)),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_C_DESC_INFRASTRUCTURE_COUNTS), set_minimal_text_lines(5, 0, FontSize::FS_NORMAL), set_fill(1, 0),
                    ncontainer(WidgetType::NWID_VERTICAL), set_pip_ratio(0, 0, 1),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_C_VIEW_INFRASTRUCTURE), set_string_tip(STR_COMPANY_VIEW_INFRASTRUCTURE_BUTTON, STR_COMPANY_VIEW_INFRASTRUCTURE_TOOLTIP),
                    end_container(),
                end_container(),

                // Multi player buttons.
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0), set_pip_ratio(1, 0, 0),
                    ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_C_SELECT_HOSTILE_TAKEOVER),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_C_HOSTILE_TAKEOVER), set_string_tip(STR_COMPANY_VIEW_HOSTILE_TAKEOVER_BUTTON, STR_COMPANY_VIEW_HOSTILE_TAKEOVER_TOOLTIP),
                        end_container(),
                        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_C_SELECT_GIVE_MONEY),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_C_GIVE_MONEY), set_string_tip(STR_COMPANY_VIEW_GIVE_MONEY_BUTTON, STR_COMPANY_VIEW_GIVE_MONEY_TOOLTIP),
                        end_container(),
                        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_C_SELECT_MULTIPLAYER),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_C_COMPANY_JOIN), set_string_tip(STR_COMPANY_VIEW_JOIN, STR_COMPANY_VIEW_JOIN_TOOLTIP),
                        end_container(),
                    end_container(),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
    // Button bars at the bottom.
    nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_C_SELECT_BUTTONS),
        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_C_NEW_FACE), set_fill(1, 0), set_string_tip(STR_COMPANY_VIEW_NEW_FACE_BUTTON, STR_COMPANY_VIEW_NEW_FACE_TOOLTIP),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_C_COLOUR_SCHEME), set_fill(1, 0), set_string_tip(STR_COMPANY_VIEW_COLOUR_SCHEME_BUTTON, STR_COMPANY_VIEW_COLOUR_SCHEME_TOOLTIP),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_C_PRESIDENT_NAME), set_fill(1, 0), set_string_tip(STR_COMPANY_VIEW_PRESIDENT_NAME_BUTTON, STR_COMPANY_VIEW_PRESIDENT_NAME_TOOLTIP),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_C_COMPANY_NAME), set_fill(1, 0), set_string_tip(STR_COMPANY_VIEW_COMPANY_NAME_BUTTON, STR_COMPANY_VIEW_COMPANY_NAME_TOOLTIP),
        end_container(),
    end_container(),
];

/// `_company_desc`: description of [`CompanyWindow`].
pub(crate) static COMPANY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "company",
    (0, 0),
    WindowClass::WC_COMPANY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_COMPANY_WIDGETS,
);

/// Strings for the company vehicle counts (`_company_view_vehicle_count_strings`).
const COMPANY_VIEW_VEHICLE_COUNT_STRINGS: [StringID;
    VehicleType::VEH_COMPANY_END.to_underlying() as usize] = [
    STR_COMPANY_VIEW_TRAINS,
    STR_COMPANY_VIEW_ROAD_VEHICLES,
    STR_COMPANY_VIEW_SHIPS,
    STR_COMPANY_VIEW_AIRCRAFT,
];

/// Display planes in the company window (`CompanyWindow::CompanyWindowPlanes`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CompanyWindowPlanes(u8);

impl CompanyWindowPlanes {
    // Display planes of the `WID_C_SELECT_VIEW_BUILD_HQ` selection widget.
    /// Display the view button.
    const CWP_VB_VIEW: Self = Self(0);
    /// Display the build button.
    const CWP_VB_BUILD: Self = Self(1);

    // Display planes of the `WID_C_SELECT_RELOCATE` selection widget.
    /// Show the relocate HQ button.
    const CWP_RELOCATE_SHOW: Self = Self(0);
    /// Hide the relocate HQ button.
    const CWP_RELOCATE_HIDE: Self = Self(1);
}

/// Window with general information about a company (`CompanyWindow`).
struct CompanyWindow {
    query_widget: Cell<WidgetID>,
    /// Redraw the window on a regular interval.
    _redraw_interval: IntervalTimer<Self>,
}

impl CompanyWindow {
    fn draw_vehicle_counts_widget(r: Rect, c: CompanyRef) {
        let line_height = get_height(FontSize::FS_NORMAL);
        let mut y = r.top;
        for (r#type, &count_str) in
            VehicleType::range(VehicleType::VEH_BEGIN, VehicleType::VEH_COMPANY_END)
                .zip(&COMPANY_VIEW_VEHICLE_COUNT_STRINGS)
        {
            let amount = c.group_all(r#type).num_vehicle();
            if amount != 0 {
                draw_string(
                    r.left,
                    r.right,
                    y,
                    &get_string(count_str, [Integer(u64::from(amount))]),
                    TextStyle::DEFAULT,
                );
                y += line_height;
            }
        }

        if y == r.top {
            // No String was emitted before, so there must be no vehicles at all.
            draw_string(
                r.left,
                r.right,
                y,
                &get_string(STR_COMPANY_VIEW_VEHICLES_NONE, []),
                TextStyle::DEFAULT,
            );
        }
    }

    fn draw_infrastructure_counts_widget(r: Rect, c: CompanyRef) {
        let line_height = get_height(FontSize::FS_NORMAL);
        let mut y = r.top;

        let rail_pieces = c
            .infrastructure_signal()
            .wrapping_add(c.infrastructure_rail_total());
        if rail_pieces != 0 {
            draw_string(
                r.left,
                r.right,
                y,
                &get_string(
                    STR_COMPANY_VIEW_INFRASTRUCTURE_RAIL,
                    [Integer(u64::from(rail_pieces))],
                ),
                TextStyle::DEFAULT,
            );
            y += line_height;
        }

        // GetRoadTotal() skips tram pieces, but we actually want road and tram here.
        let road_pieces = c.infrastructure_all_road_total();
        if road_pieces != 0 {
            draw_string(
                r.left,
                r.right,
                y,
                &get_string(
                    STR_COMPANY_VIEW_INFRASTRUCTURE_ROAD,
                    [Integer(u64::from(road_pieces))],
                ),
                TextStyle::DEFAULT,
            );
            y += line_height;
        }

        let water = c.infrastructure_water();
        if water != 0 {
            draw_string(
                r.left,
                r.right,
                y,
                &get_string(
                    STR_COMPANY_VIEW_INFRASTRUCTURE_WATER,
                    [Integer(u64::from(water))],
                ),
                TextStyle::DEFAULT,
            );
            y += line_height;
        }

        let station = c.infrastructure_station();
        if station != 0 {
            draw_string(
                r.left,
                r.right,
                y,
                &get_string(
                    STR_COMPANY_VIEW_INFRASTRUCTURE_STATION,
                    [Integer(u64::from(station))],
                ),
                TextStyle::DEFAULT,
            );
            y += line_height;
        }

        let airport = c.infrastructure_airport();
        if airport != 0 {
            draw_string(
                r.left,
                r.right,
                y,
                &get_string(
                    STR_COMPANY_VIEW_INFRASTRUCTURE_AIRPORT,
                    [Integer(u64::from(airport))],
                ),
                TextStyle::DEFAULT,
            );
            y += line_height;
        }

        if y == r.top {
            // No String was emitted before, so there must be no infrastructure at all.
            draw_string(
                r.left,
                r.right,
                y,
                &get_string(STR_COMPANY_VIEW_INFRASTRUCTURE_NONE, []),
                TextStyle::DEFAULT,
            );
        }
    }
}

impl WindowHandler for CompanyWindow {
    fn on_paint(&self, w: WindowRef) {
        let company = w.company_number();
        let c = CompanyRef::from_id(company);
        let local_co = local_company(shared());
        let local = company == local_co;

        if !w.is_shaded() {
            let mut reinit = false;
            let no_hq = c.location_of_hq() == TileIndex::INVALID_TILE;
            let is_ai = c.is_ai();
            let net = networking();

            // Button bar selection.
            reinit |=
                w.set_displayed_plane(WID_C_SELECT_BUTTONS, if local { 0 } else { SZSP_NONE });

            // Build HQ button handling.
            reinit |= w.set_displayed_plane(
                WID_C_SELECT_VIEW_BUILD_HQ,
                i32::from(
                    if local && no_hq {
                        CompanyWindowPlanes::CWP_VB_BUILD
                    } else {
                        CompanyWindowPlanes::CWP_VB_VIEW
                    }
                    .0,
                ),
            );

            w.set_widget_disabled_state(WID_C_VIEW_HQ, no_hq);

            // Enable/disable 'Relocate HQ' button.
            reinit |= w.set_displayed_plane(
                WID_C_SELECT_RELOCATE,
                i32::from(
                    if !local || no_hq {
                        CompanyWindowPlanes::CWP_RELOCATE_HIDE
                    } else {
                        CompanyWindowPlanes::CWP_RELOCATE_SHOW
                    }
                    .0,
                ),
            );
            // Enable/disable 'Give money' button.
            reinit |= w.set_displayed_plane(
                WID_C_SELECT_GIVE_MONEY,
                if local
                    || local_co == CompanyID::COMPANY_SPECTATOR
                    || !settings_game().economy.give_money.get()
                {
                    SZSP_NONE
                } else {
                    0
                },
            );
            // Enable/disable 'Hostile Takeover' button.
            reinit |= w.set_displayed_plane(
                WID_C_SELECT_HOSTILE_TAKEOVER,
                if local || local_co == CompanyID::COMPANY_SPECTATOR || !is_ai || net {
                    SZSP_NONE
                } else {
                    0
                },
            );

            // Multiplayer buttons.
            reinit |= w.set_displayed_plane(
                WID_C_SELECT_MULTIPLAYER,
                if !net || !network_can_join_company(c.index()) || local_co == c.index() {
                    SZSP_NONE
                } else {
                    0
                },
            );

            w.set_widget_disabled_state(WID_C_COMPANY_JOIN, is_ai);

            if reinit {
                w.re_init(0, 0, false);
                return;
            }
        }

        w.draw_widgets();
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_C_FACE => {
                size.size = maxdim(size.size, get_scaled_sprite_size(SPR_GRADIENT));
            }
            WID_C_DESC_COLOUR_SCHEME_EXAMPLE => {
                let (mut d, offset) = get_sprite_size(SPR_VEH_BUS_SW_VIEW, gui_zoom());
                d.width = d.width.wrapping_sub_signed(offset.x);
                d.height = d.height.wrapping_sub_signed(offset.y);
                size.size = maxdim(size.size, d);
            }
            WID_C_DESC_COMPANY_VALUE => {
                // INT64_MAX is arguably the maximum company value
                size.size.width = get_string_bounding_box(
                    &get_string(
                        STR_COMPANY_VIEW_COMPANY_VALUE,
                        [Integer(i64::MAX.cast_unsigned())],
                    ),
                    FontSize::FS_NORMAL,
                )
                .width;
            }
            WID_C_DESC_VEHICLE_COUNTS => {
                let max_value = get_param_max_value(5000, 0, FontSize::FS_NORMAL); // Maximum number of vehicles
                for &count_string in &COMPANY_VIEW_VEHICLE_COUNT_STRINGS {
                    size.size.width = size.size.width.max(
                        get_string_bounding_box(
                            &get_string(count_string, [Integer(max_value)]),
                            FontSize::FS_NORMAL,
                        )
                        .width
                            + size.padding.width,
                    );
                }
            }
            WID_C_DESC_INFRASTRUCTURE_COUNTS => {
                let max_value = get_param_max_value(u64::from(u32::MAX), 0, FontSize::FS_NORMAL);
                size.size.width = get_string_bounding_box(
                    &get_string(STR_COMPANY_VIEW_INFRASTRUCTURE_RAIL, [Integer(max_value)]),
                    FontSize::FS_NORMAL,
                )
                .width;
                for str in [
                    STR_COMPANY_VIEW_INFRASTRUCTURE_ROAD,
                    STR_COMPANY_VIEW_INFRASTRUCTURE_WATER,
                    STR_COMPANY_VIEW_INFRASTRUCTURE_STATION,
                    STR_COMPANY_VIEW_INFRASTRUCTURE_AIRPORT,
                    STR_COMPANY_VIEW_INFRASTRUCTURE_NONE,
                ] {
                    size.size.width = size.size.width.max(
                        get_string_bounding_box(
                            &get_string(str, [Integer(max_value)]),
                            FontSize::FS_NORMAL,
                        )
                        .width,
                    );
                }
                size.size.width += size.padding.width;
            }
            WID_C_VIEW_HQ
            | WID_C_BUILD_HQ
            | WID_C_RELOCATE_HQ
            | WID_C_VIEW_INFRASTRUCTURE
            | WID_C_GIVE_MONEY
            | WID_C_HOSTILE_TAKEOVER
            | WID_C_COMPANY_JOIN => {
                size.size.width = get_string_id_bounding_box(
                    STR_COMPANY_VIEW_VIEW_HQ_BUTTON,
                    FontSize::FS_NORMAL,
                )
                .width;
                for str in [
                    STR_COMPANY_VIEW_BUILD_HQ_BUTTON,
                    STR_COMPANY_VIEW_RELOCATE_HQ,
                    STR_COMPANY_VIEW_INFRASTRUCTURE_BUTTON,
                    STR_COMPANY_VIEW_GIVE_MONEY_BUTTON,
                    STR_COMPANY_VIEW_HOSTILE_TAKEOVER_BUTTON,
                    STR_COMPANY_VIEW_JOIN,
                ] {
                    size.size.width = size
                        .size
                        .width
                        .max(get_string_id_bounding_box(str, FontSize::FS_NORMAL).width);
                }
                size.size.width += size.padding.width;
            }
            _ => {}
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        let c = CompanyRef::from_id(w.company_number());
        match widget {
            WID_C_FACE => draw_company_manager_face(&c.face(), c.colour(), r),
            WID_C_FACE_TITLE => {
                let text = get_string(
                    STR_COMPANY_VIEW_PRESIDENT_MANAGER_TITLE,
                    [Integer(u64::from(c.index().base()))],
                );
                draw_string_multi_line(
                    r,
                    &text,
                    TextStyle {
                        colour: TextColour::TC_FROMSTRING,
                        align: StringAlignment::SA_HOR_CENTER,
                        ..TextStyle::DEFAULT
                    },
                );
            }
            WID_C_DESC_COLOUR_SCHEME_EXAMPLE => {
                let zoom = gui_zoom();
                let (mut d, offset) = get_sprite_size(SPR_VEH_BUS_SW_VIEW, zoom);
                d.height = d.height.wrapping_sub_signed(offset.y);
                draw_sprite(
                    SPR_VEH_BUS_SW_VIEW,
                    get_company_palette(c.index()),
                    r.left - offset.x,
                    centre_bounds(r.top, r.bottom, d.height.cast_signed()) - offset.y,
                    None,
                    zoom,
                );
            }
            WID_C_DESC_VEHICLE_COUNTS => Self::draw_vehicle_counts_widget(r, c),
            WID_C_DESC_INFRASTRUCTURE_COUNTS => Self::draw_infrastructure_counts_widget(r, c),
            _ => {}
        }
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let company = w.company_number();
        match widget {
            WID_C_CAPTION => get_string(
                STR_COMPANY_VIEW_CAPTION,
                [
                    Integer(u64::from(company.base())),
                    Integer(u64::from(company.base())),
                ],
            ),
            WID_C_DESC_INAUGURATION => {
                let c = CompanyRef::from_id(company);
                if using_wallclock_units(false) {
                    get_string(
                        STR_COMPANY_VIEW_INAUGURATED_TITLE_WALLCLOCK,
                        [
                            Integer(
                                i64::from(c.inaugurated_year_calendar().base()).cast_unsigned(),
                            ),
                            Integer(i64::from(c.inaugurated_year().base()).cast_unsigned()),
                        ],
                    )
                } else {
                    get_string(
                        STR_COMPANY_VIEW_INAUGURATED_TITLE,
                        [Integer(
                            i64::from(c.inaugurated_year().base()).cast_unsigned(),
                        )],
                    )
                }
            }
            WID_C_DESC_COMPANY_VALUE => get_string(
                STR_COMPANY_VIEW_COMPANY_VALUE,
                [Integer(
                    CompanyRef::from_id(company).company_value().cast_unsigned(),
                )],
            ),
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn on_resize(&self, w: WindowRef) {
        let wid = w.core_widget(WID_C_FACE_TITLE);
        let text = get_string(
            STR_COMPANY_VIEW_PRESIDENT_MANAGER_TITLE,
            [Integer(u64::from(w.owner().base()))],
        );
        let y = get_string_height(&text, wid.current_x().cast_signed(), FontSize::FS_NORMAL);
        if wid.update_vertical_size(y.cast_unsigned()) {
            w.re_init(0, 0, false);
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        let company = w.company_number();
        match widget {
            WID_C_NEW_FACE => do_select_company_manager_face(w),
            WID_C_COLOUR_SCHEME => show_company_livery_window(company, GroupID::Invalid),
            WID_C_PRESIDENT_NAME => {
                self.query_widget.set(WID_C_PRESIDENT_NAME);
                let name = get_string(STR_PRESIDENT_NAME, [Integer(u64::from(company.base()))]);
                show_query_string(
                    &name,
                    STR_COMPANY_VIEW_PRESIDENT_S_NAME_QUERY_CAPTION,
                    u32::try_from(MAX_LENGTH_PRESIDENT_NAME_CHARS)
                        .expect("president name limit fits in u32"),
                    w,
                    CharSetFilter::CS_ALPHANUMERAL,
                    QueryStringFlags::EMPTY
                        .set(QueryStringFlag::EnableDefault)
                        .set(QueryStringFlag::LengthIsInChars),
                );
            }
            WID_C_COMPANY_NAME => {
                self.query_widget.set(WID_C_COMPANY_NAME);
                let name = get_string(STR_COMPANY_NAME, [Integer(u64::from(company.base()))]);
                show_query_string(
                    &name,
                    STR_COMPANY_VIEW_COMPANY_NAME_QUERY_CAPTION,
                    u32::try_from(MAX_LENGTH_COMPANY_NAME_CHARS)
                        .expect("company name limit fits in u32"),
                    w,
                    CharSetFilter::CS_ALPHANUMERAL,
                    QueryStringFlags::EMPTY
                        .set(QueryStringFlag::EnableDefault)
                        .set(QueryStringFlag::LengthIsInChars),
                );
            }
            WID_C_VIEW_HQ => {
                let tile = CompanyRef::from_id(company).location_of_hq();
                if ctrl_pressed() {
                    show_extra_viewport_window(tile);
                } else {
                    let _ = scroll_main_window_to_tile(tile, false);
                }
            }
            WID_C_BUILD_HQ => {
                if company != local_company(shared()) {
                    return;
                }
                if w.is_widget_lowered(WID_C_BUILD_HQ) {
                    reset_object_to_place();
                    w.raise_buttons(false);
                    return;
                }
                set_object_to_place_wnd(SPR_CURSOR_HQ, PAL_NONE, HighLightStyle::HT_RECT, w);
                set_tile_select_size(2, 2);
                w.lower_widget(WID_C_BUILD_HQ);
                w.set_widget_dirty(WID_C_BUILD_HQ);
            }
            WID_C_RELOCATE_HQ => {
                if w.is_widget_lowered(WID_C_RELOCATE_HQ) {
                    reset_object_to_place();
                    w.raise_buttons(false);
                    return;
                }
                set_object_to_place_wnd(SPR_CURSOR_HQ, PAL_NONE, HighLightStyle::HT_RECT, w);
                set_tile_select_size(2, 2);
                w.lower_widget(WID_C_RELOCATE_HQ);
                w.set_widget_dirty(WID_C_RELOCATE_HQ);
            }
            WID_C_VIEW_INFRASTRUCTURE => show_company_infrastructure(company),
            WID_C_GIVE_MONEY => {
                self.query_widget.set(WID_C_GIVE_MONEY);
                show_query_string(
                    &[],
                    STR_COMPANY_VIEW_GIVE_MONEY_QUERY_CAPTION,
                    30,
                    w,
                    CharSetFilter::CS_NUMERAL,
                    QueryStringFlags::EMPTY,
                );
            }
            WID_C_HOSTILE_TAKEOVER => show_buy_company_dialog(company, true),
            WID_C_COMPANY_JOIN => {
                self.query_widget.set(WID_C_COMPANY_JOIN);
                if network_server() {
                    network_server_do_move(ClientID::CLIENT_ID_SERVER, company);
                    mark_whole_screen_dirty();
                } else {
                    // just send the join command
                    network_client_request_move(company);
                }
            }
            _ => {}
        }
    }

    fn on_place_object(&self, w: WindowRef, _pt: Point, tile: TileIndex) {
        if (CmdBuildObject {
            tile,
            r#type: ObjectType::OBJECT_HQ,
            view: 0,
        })
        .post(
            STR_ERROR_CAN_T_BUILD_COMPANY_HEADQUARTERS,
            CommandCallback::NONE,
        ) && !shift_pressed()
        {
            reset_object_to_place();
            w.raise_buttons(false);
        }
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        w.raise_buttons(false);
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else { return };

        match self.query_widget.get() {
            WID_C_GIVE_MONEY => {
                let Some(value) = parse_u64_clamped(str, 10) else {
                    return;
                };
                let money = (value / u64::from(get_currency().rate())).cast_signed();
                let _ = CmdGiveMoney {
                    money,
                    dest_company: w.company_number(),
                }
                .post(STR_ERROR_CAN_T_GIVE_MONEY, CommandCallback::NONE);
            }
            WID_C_PRESIDENT_NAME => {
                let _ = CmdRenamePresident { text: str }
                    .post(STR_ERROR_CAN_T_CHANGE_PRESIDENT, CommandCallback::NONE);
            }
            WID_C_COMPANY_NAME => {
                let _ = CmdRenameCompany { text: str }
                    .post(STR_ERROR_CAN_T_CHANGE_COMPANY_NAME, CommandCallback::NONE);
            }
            _ => not_reached(),
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if gui_scope && data == 1 {
            // Manually call OnResize to adjust minimum height of president name widget.
            self.on_resize(w);
        }
    }
}

/// `ShowCompany`: show the window with the overview of the company.
pub(crate) fn show_company(company: CompanyID) {
    if !CompanyRef::is_valid_id(company) {
        return;
    }

    allocate_window_desc_front(&COMPANY_DESC, company.into(), |wno| {
        new_window(
            &COMPANY_DESC,
            |w| CompanyWindow {
                query_widget: Cell::new(0),
                _redraw_interval: IntervalTimer::new(w, 3000, |_this: &CompanyWindow, w, _| {
                    w.set_dirty();
                }),
            },
            |this, w| {
                w.init_nested(wno);
                w.set_owner(w.company_number());
                this.on_invalidate_data(w, 0, true);
            },
        )
    });
}
