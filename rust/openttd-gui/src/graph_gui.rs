/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI that shows performance graphs (`graph_gui.cpp`): the graphs of companies with their key, the
//! payment rates, the cargoes of an industry and of a town, and the details of a performance.
//!
//! The original's class `BaseGraphWindow` is a struct that each graph holds. The five graphs of
//! companies are one type, [`CompanyGraphWindow`], and the three of cargoes one over a trait,
//! [`CargoGraph`].
//!
//! `OverflowSafeInt64` is an `i64` with saturating operations. The coordinates that the original
//! keeps in a `uint` are an `i32` with wrapping ones, which has the same bits.

use openttd_core::bitmath_func::{find_last_bit, has_bit64, toggle_bit64};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::{CargoType, CargoTypes, is_valid_cargo_type};
use openttd_kernels::cargotype::SetCargoBitIterator;
use openttd_kernels::company_type::{CompanyID, CompanyMask, MAX_COMPANIES};
use openttd_kernels::economy_type::{SCORE_MAX, ScoreID};
use openttd_kernels::gfx_type::{
    Colours, Fill, FontSize, PixelColour, StringAlignment, TextColour,
};
use openttd_kernels::gui_api::{
    CargoSpecRef, ColourShade, CompanyButtonRows, CompanyRef, DAY_TICKS, Dimension, EconomyYear,
    FrameFlag, FrameFlags, GameState, HISTORY_MONTH, HISTORY_QUARTER, HISTORY_YEAR, HistoryRange,
    IndustryRef, IntervalTimer, NWidContainerFlag, NWidContainerFlags, NWidgetPart, PC_BLACK,
    PC_WHITE, Point, Rect, RectPadding, ResizeWidgetValues, RustWindowDesc, SCORE_INFO,
    SPR_COMPANY_ICON, TIMER_BLINK_INTERVAL, TextStyle, TownRef, WidgetDimensions, WidgetID,
    WidgetRef, WidgetSize, WidgetType, WindowCell, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, allocate_window_desc_front, cargo_spec_get,
    centre_bounds, clamp, clamp_to_u32, draw_company_icon, draw_frame_rect, draw_string,
    draw_string_multi_line_with_clipping, economy_month, economy_year, get_colour_gradient,
    get_currency, get_height, get_param_max_value, get_sprite_size, get_string,
    get_string_bounding_box, get_transported_goods_income, gfx_draw_line, gfx_fill_rect,
    grey_scale, gui_zoom, invalidate_window_data, is_inside_mm, is_valid_company,
    iterate_sorted_cargo_specs, iterate_sorted_standard_cargo_specs, make_background,
    make_company_button_rows, make_vertical, maxdim, new_window, scale_gui_trad, score_part,
    set_window_dirty, settings_client, snd_click_beep, standard_cargo_mask, using_wallclock_units,
    widget_dimensions,
};
use openttd_kernels::industry_type::IndustryID;
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::native_assert;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_COMPANY_NAME_COMPANY_NUM, STR_EMPTY, STR_GRAPH_CARGO_DELIVERED_CAPTION,
    STR_GRAPH_CARGO_DISABLE_ALL, STR_GRAPH_CARGO_ENABLE_ALL, STR_GRAPH_CARGO_PAYMENT_CARGO,
    STR_GRAPH_CARGO_PAYMENT_RATES_CAPTION, STR_GRAPH_CARGO_PAYMENT_RATES_DAYS,
    STR_GRAPH_CARGO_PAYMENT_RATES_SECONDS, STR_GRAPH_CARGO_PAYMENT_RATES_TITLE,
    STR_GRAPH_CARGO_PAYMENT_TOGGLE_CARGO, STR_GRAPH_CARGO_TOOLTIP_DISABLE_ALL,
    STR_GRAPH_CARGO_TOOLTIP_ENABLE_ALL, STR_GRAPH_COMPANY_PERFORMANCE_RATINGS_CAPTION,
    STR_GRAPH_COMPANY_VALUES_CAPTION, STR_GRAPH_INCOME_CAPTION, STR_GRAPH_INDUSTRY_CAPTION,
    STR_GRAPH_INDUSTRY_RANGE_DELIVERED, STR_GRAPH_INDUSTRY_RANGE_PRODUCED,
    STR_GRAPH_INDUSTRY_RANGE_TRANSPORTED, STR_GRAPH_INDUSTRY_RANGE_WAITING, STR_GRAPH_KEY_BUTTON,
    STR_GRAPH_KEY_CAPTION, STR_GRAPH_KEY_COMPANY_SELECTION_TOOLTIP, STR_GRAPH_KEY_TOOLTIP,
    STR_GRAPH_LAST_24_MINUTES_TIME_LABEL, STR_GRAPH_LAST_24_MONTHS, STR_GRAPH_LAST_24_QUARTERS,
    STR_GRAPH_LAST_24_YEARS, STR_GRAPH_LAST_72_MINUTES_TIME_LABEL,
    STR_GRAPH_LAST_288_MINUTES_TIME_LABEL, STR_GRAPH_OPERATING_PROFIT_CAPTION,
    STR_GRAPH_PERFORMANCE_DETAIL_TOOLTIP, STR_GRAPH_SELECT_SCALE, STR_GRAPH_TOGGLE_RANGE,
    STR_GRAPH_TOWN_CARGO_CAPTION, STR_GRAPH_TOWN_RANGE_PRODUCED, STR_GRAPH_TOWN_RANGE_TRANSPORTED,
    STR_GRAPH_X_LABEL_MONTH, STR_GRAPH_X_LABEL_MONTH_YEAR, STR_GRAPH_Y_LABEL,
    STR_GRAPH_Y_LABEL_NUMBER, STR_JUST_COMMA, STR_JUST_CURRENCY_SHORT, STR_MONTH_ABBREV_JAN,
    STR_NULL, STR_PERFORMANCE_DETAIL, STR_PERFORMANCE_DETAIL_AMOUNT_CURRENCY,
    STR_PERFORMANCE_DETAIL_AMOUNT_INT, STR_PERFORMANCE_DETAIL_CARGO_TOOLTIP,
    STR_PERFORMANCE_DETAIL_DELIVERED_TOOLTIP, STR_PERFORMANCE_DETAIL_KEY,
    STR_PERFORMANCE_DETAIL_LOAN_TOOLTIP, STR_PERFORMANCE_DETAIL_MAX_INCOME_TOOLTIP,
    STR_PERFORMANCE_DETAIL_MIN_INCOME_TOOLTIP, STR_PERFORMANCE_DETAIL_MIN_PROFIT_TOOLTIP_PERIODS,
    STR_PERFORMANCE_DETAIL_MIN_PROFIT_TOOLTIP_YEARS, STR_PERFORMANCE_DETAIL_MONEY_TOOLTIP,
    STR_PERFORMANCE_DETAIL_PERCENT, STR_PERFORMANCE_DETAIL_SELECT_COMPANY_TOOLTIP,
    STR_PERFORMANCE_DETAIL_STATIONS_TOOLTIP, STR_PERFORMANCE_DETAIL_TOTAL_TOOLTIP,
    STR_PERFORMANCE_DETAIL_VEHICLES, STR_PERFORMANCE_DETAIL_VEHICLES_TOOLTIP_PERIODS,
    STR_PERFORMANCE_DETAIL_VEHICLES_TOOLTIP_YEARS, STR_TOOLTIP_RESIZE,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::town_type::TownID;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_function, nwidget_id, set_alignment, set_fill,
    set_matrix_data_tip, set_minimal_size, set_padding, set_padding_all, set_resize,
    set_resize_widget_type_tip, set_scrollbar, set_string_tip, set_text_style,
};
use openttd_kernels::widgets::{
    WID_GL_BACKGROUND, WID_GL_FIRST_COMPANY, WID_GL_LAST_COMPANY, WID_GRAPH_BACKGROUND,
    WID_GRAPH_CAPTION, WID_GRAPH_DISABLE_CARGOES, WID_GRAPH_ENABLE_CARGOES, WID_GRAPH_FOOTER,
    WID_GRAPH_GRAPH, WID_GRAPH_HEADER, WID_GRAPH_KEY_BUTTON, WID_GRAPH_MATRIX,
    WID_GRAPH_MATRIX_SCROLLBAR, WID_GRAPH_RANGE_MATRIX, WID_GRAPH_RESIZE, WID_GRAPH_SCALE_MATRIX,
    WID_PHG_DETAILED_PERFORMANCE, WID_PRD_COMPANY_FIRST, WID_PRD_COMPANY_LAST, WID_PRD_SCORE_FIRST,
    WID_PRD_SCORE_LAST,
};
use openttd_kernels::zoom_type::ZoomLevel;
use std::cell::Cell;

/// `_legend_excluded_companies`: bitmask of company indices that shouldn't be drawn.
static LEGEND_EXCLUDED_COMPANIES: GameState<CompanyMask> = GameState::new(CompanyMask::EMPTY);

/// Value used for a datapoint that shouldn't be drawn.
const INVALID_DATAPOINT: i64 = i64::MAX;
/// Used to determine if the previous point was drawn: `UINT_MAX`, as the coordinates are here.
const INVALID_DATAPOINT_POS: i32 = -1;

/// The biggest double that when cast to `int64_t` still fits in a `int64_t`.
const INT64_MAX_IN_DOUBLE: f64 = to_double(i64::MAX - 512);

#[expect(
    clippy::cast_possible_truncation,
    reason = "static_cast<int64_t>(INT64_MAX_IN_DOUBLE) (graph_gui.cpp)"
)]
const _: () = assert!((INT64_MAX_IN_DOUBLE as i64) < i64::MAX);

/// `(double)value`, of an `int64_t`.
#[expect(
    clippy::cast_precision_loss,
    reason = "the graphs scale their int64_t values in double (graph_gui.cpp)"
)]
const fn to_double(value: i64) -> f64 {
    value as f64
}

/// `_legend_excluded_companies`.
#[expect(unsafe_code, reason = "loads the module's static")]
fn legend_excluded_companies() -> CompanyMask {
    // SAFETY: The contract of `GameState`; the load takes no reference.
    unsafe { LEGEND_EXCLUDED_COMPANIES.get().read() }
}

/// A number as a parameter of a text.
fn number(value: impl Into<i64>) -> StringParameterData<'static> {
    StringParameterData::Integer(value.into().cast_unsigned())
}

/// A string as a parameter of a text.
fn string(value: StringID) -> StringParameterData<'static> {
    number(value.base())
}

/// `_current_text_dir == TD_RTL`.
fn is_rtl() -> bool {
    current_text_dir() == TextDirection::TD_RTL
}

/// `GetStringBoundingBox` of a string without parameters.
fn bounding_box_of(str: StringID, size: FontSize) -> Dimension {
    get_string_bounding_box(&get_string(str, []), size)
}

/// `GfxFillRect(left, top, right, bottom, colour)`.
fn fill_rect(left: i32, top: i32, right: i32, bottom: i32, colour: PixelColour) {
    let rect = Rect {
        left,
        top,
        right,
        bottom,
    };
    gfx_fill_rect(rect, Fill::Opaque(colour));
}

/// `DrawString` over a rectangle.
fn draw_string_in(rect: Rect, str: &[u8], style: TextStyle) {
    draw_string(rect.left, rect.right, rect.top, str, style);
}

/// The companies that could exist.
fn all_companies() -> impl Iterator<Item = CompanyID> {
    (CompanyID::Begin.base()..MAX_COMPANIES).map(CompanyID::from_base)
}

/// The place of a widget among those from `first` to `last`, as an ID of that kind.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "IsInsideMM takes the int widget as size_t (core/math_func.hpp); (CompanyID)(widget - WID_GL_FIRST_COMPANY) and (ScoreID)(widget - WID_PRD_SCORE_FIRST) (graph_gui.cpp)"
)]
fn place_among(widget: WidgetID, first: WidgetID, last: WidgetID) -> Option<u8> {
    is_inside_mm(widget as usize, first as usize, (last + 1) as usize)
        .then(|| (widget - first) as u8)
}

/// The button of a company in a row that begins with `first`.
fn company_button(first: WidgetID, company: CompanyID) -> WidgetID {
    first + WidgetID::from(company.base())
}

// GRAPH LEGEND

/// `GraphLegendWindow`.
struct GraphLegendWindow;

impl GraphLegendWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &GRAPH_LEGEND_DESC,
            |_| Self,
            |this, w| {
                w.init_nested(window_number);

                for c in all_companies() {
                    if !legend_excluded_companies().test(c) {
                        w.lower_widget(company_button(WID_GL_FIRST_COMPANY, c));
                    }

                    this.on_invalidate_data(w, i32::from(c.base()), true);
                }
            },
        )
    }
}

impl WindowHandler for GraphLegendWindow {
    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        let Some(cid) = place_among(widget, WID_GL_FIRST_COMPANY, WID_GL_LAST_COMPANY) else {
            return;
        };
        let cid = CompanyID::from_base(cid);

        if !is_valid_company(cid) {
            return;
        }

        let rtl = is_rtl();
        let dimensions = widget_dimensions();

        let ir = r.shrink(dimensions.framerect);
        let (d, _) = get_sprite_size(SPR_COMPANY_ICON, gui_zoom());
        let (width, height) = (d.width.cast_signed(), d.height.cast_signed());
        let left = if rtl { ir.right - width } else { ir.left };
        draw_company_icon(cid, left, centre_bounds(ir.top, ir.bottom, height));

