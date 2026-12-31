/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of waypoints gui (`waypoint_gui.cpp`): the window of a waypoint or a buoy.
//!
//! The window holds the ID of its waypoint, which each callback looks up: the waypoint closes the
//! window before it goes.

use crate::misc_gui::show_query_string;
use crate::vehicle_gui::list_window::show_vehicle_list_window_of_station;
use crate::viewport_gui::show_extra_viewport_window;
use openttd_kernels::company_type::Owner;
use openttd_kernels::gfx_type::Colours;
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, CmdRenameWaypoint, CommandCallback, NWidgetPart, Point, PostedCommand,
    QueryStringFlag, QueryStringFlags, RustWindowDesc, SPR_GOTO_LOCATION, SPR_RENAME, VehicleType,
    ViewportFocus, WaypointRef, WidgetDimensions, WidgetID, WidgetType, WindowClass,
    WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    allocate_window_desc_front, close_window_by_id, ctrl_pressed, find_window_by_class, get_string,
    get_window_class_for_vehicle_type, is_viewport_catchment_waypoint, local_company, new_window,
    scroll_main_window_to_tile, scroll_window_to_tile, set_viewport_catchment_waypoint,
    set_viewport_station_rect, set_viewport_waypoint_rect,
};
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::station_type::{MAX_LENGTH_STATION_NAME_CHARS, StationID, StationType};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_BUOY_VIEW_CENTER_TOOLTIP, STR_BUOY_VIEW_RENAME_TOOLTIP, STR_BUTTON_CATCHMENT,
    STR_ERROR_CAN_T_CHANGE_WAYPOINT_NAME, STR_LORRY, STR_SHIP,
    STR_STATION_VIEW_SCHEDULED_ROAD_VEHICLES_TOOLTIP, STR_STATION_VIEW_SCHEDULED_SHIPS_TOOLTIP,
    STR_STATION_VIEW_SCHEDULED_TRAINS_TOOLTIP, STR_SV_STNAME_WAYPOINT, STR_TOOLTIP_CATCHMENT,
    STR_TRAIN, STR_WAYPOINT_NAME, STR_WAYPOINT_VIEW_CAPTION, STR_WAYPOINT_VIEW_CENTER_TOOLTIP,
    STR_WAYPOINT_VIEW_EDIT_TOOLTIP, STR_WAYPOINT_VIEW_EDIT_WAYPOINT_SIGN,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::vehiclelist::{VehicleListIdentifier, VehicleListType};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_aspect, set_fill, set_minimal_size,
    set_padding, set_resize, set_sprite_tip, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_QS_MOVE, WID_W_CAPTION, WID_W_CATCHMENT, WID_W_CENTER_VIEW, WID_W_RENAME,
    WID_W_SHOW_VEHICLES, WID_W_VIEWPORT,
};
use openttd_kernels::zoom_func::scale_zoom_gui;
use openttd_kernels::zoom_type::ZoomLevel;

/// `MAX_LENGTH_STATION_NAME_CHARS`, as the `uint` that `ShowQueryString` takes.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's conversion of the constant 32"
)]
const MAX_NAME_CHARS: u32 = MAX_LENGTH_STATION_NAME_CHARS as u32;

/// `WaypointWindow`: GUI for accessing waypoints and buoys.
struct WaypointWindow {
    /// Vehicle type using the waypoint.
    vt: VehicleType,
    /// Waypoint displayed by the window.
    wp: StationID,
}

