/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ScanProgressWindow` (`newgrf_gui.cpp`): modal progress window shown while scanning `NewGRF`
//! files.

use crate::rail_gui::pip;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    FrameFlag, FrameFlags, NWidgetPart, Rect, RustWindowDesc, TextStyle, WidgetDimensions,
    WidgetID, WidgetSize, WidgetType, WindowCell, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, centre_bounds, draw_frame_rect, draw_string,
    find_window_by_class, get_height, get_param_max_digits, get_param_max_value, get_string,
    get_string_bounding_box, new_window, settings_client, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::strings_type::StringParameterData;
use openttd_kernels::table::strings::{
    STR_GENERATION_PROGRESS, STR_NEWGRF_SCAN_CAPTION, STR_NEWGRF_SCAN_MESSAGE,
    STR_NEWGRF_SCAN_STATUS, STR_NULL, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_size, set_padding_rect,
    set_pip, set_string_tip,
};
use openttd_kernels::widgets::{WID_SP_PROGRESS_BAR, WID_SP_PROGRESS_TEXT};
use std::cell::Cell;

/// `_nested_scan_progress_widgets`: widgets for the progress window.
#[rustfmt::skip]
const NESTED_SCAN_PROGRESS_WIDGETS: &[NWidgetPart] = &[
    nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_NEWGRF_SCAN_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup),
            nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_NEWGRF_SCAN_MESSAGE, STR_NULL), set_fill(1, 0),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_SP_PROGRESS_BAR), set_fill(1, 0),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_SP_PROGRESS_TEXT), set_fill(1, 0), set_minimal_size(400, 0),
        end_container(),
    end_container(),
];

/// `_scan_progress_desc`: description of the widgets and other settings of the window.
pub(crate) static SCAN_PROGRESS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_MODAL_PROGRESS,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SCAN_PROGRESS_WIDGETS,
);

/// `ScanProgressWindow`: window for showing the progress of `NewGRF` scanning.
struct ScanProgressWindow {
    /// The name of the last 'seen' `NewGRF`.
    last_name: WindowCell<Vec<u8>>,
    /// The number of `NewGRF`s that we have seen.
    scanned: Cell<i32>,
}

impl ScanProgressWindow {
    fn open() -> WindowRef {
        new_window(
            &SCAN_PROGRESS_DESC,
            |_| Self {
                last_name: WindowCell::new(Vec::new()),
                scanned: Cell::new(0),
            },
            |_, w| {
                w.init_nested(WindowNumber::from_base(1));
            },
        )
    }

    /// `UpdateNewGRFScanStatus`: update the `NewGRF` scan status.
    fn update_status(&self, w: WindowRef, num: u32, name: Vec<u8>) {
        self.last_name.with_mut(|last| *last = name);
        self.scanned.set(num.cast_signed());
        let gui = &settings_client().gui;
        if num > gui.last_newgrf_count.get() {
            gui.last_newgrf_count.set(num);
        }
        w.set_dirty();
    }
}

impl WindowHandler for ScanProgressWindow {
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        match widget {
            WID_SP_PROGRESS_BAR => {
                let text = get_string(
                    STR_GENERATION_PROGRESS,
                    [StringParameterData::Integer(get_param_max_value(
                        100,
                        0,
                        FontSize::FS_NORMAL,
                    ))],
                );
                let mut d = get_string_bounding_box(&text, FontSize::FS_NORMAL);
                // We need some spacing for the 'border' (the original swaps horizontal/vertical).
                let frametext = widget_dimensions().frametext;
                d.height = d.height.wrapping_add(frametext.horizontal());
                d.width = d.width.wrapping_add(frametext.vertical());
                size.size = d;
            }

            WID_SP_PROGRESS_TEXT => {
                let max_digits = get_param_max_digits(4, FontSize::FS_NORMAL);
                // We really don't know the width. We could determine it by scanning the NewGRFs,
                // but this is the status window for scanning them...
                let text = get_string(
                    STR_NEWGRF_SCAN_STATUS,
                    [
                        StringParameterData::Integer(max_digits),
                        StringParameterData::Integer(max_digits),
                    ],
                );
                let width = get_string_bounding_box(&text, FontSize::FS_NORMAL)
                    .width
                    .wrapping_add(padding.width);
                size.size.width = size.size.width.max(width);
                size.size.height = get_height(FontSize::FS_NORMAL)
                    .cast_unsigned()
                    .wrapping_mul(2)
                    .wrapping_add(widget_dimensions().vsep_normal.cast_unsigned());
            }

            _ => {}
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_SP_PROGRESS_BAR => {
                // Draw the % complete with a bar and a text
                draw_frame_rect(
                    r,
                    Colours::COLOUR_GREY,
                    FrameFlags::from_element(FrameFlag::BorderOnly).set(FrameFlag::Lowered),
                );
                let ir = r.shrink(widget_dimensions().bevel);
                let last_count = settings_client().gui.last_newgrf_count.get();
                let percent =
                    self.scanned.get().cast_unsigned().wrapping_mul(100) / last_count.max(1);
                let bar_width = ir.width().cast_unsigned().wrapping_mul(percent) / 100;
                draw_frame_rect(
                    ir.with_width(
                        bar_width.cast_signed(),
                        current_text_dir() == TextDirection::TD_RTL,
                    ),
                    Colours::COLOUR_MAUVE,
                    FrameFlags::EMPTY,
                );
                let _ = draw_string(
                    ir.left,
                    ir.right,
                    centre_bounds(ir.top, ir.bottom, get_height(FontSize::FS_NORMAL)),
                    &get_string(
                        STR_GENERATION_PROGRESS,
                        [StringParameterData::Integer(u64::from(percent))],
                    ),
                    TextStyle {
                        colour: TextColour::TC_FROMSTRING,
                        align: StringAlignment::SA_HOR_CENTER,
                        underline: false,
                        fontsize: FontSize::FS_NORMAL,
                    },
                );
            }

            WID_SP_PROGRESS_TEXT => {
                let status = get_string(
                    STR_NEWGRF_SCAN_STATUS,
                    [
                        StringParameterData::Integer(i64::from(self.scanned.get()).cast_unsigned()),
                        StringParameterData::Integer(u64::from(
                            settings_client().gui.last_newgrf_count.get(),
                        )),
                    ],
                );
                let _ = draw_string(
                    r.left,
                    r.right,
                    r.top,
                    &status,
                    TextStyle {
                        colour: TextColour::TC_FROMSTRING,
                        align: StringAlignment::SA_HOR_CENTER,
                        underline: false,
                        fontsize: FontSize::FS_NORMAL,
                    },
                );

                let second_y = r
                    .top
                    .wrapping_add(get_height(FontSize::FS_NORMAL))
                    .wrapping_add(widget_dimensions().vsep_normal);
                self.last_name.with(|name| {
                    let _ = draw_string(
                        r.left,
                        r.right,
                        second_y,
                        name,
                        TextStyle {
                            colour: TextColour::TC_BLACK,
                            align: StringAlignment::SA_HOR_CENTER,
                            underline: false,
                            fontsize: FontSize::FS_NORMAL,
                        },
                    );
                });
            }

            _ => {}
        }
    }
}

/// `UpdateNewGRFScanStatus`: update the `NewGRF` scan status.
pub(crate) fn update_newgrf_scan_status(num: u32, name: Vec<u8>) {
    let w = find_window_by_class(WindowClass::WC_MODAL_PROGRESS)
        .filter(|w| w.with_state(|_: &ScanProgressWindow| ()).is_some())
        .unwrap_or_else(ScanProgressWindow::open);
    let _ = w.with_state(|this: &ScanProgressWindow| this.update_status(w, num, name));
}