        let tr = ir.indent(width + dimensions.hsep_normal, rtl);
        let company = number(cid.base());
        draw_string(
            tr.left,
            tr.right,
            centre_bounds(tr.top, tr.bottom, get_height(FontSize::FS_NORMAL)),
            &get_string(STR_COMPANY_NAME_COMPANY_NUM, [company, company]),
            TextStyle {
                colour: if legend_excluded_companies().test(cid) {
                    TextColour::TC_BLACK
                } else {
                    TextColour::TC_WHITE
                },
                ..TextStyle::DEFAULT
            },
        );
    }

    #[expect(unsafe_code, reason = "stores to the module's static")]
    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        let Some(company) = place_among(widget, WID_GL_FIRST_COMPANY, WID_GL_LAST_COMPANY) else {
            return;
        };

        // SAFETY: The contract of `GameState`; the borrow ends with the statement.
        unsafe { (*LEGEND_EXCLUDED_COMPANIES.get()).flip(CompanyID::from_base(company)) };
        w.toggle_widget_lowered_state(widget);
        w.set_dirty();
        for class in [
            WindowClass::WC_INCOME_GRAPH,
            WindowClass::WC_OPERATING_PROFIT,
            WindowClass::WC_DELIVERED_CARGO,
            WindowClass::WC_PERFORMANCE_HISTORY,
            WindowClass::WC_COMPANY_VALUE,
        ] {
            invalidate_window_data(class, WindowNumber::from_base(0), 0, false);
        }

        snd_click_beep();
    }

    #[expect(
        unsafe_code,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "stores to the module's static; static_cast<CompanyID>(data) (graph_gui.cpp)"
    )]
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        let company = CompanyID::from_base(data as u8);
        if is_valid_company(company) {
            return;
        }

        // SAFETY: The contract of `GameState`; the borrow ends with the statement.
        unsafe { (*LEGEND_EXCLUDED_COMPANIES.get()).set(company) };
        w.raise_widget(data + WID_GL_FIRST_COMPANY);
    }
}

/// `MakeNWidgetCompanyLines`: construct a vertical list of buttons, one for each company. Returns a
/// panel with company buttons.
#[expect(
    clippy::cast_possible_truncation,
    reason = "SetMinimalTextLines takes the uint padding as uint8_t (widget_type.h)"
)]
fn make_nwidget_company_lines() -> WidgetRef {
    let vert = make_vertical(NWidContainerFlags::from_element(
        NWidContainerFlag::EqualSize,
    ));
    vert.set_unscaled_padding(RectPadding {
        left: 2,
        top: 2,
        right: 2,
        bottom: 2,
    });
    let (sprite, _) = get_sprite_size(SPR_COMPANY_ICON, ZoomLevel::Normal);
    let padding = WidgetDimensions::UNSCALED.framerect.vertical();

    for widnum in WID_GL_FIRST_COMPANY..=WID_GL_LAST_COMPANY {
        let panel = make_background(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, widnum);
        panel.set_minimal_size(246, sprite.height + padding);
        panel.set_minimal_text_lines(1, padding as u8, FontSize::FS_NORMAL);
        panel.set_fill(1, 1);
        panel.set_tool_tip(STR_GRAPH_KEY_COMPANY_SELECTION_TOOLTIP);
        vert.add(panel);
    }
    vert
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_GRAPH_LEGEND_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_GRAPH_KEY_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_GL_BACKGROUND),
        nwidget_function(|| Some(make_nwidget_company_lines())),
    end_container(),
];

/// `_graph_legend_desc`.
pub(crate) static GRAPH_LEGEND_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "graph_legend",
    (0, 0),
    WindowClass::WC_GRAPH_LEGEND,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_GRAPH_LEGEND_WIDGETS,
);

/// `ShowGraphLegend`.
fn show_graph_legend() {
    let number = WindowNumber::from_base(0);
    allocate_window_desc_front(&GRAPH_LEGEND_DESC, number, GraphLegendWindow::open);
}

/// `ValuesInterval`: contains the interval of a graph's data.
#[derive(Clone, Copy)]
struct ValuesInterval {
    /// Highest value of this interval. Must be zero or greater.
    highest: i64,
    /// Lowest value of this interval. Must be zero or less.
    lowest: i64,
}

// BASE OF GRAPHS

const GRAPH_MAX_DATASETS: usize = 64;
const GRAPH_BASE_COLOUR: PixelColour = grey_scale(2);
const GRAPH_GRID_COLOUR: PixelColour = grey_scale(3);
const GRAPH_AXIS_LINE_COLOUR: PixelColour = grey_scale(1);
const GRAPH_ZERO_LINE_COLOUR: PixelColour = grey_scale(8);
const GRAPH_YEAR_LINE_COLOUR: PixelColour = grey_scale(5);
/// Number of months displayed in the graph.
const GRAPH_NUM_MONTHS: u8 = 24;
/// Number of steps on Payment rate graph.
const GRAPH_PAYMENT_RATE_STEPS: u8 = 20;
/// X-axis step label for cargo payment rates "Days in transit".
const PAYMENT_GRAPH_X_STEP_DAYS: i16 = 10;
/// X-axis step label for cargo payment rates "Seconds in transit".
const PAYMENT_GRAPH_X_STEP_SECONDS: i16 = 20;
/// Minutes per economic year.
const ECONOMY_YEAR_MINUTES: i16 = 12;
/// Minutes per economic quarter.
const ECONOMY_QUARTER_MINUTES: i16 = 3;
/// Minutes per economic month.
const ECONOMY_MONTH_MINUTES: i16 = 1;

/// Colour of the graph axis label.
const GRAPH_AXIS_LABEL_COLOUR: TextColour = TextColour::TC_BLACK;

/// Minimal number of horizontal lines to draw.
const MIN_GRAPH_NUM_LINES_Y: i32 = 9;
/// Minimum distance between graph lines.
const MIN_GRID_PIXEL_SIZE: i32 = 20;

// The colours and cost array of GraphDrawer must accommodate both values for cargo and companies.
// So if any are higher, quit.
const _: () = assert!(
    GRAPH_MAX_DATASETS >= CargoType::NUM_CARGO.base() as usize
        && GRAPH_MAX_DATASETS >= MAX_COMPANIES as usize
);

/// `GraphScale`.
struct GraphScale {
    label: StringID,
    month_increment: u8,
    x_values_increment: i16,
    history_range: &'static HistoryRange,
}

impl GraphScale {
    /// A scale, whose months are those of its range.
    const fn new(
        label: StringID,
        x_values_increment: i16,
        history_range: &'static HistoryRange,
    ) -> Self {
        Self {
            label,
            month_increment: history_range.total_division(),
            x_values_increment,
            history_range,
        }
    }
}

static MONTHLY_SCALE_WALLCLOCK: [GraphScale; 3] = [
    GraphScale::new(
        STR_GRAPH_LAST_24_MINUTES_TIME_LABEL,
        ECONOMY_MONTH_MINUTES,
        &HISTORY_MONTH,
    ),
    GraphScale::new(
        STR_GRAPH_LAST_72_MINUTES_TIME_LABEL,
        ECONOMY_QUARTER_MINUTES,
        &HISTORY_QUARTER,
    ),
    GraphScale::new(
        STR_GRAPH_LAST_288_MINUTES_TIME_LABEL,
        ECONOMY_YEAR_MINUTES,
        &HISTORY_YEAR,
    ),
];

static MONTHLY_SCALE_CALENDAR: [GraphScale; 3] = [
    GraphScale::new(
        STR_GRAPH_LAST_24_MONTHS,
        ECONOMY_MONTH_MINUTES,
        &HISTORY_MONTH,
    ),
    GraphScale::new(
        STR_GRAPH_LAST_24_QUARTERS,
        ECONOMY_QUARTER_MINUTES,
        &HISTORY_QUARTER,
    ),
    GraphScale::new(STR_GRAPH_LAST_24_YEARS, ECONOMY_YEAR_MINUTES, &HISTORY_YEAR),
];

/// `DataSet`.
struct DataSet {
    values: [i64; GRAPH_NUM_MONTHS as usize],
    colour: PixelColour,
    exclude_bit: u8,
    range_bit: u8,
    dash: u8,
}

impl DataSet {
    /// A solid line of zeroes in the first range.
    const fn new(colour: PixelColour, exclude_bit: u8) -> Self {
        Self {
            values: [0; GRAPH_NUM_MONTHS as usize],
            colour,
            exclude_bit,
            range_bit: 0,
            dash: 0,
        }
    }
}

/// `BaseGraphWindow`: what every graph has.
struct BaseGraphWindow {
    /// Bitmask of datasets hidden by the player.
    excluded_data: Cell<u64>,
    /// Bitmask of ranges hidden by the player.
    excluded_range: Cell<u64>,
    /// Bitmask of ranges that are not available for the current data.
    masked_range: u64,
    num_on_x_axis: Cell<u8>,
    num_vert_lines: u8,

    // The starting month and year that values are plotted against.
    month: Cell<u8>,
    year: Cell<EconomyYear>,
    /// Month increment between vertical lines. Must be divisor of 12.
    month_increment: Cell<u8>,

    /// Should we draw months and years on the time axis?
    draw_dates: bool,

    // These values are used if the graph is being plotted against values rather than the dates
    // specified by month and year.
    x_values_reversed: bool,
    x_values_increment: Cell<i16>,

    format_str_y_axis: StringID,

    data: WindowCell<Vec<DataSet>>,

    ranges: &'static [StringID],
    scales: Cell<&'static [GraphScale]>,
    selected_scale: Cell<u8>,

    /// Data set that should be highlighted, or `UINT8_MAX` for none.
    highlight_data: Cell<u8>,
    /// Data range that should be highlighted, or `UINT8_MAX` for none.
    highlight_range: Cell<u8>,
    /// Current state of highlight, toggled every `TIMER_BLINK_INTERVAL` period.
    highlight_state: Cell<bool>,
}

/// Where a graph draws its data.
struct DataField {
    /// The rectangle of the graph without its labels.
    r: Rect,
    rtl: bool,
    /// The way from one vertical grid line to the next.
    x_sep: i32,
    /// Distance from the top of the graph to the x axis.
    x_axis_offset: i32,
    interval_size: i64,
}

impl BaseGraphWindow {
    /// The member initializers, for a graph whose values in time are quarters.
    fn new(format_str_y_axis: StringID) -> Self {
        Self {
            excluded_data: Cell::new(0),
            excluded_range: Cell::new(0),
            masked_range: 0,
            num_on_x_axis: Cell::new(GRAPH_NUM_MONTHS),
            num_vert_lines: GRAPH_NUM_MONTHS,
            month: Cell::new(0),
            year: Cell::new(EconomyYear::from_base(0)),
            month_increment: Cell::new(3),
            draw_dates: !using_wallclock_units(false),
            x_values_reversed: true,
            x_values_increment: Cell::new(ECONOMY_QUARTER_MINUTES),
            format_str_y_axis,
            data: WindowCell::new(Vec::new()),
            ranges: &[],
            scales: Cell::new(&[]),
            selected_scale: Cell::new(0),
            highlight_data: Cell::new(u8::MAX),
            highlight_range: Cell::new(u8::MAX),
            highlight_state: Cell::new(false),
        }
    }

    /// The members of a graph of the months of a history, with one label for each of its ranges.
    fn of_history(ranges: &'static [StringID], masked_range: u64) -> Self {
        Self {
            masked_range,
            month_increment: Cell::new(1),
            x_values_increment: Cell::new(ECONOMY_MONTH_MINUTES),
            ranges,
            ..Self::new(STR_JUST_COMMA)
        }
    }

    /// The body of the constructor.
    fn construct() {
        set_window_dirty(WindowClass::WC_GRAPH_LEGEND, WindowNumber::from_base(0));
    }

