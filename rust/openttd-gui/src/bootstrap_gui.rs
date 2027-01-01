/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Barely used user interface for bootstrapping `OpenTTD`, i.e. downloading the required base
//! graphics set (`bootstrap_gui.cpp`).

use crate::network_content_gui::download::BaseDownloadStatus;
use crate::rail_gui::pip;
use openttd_kernels::gfx_type::{Colours, Fill, FontSize, PixelColour, StringAlignment};
use openttd_kernels::gui_api::{
    BaseSetKind, ContentID, ContentInfo, ContentType, ContentWindowCallbacks, Dimension,
    NWidgetPart, Point, Rect, RustWindowDesc, TextStyle, WidgetDimensions, WidgetID, WidgetSize,
    WidgetType, WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowFlag, WindowHandler,
    WindowNumber, WindowNumberEnum, WindowPosition, WindowRef, base_media_find_sets,
    content_add_window_callback, content_connect, content_remove_window_callback,
    content_request_list_type, content_select, draw_string_multi_line, exit_game, get_string,
    get_string_bounding_box, get_string_height, gfx_fill_rect, maxdim, new_window, resize_window,
    screen_size, set_exit_game, set_game_mode, user_error, widget_dimensions,
};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::table::strings::{
    STR_CONTENT_DOWNLOAD_TITLE, STR_MISSING_GRAPHICS_ERROR, STR_MISSING_GRAPHICS_ERROR_QUIT,
    STR_MISSING_GRAPHICS_ERROR_TITLE, STR_MISSING_GRAPHICS_NO_QUIT,
    STR_MISSING_GRAPHICS_SET_CAPTION, STR_MISSING_GRAPHICS_SET_MESSAGE,
    STR_MISSING_GRAPHICS_YES_DOWNLOAD, STR_NULL, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_size, set_padding_rect,
    set_pip, set_resize, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_BAFD_NO, WID_BAFD_QUESTION, WID_BAFD_YES, WID_BB_BACKGROUND, WID_BEM_CAPTION,
    WID_BEM_MESSAGE, WID_BEM_QUIT, WID_NCDS_PROGRESS_BAR, WID_NCDS_PROGRESS_TEXT,
};
use std::cell::Cell;

/// Widgets for the background window to prevent smearing (`_background_widgets`).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const BACKGROUND_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_BLUE, WID_BB_BACKGROUND), set_resize(1, 1),
    end_container(),
];

/// Window description for the background window to prevent smearing (`_background_desc`).
pub(crate) static BACKGROUND_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_BOOTSTRAP,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::NoClose),
    BACKGROUND_WIDGETS,
);

/// `BootstrapBackground`: the background for the game.
#[derive(Debug)]
struct BootstrapBackground;

impl WindowHandler for BootstrapBackground {
    fn draw_widget(&self, _w: WindowRef, r: Rect, _widget: WidgetID) {
        gfx_fill_rect(r, Fill::Opaque(PixelColour { p: 4 }));
        gfx_fill_rect(r, Fill::Checker(PixelColour { p: 0 }));
    }
}

/// Nested widgets for the error window (`_nested_bootstrap_errmsg_widgets`).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BOOTSTRAP_ERRMSG_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_BEM_CAPTION), set_string_tip(STR_MISSING_GRAPHICS_ERROR_TITLE, STR_NULL),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BEM_MESSAGE), end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_BEM_QUIT), set_string_tip(STR_MISSING_GRAPHICS_ERROR_QUIT, STR_NULL), set_fill(1, 0),
    end_container(),
];

/// Window description for the error window (`_bootstrap_errmsg_desc`).
pub(crate) static BOOTSTRAP_ERRMSG_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_BOOTSTRAP,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Modal).set(WindowDefaultFlag::NoClose),
    NESTED_BOOTSTRAP_ERRMSG_WIDGETS,
);

/// `BootstrapErrorWindow`: the window for a failed bootstrap.
#[derive(Debug)]
struct BootstrapErrorWindow;

impl WindowHandler for BootstrapErrorWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        set_exit_game(true);
        w.base_close();
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_BEM_MESSAGE {
            let frametext = widget_dimensions().frametext;
            size.size = get_string_bounding_box(
                &get_string(STR_MISSING_GRAPHICS_ERROR, []),
                FontSize::FS_NORMAL,
            );
            size.size.width = size.size.width.wrapping_add(frametext.horizontal());
            size.size.height = size.size.height.wrapping_add(frametext.vertical());
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget == WID_BEM_MESSAGE {
            draw_string_multi_line(
                r.shrink(widget_dimensions().frametext),
                &get_string(STR_MISSING_GRAPHICS_ERROR, []),
                TextStyle {
                    align: StringAlignment::SA_CENTER,
                    ..TextStyle::DEFAULT
                },
            );
        }
    }

    fn on_click(&self, _w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if widget == WID_BEM_QUIT {
            set_exit_game(true);
        }
    }
}

