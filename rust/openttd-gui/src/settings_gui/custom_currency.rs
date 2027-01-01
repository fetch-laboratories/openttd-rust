/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Custom currency window (`CustomCurrencyWindow` in `settings_gui.cpp`).

use crate::misc_gui::show_query_string;
use crate::rail_gui::pip;
use openttd_kernels::gfx_type::{Colours, FontSize};
use openttd_kernels::gui_api::{
    ArrowWidgetValues, CF_NOEURO, CalendarTime, CalendarYear, Dimension, MIN_EURO_YEAR,
    NWidContainerFlag, NWidContainerFlags, NWidgetPart, Point, QueryStringFlags, RustWindowDesc,
    WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags,
    WindowHandler, WindowNumber, WindowPosition, WindowRef, clamp, close_window_by_id,
    get_custom_currency, get_string, get_string_bounding_box, mark_whole_screen_dirty, maxdim,
    new_window, parse_integer_clamped, setting_button_size,
};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_CURRENCY_CHANGE_PARAMETER, STR_CURRENCY_CUSTOM_CURRENCY_PREVIEW_TOOLTIP,
    STR_CURRENCY_DECREASE_CUSTOM_CURRENCY_TO_EURO_TOOLTIP,
    STR_CURRENCY_DECREASE_EXCHANGE_RATE_TOOLTIP, STR_CURRENCY_EXCHANGE_RATE,
    STR_CURRENCY_INCREASE_CUSTOM_CURRENCY_TO_EURO_TOOLTIP,
    STR_CURRENCY_INCREASE_EXCHANGE_RATE_TOOLTIP, STR_CURRENCY_PREFIX, STR_CURRENCY_PREVIEW,
    STR_CURRENCY_SEPARATOR, STR_CURRENCY_SET_CUSTOM_CURRENCY_PREFIX_TOOLTIP,
    STR_CURRENCY_SET_CUSTOM_CURRENCY_SEPARATOR_TOOLTIP,
    STR_CURRENCY_SET_CUSTOM_CURRENCY_SUFFIX_TOOLTIP,
    STR_CURRENCY_SET_CUSTOM_CURRENCY_TO_EURO_TOOLTIP, STR_CURRENCY_SET_EXCHANGE_RATE_TOOLTIP,
    STR_CURRENCY_SUFFIX, STR_CURRENCY_SWITCH_TO_EURO, STR_CURRENCY_SWITCH_TO_EURO_NEVER,
    STR_CURRENCY_WINDOW, STR_JUST_INT, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_arrow_widget_type_tip,
    set_fill, set_padding_rect, set_pip, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_CC_PREFIX, WID_CC_PREFIX_EDIT, WID_CC_PREVIEW, WID_CC_RATE, WID_CC_RATE_DOWN,
    WID_CC_RATE_UP, WID_CC_SEPARATOR, WID_CC_SEPARATOR_EDIT, WID_CC_SUFFIX, WID_CC_SUFFIX_EDIT,
    WID_CC_YEAR, WID_CC_YEAR_DOWN, WID_CC_YEAR_UP,
};
use std::cell::Cell;

/// An integer as a parameter of a string.
fn int_param(value: i32) -> StringParameterData<'static> {
    StringParameterData::Integer(i64::from(value).cast_unsigned())
}

/// One of the three editable text fields of the custom currency.
#[derive(Clone, Copy)]
enum CurrencyText {
    Separator,
    Prefix,
    Suffix,
}

/// Format a string whose sole raw-string parameter is a field of the custom currency.
#[expect(
    unsafe_code,
    reason = "borrows a live custom currency text while formatting it"
)]
fn format_currency_text(id: StringID, field: CurrencyText) -> Vec<u8> {
    let custom = get_custom_currency();
    let span = match field {
        CurrencyText::Separator => custom.separator(),
        CurrencyText::Prefix => custom.prefix(),
        CurrencyText::Suffix => custom.suffix(),
    };
    // SAFETY: `span` comes directly from `get_custom_currency()` under `currency.rs`'s
    // game-state contract, and `get_string` reads the slice without mutating `_currency_specs`.
    let bytes = unsafe { span.bytes() };
    get_string(id, [StringParameterData::String(bytes)])
}