    /// `GetDataSetRange`: get appropriate part of dataset values for the current number of
    /// horizontal points.
    fn get_data_set_range<'a>(&self, dataset: &'a DataSet) -> &'a [i64] {
        &dataset.values[..usize::from(self.num_on_x_axis.get())]
    }

    /// Whether the player hides a data set, or its range.
    fn is_excluded(&self, dataset: &DataSet) -> bool {
        has_bit64(self.excluded_data.get(), dataset.exclude_bit)
            || has_bit64(self.excluded_range.get(), dataset.range_bit)
    }

    /// `GetValuesInterval`: get the interval that contains the graph's data. Excluded data is
    /// ignored to show smaller values in better detail when disabling higher ones.
    /// `num_hori_lines` is the number of horizontal lines to be drawn. Returns highest and lowest
    /// values of the graph (ignoring disabled data).
    #[expect(
        clippy::cast_possible_truncation,
        reason = "GetValuesInterval computes the grids in double and casts them to int and int64_t (graph_gui.cpp)"
    )]
    fn get_values_interval(&self, num_hori_lines: i32) -> ValuesInterval {
        native_assert!(num_hori_lines > 0);

        let (mut highest, mut lowest) = (i64::MIN, i64::MAX);

        self.data.with(|data| {
            for dataset in data.iter().filter(|dataset| !self.is_excluded(dataset)) {
                for &datapoint in self.get_data_set_range(dataset) {
                    if datapoint != INVALID_DATAPOINT {
                        highest = highest.max(datapoint);
                        lowest = lowest.min(datapoint);
                    }
                }
            }
        });

        // Always include zero in the shown range.
        let mut abs_lower = if lowest > 0 {
            0.0
        } else {
            to_double(lowest.saturating_abs())
        };
        let mut abs_higher = if highest < 0 { 0.0 } else { to_double(highest) };

        // Prevent showing values too close to the graph limits.
        abs_higher = (11.0 * abs_higher) / 10.0;
        abs_lower = (11.0 * abs_lower) / 10.0;

        let mut num_pos_grids;
        let grid_size;

        if abs_lower != 0.0 || abs_higher != 0.0 {
            // The number of grids to reserve for the positive part is:
            num_pos_grids = (0.5
                + f64::from(num_hori_lines) * abs_higher / (abs_higher + abs_lower))
                .floor() as i32;

            // If there are any positive or negative values, force that they have at least one grid.
            if num_pos_grids == 0 && abs_higher != 0.0 {
                num_pos_grids += 1;
            }
            if num_pos_grids == num_hori_lines && abs_lower != 0.0 {
                num_pos_grids -= 1;
            }

            // Get the required grid size for each side and use the maximum one.
            let to_int = |abs: f64| {
                if abs > INT64_MAX_IN_DOUBLE {
                    i64::MAX
                } else {
                    abs as i64
                }
            };

            let mut grid_size_higher = 0;
            if abs_higher > 0.0 {
                let grids = i64::from(num_pos_grids);
                grid_size_higher = to_int(abs_higher).saturating_add(grids).saturating_sub(1);
                grid_size_higher /= grids;
            }

            let mut grid_size_lower = 0;
            if abs_lower > 0.0 {
                let (lines, grids) = (i64::from(num_hori_lines), i64::from(num_pos_grids));
                grid_size_lower = to_int(abs_lower)
                    .saturating_add(lines)
                    .saturating_sub(grids)
                    .saturating_sub(1);
                grid_size_lower /= lines - grids;
            }

            grid_size = grid_size_higher.max(grid_size_lower);
        } else {
            // If both values are zero, show an empty graph.
            num_pos_grids = num_hori_lines / 2;
            grid_size = 1;
        }

        ValuesInterval {
            highest: grid_size.saturating_mul(i64::from(num_pos_grids)),
            lowest: grid_size.saturating_mul(i64::from(-(num_hori_lines - num_pos_grids))),
        }
    }

    /// The label of a value on the y axis.
    fn y_label(&self, value: i64) -> Vec<u8> {
        let format = string(self.format_str_y_axis);
        get_string(STR_GRAPH_Y_LABEL, [format, number(value)])
    }

    /// `GetYLabelWidth`: get width for Y labels. `current_interval` is the interval that contains
    /// all of the graph data, and `num_hori_lines` the number of horizontal lines to be drawn.
    fn get_y_label_width(&self, current_interval: ValuesInterval, num_hori_lines: i32) -> u32 {
        let ValuesInterval { highest, lowest } = current_interval;
        // draw text strings on the y axis
        let mut y_label = highest;
        let y_label_separation = highest.saturating_sub(lowest) / i64::from(num_hori_lines);

        let mut max_width = 0;

        for _ in 0..=num_hori_lines {
            let d = get_string_bounding_box(&self.y_label(y_label), FontSize::FS_NORMAL);
            max_width = max_width.max(d.width);

            y_label = y_label.wrapping_sub(y_label_separation);
        }

        max_width
    }

    /// `DrawGraph`: actually draw the graph. `r` is the rectangle of the data field of the graph.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "DrawGraph places the x axis in double and casts it to int (graph_gui.cpp)"
    )]
    fn draw_graph(&self, w: WindowRef, mut r: Rect) {
        native_assert!(self.num_vert_lines > 0);
        let num_vert_lines = i32::from(self.num_vert_lines);
        let small_height = get_height(FontSize::FS_SMALL);

        let rtl = is_rtl();

        // Rect r will be adjusted to contain just the graph, with labels being placed outside the
        // area.
        r.top += scale_gui_trad(5) + small_height / 2;
        r.bottom -= if self.draw_dates { 2 } else { 1 } * small_height + scale_gui_trad(4);
        r.left += scale_gui_trad(if rtl { 5 } else { 9 });
        r.right -= scale_gui_trad(if rtl { 9 } else { 5 });

        // Initial number of horizontal lines.
        let mut num_hori_lines = 160 / scale_gui_trad(MIN_GRID_PIXEL_SIZE);
        // For the rest of the height, the number of horizontal lines will increase more slowly.
        let resize = (r.bottom - r.top - 160) / (2 * scale_gui_trad(MIN_GRID_PIXEL_SIZE));
        if resize > 0 {
            num_hori_lines += resize;
        }

        let interval = self.get_values_interval(num_hori_lines);

        let label_width = self
            .get_y_label_width(interval, num_hori_lines)
            .cast_signed();

        if rtl {
            r.right -= label_width;
        } else {
            r.left += label_width;
        }

        let mut x_sep = (r.right - r.left) / num_vert_lines;
        let y_sep = (r.bottom - r.top) / num_hori_lines;

        // Redetermine right and bottom edge of graph to fit with the integer separation values.
        if rtl {
            r.left = r.right - x_sep * num_vert_lines;
        } else {
            r.right = r.left + x_sep * num_vert_lines;
        }
        r.bottom = r.top + y_sep * num_hori_lines;

        let interval_size = interval
            .highest
            .saturating_add(interval.lowest.saturating_abs());
        // Where to draw the X axis. Use floating point to avoid overflowing and results of zero.
        let x_axis_offset = (f64::from(r.bottom - r.top) * to_double(interval.highest)
            / to_double(interval_size)) as i32;

        if rtl {
            x_sep = -x_sep;
        }
        let field = DataField {
            r,
            rtl,
            x_sep,
            x_axis_offset,
            interval_size,
        };

        self.draw_grid(&field, num_hori_lines, y_sep);

        // Find the largest value that will be drawn.
        if self.num_on_x_axis.get() == 0 {
            return;
        }

        native_assert!(self.num_on_x_axis.get() > 0);

        self.draw_y_labels(&field, interval, num_hori_lines, y_sep, label_width);

        let mut x = if rtl { r.right } else { r.left };
        let y = r.bottom + scale_gui_trad(2);

        // if there are not enough datapoints to fill the graph, align to the right
        x = x.wrapping_add((num_vert_lines - i32::from(self.num_on_x_axis.get())) * x_sep);

        if self.draw_dates {
            self.draw_date_labels(&field, x, y, w.height());
        } else {
            self.draw_value_labels(&field, x, y);
        }

        self.draw_data(&field);
    }

    /// The background of the graph itself, its grid lines and its axes.
    fn draw_grid(&self, field: &DataField, num_hori_lines: i32, y_sep: i32) {
        let &DataField { r, rtl, x_sep, .. } = field;

        // Draw the background of the graph itself.
        fill_rect(r.left, r.top, r.right, r.bottom, GRAPH_BASE_COLOUR);

        // Draw the grid lines.
        let gridline_width = i32::from(widget_dimensions().bevel.top);
        let mut grid_colour = GRAPH_GRID_COLOUR;

        // Don't draw the first line, as that's where the axis will be.
        let mut x = if rtl { r.right } else { r.left }.wrapping_add(x_sep);

        for i in 1..=self.num_vert_lines {
            // If using wallclock units, we separate periods with a lighter line.
            if using_wallclock_units(false) {
                grid_colour = if i.is_multiple_of(4) {
                    GRAPH_YEAR_LINE_COLOUR
                } else {
                    GRAPH_GRID_COLOUR
                };
            }
            let right = x.wrapping_add(gridline_width - 1);
            fill_rect(x, r.top, right, r.bottom, grid_colour);
            x = x.wrapping_add(x_sep);
        }

        // Draw the horizontal grid lines.
        let mut y = r.bottom;
        // The right and the bottom edge of a line from the left to the right.
        let line_right = r.right + gridline_width - 1;

        for _ in 0..=num_hori_lines {
            let line_bottom = y.wrapping_add(gridline_width - 1);
            let (left, right) = if rtl {
                (r.right + 1, r.right + scale_gui_trad(3))
            } else {
                (r.left - scale_gui_trad(3), r.left - 1)
            };
            fill_rect(left, y, right, line_bottom, GRAPH_AXIS_LINE_COLOUR);
            fill_rect(r.left, y, line_right, line_bottom, GRAPH_GRID_COLOUR);
            y = y.wrapping_sub(y_sep);
        }

        // Draw the y axis.
        fill_rect(
            r.left,
            r.top,
            r.left + gridline_width - 1,
            r.bottom + gridline_width - 1,
            GRAPH_AXIS_LINE_COLOUR,
        );

        // Draw the x axis.
        let y = field.x_axis_offset + r.top;
        let line_bottom = y + gridline_width - 1;
        fill_rect(r.left, y, line_right, line_bottom, GRAPH_ZERO_LINE_COLOUR);
    }

    /// Draw text strings on the y axis.
    fn draw_y_labels(
        &self,
        field: &DataField,
        interval: ValuesInterval,
        num_hori_lines: i32,
        y_sep: i32,
        label_width: i32,
    ) {
        let r = field.r;
        let ValuesInterval { highest, lowest } = interval;
        let mut y_label = highest;
        let y_label_separation =
            highest.saturating_sub(lowest).saturating_abs() / i64::from(num_hori_lines);

        let mut y = r.top - get_height(FontSize::FS_SMALL) / 2;
        let (left, right) = if field.rtl {
            let left = r.right + scale_gui_trad(4);
            (left, r.right + label_width + scale_gui_trad(4))
        } else {
            let left = r.left - label_width - scale_gui_trad(4);
            (left, r.left - scale_gui_trad(4))
        };
        let style = TextStyle {
            colour: GRAPH_AXIS_LABEL_COLOUR,
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            ..TextStyle::DEFAULT
        };

        for _ in 0..=num_hori_lines {
            draw_string(left, right, y, &self.y_label(y_label), style);

            y_label = y_label.wrapping_sub(y_label_separation);
            y = y.wrapping_add(y_sep);
        }
    }

    /// Draw x-axis labels and markings for graphs based on financial quarters and years, from the
    /// place `x` and `y`. `bottom` is the height of the window.
    fn draw_date_labels(&self, field: &DataField, mut x: i32, y: i32, bottom: i32) {
        let &DataField { r, rtl, x_sep, .. } = field;
        let gridline_width = i32::from(widget_dimensions().bevel.top);
        let style = TextStyle {
            colour: GRAPH_AXIS_LABEL_COLOUR,
            align: StringAlignment::SA_LEFT,
            ..TextStyle::DEFAULT
        };
        let mut month = self.month.get();
        let mut year = self.year.get();
        for _ in 0..self.num_on_x_axis.get() {
            let next = x.wrapping_add(x_sep);
            let (left, right) = if rtl { (next, x) } else { (x, next) };
            let place = Rect {
                left,
                top: y,
                right,
                bottom,
            };
            let label = Self::month_label(month, number(year.base()));
            let _ = draw_string_multi_line_with_clipping(place, &label, style);

            month = month.wrapping_add(self.month_increment.get());
            if month >= 12 {
                month = 0;
                year = EconomyYear::from_base(year.base() + 1);

                // Draw a lighter grid line between years. Top and bottom adjustments ensure we
                // don't draw over top and bottom horizontal grid lines.
                fill_rect(
                    next,
                    r.top + gridline_width,
                    next.wrapping_add(gridline_width - 1),
                    r.bottom - 1,
                    GRAPH_YEAR_LINE_COLOUR,
                );
            }
            x = next;
        }
    }

    /// The label of a month on the x axis, with its year if it is the first.
    fn month_label(month: u8, year: StringParameterData<'_>) -> Vec<u8> {
        let label = if month == 0 {
            STR_GRAPH_X_LABEL_MONTH_YEAR
        } else {
            STR_GRAPH_X_LABEL_MONTH
        };
        let name = StringID::from_base(STR_MONTH_ABBREV_JAN.base() + u32::from(month));
        get_string(label, [string(name), year])
    }

    /// Draw x-axis labels for graphs not based on quarterly performance (cargo payment rates, and
    /// all graphs when using wallclock units), from the place `x` and `y`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "DrawGraph keeps the int product of the label in a uint16_t (graph_gui.cpp)"
    )]
    fn draw_value_labels(&self, field: &DataField, mut x: i32, y: i32) {
        let x_sep = field.x_sep;
        let increment = self.x_values_increment.get();
        let (mut label, iterator) = if self.x_values_reversed {
            let label = i32::from(increment) * i32::from(self.num_on_x_axis.get());
            (label as u16, increment.wrapping_neg())
        } else {
            (increment.cast_unsigned(), increment)
        };
        let style = TextStyle {
            colour: GRAPH_AXIS_LABEL_COLOUR,
            align: StringAlignment::SA_HOR_CENTER,
            ..TextStyle::DEFAULT
        };

        for _ in 0..self.num_on_x_axis.get() {
            let next = x.wrapping_add(x_sep);
            let (left, right) = if field.rtl { (next, x) } else { (x, next) };
            let str = get_string(STR_GRAPH_Y_LABEL_NUMBER, [number(label)]);
            draw_string(left.wrapping_add(1), right.wrapping_sub(1), y, &str, style);

            label = label.wrapping_add_signed(iterator);
            x = next;
        }
    }

    /// Draw lines and dots.
    fn draw_data(&self, field: &DataField) {
        let highlight_data = self.highlight_data.get();
        let highlight_range = self.highlight_range.get();
        self.data.with(|data| {
            // Draw unhighlighted datasets.
            for dataset in data {
                if dataset.exclude_bit != highlight_data && dataset.range_bit != highlight_range {
                    self.draw_dataset(field, dataset, dataset.colour);
                }
            }

            // If any dataset or range is highlighted, draw separately after the rest so they appear
            // on top of all other data. Highlighted data is only drawn when highlight_state is set,
            // otherwise it is invisible.
            if self.highlight_state.get()
                && (highlight_data != u8::MAX || highlight_range != u8::MAX)
            {
                for dataset in data {
                    if dataset.exclude_bit == highlight_data || dataset.range_bit == highlight_range
                    {
                        self.draw_dataset(field, dataset, PC_WHITE);
                    }
                }
            }
        });
    }

    /// `draw_dataset`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "DrawGraph stores the OverflowSafeInt64 height of a point in the uint y (graph_gui.cpp)"
    )]
    fn draw_dataset(&self, field: &DataField, dataset: &DataSet, colour: PixelColour) {
        let &DataField {
            r,
            rtl,
            x_sep,
            x_axis_offset,
            interval_size,
        } = field;
        if self.is_excluded(dataset) {
            return;
        }

        let thickness = i32::from(settings_client().gui.graph_line_thickness.get());
        let linewidth = scale_gui_trad(thickness);
        let pointwidth = scale_gui_trad(thickness + 1);
        let pointoffs1 = pointwidth / 2;
        let pointoffs2 = pointwidth - pointoffs1;

        // Centre the dot between the grid lines.
        let mut x = if rtl { r.right } else { r.left }.wrapping_add(x_sep / 2);

        // if there are not enough datapoints to fill the graph, align to the right
        let missing = i32::from(self.num_vert_lines) - i32::from(self.num_on_x_axis.get());
        x = x.wrapping_add(missing * x_sep);

        let mut prev_x = INVALID_DATAPOINT_POS;
        let mut prev_y = INVALID_DATAPOINT_POS;

        let dash = scale_gui_trad(i32::from(dataset.dash));
        for &datapoint in self.get_data_set_range(dataset) {
            if datapoint == INVALID_DATAPOINT {
                prev_x = INVALID_DATAPOINT_POS;
                prev_y = INVALID_DATAPOINT_POS;
            } else {
                // Check whether we need to reduce the 'accuracy' of the datapoint value and the
                // highest value to split overflows. And when 'drawing' 'one million' or 'one
                // million and one' there is no significant difference, so the least significant bits
                // can just be removed.
                //
                // If there are more bits needed than would fit in a 32 bits integer, so at about 31
                // bits because of the sign bit, the least significant bits are removed.
                let abs = datapoint.saturating_abs();
                let mult_range = i32::from(find_last_bit(x_axis_offset.cast_unsigned().into()))
                    + i32::from(find_last_bit(abs.cast_unsigned()));
                let reduce_range = (mult_range - 31).max(0);

                // Handle negative values differently (don't shift sign)
                let datapoint = if datapoint < 0 {
                    -(abs >> reduce_range)
                } else {
                    datapoint >> reduce_range
                };
                let height = datapoint.saturating_mul(i64::from(r.bottom - r.top))
                    / (interval_size >> reduce_range);
                let y = i64::from(r.top + x_axis_offset).saturating_sub(height) as i32;

                // Draw the point.
                fill_rect(
                    x.wrapping_sub(pointoffs1),
                    y.wrapping_sub(pointoffs1),
                    x.wrapping_add(pointoffs2),
                    y.wrapping_add(pointoffs2),
                    colour,
                );

                // Draw the line connected to the previous point.
                if prev_x != INVALID_DATAPOINT_POS {
                    gfx_draw_line(prev_x, prev_y, x, y, colour, linewidth, dash);
                }

                prev_x = x;
                prev_y = y;
            }

            x = x.wrapping_add(x_sep);
        }
    }

    /// The callback of `blink_interval`.
    fn blink(&self, w: WindowRef) {
        // If nothing is highlighted then no redraw is needed.
        if self.highlight_data.get() == u8::MAX && self.highlight_range.get() == u8::MAX {
            return;
        }

        // Toggle the highlight state and redraw.
        self.highlight_state.set(!self.highlight_state.get());
        w.set_dirty();
    }

    /// `UpdateMatrixSize`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "static_cast<uint>(std::size(labels)) (graph_gui.cpp)"
    )]
    fn update_matrix_size(
        w: WindowRef,
        widget: WidgetID,
        size: &mut WidgetSize,
        labels: impl ExactSizeIterator<Item = StringID>,
    ) {
        let rows = labels.len();
        size.size = Dimension::default();
        for str in labels {
            size.size = maxdim(size.size, bounding_box_of(str, FontSize::FS_SMALL));
        }

        let framerect = widget_dimensions().framerect;
        size.size.width += framerect.horizontal();
        size.size.height += framerect.vertical();

        // Set fixed height for number of ranges.
        size.size.height *= rows as u32;

        size.resize = Dimension::default();
        let dimension = Dimension {
            width: 1,
            height: clamp_to_u32(rows as u64),
        };
        w.core_widget(widget).set_matrix_dimension(dimension);
    }

    /// `UpdateWidgetSize`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "UpdateWidgetSize passes int values to GetParamMaxValue as uint64_t, and keeps the year it returns in a uint (graph_gui.cpp)"
    )]
    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_GRAPH_RANGE_MATRIX => {
                Self::update_matrix_size(w, widget, size, self.ranges.iter().copied());
            }

            WID_GRAPH_SCALE_MATRIX => {
                let labels = self.scales.get().iter().map(|scale| scale.label);
                Self::update_matrix_size(w, widget, size, labels);
            }

            WID_GRAPH_GRAPH => {
                let width_of = |str: &[u8]| get_string_bounding_box(str, FontSize::FS_NORMAL).width;

                let x_label_width = if self.draw_dates {
                    // Draw x-axis labels and markings for graphs based on financial quarters and
                    // years.
                    let year = i64::from(self.year.get().base()) as u64;
                    let year = get_param_max_value(year, 4, FontSize::FS_SMALL) as u32;
                    (0..12)
                        .map(|month| width_of(&Self::month_label(month, number(year))))
                        .fold(0, u32::max)
                } else {
                    // Draw x-axis labels for graphs not based on quarterly performance (cargo
                    // payment rates).
                    let max_value = (i32::from(self.num_on_x_axis.get()) + 1)
                        * i32::from(self.x_values_increment.get());
                    let max_value = i64::from(max_value) as u64;
                    let max_value = get_param_max_value(max_value, 0, FontSize::FS_SMALL);
                    let max_value = StringParameterData::Integer(max_value);
                    width_of(&get_string(STR_GRAPH_Y_LABEL_NUMBER, [max_value]))
                };

                let y_label_width = width_of(&self.y_label(i64::MAX));

                let scaled = |value: i32| scale_gui_trad(value).cast_unsigned();
                let size = &mut size.size;
                size.width = size.width.max(
                    scaled(5)
                        + y_label_width
                        + u32::from(self.num_vert_lines) * (x_label_width + scaled(5))
                        + scaled(9),
                );
                let lines = 1 + MIN_GRAPH_NUM_LINES_Y * 2 + if self.draw_dates { 3 } else { 1 };
                let lines = (lines * get_height(FontSize::FS_SMALL)).cast_unsigned();
                size.height = size.height.max(scaled(5) + lines + scaled(4));
                size.height = size.height.max(size.width / 3);
            }

            _ => {}
        }
    }

    /// The height of a line of the ranges and of the scales.
    fn line_height() -> i32 {
        let padding = widget_dimensions().framerect.vertical().cast_signed();
        get_height(FontSize::FS_SMALL) + padding
    }

    /// `DrawWidget`.
    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        let framerect = widget_dimensions().framerect;
        let lowered = FrameFlags::from_element(FrameFlag::Lowered);
        let style = |colour| TextStyle {
            colour,
            align: StringAlignment::SA_CENTER,
            underline: false,
            fontsize: FontSize::FS_SMALL,
        };
        match widget {
            WID_GRAPH_GRAPH => self.draw_graph(w, r),

            WID_GRAPH_RANGE_MATRIX => {
                let line_height = Self::line_height();
                let mut line = r.with_height(line_height, false);
                for (index, &str) in (0_u8..).zip(self.ranges) {
                    let is_masked = has_bit64(self.masked_range, index);

                    // Redraw frame if lowered
                    if !has_bit64(self.excluded_range.get(), index) && !is_masked {
                        draw_frame_rect(line, Colours::COLOUR_BROWN, lowered);
                    }

                    let highlighted =
                        self.highlight_state.get() && self.highlight_range.get() == index;
                    let colour = if highlighted {
                        TextColour::TC_WHITE
                    } else {
                        TextColour::TC_BLACK
                    };
                    draw_string_in(line.shrink(framerect), &get_string(str, []), style(colour));

                    if is_masked {
                        let colour =
                            get_colour_gradient(Colours::COLOUR_BROWN, ColourShade::SHADE_DARKER);
                        let inside = line.shrink(widget_dimensions().bevel);
                        gfx_fill_rect(inside, Fill::Checker(colour));
                    }

                    line = line.translate(0, line_height);
                }
            }

            WID_GRAPH_SCALE_MATRIX => {
                let line_height = Self::line_height();
                let scales = self.scales.get();
                let selected = &scales[usize::from(self.selected_scale.get())];
                let mut line = r.with_height(line_height, false);
                for scale in scales {
                    // Redraw frame if selected
                    if selected.month_increment == scale.month_increment {
                        draw_frame_rect(line, Colours::COLOUR_BROWN, lowered);
                    }

                    let label = get_string(scale.label, []);
                    draw_string_in(line.shrink(framerect), &label, style(TextColour::TC_BLACK));

                    line = line.translate(0, line_height);
                }
            }

            _ => {}
        }
    }

    /// The line of the ranges or of the scales at a position.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "HasBit and ToggleBit take the int row as uint8_t (core/bitmath_func.hpp)"
    )]
    fn row_at(w: WindowRef, pt: Point, widget: WidgetID) -> u8 {
        w.get_row_from_widget(pt.y, widget, 0, Self::line_height()) as u8
    }

    /// `OnClick`.
    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        // Clicked on legend?
        match widget {
            WID_GRAPH_KEY_BUTTON => show_graph_legend(),

            WID_GRAPH_RANGE_MATRIX => {
                let row = Self::row_at(w, pt, widget);

                if has_bit64(self.masked_range, row) {
                    return;
                }
                let mut excluded_range = self.excluded_range.get();
                toggle_bit64(&mut excluded_range, row);
                self.excluded_range.set(excluded_range);
                snd_click_beep();
                w.set_dirty();
            }

            WID_GRAPH_SCALE_MATRIX => {
                let row = Self::row_at(w, pt, widget);
                let scale = &self.scales.get()[usize::from(row)];
                if self.selected_scale.get() != row {
                    self.selected_scale.set(row);
                    self.month_increment.set(scale.month_increment);
                    self.x_values_increment.set(scale.x_values_increment);
                    w.invalidate_data(0, true);
                }
            }

            _ => {}
        }
    }

    /// `OnMouseOver`. `get_dataset_index` finds the data set at a height of the list, if the graph
    /// has one.
    fn on_mouse_over(
        &self,
        w: WindowRef,
        pt: Point,
        widget: WidgetID,
        get_dataset_index: impl FnOnce(i32) -> Option<u8>,
    ) {
        // Test if a range should be highlighted.
        let mut new_highlight_range = u8::MAX;
        if widget == WID_GRAPH_RANGE_MATRIX {
            let row = Self::row_at(w, pt, widget);
            if !has_bit64(self.excluded_range.get(), row) {
                new_highlight_range = row;
            }
        }

        // Test if a dataset should be highlighted.
        let mut new_highlight_data = u8::MAX;
        if widget == WID_GRAPH_MATRIX
            && let Some(dataset_index) = get_dataset_index(pt.y)
            && !has_bit64(self.excluded_data.get(), dataset_index)
        {
            new_highlight_data = dataset_index;
        }

        if self.highlight_data.get() == new_highlight_data
            && self.highlight_range.get() == new_highlight_range
        {
            return;
        }

        // Range or data set highlight has changed, set and redraw.
        self.highlight_data.set(new_highlight_data);
        self.highlight_range.set(new_highlight_range);
        self.highlight_state.set(true);
        w.set_dirty();
    }

    /// The month and the year of the first of `nums` values up to now.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "UpdateStatistics stores its int month, which is from 0 to 11, in a TimerGameEconomy::Month (graph_gui.cpp)"
    )]
    fn first_month(&self, nums: u8) -> (EconomyYear, u8) {
        let month_increment = i32::from(self.month_increment.get());
        let mut mo =
            (i32::from(economy_month()) / month_increment - i32::from(nums)) * month_increment;
        let mut yr = economy_year().base();
        while mo < 0 {
            yr -= 1;
            mo += 12;
        }
        (EconomyYear::from_base(yr), mo as u8)
    }
}

