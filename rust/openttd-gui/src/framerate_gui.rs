/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `framerate_gui.cpp`: GUI for displaying framerate/game speed information.

use crate::rail_gui::pip;
use openttd_kernels::gfx_type::{Colours, Fill, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    DISPLAY_ORDER_PFE, Dimension, INVALID_DURATION, IntervalTimer, MILLISECONDS_PER_TICK,
    NUM_FRAMERATE_POINTS, NWidgetPart, PC_BLACK, PC_DARK_GREY, PC_DARK_RED, PFE_MAX_COUNT,
    PerformanceElement, Point, Rect, RustWindowDesc, TIMESTAMP_PRECISION, TextStyle,
    TimingMeasurement, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowCell, WindowClass,
    WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    allocate_window_desc_front, draw_string, expected_rate, framerate_average_duration_ms,
    framerate_num_valid, framerate_rate, get_ai_name, get_element_allocated_memory, get_height,
    get_param_max_digits, get_string, get_string_bounding_box, get_string_id_bounding_box,
    gfx_draw_line, gfx_fill_rect, new_window, resize_window, scale_gui_trad, settings_client,
    widget_dimensions, with_performance_data,
};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_FRAMERATE_AI, STR_FRAMERATE_AVERAGE, STR_FRAMERATE_BYTES_GOOD, STR_FRAMERATE_CAPTION,
    STR_FRAMERATE_CAPTION_SMALL, STR_FRAMERATE_CURRENT, STR_FRAMERATE_DATA_POINTS,
    STR_FRAMERATE_FPS_BAD, STR_FRAMERATE_FPS_GOOD, STR_FRAMERATE_FPS_WARN, STR_FRAMERATE_GAMELOOP,
    STR_FRAMERATE_GRAPH_MILLISECONDS, STR_FRAMERATE_GRAPH_SECONDS, STR_FRAMERATE_MEMORYUSE,
    STR_FRAMERATE_MS_BAD, STR_FRAMERATE_MS_GOOD, STR_FRAMERATE_MS_WARN, STR_FRAMERATE_RATE_BLITTER,
    STR_FRAMERATE_RATE_BLITTER_TOOLTIP, STR_FRAMERATE_RATE_GAMELOOP,
    STR_FRAMERATE_RATE_GAMELOOP_TOOLTIP, STR_FRAMERATE_SPEED_FACTOR,
    STR_FRAMERATE_SPEED_FACTOR_TOOLTIP, STR_FRAMETIME_CAPTION_AI, STR_FRAMETIME_CAPTION_GAMELOOP,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_padding_rect, set_pip,
    set_resize, set_scrollbar, set_text_style, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_FGW_CAPTION, WID_FGW_GRAPH, WID_FRW_ALLOCSIZE, WID_FRW_CAPTION, WID_FRW_INFO_DATA_POINTS,
    WID_FRW_RATE_DRAWING, WID_FRW_RATE_FACTOR, WID_FRW_RATE_GAMELOOP, WID_FRW_SCROLLBAR,
    WID_FRW_TIMES_AVERAGE, WID_FRW_TIMES_CURRENT, WID_FRW_TIMES_NAMES,
};
use std::cell::Cell;

#[rustfmt::skip]
const FRAMERATE_WINDOW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_FRW_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(WidgetDimensions::UNSCALED.frametext), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_FRW_RATE_GAMELOOP), set_tool_tip(STR_FRAMERATE_RATE_GAMELOOP_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_FRW_RATE_DRAWING), set_tool_tip(STR_FRAMERATE_RATE_BLITTER_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_FRW_RATE_FACTOR), set_tool_tip(STR_FRAMERATE_SPEED_FACTOR_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(WidgetDimensions::UNSCALED.frametext), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_FRW_TIMES_NAMES), set_scrollbar(WID_FRW_SCROLLBAR),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_FRW_TIMES_CURRENT), set_scrollbar(WID_FRW_SCROLLBAR),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_FRW_TIMES_AVERAGE), set_scrollbar(WID_FRW_SCROLLBAR),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_FRW_ALLOCSIZE), set_scrollbar(WID_FRW_SCROLLBAR),
                end_container(),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_FRW_INFO_DATA_POINTS), set_fill(1, 0), set_resize(1, 0),
            end_container(),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_FRW_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
        end_container(),
    end_container(),
];

/// `_framerate_display_desc`.
pub(crate) static FRAMERATE_DISPLAY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "framerate_display",
    (0, 0),
    WindowClass::WC_FRAMERATE_DISPLAY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    FRAMERATE_WINDOW_WIDGETS,
);

/// Cached fixed-point display value and colour-coded string ID (`FramerateWindow::CachedDecimal`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CachedDecimal {
    strid: StringID,
    value: u32,
}

impl CachedDecimal {
    /// Zero-initialized value.
    const EMPTY: Self = Self {
        strid: StringID::from_base(0),
        value: 0,
    };

    /// Format a rate (higher is better) against `target`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "matches `(uint32_t)(value * 100)` in framerate_gui.cpp"
    )]
    fn set_rate(&mut self, value: f64, target: f64) {
        let threshold_good = target * 0.95;
        let threshold_bad = target * 2.0 / 3.0;
        self.value = (value * 100.0) as u32;
        self.strid = if value > threshold_good {
            STR_FRAMERATE_FPS_GOOD
        } else if value < threshold_bad {
            STR_FRAMERATE_FPS_BAD
        } else {
            STR_FRAMERATE_FPS_WARN
        };
    }

    /// Format a duration in milliseconds (lower is better) against `target`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "matches `(uint32_t)(value * 100)` in framerate_gui.cpp"
    )]
    fn set_time(&mut self, value: f64, target: f64) {
        let threshold_good = target / 3.0;
        let threshold_bad = target;
        self.value = (value * 100.0) as u32;
        self.strid = if value < threshold_good {
            STR_FRAMERATE_MS_GOOD
        } else if value > threshold_bad {
            STR_FRAMERATE_MS_BAD
        } else {
            STR_FRAMERATE_MS_WARN
        };
    }

    /// Numeric value scaled by 100 (`GetValue`).
    const fn get_value(self) -> u64 {
        self.value as u64
    }

    /// Number of decimal places (`GetDecimals`).
    const DECIMALS: u64 = 2;
}