/// Open [`BootstrapErrorWindow`].
fn open_bootstrap_error_window() {
    new_window(
        &BOOTSTRAP_ERRMSG_DESC,
        |_| BootstrapErrorWindow,
        |_, w| w.init_nested(WindowNumber::from_base(1)),
    );
}

/// Nested widgets for the download window (`_nested_bootstrap_download_status_window_widgets`).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BOOTSTRAP_DOWNLOAD_STATUS_WINDOW_WIDGETS: &[NWidgetPart] = &[
    nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_CONTENT_DOWNLOAD_TITLE, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_NCDS_PROGRESS_BAR), set_fill(1, 0),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_NCDS_PROGRESS_TEXT), set_fill(1, 0), set_minimal_size(350, 0),
        end_container(),
    end_container(),
];

/// Window description for the download window (`_bootstrap_download_status_window_desc`).
pub(crate) static BOOTSTRAP_DOWNLOAD_STATUS_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_NETWORK_STATUS_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Modal).set(WindowDefaultFlag::NoClose),
    NESTED_BOOTSTRAP_DOWNLOAD_STATUS_WINDOW_WIDGETS,
);

/// `BootstrapContentDownloadStatusWindow`: window for showing the download status of content.
struct BootstrapContentDownloadStatusWindow {
    base: BaseDownloadStatus,
}

/// Content callbacks for [`BootstrapContentDownloadStatusWindow`].
static BOOTSTRAP_DOWNLOAD_CALLBACKS: ContentWindowCallbacks = ContentWindowCallbacks {
    on_download_progress: BootstrapContentDownloadStatusWindow::on_download_progress,
    on_download_complete: BootstrapContentDownloadStatusWindow::on_download_complete,
    ..ContentWindowCallbacks::EMPTY
};

impl BootstrapContentDownloadStatusWindow {
    /// `BaseNetworkContentDownloadStatusWindow::OnDownloadProgress`.
    #[expect(unsafe_code, reason = "borrows the live content info from the client")]
    fn on_download_progress(w: WindowRef, ci: *const ContentInfo, bytes: i32) {
        // SAFETY: The content client passes a live `ContentInfo` for the duration of the callback.
        let ci = unsafe { &*ci };
        w.with_state(|this: &Self| {
            this.base.on_download_progress(w, ci, bytes);
        });
    }

    /// `BootstrapContentDownloadStatusWindow::OnDownloadComplete`.
    fn on_download_complete(w: WindowRef, _cid: ContentID) {
        // We have completed downloading. We can trigger finding the right set now.
        base_media_find_sets(BaseSetKind::GRAPHICS);

        // And continue going into the menu.
        set_game_mode(GameMode::GM_MENU);

        // _exit_game is used to break out of the outer video driver's MainLoop.
        set_exit_game(true);
        w.close(0);
    }
}

impl WindowHandler for BootstrapContentDownloadStatusWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        // If we are not set to exit the game, it means the bootstrap failed.
        if !exit_game() {
            open_bootstrap_error_window();
        }
        BaseDownloadStatus::close(w);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        BaseDownloadStatus::update_widget_size(widget, size);
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        self.base.draw_widget(r, widget);
    }
}

/// Open [`BootstrapContentDownloadStatusWindow`].
fn open_bootstrap_download_status_window() {
    new_window(
        &BOOTSTRAP_DOWNLOAD_STATUS_WINDOW_DESC,
        |_| BootstrapContentDownloadStatusWindow {
            base: BaseDownloadStatus::new(),
        },
        |this, w| {
            this.base.init(w, &BOOTSTRAP_DOWNLOAD_CALLBACKS);
        },
    );
}

/// The widgets for the query. It has no close box as that sprite does not exist yet
/// (`_bootstrap_query_widgets`).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const BOOTSTRAP_QUERY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_MISSING_GRAPHICS_SET_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BAFD_QUESTION), end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_BAFD_YES), set_string_tip(STR_MISSING_GRAPHICS_YES_DOWNLOAD, STR_NULL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_BAFD_NO), set_string_tip(STR_MISSING_GRAPHICS_NO_QUIT, STR_NULL),
    end_container(),
];

/// The window description for the query (`_bootstrap_query_desc`).
pub(crate) static BOOTSTRAP_QUERY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_CONFIRM_POPUP_QUERY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::NoClose),
    BOOTSTRAP_QUERY_WIDGETS,
);