/// `BaseCompanyGraphWindow` and the five classes that derive from it, which differ in their
/// description, their y axis and [`get_graph_data`](Self::get_graph_data).
struct CompanyGraphWindow {
    base: BaseGraphWindow,
    /// `GetGraphData`: the value of a company in one of its past quarters.
    get_graph_data: fn(CompanyRef, usize) -> i64,
    _blink_interval: IntervalTimer<Self>,
}

impl CompanyGraphWindow {
    /// The constructor, and `InitializeWindow`.
    fn open(
        desc: &'static RustWindowDesc,
        window_number: WindowNumber,
        format_str_y_axis: StringID,
        get_graph_data: fn(CompanyRef, usize) -> i64,
    ) -> WindowRef {
        new_window(
            desc,
            |w| Self {
                base: BaseGraphWindow::new(format_str_y_axis),
                get_graph_data,
                _blink_interval: IntervalTimer::new(w, TIMER_BLINK_INTERVAL, |this, w, _| {
                    this.base.blink(w);
                }),
            },
            |this, w| {
                BaseGraphWindow::construct();

                // Initialise the dataset
                this.update_statistics(true);

                w.create_nested_tree();

                let footer = if using_wallclock_units(false) {
                    STR_GRAPH_LAST_72_MINUTES_TIME_LABEL
                } else {
                    STR_EMPTY
                };
                w.core_widget(WID_GRAPH_FOOTER).set_string(footer);

                w.finish_init_nested(window_number);
            },
        )
    }