/// Measure the bounding box of one performance element's label in `FramerateWindow`.
fn element_name_bounding_box(e: PerformanceElement) -> Dimension {
    if e.to_underlying() < PerformanceElement::PFE_AI0.to_underlying() {
        get_string_id_bounding_box(
            StringID::from_base(STR_FRAMERATE_GAMELOOP.base() + u32::from(e.to_underlying())),
            FontSize::FS_NORMAL,
        )
    } else {
        let ai_idx = e.to_underlying() - PerformanceElement::PFE_AI0.to_underlying();
        let name = get_ai_name(ai_idx);
        get_string_bounding_box(
            &get_string(
                STR_FRAMERATE_AI,
                [
                    StringParameterData::Integer(u64::from(ai_idx) + 1),
                    StringParameterData::String(&name),
                ],
            ),
            FontSize::FS_NORMAL,
        )
    }
}

/// Smallest number of elements to display (`FramerateWindow::MIN_ELEMENTS`).
const MIN_ELEMENTS: i32 = 5;

/// `FramerateWindow`.
struct FramerateWindow {
    num_active: Cell<i32>,
    num_displayed: Cell<i32>,
    /// Cached game loop tick rate.
    rate_gameloop: Cell<CachedDecimal>,
    /// Cached drawing frame rate.
    rate_drawing: Cell<CachedDecimal>,
    /// Cached game loop speed factor.
    speed_gameloop: Cell<CachedDecimal>,
    /// Cached short term average times.
    times_shortterm: WindowCell<[CachedDecimal; PFE_MAX_COUNT]>,
    /// Cached long term average times.
    times_longterm: WindowCell<[CachedDecimal; PFE_MAX_COUNT]>,
    /// Update the window on a regular interval (100 ms).
    _update_interval: IntervalTimer<Self>,
}

impl FramerateWindow {
    /// Open `FramerateWindow` (`new FramerateWindow(_framerate_display_desc, number)`).
    fn open(number: WindowNumber) -> WindowRef {
        new_window(
            &FRAMERATE_DISPLAY_DESC,
            |w| Self {
                num_active: Cell::new(0),
                num_displayed: Cell::new(0),
                rate_gameloop: Cell::new(CachedDecimal::EMPTY),
                rate_drawing: Cell::new(CachedDecimal::EMPTY),
                speed_gameloop: Cell::new(CachedDecimal::EMPTY),
                times_shortterm: WindowCell::new([CachedDecimal::EMPTY; PFE_MAX_COUNT]),
                times_longterm: WindowCell::new([CachedDecimal::EMPTY; PFE_MAX_COUNT]),
                _update_interval: IntervalTimer::new(w, 100, |this: &Self, w, _| {
                    this.update_data(w);
                    w.set_dirty();
                }),
            },
            |this, w| {
                w.init_nested(number);
                this.update_data(w);
                this.num_displayed.set(this.num_active.get());

                // Window is always initialised to MIN_ELEMENTS height, resize to contain num_displayed
                let dy = (MIN_ELEMENTS.max(this.num_displayed.get()) - MIN_ELEMENTS)
                    .wrapping_mul(get_height(FontSize::FS_NORMAL));
                resize_window(w, 0, dy, true, true);
            },
        )
    }

