/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `NewGRFParametersWindow` (`newgrf_gui.cpp`): window for setting the parameters of a `NewGRF`.
//!
//! The window holds the address of a `GRFConfig` kept alive by its opener (`NewGRFWindow` closes
//! `WC_GRF_PARAMETERS` before freeing or replacing the selected config; the game options window
//! closes it on exit/change).

use super::GrfConfigRef;
use crate::dropdown::{DropDownButton as DropDownAnchor, show_drop_down_list_at};
use crate::misc_gui::show_query_string;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    ArrowButtons, ArrowWidgetValues, BoolButton, Dimension, DropDownButton, DropDownList,
    DropDownOptions, GRFConfig, GRFParameterInfo, GRFParameterType, NWidgetPart, Point,
    QueryStringFlags, Rect, RectPadding, RustWindowDesc, SZSP_HORIZONTAL, TextStyle, TimeoutTimer,
    WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowNumberEnum, WindowPosition, WindowRef, close_window_by_class, draw_arrow_buttons,
    draw_bool_button, draw_drop_down_button, draw_string, draw_string_multi_line,
    get_grf_string_from_grf_text_list, get_height, get_param_max_value, get_string,
    get_string_bounding_box, get_string_multi_line_bounding_box, is_inside_mm,
    make_drop_down_list_string_item, maxdim, new_window, parse_signed_integer_clamped,
    set_window_dirty, setting_button_size, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::native_assert;
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_BASEGRF_PARAMETERS_CAPTION, STR_CONFIG_SETTING_OFF, STR_CONFIG_SETTING_ON,
    STR_CONFIG_SETTING_QUERY_CAPTION, STR_JUST_INT, STR_JUST_RAW_STRING,
    STR_NEWGRF_PARAMETERS_CAPTION, STR_NEWGRF_PARAMETERS_DEFAULT_NAME,
    STR_NEWGRF_PARAMETERS_NUM_PARAM, STR_NEWGRF_PARAMETERS_RESET,
    STR_NEWGRF_PARAMETERS_RESET_TOOLTIP, STR_NEWGRF_PARAMETERS_SETTING, STR_NULL,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_arrow_widget_type_tip, set_fill,
    set_matrix_data_tip, set_minimal_size, set_padding, set_pip, set_resize, set_scrollbar,
    set_string_tip,
};
use openttd_kernels::widgets::{
    WID_NP_BACKGROUND, WID_NP_CAPTION, WID_NP_DESCRIPTION, WID_NP_NUMPAR, WID_NP_NUMPAR_DEC,
    WID_NP_NUMPAR_INC, WID_NP_RESET, WID_NP_SCROLLBAR, WID_NP_SETTING_DROPDOWN,
    WID_NP_SHOW_DESCRIPTION, WID_NP_SHOW_NUMPAR,
};
use std::cell::Cell;

/// `_nested_newgrf_parameter_widgets`: widget parts for the change grf parameters window.
#[rustfmt::skip]
const NESTED_NEWGRF_PARAMETER_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_MAUVE),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_MAUVE, WID_NP_CAPTION),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_MAUVE),
    end_container(),
    nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_NP_SHOW_NUMPAR),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_MAUVE), set_resize(1, 0), set_fill(1, 0), set_pip(4, 0, 4),
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(4, 0, 4),
                nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_YELLOW, WID_NP_NUMPAR_DEC), set_minimal_size(12, 12), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_DECREASE, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_YELLOW, WID_NP_NUMPAR_INC), set_minimal_size(12, 12), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_INCREASE, STR_NULL),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NP_NUMPAR), set_resize(1, 0), set_fill(1, 0), set_padding(0, 0, 0, 4),
            end_container(),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_MAUVE, WID_NP_BACKGROUND), set_minimal_size(188, 182), set_resize(1, 1), set_fill(1, 0), set_matrix_data_tip(1, 0, STR_NULL), set_scrollbar(WID_NP_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_MAUVE, WID_NP_SCROLLBAR),
    end_container(),
    nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_NP_SHOW_DESCRIPTION),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_MAUVE, WID_NP_DESCRIPTION), set_resize(1, 0), set_fill(1, 0),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_MAUVE, WID_NP_RESET), set_string_tip(STR_NEWGRF_PARAMETERS_RESET, STR_NEWGRF_PARAMETERS_RESET_TOOLTIP),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_MAUVE), set_resize(1, 0), set_fill(1, 0),
        end_container(),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_MAUVE),
    end_container(),
];