    /// Open the graph of a description, or raise it.
    fn show(
        desc: &'static RustWindowDesc,
        format_str_y_axis: StringID,
        get_graph_data: fn(CompanyRef, usize) -> i64,
    ) {
        allocate_window_desc_front(desc, WindowNumber::from_base(0), |number| {
            Self::open(desc, number, format_str_y_axis, get_graph_data)
        });
    }

    /// `UpdateStatistics`: update the statistics. `initialize` is set to initialize the data
    /// structure.
    fn update_statistics(&self, initialize: bool) {
        let base = &self.base;
        let mut excluded_companies = legend_excluded_companies();

        // Exclude the companies which aren't valid
        for c in all_companies() {
            if !is_valid_company(c) {
                excluded_companies.set(c);
            }
        }

        let nums = CompanyRef::iterate_all().fold(0, |nums: u8, c| {
            base.num_vert_lines.min(nums.max(c.num_valid_stat_ent()))
        });

        let (yr, mo) = base.first_month(nums);
        let excluded_data = u64::from(excluded_companies.base());

        if !initialize
            && base.excluded_data.get() == excluded_data
            && base.num_on_x_axis.get() == nums
            && base.year.get() == yr
            && base.month.get() == mo
        {
            // There's no reason to get new stats
            return;
        }

        base.excluded_data.set(excluded_data);
        base.num_on_x_axis.set(nums);
        base.year.set(yr);
        base.month.set(mo);

        base.data.with_mut(|data| {
            data.clear();
            for k in all_companies() {
                let Some(c) = CompanyRef::from_valid_id(k) else {
                    continue;
                };

                let colour = get_colour_gradient(c.colour(), ColourShade::SHADE_LIGHTER);
                let mut dataset = DataSet::new(colour, k.base());

                let quarters = (0..usize::from(nums)).rev();
                for (value, j) in dataset.values.iter_mut().zip(quarters) {
                    *value = if j >= usize::from(c.num_valid_stat_ent()) {
                        INVALID_DATAPOINT
                    } else {
                        // Ensure we never assign INVALID_DATAPOINT, as that has another meaning.
                        // Instead, use the value just under it. Hopefully nobody will notice.
                        (self.get_graph_data)(c, j).min(INVALID_DATAPOINT - 1)
                    };
                }
                data.push(dataset);
            }
        });
    }
}

impl WindowHandler for CompanyGraphWindow {
    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        self.base.update_widget_size(w, widget, size);
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        self.base.draw_widget(w, r, widget);
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        // Only the graph of performances has this button.
        if widget == WID_PHG_DETAILED_PERFORMANCE {
            show_performance_rating_detail();
        }
        self.base.on_click(w, pt, widget);
    }

    fn on_mouse_over(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        self.base.on_mouse_over(w, pt, widget, |_| None);
    }

    fn on_game_tick(&self, _w: WindowRef) {
        self.update_statistics(false);
    }

    fn on_invalidate_data(&self, _w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        self.update_statistics(true);
    }
}

// OPERATING PROFIT

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_OPERATING_PROFIT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_GRAPH_OPERATING_PROFIT_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_KEY_BUTTON), set_minimal_size(50, 0), set_string_tip(STR_GRAPH_KEY_BUTTON, STR_GRAPH_KEY_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_GRAPH_BACKGROUND),
        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GRAPH_GRAPH), set_minimal_size(576, 160), set_fill(1, 1), set_resize(1, 1),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GRAPH_FOOTER), set_fill(1, 0), set_resize(1, 0), set_padding(2, 0, 2, 0), set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL), set_alignment(StringAlignment::SA_CENTER),
            nwidget_id(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN, WID_GRAPH_RESIZE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_operating_profit_desc`.
pub(crate) static OPERATING_PROFIT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "graph_operating_profit",
    (0, 0),
    WindowClass::WC_OPERATING_PROFIT,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_OPERATING_PROFIT_WIDGETS,
);

/// `ShowOperatingProfitGraph`.
pub(crate) fn show_operating_profit_graph() {
    CompanyGraphWindow::show(&OPERATING_PROFIT_DESC, STR_JUST_CURRENCY_SHORT, |c, j| {
        let economy = c.old_economy(j);
        economy.income().saturating_add(economy.expenses())
    });
}

// INCOME GRAPH

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_INCOME_GRAPH_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_GRAPH_INCOME_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_KEY_BUTTON), set_minimal_size(50, 0), set_string_tip(STR_GRAPH_KEY_BUTTON, STR_GRAPH_KEY_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_GRAPH_BACKGROUND),
        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GRAPH_GRAPH), set_minimal_size(576, 128), set_fill(1, 1), set_resize(1, 1),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GRAPH_FOOTER), set_fill(1, 0), set_resize(1, 0), set_padding(2, 0, 2, 0), set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL), set_alignment(StringAlignment::SA_CENTER),
            nwidget_id(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN, WID_GRAPH_RESIZE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_income_graph_desc`.
pub(crate) static INCOME_GRAPH_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "graph_income",
    (0, 0),
    WindowClass::WC_INCOME_GRAPH,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_INCOME_GRAPH_WIDGETS,
);

/// `ShowIncomeGraph`.
pub(crate) fn show_income_graph() {
    CompanyGraphWindow::show(&INCOME_GRAPH_DESC, STR_JUST_CURRENCY_SHORT, |c, j| {
        c.old_economy(j).income()
    });
}

// DELIVERED CARGO

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_DELIVERED_CARGO_GRAPH_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_GRAPH_CARGO_DELIVERED_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_KEY_BUTTON), set_minimal_size(50, 0), set_string_tip(STR_GRAPH_KEY_BUTTON, STR_GRAPH_KEY_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_GRAPH_BACKGROUND),
        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GRAPH_GRAPH), set_minimal_size(576, 128), set_fill(1, 1), set_resize(1, 1),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GRAPH_FOOTER), set_fill(1, 0), set_resize(1, 0), set_padding(2, 0, 2, 0), set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL), set_alignment(StringAlignment::SA_CENTER),
            nwidget_id(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN, WID_GRAPH_RESIZE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_delivered_cargo_graph_desc`.
pub(crate) static DELIVERED_CARGO_GRAPH_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "graph_delivered_cargo",
    (0, 0),
    WindowClass::WC_DELIVERED_CARGO,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_DELIVERED_CARGO_GRAPH_WIDGETS,
);

/// `ShowDeliveredCargoGraph`.
pub(crate) fn show_delivered_cargo_graph() {
    CompanyGraphWindow::show(&DELIVERED_CARGO_GRAPH_DESC, STR_JUST_COMMA, |c, j| {
        c.old_economy(j).delivered_cargo_sum()
    });
}

// PERFORMANCE HISTORY

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_PERFORMANCE_HISTORY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_GRAPH_COMPANY_PERFORMANCE_RATINGS_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_PHG_DETAILED_PERFORMANCE), set_minimal_size(50, 0), set_string_tip(STR_PERFORMANCE_DETAIL_KEY, STR_GRAPH_PERFORMANCE_DETAIL_TOOLTIP),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_KEY_BUTTON), set_minimal_size(50, 0), set_string_tip(STR_GRAPH_KEY_BUTTON, STR_GRAPH_KEY_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_GRAPH_BACKGROUND),
        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GRAPH_GRAPH), set_minimal_size(576, 224), set_fill(1, 1), set_resize(1, 1),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GRAPH_FOOTER), set_fill(1, 0), set_resize(1, 0), set_padding(2, 0, 2, 0), set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL), set_alignment(StringAlignment::SA_CENTER),
            nwidget_id(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN, WID_GRAPH_RESIZE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_performance_history_desc`.
pub(crate) static PERFORMANCE_HISTORY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "graph_performance",
    (0, 0),
    WindowClass::WC_PERFORMANCE_HISTORY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_PERFORMANCE_HISTORY_WIDGETS,
);

/// `ShowPerformanceHistoryGraph`.
pub(crate) fn show_performance_history_graph() {
    CompanyGraphWindow::show(&PERFORMANCE_HISTORY_DESC, STR_JUST_COMMA, |c, j| {
        c.old_economy(j).performance_history().into()
    });
}

