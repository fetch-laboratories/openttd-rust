/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Buy company confirmation dialog (`company_gui.cpp`).

use crate::rail_gui::pip;
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    CmdBuyCompany, CommandCallback, CompanyRef, IntervalTimer, NWidContainerFlag,
    NWidContainerFlags, NWidgetPart, Point, PostedCommand, Rect, RustWindowDesc, SPR_GRADIENT,
    TextStyle, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlag,
    WindowDefaultFlags, WindowHandler, WindowPosition, WindowRef, bring_window_to_front_by_id,
    draw_company_manager_face, draw_string_multi_line, get_scaled_sprite_size, get_string,
    get_string_height, new_window,
};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_BUY_COMPANY_HOSTILE_TAKEOVER, STR_BUY_COMPANY_MESSAGE, STR_ERROR_CAN_T_BUY_COMPANY,
    STR_ERROR_MESSAGE_CAPTION_OTHER_COMPANY, STR_NULL, STR_QUIT_NO, STR_QUIT_YES,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill, set_minimal_size,
    set_padding_rect, set_pip, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_BC_CAPTION, WID_BC_FACE, WID_BC_NO, WID_BC_QUESTION, WID_BC_YES,
};
use std::cell::Cell;

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUY_COMPANY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_LIGHT_BLUE),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_LIGHT_BLUE, WID_BC_CAPTION),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_LIGHT_BLUE),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup),
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_BC_FACE), set_fill(0, 1),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_BC_QUESTION), set_minimal_size(240, 0), set_fill(1, 1),
            end_container(),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(100, pip(WidgetDimensions::UNSCALED.hsep_wide), 100),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_LIGHT_BLUE, WID_BC_NO), set_minimal_size(60, 12), set_string_tip(STR_QUIT_NO, STR_NULL), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_LIGHT_BLUE, WID_BC_YES), set_minimal_size(60, 12), set_string_tip(STR_QUIT_YES, STR_NULL), set_fill(1, 0),
            end_container(),
        end_container(),
    end_container(),
];

/// `_buy_company_desc`: description of [`BuyCompanyWindow`].
pub(crate) static BUY_COMPANY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_BUY_COMPANY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUY_COMPANY_WIDGETS,
);

/// `BuyCompanyWindow`: confirmation dialog to buy a bankrupt or hostile-takeover company.
struct BuyCompanyWindow {
    /// Whether the window is showing a hostile takeover.
    hostile_takeover: bool,
    /// The value of the company for which the user can buy it.
    company_value: Cell<i64>,
    /// Check on a regular interval if the company value has changed.
    _rescale_interval: IntervalTimer<Self>,
}

impl WindowHandler for BuyCompanyWindow {
    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_BC_FACE => {
                size.size = get_scaled_sprite_size(SPR_GRADIENT);
            }
            WID_BC_QUESTION => {
                let c = CompanyRef::from_id(w.company_number());
                let str = if self.hostile_takeover {
                    STR_BUY_COMPANY_HOSTILE_TAKEOVER
                } else {
                    STR_BUY_COMPANY_MESSAGE
                };
                let text = get_string(
                    str,
                    [
                        Integer(u64::from(c.index().base())),
                        Integer(self.company_value.get().cast_unsigned()),
                    ],
                );
                size.size.height =
                    get_string_height(&text, size.size.width.cast_signed(), FontSize::FS_NORMAL)
                        .cast_unsigned();
            }
            _ => {}
        }
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_BC_CAPTION => {
                let c = CompanyRef::from_id(w.company_number());
                get_string(
                    STR_ERROR_MESSAGE_CAPTION_OTHER_COMPANY,
                    [Integer(u64::from(c.index().base()))],
                )
            }
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_BC_FACE => {
                let c = CompanyRef::from_id(w.company_number());
                draw_company_manager_face(&c.face(), c.colour(), r);
            }
            WID_BC_QUESTION => {
                let c = CompanyRef::from_id(w.company_number());
                let str = if self.hostile_takeover {
                    STR_BUY_COMPANY_HOSTILE_TAKEOVER
                } else {
                    STR_BUY_COMPANY_MESSAGE
                };
                let text = get_string(
                    str,
                    [
                        Integer(u64::from(c.index().base())),
                        Integer(self.company_value.get().cast_unsigned()),
                    ],
                );
                draw_string_multi_line(
                    r,
                    &text,
                    TextStyle {
                        colour: TextColour::TC_FROMSTRING,
                        align: StringAlignment::SA_CENTER,
                        ..TextStyle::DEFAULT
                    },
                );
            }
            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_BC_NO => w.close(0),
            WID_BC_YES => {
                let _ = CmdBuyCompany {
                    target_company: w.company_number(),
                    hostile_takeover: self.hostile_takeover,
                }
                .post(STR_ERROR_CAN_T_BUY_COMPANY, CommandCallback::NONE);
            }
            _ => {}
        }
    }
}

/// `ShowBuyCompanyDialog`: show the query to buy another company.
pub(crate) fn show_buy_company_dialog(company: CompanyID, hostile_takeover: bool) {
    if bring_window_to_front_by_id(WindowClass::WC_BUY_COMPANY, company.into()).is_some() {
        return;
    }

    new_window(
        &BUY_COMPANY_DESC,
        |w| BuyCompanyWindow {
            hostile_takeover,
            company_value: Cell::new(0),
            _rescale_interval: IntervalTimer::new(w, 3000, |this: &BuyCompanyWindow, w, _| {
                // Value can't change when in bankruptcy.
                if !this.hostile_takeover {
                    return;
                }

                let c = CompanyRef::from_id(w.company_number());
                let new_value = c.hostile_takeover_value();
                if new_value != this.company_value.get() {
                    this.company_value.set(new_value);
                    w.re_init(0, 0, false);
                }
            }),
        },
        |this, w| {
            w.init_nested(company.into());

            let c = CompanyRef::from_id(w.company_number());
            this.company_value.set(if hostile_takeover {
                c.hostile_takeover_value()
            } else {
                c.bankrupt_value()
            });
        },
    );
}