    /// Refresh cached framerate and duration statistics (`UpdateData`).
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "NUM_FRAMERATE_POINTS (512) and active element counts fit cleanly"
    )]
    fn update_data(&self, w: WindowRef) {
        let gl_rate = framerate_rate(PerformanceElement::PFE_GAMELOOP);
        let gl_expected = expected_rate(PerformanceElement::PFE_GAMELOOP);
        let mut rate_gl = self.rate_gameloop.get();
        rate_gl.set_rate(gl_rate, gl_expected);
        self.rate_gameloop.set(rate_gl);

        let mut speed_gl = self.speed_gameloop.get();
        speed_gl.set_rate(gl_rate / gl_expected, 1.0);
        self.speed_gameloop.set(speed_gl);

        if w.is_shaded() {
            return; // in small mode, this is everything needed
        }

        let mut rate_draw = self.rate_drawing.get();
        rate_draw.set_rate(
            framerate_rate(PerformanceElement::PFE_DRAWING),
            f64::from(settings_client().gui.refresh_rate.get()),
        );
        self.rate_drawing.set(rate_draw);

        let mut new_active = 0_i32;
        let tick_ms = f64::from(MILLISECONDS_PER_TICK);
        let long_count = NUM_FRAMERATE_POINTS as i32;
        self.times_shortterm.with_mut(|short| {
            self.times_longterm.with_mut(|long| {
                for raw in 0..PerformanceElement::PFE_MAX.to_underlying() {
                    let e = PerformanceElement::from_underlying(raw);
                    short[e.index()].set_time(framerate_average_duration_ms(e, 8), tick_ms);
                    long[e.index()].set_time(framerate_average_duration_ms(e, long_count), tick_ms);
                    if framerate_num_valid(e) > 0 {
                        new_active += 1;
                    }
                }
            });
        });

        if new_active != self.num_active.get() {
            self.num_active.set(new_active);
            let sb = w.scrollbar(WID_FRW_SCROLLBAR);
            sb.set_count(new_active as usize);
            sb.set_capacity(self.num_displayed.get().min(new_active) as usize);
        }
    }

    /// Render a column of formatted average durations (`DrawElementTimesColumn`).
    fn draw_element_times_column(
        &self,
        w: WindowRef,
        r: Rect,
        heading_str: StringID,
        values: &WindowCell<[CachedDecimal; PFE_MAX_COUNT]>,
    ) {
        let sb = w.scrollbar(WID_FRW_SCROLLBAR);
        let mut skip = sb.pos();
        let mut drawable = self.num_displayed.get();
        let mut y = r.top;
        draw_string(
            r.left,
            r.right,
            y,
            &get_string(heading_str, []),
            TextStyle {
                align: StringAlignment::SA_CENTER,
                underline: true,
                ..TextStyle::DEFAULT
            },
        );
        y += get_height(FontSize::FS_NORMAL) + widget_dimensions().vsep_normal;
        let value_style = TextStyle {
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            ..TextStyle::DEFAULT
        };
        for e in DISPLAY_ORDER_PFE {
            if framerate_num_valid(e) == 0 {
                continue;
            }
            if skip > 0 {
                skip -= 1;
            } else {
                let entry = values.with(|vals| vals[e.index()]);
                draw_string(
                    r.left,
                    r.right,
                    y,
                    &get_string(
                        entry.strid,
                        [
                            StringParameterData::Integer(entry.get_value()),
                            StringParameterData::Integer(CachedDecimal::DECIMALS),
                        ],
                    ),
                    value_style,
                );
                y += get_height(FontSize::FS_NORMAL);
                drawable -= 1;
                if drawable == 0 {
                    break;
                }
            }
        }
    }

    /// Render the allocated memory column (`DrawElementAllocationsColumn`).
    fn draw_element_allocations_column(&self, w: WindowRef, r: Rect) {
        let sb = w.scrollbar(WID_FRW_SCROLLBAR);
        let mut skip = sb.pos();
        let mut drawable = self.num_displayed.get();
        let mut y = r.top;
        draw_string(
            r.left,
            r.right,
            y,
            &get_string(STR_FRAMERATE_MEMORYUSE, []),
            TextStyle {
                align: StringAlignment::SA_CENTER,
                underline: true,
                ..TextStyle::DEFAULT
            },
        );
        y += get_height(FontSize::FS_NORMAL) + widget_dimensions().vsep_normal;
        let value_style = TextStyle {
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            ..TextStyle::DEFAULT
        };
        for e in DISPLAY_ORDER_PFE {
            if framerate_num_valid(e) == 0 {
                continue;
            }
            if skip > 0 {
                skip -= 1;
            } else {
                if let Some(value) = get_element_allocated_memory(e) {
                    draw_string(
                        r.left,
                        r.right,
                        y,
                        &get_string(
                            STR_FRAMERATE_BYTES_GOOD,
                            [StringParameterData::Integer(value as u64)],
                        ),
                        value_style,
                    );
                } else {
                    // skip non-script
                }
                y += get_height(FontSize::FS_NORMAL);
                drawable -= 1;
                if drawable == 0 {
                    break;
                }
            }
        }
    }
}

impl WindowHandler for FramerateWindow {
    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_FRW_CAPTION => {
                // When the window is shaded, the caption shows game loop rate and speed factor
                if !w.is_shaded() {
                    return get_string(STR_FRAMERATE_CAPTION, []);
                }
                let rate = self.rate_gameloop.get();
                let speed = self.speed_gameloop.get();
                get_string(
                    STR_FRAMERATE_CAPTION_SMALL,
                    [
                        StringParameterData::Integer(u64::from(rate.strid.base())),
                        StringParameterData::Integer(rate.get_value()),
                        StringParameterData::Integer(CachedDecimal::DECIMALS),
                        StringParameterData::Integer(speed.get_value()),
                        StringParameterData::Integer(CachedDecimal::DECIMALS),
                    ],
                )
            }

            WID_FRW_RATE_GAMELOOP => {
                let rate = self.rate_gameloop.get();
                get_string(
                    STR_FRAMERATE_RATE_GAMELOOP,
                    [
                        StringParameterData::Integer(u64::from(rate.strid.base())),
                        StringParameterData::Integer(rate.get_value()),
                        StringParameterData::Integer(CachedDecimal::DECIMALS),
                    ],
                )
            }

            WID_FRW_RATE_DRAWING => {
                let rate = self.rate_drawing.get();
                get_string(
                    STR_FRAMERATE_RATE_BLITTER,
                    [
                        StringParameterData::Integer(u64::from(rate.strid.base())),
                        StringParameterData::Integer(rate.get_value()),
                        StringParameterData::Integer(CachedDecimal::DECIMALS),
                    ],
                )
            }

            WID_FRW_RATE_FACTOR => {
                let speed = self.speed_gameloop.get();
                get_string(
                    STR_FRAMERATE_SPEED_FACTOR,
                    [
                        StringParameterData::Integer(speed.get_value()),
                        StringParameterData::Integer(CachedDecimal::DECIMALS),
                    ],
                )
            }