/// `BootstrapAskForDownloadWindow`: the window for the query. It can't use the generic query
/// window as that uses sprites that don't exist yet.
struct BootstrapAskForDownloadWindow {
    /// The dimension of the button.
    button_size: Cell<Dimension>,
}

/// Content callbacks for [`BootstrapAskForDownloadWindow`].
static BOOTSTRAP_ASK_CALLBACKS: ContentWindowCallbacks = ContentWindowCallbacks {
    on_connect: BootstrapAskForDownloadWindow::on_connect,
    on_receive_content_info: BootstrapAskForDownloadWindow::on_receive_content_info,
    ..ContentWindowCallbacks::EMPTY
};

impl BootstrapAskForDownloadWindow {
    /// `BootstrapAskForDownloadWindow::OnConnect`.
    fn on_connect(_w: WindowRef, success: bool) {
        if !success {
            user_error(
                b"Failed to connect to content server. Please acquire a graphics set for OpenTTD. See section 1.4 of README.md.",
            );
        }

        // Once connected, request the metadata.
        content_request_list_type(ContentType::CONTENT_TYPE_BASE_GRAPHICS);
    }

    /// `BootstrapAskForDownloadWindow::OnReceiveContentInfo`.
    #[expect(unsafe_code, reason = "borrows the live content info from the client")]
    fn on_receive_content_info(w: WindowRef, ci: *const ContentInfo) {
        // SAFETY: The content client passes a live `ContentInfo` for the duration of the callback.
        let cid = unsafe { &*ci }.id();
        // And once the meta data is received, start downloading it.
        content_select(cid);
        open_bootstrap_download_status_window();
        w.close(0);
    }
}

impl WindowHandler for BootstrapAskForDownloadWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        content_remove_window_callback(w);
        w.base_close();
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let frametext = widget_dimensions().frametext;
        // We cache the button size. This is safe as no reinit can happen here.
        let mut button_size = self.button_size.get();
        if button_size.width == 0 {
            button_size = maxdim(
                get_string_bounding_box(
                    &get_string(STR_MISSING_GRAPHICS_YES_DOWNLOAD, []),
                    FontSize::FS_NORMAL,
                ),
                get_string_bounding_box(
                    &get_string(STR_MISSING_GRAPHICS_NO_QUIT, []),
                    FontSize::FS_NORMAL,
                ),
            );
            button_size.width = button_size.width.wrapping_add(frametext.horizontal());
            button_size.height = button_size.height.wrapping_add(frametext.vertical());
            self.button_size.set(button_size);
        }

        match widget {
            WID_BAFD_QUESTION => {
                // The question is twice as wide as the buttons, and determine the height based on the width.
                size.size.width = button_size.width * 2;
                let text_width = size.size.width.wrapping_sub(frametext.horizontal());
                size.size.height = get_string_height(
                    &get_string(STR_MISSING_GRAPHICS_SET_MESSAGE, []),
                    text_width.cast_signed(),
                    FontSize::FS_NORMAL,
                )
                .cast_unsigned()
                .wrapping_add(frametext.vertical());
            }

            WID_BAFD_YES | WID_BAFD_NO => {
                size.size = button_size;
            }

            _ => {}
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_BAFD_QUESTION {
            return;
        }

        draw_string_multi_line(
            r.shrink(widget_dimensions().frametext),
            &get_string(STR_MISSING_GRAPHICS_SET_MESSAGE, []),
            TextStyle {
                align: StringAlignment::SA_CENTER,
                ..TextStyle::DEFAULT
            },
        );
    }

    fn on_click(&self, _w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_BAFD_YES => {
                // We got permission to connect! Yay!
                content_connect();
            }

            WID_BAFD_NO => {
                set_exit_game(true);
            }

            _ => {}
        }
    }
}

/// Open [`BootstrapBackground`] and [`BootstrapAskForDownloadWindow`], called by
/// `HandleBootstrap` (`openttd/startup.rs`).
pub(crate) fn show_bootstrap_windows() {
    new_window(
        &BACKGROUND_DESC,
        |_| BootstrapBackground,
        |_, w| {
            w.init_nested(WindowNumber::from_base(0));
            w.reset_flag(WindowFlag::WhiteBorder);
            let (sw, sh) = screen_size();
            resize_window(w, sw, sh, true, true);
        },
    );
    new_window(
        &BOOTSTRAP_QUERY_DESC,
        |_| BootstrapAskForDownloadWindow {
            button_size: Cell::new(Dimension::default()),
        },
        |_, w| {
            w.init_nested(WindowNumber::from(
                WindowNumberEnum::WN_CONFIRM_POPUP_QUERY_BOOTSTRAP,
            ));
            content_add_window_callback(w, &BOOTSTRAP_ASK_CALLBACKS);
        },
    );
}
