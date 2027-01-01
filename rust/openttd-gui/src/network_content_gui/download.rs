/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Content download status windows (`BaseNetworkContentDownloadStatusWindow` and
//! `NetworkContentDownloadStatusWindow` in `network/network_content_gui.cpp`).

use crate::rail_gui::pip;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment};
use openttd_kernels::gui_api::{
    BaseSetKind, ContentID, ContentInfo, ContentType, ContentTypes, ContentWindowCallbacks,
    FrameFlag, FrameFlags, NWidgetPart, Point, Rect, RustWindowDesc, TarScannerMode,
    TarScannerModes, TextStyle, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowCell,
    WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowNumberEnum, WindowPosition, WindowRef, base_media_find_sets, centre_bounds,
    close_window_by_id, content_add_window_callback, content_cancel,
    content_download_selected_content_with, content_remove_window_callback, draw_frame_rect,
    draw_string, draw_string_multi_line, find_window_by_id, get_height, get_param_max_digits,
    get_string, get_string_bounding_box, invalidate_window_data, new_window,
    request_newgrf_scan_default, rescan_ai, rescan_game, rescan_scenarios, set_window_dirty,
    tar_scanner_do_scan, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::table::strings::{
    STR_BUTTON_CANCEL, STR_BUTTON_OK, STR_CONTENT_DOWNLOAD_COMPLETE, STR_CONTENT_DOWNLOAD_FILE,
    STR_CONTENT_DOWNLOAD_INITIALISE, STR_CONTENT_DOWNLOAD_PROGRESS_SIZE,
    STR_CONTENT_DOWNLOAD_TITLE, STR_NULL, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_size, set_padding_rect,
    set_pip, set_string_tip,
};
use openttd_kernels::widgets::{WID_NCDS_CANCELOK, WID_NCDS_PROGRESS_BAR, WID_NCDS_PROGRESS_TEXT};
use std::cell::Cell;

/// `BaseNetworkContentDownloadStatusWindow`: shared state and behaviour of the download status
/// windows (`NetworkContentDownloadStatusWindow` and `BootstrapContentDownloadStatusWindow`).
#[derive(Debug)]
pub(crate) struct BaseDownloadStatus {
    /// Number of bytes to download.
    total_bytes: Cell<u32>,
    /// Number of bytes downloaded.
    downloaded_bytes: Cell<u32>,
    /// Number of files to download.
    total_files: Cell<u32>,
    /// Number of files downloaded.
    downloaded_files: Cell<u32>,
    /// The current ID of the downloaded file.
    cur_id: Cell<ContentID>,
    /// The current name of the downloaded file.
    name: WindowCell<Vec<u8>>,
    /// True while `BaseDownloadStatus::init` is running (mirrors C++ base-constructor dispatch
    /// before derived construction and `InitNested` finish).
    constructing: Cell<bool>,
}

impl BaseDownloadStatus {
    /// Default-initialized state, matching `BaseNetworkContentDownloadStatusWindow` member defaults.
    pub(crate) fn new() -> Self {
        Self {
            total_bytes: Cell::new(0),
            downloaded_bytes: Cell::new(0),
            total_files: Cell::new(0),
            downloaded_files: Cell::new(0),
            cur_id: Cell::new(ContentID::INVALID_CONTENT_ID),
            name: WindowCell::new(Vec::new()),
            constructing: Cell::new(false),
        }
    }

    /// Whether `BaseDownloadStatus::init` is still constructing the base window.
    pub(crate) fn is_constructing(&self) -> bool {
        self.constructing.get()
    }

    /// Constructor body of `BaseNetworkContentDownloadStatusWindow`: registers callbacks, starts
    /// downloading selected content (publishing totals before HTTP/TCP dispatch), and finishes
    /// nested widget initialization.
    pub(crate) fn init(&self, w: WindowRef, callbacks: &'static ContentWindowCallbacks) {
        self.constructing.set(true);
        content_add_window_callback(w, callbacks);
        content_download_selected_content_with(false, |total_files, total_bytes| {
            self.total_files.set(total_files);
            self.total_bytes.set(total_bytes);
        });

        w.init_nested(WindowNumber::from(
            WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_CONTENT_DOWNLOAD,
        ));
        self.constructing.set(false);
    }

    /// `BaseNetworkContentDownloadStatusWindow::Close`.
    pub(crate) fn close(w: WindowRef) {
        content_remove_window_callback(w);
        w.base_close();
    }

    /// `BaseNetworkContentDownloadStatusWindow::UpdateWidgetSize`.
    pub(crate) fn update_widget_size(widget: WidgetID, size: &mut WidgetSize) {
        let scaled = widget_dimensions();
        match widget {
            WID_NCDS_PROGRESS_BAR => {
                let max_value = Integer(get_param_max_digits(8, FontSize::FS_NORMAL));
                let text = get_string(
                    STR_CONTENT_DOWNLOAD_PROGRESS_SIZE,
                    [max_value, max_value, max_value],
                );
                size.size = get_string_bounding_box(&text, FontSize::FS_NORMAL);
                // We need some spacing for the 'border' (original swaps horizontal and vertical).
                size.size.height = size.size.height.wrapping_add(scaled.frametext.horizontal());
                size.size.width = size.size.width.wrapping_add(scaled.frametext.vertical());
            }

            WID_NCDS_PROGRESS_TEXT => {
                size.size.height = get_height(FontSize::FS_NORMAL).cast_unsigned() * 2
                    + scaled.vsep_normal.cast_unsigned();
            }

            _ => {}
        }
    }

    /// `BaseNetworkContentDownloadStatusWindow::DrawWidget`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "progress bar width fits in the widget's i32 width"
    )]
    pub(crate) fn draw_widget(&self, r: Rect, widget: WidgetID) {
        match widget {
            WID_NCDS_PROGRESS_BAR => {
                // Draw the % complete with a bar and a text.
                draw_frame_rect(
                    r,
                    Colours::COLOUR_GREY,
                    FrameFlags::from_element(FrameFlag::BorderOnly).set(FrameFlag::Lowered),
                );
                let ir = r.shrink(widget_dimensions().bevel);
                let downloaded = self.downloaded_bytes.get();
                let total = self.total_bytes.get();
                let bar_width = (u64::from(ir.width().cast_unsigned()) * u64::from(downloaded)
                    / u64::from(total)) as i32;
                draw_frame_rect(
                    ir.with_width(bar_width, current_text_dir() == TextDirection::TD_RTL),
                    Colours::COLOUR_MAUVE,
                    FrameFlags::EMPTY,
                );
                let percent = (i64::from(downloaded) * 100 / i64::from(total)).cast_unsigned();
                let text = get_string(
                    STR_CONTENT_DOWNLOAD_PROGRESS_SIZE,
                    [
                        Integer(u64::from(downloaded)),
                        Integer(u64::from(total)),
                        Integer(percent),
                    ],
                );
                draw_string(
                    ir.left,
                    ir.right,
                    centre_bounds(ir.top, ir.bottom, get_height(FontSize::FS_NORMAL)),
                    &text,
                    TextStyle {
                        align: StringAlignment::SA_HOR_CENTER,
                        ..TextStyle::DEFAULT
                    },
                );
            }

            WID_NCDS_PROGRESS_TEXT => {
                let style = TextStyle {
                    align: StringAlignment::SA_CENTER,
                    ..TextStyle::DEFAULT
                };
                if self.downloaded_bytes.get() == self.total_bytes.get() {
                    draw_string_multi_line(
                        r,
                        &get_string(STR_CONTENT_DOWNLOAD_COMPLETE, []),
                        style,
                    );
                } else {
                    let text = self.name.with(|name| {
                        (!name.is_empty()).then(|| {
                            get_string(
                                STR_CONTENT_DOWNLOAD_FILE,
                                [
                                    String(name),
                                    Integer(u64::from(self.downloaded_files.get())),
                                    Integer(u64::from(self.total_files.get())),
                                ],
                            )
                        })
                    });
                    if let Some(text) = text {
                        draw_string_multi_line(r, &text, style);
                    } else {
                        draw_string_multi_line(
                            r,
                            &get_string(STR_CONTENT_DOWNLOAD_INITIALISE, []),
                            style,
                        );
                    }
                }
            }

            _ => {}
        }
    }

    /// `BaseNetworkContentDownloadStatusWindow::OnDownloadProgress`.
    pub(crate) fn on_download_progress(&self, w: WindowRef, ci: &ContentInfo, bytes: i32) {
        if ci.id() != self.cur_id.get() {
            self.name.with_mut(|name| {
                name.clear();
                name.extend_from_slice(ci.filename.as_slice());
            });
            self.cur_id.set(ci.id());
            self.downloaded_files
                .set(self.downloaded_files.get().wrapping_add(1));
        }

        // A negative value means we are resetting; for example, when retrying or using a fallback.
        if bytes < 0 {
            self.downloaded_bytes.set(0);
        } else {
            self.downloaded_bytes.set(
                self.downloaded_bytes
                    .get()
                    .wrapping_add(bytes.cast_unsigned()),
            );
        }

        w.set_dirty();
    }

    /// Bytes downloaded so far.
    pub(crate) fn downloaded_bytes(&self) -> u32 {
        self.downloaded_bytes.get()
    }

    /// Total bytes to download.
    pub(crate) fn total_bytes(&self) -> u32 {
        self.total_bytes.get()
    }
}