/// Copy a text of the custom currency before opening a query window that can outlive a borrow.
#[expect(
    unsafe_code,
    reason = "copies a live custom currency text before opening a query"
)]
fn copy_currency_text(field: CurrencyText) -> Vec<u8> {
    let custom = get_custom_currency();
    let span = match field {
        CurrencyText::Separator => custom.separator(),
        CurrencyText::Prefix => custom.prefix(),
        CurrencyText::Suffix => custom.suffix(),
    };
    // SAFETY: `span` comes directly from `get_custom_currency()` under `currency.rs`'s
    // game-state contract, and the borrow ends with `to_vec`.
    unsafe { span.bytes() }.to_vec()
}

/// `CustomCurrencyWindow`.
struct CustomCurrencyWindow {
    query_widget: Cell<WidgetID>,
}

impl CustomCurrencyWindow {
    /// The constructor.
    fn open() {
        new_window(
            &CUST_CURRENCY_DESC,
            |_| Self {
                query_widget: Cell::new(0),
            },
            |_, w| {
                w.init_nested(WindowNumber::from_base(0));

                Self::set_button_state(w);
            },
        );
    }

    /// `SetButtonState`.
    fn set_button_state(w: WindowRef) {
        let custom = get_custom_currency();
        w.set_widget_disabled_state(WID_CC_RATE_DOWN, custom.rate() == 1);
        w.set_widget_disabled_state(WID_CC_RATE_UP, custom.rate() == u16::MAX);
        w.set_widget_disabled_state(WID_CC_YEAR_DOWN, custom.to_euro() == CF_NOEURO);
        w.set_widget_disabled_state(WID_CC_YEAR_UP, custom.to_euro() == CalendarTime::MAX_YEAR);
    }
}

