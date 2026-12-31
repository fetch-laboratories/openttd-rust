/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The transparency GUI (`transparency_gui.cpp`).

use openttd_kernels::gfx_type::Colours;
use openttd_kernels::gui_api::{
    FrameFlag, FrameFlags, NWidgetPart, PAL_NONE, Point, Rect, RustWindowDesc, SPR_BUILD_X_ELRAIL,
    SPR_IMG_BRIDGE, SPR_IMG_COMPANY_LIST, SPR_IMG_INDUSTRY, SPR_IMG_PLANTTREES, SPR_IMG_SIGN,
    SPR_IMG_TOWN, SPR_IMG_TRAINLIST, SPR_IMG_TRANSMITTER, SPR_LOCK, TransparencyOption, WidgetID,
    WidgetType, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition,
    WindowRef, allocate_window_desc_front, ctrl_pressed, draw_frame_rect, draw_sprite,
    get_toolbar_aligned_window_position, gui_zoom, has_invisibility_bit, is_inside_bs,
    is_transparency_locked, is_transparency_set, mark_whole_screen_dirty, new_window,
    snd_click_beep, toggle_invisibility, toggle_transparency, toggle_transparency_lock,
    widget_dimensions,
};
use openttd_kernels::table::strings::{
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS, STR_TRANSPARENCY_CAPTION, STR_TRANSPARENT_BRIDGES_TOOLTIP,
    STR_TRANSPARENT_BUILDINGS_TOOLTIP, STR_TRANSPARENT_CATENARY_TOOLTIP,
    STR_TRANSPARENT_HOUSES_TOOLTIP, STR_TRANSPARENT_INDUSTRIES_TOOLTIP,
    STR_TRANSPARENT_INVISIBLE_TOOLTIP, STR_TRANSPARENT_SIGNS_TOOLTIP,
    STR_TRANSPARENT_STRUCTURES_TOOLTIP, STR_TRANSPARENT_TEXT_TOOLTIP,
    STR_TRANSPARENT_TREES_TOOLTIP,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_size, set_sprite_tip,
    set_string_tip, set_tool_tip, set_toolbar_minimal_size,
};
use openttd_kernels::widgets::{
    WID_TT_BEGIN, WID_TT_BRIDGES, WID_TT_BUILDINGS, WID_TT_BUTTONS, WID_TT_CATENARY, WID_TT_END,
    WID_TT_HOUSES, WID_TT_INDUSTRIES, WID_TT_SIGNS, WID_TT_STRUCTURES, WID_TT_TEXT, WID_TT_TREES,
};

/// The option that a button of the window stands for.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original casts the difference to its `uint8_t` enumeration"
)]
const fn option_of(widget: WidgetID) -> TransparencyOption {
    TransparencyOption::from_underlying((widget - WID_TT_BEGIN) as u8)
}

/// `TransparenciesWindow`.
struct TransparenciesWindow;

impl TransparenciesWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &TRANSPARENCY_DESC,
            |_| Self,
            |_, w| w.init_nested(window_number),
        )
    }
}