            WID_FRW_INFO_DATA_POINTS => get_string(
                STR_FRAMERATE_DATA_POINTS,
                [StringParameterData::Integer(NUM_FRAMERATE_POINTS as u64)],
            ),

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "MIN_ELEMENTS (5), widget offsets, and font metrics are non-negative"
    )]
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let max_digits = StringParameterData::Integer(get_param_max_digits(6, FontSize::FS_NORMAL));
        let decimals = StringParameterData::Integer(CachedDecimal::DECIMALS);
        let fps_good = StringParameterData::Integer(u64::from(STR_FRAMERATE_FPS_GOOD.base()));
        let char_h = get_height(FontSize::FS_NORMAL).cast_unsigned();
        let vsep = widget_dimensions().vsep_normal.cast_unsigned();
        match widget {
            WID_FRW_RATE_GAMELOOP => {
                size.size = get_string_bounding_box(
                    &get_string(
                        STR_FRAMERATE_RATE_GAMELOOP,
                        [fps_good, max_digits, decimals],
                    ),
                    FontSize::FS_NORMAL,
                );
            }
            WID_FRW_RATE_DRAWING => {
                size.size = get_string_bounding_box(
                    &get_string(STR_FRAMERATE_RATE_BLITTER, [fps_good, max_digits, decimals]),
                    FontSize::FS_NORMAL,
                );
            }
            WID_FRW_RATE_FACTOR => {
                size.size = get_string_bounding_box(
                    &get_string(STR_FRAMERATE_SPEED_FACTOR, [max_digits, decimals]),
                    FontSize::FS_NORMAL,
                );
            }

            WID_FRW_TIMES_NAMES => {
                size.size.width = 0;
                size.size.height = char_h + vsep + (MIN_ELEMENTS as u32) * char_h;
                size.resize.width = 0;
                size.fill.height = char_h;
                size.resize.height = char_h;
                for e in DISPLAY_ORDER_PFE {
                    if framerate_num_valid(e) == 0 {
                        continue;
                    }
                    let line_size = element_name_bounding_box(e);
                    size.size.width = size.size.width.max(line_size.width);
                }
            }

            WID_FRW_TIMES_CURRENT | WID_FRW_TIMES_AVERAGE | WID_FRW_ALLOCSIZE => {
                let heading = StringID::from_base(
                    STR_FRAMERATE_CURRENT.base() + (widget - WID_FRW_TIMES_CURRENT) as u32,
                );
                size.size = get_string_id_bounding_box(heading, FontSize::FS_NORMAL);
                let item_size = get_string_bounding_box(
                    &get_string(STR_FRAMERATE_MS_GOOD, [max_digits, decimals]),
                    FontSize::FS_NORMAL,
                );
                size.size.width = size.size.width.max(item_size.width);
                size.size.height += char_h * (MIN_ELEMENTS as u32) + vsep;
                size.resize.width = 0;
                size.fill.height = char_h;
                size.resize.height = char_h;
            }

            _ => {}
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_FRW_TIMES_NAMES => {
                // Render a column of titles for performance element names
                let sb = w.scrollbar(WID_FRW_SCROLLBAR);
                let mut skip = sb.pos();
                let mut drawable = self.num_displayed.get();
                // First line contains headings in the value columns
                let mut y =
                    r.top + get_height(FontSize::FS_NORMAL) + widget_dimensions().vsep_normal;
                for e in DISPLAY_ORDER_PFE {
                    if framerate_num_valid(e) == 0 {
                        continue;
                    }
                    if skip > 0 {
                        skip -= 1;
                    } else {
                        let label = if e.to_underlying()
                            < PerformanceElement::PFE_AI0.to_underlying()
                        {
                            get_string(
                                StringID::from_base(
                                    STR_FRAMERATE_GAMELOOP.base() + u32::from(e.to_underlying()),
                                ),
                                [],
                            )
                        } else {
                            let ai_idx =
                                e.to_underlying() - PerformanceElement::PFE_AI0.to_underlying();
                            let name = get_ai_name(ai_idx);
                            get_string(
                                STR_FRAMERATE_AI,
                                [
                                    StringParameterData::Integer(u64::from(ai_idx) + 1),
                                    StringParameterData::String(&name),
                                ],
                            )
                        };
                        draw_string(r.left, r.right, y, &label, TextStyle::DEFAULT);
                        y += get_height(FontSize::FS_NORMAL);
                        drawable -= 1;
                        if drawable == 0 {
                            break;
                        }
                    }
                }
            }
            WID_FRW_TIMES_CURRENT => {
                // Render short-term average values
                self.draw_element_times_column(w, r, STR_FRAMERATE_CURRENT, &self.times_shortterm);
            }
            WID_FRW_TIMES_AVERAGE => {
                // Render averages of all recorded values
                self.draw_element_times_column(w, r, STR_FRAMERATE_AVERAGE, &self.times_longterm);
            }
            WID_FRW_ALLOCSIZE => {
                self.draw_element_allocations_column(w, r);
            }
            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        if matches!(
            widget,
            WID_FRW_TIMES_NAMES | WID_FRW_TIMES_CURRENT | WID_FRW_TIMES_AVERAGE
        ) {
            // Open time graph windows when clicking detail measurement lines
            let sb = w.scrollbar(WID_FRW_SCROLLBAR);
            let mut line = sb.get_scrolled_row_from_widget(
                pt.y,
                w,
                widget,
                widget_dimensions().vsep_normal + get_height(FontSize::FS_NORMAL),
                -1,
            );
            if line != i32::MAX {
                line += 1;
                // Find the visible line that was clicked
                for e in DISPLAY_ORDER_PFE {
                    if framerate_num_valid(e) > 0 {
                        line -= 1;
                    }
                    if line == 0 {
                        show_frametime_graph_window(e);
                        break;
                    }
                }
            }
        }
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "matches unsigned (current_y - min_y - vsep_normal) / char_h - 1 in framerate_gui.cpp"
    )]
    fn on_resize(&self, w: WindowRef) {
        let wid = w
            .widget(WID_FRW_TIMES_NAMES)
            .expect("FramerateWindow has WID_FRW_TIMES_NAMES");
        // Subtract 1 for headings
        let displayed = (wid
            .current_y()
            .wrapping_sub(wid.min_y())
            .wrapping_sub(widget_dimensions().vsep_normal.cast_unsigned())
            / get_height(FontSize::FS_NORMAL).cast_unsigned())
        .wrapping_sub(1)
        .cast_signed();
        self.num_displayed.set(displayed);
        w.scrollbar(WID_FRW_SCROLLBAR)
            .set_capacity(displayed as usize);
    }
}

#[rustfmt::skip]
const FRAMETIME_GRAPH_WINDOW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_FGW_CAPTION), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(WidgetDimensions::UNSCALED.frametext),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_FGW_GRAPH),
        end_container(),
    end_container(),
];

/// `_frametime_graph_window_desc`.
pub(crate) static FRAMETIME_GRAPH_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "frametime_graph",
    (140, 90),
    WindowClass::WC_FRAMETIME_GRAPH,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    FRAMETIME_GRAPH_WINDOW_WIDGETS,
);

/// Scale and interpolate a value from a source range into a destination range (`Scinterlate`).
const fn scinterlate(dst_min: i64, dst_max: i64, src_min: i64, src_max: i64, value: i64) -> i64 {
    let dst_diff = dst_max.wrapping_sub(dst_min);
    let src_diff = src_max.wrapping_sub(src_min);
    value
        .wrapping_sub(src_min)
        .wrapping_mul(dst_diff)
        .wrapping_div(src_diff)
        .wrapping_add(dst_min)
}