/// `_newgrf_parameters_desc`: window definition for the change grf parameters window.
pub(crate) static NEWGRF_PARAMETERS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "settings_newgrf_config",
    (500, 208),
    WindowClass::WC_GRF_PARAMETERS,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_NEWGRF_PARAMETER_WIDGETS,
);

/// `NewGRFParametersWindow`: window for setting the parameters of a `NewGRF`.
struct NewGRFParametersWindow {
    /// Set the parameters of this `GRFConfig`.
    grf_config: GrfConfigRef,
    /// The row in which a button was clicked or `i32::MAX` when none is selected.
    clicked_button: Cell<i32>,
    /// True if the increase button was clicked, false for the decrease button.
    clicked_increase: Cell<bool>,
    /// Whether the dropdown is open.
    clicked_dropdown: Cell<bool>,
    /// True, if the dropdown list is currently closing.
    closing_dropdown: Cell<bool>,
    /// The selected parameter, or `i32::MAX` when none is selected.
    clicked_row: Cell<i32>,
    /// Height of a row in the matrix widget.
    line_height: Cell<i32>,
    /// True if action14 information is present.
    action14present: bool,
    /// Allow editing parameters.
    editable: bool,
    /// When reset, unclick the button after a small timeout.
    unclick_timeout: TimeoutTimer<Self>,
}

/// `GetDummyParameterInfo`: dummy info in case a newgrf didn't provide info about some parameter.
#[expect(
    clippy::cast_possible_truncation,
    reason = "dummy_parameter_info.param_nr = nr truncates uint to uint8_t"
)]
const fn dummy_parameter_info(nr: u32) -> GRFParameterInfo {
    GRFParameterInfo::new(nr as u8)
}

/// `HasParameterInfo`: test if GRF Parameter Info exists for a given parameter index.
fn has_parameter_info(c: &GRFConfig, nr: u32) -> bool {
    let idx = nr as usize;
    idx < c.param_info.len() && c.param_info[idx].has_value
}

/// Run `f` with the parameter info for `nr`, or a fresh dummy info if absent.
fn with_parameter_info<R>(c: &GRFConfig, nr: u32, f: impl FnOnce(&GRFParameterInfo) -> R) -> R {
    if has_parameter_info(c, nr) {
        f(&c.param_info[nr as usize].value)
    } else {
        let dummy = dummy_parameter_info(nr);
        f(&dummy)
    }
}

/// `GetValueParams`: string parameters describing `value` for `par_info`.
fn get_value_params(par_info: &GRFParameterInfo, value: u32) -> (StringID, ValueParam<'_>) {
    if par_info.r#type == GRFParameterType::PTYPE_BOOL {
        let id = if value != 0 {
            STR_CONFIG_SETTING_ON
        } else {
            STR_CONFIG_SETTING_OFF
        };
        return (id, ValueParam::None);
    }

    let pos = par_info.value_names.partition_point(|vn| vn.first < value);
    if pos < par_info.value_names.len()
        && par_info.value_names[pos].first == value
        && let Some(label) = get_grf_string_from_grf_text_list(&par_info.value_names[pos].second)
    {
        return (STR_JUST_RAW_STRING, ValueParam::Bytes(label));
    }

    (STR_JUST_INT, ValueParam::Int(value))
}

/// Second parameter returned by [`get_value_params`].
enum ValueParam<'a> {
    None,
    Bytes(&'a [u8]),
    Int(u32),
}

