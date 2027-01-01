/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `SavePresetWindow` (`newgrf_gui.cpp`): modal dialog to save a `NewGRF` preset under a new or
//! existing name.

use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    Fill, NWidgetPart, PC_BLACK, PC_DARK_BLUE, Point, QueryString, Rect, RustWindowDesc, TextStyle,
    WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlag, WindowDefaultFlags,
    WindowHandler, WindowNumber, WindowNumberEnum, WindowPosition, WindowRef, clamp_u,
    close_window_by_class, draw_string, find_window_by_id, get_grf_preset_list, get_height,
    get_string_bounding_box, gfx_fill_rect, new_window, widget_dimensions,
};
use openttd_kernels::table::strings::{
    STR_SAVE_PRESET_CAPTION, STR_SAVE_PRESET_EDITBOX_TOOLTIP, STR_SAVE_PRESET_LIST_TOOLTIP,
    STR_SAVE_PRESET_SAVE, STR_SAVE_PRESET_SAVE_TOOLTIP, STR_SAVE_PRESET_TITLE,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_padding, set_resize,
    set_scrollbar, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_SVP_EDITBOX, WID_SVP_PRESET_LIST, WID_SVP_SAVE, WID_SVP_SCROLLBAR,
};
use std::cell::Cell;

/// `_nested_save_preset_widgets`: widget parts of the save preset window.
#[rustfmt::skip]
const NESTED_SAVE_PRESET_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_SAVE_PRESET_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_GREY, WID_SVP_PRESET_LIST), set_padding(2, 1, 2, 2),
                    set_tool_tip(STR_SAVE_PRESET_LIST_TOOLTIP), set_resize(1, 10), set_scrollbar(WID_SVP_SCROLLBAR), end_container(),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_SVP_SCROLLBAR),
        end_container(),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_SVP_EDITBOX), set_padding(2, 2, 2, 2), set_fill(1, 0), set_resize(1, 0),
                set_string_tip(STR_SAVE_PRESET_TITLE, STR_SAVE_PRESET_EDITBOX_TOOLTIP),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SVP_SAVE), set_string_tip(STR_SAVE_PRESET_SAVE, STR_SAVE_PRESET_SAVE_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_save_preset_desc`: window description of the preset save window.
pub(crate) static SAVE_PRESET_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "save_preset",
    (140, 110),
    WindowClass::WC_SAVE_PRESET,
    WindowClass::WC_GAME_OPTIONS,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Modal),
    NESTED_SAVE_PRESET_WIDGETS,
);

/// `SavePresetWindow`: class for the save preset window.
struct SavePresetWindow {
    /// Edit box of the save preset.
    presetname_editbox: QueryString,
    /// Available presets.
    presets: Vec<Vec<u8>>,
    /// Selected entry in the preset list, or `-1` if none selected.
    selected: Cell<i32>,
}

impl SavePresetWindow {
    fn open(initial_text: &[u8]) {
        let mut presets = Vec::new();
        get_grf_preset_list(|name| presets.push(name.to_vec()));
        let selected = if initial_text.is_empty() {
            -1
        } else {
            presets
                .iter()
                .position(|name| name.as_slice() == initial_text)
                .map_or(-1, |idx| i32::try_from(idx).unwrap_or(i32::MAX))
        };

        let _ = new_window(
            &SAVE_PRESET_DESC,
            |_| Self {
                presetname_editbox: QueryString::new(32, usize::from(u16::MAX)),
                presets,
                selected: Cell::new(selected),
            },
            |this, w| {
                w.set_query_string(WID_SVP_EDITBOX, |this: &Self| &this.presetname_editbox);
                this.presetname_editbox.set_ok_button(WID_SVP_SAVE);

                w.create_nested_tree();
                w.finish_init_nested(WindowNumber::from_base(0));

                w.scrollbar(WID_SVP_SCROLLBAR).set_count(this.presets.len());
                w.set_focused_widget(WID_SVP_EDITBOX);
                this.presetname_editbox.assign(initial_text);
            },
        );
    }
}

impl WindowHandler for SavePresetWindow {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "ClampU takes (uint)this->presets.size()"
    )]
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        if widget == WID_SVP_PRESET_LIST {
            let line_height = get_height(FontSize::FS_NORMAL).cast_unsigned();
            size.fill.height = line_height;
            size.resize.height = line_height;
            for preset in &self.presets {
                let d = get_string_bounding_box(preset, FontSize::FS_NORMAL);
                size.size.width = size.size.width.max(d.width.wrapping_add(padding.width));
            }
            size.size.height = clamp_u(self.presets.len() as u32, 5, 20)
                .wrapping_mul(line_height)
                .wrapping_add(padding.height);
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_SVP_PRESET_LIST {
            return;
        }
        let dims = widget_dimensions();
        let br = r.shrink(dims.bevel);
        gfx_fill_rect(br, Fill::Opaque(PC_BLACK));

        let step_height = w.core_widget(WID_SVP_PRESET_LIST).resize_y();
        let offset_y = (step_height.wrapping_sub(get_height(FontSize::FS_NORMAL).cast_unsigned())
            / 2)
        .cast_signed();
        let mut tr = r.shrink(dims.framerect);

        let vscroll = w.scrollbar(WID_SVP_SCROLLBAR);
        let range = vscroll.visible_range(self.presets.len());
        let selected = self.selected.get();
        for (offset, preset) in self.presets[range.clone()].iter().enumerate() {
            let row = i32::try_from(range.start + offset).unwrap_or(i32::MAX);
            let is_selected = row == selected;
            if is_selected {
                gfx_fill_rect(
                    Rect {
                        left: br.left,
                        top: tr.top,
                        right: br.right,
                        bottom: tr.top.wrapping_add_unsigned(step_height).wrapping_sub(1),
                    },
                    Fill::Opaque(PC_DARK_BLUE),
                );
            }

            let _ = draw_string(
                tr.left,
                tr.right,
                tr.top.wrapping_add(offset_y),
                preset,
                TextStyle {
                    colour: if is_selected {
                        TextColour::TC_WHITE
                    } else {
                        TextColour::TC_SILVER
                    },
                    align: StringAlignment::SA_LEFT,
                    underline: false,
                    fontsize: FontSize::FS_NORMAL,
                },
            );
            tr.top = tr.top.wrapping_add_unsigned(step_height);
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_SVP_PRESET_LIST => {
                let place = w.scrollbar(WID_SVP_SCROLLBAR).scrolled_item(
                    self.presets.len(),
                    pt.y,
                    w,
                    WID_SVP_PRESET_LIST,
                    0,
                    -1,
                );
                if let Some(place) = place {
                    self.selected.set(i32::try_from(place).unwrap_or(i32::MAX));
                    self.presetname_editbox.assign(&self.presets[place]);
                    w.set_widget_dirty(WID_SVP_PRESET_LIST);
                    w.set_widget_dirty(WID_SVP_EDITBOX);
                }
            }

            WID_SVP_SAVE => {
                if let Some(target) = find_window_by_id(
                    WindowClass::WC_GAME_OPTIONS,
                    WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE),
                ) {
                    let text = self.presetname_editbox.text();
                    if !text.is_empty() {
                        target.on_query_text_finished(Some(&text));
                    }
                }
                w.close(0);
            }

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_SVP_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_SVP_PRESET_LIST,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }
}

/// `ShowSavePresetWindow`: open the window for saving a preset.
pub(crate) fn show_save_preset_window(initial_text: &[u8]) {
    close_window_by_class(WindowClass::WC_SAVE_PRESET, 0);
    SavePresetWindow::open(initial_text);
}
