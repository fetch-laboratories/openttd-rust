/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Graphical selection of a date (`date_gui.cpp`).

use crate::dropdown::show_drop_down_list;
use openttd_kernels::gfx_type::{Colours, FontSize};
use openttd_kernels::gui_api::{
    Dimension, DropDownList, DropDownOptions, EconomyDate, EconomyTime, EconomyYear,
    NWidContainerFlag, NWidContainerFlags, NWidgetPart, Point, RustWindowDesc, WidgetID,
    WidgetSize, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, YearMonthDay, clamp, close_window_by_class, economy_date,
    economy_date_to_ymd, economy_ymd_to_date, get_param_max_value, get_string,
    get_string_bounding_box, make_drop_down_list_string_item, maxdim, new_window,
};
use openttd_kernels::services_assert::{native_assert, not_reached};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_DATE_CAPTION, STR_DATE_DAY_TOOLTIP, STR_DATE_MONTH_TOOLTIP, STR_DATE_SET_DATE,
    STR_DATE_SET_DATE_TOOLTIP, STR_DATE_YEAR_TOOLTIP, STR_DAY_NUMBER_1ST, STR_JUST_INT,
    STR_MONTH_JAN, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill, set_minimal_size,
    set_pip, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{WID_SD_DAY, WID_SD_MONTH, WID_SD_SET_DATE, WID_SD_YEAR};
use std::cell::Cell;

/// `SetDateCallback`: what gets the window and the date that was selected.
pub(crate) type SetDateCallback = Box<dyn Fn(WindowRef, EconomyDate)>;

/// `SetDateWindow`: window to select a date graphically by using dropdowns.
struct SetDateWindow {
    /// Callback to call when a date has been selected.
    callback: SetDateCallback,
    /// The currently selected date.
    date: Cell<YearMonthDay>,
    /// The minimum year in the year dropdown.
    min_year: EconomyYear,
    /// The maximum year (inclusive) in the year dropdown.
    max_year: EconomyYear,
}

/// The string `offset` places after `first`.
const fn string_after(first: StringID, offset: u32) -> StringID {
    StringID::from_base(first.base().wrapping_add(offset))
}

/// `GetString(STR_DAY_NUMBER_1ST + i)` for each day of a month.
fn days() -> impl Iterator<Item = Vec<u8>> {
    (0..31).map(|i| get_string(string_after(STR_DAY_NUMBER_1ST, i), []))
}

/// `GetString(STR_MONTH_JAN + i)` for each month.
fn months() -> impl Iterator<Item = Vec<u8>> {
    (0..12).map(|i| get_string(string_after(STR_MONTH_JAN, i), []))
}

impl SetDateWindow {
    /// The constructor: create the new 'set date' window.
    fn open(
        window_number: WindowNumber,
        parent: WindowRef,
        mut initial_date: EconomyDate,
        (min_year, max_year): (EconomyYear, EconomyYear),
        callback: SetDateCallback,
    ) {
        new_window(
            &SET_DATE_DESC,
            |_| Self {
                callback,
                date: Cell::new(YearMonthDay {
                    year: EconomyYear::from_base(0),
                    month: 0,
                    day: 0,
                }),
                min_year: min_year.max(EconomyTime::MIN_YEAR),
                max_year: max_year.min(EconomyTime::MAX_YEAR),
            },
            |this, w| {
                native_assert!(this.min_year <= this.max_year);
                w.set_parent(Some(parent));
                w.init_nested(window_number);

                if initial_date == EconomyDate::from_base(0) {
                    initial_date = economy_date();
                }
                let mut date = economy_date_to_ymd(initial_date);
                date.year = clamp(date.year, min_year, max_year);
                this.date.set(date);
            },
        );
    }

    /// `ShowDateDropDown`: helper function to construct the dropdown of a widget.
    fn show_date_drop_down(&self, w: WindowRef, widget: WidgetID) {
        let mut list = DropDownList::new();
        let mut push = |text, value| {
            list.push(make_drop_down_list_string_item(text, value, false, false));
        };

        let date = self.date.get();
        let selected = match widget {
            WID_SD_DAY => {
                days().zip(1..).for_each(|(text, day)| push(text, day));
                date.day.into()
            }

            WID_SD_MONTH => {
                months()
                    .zip(0..)
                    .for_each(|(text, month)| push(text, month));
                date.month.into()
            }

            WID_SD_YEAR => {
                for i in self.min_year.base()..=self.max_year.base() {
                    push(get_string(STR_JUST_INT, [number(i)]), i);
                }
                date.year.base()
            }

            _ => not_reached(),
        };

        show_drop_down_list(w, list, selected, widget, 0, DropDownOptions::EMPTY);
    }
}