/// Select horizontal scale (half-second units) from the period covered by 60 points.
fn select_horizontal_scale(
    element: PerformanceElement,
    mut range: TimingMeasurement,
    current: i32,
) -> i32 {
    // Determine horizontal scale based on period covered by 60 points
    // (slightly less than 2 seconds at full game speed)
    const HSCALES: [(TimingMeasurement, i32); 5] = [
        (TIMESTAMP_PRECISION * 120, 60),
        (TIMESTAMP_PRECISION * 10, 20),
        (TIMESTAMP_PRECISION * 5, 10),
        (TIMESTAMP_PRECISION * 3, 4),
        (TIMESTAMP_PRECISION, 2),
    ];

    // 60 Hz graphical drawing results in a value of approximately TIMESTAMP_PRECISION,
    // this lands exactly on the scale = 2 vs scale = 4 boundary.
    // To avoid excessive switching of the horizontal scale, bias these performance
    // categories away from this scale boundary.
    if element == PerformanceElement::PFE_DRAWING || element == PerformanceElement::PFE_DRAWWORLD {
        range = range.wrapping_add(range / 2);
    }

    let mut scale = current;
    for &(threshold, candidate) in &HSCALES {
        if range < threshold {
            scale = candidate;
        }
    }
    scale
}

/// Select vertical scale (`TIMESTAMP_PRECISION` units) from the peak value.
#[expect(
    clippy::cast_possible_truncation,
    reason = "all vscales entries (<= 100_000_000) fit in i32"
)]
fn select_vertical_scale(range: TimingMeasurement, current: i32) -> i32 {
    // Determine vertical scale based on peak value (within the horizontal scale + a bit)
    const VSCALES: [TimingMeasurement; 9] = [
        TIMESTAMP_PRECISION * 100,
        TIMESTAMP_PRECISION * 10,
        TIMESTAMP_PRECISION * 5,
        TIMESTAMP_PRECISION,
        TIMESTAMP_PRECISION / 2,
        TIMESTAMP_PRECISION / 5,
        TIMESTAMP_PRECISION / 10,
        TIMESTAMP_PRECISION / 50,
        TIMESTAMP_PRECISION / 200,
    ];
    let mut scale = current;
    for &sc in &VSCALES {
        if range < sc {
            scale = sc as i32;
        }
    }
    scale
}

/// Whether the graphed peak is significantly larger than the average and should be marked.
const fn should_highlight_peak(
    points_drawn: i32,
    peak_value: TimingMeasurement,
    value_sum: TimingMeasurement,
) -> bool {
    points_drawn > 0
        && peak_value > TIMESTAMP_PRECISION / 100
        && 2 * peak_value > 3 * value_sum / points_drawn.cast_unsigned() as u64
}

/// `FrametimeGraphWindow`.
struct FrametimeGraphWindow {
    /// Number of `TIMESTAMP_PRECISION` units vertically.
    vertical_scale: Cell<i32>,
    /// Number of half-second units horizontally.
    horizontal_scale: Cell<i32>,
    /// What element this window renders graph for.
    element: PerformanceElement,
    /// Size of the main graph area (excluding axis labels).
    graph_size: Cell<Dimension>,
    /// Update the scaling on a regular interval (500 ms).
    _update_interval: IntervalTimer<Self>,
}

impl FrametimeGraphWindow {
    /// Open `FrametimeGraphWindow` (`new FrametimeGraphWindow(_frametime_graph_window_desc, number)`).
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "ShowFrametimeGraphWindow guards elem < PFE_MAX (29) and TIMESTAMP_PRECISION / 10 fits in i32"
    )]
    fn open(number: WindowNumber) -> WindowRef {
        new_window(
            &FRAMETIME_GRAPH_WINDOW_DESC,
            |w| Self {
                vertical_scale: Cell::new((TIMESTAMP_PRECISION / 10) as i32),
                horizontal_scale: Cell::new(4),
                element: PerformanceElement::from_underlying(number.base() as u8),
                graph_size: Cell::new(Dimension::default()),
                _update_interval: IntervalTimer::new(w, 500, |this: &Self, _, _| {
                    this.update_scale();
                }),
            },
            |this, w| {
                w.init_nested(number);
                this.update_scale();
            },
        )
    }

    /// Recalculate the graph scaling factors based on current recorded data (`UpdateScale`).
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "NUM_FRAMERATE_POINTS (512) and horizontal_scale (> 0) fit cleanly"
    )]
    fn update_scale(&self) {
        let (horizontal_scale, vertical_scale) = with_performance_data(self.element, |pf| {
            let durations = pf.durations();
            let timestamps = pf.timestamps();
            let num_valid = pf.num_valid();
            let mut point = pf.prev_index();

            let mut lastts = timestamps[point as usize];
            let mut time_sum: TimingMeasurement = 0;
            let mut peak_value: TimingMeasurement = 0;
            let mut count = 0_i32;

            // Sensible default for when too few measurements are available
            let mut hscale = 4_i32;

            for _ in 1..num_valid {
                point -= 1;
                if point < 0 {
                    point = NUM_FRAMERATE_POINTS as i32 - 1;
                }

                let value = durations[point as usize];
                if value == INVALID_DURATION {
                    // Skip gaps in data by pretending time is continuous across them
                    lastts = timestamps[point as usize];
                    continue;
                }
                if value > peak_value {
                    peak_value = value;
                }
                count += 1;

                // Accumulate period of time covered by data
                time_sum = time_sum.wrapping_add(lastts.wrapping_sub(timestamps[point as usize]));
                lastts = timestamps[point as usize];

                // Enough data to select a range and get decent data density
                if count == 60 {
                    hscale = select_horizontal_scale(self.element, time_sum, hscale);
                }

                // End when enough points have been collected and the horizontal scale has been exceeded
                if count >= 60
                    && time_sum >= (hscale + 2) as TimingMeasurement * TIMESTAMP_PRECISION / 2
                {
                    break;
                }
            }

            let vscale = select_vertical_scale(peak_value, self.vertical_scale.get());
            (hscale, vscale)
        });

        self.horizontal_scale.set(horizontal_scale);
        self.vertical_scale.set(vertical_scale);
    }
}