impl<'a> ValueParam<'a> {
    fn as_param(&self) -> StringParameterData<'a> {
        match *self {
            Self::None => StringParameterData::Empty,
            Self::Bytes(bytes) => StringParameterData::String(bytes),
            Self::Int(value) => StringParameterData::Integer(u64::from(value)),
        }
    }
}

/// `GetSettingString`: format a row's setting label and value.
fn get_setting_string(par_info: &GRFParameterInfo, i: i32, value: u32) -> Vec<u8> {
    let (param1, param2) = get_value_params(par_info, value);
    if let Some(name) = get_grf_string_from_grf_text_list(&par_info.name) {
        get_string(
            STR_NEWGRF_PARAMETERS_SETTING,
            [
                StringParameterData::Integer(u64::from(STR_JUST_RAW_STRING.base())),
                StringParameterData::String(name),
                StringParameterData::Integer(u64::from(param1.base())),
                param2.as_param(),
            ],
        )
    } else {
        get_string(
            STR_NEWGRF_PARAMETERS_SETTING,
            [
                StringParameterData::Integer(u64::from(STR_NEWGRF_PARAMETERS_DEFAULT_NAME.base())),
                StringParameterData::Integer(i64::from(i.wrapping_add(1)).cast_unsigned()),
                StringParameterData::Integer(u64::from(param1.base())),
                param2.as_param(),
            ],
        )
    }
}

impl NewGRFParametersWindow {
    /// Set the value of parameter `nr` on `self.grf_config`.
    fn set_param_value(&self, nr: u32, value: u32) {
        self.grf_config
            .with_mut(|cfg| cfg.set_param_value_at(nr, value));
    }

    /// Draw the description box for the currently selected parameter row.
    fn draw_description(&self, r: Rect) {
        let row = self.clicked_row.get().cast_unsigned();
        self.grf_config.with(|cfg| {
            if !has_parameter_info(cfg, row) {
                return;
            }
            with_parameter_info(cfg, row, |par_info| {
                if let Some(desc) = get_grf_string_from_grf_text_list(&par_info.desc) {
                    let _ = draw_string_multi_line(
                        r.shrink(widget_dimensions().framerect),
                        desc,
                        TextStyle {
                            colour: TextColour::TC_BLACK,
                            align: StringAlignment::SA_TOP.with(StringAlignment::SA_LEFT),
                            underline: false,
                            fontsize: FontSize::FS_NORMAL,
                        },
                    );
                }
            });
        });
    }