impl WindowHandler for CustomCurrencyWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_CC_RATE => get_string(STR_CURRENCY_EXCHANGE_RATE, [int_param(1), int_param(1)]),
            WID_CC_SEPARATOR => {
                format_currency_text(STR_CURRENCY_SEPARATOR, CurrencyText::Separator)
            }
            WID_CC_PREFIX => format_currency_text(STR_CURRENCY_PREFIX, CurrencyText::Prefix),
            WID_CC_SUFFIX => format_currency_text(STR_CURRENCY_SUFFIX, CurrencyText::Suffix),
            WID_CC_YEAR => {
                let to_euro = get_custom_currency().to_euro();
                let str_id = if to_euro == CF_NOEURO {
                    STR_CURRENCY_SWITCH_TO_EURO_NEVER
                } else {
                    STR_CURRENCY_SWITCH_TO_EURO
                };
                get_string(str_id, [int_param(to_euro.base())])
            }

            WID_CC_PREVIEW => get_string(STR_CURRENCY_PREVIEW, [int_param(10000)]),

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            // Set the appropriate width for the up/down buttons.
            WID_CC_RATE_DOWN | WID_CC_RATE_UP | WID_CC_YEAR_DOWN | WID_CC_YEAR_UP => {
                let button = setting_button_size();
                size.size = maxdim(
                    size.size,
                    Dimension {
                        width: button.width / 2,
                        height: button.height,
                    },
                );
            }

            // Set the appropriate width for the edit buttons.
            WID_CC_SEPARATOR_EDIT | WID_CC_PREFIX_EDIT | WID_CC_SUFFIX_EDIT => {
                size.size = maxdim(size.size, setting_button_size());
            }

            // Make sure the window is wide enough for the widest exchange rate
            WID_CC_RATE => {
                let text = get_string(
                    STR_CURRENCY_EXCHANGE_RATE,
                    [int_param(1), int_param(i32::MAX)],
                );
                size.size = get_string_bounding_box(&text, FontSize::FS_NORMAL);
            }

            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        let mut line: WidgetID = 0;
        let mut len: u32 = 0;
        let mut str = Vec::new();
        let mut afilter = CharSetFilter::CS_ALPHANUMERAL;

        match widget {
            WID_CC_RATE_DOWN => {
                let custom = get_custom_currency();
                if custom.rate() > 1 {
                    custom.set_rate(custom.rate() - 1);
                }
                if custom.rate() == 1 {
                    w.disable_widget(WID_CC_RATE_DOWN);
                }
                w.enable_widget(WID_CC_RATE_UP);
            }

            WID_CC_RATE_UP => {
                let custom = get_custom_currency();
                if custom.rate() < u16::MAX {
                    custom.set_rate(custom.rate() + 1);
                }
                if custom.rate() == u16::MAX {
                    w.disable_widget(WID_CC_RATE_UP);
                }
                w.enable_widget(WID_CC_RATE_DOWN);
            }

            WID_CC_RATE => {
                let custom = get_custom_currency();
                str = get_string(
                    STR_JUST_INT,
                    [StringParameterData::Integer(u64::from(custom.rate()))],
                );
                len = 5;
                line = WID_CC_RATE;
                afilter = CharSetFilter::CS_NUMERAL;
            }

            WID_CC_SEPARATOR_EDIT | WID_CC_SEPARATOR => {
                str = copy_currency_text(CurrencyText::Separator);
                len = 7;
                line = WID_CC_SEPARATOR;
            }

            WID_CC_PREFIX_EDIT | WID_CC_PREFIX => {
                str = copy_currency_text(CurrencyText::Prefix);
                len = 15;
                line = WID_CC_PREFIX;
            }

            WID_CC_SUFFIX_EDIT | WID_CC_SUFFIX => {
                str = copy_currency_text(CurrencyText::Suffix);
                len = 15;
                line = WID_CC_SUFFIX;
            }

            WID_CC_YEAR_DOWN => {
                let custom = get_custom_currency();
                let to_euro = if custom.to_euro() <= MIN_EURO_YEAR {
                    CF_NOEURO
                } else {
                    custom.to_euro() - 1
                };
                custom.set_to_euro(to_euro);
                if custom.to_euro() == CF_NOEURO {
                    w.disable_widget(WID_CC_YEAR_DOWN);
                }
                w.enable_widget(WID_CC_YEAR_UP);
            }

            WID_CC_YEAR_UP => {
                let custom = get_custom_currency();
                custom.set_to_euro(clamp(
                    custom.to_euro() + 1,
                    MIN_EURO_YEAR,
                    CalendarTime::MAX_YEAR,
                ));
                if custom.to_euro() == CalendarTime::MAX_YEAR {
                    w.disable_widget(WID_CC_YEAR_UP);
                }
                w.enable_widget(WID_CC_YEAR_DOWN);
            }

            WID_CC_YEAR => {
                let custom = get_custom_currency();
                str = get_string(STR_JUST_INT, [int_param(custom.to_euro().base())]);
                len = 7;
                line = WID_CC_YEAR;
                afilter = CharSetFilter::CS_NUMERAL;
            }

            _ => {}
        }

        if len != 0 {
            self.query_widget.set(line);
            show_query_string(
                &str,
                STR_CURRENCY_CHANGE_PARAMETER,
                len + 1,
                w,
                afilter,
                QueryStringFlags::EMPTY,
            );
        }

        w.set_timeout();
        w.set_dirty();
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "CustomCurrencyWindow::OnQueryTextFinished clamps rate to 1..=UINT16_MAX before storing into uint16_t (settings_gui.cpp)"
    )]
    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else {
            return;
        };

        let custom = get_custom_currency();
        match self.query_widget.get() {
            WID_CC_RATE => {
                let Some(val) = parse_integer_clamped(str, 10) else {
                    return;
                };
                custom.set_rate(clamp(val, 1, u32::from(u16::MAX)) as u16);
            }

            // Thousands separator
            WID_CC_SEPARATOR => custom.set_separator(str),

            WID_CC_PREFIX => custom.set_prefix(str),

            WID_CC_SUFFIX => custom.set_suffix(str),

            // Year to switch to euro
            WID_CC_YEAR => {
                let mut year = CF_NOEURO;
                if !str.is_empty() {
                    let Some(val) = parse_integer_clamped(str, 10) else {
                        return;
                    };
                    year = clamp(
                        CalendarYear::from_base(val.cast_signed()),
                        MIN_EURO_YEAR,
                        CalendarTime::MAX_YEAR,
                    );
                }
                custom.set_to_euro(year);
            }

            _ => {}
        }
        mark_whole_screen_dirty();
        Self::set_button_state(w);
    }

    fn on_timeout(&self, w: WindowRef) {
        w.set_dirty();
    }
}