impl WindowHandler for FrametimeGraphWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_FGW_CAPTION => {
                if self.element.to_underlying() < PerformanceElement::PFE_AI0.to_underlying() {
                    return get_string(
                        StringID::from_base(
                            STR_FRAMETIME_CAPTION_GAMELOOP.base()
                                + u32::from(self.element.to_underlying()),
                        ),
                        [],
                    );
                }
                let ai_idx =
                    self.element.to_underlying() - PerformanceElement::PFE_AI0.to_underlying();
                let name = get_ai_name(ai_idx);
                get_string(
                    STR_FRAMETIME_CAPTION_AI,
                    [
                        StringParameterData::Integer(u64::from(ai_idx) + 1),
                        StringParameterData::String(&name),
                    ],
                )
            }
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_FGW_GRAPH {
            let size_ms_label = get_string_bounding_box(
                &get_string(
                    STR_FRAMERATE_GRAPH_MILLISECONDS,
                    [StringParameterData::Integer(100)],
                ),
                FontSize::FS_NORMAL,
            );
            let size_sec_label = get_string_bounding_box(
                &get_string(
                    STR_FRAMERATE_GRAPH_SECONDS,
                    [StringParameterData::Integer(100)],
                ),
                FontSize::FS_NORMAL,
            );

            // Size graph in height to fit at least 10 vertical labels with space between, or at least 100 pixels
            let vsep = widget_dimensions().vsep_normal.cast_unsigned();
            let hsep = widget_dimensions().hsep_normal.cast_unsigned();
            let height = scale_gui_trad(100)
                .cast_unsigned()
                .max(10 * (size_ms_label.height + vsep));
            // Always 2:1 graph area
            let graph_size = Dimension {
                width: 2 * height,
                height,
            };
            self.graph_size.set(graph_size);
            size.size = Dimension {
                width: graph_size.width + size_ms_label.width + hsep,
                height: graph_size.height + size_sec_label.height + vsep,
            };
        }
    }

    fn on_realtime_tick(&self, w: WindowRef, _delta_ms: u32) {
        w.set_dirty();
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_FGW_GRAPH {
            return;
        }
        let geom = GraphGeometry::new(
            r,
            self.graph_size.get(),
            self.horizontal_scale.get(),
            self.vertical_scale.get(),
        );
        geom.draw_axes();

        // Compute graphed polyline and peak inside the data borrow, ending it before drawing.
        let mut points = [Point { x: 0, y: 0 }; NUM_FRAMERATE_POINTS];
        let stats = self.collect_graph_points(&geom, &mut points);

        for seg in points[..stats.num_points].windows(2) {
            gfx_draw_line(seg[0].x, seg[0].y, seg[1].x, seg[1].y, PC_BLACK, 1, 0);
        }

        // If the peak value is significantly larger than the average, mark and label it
        if should_highlight_peak(stats.points_drawn, stats.peak_value, stats.value_sum) {
            geom.draw_peak(stats.peak_value, stats.peak_point);
        }
    }
}

/// Geometry and scales for one paint of `FrametimeGraphWindow`.
struct GraphGeometry {
    r: Rect,
    graph_size: Dimension,
    x_zero: i32,
    x_max: i32,
    y_zero: i32,
    y_max: i32,
    horizontal_scale: i32,
    vertical_scale: i32,
    draw_horz_scale: TimingMeasurement,
    draw_vert_scale: TimingMeasurement,
}

/// Polyline and peak statistics collected from `_pf_data` before drawing.
struct GraphPoints {
    num_points: usize,
    points_drawn: i32,
    peak_value: TimingMeasurement,
    peak_point: Point,
    value_sum: TimingMeasurement,
}

impl GraphGeometry {
    #[expect(clippy::cast_sign_loss, reason = "scales are strictly positive")]
    const fn new(
        r: Rect,
        graph_size: Dimension,
        horizontal_scale: i32,
        vertical_scale: i32,
    ) -> Self {
        Self {
            r,
            graph_size,
            x_zero: r.right - graph_size.width.cast_signed(),
            x_max: r.right,
            y_zero: r.top + graph_size.height.cast_signed(),
            y_max: r.top,
            horizontal_scale,
            vertical_scale,
            draw_horz_scale: horizontal_scale as TimingMeasurement * TIMESTAMP_PRECISION / 2,
            draw_vert_scale: vertical_scale as TimingMeasurement,
        }
    }

    const LABEL_RIGHT: TextStyle = TextStyle {
        colour: TextColour::TC_GREY,
        align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
        underline: false,
        fontsize: FontSize::FS_SMALL,
    };

    const LABEL_LEFT: TextStyle = TextStyle {
        colour: TextColour::TC_GREY,
        align: StringAlignment::SA_LEFT.with(StringAlignment::SA_FORCE),
        underline: false,
        fontsize: FontSize::FS_SMALL,
    };