/// Nested widgets for the download window (`_nested_network_content_download_status_window_widgets`).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_NETWORK_CONTENT_DOWNLOAD_STATUS_WINDOW_WIDGETS: &[NWidgetPart] = &[
    nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_CONTENT_DOWNLOAD_TITLE, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_NCDS_PROGRESS_BAR), set_fill(1, 0),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_NCDS_PROGRESS_TEXT), set_fill(1, 0), set_minimal_size(350, 0),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCDS_CANCELOK), set_string_tip(STR_BUTTON_CANCEL, STR_NULL), set_fill(1, 0),
        end_container(),
    end_container(),
];

/// Window description for the download window (`_network_content_download_status_window_desc`).
pub(crate) static NETWORK_CONTENT_DOWNLOAD_STATUS_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_NETWORK_STATUS_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Modal),
    NESTED_NETWORK_CONTENT_DOWNLOAD_STATUS_WINDOW_WIDGETS,
);

/// `NetworkContentDownloadStatusWindow`: window for showing the download status of content.
struct NetworkContentDownloadStatusWindow {
    base: BaseDownloadStatus,
    /// Types we received so we can update their cache.
    received_types: Cell<ContentTypes>,
}

/// Content callbacks for [`NetworkContentDownloadStatusWindow`].
static DOWNLOAD_STATUS_CALLBACKS: ContentWindowCallbacks = ContentWindowCallbacks {
    on_download_progress: NetworkContentDownloadStatusWindow::on_download_progress,
    ..ContentWindowCallbacks::EMPTY
};