    /// Draw one row's control button (boolean, dropdown, or arrow pair).
    fn draw_row_button(
        &self,
        par_info: &GRFParameterInfo,
        row: i32,
        current_value: u32,
        button_corner: Point,
        rtl: bool,
    ) {
        if par_info.r#type == GRFParameterType::PTYPE_BOOL {
            draw_bool_button(BoolButton {
                corner: button_corner,
                button_colour: Colours::COLOUR_YELLOW,
                background: Colours::COLOUR_MAUVE,
                state: current_value != 0,
                clickable: self.editable,
            });
        } else if par_info.r#type == GRFParameterType::PTYPE_UINT_ENUM {
            if par_info.complete_labels {
                draw_drop_down_button(DropDownButton {
                    corner: button_corner,
                    button_colour: Colours::COLOUR_YELLOW,
                    state: self.clicked_row.get() == row && self.clicked_dropdown.get(),
                    clickable: self.editable,
                });
            } else {
                let state = if self.clicked_button.get() == row {
                    1 + u8::from(self.clicked_increase.get() != rtl)
                } else {
                    0
                };
                draw_arrow_buttons(ArrowButtons {
                    corner: button_corner,
                    button_colour: Colours::COLOUR_YELLOW,
                    state,
                    clickable_left: self.editable && current_value > par_info.min_value,
                    clickable_right: self.editable && current_value < par_info.max_value,
                });
            }
        }
    }

    /// Open (or toggle closed) the parameter dropdown for row `num`.
    fn toggle_parameter_dropdown(
        &self,
        w: WindowRef,
        pt: Point,
        r: Rect,
        x: i32,
        num: i32,
        old_val: u32,
    ) {
        if self.clicked_dropdown.get() {
            // unclick the dropdown
            w.close_child_windows(WindowClass::WC_DROPDOWN_MENU);
            self.clicked_dropdown.set(false);
            self.closing_dropdown.set(false);
            return;
        }

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let btn = setting_button_size();
        let btn_w = btn.width.cast_signed();
        let btn_h = btn.height.cast_signed();
        let lh = self.line_height.get();
        let rel_y = pt.y.wrapping_sub(r.top) % lh;

        let left = pt.x.wrapping_sub(if rtl {
            btn_w.wrapping_sub(1).wrapping_sub(x)
        } else {
            x
        });
        let top =
            pt.y.wrapping_sub(rel_y)
                .wrapping_add(lh.wrapping_sub(btn_h) / 2);
        let wi_rect = Rect {
            left,
            right: left.wrapping_add(btn_w).wrapping_sub(1),
            top,
            bottom: top.wrapping_add(btn_h).wrapping_sub(1),
        };

        // For dropdowns we also have to check the y position thoroughly, the mouse may not above
        // the just opening dropdown
        if pt.y < wi_rect.top || pt.y > wi_rect.bottom {
            return;
        }

        self.clicked_dropdown.set(true);
        self.closing_dropdown.set(false);

        let list = self.grf_config.with(|cfg| {
            with_parameter_info(cfg, num.cast_unsigned(), |par_info| {
                let mut list = DropDownList::new();
                for vn in &par_info.value_names {
                    let text = get_grf_string_from_grf_text_list(&vn.second);
                    // ensured by "complete_labels"
                    native_assert!(text.is_some());
                    let label = get_string(
                        STR_JUST_RAW_STRING,
                        [StringParameterData::String(text.unwrap_or_default())],
                    );
                    list.push(make_drop_down_list_string_item(
                        label,
                        vn.first.cast_signed(),
                        false,
                        false,
                    ));
                }
                list
            })
        });

        show_drop_down_list_at(
            w,
            list,
            old_val.cast_signed(),
            DropDownAnchor {
                widget: WID_NP_SETTING_DROPDOWN,
                rect: wi_rect,
                colour: Colours::COLOUR_ORANGE,
            },
            DropDownOptions::EMPTY,
        );
    }

    /// Handle a click inside `WID_NP_BACKGROUND`.
    fn on_click_background(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        if !self.editable {
            return;
        }
        let vscroll = w.scrollbar(WID_NP_SCROLLBAR);
        let num = vscroll.get_scrolled_row_from_widget(pt.y, w, WID_NP_BACKGROUND, 0, -1);
        if num >= vscroll.count() {
            return;
        }

        if self.clicked_row.get() != num {
            w.close_child_windows(WindowClass::WC_QUERY_STRING);
            w.close_child_windows(WindowClass::WC_DROPDOWN_MENU);
            self.clicked_row.set(num);
            self.clicked_dropdown.set(false);
        }

        let r = w
            .core_widget(widget)
            .get_current_rect()
            .shrink_across(widget_dimensions().frametext, RectPadding::ZERO);
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let mut x = pt.x.wrapping_sub(r.left);
        if rtl {
            x = r.width().wrapping_sub(1).wrapping_sub(x);
        }

        let btn = setting_button_size();
        let btn_w = btn.width.cast_signed();
        let (par_type, complete_labels, min_value, max_value, old_val) =
            self.grf_config.with(|cfg| {
                with_parameter_info(cfg, num.cast_unsigned(), |par_info| {
                    (
                        par_info.r#type,
                        par_info.complete_labels,
                        par_info.min_value,
                        par_info.max_value,
                        cfg.get_value(par_info),
                    )
                })
            });

        // One of the arrows is clicked
        let in_button = is_inside_mm(x.cast_unsigned() as usize, 0, btn.width as usize);
        if par_type != GRFParameterType::PTYPE_BOOL && in_button && complete_labels {
            self.toggle_parameter_dropdown(w, pt, r, x, num, old_val);
        } else if in_button {
            let mut val = old_val;
            if par_type == GRFParameterType::PTYPE_BOOL {
                val = u32::from(val == 0);
            } else if x >= btn_w / 2 {
                // Increase button clicked
                if val < max_value {
                    val += 1;
                }
                self.clicked_increase.set(true);
            } else {
                // Decrease button clicked
                if val > min_value {
                    val -= 1;
                }
                self.clicked_increase.set(false);
            }
            if val != old_val {
                self.set_param_value(num.cast_unsigned(), val);

                self.clicked_button.set(num);
                self.unclick_timeout.reset();
            }
        } else if par_type == GRFParameterType::PTYPE_UINT_ENUM
            && !complete_labels
            && click_count >= 2
        {
            // Display a query box so users can enter a custom value.
            let text = get_string(
                STR_JUST_INT,
                [StringParameterData::Integer(u64::from(old_val))],
            );
            show_query_string(
                &text,
                STR_CONFIG_SETTING_QUERY_CAPTION,
                10,
                w,
                CharSetFilter::CS_NUMERAL,
                QueryStringFlags::EMPTY,
            );
        }
        w.set_dirty();
    }

    fn open(is_baseset: bool, c: GrfConfigRef, editable: bool) {
        let action14present = c.with(|cfg| {
            cfg.num_valid_params != GRFConfig::MAX_NUM_PARAMS || !cfg.param_info.is_empty()
        });

        let _ = new_window(
            &NEWGRF_PARAMETERS_DESC,
            |w| Self {
                grf_config: c,
                clicked_button: Cell::new(i32::MAX),
                clicked_increase: Cell::new(false),
                clicked_dropdown: Cell::new(false),
                closing_dropdown: Cell::new(false),
                clicked_row: Cell::new(i32::MAX),
                line_height: Cell::new(0),
                action14present,
                editable,
                unclick_timeout: TimeoutTimer::new(
                    w,
                    150,
                    |this: &Self, w| {
                        this.clicked_button.set(i32::MAX);
                        w.set_dirty();
                    },
                    false,
                ),
            },
            |this, w| {
                w.create_nested_tree();
                let caption = w.core_widget(WID_NP_CAPTION);
                caption.set_string(if is_baseset {
                    STR_BASEGRF_PARAMETERS_CAPTION
                } else {
                    STR_NEWGRF_PARAMETERS_CAPTION
                });
                caption.set_tool_tip(STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS);
                let _ = w.set_displayed_plane(
                    WID_NP_SHOW_NUMPAR,
                    if this.action14present {
                        SZSP_HORIZONTAL
                    } else {
                        0
                    },
                );
                let _ = w.set_displayed_plane(
                    WID_NP_SHOW_DESCRIPTION,
                    if this.action14present {
                        0
                    } else {
                        SZSP_HORIZONTAL
                    },
                );
                // Initializes `this.line_height` as side effect.
                w.finish_init_nested(WindowNumber::from_base(0));

                w.set_widget_disabled_state(WID_NP_RESET, !this.editable);

                w.invalidate_data(0, true);
            },
        );
    }
}

