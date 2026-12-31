/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The GUI for the bottom status bar (`statusbar_gui.cpp`).

use openttd_core::string_type::{StringValidationSetting, StringValidationSettings};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    CalendarTime, CompanyRef, IntervalTimer, NWidgetPart, NewsItem, PAL_NONE, Point, Priority,
    Rect, RectPadding, RustWindowDesc, SPR_UNREAD_NEWS, StatusBarInvalidate, TPeriod, TextStyle,
    TimeoutTimer, Trigger, WidgetID, WidgetSize, WidgetType, WindowCalendarTimer, WindowClass,
    WindowDefaultFlag, WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber, WindowPosition,
    WindowRef, calendar_date, calendar_date_at_start_of_year, centre_bounds, current_text_dir,
    do_autosave, draw_sprite, draw_string, draw_string_in, fill_draw_pixel_info, find_window_by_id,
    get_height, get_param_max_value, get_sprite_size, get_statusbar_news, get_string,
    get_string_bounding_box, gui_zoom, invalidate_window_data, is_valid_company, local_company,
    make_valid, maxdim, new_window, news_item_get_status_text, news_item_headline, pause_mode,
    position_statusbar, reset_object_to_place, scale_gui_trad, screen_size, settings_game,
    show_company_finances, show_last_news_message, toolbar_width, widget_dimensions, with_cur_dpi,
};
use openttd_kernels::openttd::PauseMode;
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_JUST_CURRENCY_LONG, STR_JUST_DATE_LONG, STR_STATUSBAR_AUTOSAVE, STR_STATUSBAR_COMPANY_NAME,
    STR_STATUSBAR_INFINITE_MONEY, STR_STATUSBAR_PAUSED, STR_STATUSBAR_PAUSED_LINK_GRAPH,
    STR_STATUSBAR_SAVING_GAME, STR_STATUSBAR_SPECTATOR, STR_STATUSBAR_TOOLTIP_SHOW_LAST_NEWS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget_id, set_minimal_size, set_resize, set_tool_tip,
};
use openttd_kernels::widgets::{WID_S_LEFT, WID_S_MIDDLE, WID_S_RIGHT};
use std::cell::Cell;

/// Draw the text of a news item into an area, scrolled by a number of pixels. Returns whether some
/// of it is still to come, or there is no room to draw.
fn draw_scrolling_status_text(ni: &NewsItem, scroll_pos: i32, area: Rect) -> bool {
    // Replace newlines and the likes with spaces.
    let message = make_valid(
        &news_item_get_status_text(ni),
        StringValidationSettings::from_element(StringValidationSetting::ReplaceTabCrNlWithSpace),
    );

    let Rect {
        left,
        top,
        right,
        bottom,
    } = area;
    // `FillDrawPixelInfo(&tmp_dpi, left, top, right - left, bottom)`: the last two are a width and a
    // height.
    let drawn = Rect {
        left,
        top,
        right: right - 1,
        bottom: top + bottom - 1,
    };
    let Some(tmp_dpi) = fill_draw_pixel_info(drawn) else {
        return true;
    };

    let bounding_box = get_string_bounding_box(&message, FontSize::FS_NORMAL);
    let width = bounding_box.width.cast_signed();
    let is_rtl = current_text_dir() == TextDirection::TD_RTL;
    let pos = if is_rtl {
        scroll_pos - width
    } else {
        right - scroll_pos - left
    };

    with_cur_dpi(tmp_dpi, || {
        let style = TextStyle {
            colour: TextColour::TC_LIGHT_BLUE,
            align: StringAlignment::SA_LEFT.with(StringAlignment::SA_FORCE),
            ..TextStyle::DEFAULT
        };
        draw_string(pos, i16::MAX.into(), 0, &message, style);
    });

    if is_rtl {
        pos < right - left
    } else {
        pos + width > 0
    }
}

/// Scrolling is finished when counter reaches this value.
const TICKER_STOP: i32 = 1640;
/// Time in ms for reminder notification (red dot on the right) to stay.
const REMINDER_START: i64 = 1350;

/// `StatusBarWindow`.
struct StatusBarWindow {
    /// Whether a save is in progress.
    saving: Cell<bool>,
    /// How far the news have scrolled.
    ticker_scroll: Cell<i32>,
    /// Move information on the ticker slowly from one side to the other.
    _ticker_scroll_interval: IntervalTimer<Self>,
    /// Repaints the bar once the reminder has been shown long enough.
    reminder_timeout: TimeoutTimer<Self>,
    /// Repaints the date.
    _daily_interval: WindowCalendarTimer<Self>,
}