// COMPANY VALUE

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_COMPANY_VALUE_GRAPH_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_GRAPH_COMPANY_VALUES_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_KEY_BUTTON), set_minimal_size(50, 0), set_string_tip(STR_GRAPH_KEY_BUTTON, STR_GRAPH_KEY_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_GRAPH_BACKGROUND),
        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GRAPH_GRAPH), set_minimal_size(576, 224), set_fill(1, 1), set_resize(1, 1),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GRAPH_FOOTER), set_fill(1, 0), set_resize(1, 0), set_padding(2, 0, 2, 0), set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL), set_alignment(StringAlignment::SA_CENTER),
            nwidget_id(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN, WID_GRAPH_RESIZE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_company_value_graph_desc`.
pub(crate) static COMPANY_VALUE_GRAPH_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "graph_company_value",
    (0, 0),
    WindowClass::WC_COMPANY_VALUE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_COMPANY_VALUE_GRAPH_WIDGETS,
);

/// `ShowCompanyValueGraph`.
pub(crate) fn show_company_value_graph() {
    CompanyGraphWindow::show(
        &COMPANY_VALUE_GRAPH_DESC,
        STR_JUST_CURRENCY_SHORT,
        |c, j| c.old_economy(j).company_value(),
    );
}

/// What the classes that derive from `BaseCargoGraphWindow` override. An implementation holds the
/// members that its class adds.
trait CargoGraph: Sized + 'static {
    /// The caption, which takes the number of the window, if the description has none.
    const CAPTION: Option<StringID>;

    /// The class's static `excluded_cargo_types`, which `GetExcludedCargoTypes` returns.
    fn excluded_cargo_types() -> &'static GameState<CargoTypes>;

    /// `GetCargoTypes`.
    fn get_cargo_types(window_number: WindowNumber) -> CargoTypes;

    /// `OnInit`, after that of `BaseCargoGraphWindow`.
    fn on_init(_base: &BaseGraphWindow) {}

    /// `UpdateStatistics`.
    fn update_statistics(this: &CargoGraphWindow<Self>, w: WindowRef, initialize: bool);

    /// `OnInvalidateData`, in GUI scope.
    fn on_invalidate_data(this: &CargoGraphWindow<Self>, w: WindowRef) {
        Self::update_statistics(this, w, true);
    }
}

/// `GetExcludedCargoTypes()`, as a value.
#[expect(unsafe_code, reason = "loads a static of the module")]
fn get_excluded_cargo_types<T: CargoGraph>() -> CargoTypes {
    // SAFETY: The contract of `GameState`; the load takes no reference.
    unsafe { T::excluded_cargo_types().get().read() }
}

/// `BaseCargoGraphWindow`.
struct CargoGraphWindow<T: CargoGraph> {
    base: BaseGraphWindow,
    /// Pixel height of each cargo type row.
    line_height: Cell<u32>,
    /// Width of legend 'blob'.
    legend_width: Cell<i32>,
    /// Cargo types that can be selected.
    cargo_types: Cell<CargoTypes>,
    _blink_interval: IntervalTimer<Self>,
    /// The members of the derived class.
    _derived: T,
}

impl<T: CargoGraph> CargoGraphWindow<T> {
    /// The constructor, and `InitializeWindow`. The footers are for wallclock units and for the
    /// calendar.
    fn open(
        desc: &'static RustWindowDesc,
        number: WindowNumber,
        base: impl FnOnce() -> BaseGraphWindow,
        derived: impl FnOnce(WindowRef) -> T,
        [footer_wallclock, footer_calendar]: [StringID; 2],
    ) -> WindowRef {
        new_window(
            desc,
            |w| Self {
                base: base(),
                line_height: Cell::new(0),
                legend_width: Cell::new(0),
                cargo_types: Cell::new(CargoTypes::default()),
                _blink_interval: IntervalTimer::new(w, TIMER_BLINK_INTERVAL, |this, w, _| {
                    this.base.blink(w);
                }),
                _derived: derived(w),
            },
            |this, w| {
                BaseGraphWindow::construct();
                w.create_nested_tree();

                this.base.excluded_range.set(this.base.masked_range);
                this.cargo_types.set(T::get_cargo_types(number));

                let count = this.cargo_types.get().base().count_ones();
                w.scrollbar(WID_GRAPH_MATRIX_SCROLLBAR)
                    .set_count(count as usize);

                let footer = if using_wallclock_units(false) {
                    footer_wallclock
                } else {
                    footer_calendar
                };
                w.core_widget(WID_GRAPH_FOOTER).set_string(footer);

                w.finish_init_nested(number);

                // Initialise the dataset
                w.invalidate_data(0, true);
            },
        )
    }

    /// `GetExcludedCargoTypes() = cargo_types`, and what follows it.
    fn set_excluded_cargo_types(&self, w: WindowRef, cargo_types: CargoTypes) {
        T::excluded_cargo_types().put(cargo_types);
        self.base.excluded_data.set(cargo_types.base());
        w.set_dirty();
    }

    /// `GetScrolledRowFromWidget` of the list at a height, or none if no row is there.
    fn row_at(w: WindowRef, y: i32) -> Option<usize> {
        let vscroll = w.scrollbar(WID_GRAPH_MATRIX_SCROLLBAR);
        let row = vscroll.get_scrolled_row_from_widget(y, w, WID_GRAPH_MATRIX, 0, -1);
        (row < vscroll.count()).then_some(row.cast_unsigned() as usize)
    }

    /// The cargo in a row of the list.
    fn cargo_in(&self, row: usize) -> Option<CargoType> {
        let cargo_types = self.cargo_types.get();
        iterate_sorted_cargo_specs()
            .map(CargoSpecRef::index)
            .filter(|&cargo| cargo_types.has_bit(cargo))
            .nth(row)
    }
}

impl<T: CargoGraph> WindowHandler for CargoGraphWindow<T> {
    fn on_init(&self, _w: WindowRef) {
        // Width of the legend blob.
        self.legend_width
            .set(get_height(FontSize::FS_SMALL) * 9 / 6);
        T::on_init(&self.base);
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_GRAPH_MATRIX {
            self.base.update_widget_size(w, widget, size);
            return;
        }

        let dimensions = widget_dimensions();
        let framerect = dimensions.framerect;
        size.size.height = BaseGraphWindow::line_height().cast_unsigned();

        for cargo_type in SetCargoBitIterator::new(self.cargo_types.get()) {
            let cs = cargo_spec_get(cargo_type);

            let name = get_string(STR_GRAPH_CARGO_PAYMENT_CARGO, [string(cs.name())]);
            let mut d = get_string_bounding_box(&name, FontSize::FS_NORMAL);
            // colour field
            d.width += (self.legend_width.get() + dimensions.hsep_normal).cast_unsigned();
            d.width += framerect.horizontal();
            d.height += framerect.vertical();
            size.size = maxdim(d, size.size);
        }

        let line_height = size.size.height;
        self.line_height.set(line_height);
        // Default number of cargo types in most climates.
        size.size.height = line_height * 11;
        size.resize.width = 0;
        size.resize.height = line_height;
        size.fill.height = line_height;
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_GRAPH_MATRIX {
            self.base.draw_widget(w, r, widget);
            return;
        }

        let rtl = is_rtl();
        let dimensions = widget_dimensions();
        let base = &self.base;

        let vscroll = w.scrollbar(WID_GRAPH_MATRIX_SCROLLBAR);
        let mut pos = vscroll.pos();
        let mut max = pos + vscroll.cap();

        let line_height = self.line_height.get().cast_signed();
        let mut line = r.with_height(line_height, false);
        let cargo_types = self.cargo_types.get();

        for cs in iterate_sorted_cargo_specs() {
            if !cargo_types.has_bit(cs.index()) {
                continue;
            }

            pos -= 1;
            if pos >= 0 {
                continue;
            }
            max -= 1;
            if max < 0 {
                break;
            }

            let index = cs.index().base();
            let lowered = !has_bit64(base.excluded_data.get(), index);

            // Redraw frame if lowered
            if lowered {
                let flags = FrameFlags::from_element(FrameFlag::Lowered);
                draw_frame_rect(line, Colours::COLOUR_BROWN, flags);
            }

            let text = line.shrink(dimensions.framerect);

            // Cargo-colour box with outline
            let cargo = text.with_width(self.legend_width.get(), rtl);
            gfx_fill_rect(cargo, Fill::Opaque(PC_BLACK));
            let pc = if base.highlight_data.get() != index {
                cs.legend_colour()
            } else if base.highlight_state.get() {
                PC_WHITE
            } else {
                PC_BLACK
            };
            gfx_fill_rect(cargo.shrink(dimensions.bevel), Fill::Opaque(pc));

            // Cargo name
            draw_string_in(
                text.indent(self.legend_width.get() + dimensions.hsep_normal, rtl),
                &get_string(STR_GRAPH_CARGO_PAYMENT_CARGO, [string(cs.name())]),
                TextStyle::DEFAULT,
            );

            line = line.translate(0, line_height);
        }
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match T::CAPTION {
            Some(caption) if widget == WID_GRAPH_CAPTION => {
                get_string(caption, [number(w.window_number().base())])
            }

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_GRAPH_ENABLE_CARGOES => {
                // Remove all cargoes from the excluded lists.
                self.set_excluded_cargo_types(w, CargoTypes::default());
            }

            WID_GRAPH_DISABLE_CARGOES => {
                // Add all cargoes to the excluded lists.
                self.set_excluded_cargo_types(w, self.cargo_types.get());
            }

            WID_GRAPH_MATRIX => {
                let Some(row) = Self::row_at(w, pt.y) else {
                    return;
                };

                snd_click_beep();

                let Some(cargo) = self.cargo_in(row) else {
                    return;
                };

                let mut excluded_cargo_types = get_excluded_cargo_types::<T>();
                excluded_cargo_types.toggle_bit(cargo);
                self.set_excluded_cargo_types(w, excluded_cargo_types);
            }

            _ => self.base.on_click(w, pt, widget),
        }
    }

    fn on_mouse_over(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        let get_dataset_index = |y| {
            let cargo = self.cargo_in(Self::row_at(w, y)?)?;
            Some(cargo.base())
        };
        self.base.on_mouse_over(w, pt, widget, get_dataset_index);
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_GRAPH_MATRIX_SCROLLBAR)
            .set_capacity_from_widget(w, WID_GRAPH_MATRIX, 0);
    }

    fn on_game_tick(&self, w: WindowRef) {
        T::update_statistics(self, w, false);
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        T::on_invalidate_data(self, w);
    }
}

// PAYMENT RATES

/// `PaymentRatesGraphWindow`.
struct PaymentRatesGraph {
    /// Update the payment rates on a regular interval.
    _update_payment_interval: IntervalTimer<CargoGraphWindow<Self>>,
}

/// `PaymentRatesGraphWindow::excluded_cargo_types`.
static PAYMENT_RATES_EXCLUDED: GameState<CargoTypes> = GameState::new(CargoTypes::from_base(0));

impl PaymentRatesGraph {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        let base = || BaseGraphWindow {
            num_on_x_axis: Cell::new(GRAPH_PAYMENT_RATE_STEPS),
            num_vert_lines: GRAPH_PAYMENT_RATE_STEPS,
            draw_dates: false,

            x_values_reversed: false,
            // The x-axis is labeled in either seconds or days. A day is two seconds, so we adjust
            // the label if needed.
            x_values_increment: Cell::new(if using_wallclock_units(false) {
                PAYMENT_GRAPH_X_STEP_SECONDS
            } else {
                PAYMENT_GRAPH_X_STEP_DAYS
            }),
            ..BaseGraphWindow::new(STR_JUST_CURRENCY_SHORT)
        };
        let derived = |w| Self {
            _update_payment_interval: IntervalTimer::new(w, 3000, |this, _, _| {
                Self::update_payment_rates(this);
            }),
        };
        let footers = [
            STR_GRAPH_CARGO_PAYMENT_RATES_SECONDS,
            STR_GRAPH_CARGO_PAYMENT_RATES_DAYS,
        ];
        CargoGraphWindow::open(
            &CARGO_PAYMENT_RATES_DESC,
            window_number,
            base,
            derived,
            footers,
        )
    }

    /// `UpdatePaymentRates`: update the payment rates according to the latest information.
    fn update_payment_rates(this: &CargoGraphWindow<Self>) {
        let base = &this.base;
        base.excluded_data
            .set(get_excluded_cargo_types::<Self>().base());

        base.data.with_mut(|data| {
            data.clear();
            for cs in iterate_sorted_standard_cargo_specs() {
                let mut dataset = DataSet::new(cs.legend_colour(), cs.index().base());

                let steps = usize::from(base.num_on_x_axis.get());
                let periods = (1_u16..).map(|step| step * 4);
                for (value, transit_periods) in dataset.values[..steps].iter_mut().zip(periods) {
                    *value = get_transported_goods_income(10, 20, transit_periods, cs.index());
                }
                data.push(dataset);
            }
        });
    }
}

impl CargoGraph for PaymentRatesGraph {
    const CAPTION: Option<StringID> = None;

    fn excluded_cargo_types() -> &'static GameState<CargoTypes> {
        &PAYMENT_RATES_EXCLUDED
    }

    fn get_cargo_types(_window_number: WindowNumber) -> CargoTypes {
        standard_cargo_mask()
    }

    fn update_statistics(_this: &CargoGraphWindow<Self>, _w: WindowRef, _initialize: bool) {}

    fn on_invalidate_data(this: &CargoGraphWindow<Self>, _w: WindowRef) {
        Self::update_payment_rates(this);
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_CARGO_PAYMENT_RATES_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_GRAPH_CARGO_PAYMENT_RATES_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_GRAPH_BACKGROUND), set_minimal_size(568, 128),
        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GRAPH_HEADER), set_fill(1, 0), set_resize(1, 0), set_padding(2, 0, 2, 0), set_string_tip(STR_GRAPH_CARGO_PAYMENT_RATES_TITLE, STR_NULL), set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL), set_alignment(StringAlignment::SA_CENTER),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GRAPH_GRAPH), set_minimal_size(495, 0), set_fill(1, 1), set_resize(1, 1),
            ncontainer(WidgetType::NWID_VERTICAL),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 24), set_fill(0, 1),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_ENABLE_CARGOES), set_string_tip(STR_GRAPH_CARGO_ENABLE_ALL, STR_GRAPH_CARGO_TOOLTIP_ENABLE_ALL), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_DISABLE_CARGOES), set_string_tip(STR_GRAPH_CARGO_DISABLE_ALL, STR_GRAPH_CARGO_TOOLTIP_DISABLE_ALL), set_fill(1, 0),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 4),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_BROWN, WID_GRAPH_MATRIX), set_fill(1, 0), set_resize(0, 2), set_matrix_data_tip(1, 0, STR_GRAPH_CARGO_PAYMENT_TOGGLE_CARGO), set_scrollbar(WID_GRAPH_MATRIX_SCROLLBAR),
                    nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_GRAPH_MATRIX_SCROLLBAR),
                end_container(),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 24), set_fill(0, 1),
            end_container(),
            ncontainer(WidgetType::NWID_SPACER), set_minimal_size(5, 0), set_fill(0, 1), set_resize(0, 1),
        end_container(),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GRAPH_FOOTER), set_fill(1, 0), set_resize(1, 0), set_padding(2, 0, 2, 0), set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL), set_alignment(StringAlignment::SA_CENTER),
            nwidget_id(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN, WID_GRAPH_RESIZE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_cargo_payment_rates_desc`.
pub(crate) static CARGO_PAYMENT_RATES_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "graph_cargo_payment_rates",
    (0, 0),
    WindowClass::WC_PAYMENT_RATES,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_CARGO_PAYMENT_RATES_WIDGETS,
);

/// `ShowCargoPaymentRates`.
pub(crate) fn show_cargo_payment_rates() {
    allocate_window_desc_front(
        &CARGO_PAYMENT_RATES_DESC,
        WindowNumber::from_base(0),
        PaymentRatesGraph::open,
    );
}

// PERFORMANCE RATING DETAIL

/// `PerformanceRatingDetailWindow::company`.
static PERFORMANCE_RATING_COMPANY: GameState<CompanyID> = GameState::new(CompanyID::Invalid);

/// `PerformanceRatingDetailWindow`.
#[derive(Default)]
struct PerformanceRatingDetailWindow {
    timeout: Cell<i32>,
    score_info_left: Cell<u32>,
    score_info_right: Cell<u32>,
    bar_left: Cell<u32>,
    bar_right: Cell<u32>,
    bar_width: Cell<u32>,
    bar_height: Cell<u32>,
    score_detail_left: Cell<u32>,
    score_detail_right: Cell<u32>,
}

impl PerformanceRatingDetailWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &PERFORMANCE_RATING_DETAIL_DESC,
            |_| Self::default(),
            |this, w| {
                this.update_company_stats();

                w.init_nested(window_number);
                this.on_invalidate_data(w, i32::from(CompanyID::Invalid.base()), true);
            },
        )
    }

    /// `company`.
    #[expect(unsafe_code, reason = "loads the module's static")]
    fn company() -> CompanyID {
        // SAFETY: The contract of `GameState`; the load takes no reference.
        unsafe { PERFORMANCE_RATING_COMPANY.get().read() }
    }

    /// `company = company`.
    #[expect(unsafe_code, reason = "stores to the module's static")]
    fn set_company(company: CompanyID) {
        // SAFETY: The contract of `GameState`; the store takes no reference.
        unsafe { PERFORMANCE_RATING_COMPANY.get().write(company) };
    }

    /// The button of the chosen company.
    fn company_widget() -> WidgetID {
        company_button(WID_PRD_COMPANY_FIRST, Self::company())
    }

    /// `UpdateCompanyStats`.
    fn update_company_stats(&self) {
        // Update all company stats with the current data
        // (this is because _score_info is not saved to a savegame)
        for c in CompanyRef::iterate_all() {
            c.update_rating_and_value(false);
        }

        self.timeout.set(DAY_TICKS * 5);
    }
}

/// `STR_PERFORMANCE_DETAIL_VEHICLES + score_type`.
fn score_name(score_type: ScoreID) -> Vec<u8> {
    let name = STR_PERFORMANCE_DETAIL_VEHICLES.base() + u32::from(score_type.to_underlying());
    get_string(StringID::from_base(name), [])
}

impl WindowHandler for PerformanceRatingDetailWindow {
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_PRD_SCORE_FIRST {
            return;
        }
        let dimensions = widget_dimensions();
        let width_of = |str: &[u8]| get_string_bounding_box(str, FontSize::FS_NORMAL).width;
        let max_value = |value| {
            StringParameterData::Integer(get_param_max_value(value, 0, FontSize::FS_NORMAL))
        };
        let hsep_wide = dimensions.hsep_wide.cast_unsigned();