/// `_nested_cust_currency_widgets`.
#[rustfmt::skip]
const NESTED_CUST_CURRENCY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_CURRENCY_WINDOW, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.sparse),
            ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_YELLOW, WID_CC_RATE_DOWN), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_DECREASE, STR_CURRENCY_DECREASE_EXCHANGE_RATE_TOOLTIP),
                        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_YELLOW, WID_CC_RATE_UP), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_INCREASE, STR_CURRENCY_INCREASE_EXCHANGE_RATE_TOOLTIP),
                    end_container(),
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CC_RATE), set_tool_tip(STR_CURRENCY_SET_EXCHANGE_RATE_TOOLTIP), set_fill(1, 0),
                end_container(),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    nwidget_id(WidgetType::WWT_PUSHBTN, Colours::COLOUR_DARK_BLUE, WID_CC_SEPARATOR_EDIT), set_tool_tip(STR_CURRENCY_SET_CUSTOM_CURRENCY_SEPARATOR_TOOLTIP), set_fill(0, 1),
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CC_SEPARATOR), set_tool_tip(STR_CURRENCY_SET_CUSTOM_CURRENCY_SEPARATOR_TOOLTIP), set_fill(1, 0),
                end_container(),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    nwidget_id(WidgetType::WWT_PUSHBTN, Colours::COLOUR_DARK_BLUE, WID_CC_PREFIX_EDIT), set_tool_tip(STR_CURRENCY_SET_CUSTOM_CURRENCY_PREFIX_TOOLTIP), set_fill(0, 1),
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CC_PREFIX), set_tool_tip(STR_CURRENCY_SET_CUSTOM_CURRENCY_PREFIX_TOOLTIP), set_fill(1, 0),
                end_container(),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    nwidget_id(WidgetType::WWT_PUSHBTN, Colours::COLOUR_DARK_BLUE, WID_CC_SUFFIX_EDIT), set_tool_tip(STR_CURRENCY_SET_CUSTOM_CURRENCY_SUFFIX_TOOLTIP), set_fill(0, 1),
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CC_SUFFIX), set_tool_tip(STR_CURRENCY_SET_CUSTOM_CURRENCY_SUFFIX_TOOLTIP), set_fill(1, 0),
                end_container(),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_YELLOW, WID_CC_YEAR_DOWN), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_DECREASE, STR_CURRENCY_DECREASE_CUSTOM_CURRENCY_TO_EURO_TOOLTIP),
                        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_YELLOW, WID_CC_YEAR_UP), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_INCREASE, STR_CURRENCY_INCREASE_CUSTOM_CURRENCY_TO_EURO_TOOLTIP),
                    end_container(),
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CC_YEAR), set_tool_tip(STR_CURRENCY_SET_CUSTOM_CURRENCY_TO_EURO_TOOLTIP), set_fill(1, 0),
                end_container(),
            end_container(),
            nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_CC_PREVIEW),
                set_tool_tip(STR_CURRENCY_CUSTOM_CURRENCY_PREVIEW_TOOLTIP),
        end_container(),
    end_container(),
];

/// `_cust_currency_desc`.
pub(crate) static CUST_CURRENCY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_CUSTOM_CURRENCY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_CUST_CURRENCY_WIDGETS,
);

/// `ShowCustCurrency`: open custom currency window.
pub(crate) fn show_cust_currency() {
    close_window_by_id(
        WindowClass::WC_CUSTOM_CURRENCY,
        WindowNumber::from_base(0),
        true,
        0,
    );
    CustomCurrencyWindow::open();
}

/// [`show_cust_currency`] for `GameOptionsWindow`, which is still C++ (#1517 PR 1b).
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_cust_currency() {
    show_cust_currency();
}