impl WaypointWindow {
    /// The constructor. `window_number` is the window number, in this case the waypoint's ID.
    fn open(window_number: WindowNumber) -> WindowRef {
        let id = waypoint_of(window_number);
        let wp = WaypointRef::get(id);
        let vt = if wp.string_id() != STR_SV_STNAME_WAYPOINT {
            VehicleType::VEH_SHIP
        } else if wp.is_road() {
            VehicleType::VEH_ROAD
        } else {
            VehicleType::VEH_TRAIN
        };
        new_window(
            &WAYPOINT_VIEW_DESC,
            |_| Self { vt, wp: id },
            |this, w| {
                w.create_nested_tree();
                let vehicles = w.core_widget(WID_W_SHOW_VEHICLES);
                if vt == VehicleType::VEH_TRAIN {
                    vehicles.set_string(STR_TRAIN);
                    vehicles.set_tool_tip(STR_STATION_VIEW_SCHEDULED_TRAINS_TOOLTIP);
                }
                if vt == VehicleType::VEH_ROAD {
                    vehicles.set_string(STR_LORRY);
                    vehicles.set_tool_tip(STR_STATION_VIEW_SCHEDULED_ROAD_VEHICLES_TOOLTIP);
                }
                if vt != VehicleType::VEH_SHIP {
                    let center_view = w.core_widget(WID_W_CENTER_VIEW);
                    center_view.set_tool_tip(STR_WAYPOINT_VIEW_CENTER_TOOLTIP);
                    let rename = w.core_widget(WID_W_RENAME);
                    rename.set_tool_tip(STR_WAYPOINT_VIEW_EDIT_TOOLTIP);
                }
                w.finish_init_nested(window_number);

                w.set_owner(wp.owner());
                w.set_flag(WindowFlag::DisableVpScroll);

                w.viewport_widget(WID_W_VIEWPORT).initialize_viewport(
                    w,
                    ViewportFocus::Tile(this.get_center_tile(wp)),
                    scale_zoom_gui(ZoomLevel::Viewport),
                );

                this.update(w, wp);
            },
        )
    }

    /// `GetCenterTile`: get the center tile of the waypoint, or the tile with the waypoint name if
    /// the waypoint does not exist.
    fn get_center_tile(&self, wp: WaypointRef) -> TileIndex {
        if !wp.is_in_use() {
            return wp.sign_tile();
        }

        let r#type = match self.vt {
            VehicleType::VEH_TRAIN => StationType::RailWaypoint,

            VehicleType::VEH_ROAD => StationType::RoadWaypoint,

            VehicleType::VEH_SHIP => StationType::Buoy,

            _ => not_reached(),
        };
        wp.get_tile_area(r#type).get_center_tile(shared().map())
    }

    /// `OnInvalidateData` within the scope of the windows, which the constructor also ends with.
    fn update(&self, w: WindowRef, wp: WaypointRef) {
        /* You can only change your own waypoints */
        let is_own = wp.owner() == local_company(shared()) || wp.owner() == Owner::OWNER_NONE;
        w.set_widget_disabled_state(WID_W_RENAME, !wp.is_in_use() || !is_own);
        /* Disable the widget for waypoints with no use */
        w.set_widget_disabled_state(WID_W_SHOW_VEHICLES, !wp.is_in_use());

        let _ = scroll_window_to_tile(self.get_center_tile(wp), w, true);
    }

    /// The name of the waypoint, or its caption, as a string with its number.
    fn name_in(&self, string: StringID) -> Vec<u8> {
        get_string(string, [Integer(self.wp.base().into())])
    }

    /// A click on the button for the coverage. It shows again what the player is moving with
    /// `query`, a station or a waypoint, if the coverage took its place.
    fn toggle_catchment(&self, w: WindowRef, query: Option<WindowRef>) {
        set_viewport_catchment_waypoint(Some(self.wp), !w.is_widget_lowered(WID_W_CATCHMENT));

        // Only `on_paint` changes the button, so it still stands as before the click.
        if let Some(query) = query
            && w.is_widget_lowered(WID_W_CATCHMENT)
        {
            let parent = query
                .parent()
                .expect("a query has the window that asked it");
            let number = || waypoint_of(parent.window_number());
            if parent.window_class() == WindowClass::WC_STATION_VIEW
                && query.is_widget_lowered(WID_QS_MOVE)
            {
                set_viewport_station_rect(number(), true);
            }
            if parent.window_class() == WindowClass::WC_WAYPOINT_VIEW
                && query.is_widget_lowered(WID_QS_MOVE)
            {
                set_viewport_waypoint_rect(number(), true);
            }
        }
    }
}

/// The station or waypoint that a window of this number shows.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of the WindowNumber to StationID, a uint16_t"
)]
const fn waypoint_of(window_number: WindowNumber) -> StationID {
    StationID::from_base(window_number.base() as u16)
}

