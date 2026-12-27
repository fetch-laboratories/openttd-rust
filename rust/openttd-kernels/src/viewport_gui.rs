/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Extra viewport window (`viewport_gui.cpp`), the first window of Rust and the example for the
//! others. `window/rust_window.rs` explains what a window consists of.

use crate::geometry_type::Point;
use crate::gfx_type::Colours;
use crate::settings_type::{ScrollWheelScrollingSetting, settings_client};
use crate::sprites::{SPR_IMG_ZOOMIN, SPR_IMG_ZOOMOUT};
use crate::strings_func::get_string;
use crate::strings_type::{StringID, StringParameterData};
use crate::table::strings::{
    STR_EXTRA_VIEW_MOVE_MAIN_TO_VIEW, STR_EXTRA_VIEW_MOVE_MAIN_TO_VIEW_TOOLTIP,
    STR_EXTRA_VIEW_MOVE_VIEW_TO_MAIN, STR_EXTRA_VIEW_MOVE_VIEW_TO_MAIN_TOOLTIP,
    STR_EXTRA_VIEWPORT_TITLE, STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_IN,
    STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_OUT,
};
use crate::tile_type::TileIndex;
use crate::vehicle_type::VehicleID;
use crate::viewport::ViewportFocus;
use crate::viewport::movement::{get_tile_below_cursor, handle_zoom_message};
use crate::viewport::placing::tile_virt_xy;
use crate::viewport_func::{do_zoom_in_out_window, zoom_in_or_out_to_cursor_window};
use crate::viewport_type::ZoomStateChange;
use crate::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill, set_padding,
    set_resize, set_sprite_tip, set_string_tip,
};
use crate::widget_type::{NWidContainerFlag, NWidContainerFlags, NWidgetPart, WidgetType};
use crate::widgets::{
    WID_EV_CAPTION, WID_EV_MAIN_TO_VIEW, WID_EV_VIEW_TO_MAIN, WID_EV_VIEWPORT, WID_EV_ZOOM_IN,
    WID_EV_ZOOM_OUT,
};
use crate::window::desc::{RustWindowDesc, WindowDefaultFlags, WindowPosition};
use crate::window::handler::WindowHandler;
use crate::window::rust_window::new_window;
use crate::window_func::{find_window_by_id, get_main_window};
use crate::window_gui::WindowRef;
use crate::window_type::{WidgetID, WindowClass, WindowNumber};
use crate::zoom_func::{scale_by_zoom, scale_zoom_gui};
use crate::zoom_type::ZoomLevel;