impl WindowHandler for TransparenciesWindow {
    fn on_paint(&self, w: WindowRef) {
        // Must be sure that the widgets show the transparency variable changes, also when we use
        // shortcuts.
        self.on_invalidate_data(w, 0, true);
        w.draw_widgets();
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_TT_SIGNS | WID_TT_TREES | WID_TT_HOUSES | WID_TT_INDUSTRIES | WID_TT_BUILDINGS
            | WID_TT_BRIDGES | WID_TT_STRUCTURES | WID_TT_CATENARY | WID_TT_TEXT => {
                if is_transparency_locked(option_of(widget)) {
                    let fullbevel = widget_dimensions().fullbevel;
                    let (x, y) = (
                        r.left + i32::from(fullbevel.left),
                        r.top + i32::from(fullbevel.top),
                    );
                    draw_sprite(SPR_LOCK, PAL_NONE, x, y, None, gui_zoom());
                }
            }
            WID_TT_BUTTONS => {
                let fr = r.shrink(widget_dimensions().framerect);
                for i in WID_TT_BEGIN..WID_TT_END {
                    if i == WID_TT_TEXT {
                        continue; // Loading and cost/income text has no invisibility button.
                    }

                    let rect = w.core_widget(i).get_current_rect();
                    let wr = rect.shrink(widget_dimensions().fullbevel);
                    let flags = if has_invisibility_bit(option_of(i)) {
                        FrameFlags::from_element(FrameFlag::Lowered)
                    } else {
                        FrameFlags::EMPTY
                    };
                    draw_frame_rect(
                        wr.with_y(fr.top, fr.bottom),
                        Colours::COLOUR_PALE_GREEN,
                        flags,
                    );
                }
            }
            _ => {}
        }
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "`IsInsideBS` takes `size_t`, as the original passes its `int`s"
    )]
    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        if (WID_TT_BEGIN..WID_TT_END).contains(&widget) {
            if ctrl_pressed() {
                // toggle the bit of the transparencies lock variable
                toggle_transparency_lock(option_of(widget));
                w.set_dirty();
            } else {
                // toggle the bit of the transparencies variable and play a sound
                toggle_transparency(option_of(widget));
                snd_click_beep();
                mark_whole_screen_dirty();
            }
        } else if widget == WID_TT_BUTTONS {
            let clicked = (WID_TT_BEGIN..WID_TT_END).find(|&i| {
                let nwid = w.core_widget(i);
                is_inside_bs(
                    pt.x as usize,
                    nwid.pos_x() as usize,
                    nwid.current_x() as usize,
                )
            });
            let Some(i) = clicked.filter(|&i| i != WID_TT_TEXT) else {
                return;
            };

            toggle_invisibility(option_of(i));
            snd_click_beep();

            // Redraw whole screen only if transparency is set
            if is_transparency_set(option_of(i)) {
                mark_whole_screen_dirty();
            } else {
                w.set_widget_dirty(WID_TT_BUTTONS);
            }
        }
    }

    fn on_initial_position(
        &self,
        w: WindowRef,
        sm_width: i16,
        sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        let mut pt = get_toolbar_aligned_window_position(sm_width.into());
        let buttons = w.core_widget(WID_TT_BUTTONS).get_current_rect();
        pt.y += 2 * (i32::from(sm_height) - buttons.height());
        pt
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        for i in WID_TT_BEGIN..WID_TT_END {
            w.set_widget_lowered_state(i, is_transparency_set(option_of(i)));
        }
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TRANSPARENCY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_TRANSPARENCY_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_SIGNS), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_SIGN, STR_TRANSPARENT_SIGNS_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_TREES), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_PLANTTREES, STR_TRANSPARENT_TREES_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_HOUSES), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_TOWN, STR_TRANSPARENT_HOUSES_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_INDUSTRIES), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_INDUSTRY, STR_TRANSPARENT_INDUSTRIES_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_BUILDINGS), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_COMPANY_LIST, STR_TRANSPARENT_BUILDINGS_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_BRIDGES), set_toolbar_minimal_size(2), set_fill(0, 1), set_sprite_tip(SPR_IMG_BRIDGE, STR_TRANSPARENT_BRIDGES_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_STRUCTURES), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_TRANSMITTER, STR_TRANSPARENT_STRUCTURES_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_CATENARY), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_BUILD_X_ELRAIL, STR_TRANSPARENT_CATENARY_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_TEXT), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_TRAINLIST, STR_TRANSPARENT_TEXT_TOOLTIP),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_fill(1, 1), end_container(),
    end_container(),
    // Panel with 'invisibility' buttons.
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_TT_BUTTONS), set_minimal_size(219, 13), set_tool_tip(STR_TRANSPARENT_INVISIBLE_TOOLTIP),
    end_container(),
];

/// `_transparency_desc`.
pub(crate) static TRANSPARENCY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "toolbar_transparency",
    (0, 0),
    WindowClass::WC_TRANSPARENCY_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_TRANSPARENCY_WIDGETS,
);

/// `ShowTransparencyToolbar`: show the transparency toolbar.
pub(crate) fn show_transparency_toolbar() {
    let number = WindowNumber::from_base(0);
    allocate_window_desc_front(&TRANSPARENCY_DESC, number, TransparenciesWindow::open);
}