impl WindowHandler for WaypointWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        let vehicles = VehicleListIdentifier {
            r#type: VehicleListType::VL_STATION_LIST,
            vtype: self.vt,
            company: w.owner(),
            index: self.wp.base().into(),
        };
        let list = get_window_class_for_vehicle_type(self.vt);
        close_window_by_id(list, vehicles.to_window_number(), false, 0);
        set_viewport_catchment_waypoint(Some(self.wp), false);
        w.base_close();
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_W_CAPTION {
            return self.name_in(STR_WAYPOINT_VIEW_CAPTION);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn on_paint(&self, w: WindowRef) {
        let wp = WaypointRef::get(self.wp);
        w.set_widget_disabled_state(WID_W_CATCHMENT, !wp.is_in_use());
        let is_shown = is_viewport_catchment_waypoint(wp);
        w.set_widget_lowered_state(WID_W_CATCHMENT, is_shown);

        w.draw_widgets();
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        let query = find_window_by_class(WindowClass::WC_QUERY_STRING);

        match widget {
            // scroll to location
            WID_W_CENTER_VIEW => {
                let tile = self.get_center_tile(WaypointRef::get(self.wp));
                if ctrl_pressed() {
                    show_extra_viewport_window(tile);
                } else {
                    scroll_main_window_to_tile(tile, false);
                }
            }

            // rename
            WID_W_RENAME => show_query_string(
                &self.name_in(STR_WAYPOINT_NAME),
                STR_WAYPOINT_VIEW_EDIT_WAYPOINT_SIGN,
                MAX_NAME_CHARS,
                w,
                CharSetFilter::CS_ALPHANUMERAL,
                QueryStringFlags::EMPTY
                    .set(QueryStringFlag::EnableDefault)
                    .set(QueryStringFlag::LengthIsInChars)
                    .set(QueryStringFlag::EnableMove),
            ),

            // show list of vehicles having this waypoint in their orders
            WID_W_SHOW_VEHICLES => {
                let owner = WaypointRef::get(self.wp).owner();
                show_vehicle_list_window_of_station(owner, self.vt, self.wp);
            }

            WID_W_CATCHMENT => self.toggle_catchment(w, query),

            _ => {}
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        self.update(w, WaypointRef::get(self.wp));
    }

    fn on_resize(&self, w: WindowRef) {
        if w.viewport().is_some() {
            w.viewport_widget(WID_W_VIEWPORT)
                .update_viewport_coordinates(w);
            let wp = WaypointRef::get(self.wp);
            wp.update_virt_coord();

            let _ = scroll_window_to_tile(self.get_center_tile(wp), w, true); // Re-center viewport.
        }
    }

    fn on_query_text_finished(&self, _w: WindowRef, str: Option<&[u8]>) {
        let Some(text) = str else {
            return;
        };

        CmdRenameWaypoint {
            waypoint_id: self.wp,
            text,
        }
        .post(STR_ERROR_CAN_T_CHANGE_WAYPOINT_NAME, CommandCallback::NONE);
    }
}

/// The widgets of the waypoint view.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_WAYPOINT_VIEW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_W_RENAME), set_aspect(WidgetDimensions::ASPECT_RENAME, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_RENAME, STR_BUOY_VIEW_RENAME_TOOLTIP),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_W_CAPTION),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_W_CENTER_VIEW), set_aspect(WidgetDimensions::ASPECT_LOCATION, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_GOTO_LOCATION, STR_BUOY_VIEW_CENTER_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_INSET, Colours::COLOUR_GREY), set_padding(2, 2, 2, 2),
            nwidget_id(WidgetType::NWID_VIEWPORT, Colours::COLOUR_GREY, WID_W_VIEWPORT), set_minimal_size(256, 88), set_resize(1, 1),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_W_CATCHMENT), set_minimal_size(50, 12), set_resize(1, 0), set_fill(1, 1), set_string_tip(STR_BUTTON_CATCHMENT, STR_TOOLTIP_CATCHMENT),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_W_SHOW_VEHICLES), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_SHIP, STR_STATION_VIEW_SCHEDULED_SHIPS_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_waypoint_view_desc`: the description of the waypoint view.
pub(crate) static WAYPOINT_VIEW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_waypoint",
    (260, 118),
    WindowClass::WC_WAYPOINT_VIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_WAYPOINT_VIEW_WIDGETS,
);

/// `ShowWaypointWindow`: show the window for the given waypoint.
pub(crate) fn show_waypoint_window(wp: StationID) {
    allocate_window_desc_front(&WAYPOINT_VIEW_DESC, wp.into(), WaypointWindow::open);
}
