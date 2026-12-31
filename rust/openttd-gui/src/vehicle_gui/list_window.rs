/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The window with a plain list of vehicles (`VehicleListWindow` of `vehicle_gui.cpp`): those of a
//! company, of a station, a waypoint or a depot, or those that share orders. The list itself is in
//! `vehicle_gui_base.rs`.

use crate::autoreplace_gui::show_replace_group_vehicle_window;
use crate::dropdown::{show_drop_down_list, show_drop_down_menu};
use crate::vehicle_gui::{integer, show_cargo_icon_overlay};
use crate::vehicle_gui_base::{
    ActionDropdownItem, BaseVehicleListWindow, GroupBy, ShownActions, VEHICLE_GROUP_BY_NAMES,
    VEHICLE_GROUP_NONE_SORTER_NAMES_CALENDAR, VEHICLE_GROUP_NONE_SORTER_NAMES_WALLCLOCK,
    VEHICLE_GROUP_SHARED_ORDERS_SORTER_NAMES_CALENDAR,
    VEHICLE_GROUP_SHARED_ORDERS_SORTER_NAMES_WALLCLOCK, get_cargo_filter_label,
    get_vehicle_list_height,
};
use openttd_core::bitmath_func::{gb, has_bit};
use openttd_kernels::cargo_type::CargoType;
use openttd_kernels::company_type::{CompanyID, Owner};
use openttd_kernels::gfx_type::{Colours, FontSize};
use openttd_kernels::group_type::GroupID;
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, CmdAddVehicleGroup, CmdMassStartStopVehicle, CmdSendVehicleToDepot,
    CommandCallback, DepotCommandFlag, DepotCommandFlags, DropDownOptions, GUIList,
    NWidContainerFlag, NWidContainerFlags, NWidgetPart, Point, PostedCommand, Rect, RustWindowDesc,
    SPR_FLAG_VEH_RUNNING, SPR_FLAG_VEH_STOPPED, SZSP_NONE, SortButtonState, VehicleID, VehicleRef,
    VehicleType, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowClass,
    WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef, World,
    allocate_window_desc_front, ctrl_pressed, debug, first_shared, get_string,
    get_string_bounding_box, get_string_list_width, is_station, is_valid_company, local_company,
    maxdim, new_window, settings_client, show_build_vehicle_window, show_company_group,
    show_company_group_for_vehicle, show_orders_window, show_vehicle_view_window,
    sort_button_width, vehicle_clicked, vehicles_clicked,
};
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::station_type::StationID;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Empty;
use openttd_kernels::table::strings::{
    STR_BUTTON_SORT_BY, STR_COMPANY_NAME, STR_DEPOT_CAPTION, STR_GOTO_ORDER_VIEW,
    STR_GOTO_ORDER_VIEW_TOOLTIP, STR_NULL, STR_STATION_NAME, STR_STATION_VIEW_GROUP,
    STR_TOOLTIP_FILTER_CRITERIA, STR_TOOLTIP_GROUP_ORDER, STR_TOOLTIP_SORT_CRITERIA,
    STR_TOOLTIP_SORT_ORDER, STR_VEHICLE_LIST_AVAILABLE_ENGINES_TOOLTIP,
    STR_VEHICLE_LIST_AVAILABLE_TRAINS, STR_VEHICLE_LIST_MANAGE_LIST,
    STR_VEHICLE_LIST_MANAGE_LIST_TOOLTIP, STR_VEHICLE_LIST_MASS_START_LIST_TOOLTIP,
    STR_VEHICLE_LIST_MASS_STOP_LIST_TOOLTIP, STR_VEHICLE_LIST_SHARED_ORDERS_LIST_CAPTION,
    STR_VEHICLE_LIST_TRAIN_CAPTION, STR_VEHICLE_LIST_TRAIN_LIST_TOOLTIP, STR_WAYPOINT_NAME,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::vehicle_func::get_cmd_send_to_depot_msg;
use openttd_kernels::vehiclelist::{VehicleListIdentifier, VehicleListType};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_aspect, set_fill,
    set_matrix_data_tip, set_minimal_size, set_resize, set_scrollbar, set_sprite_tip,
    set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_VL_AVAILABLE_VEHICLES, WID_VL_CAPTION, WID_VL_CAPTION_SELECTION,
    WID_VL_CAPTION_SHARED_ORDERS, WID_VL_FILTER_BY_CARGO, WID_VL_FILTER_BY_CARGO_SEL,
    WID_VL_GROUP_BY_PULLDOWN, WID_VL_GROUP_ORDER, WID_VL_HIDE_BUTTONS, WID_VL_LIST,
    WID_VL_MANAGE_VEHICLES_DROPDOWN, WID_VL_ORDER_VIEW, WID_VL_SCROLLBAR, WID_VL_SORT_BY_PULLDOWN,
    WID_VL_SORT_ORDER, WID_VL_START_ALL, WID_VL_STOP_ALL,
};
use std::cell::Cell;