impl StatusBarWindow {
    /// The constructor.
    fn open() {
        new_window(
            &MAIN_STATUS_DESC,
            |w| Self {
                saving: Cell::new(false),
                ticker_scroll: Cell::new(TICKER_STOP),
                _ticker_scroll_interval: IntervalTimer::new(w, 15, Self::scroll_ticker),
                reminder_timeout: TimeoutTimer::new(
                    w,
                    REMINDER_START,
                    |_, w| w.set_widget_dirty(WID_S_MIDDLE),
                    false,
                ),
                _daily_interval: WindowCalendarTimer::new(
                    w,
                    TPeriod {
                        trigger: Trigger::DAY,
                        priority: Priority::NONE,
                    },
                    |_, w| w.set_widget_dirty(WID_S_LEFT),
                ),
            },
            |_, w| {
                w.init_nested(WindowNumber::from_base(0));
                w.reset_flag(WindowFlag::WhiteBorder);
                position_statusbar(Some(w));
            },
        );
    }

    /// The callback of `ticker_scroll_interval`.
    fn scroll_ticker(&self, w: WindowRef, count: u32) {
        if pause_mode().any() {
            return;
        }

        if self.ticker_scroll.get() < TICKER_STOP {
            let scroll = self.ticker_scroll.get().wrapping_add(count.cast_signed());
            self.ticker_scroll.set(scroll);
            w.set_widget_dirty(WID_S_MIDDLE);
        }
    }

    /// Draw the date, the money or the text between them, `tr` being the place for a text.
    fn draw_status(&self, r: Rect, tr: Rect) {
        if self.saving.get() {
            // true when saving is active
            draw_centred(tr, STR_STATUSBAR_SAVING_GAME, StringAlignment::SA_CENTER);
        } else if do_autosave() {
            draw_centred(tr, STR_STATUSBAR_AUTOSAVE, StringAlignment::SA_HOR_CENTER);
        } else if pause_mode().any() {
            let msg = if pause_mode().test(PauseMode::LinkGraph) {
                STR_STATUSBAR_PAUSED_LINK_GRAPH
            } else {
                STR_STATUSBAR_PAUSED
            };
            draw_centred(tr, msg, StringAlignment::SA_HOR_CENTER);
        } else if self.ticker_scroll.get() < TICKER_STOP
            && let Some(ni) = get_statusbar_news()
            && !news_item_headline(ni).is_empty()
        {
            // Draw the scrolling news text
            if !draw_scrolling_status_text(ni, scale_gui_trad(self.ticker_scroll.get()), tr) {
                invalidate_window_data(
                    WindowClass::WC_STATUS_BAR,
                    WindowNumber::from_base(0),
                    StatusBarInvalidate::SBI_NEWS_DELETED.to_underlying().into(),
                    false,
                );
                draw_company_name(tr);
            }
        } else {
            draw_company_name(tr);
        }

        if !self.reminder_timeout.has_fired() {
            let icon_size = get_sprite_size(SPR_UNREAD_NEWS, gui_zoom()).0;
            let x = tr.right - icon_size.width.cast_signed();
            let y = centre_bounds(r.top, r.bottom, icon_size.height.cast_signed());
            draw_sprite(SPR_UNREAD_NEWS, PAL_NONE, x, y, None, gui_zoom());
        }
    }
}

/// Draw a string without parameters in its own colours.
fn draw_centred(tr: Rect, string: StringID, align: StringAlignment) {
    let style = TextStyle {
        align,
        ..TextStyle::DEFAULT
    };
    draw_string_in(tr, &get_string(string, []), style);
}

/// Draw a text in white.
fn draw_white(tr: Rect, str: &[u8]) {
    let style = TextStyle {
        colour: TextColour::TC_WHITE,
        align: StringAlignment::SA_HOR_CENTER,
        ..TextStyle::DEFAULT
    };
    draw_string_in(tr, str, style);
}

/// Draw the name of the player's company, if any. This is the default text.
fn draw_company_name(tr: Rect) {
    let company = local_company(shared());
    if is_valid_company(company) {
        let name = StringParameterData::Integer(company.base().into());
        let style = TextStyle {
            align: StringAlignment::SA_HOR_CENTER,
            ..TextStyle::DEFAULT
        };
        draw_string_in(tr, &get_string(STR_STATUSBAR_COMPANY_NAME, [name]), style);
    }
}

/// A signed number as a parameter of a string.
const fn number(value: i64) -> StringParameterData<'static> {
    StringParameterData::Integer(value.cast_unsigned())
}

impl WindowHandler for StatusBarWindow {
    fn on_initial_position(
        &self,
        _w: WindowRef,
        _sm_width: i16,
        sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        Point {
            x: 0,
            y: screen_size().1 - i32::from(sm_height),
        }
    }