// Extra Viewport Window Stuff
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_EXTRA_VIEWPORT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_EV_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::NWID_VIEWPORT, Colours::INVALID_COLOUR, WID_EV_VIEWPORT), set_padding(2, 2, 2, 2), set_resize(1, 1), set_fill(1, 1),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_EV_ZOOM_IN), set_sprite_tip(SPR_IMG_ZOOMIN, STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_IN),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_EV_ZOOM_OUT), set_sprite_tip(SPR_IMG_ZOOMOUT, STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_OUT),
        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_EV_MAIN_TO_VIEW), set_fill(1, 1), set_resize(1, 0),
                                        set_string_tip(STR_EXTRA_VIEW_MOVE_MAIN_TO_VIEW, STR_EXTRA_VIEW_MOVE_MAIN_TO_VIEW_TOOLTIP),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_EV_VIEW_TO_MAIN), set_fill(1, 1), set_resize(1, 0),
                                        set_string_tip(STR_EXTRA_VIEW_MOVE_VIEW_TO_MAIN, STR_EXTRA_VIEW_MOVE_VIEW_TO_MAIN_TOOLTIP),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_fill(1, 1), set_resize(1, 0), end_container(),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_extra_viewport_desc`.
pub(crate) static EXTRA_VIEWPORT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "extra_viewport",
    (300, 268),
    WindowClass::WC_EXTRA_VIEWPORT,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_EXTRA_VIEWPORT_WIDGETS,
);

/// `ExtraViewportWindow`.
struct ExtraViewportWindow;

impl ExtraViewportWindow {
    /// The constructor.
    fn open(window_number: WindowNumber, tile: TileIndex) {
        new_window(
            &EXTRA_VIEWPORT_DESC,
            |_| Self,
            |_, w| {
                w.init_nested(window_number);

                w.viewport_widget(WID_EV_VIEWPORT).initialize_viewport(
                    w,
                    ViewportFocus::Tile(tile),
                    scale_zoom_gui(ZoomLevel::Viewport),
                );
                if settings_client().gui.zoom_min.get() == w.viewport_data().zoom() {
                    w.disable_widget(WID_EV_ZOOM_IN);
                }
            },
        );
    }
}

impl WindowHandler for ExtraViewportWindow {
    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_EV_CAPTION => {
                // set the number in the title bar
                let number = i64::from(w.window_number().base().wrapping_add(1));
                let number = StringParameterData::Integer(number.cast_unsigned());
                get_string(STR_EXTRA_VIEWPORT_TITLE, [number])
            }

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_EV_ZOOM_IN => {
                do_zoom_in_out_window(ZoomStateChange::ZOOM_IN, w);
            }
            WID_EV_ZOOM_OUT => {
                do_zoom_in_out_window(ZoomStateChange::ZOOM_OUT, w);
            }

            WID_EV_MAIN_TO_VIEW => {
                // location button (move main view to same spot as this view) 'Paste Location'
                let (main, this) = (get_main_window().viewport_data(), w.viewport_data());
                let x = this.scrollpos_x(); // Where is the main looking at
                let y = this.scrollpos_y();

                // set this view to same location. Based on the center, adjusting for zoom
                let wider = main.virtual_width().wrapping_sub(this.virtual_width());
                let higher = main.virtual_height().wrapping_sub(this.virtual_height());
                main.set_dest_scrollpos_x(x.wrapping_sub(wider / 2));
                main.set_dest_scrollpos_y(y.wrapping_sub(higher / 2));
                main.set_follow_vehicle(VehicleID::Invalid);
            }

            WID_EV_VIEW_TO_MAIN => {
                // inverse location button (move this view to same spot as main view) 'Copy Location'
                let (main, this) = (get_main_window().viewport_data(), w.viewport_data());
                let x = main.scrollpos_x();
                let y = main.scrollpos_y();

                let wider = main.virtual_width().wrapping_sub(this.virtual_width());
                let higher = main.virtual_height().wrapping_sub(this.virtual_height());
                this.set_dest_scrollpos_x(x.wrapping_add(wider / 2));
                this.set_dest_scrollpos_y(y.wrapping_add(higher / 2));
            }

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        if w.viewport().is_some() {
            w.viewport_widget(WID_EV_VIEWPORT)
                .update_viewport_coordinates(w);
        }
    }

    fn on_scroll(&self, w: WindowRef, delta: Point) {
        let vp = w.viewport_data();
        let zoom = vp.zoom();
        vp.set_scrollpos_x(vp.scrollpos_x().wrapping_add(scale_by_zoom(delta.x, zoom)));
        vp.set_scrollpos_y(vp.scrollpos_y().wrapping_add(scale_by_zoom(delta.y, zoom)));
        vp.set_dest_scrollpos_x(vp.scrollpos_x());
        vp.set_dest_scrollpos_y(vp.scrollpos_y());
    }

    fn on_right_click(&self, _w: WindowRef, _pt: Point, widget: WidgetID) -> bool {
        widget == WID_EV_VIEWPORT
    }

    fn on_mouse_wheel(&self, w: WindowRef, wheel: i32, widget: WidgetID) {
        if widget != WID_EV_VIEWPORT {
            return;
        }
        if settings_client().gui.scrollwheel_scrolling.get()
            != ScrollWheelScrollingSetting::SWS_OFF.to_underlying()
        {
            zoom_in_or_out_to_cursor_window(wheel < 0, w);
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        // Only handle zoom message if intended for us (msg ZOOM_IN/ZOOM_OUT)
        handle_zoom_message(w, w.viewport_data(), WID_EV_ZOOM_IN, WID_EV_ZOOM_OUT);
    }
}

/// `ShowExtraViewportWindow`: show a new Extra Viewport window. `tile` is the tile to center the
/// view on; `INVALID_TILE` means to use the center of main viewport.
pub(crate) fn show_extra_viewport_window(tile: TileIndex) {
    let mut i = 0;

    // find next free window number for extra viewport
    while find_window_by_id(WindowClass::WC_EXTRA_VIEWPORT, WindowNumber::from_base(i)).is_some() {
        i += 1;
    }

    ExtraViewportWindow::open(WindowNumber::from_base(i), tile);
}

/// `ShowExtraViewportWindowForTileUnderCursor`: show a new Extra Viewport window. Center it on the
/// tile under the cursor, if the cursor is inside a viewport. If that fails, center it on main
/// viewport center.
fn show_extra_viewport_window_for_tile_under_cursor() {
    // Use tile under mouse as center for new viewport.
    // Do this before creating the window, it might appear just below the mouse.
    let pt = get_tile_below_cursor();
    show_extra_viewport_window(pt.map_or(TileIndex::INVALID_TILE, tile_virt_xy));
}

/// `ShowExtraViewportWindow`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_extra_viewport_window(tile: u32) {
    show_extra_viewport_window(TileIndex::from_base(tile));
}

/// `ShowExtraViewportWindowForTileUnderCursor`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_extra_viewport_window_for_tile_under_cursor() {
    show_extra_viewport_window_for_tile_under_cursor();
}