    /// Draw vertical and horizontal grid lines and axis labels.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "matches integer scaling and Scinterlate casts in framerate_gui.cpp"
    )]
    fn draw_axes(&self) {
        let c_grid = PC_DARK_GREY;
        // Number of `horizontal_scale` units in each horizontal division
        let horz_div_scl: u32 = if self.horizontal_scale <= 20 { 1 } else { 10 };
        // Number of divisions of the horizontal axis
        let horz_divisions: u32 = self.horizontal_scale as u32 / horz_div_scl;
        // Number of divisions of the vertical axis
        let vert_divisions: u32 = 10;

        let small_h = get_height(FontSize::FS_SMALL);
        let hsep = widget_dimensions().hsep_normal;
        let vsep = widget_dimensions().vsep_normal;

        // Draw division lines and labels for the vertical axis
        for division in 0..vert_divisions {
            let y = scinterlate(
                i64::from(self.y_zero),
                i64::from(self.y_max),
                0,
                i64::from(vert_divisions),
                i64::from(division),
            ) as i32;
            gfx_draw_line(self.x_zero, y, self.x_max, y, c_grid, 1, 0);
            if division % 2 == 0 {
                let label = if self.vertical_scale as TimingMeasurement > TIMESTAMP_PRECISION {
                    get_string(
                        STR_FRAMERATE_GRAPH_SECONDS,
                        [StringParameterData::Integer(
                            u64::from(self.vertical_scale as u32) * u64::from(division)
                                / 10
                                / TIMESTAMP_PRECISION,
                        )],
                    )
                } else {
                    get_string(
                        STR_FRAMERATE_GRAPH_MILLISECONDS,
                        [StringParameterData::Integer(
                            u64::from(self.vertical_scale as u32) * u64::from(division) / 10 * 1000
                                / TIMESTAMP_PRECISION,
                        )],
                    )
                };
                draw_string(
                    self.r.left,
                    self.x_zero - hsep,
                    y - small_h,
                    &label,
                    Self::LABEL_RIGHT,
                );
            }
        }

        // Draw division lines and labels for the horizontal axis
        for division in (1..=horz_divisions).rev() {
            let x = scinterlate(
                i64::from(self.x_zero),
                i64::from(self.x_max),
                0,
                i64::from(horz_divisions),
                i64::from(horz_divisions - division),
            ) as i32;
            gfx_draw_line(x, self.y_max, x, self.y_zero, c_grid, 1, 0);
            if division % 2 == 0 {
                draw_string(
                    x,
                    self.x_max,
                    self.y_zero + vsep,
                    &get_string(
                        STR_FRAMERATE_GRAPH_SECONDS,
                        [StringParameterData::Integer(u64::from(
                            division * horz_div_scl / 2,
                        ))],
                    ),
                    Self::LABEL_LEFT,
                );
            }
        }
    }

    /// Draw the red marker and millisecond label for a significant peak.
    fn draw_peak(&self, peak_value: TimingMeasurement, peak_point: Point) {
        let c_peak = PC_DARK_RED;
        let tc_peak = c_peak.to_text_colour();
        gfx_fill_rect(
            Rect {
                left: peak_point.x - 1,
                top: peak_point.y - 1,
                right: peak_point.x + 1,
                bottom: peak_point.y + 1,
            },
            Fill::Opaque(c_peak),
        );
        let value = peak_value * 1000 / TIMESTAMP_PRECISION;
        let small_h = get_height(FontSize::FS_SMALL);
        let hsep = widget_dimensions().hsep_normal;
        let label_y = self.y_max.max(peak_point.y - small_h);
        let label = get_string(
            STR_FRAMERATE_GRAPH_MILLISECONDS,
            [StringParameterData::Integer(value)],
        );
        if peak_point.x - self.x_zero > self.graph_size.width.cast_signed() / 2 {
            draw_string(
                self.x_zero,
                peak_point.x - hsep,
                label_y,
                &label,
                TextStyle {
                    colour: tc_peak,
                    ..Self::LABEL_RIGHT
                },
            );
        } else {
            draw_string(
                peak_point.x + hsep,
                self.x_max,
                label_y,
                &label,
                TextStyle {
                    colour: tc_peak,
                    ..Self::LABEL_LEFT
                },
            );
        }
    }
}

impl FrametimeGraphWindow {
    /// Collect polyline vertices and peak statistics from `_pf_data` into `points`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "matches integer circular indexing and Scinterlate<int64_t> casts in framerate_gui.cpp"
    )]
    fn collect_graph_points(
        &self,
        geom: &GraphGeometry,
        points: &mut [Point; NUM_FRAMERATE_POINTS],
    ) -> GraphPoints {
        with_performance_data(self.element, |pf| {
            let durations = pf.durations();
            let timestamps = pf.timestamps();
            let mut point = pf.prev_index();

            // Position of last rendered data point
            let mut lastpoint = Point {
                x: geom.x_max,
                y: scinterlate(
                    i64::from(geom.y_zero),
                    i64::from(geom.y_max),
                    0,
                    i64::from(geom.vertical_scale),
                    durations[point as usize].cast_signed(),
                ) as i32,
            };
            points[0] = lastpoint;
            let mut num_points = 1_usize;

            // Timestamp of last rendered data point
            let mut lastts = timestamps[point as usize];

            let mut peak_value: TimingMeasurement = 0;
            let mut peak_point = Point { x: 0, y: 0 };
            let mut value_sum: TimingMeasurement = 0;
            let mut time_sum: TimingMeasurement = 0;
            let mut points_drawn = 0_i32;

            for _ in 1..NUM_FRAMERATE_POINTS {
                point -= 1;
                if point < 0 {
                    point = NUM_FRAMERATE_POINTS as i32 - 1;
                }

                let value = durations[point as usize];
                if value == INVALID_DURATION {
                    // Skip gaps in measurements, pretend the data points on each side are continuous
                    lastts = timestamps[point as usize];
                    continue;
                }

                // Use total time period covered for value along horizontal axis
                time_sum = time_sum.wrapping_add(lastts.wrapping_sub(timestamps[point as usize]));
                lastts = timestamps[point as usize];
                // Stop if past the width of the graph
                if time_sum > geom.draw_horz_scale {
                    break;
                }

                // Draw line from previous point to new point
                let newpoint = Point {
                    x: scinterlate(
                        i64::from(geom.x_zero),
                        i64::from(geom.x_max),
                        0,
                        geom.draw_horz_scale.cast_signed(),
                        geom.draw_horz_scale.wrapping_sub(time_sum).cast_signed(),
                    ) as i32,
                    y: scinterlate(
                        i64::from(geom.y_zero),
                        i64::from(geom.y_max),
                        0,
                        geom.draw_vert_scale.cast_signed(),
                        value.cast_signed(),
                    ) as i32,
                };
                if newpoint.x > lastpoint.x {
                    continue; // don't draw backwards
                }
                points[num_points] = newpoint;
                num_points += 1;
                lastpoint = newpoint;

                // Record peak and average value across graphed data
                value_sum = value_sum.wrapping_add(value);
                points_drawn += 1;
                if value > peak_value {
                    peak_value = value;
                    peak_point = newpoint;
                }
            }

            GraphPoints {
                num_points,
                points_drawn,
                peak_value,
                peak_point,
                value_sum,
            }
        })
    }
}