    fn find_window_placement_and_resize(
        &self,
        w: WindowRef,
        _def_width: i32,
        def_height: i32,
        allow_resize: bool,
    ) {
        let def_width = toolbar_width().cast_signed();
        w.base_find_window_placement_and_resize(def_width, def_height, allow_resize);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let text = match widget {
            WID_S_LEFT => {
                let last = calendar_date_at_start_of_year(CalendarTime::MAX_YEAR);
                let last = i64::from(last.base()).cast_unsigned();
                let widest = get_param_max_value(last, 0, FontSize::FS_NORMAL);
                get_string(STR_JUST_DATE_LONG, [StringParameterData::Integer(widest)])
            }

            WID_S_RIGHT => {
                let max_money = CompanyRef::iterate_all()
                    .map(CompanyRef::money)
                    .fold(u32::MAX.into(), i64::max);
                get_string(
                    STR_JUST_CURRENCY_LONG,
                    [number(max_money.wrapping_mul(100))],
                )
            }

            _ => return,
        };

        let mut d = get_string_bounding_box(&text, FontSize::FS_NORMAL);
        d.width = d.width.wrapping_add(size.padding.width);
        d.height = d.height.wrapping_add(size.padding.height);
        size.size = maxdim(d, size.size);
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        let mut tr = r.shrink_across(widget_dimensions().framerect, RectPadding::ZERO);
        tr.top = centre_bounds(r.top, r.bottom, get_height(FontSize::FS_NORMAL));
        match widget {
            WID_S_LEFT => {
                // Draw the date
                let date = number(calendar_date().base().into());
                draw_white(tr, &get_string(STR_JUST_DATE_LONG, [date]));
            }

            WID_S_RIGHT => {
                let company = local_company(shared());
                if company == CompanyID::COMPANY_SPECTATOR {
                    draw_centred(tr, STR_STATUSBAR_SPECTATOR, StringAlignment::SA_HOR_CENTER);
                } else if settings_game().difficulty.infinite_money.get() {
                    draw_centred(
                        tr,
                        STR_STATUSBAR_INFINITE_MONEY,
                        StringAlignment::SA_HOR_CENTER,
                    );
                } else if let Some(c) = CompanyRef::from_valid_id(company) {
                    // Draw company money, if any
                    draw_white(tr, &get_string(STR_JUST_CURRENCY_LONG, [number(c.money())]));
                }
            }

            // Draw status bar
            WID_S_MIDDLE => self.draw_status(r, tr),

            _ => {}
        }
    }

    fn on_invalidate_data(&self, _w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        let data = u8::try_from(data).map(StatusBarInvalidate::from_underlying);
        match data {
            Ok(StatusBarInvalidate::SBI_SAVELOAD_START) => self.saving.set(true),
            Ok(StatusBarInvalidate::SBI_SAVELOAD_FINISH) => self.saving.set(false),
            Ok(StatusBarInvalidate::SBI_SHOW_TICKER) => self.ticker_scroll.set(0),
            Ok(StatusBarInvalidate::SBI_SHOW_REMINDER) => self.reminder_timeout.reset(),
            Ok(StatusBarInvalidate::SBI_NEWS_DELETED) => {
                self.ticker_scroll.set(TICKER_STOP); // reset ticker ...
                self.reminder_timeout.abort(); // ... and reminder
            }
            _ => not_reached(),
        }
    }

    fn on_click(&self, _w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_S_MIDDLE => show_last_news_message(),
            WID_S_RIGHT => {
                let company = local_company(shared());
                if company != CompanyID::COMPANY_SPECTATOR {
                    show_company_finances(company);
                }
            }
            _ => reset_object_to_place(),
        }
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_MAIN_STATUS_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_S_LEFT), set_minimal_size(140, 12), end_container(),
        nwidget_id(WidgetType::WWT_PUSHBTN, Colours::COLOUR_GREY, WID_S_MIDDLE), set_minimal_size(40, 12), set_tool_tip(STR_STATUSBAR_TOOLTIP_SHOW_LAST_NEWS), set_resize(1, 0),
        nwidget_id(WidgetType::WWT_PUSHBTN, Colours::COLOUR_GREY, WID_S_RIGHT), set_minimal_size(140, 12),
    end_container(),
];

/// `_main_status_desc`.
pub(crate) static MAIN_STATUS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_STATUS_BAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::NoFocus).set(WindowDefaultFlag::NoClose),
    NESTED_MAIN_STATUS_WIDGETS,
);

/// `IsNewsTickerShown`: checks whether the news ticker is currently being used.
fn is_news_ticker_shown() -> bool {
    let number = WindowNumber::from_base(0);
    let w = find_window_by_id(WindowClass::WC_STATUS_BAR, number);
    w.and_then(|w| w.with_state(|this: &StatusBarWindow| this.ticker_scroll.get() < TICKER_STOP))
        == Some(true)
}

/// `ShowStatusBar`: show our status bar.
pub(crate) fn show_status_bar() {
    StatusBarWindow::open();
}

/// `IsNewsTickerShown`. It goes with #1510.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_is_news_ticker_shown() -> u8 {
    is_news_ticker_shown().into()
}