        let bar_height =
            get_height(FontSize::FS_NORMAL).cast_unsigned() + dimensions.fullbevel.vertical();
        self.bar_height.set(bar_height);
        size.size.height = bar_height + dimensions.matrix.vertical();

        let mut score_info_width = ScoreID::range(ScoreID::SCORE_BEGIN, ScoreID::SCORE_END)
            .map(|i| width_of(&score_name(i)))
            .fold(0, u32::max);
        score_info_width += width_of(&get_string(STR_JUST_COMMA, [max_value(1000)])) + hsep_wide;

        // Wide bars!
        let bar_width = width_of(&get_string(
            STR_PERFORMANCE_DETAIL_PERCENT,
            [max_value(100)],
        )) + dimensions.hsep_indent.cast_unsigned() * 2;
        self.bar_width.set(bar_width);

        // At this number we are roughly at the max; it can become wider, but then you need at 1000
        // times more money. At that time you're not that interested anymore in the last few digits
        // anyway. The 500 is because 999 999 500 to 999 999 999 are rounded to 1 000 M, and not
        // 999 999 k. Use negative numbers to account for the negative income/amount of money etc.
        // as well.
        let mut max = -(999_999_999 - 500);

        // Scale max for the display currency. Prior to rendering the value is converted into the
        // display currency, which may cause it to raise significantly. We need to compensate for
        // that since {{CURRCOMPACT}} is used, which can produce quite short renderings of very
        // large values. Otherwise the calculated width could be too narrow. Note that it doesn't
        // work if there was a currency with an exchange rate greater than max. When the currency
        // rate is more than 1000, the 999 999 k becomes at least 999 999 M which roughly is equally
        // long. Furthermore if the exchange rate is that high, 999 999 k is usually not enough
        // anymore to show the different currency numbers.
        let rate = i32::from(get_currency().rate());
        if rate < 1000 {
            max /= rate;
        }
        let score_detail_width = width_of(&get_string(
            STR_PERFORMANCE_DETAIL_AMOUNT_CURRENCY,
            [number(max), number(max)],
        ));

        size.size.width = dimensions.frametext.horizontal()
            + score_info_width
            + hsep_wide
            + bar_width
            + hsep_wide
            + score_detail_width;
        let left = u32::from(dimensions.frametext.left);
        let right = size.size.width - u32::from(dimensions.frametext.right);

        let rtl = is_rtl();
        let (info, detail) = if rtl {
            (
                (right - score_info_width, right),
                (left, left + score_detail_width),
            )
        } else {
            (
                (left, left + score_info_width),
                (right - score_detail_width, right),
            )
        };
        self.score_info_left.set(info.0);
        self.score_info_right.set(info.1);
        self.score_detail_left.set(detail.0);
        self.score_detail_right.set(detail.1);

        let beside = if rtl {
            score_detail_width
        } else {
            score_info_width
        };
        self.bar_left.set(left + beside + hsep_wide);
        self.bar_right.set(self.bar_left.get() + bar_width - 1);
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "PerformanceRatingDetailWindow::DrawWidget keeps the int64_t width of the bar in a uint (graph_gui.cpp)"
    )]
    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        let company = Self::company();
        // No need to draw when there's nothing to draw
        if company == CompanyID::Invalid {
            return;
        }

        if let Some(cid) = place_among(widget, WID_PRD_COMPANY_FIRST, WID_PRD_COMPANY_LAST) {
            if w.is_widget_disabled(widget) {
                return;
            }
            let (sprite_size, _) = get_sprite_size(SPR_COMPANY_ICON, gui_zoom());
            draw_company_icon(
                CompanyID::from_base(cid),
                centre_bounds(r.left, r.right, sprite_size.width.cast_signed()),
                centre_bounds(r.top, r.bottom, sprite_size.height.cast_signed()),
            );
            return;
        }

        let Some(score_type) = place_among(widget, WID_PRD_SCORE_FIRST, WID_PRD_SCORE_LAST) else {
            return;
        };
        let score_type = ScoreID::from_underlying(score_type);

        // The colours used to show how the progress is going
        let colour_done = get_colour_gradient(Colours::COLOUR_GREEN, ColourShade::SHADE_NORMAL);
        let colour_notdone = get_colour_gradient(Colours::COLOUR_RED, ColourShade::SHADE_NORMAL);

        // Draw all the score parts
        let info = &SCORE_INFO[usize::from(score_type.to_underlying())];
        let mut val = score_part(company, score_type);
        let mut needed = i64::from(info.needed);
        let mut score = info.score;

        // SCORE_TOTAL has its own rules ;)
        if score_type == ScoreID::SCORE_TOTAL {
            score += SCORE_INFO.iter().map(|info| info.score).sum::<i32>();
            needed = i64::from(SCORE_MAX);
        }

        let bar_height = self.bar_height.get().cast_signed();
        let bar_top = centre_bounds(r.top, r.bottom, bar_height);
        let text_height = get_height(FontSize::FS_NORMAL);
        let text_top = centre_bounds(r.top, r.bottom, text_height);

        let info_left = self.score_info_left.get().cast_signed();
        let info_right = self.score_info_right.get().cast_signed();
        let name = score_name(score_type);
        draw_string(info_left, info_right, text_top, &name, TextStyle::DEFAULT);

        // Draw the score
        let style = TextStyle {
            colour: TextColour::TC_BLACK,
            align: StringAlignment::SA_RIGHT,
            ..TextStyle::DEFAULT
        };
        let str = get_string(STR_JUST_COMMA, [number(score)]);
        draw_string(info_left, info_right, text_top, &str, style);

        // Calculate the %-bar
        let reached = clamp(val, 0, needed);
        let x = (reached * i64::from(self.bar_width.get()) / needed) as u32;
        let rtl = is_rtl();
        let (bar_left, bar_right) = (self.bar_left.get(), self.bar_right.get());
        let x = if rtl { bar_right - x } else { bar_left + x };

        // Draw the bar
        let bar_bottom = bar_top + bar_height - 1;
        let (colour_left, colour_right) = if rtl {
            (colour_notdone, colour_done)
        } else {
            (colour_done, colour_notdone)
        };
        let (is_at_left, is_at_right) = (x == bar_left, x == bar_right);
        let (x, bar_left) = (x.cast_signed(), bar_left.cast_signed());
        let bar_right = bar_right.cast_signed();
        if !is_at_left {
            fill_rect(bar_left, bar_top, x, bar_bottom, colour_left);
        }
        if !is_at_right {
            fill_rect(x, bar_top, bar_right, bar_bottom, colour_right);
        }

        // Draw it
        let style = TextStyle {
            align: StringAlignment::SA_HOR_CENTER,
            ..TextStyle::DEFAULT
        };
        let percent = number(reached * 100 / needed);
        let str = get_string(STR_PERFORMANCE_DETAIL_PERCENT, [percent]);
        draw_string(bar_left, bar_right, text_top, &str, style);

        // SCORE_LOAN is inverted
        if score_type == ScoreID::SCORE_LOAN {
            val = needed.wrapping_sub(val);
        }

        // Draw the amount we have against what is needed
        // For some of them it is in currency format
        let amount = match score_type {
            ScoreID::SCORE_MIN_PROFIT
            | ScoreID::SCORE_MIN_INCOME
            | ScoreID::SCORE_MAX_INCOME
            | ScoreID::SCORE_MONEY
            | ScoreID::SCORE_LOAN => STR_PERFORMANCE_DETAIL_AMOUNT_CURRENCY,
            _ => STR_PERFORMANCE_DETAIL_AMOUNT_INT,
        };
        draw_string(
            self.score_detail_left.get().cast_signed(),
            self.score_detail_right.get().cast_signed(),
            text_top,
            &get_string(amount, [number(val), number(needed)]),
            TextStyle::DEFAULT,
        );
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        // Check which button is clicked
        if let Some(cid) = place_among(widget, WID_PRD_COMPANY_FIRST, WID_PRD_COMPANY_LAST) {
            // Is it no on disable?
            if !w.is_widget_disabled(widget) {
                w.raise_widget(Self::company_widget());
                Self::set_company(CompanyID::from_base(cid));
                w.lower_widget(Self::company_widget());
                w.set_dirty();
            }
        }
    }

    fn on_game_tick(&self, w: WindowRef) {
        // Update the company score every 5 days
        self.timeout.set(self.timeout.get() - 1);
        if self.timeout.get() == 0 {
            self.update_company_stats();
            w.set_dirty();
        }
    }

    /// `data` is the company ID of the company that is going to be removed.
    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        // Disable the companies who are not active
        for i in all_companies() {
            let disabled = !is_valid_company(i);
            w.set_widget_disabled_state(company_button(WID_PRD_COMPANY_FIRST, i), disabled);
        }

        // Check if the currently selected company is still active.
        let company = Self::company();
        if company != CompanyID::Invalid && !is_valid_company(company) {
            // Raise the widget for the previous selection.
            w.raise_widget(Self::company_widget());
            Self::set_company(CompanyID::Invalid);
        }

        if Self::company() == CompanyID::Invalid
            && let Some(c) = CompanyRef::iterate_all().next()
        {
            Self::set_company(c.index());
        }

        // Make sure the widget is lowered
        if Self::company() != CompanyID::Invalid {
            w.lower_widget(Self::company_widget());
        }
    }
}

/// The colours, ranges and dashes of the two data sets of a cargo, before their values.
fn data_set_pair(cargo: CargoType, lines: [(u8, u8); 2]) -> [DataSet; 2] {
    let cs = cargo_spec_get(cargo);
    lines.map(|(range_bit, dash)| DataSet {
        range_bit,
        dash,
        ..DataSet::new(cs.legend_colour(), cs.index().base())
    })
}

/// What the graphs of a history have in common.
impl BaseGraphWindow {
    /// `OnInit`.
    fn init_scales(&self) {
        self.scales.set(if using_wallclock_units(false) {
            &MONTHLY_SCALE_WALLCLOCK
        } else {
            &MONTHLY_SCALE_CALENDAR
        });
    }

    /// The beginning of `UpdateStatistics`. Returns whether to get new stats.
    fn begin_update(&self, excluded_cargo_types: CargoTypes, initialize: bool) -> bool {
        let (yr, mo) = self.first_month(self.num_vert_lines);

        if !initialize
            && self.excluded_data.get() == excluded_cargo_types.base()
            && self.num_on_x_axis.get() == self.num_vert_lines
            && self.year.get() == yr
            && self.month.get() == mo
        {
            // There's no reason to get new stats
            return false;
        }

        self.excluded_data.set(excluded_cargo_types.base());
        self.year.set(yr);
        self.month.set(mo);
        true
    }

    /// `*scales[selected_scale].history_range`.
    fn history_range(&self) -> &'static HistoryRange {
        self.scales.get()[usize::from(self.selected_scale.get())].history_range
    }
}

/// Fill the two data sets of a cargo from its history: `project` gives the value of each.
fn fill_pair<H>(
    mut pair: [DataSet; 2],
    history: [Option<H>; GRAPH_NUM_MONTHS as usize],
    project: impl Fn(H) -> [i64; 2],
) -> [DataSet; 2] {
    for (i, data) in history.into_iter().enumerate() {
        let values = data.map_or([INVALID_DATAPOINT; 2], &project);
        for (dataset, value) in pair.iter_mut().zip(values) {
            dataset.values[i] = value;
        }
    }
    pair
}

// INDUSTRY PRODUCTION HISTORY

/// `IndustryProductionGraphWindow`.
struct IndustryProductionGraph;

/// `IndustryProductionGraphWindow::RANGE_LABELS`.
const INDUSTRY_RANGE_LABELS: &[StringID] = &[
    STR_GRAPH_INDUSTRY_RANGE_PRODUCED,
    STR_GRAPH_INDUSTRY_RANGE_TRANSPORTED,
    STR_GRAPH_INDUSTRY_RANGE_DELIVERED,
    STR_GRAPH_INDUSTRY_RANGE_WAITING,
];

/// `IndustryProductionGraphWindow::excluded_cargo_types`.
static INDUSTRY_EXCLUDED: GameState<CargoTypes> = GameState::new(CargoTypes::from_base(0));

impl IndustryProductionGraph {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        let base = || {
            let i = Self::industry(window_number);
            let mut masked_range = 0;
            if !i.is_cargo_produced() {
                masked_range = (1 << 0) | (1 << 1);
            }
            if !i.is_cargo_accepted() {
                masked_range = (1 << 2) | (1 << 3);
            }
            BaseGraphWindow::of_history(INDUSTRY_RANGE_LABELS, masked_range)
        };
        CargoGraphWindow::open(
            &INDUSTRY_PRODUCTION_DESC,
            window_number,
            base,
            |_| Self,
            [STR_NULL; 2],
        )
    }

    /// `Industry::Get(window_number)`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "WindowNumber converts to the IndustryID that opened the window (window_type.h)"
    )]
    fn industry(window_number: WindowNumber) -> IndustryRef {
        IndustryRef::get(IndustryID::from_base(window_number.base() as u16))
    }
}

impl CargoGraph for IndustryProductionGraph {
    const CAPTION: Option<StringID> = Some(STR_GRAPH_INDUSTRY_CAPTION);