/// An integer as a parameter of a string.
fn number(value: i32) -> StringParameterData<'static> {
    StringParameterData::Integer(i64::from(value).cast_unsigned())
}

impl WindowHandler for SetDateWindow {
    fn on_initial_position(
        &self,
        w: WindowRef,
        sm_width: i16,
        sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        let parent = w.parent().expect("the window has a parent");
        Point {
            x: parent.left() + parent.width() / 2 - i32::from(sm_width) / 2,
            y: parent.top() + parent.height() / 2 - i32::from(sm_height) / 2,
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let bounding_box = |str: &[u8]| get_string_bounding_box(str, FontSize::FS_NORMAL);
        let largest = |texts: &mut dyn Iterator<Item = Vec<u8>>| {
            texts.fold(Dimension::default(), |d, str| maxdim(d, bounding_box(&str)))
        };
        let mut d = match widget {
            WID_SD_DAY => largest(&mut days()),
            WID_SD_MONTH => largest(&mut months()),
            WID_SD_YEAR => {
                // The year converts to `uint64_t`.
                let max_year = i64::from(self.max_year.base()).cast_unsigned();
                let widest = get_param_max_value(max_year, 0, FontSize::FS_NORMAL);
                bounding_box(&get_string(
                    STR_JUST_INT,
                    [StringParameterData::Integer(widest)],
                ))
            }
            _ => return,
        };

        d.width = d.width.wrapping_add(size.padding.width);
        d.height = d.height.wrapping_add(size.padding.height);
        size.size = d;
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let date = self.date.get();
        match widget {
            WID_SD_DAY => {
                let place = u32::from(date.day).wrapping_sub(1);
                get_string(string_after(STR_DAY_NUMBER_1ST, place), [])
            }
            WID_SD_MONTH => get_string(string_after(STR_MONTH_JAN, date.month.into()), []),
            WID_SD_YEAR => get_string(STR_JUST_INT, [number(date.year.base())]),
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_SD_DAY | WID_SD_MONTH | WID_SD_YEAR => self.show_date_drop_down(w, widget),

            WID_SD_SET_DATE => {
                let YearMonthDay { year, month, day } = self.date.get();
                (self.callback)(w, economy_ymd_to_date(year, month, day));
                w.close(0);
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "OnDropdownSelect stores the int in the members' smaller types (date_gui.cpp)"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        let mut date = self.date.get();
        match widget {
            WID_SD_DAY => date.day = index as u8,
            WID_SD_MONTH => date.month = index as u8,
            WID_SD_YEAR => date.year = EconomyYear::from_base(index),
            _ => {}
        }
        self.date.set(date);
        w.set_dirty();
    }
}

/// Widgets for the date setting window.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_SET_DATE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_DATE_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(6, 6, 6),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(6, 6, 6),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_SD_DAY), set_fill(1, 0), set_tool_tip(STR_DATE_DAY_TOOLTIP),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_SD_MONTH), set_fill(1, 0), set_tool_tip(STR_DATE_MONTH_TOOLTIP),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_SD_YEAR), set_fill(1, 0), set_tool_tip(STR_DATE_YEAR_TOOLTIP),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                ncontainer(WidgetType::NWID_SPACER), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_SD_SET_DATE), set_minimal_size(100, 12), set_string_tip(STR_DATE_SET_DATE, STR_DATE_SET_DATE_TOOLTIP),
                ncontainer(WidgetType::NWID_SPACER), set_fill(1, 0),
            end_container(),
        end_container(),
    end_container(),
];

/// `_set_date_desc`: description of the date setting window.
pub(crate) static SET_DATE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_SET_DATE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SET_DATE_WIDGETS,
);

/// `ShowSetDateWindow`: create the new 'set date' window.
/// - `parent`: the parent window, i.e. if this closes we should close too.
/// - `window_number`: number for the window.
/// - `initial_date`: the initial date to show; 0 stands for today.
/// - `years`: the minimum and the maximum year (inclusive) to show in the year dropdown.
/// - `callback`: the callback to call once a date has been selected.
pub(crate) fn show_set_date_window(
    parent: WindowRef,
    window_number: WindowNumber,
    initial_date: EconomyDate,
    years: (EconomyYear, EconomyYear),
    callback: SetDateCallback,
) {
    close_window_by_class(WindowClass::WC_SET_DATE, 0);
    SetDateWindow::open(window_number, parent, initial_date, years, callback);
}