impl NetworkContentDownloadStatusWindow {
    /// `NetworkContentDownloadStatusWindow::OnDownloadProgress`.
    #[expect(unsafe_code, reason = "borrows the live content info from the client")]
    fn on_download_progress(w: WindowRef, ci: *const ContentInfo, bytes: i32) {
        // SAFETY: The content client passes a live `ContentInfo` for the duration of the callback.
        let ci = unsafe { &*ci };
        w.with_state(|this: &Self| {
            this.base.on_download_progress(w, ci, bytes);
            if this.base.is_constructing() {
                return;
            }
            this.received_types
                .set(this.received_types.get().set(ci.r#type()));

            // When downloading is finished change cancel in ok.
            if this.base.downloaded_bytes() == this.base.total_bytes() {
                w.core_widget(WID_NCDS_CANCELOK).set_string(STR_BUTTON_OK);
            }
        });
    }
}

impl WindowHandler for NetworkContentDownloadStatusWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        let received_types = self.received_types.get();

        let mut modes = TarScannerModes::EMPTY;
        for ctype in received_types.iter() {
            match ctype {
                // AI::Rescan, Game::Rescan and ScanNewGRFFiles call the scanner themselves.
                ContentType::CONTENT_TYPE_BASE_GRAPHICS
                | ContentType::CONTENT_TYPE_BASE_SOUNDS
                | ContentType::CONTENT_TYPE_BASE_MUSIC => {
                    modes = modes.set(TarScannerMode::Baseset);
                }
                ContentType::CONTENT_TYPE_SCENARIO | ContentType::CONTENT_TYPE_HEIGHTMAP => {
                    modes = modes.set(TarScannerMode::Scenario);
                }
                _ => {}
            }
        }

        tar_scanner_do_scan(modes);

        // Tell all the backends about what we've downloaded.
        for ctype in received_types.iter() {
            match ctype {
                ContentType::CONTENT_TYPE_AI | ContentType::CONTENT_TYPE_AI_LIBRARY => {
                    rescan_ai();
                }

                ContentType::CONTENT_TYPE_GAME | ContentType::CONTENT_TYPE_GAME_LIBRARY => {
                    rescan_game();
                }

                ContentType::CONTENT_TYPE_BASE_GRAPHICS => {
                    base_media_find_sets(BaseSetKind::GRAPHICS);
                    set_window_dirty(
                        WindowClass::WC_GAME_OPTIONS,
                        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_GAME_OPTIONS),
                    );
                }

                ContentType::CONTENT_TYPE_BASE_SOUNDS => {
                    base_media_find_sets(BaseSetKind::SOUNDS);
                    set_window_dirty(
                        WindowClass::WC_GAME_OPTIONS,
                        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_GAME_OPTIONS),
                    );
                }

                ContentType::CONTENT_TYPE_BASE_MUSIC => {
                    base_media_find_sets(BaseSetKind::MUSIC);
                    set_window_dirty(
                        WindowClass::WC_GAME_OPTIONS,
                        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_GAME_OPTIONS),
                    );
                }