/// `ShowFramerateWindow`: open the general framerate window.
pub(crate) fn show_framerate_window() {
    allocate_window_desc_front(
        &FRAMERATE_DISPLAY_DESC,
        WindowNumber::from_base(0),
        FramerateWindow::open,
    );
}

/// `ShowFrametimeGraphWindow`: open a graph window for a performance element.
fn show_frametime_graph_window(elem: PerformanceElement) {
    if elem.to_underlying() >= PerformanceElement::PFE_MAX.to_underlying() {
        return; // maybe warn?
    }
    allocate_window_desc_front(
        &FRAMETIME_GRAPH_WINDOW_DESC,
        WindowNumber::from_base(i32::from(elem.to_underlying())),
        FrametimeGraphWindow::open,
    );
}

#[cfg(test)]
mod tests {
    use super::{
        CachedDecimal, scinterlate, select_horizontal_scale, select_vertical_scale,
        should_highlight_peak,
    };
    use openttd_kernels::gui_api::{PerformanceElement, TIMESTAMP_PRECISION};
    use openttd_kernels::table::strings::{
        STR_FRAMERATE_FPS_BAD, STR_FRAMERATE_FPS_GOOD, STR_FRAMERATE_FPS_WARN,
        STR_FRAMERATE_MS_BAD, STR_FRAMERATE_MS_GOOD, STR_FRAMERATE_MS_WARN,
    };

    #[test]
    fn scinterlate_maps_forward_and_inverted_axes() {
        assert_eq!(scinterlate(100, 0, 0, 10, 0), 100);
        assert_eq!(scinterlate(100, 0, 0, 10, 5), 50);
        assert_eq!(scinterlate(100, 0, 0, 10, 10), 0);
        assert_eq!(scinterlate(10, 210, 0, 2_000_000, 1_000_000), 110);
    }

    #[test]
    fn select_horizontal_scale_biases_drawing_elements_by_half() {
        // Exactly 0.9s: for PFE_GAMELOOP (< 1s) selects scale 2; for PFE_DRAWING/PFE_DRAWWORLD,
        // range + range / 2 = 1.35s (< 3s) selects scale 4.
        let near_boundary = TIMESTAMP_PRECISION * 9 / 10;
        assert_eq!(
            select_horizontal_scale(PerformanceElement::PFE_GAMELOOP, near_boundary, 4),
            2
        );
        assert_eq!(
            select_horizontal_scale(PerformanceElement::PFE_DRAWING, near_boundary, 4),
            4
        );
        assert_eq!(
            select_horizontal_scale(PerformanceElement::PFE_DRAWWORLD, near_boundary, 4),
            4
        );
        // Above all thresholds keeps current scale.
        assert_eq!(
            select_horizontal_scale(
                PerformanceElement::PFE_GAMELOOP,
                TIMESTAMP_PRECISION * 200,
                10
            ),
            10
        );
    }

    #[test]
    fn select_vertical_scale_picks_tightest_strictly_larger_bucket() {
        assert_eq!(
            select_vertical_scale(TIMESTAMP_PRECISION / 200 - 1, 100_000),
            5_000
        );
        assert_eq!(
            select_vertical_scale(TIMESTAMP_PRECISION / 200, 100_000),
            20_000
        );
        assert_eq!(
            select_vertical_scale(TIMESTAMP_PRECISION * 50, 100_000),
            100_000_000
        );
        // Above max bucket leaves current scale unchanged.
        assert_eq!(
            select_vertical_scale(TIMESTAMP_PRECISION * 100, 50_000),
            50_000
        );
    }

    #[test]
    fn cached_decimal_rate_and_time_thresholds() {
        let mut cd = CachedDecimal::EMPTY;

        cd.set_rate(96.0, 100.0);
        assert_eq!(cd.strid, STR_FRAMERATE_FPS_GOOD);
        assert_eq!(cd.get_value(), 9600);
        assert_eq!(CachedDecimal::DECIMALS, 2);

        // Exact boundary 0.95 is not > 0.95 -> WARN.
        cd.set_rate(95.0, 100.0);
        assert_eq!(cd.strid, STR_FRAMERATE_FPS_WARN);

        cd.set_rate(60.0, 100.0);
        assert_eq!(cd.strid, STR_FRAMERATE_FPS_BAD);

        cd.set_time(8.0, 27.0);
        assert_eq!(cd.strid, STR_FRAMERATE_MS_GOOD);
        assert_eq!(cd.get_value(), 800);

        // Exact boundary target / 3 is not < target / 3 -> WARN.
        cd.set_time(9.0, 27.0);
        assert_eq!(cd.strid, STR_FRAMERATE_MS_WARN);

        cd.set_time(28.0, 27.0);
        assert_eq!(cd.strid, STR_FRAMERATE_MS_BAD);
    }

    #[test]
    fn peak_highlight_predicate_requires_over_10ms_and_1_5x_average() {
        assert!(!should_highlight_peak(0, 50_000, 50_000));
        // Exactly 10ms (TIMESTAMP_PRECISION / 100) is not strictly greater.
        assert!(!should_highlight_peak(10, 10_000, 10_000));
        // 20ms peak with 15ms average -> 2*20 = 40 <= 3*15 = 45 -> false.
        assert!(!should_highlight_peak(10, 20_000, 150_000));
        // 20ms peak with 10ms average -> 2*20 = 40 > 3*10 = 30 -> true.
        assert!(should_highlight_peak(10, 20_000, 100_000));
    }
}
