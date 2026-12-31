/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI functions related to screenshots (`screenshot_gui.cpp`).

use openttd_kernels::gfx_type::{Colours, FontSize};
use openttd_kernels::gui_api::{
    NWidContainerFlag, NWidContainerFlags, NWidgetPart, Point, RustWindowDesc, ScreenshotType,
    WidgetID, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, close_window_by_id, find_window_by_id, make_screenshot_with_confirm,
    new_window, screen_size,
};
use openttd_kernels::table::strings::{
    STR_NULL, STR_SCREENSHOT_CAPTION, STR_SCREENSHOT_DEFAULTZOOM_SCREENSHOT,
    STR_SCREENSHOT_HEIGHTMAP_SCREENSHOT, STR_SCREENSHOT_MINIMAP_SCREENSHOT,
    STR_SCREENSHOT_SCREENSHOT, STR_SCREENSHOT_WORLD_SCREENSHOT, STR_SCREENSHOT_ZOOMIN_SCREENSHOT,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill,
    set_minimal_text_lines, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_SC_TAKE, WID_SC_TAKE_DEFAULTZOOM, WID_SC_TAKE_HEIGHTMAP, WID_SC_TAKE_MINIMAP,
    WID_SC_TAKE_WORLD, WID_SC_TAKE_ZOOMIN,
};

/// `ScreenshotWindow`.
struct ScreenshotWindow;

impl ScreenshotWindow {
    /// The constructor.
    fn open() {
        new_window(
            &SCREENSHOT_WINDOW_DESC,
            |_| Self,
            |_, w| {
                w.create_nested_tree();
                w.finish_init_nested(WindowNumber::from_base(0));
            },
        );
    }
}

impl WindowHandler for ScreenshotWindow {
    fn on_click(&self, _w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        let st = match widget {
            WID_SC_TAKE => ScreenshotType::SC_VIEWPORT,
            WID_SC_TAKE_ZOOMIN => ScreenshotType::SC_ZOOMEDIN,
            WID_SC_TAKE_DEFAULTZOOM => ScreenshotType::SC_DEFAULTZOOM,
            WID_SC_TAKE_WORLD => ScreenshotType::SC_WORLD,
            WID_SC_TAKE_HEIGHTMAP => ScreenshotType::SC_HEIGHTMAP,
            WID_SC_TAKE_MINIMAP => ScreenshotType::SC_MINIMAP,
            _ => return,
        };
        make_screenshot_with_confirm(st);
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_SCREENSHOT: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_SCREENSHOT_CAPTION, STR_NULL),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SC_TAKE), set_fill(1, 1), set_string_tip(STR_SCREENSHOT_SCREENSHOT, STR_NULL), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SC_TAKE_ZOOMIN), set_fill(1, 1), set_string_tip(STR_SCREENSHOT_ZOOMIN_SCREENSHOT, STR_NULL), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SC_TAKE_DEFAULTZOOM), set_fill(1, 1), set_string_tip(STR_SCREENSHOT_DEFAULTZOOM_SCREENSHOT, STR_NULL), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SC_TAKE_WORLD), set_fill(1, 1), set_string_tip(STR_SCREENSHOT_WORLD_SCREENSHOT, STR_NULL), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SC_TAKE_HEIGHTMAP), set_fill(1, 1), set_string_tip(STR_SCREENSHOT_HEIGHTMAP_SCREENSHOT, STR_NULL), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SC_TAKE_MINIMAP), set_fill(1, 1), set_string_tip(STR_SCREENSHOT_MINIMAP_SCREENSHOT, STR_NULL), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
    end_container(),
];

/// `_screenshot_window_desc`.
pub(crate) static SCREENSHOT_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "take_a_screenshot",
    (200, 100),
    WindowClass::WC_SCREENSHOT,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SCREENSHOT,
);

/// `ShowScreenshotWindow`.
pub(crate) fn show_screenshot_window() {
    close_window_by_id(
        WindowClass::WC_SCREENSHOT,
        WindowNumber::from_base(0),
        true,
        0,
    );
    ScreenshotWindow::open();
}

/// `SetScreenshotWindowVisibility`: set the visibility of the screenshot window when taking a
/// screenshot. `hide` is whether we are hiding the window or showing it again after the screenshot
/// is taken.
pub(crate) fn set_screenshot_window_visibility(hide: bool) {
    let number = WindowNumber::from_base(0);
    let Some(scw) = find_window_by_id(WindowClass::WC_SCREENSHOT, number) else {
        return;
    };

    let away = screen_size().0.wrapping_mul(2);
    if hide {
        // Set dirty the screen area where the window is covering (not the window itself), then
        // move window off screen.
        scw.set_dirty();
        scw.set_left(scw.left().wrapping_add(away));
    } else {
        // Return window to original position.
        scw.set_left(scw.left().wrapping_sub(away));
        scw.set_dirty();
    }
}