impl WindowHandler for NewGRFParametersWindow {
    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let btn = setting_button_size();
        let char_height = get_height(FontSize::FS_NORMAL).cast_unsigned();
        let padding = size.padding;
        match widget {
            WID_NP_NUMPAR_DEC | WID_NP_NUMPAR_INC => {
                size.size.width = (btn.width / 2).max(char_height);
                size.size.height = btn.height.max(char_height);
            }

            WID_NP_NUMPAR => {
                let text = get_string(
                    w.core_widget(widget).string(),
                    [StringParameterData::Integer(get_param_max_value(
                        u64::from(GRFConfig::MAX_NUM_PARAMS),
                        0,
                        FontSize::FS_NORMAL,
                    ))],
                );
                let mut d = get_string_bounding_box(&text, FontSize::FS_NORMAL);
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_NP_BACKGROUND => {
                let lh = btn.height.max(char_height).wrapping_add(padding.height);
                self.line_height.set(lh.cast_signed());

                size.resize.width = 1;
                size.fill.height = lh;
                size.resize.height = lh;
                size.size.height = 5_u32.wrapping_mul(lh);
            }

            WID_NP_DESCRIPTION => {
                // Minimum size of 4 lines. The 500 is the default size of the window.
                let frametext = widget_dimensions().frametext;
                let mut suggestion = Dimension {
                    width: 500_u32.wrapping_sub(frametext.horizontal()),
                    height: char_height
                        .wrapping_mul(4)
                        .wrapping_add(frametext.vertical()),
                };
                self.grf_config.with(|cfg| {
                    for par_info in &cfg.param_info {
                        if !par_info.has_value {
                            continue;
                        }
                        let Some(desc) = get_grf_string_from_grf_text_list(&par_info.value.desc)
                        else {
                            continue;
                        };
                        let mut d = get_string_multi_line_bounding_box(desc, suggestion);
                        d.height = d.height.wrapping_add(frametext.vertical());
                        suggestion = maxdim(d, suggestion);
                    }
                });
                size.size.height = suggestion.height;
            }

            _ => {}
        }
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_NP_NUMPAR => get_string(
                STR_NEWGRF_PARAMETERS_NUM_PARAM,
                [StringParameterData::Integer(
                    i64::from(w.scrollbar(WID_NP_SCROLLBAR).count()).cast_unsigned(),
                )],
            ),
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget == WID_NP_DESCRIPTION {
            self.draw_description(r);
            return;
        }
        if widget != WID_NP_BACKGROUND {
            return;
        }

        let dims = widget_dimensions();
        let btn = setting_button_size();
        let btn_w = btn.width.cast_signed();
        let btn_h = btn.height.cast_signed();
        let mut ir = r.shrink_across(dims.frametext, RectPadding::ZERO);
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let buttons_left = if rtl {
            ir.right.wrapping_sub(btn_w)
        } else {
            ir.left
        };
        let tr = ir.indent(btn_w.wrapping_add(dims.hsep_wide), rtl);

        let lh = self.line_height.get();
        let button_y_offset = lh.wrapping_sub(btn_h) / 2;
        let text_y_offset = lh.wrapping_sub(get_height(FontSize::FS_NORMAL)) / 2;
        let vscroll = w.scrollbar(WID_NP_SCROLLBAR);
        let mut i = vscroll.pos();
        let count = vscroll.count();
        self.grf_config.with(|cfg| {
            while vscroll.is_visible(i) && i < count {
                with_parameter_info(cfg, i.cast_unsigned(), |par_info| {
                    let current_value = cfg.get_value(par_info);
                    let selected = i == self.clicked_row.get();
                    let button_corner = Point {
                        x: buttons_left,
                        y: ir.top.wrapping_add(button_y_offset),
                    };
                    self.draw_row_button(par_info, i, current_value, button_corner, rtl);

                    let text = get_setting_string(par_info, i, current_value);
                    let _ = draw_string(
                        tr.left,
                        tr.right,
                        ir.top.wrapping_add(text_y_offset),
                        &text,
                        TextStyle {
                            colour: if selected {
                                TextColour::TC_WHITE
                            } else {
                                TextColour::TC_LIGHT_BLUE
                            },
                            align: StringAlignment::SA_LEFT,
                            underline: false,
                            fontsize: FontSize::FS_NORMAL,
                        },
                    );
                });
                ir.top = ir.top.wrapping_add(lh);
                i = i.wrapping_add(1);
            }
        });
    }