    fn excluded_cargo_types() -> &'static GameState<CargoTypes> {
        &INDUSTRY_EXCLUDED
    }

    fn on_init(base: &BaseGraphWindow) {
        base.init_scales();
    }

    fn get_cargo_types(window_number: WindowNumber) -> CargoTypes {
        let mut cargo_types = CargoTypes::default();
        let i = Self::industry(window_number);
        i.for_each_cargo_accepted(|cargo| {
            if is_valid_cargo_type(cargo) {
                cargo_types.set_bit(cargo);
            }
        });
        i.for_each_cargo_produced(|cargo| {
            if is_valid_cargo_type(cargo) {
                cargo_types.set_bit(cargo);
            }
        });
        cargo_types
    }

    fn update_statistics(this: &CargoGraphWindow<Self>, w: WindowRef, initialize: bool) {
        let base = &this.base;
        if !base.begin_update(get_excluded_cargo_types::<Self>(), initialize) {
            return;
        }

        let i = Self::industry(w.window_number());
        let range = base.history_range();

        base.data.with_mut(|data| {
            data.clear();
            let mut slot = 0..;
            i.for_each_cargo_produced(|cargo| {
                let slot = slot.next().expect("a range without an end");
                if !is_valid_cargo_type(cargo) {
                    return;
                }
                let pair = data_set_pair(cargo, [(0, 0), (1, 2)]);
                let history = i.produced_history(slot, range);
                data.extend(fill_pair(pair, history, |h| {
                    [h.production.into(), h.transported.into()]
                }));
            });

            let mut slot = 0..;
            i.for_each_cargo_accepted(|cargo| {
                let slot = slot.next().expect("a range without an end");
                if !is_valid_cargo_type(cargo) {
                    return;
                }
                let pair = data_set_pair(cargo, [(2, 1), (3, 4)]);
                let history = i.accepted_history(slot, range);
                data.extend(fill_pair(pair, history, |h| {
                    [h.accepted.into(), h.waiting.into()]
                }));
            });
        });

        w.set_dirty();
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_INDUSTRY_PRODUCTION_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_GRAPH_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_GRAPH_BACKGROUND), set_minimal_size(568, 128),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GRAPH_GRAPH), set_minimal_size(495, 0), set_fill(1, 1), set_resize(1, 1),
            ncontainer(WidgetType::NWID_VERTICAL),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 24), set_fill(0, 1),
                nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_BROWN, WID_GRAPH_RANGE_MATRIX), set_fill(1, 0), set_resize(0, 0), set_matrix_data_tip(1, 0, STR_GRAPH_TOGGLE_RANGE),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 4),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_ENABLE_CARGOES), set_string_tip(STR_GRAPH_CARGO_ENABLE_ALL, STR_GRAPH_CARGO_TOOLTIP_ENABLE_ALL), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_DISABLE_CARGOES), set_string_tip(STR_GRAPH_CARGO_DISABLE_ALL, STR_GRAPH_CARGO_TOOLTIP_DISABLE_ALL), set_fill(1, 0),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 4),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_BROWN, WID_GRAPH_MATRIX), set_fill(1, 0), set_resize(0, 2), set_matrix_data_tip(1, 0, STR_GRAPH_CARGO_PAYMENT_TOGGLE_CARGO), set_scrollbar(WID_GRAPH_MATRIX_SCROLLBAR),
                    nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_GRAPH_MATRIX_SCROLLBAR),
                end_container(),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 4),
                nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_BROWN, WID_GRAPH_SCALE_MATRIX), set_fill(1, 0), set_resize(0, 0), set_matrix_data_tip(1, 0, STR_GRAPH_SELECT_SCALE),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 24), set_fill(0, 1),
            end_container(),
            ncontainer(WidgetType::NWID_SPACER), set_minimal_size(5, 0), set_fill(0, 1), set_resize(0, 1),
        end_container(),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GRAPH_FOOTER), set_fill(1, 0), set_resize(1, 0), set_padding(2, 0, 2, 0), set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL), set_alignment(StringAlignment::SA_CENTER),
            nwidget_id(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN, WID_GRAPH_RESIZE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_industry_production_desc`.
pub(crate) static INDUSTRY_PRODUCTION_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "graph_industry_production",
    (0, 0),
    WindowClass::WC_INDUSTRY_PRODUCTION,
    WindowClass::WC_INDUSTRY_VIEW,
    WindowDefaultFlags::EMPTY,
    NESTED_INDUSTRY_PRODUCTION_WIDGETS,
);

/// `ShowIndustryProductionGraph`.
fn show_industry_production_graph(window_number: WindowNumber) {
    allocate_window_desc_front(
        &INDUSTRY_PRODUCTION_DESC,
        window_number,
        IndustryProductionGraph::open,
    );
}

/// `TownCargoGraphWindow`.
struct TownCargoGraph;

/// `TownCargoGraphWindow::RANGE_LABELS`.
const TOWN_RANGE_LABELS: &[StringID] = &[
    STR_GRAPH_TOWN_RANGE_PRODUCED,
    STR_GRAPH_TOWN_RANGE_TRANSPORTED,
];

/// `TownCargoGraphWindow::excluded_cargo_types`.
static TOWN_EXCLUDED: GameState<CargoTypes> = GameState::new(CargoTypes::from_base(0));

impl TownCargoGraph {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        CargoGraphWindow::open(
            &TOWN_CARGO_GRAPH_DESC,
            window_number,
            || BaseGraphWindow::of_history(TOWN_RANGE_LABELS, 0),
            |_| Self,
            [STR_NULL; 2],
        )
    }

    /// `Town::Get(window_number)`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "WindowNumber converts to the TownID that opened the window (window_type.h)"
    )]
    fn town(window_number: WindowNumber) -> TownRef {
        TownRef::get(TownID::from_base(window_number.base() as u16))
    }
}

impl CargoGraph for TownCargoGraph {
    const CAPTION: Option<StringID> = Some(STR_GRAPH_TOWN_CARGO_CAPTION);

    fn excluded_cargo_types() -> &'static GameState<CargoTypes> {
        &TOWN_EXCLUDED
    }

    fn on_init(base: &BaseGraphWindow) {
        base.init_scales();
    }

    fn get_cargo_types(window_number: WindowNumber) -> CargoTypes {
        let mut cargo_types = CargoTypes::default();
        Self::town(window_number).for_each_cargo_supplied(|cargo| {
            if is_valid_cargo_type(cargo) {
                cargo_types.set_bit(cargo);
            }
        });
        cargo_types
    }

    fn update_statistics(this: &CargoGraphWindow<Self>, w: WindowRef, initialize: bool) {
        let base = &this.base;
        if !base.begin_update(get_excluded_cargo_types::<Self>(), initialize) {
            return;
        }

        let t = Self::town(w.window_number());
        let range = base.history_range();

        base.data.with_mut(|data| {
            data.clear();
            let mut slot = 0..;
            t.for_each_cargo_supplied(|cargo| {
                let slot = slot.next().expect("a range without an end");
                if !is_valid_cargo_type(cargo) {
                    return;
                }
                let pair = data_set_pair(cargo, [(0, 0), (1, 2)]);
                let history = t.supplied_history(slot, range);
                data.extend(fill_pair(pair, history, |h| {
                    [h.production.into(), h.transported.into()]
                }));
            });
        });

        w.set_dirty();
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TOWN_CARGO_GRAPH_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_GRAPH_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_GRAPH_BACKGROUND), set_minimal_size(568, 128),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GRAPH_GRAPH), set_minimal_size(495, 0), set_fill(1, 1), set_resize(1, 1),
            ncontainer(WidgetType::NWID_VERTICAL),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 24), set_fill(0, 1),
                nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_BROWN, WID_GRAPH_RANGE_MATRIX), set_fill(1, 0), set_resize(0, 0), set_matrix_data_tip(1, 0, STR_GRAPH_CARGO_PAYMENT_TOGGLE_CARGO),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 4),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_ENABLE_CARGOES), set_string_tip(STR_GRAPH_CARGO_ENABLE_ALL, STR_GRAPH_CARGO_TOOLTIP_ENABLE_ALL), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GRAPH_DISABLE_CARGOES), set_string_tip(STR_GRAPH_CARGO_DISABLE_ALL, STR_GRAPH_CARGO_TOOLTIP_DISABLE_ALL), set_fill(1, 0),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 4),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_BROWN, WID_GRAPH_MATRIX), set_fill(1, 0), set_resize(0, 2), set_matrix_data_tip(1, 0, STR_GRAPH_CARGO_PAYMENT_TOGGLE_CARGO), set_scrollbar(WID_GRAPH_MATRIX_SCROLLBAR),
                    nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_GRAPH_MATRIX_SCROLLBAR),
                end_container(),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 4),
                nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_BROWN, WID_GRAPH_SCALE_MATRIX), set_fill(1, 0), set_resize(0, 0), set_matrix_data_tip(1, 0, STR_GRAPH_CARGO_PAYMENT_TOGGLE_CARGO),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 24), set_fill(0, 1),
            end_container(),
            ncontainer(WidgetType::NWID_SPACER), set_minimal_size(5, 0), set_fill(0, 1), set_resize(0, 1),
        end_container(),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GRAPH_FOOTER), set_fill(1, 0), set_resize(1, 0), set_padding(2, 0, 2, 0), set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL), set_alignment(StringAlignment::SA_CENTER),
            nwidget_id(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN, WID_GRAPH_RESIZE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_town_cargo_graph_desc`.
pub(crate) static TOWN_CARGO_GRAPH_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "graph_town_cargo",
    (0, 0),
    WindowClass::WC_TOWN_CARGO_GRAPH,
    WindowClass::WC_TOWN_VIEW,
    WindowDefaultFlags::EMPTY,
    NESTED_TOWN_CARGO_GRAPH_WIDGETS,
);

/// `ShowTownCargoGraph`.
fn show_town_cargo_graph(window_number: WindowNumber) {
    allocate_window_desc_front(&TOWN_CARGO_GRAPH_DESC, window_number, TownCargoGraph::open);
}

/// `MakePerformanceDetailPanels`: make a vertical list of panels for outputting score details.
/// Returns a panel with performance details.
fn make_performance_detail_panels() -> WidgetRef {
    let realtime = using_wallclock_units(false);
    let performance_tips: [StringID; ScoreID::SCORE_END.to_underlying() as usize] = [
        if realtime {
            STR_PERFORMANCE_DETAIL_VEHICLES_TOOLTIP_PERIODS
        } else {
            STR_PERFORMANCE_DETAIL_VEHICLES_TOOLTIP_YEARS
        },
        STR_PERFORMANCE_DETAIL_STATIONS_TOOLTIP,
        if realtime {
            STR_PERFORMANCE_DETAIL_MIN_PROFIT_TOOLTIP_PERIODS
        } else {
            STR_PERFORMANCE_DETAIL_MIN_PROFIT_TOOLTIP_YEARS
        },
        STR_PERFORMANCE_DETAIL_MIN_INCOME_TOOLTIP,
        STR_PERFORMANCE_DETAIL_MAX_INCOME_TOOLTIP,
        STR_PERFORMANCE_DETAIL_DELIVERED_TOOLTIP,
        STR_PERFORMANCE_DETAIL_CARGO_TOOLTIP,
        STR_PERFORMANCE_DETAIL_MONEY_TOOLTIP,
        STR_PERFORMANCE_DETAIL_LOAN_TOOLTIP,
        STR_PERFORMANCE_DETAIL_TOTAL_TOOLTIP,
    ];

    let vert = make_vertical(NWidContainerFlags::from_element(
        NWidContainerFlag::EqualSize,
    ));
    for (widnum, tip) in (WID_PRD_SCORE_FIRST..=WID_PRD_SCORE_LAST).zip(performance_tips) {
        let panel = make_background(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, widnum);
        panel.set_fill(1, 1);
        panel.set_tool_tip(tip);
        vert.add(panel);
    }
    vert
}

/// `MakeCompanyButtonRowsGraphGUI`: make a number of rows with buttons for each company for the
/// performance rating detail window.
fn make_company_button_rows_graph_gui() -> Option<WidgetRef> {
    make_company_button_rows(CompanyButtonRows {
        widget_first: WID_PRD_COMPANY_FIRST,
        widget_last: WID_PRD_COMPANY_LAST,
        button_colour: Colours::COLOUR_BROWN,
        max_length: 8,
        button_tooltip: STR_PERFORMANCE_DETAIL_SELECT_COMPANY_TOOLTIP,
        resizable: true,
    })
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_PERFORMANCE_RATING_DETAIL_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_PERFORMANCE_DETAIL, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN),
        nwidget_function(make_company_button_rows_graph_gui), set_padding_all(2),
    end_container(),
    nwidget_function(|| Some(make_performance_detail_panels())),
];

/// `_performance_rating_detail_desc`.
pub(crate) static PERFORMANCE_RATING_DETAIL_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "league_details",
    (0, 0),
    WindowClass::WC_PERFORMANCE_DETAIL,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_PERFORMANCE_RATING_DETAIL_WIDGETS,
);

/// `ShowPerformanceRatingDetail`.
pub(crate) fn show_performance_rating_detail() {
    allocate_window_desc_front(
        &PERFORMANCE_RATING_DETAIL_DESC,
        WindowNumber::from_base(0),
        PerformanceRatingDetailWindow::open,
    );
}

/// `InitializeGraphGui`. The cargoes that the graphs of towns hide stay hidden.
pub(crate) fn initialize_graph_gui() {
    LEGEND_EXCLUDED_COMPANIES.put(CompanyMask::EMPTY);
    PAYMENT_RATES_EXCLUDED.put(CargoTypes::default());
    INDUSTRY_EXCLUDED.put(CargoTypes::default());
}

/// `ShowIndustryProductionGraph`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_industry_production_graph(window_number: i32) {
    show_industry_production_graph(WindowNumber::from_base(window_number));
}

/// `ShowTownCargoGraph`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_town_cargo_graph(window_number: i32) {
    show_town_cargo_graph(WindowNumber::from_base(window_number));
}