                ContentType::CONTENT_TYPE_NEWGRF => {
                    request_newgrf_scan_default();
                }

                ContentType::CONTENT_TYPE_SCENARIO | ContentType::CONTENT_TYPE_HEIGHTMAP => {
                    rescan_scenarios();
                    invalidate_window_data(
                        WindowClass::WC_SAVELOAD,
                        WindowNumber::from_base(0),
                        0,
                        false,
                    );
                }

                _ => {}
            }
        }

        // Always invalidate the download window; tell it we are going to be gone.
        invalidate_window_data(
            WindowClass::WC_NETWORK_WINDOW,
            WindowNumber::from(WindowNumberEnum::WN_NETWORK_WINDOW_CONTENT_LIST),
            2,
            false,
        );

        BaseDownloadStatus::close(w);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        BaseDownloadStatus::update_widget_size(widget, size);
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        self.base.draw_widget(r, widget);
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if widget == WID_NCDS_CANCELOK {
            if self.base.downloaded_bytes() == self.base.total_bytes() {
                // If downloading succeeded, close the online content window. This will close
                // the current window as well.
                close_window_by_id(
                    WindowClass::WC_NETWORK_WINDOW,
                    WindowNumber::from(WindowNumberEnum::WN_NETWORK_WINDOW_CONTENT_LIST),
                    true,
                    0,
                );
            } else {
                content_cancel();
                w.close(0);
            }
        }
    }
}

/// Open a new [`NetworkContentDownloadStatusWindow`].
pub(crate) fn open_download_status_window() {
    new_window(
        &NETWORK_CONTENT_DOWNLOAD_STATUS_WINDOW_DESC,
        |_| NetworkContentDownloadStatusWindow {
            base: BaseDownloadStatus::new(),
            received_types: Cell::new(ContentTypes::EMPTY),
        },
        |this, w| {
            this.base.init(w, &DOWNLOAD_STATUS_CALLBACKS);
            w.set_parent(find_window_by_id(
                WindowClass::WC_NETWORK_WINDOW,
                WindowNumber::from(WindowNumberEnum::WN_NETWORK_WINDOW_CONTENT_LIST),
            ));
        },
    );
}