    fn on_paint(&self, w: WindowRef) {
        if self.closing_dropdown.get() {
            self.closing_dropdown.set(false);
            self.clicked_dropdown.set(false);
        }
        w.draw_widgets();
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        match widget {
            WID_NP_NUMPAR_DEC => {
                if self.editable && !self.action14present {
                    let popped = self.grf_config.with_mut(|cfg| {
                        if cfg.param.is_empty() {
                            false
                        } else {
                            cfg.param.pop();
                            true
                        }
                    });
                    if popped {
                        w.invalidate_data(0, true);
                        set_window_dirty(
                            WindowClass::WC_GAME_OPTIONS,
                            WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE),
                        );
                    }
                }
            }

            WID_NP_NUMPAR_INC => {
                if self.editable && !self.action14present {
                    let pushed = self.grf_config.with_mut(|cfg| {
                        if cfg.param.len() < usize::from(cfg.num_valid_params) {
                            cfg.param.push(0);
                            true
                        } else {
                            false
                        }
                    });
                    if pushed {
                        w.invalidate_data(0, true);
                        set_window_dirty(
                            WindowClass::WC_GAME_OPTIONS,
                            WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE),
                        );
                    }
                }
            }

            WID_NP_BACKGROUND => self.on_click_background(w, pt, widget, click_count),