/// `VehicleListWindow::ButtonPlanes`: planes of the button row at the bottom.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ButtonPlanes(u8);

impl ButtonPlanes {
    /// Show the buttons.
    const BP_SHOW_BUTTONS: Self = Self(0);
    /// Show the empty panel.
    const BP_HIDE_BUTTONS: Self = Self(1);
}

/// `VehicleListWindow::CaptionPlanes`: planes of the title row at the top.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CaptionPlanes(u8);

impl CaptionPlanes {
    /// Show the normal caption.
    const BP_NORMAL: Self = Self(0);
    /// Show shared orders caption and buttons.
    const BP_SHARED_ORDERS: Self = Self(1);
}

/// The two buttons of a column are equally high.
const EQUAL_SIZE: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);

/// `_nested_vehicle_list`.
#[rustfmt::skip]
const NESTED_VEHICLE_LIST: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_VL_CAPTION_SELECTION),
            nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_VL_CAPTION),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_VL_CAPTION_SHARED_ORDERS),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VL_ORDER_VIEW), set_minimal_size(61, 14), set_string_tip(STR_GOTO_ORDER_VIEW, STR_GOTO_ORDER_VIEW_TOOLTIP),
            end_container(),
        end_container(),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),

    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_VL_GROUP_ORDER), set_minimal_size(0, 12), set_fill(1, 1), set_string_tip(STR_STATION_VIEW_GROUP, STR_TOOLTIP_GROUP_ORDER),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VL_SORT_ORDER), set_minimal_size(0, 12), set_fill(1, 1), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER),
        end_container(),
        ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE),
            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_VL_GROUP_BY_PULLDOWN), set_minimal_size(0, 12), set_fill(1, 1), set_tool_tip(STR_TOOLTIP_GROUP_ORDER),
            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_VL_SORT_BY_PULLDOWN), set_minimal_size(0, 12), set_fill(1, 1), set_tool_tip(STR_TOOLTIP_SORT_CRITERIA),
        end_container(),
        ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_minimal_size(0, 12), set_fill(1, 1), set_resize(1, 0), end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_VL_FILTER_BY_CARGO_SEL),
                    nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_VL_FILTER_BY_CARGO), set_minimal_size(0, 12), set_fill(0, 1), set_tool_tip(STR_TOOLTIP_FILTER_CRITERIA),
                end_container(),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_minimal_size(0, 12), set_fill(1, 1), set_resize(1, 0), end_container(),
            end_container(),
        end_container(),
    end_container(),

    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_VL_LIST), set_minimal_size(248, 0), set_fill(1, 0), set_resize(1, 1), set_matrix_data_tip(1, 0, STR_NULL), set_scrollbar(WID_VL_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_VL_SCROLLBAR),
    end_container(),

    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_VL_HIDE_BUTTONS),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VL_AVAILABLE_VEHICLES), set_minimal_size(106, 12), set_fill(0, 1),
                                set_tool_tip(STR_VEHICLE_LIST_AVAILABLE_ENGINES_TOOLTIP),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_minimal_size(0, 12), set_resize(1, 0), set_fill(1, 1), end_container(),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_VL_MANAGE_VEHICLES_DROPDOWN), set_minimal_size(118, 12), set_fill(0, 1),
                                set_string_tip(STR_VEHICLE_LIST_MANAGE_LIST, STR_VEHICLE_LIST_MANAGE_LIST_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VL_STOP_ALL), set_aspect(WidgetDimensions::ASPECT_VEHICLE_FLAG, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1),
                                set_sprite_tip(SPR_FLAG_VEH_STOPPED, STR_VEHICLE_LIST_MASS_STOP_LIST_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VL_START_ALL), set_aspect(WidgetDimensions::ASPECT_VEHICLE_FLAG, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1),
                                set_sprite_tip(SPR_FLAG_VEH_RUNNING, STR_VEHICLE_LIST_MASS_START_LIST_TOOLTIP),
            end_container(),
            // Widget to be shown for other companies hiding the previous 5 widgets.
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_fill(1, 1), set_resize(1, 0), end_container(),
        end_container(),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_vehicle_list_desc`.
pub(crate) static VEHICLE_LIST_DESC: [RustWindowDesc; 4] = [
    list_desc("list_vehicles_train", 325, WindowClass::WC_TRAINS_LIST),
    list_desc("list_vehicles_roadveh", 260, WindowClass::WC_ROADVEH_LIST),
    list_desc("list_vehicles_ship", 260, WindowClass::WC_SHIPS_LIST),
    list_desc("list_vehicles_aircraft", 260, WindowClass::WC_AIRCRAFT_LIST),
];

/// The description of the list for one vehicle type.
const fn list_desc(ini_key: &'static str, width: i16, cls: WindowClass) -> RustWindowDesc {
    RustWindowDesc::new(
        WindowPosition::WDP_AUTO,
        ini_key,
        (width, 246),
        cls,
        WindowClass::WC_NONE,
        WindowDefaultFlags::EMPTY,
        NESTED_VEHICLE_LIST,
    )
}

/// One of the four strings for the vehicle types, of which `trains` is the first.
fn for_type(trains: StringID, vtype: VehicleType) -> StringID {
    StringID::from_base(trains.base() + u32::from(vtype.to_underlying()))
}

/// `VehicleListWindow`: window for the (old) vehicle listing.
/// See `VehicleListIdentifier::to_window_number` for the contents of the window number.
struct VehicleListWindow {
    base: BaseVehicleListWindow,
    last_overlay_state: Cell<bool>,
}

impl Drop for VehicleListWindow {
    /// The destructor.
    fn drop(&mut self) {
        self.base.save_sorting();
    }
}

impl VehicleListWindow {
    /// The constructor.
    fn open(
        desc: &'static RustWindowDesc,
        window_number: WindowNumber,
        vli: VehicleListIdentifier,
    ) -> WindowRef {
        new_window(
            desc,
            |_| Self {
                base: BaseVehicleListWindow::new(vli),
                last_overlay_state: Cell::new(false),
            },
            |this, w| {
                w.create_nested_tree();

                let shared_orders = vli.r#type == VehicleListType::VL_SHARED_ORDERS;
                let filter = if shared_orders { SZSP_NONE } else { 0 };
                w.set_displayed_plane(WID_VL_FILTER_BY_CARGO_SEL, filter);

                // Set up the window widgets
                w.core_widget(WID_VL_LIST)
                    .set_tool_tip(for_type(STR_VEHICLE_LIST_TRAIN_LIST_TOOLTIP, vli.vtype));

                if shared_orders {
                    w.core_widget(WID_VL_CAPTION_SHARED_ORDERS)
                        .set_string(STR_VEHICLE_LIST_SHARED_ORDERS_LIST_CAPTION);
                    // If we are in the shared orders window, then disable the group-by dropdown menu.
                    // Remove this when the group-by dropdown menu has another option apart from
                    // grouping by shared orders.
                    w.set_widget_disabled_state(WID_VL_GROUP_ORDER, true);
                    w.set_widget_disabled_state(WID_VL_GROUP_BY_PULLDOWN, true);
                    w.set_displayed_plane(
                        WID_VL_CAPTION_SELECTION,
                        CaptionPlanes::BP_SHARED_ORDERS.0.into(),
                    );
                } else {
                    w.core_widget(WID_VL_CAPTION)
                        .set_string(for_type(STR_VEHICLE_LIST_TRAIN_CAPTION, vli.vtype));
                    w.set_displayed_plane(
                        WID_VL_CAPTION_SELECTION,
                        CaptionPlanes::BP_NORMAL.0.into(),
                    );
                }

                w.finish_init_nested(window_number);
                if vli.company != Owner::OWNER_NONE {
                    w.set_owner(vli.company);
                }

                this.build_sort_vehicle_list(w);
            },
        )
    }

    /// `BuildVehicleList` and `SortVehicleList`.
    fn build_sort_vehicle_list(&self, w: WindowRef) {
        self.base.build_vehicle_list(w, WID_VL_SCROLLBAR);
        self.base.sort_vehicle_list();
    }

    /// What the menu of actions of this window includes.
    fn shown_actions(&self) -> ShownActions {
        ShownActions {
            autoreplace: self.base.vli().r#type == VehicleListType::VL_STANDARD,
            group: false,
            create: true,
        }
    }

    /// The text of the title, whose string is `stringid`.
    fn caption(&self, stringid: StringID) -> Vec<u8> {
        let vli = self.base.vli();
        let size = integer(self.base.len() as u64);
        match vli.r#type {
            // Shared Orders
            VehicleListType::VL_SHARED_ORDERS => get_string(stringid, [size]),

            // Company Name
            VehicleListType::VL_STANDARD => {
                let company = integer(vli.to_company_id().base());
                let name = integer(STR_COMPANY_NAME.base());
                get_string(stringid, [name, company, Empty, size])
            }

            // Station/Waypoint Name
            VehicleListType::VL_STATION_LIST => {
                let station = vli.to_station_id();
                let name = if is_station(station) {
                    STR_STATION_NAME
                } else {
                    STR_WAYPOINT_NAME
                };
                let params = [integer(name.base()), integer(station.base()), Empty, size];
                get_string(stringid, params)
            }

            VehicleListType::VL_DEPOT_LIST => {
                let params = [
                    integer(STR_DEPOT_CAPTION.base()),
                    integer(vli.vtype.to_underlying()),
                    integer(vli.to_destination_id().base()),
                    size,
                ];
                get_string(stringid, params)
            }

            _ => not_reached(),
        }
    }

    /// `WID_VL_LIST`: a click at the height `y` of the matrix to show vehicles.
    fn click_list(&self, w: WindowRef, y: i32) {
        let count = self.base.with_groups(|groups| groups.len());
        let scrollbar = w.scrollbar(WID_VL_SCROLLBAR);
        let Some(place) = scrollbar.scrolled_item(count, y, w, WID_VL_LIST, 0, -1) else {
            return; // click out of list bound
        };

        // The original reads a vehicle that a command has deleted since the list was painted.
        let Some((v, vehicles)) = self.base.live_vehicles_of_group(place) else {
            return;
        };
        match self.base.grouping() {
            GroupBy::GB_NONE => {
                if !vehicle_clicked(v) {
                    if ctrl_pressed() {
                        show_company_group_for_vehicle(v);
                    } else {
                        show_vehicle_view_window(v);
                    }
                }
            }

            GroupBy::GB_SHARED_ORDERS => {
                if !vehicles_clicked(&vehicles) {
                    if ctrl_pressed() {
                        show_orders_window(v);
                    } else if vehicles.len() == 1 {
                        show_vehicle_view_window(v);
                    } else {
                        show_vehicle_list_window_of_shared_orders(v);
                    }
                }
            }

            _ => not_reached(),
        }
    }

    /// `WID_VL_MANAGE_VEHICLES_DROPDOWN`: an action has been chosen.
    fn select_action(&self, index: i32) {
        native_assert!(!self.base.is_empty());

        let vli = self.base.vli();
        let item = ActionDropdownItem::from_index(index);
        match item {
            // Replace window
            ActionDropdownItem::ADI_REPLACE => {
                show_replace_group_vehicle_window(GroupID::ALL_GROUP, vli.vtype);
            }
            // Send for servicing, send to Depots
            ActionDropdownItem::ADI_SERVICE | ActionDropdownItem::ADI_DEPOT => {
                let service = if item == ActionDropdownItem::ADI_SERVICE {
                    DepotCommandFlags::from_element(DepotCommandFlag::Service)
                } else {
                    DepotCommandFlags::EMPTY
                };
                let mass_send = DepotCommandFlags::from_element(DepotCommandFlag::MassSend);
                CmdSendVehicleToDepot {
                    veh_id: VehicleID::Invalid,
                    depot_cmd: service.with(mass_send),
                    vli,
                }
                .post(get_cmd_send_to_depot_msg(vli.vtype), CommandCallback::NONE);
            }

            // Create group
            ActionDropdownItem::ADI_CREATE_GROUP => {
                CmdAddVehicleGroup {
                    group_id: GroupID::NEW_GROUP,
                    veh_id: VehicleID::Invalid,
                    add_shared: false,
                    vli,
                }
                .post(
                    StringID::from_base(0),
                    CommandCallback::CcAddVehicleNewGroup,
                );
            }

            _ => not_reached(),
        }
    }
}

impl WindowHandler for VehicleListWindow {
    fn on_init(&self, _w: WindowRef) {
        self.base.on_init();
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        let list_width = |texts: &[StringID]| get_string_list_width(texts, FontSize::FS_NORMAL);
        match widget {
            WID_VL_LIST => {
                let vtype = self.base.vli().vtype;
                size.resize.height = get_vehicle_list_height(vtype, 1);
                size.fill.height = size.resize.height;

                size.size.height = match vtype {
                    VehicleType::VEH_TRAIN | VehicleType::VEH_ROAD => 6 * size.resize.height,
                    VehicleType::VEH_SHIP | VehicleType::VEH_AIRCRAFT => 4 * size.resize.height,
                    _ => not_reached(),
                };
            }

            WID_VL_SORT_ORDER => {
                let text = get_string(w.core_widget(widget).string(), []);
                let mut d = get_string_bounding_box(&text, FontSize::FS_NORMAL);
                // Doubled since the string is centred and it also looks better.
                d.width += padding.width + sort_button_width() * 2;
                d.height += padding.height;
                size.size = maxdim(size.size, d);
            }

            WID_VL_GROUP_BY_PULLDOWN => {
                size.size.width = list_width(&VEHICLE_GROUP_BY_NAMES) + padding.width;
            }

            WID_VL_SORT_BY_PULLDOWN => {
                size.size.width = list_width(&VEHICLE_GROUP_NONE_SORTER_NAMES_CALENDAR)
                    .max(list_width(&VEHICLE_GROUP_NONE_SORTER_NAMES_WALLCLOCK))
                    .max(list_width(
                        &VEHICLE_GROUP_SHARED_ORDERS_SORTER_NAMES_CALENDAR,
                    ))
                    .max(list_width(
                        &VEHICLE_GROUP_SHARED_ORDERS_SORTER_NAMES_WALLCLOCK,
                    ))
                    + padding.width;
            }

            WID_VL_FILTER_BY_CARGO => {
                let list = self.base.build_cargo_drop_down_list(true);
                let width = list.get_dimension().width + padding.width;
                size.size.width = size.size.width.max(width);
            }

            WID_VL_MANAGE_VEHICLES_DROPDOWN => {
                let mut d = self.base.get_action_dropdown_size(self.shown_actions());
                d.height += padding.height;
                d.width += padding.width;
                size.size = maxdim(size.size, d);
            }

            _ => {}
        }
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let str = match widget {
            WID_VL_AVAILABLE_VEHICLES => {
                for_type(STR_VEHICLE_LIST_AVAILABLE_TRAINS, self.base.vli().vtype)
            }
            WID_VL_GROUP_BY_PULLDOWN => VEHICLE_GROUP_BY_NAMES[self.base.grouping().index()],
            WID_VL_SORT_BY_PULLDOWN => {
                let sort_type = self.base.with_groups(|groups| groups.sort_type());
                self.base.get_vehicle_sorter_names()[usize::from(sort_type)]
            }
            WID_VL_FILTER_BY_CARGO => get_cargo_filter_label(self.base.cargo_filter_criteria()),
            WID_VL_CAPTION | WID_VL_CAPTION_SHARED_ORDERS => return self.caption(stringid),
            _ => return WindowRef::base_get_widget_string(stringid),
        };
        get_string(str, [])
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_VL_SORT_ORDER => {
                // draw arrow pointing up/down for ascending/descending sorting
                let descending = self.base.with_groups(|groups| groups.is_desc_sort_order());
                let state = if descending {
                    SortButtonState::SBS_DOWN
                } else {
                    SortButtonState::SBS_UP
                };
                w.draw_sort_button_state(widget, state);
            }

            WID_VL_LIST => {
                let line_height = w.resize().step_height.cast_signed();
                let none = VehicleID::Invalid;
                self.base
                    .draw_vehicle_list_items(w, WID_VL_SCROLLBAR, none, line_height, r);
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        self.build_sort_vehicle_list(w);

        if self.base.is_empty() && w.is_widget_lowered(WID_VL_MANAGE_VEHICLES_DROPDOWN) {
            w.close_child_windows(WindowClass::WC_DROPDOWN_MENU);
        }

        // Hide the widgets that we will not use in this window
        // Some windows contains actions only fit for the owner
        let own = w.owner() == local_company(shared());
        let plane_to_show = if own {
            ButtonPlanes::BP_SHOW_BUTTONS
        } else {
            ButtonPlanes::BP_HIDE_BUTTONS
        };
        let plane_to_show = i32::from(plane_to_show.0);
        let nwi = w.widget(WID_VL_HIDE_BUTTONS);
        let nwi = nwi.expect("the window has the buttons");
        if plane_to_show != nwi.shown_plane() {
            w.set_displayed_plane(WID_VL_HIDE_BUTTONS, plane_to_show);
            nwi.set_dirty(w);
        }
        if own {
            let standard = self.base.vli().r#type == VehicleListType::VL_STANDARD;
            w.set_widget_disabled_state(WID_VL_AVAILABLE_VEHICLES, !standard);
            w.set_widgets_disabled_state(
                self.base.is_empty(),
                &[
                    WID_VL_MANAGE_VEHICLES_DROPDOWN,
                    WID_VL_STOP_ALL,
                    WID_VL_START_ALL,
                ],
            );
        }

        w.draw_widgets();
    }

    fn on_mouse_loop(&self, w: WindowRef) {
        if self.last_overlay_state.get() != show_cargo_icon_overlay() {
            self.last_overlay_state.set(show_cargo_icon_overlay());
            w.set_dirty();
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        let vli = self.base.vli();
        match widget {
            // Open the shared orders window
            WID_VL_ORDER_VIEW => {
                native_assert!(vli.r#type == VehicleListType::VL_SHARED_ORDERS);
                native_assert!(!self.base.is_empty());
                if let Some(v) = self.base.first_vehicle() {
                    show_orders_window(v);
                }
            }

            // Flip sorting method ascending/descending
            WID_VL_SORT_ORDER => {
                self.base.with_groups(GUIList::toggle_sort_order);
                w.set_dirty();
            }

            // Select sorting criteria dropdown menu
            WID_VL_GROUP_BY_PULLDOWN => {
                let selected = self.base.grouping().to_underlying().into();
                show_drop_down_menu(w, &VEHICLE_GROUP_BY_NAMES, selected, widget, 0, 0, 0);
            }

            // Select sorting criteria dropdown menu
            WID_VL_SORT_BY_PULLDOWN => {
                let selected = self.base.with_groups(|groups| groups.sort_type());
                let ground =
                    vli.vtype == VehicleType::VEH_TRAIN || vli.vtype == VehicleType::VEH_ROAD;
                let hidden_mask = if ground { 0 } else { 1 << 10 };
                let names = self.base.get_vehicle_sorter_names();
                show_drop_down_menu(w, names, selected.into(), widget, 0, hidden_mask, 0);
            }

            // Cargo filter dropdown
            WID_VL_FILTER_BY_CARGO => {
                let list = self.base.build_cargo_drop_down_list(false);
                let selected = self.base.cargo_filter_criteria().base().into();
                show_drop_down_list(w, list, selected, widget, 0, DropDownOptions::EMPTY);
            }

            WID_VL_LIST => self.click_list(w, pt.y),

            WID_VL_AVAILABLE_VEHICLES => {
                show_build_vehicle_window(TileIndex::INVALID_TILE, vli.vtype);
            }

            WID_VL_MANAGE_VEHICLES_DROPDOWN => {
                let list = self.base.build_action_dropdown_list(self.shown_actions());
                show_drop_down_list(w, list, 0, widget, 0, DropDownOptions::EMPTY);
            }

            WID_VL_STOP_ALL | WID_VL_START_ALL => {
                CmdMassStartStopVehicle {
                    tile: TileIndex::from_base(0),
                    do_start: widget == WID_VL_START_ALL,
                    vehicle_list_window: true,
                    vli,
                }
                .post(StringID::from_base(0), CommandCallback::NONE);
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`SetSortType` and `SetCargoFilter` take the index of the item as a byte"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        match widget {
            WID_VL_GROUP_BY_PULLDOWN => {
                self.base
                    .update_vehicle_group_by(GroupBy::from_index(index));
            }

            WID_VL_SORT_BY_PULLDOWN => {
                self.base.set_sort_type(index as u8);
            }

            WID_VL_FILTER_BY_CARGO => {
                self.base
                    .set_cargo_filter(CargoType::from_base(index as u8));
            }

            WID_VL_MANAGE_VEHICLES_DROPDOWN => self.select_action(index),

            _ => not_reached(),
        }
        w.set_dirty();
    }

    fn on_game_tick(&self, w: WindowRef) {
        if self.base.with_groups(GUIList::need_resort) {
            let vli = self.base.vli();
            let station = if vli.r#type == VehicleListType::VL_STATION_LIST {
                vli.to_station_id()
            } else {
                StationID::Invalid
            };

            debug!(
                misc,
                3,
                "Periodic resort {} list company {} at station {}",
                vli.vtype.to_underlying(),
                w.owner().base(),
                station.base()
            );
            w.set_dirty();
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_VL_SCROLLBAR)
            .set_capacity_from_widget(w, WID_VL_LIST, 0);
    }

    /// Some data on this window has become invalid.
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        let shared_orders = self.base.vli().r#type == VehicleListType::VL_SHARED_ORDERS;
        if !gui_scope && has_bit(data.cast_unsigned(), 31) && shared_orders {
            // Needs to be done in command-scope, so everything stays valid
            self.base.set_index(gb(data.cast_unsigned(), 0, 20));
            w.set_window_number(self.base.vli().to_window_number());
            self.base.with_groups(GUIList::force_rebuild);
            return;
        }

        self.base.with_groups(|groups| {
            if data == 0 {
                // This needs to be done in command-scope to enforce rebuilding before resorting
                // invalid data
                groups.force_rebuild();
            } else {
                groups.force_resort();
            }
        });
    }
}

/// `ShowVehicleListWindowLocal`.
fn show_vehicle_list_window_local(vli: VehicleListIdentifier) {
    if !is_valid_company(vli.company) && vli.company != Owner::OWNER_NONE {
        return;
    }

    let desc = usize::from(vli.vtype.to_underlying());
    native_assert!(desc < VEHICLE_LIST_DESC.len());
    let desc = &VEHICLE_LIST_DESC[desc];
    allocate_window_desc_front(desc, vli.to_window_number(), |number| {
        VehicleListWindow::open(desc, number, vli)
    });
}

/// `ShowVehicleListWindow(company, vehicle_type)`: open the list of all vehicles of a type that a
/// company has.
pub(crate) fn show_vehicle_list_window(company: CompanyID, vehicle_type: VehicleType) {
    // If _settings_client.gui.advanced_vehicle_list > 1, display the Advanced list
    // if _settings_client.gui.advanced_vehicle_list == 1, display Advanced list only for local company
    // if _ctrl_pressed, do the opposite action (Advanced list x Normal list)

    let advanced = settings_client().gui.advanced_vehicle_list.get();
    if (advanced > u8::from(company != local_company(shared()))) == ctrl_pressed() {
        show_vehicle_list_window_local(VehicleListIdentifier {
            r#type: VehicleListType::VL_STANDARD,
            vtype: vehicle_type,
            company,
            index: company.base().into(),
        });
    } else {
        show_company_group(company, vehicle_type);
    }
}

/// `ShowVehicleListWindow(v)`: open the list of the vehicles that share the orders of `v`.
fn show_vehicle_list_window_of_shared_orders(v: VehicleRef) {
    let first = first_shared(v).expect("a vehicle is the first of its chain or has one before it");
    show_vehicle_list_window_local(VehicleListIdentifier {
        r#type: VehicleListType::VL_SHARED_ORDERS,
        vtype: v.r#type(),
        company: v.owner(),
        index: first.index().base(),
    });
}

/// `ShowVehicleListWindow(v)`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_vehicle_list_window_shared_orders(v: VehicleRef) {
    show_vehicle_list_window_of_shared_orders(v);
}

/// `ShowVehicleListWindow(company, vehicle_type, station)`: open the list of the vehicles of a type
/// that a company sends to a station or a waypoint.
pub(crate) fn show_vehicle_list_window_of_station(
    company: CompanyID,
    vehicle_type: VehicleType,
    station: StationID,
) {
    show_vehicle_list_window_local(VehicleListIdentifier {
        r#type: VehicleListType::VL_STATION_LIST,
        vtype: vehicle_type,
        company,
        index: station.base().into(),
    });
}

/// `ShowVehicleListWindow(company, vehicle_type, station)`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_vehicle_list_window_station(
    company: u8,
    vehicle_type: VehicleType,
    station: u16,
) {
    let (company, station) = (CompanyID::from_base(company), StationID::from_base(station));
    show_vehicle_list_window_of_station(company, vehicle_type, station);
}

/// `ShowVehicleListWindow(company, vehicle_type, depot_tile)`: open the list of the vehicles of a type
/// that a company sends to the depot or hangar at a tile.
fn show_vehicle_list_window_of_depot(
    company: CompanyID,
    vehicle_type: VehicleType,
    depot_tile: TileIndex,
) {
    let depot = World::new(shared()).get_depot_destination_index(depot_tile);
    show_vehicle_list_window_local(VehicleListIdentifier {
        r#type: VehicleListType::VL_DEPOT_LIST,
        vtype: vehicle_type,
        company,
        index: depot.base().into(),
    });
}

/// `ShowVehicleListWindow(company, vehicle_type, depot_tile)`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_vehicle_list_window_depot(
    company: u8,
    vehicle_type: VehicleType,
    depot_tile: u32,
) {
    let company = CompanyID::from_base(company);
    show_vehicle_list_window_of_depot(company, vehicle_type, TileIndex::from_base(depot_tile));
}