            WID_NP_RESET => {
                if !self.editable {
                    return;
                }
                self.grf_config.with_mut(GRFConfig::set_parameter_defaults);
                w.invalidate_data(0, true);
                set_window_dirty(
                    WindowClass::WC_GAME_OPTIONS,
                    WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE),
                );
            }

            _ => {}
        }
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else {
            return;
        };
        if str.is_empty() {
            return;
        }
        let Some(value) = parse_signed_integer_clamped(str, 10) else {
            return;
        };
        self.set_param_value(
            self.clicked_row.get().cast_unsigned(),
            value.cast_unsigned(),
        );
        w.set_dirty();
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if widget != WID_NP_SETTING_DROPDOWN {
            return;
        }
        native_assert!(self.clicked_dropdown.get());
        self.set_param_value(
            self.clicked_row.get().cast_unsigned(),
            index.cast_unsigned(),
        );
        w.set_dirty();
    }

    fn on_dropdown_close(
        &self,
        w: WindowRef,
        _pt: Point,
        widget: WidgetID,
        _index: i32,
        _click_result: i32,
        _instant_close: bool,
    ) {
        if widget != WID_NP_SETTING_DROPDOWN {
            return;
        }
        // We cannot raise the dropdown button just yet. OnClick needs some hint, whether
        // the same dropdown button was clicked again, and then not open the dropdown again.
        // So, we only remember that it was closed, and process it on the next OnPaint, which is
        // after OnClick.
        native_assert!(self.clicked_dropdown.get());
        self.closing_dropdown.set(true);
        w.set_dirty();
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_NP_SCROLLBAR)
            .set_capacity_from_widget(w, WID_NP_BACKGROUND, 0);
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        let (param_len, num_valid_params) = self
            .grf_config
            .with(|cfg| (cfg.param.len(), usize::from(cfg.num_valid_params)));
        if !self.action14present {
            w.set_widget_disabled_state(WID_NP_NUMPAR_DEC, !self.editable || param_len == 0);
            w.set_widget_disabled_state(
                WID_NP_NUMPAR_INC,
                !self.editable || param_len >= num_valid_params,
            );
        }

        let vscroll = w.scrollbar(WID_NP_SCROLLBAR);
        vscroll.set_count(if self.action14present {
            num_valid_params
        } else {
            param_len
        });
        if self.clicked_row.get() != i32::MAX && self.clicked_row.get() >= vscroll.count() {
            self.clicked_row.set(i32::MAX);
            w.close_child_windows(WindowClass::WC_QUERY_STRING);
        }
    }
}

/// `OpenGRFParameterWindow`: open the parameter window for a `GRFConfig`.
pub(crate) fn open_grf_parameter_window(is_baseset: bool, c: GrfConfigRef, editable: bool) {
    close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
    NewGRFParametersWindow::open(is_baseset, c, editable);
}

/// [`open_grf_parameter_window`] for C++ callers (`settings_gui.cpp`, #1517).
///
/// # Safety
/// `c` names a live `GRFConfig` that outlives the parameter window.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live config")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_open_grf_parameter_window(
    is_baseset: bool,
    c: *mut GRFConfig,
    editable: bool,
) {
    if let Some(c) = GrfConfigRef::new(c) {
        open_grf_parameter_window(is_baseset, c, editable);
    }
}
