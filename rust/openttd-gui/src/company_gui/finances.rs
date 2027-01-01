/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Company finances window (`company_gui.cpp`).

use super::infrastructure::show_company_infrastructure;
use crate::rail_gui::pip;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::economy_type::{ExpensesType, LOAN_INTERVAL};
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, CmdDecreaseLoan, CmdIncreaseLoan, CommandCallback, CompanyRef, Fill,
    GameState, IntervalTimer, LoanCommand, NWidContainerFlag, NWidContainerFlags, NWidgetPart,
    PC_BLACK, Point, PostedCommand, Rect, RustWindowDesc, SPR_LARGE_SMALL_WINDOW, SZSP_NONE,
    TextStyle, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags,
    WindowHandler, WindowPosition, WindowRef, bring_window_to_front_by_id, ctrl_pressed,
    draw_string, draw_string_in, economy_year, get_height, get_param_max_value, get_string,
    get_string_bounding_box, get_string_id_bounding_box, gfx_fill_rect, local_company, new_window,
    settings_game, using_wallclock_units, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::shared;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_COMPANY_VIEW_INFRASTRUCTURE_TOOLTIP, STR_ERROR_CAN_T_BORROW_ANY_MORE_MONEY,
    STR_ERROR_CAN_T_REPAY_LOAN, STR_FINANCES_BANK_BALANCE, STR_FINANCES_BANK_BALANCE_TITLE,
    STR_FINANCES_BORROW_BUTTON, STR_FINANCES_BORROW_TOOLTIP, STR_FINANCES_CAPITAL_EXPENSES_TITLE,
    STR_FINANCES_CAPTION, STR_FINANCES_INFRASTRUCTURE_BUTTON, STR_FINANCES_INTEREST_RATE,
    STR_FINANCES_LOAN_TITLE, STR_FINANCES_MAX_LOAN, STR_FINANCES_NEGATIVE_INCOME,
    STR_FINANCES_OPERATING_EXPENSES_TITLE, STR_FINANCES_OWN_FUNDS_TITLE,
    STR_FINANCES_PERIOD_CAPTION, STR_FINANCES_POSITIVE_INCOME, STR_FINANCES_PROFIT,
    STR_FINANCES_REPAY_BUTTON, STR_FINANCES_REPAY_TOOLTIP, STR_FINANCES_REVENUE_TITLE,
    STR_FINANCES_SECTION_CONSTRUCTION, STR_FINANCES_TOTAL_CAPTION, STR_FINANCES_TOTAL_CURRENCY,
    STR_FINANCES_YEAR, STR_FINANCES_YEAR_CAPTION, STR_FINANCES_ZERO_INCOME, STR_NULL,
    STR_TOOLTIP_TOGGLE_LARGE_SMALL_WINDOW,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_alignment, set_aspect,
    set_fill, set_minimal_size, set_padding, set_padding_rect, set_pip, set_pip_ratio,
    set_sprite_tip, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_CF_BALANCE_LINE, WID_CF_BALANCE_VALUE, WID_CF_CAPTION, WID_CF_EXPS_CATEGORY,
    WID_CF_EXPS_PRICE1, WID_CF_EXPS_PRICE2, WID_CF_EXPS_PRICE3, WID_CF_INCREASE_LOAN,
    WID_CF_INFRASTRUCTURE, WID_CF_INTEREST_RATE, WID_CF_LOAN_VALUE, WID_CF_MAXLOAN_VALUE,
    WID_CF_OWN_VALUE, WID_CF_REPAY_LOAN, WID_CF_SEL_BUTTONS, WID_CF_SEL_MAXLOAN, WID_CF_SEL_PANEL,
    WID_CF_TOGGLE_SIZE,
};
use std::cell::Cell;

/// Number of expense period columns (`CompanyFinancesWindow::NUM_PERIODS`).
const NUM_PERIODS: usize = (WID_CF_EXPS_PRICE3 - WID_CF_EXPS_PRICE1 + 1) as usize;

/// List of revenues (`_expenses_list_revenue`).
const EXPENSES_LIST_REVENUE: &[ExpensesType] = &[
    ExpensesType::EXPENSES_TRAIN_REVENUE,
    ExpensesType::EXPENSES_ROADVEH_REVENUE,
    ExpensesType::EXPENSES_AIRCRAFT_REVENUE,
    ExpensesType::EXPENSES_SHIP_REVENUE,
];

/// List of operating expenses (`_expenses_list_operating_costs`).
const EXPENSES_LIST_OPERATING_COSTS: &[ExpensesType] = &[
    ExpensesType::EXPENSES_TRAIN_RUN,
    ExpensesType::EXPENSES_ROADVEH_RUN,
    ExpensesType::EXPENSES_AIRCRAFT_RUN,
    ExpensesType::EXPENSES_SHIP_RUN,
    ExpensesType::EXPENSES_PROPERTY,
    ExpensesType::EXPENSES_LOAN_INTEREST,
];

/// List of capital expenses (`_expenses_list_capital_costs`).
const EXPENSES_LIST_CAPITAL_COSTS: &[ExpensesType] = &[
    ExpensesType::EXPENSES_CONSTRUCTION,
    ExpensesType::EXPENSES_NEW_VEHICLES,
    ExpensesType::EXPENSES_OTHER,
];

/// Expense list container (`ExpensesList`).
struct ExpensesList {
    /// `StringID` of list title.
    title: StringID,
    /// List of expenses types.
    items: &'static [ExpensesType],
}

impl ExpensesList {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "static_cast<uint>(this->items.size()) in ExpensesList::GetHeight (company_gui.cpp)"
    )]
    fn get_height(&self) -> u32 {
        // Add up the height of all the lines.
        (self.items.len() as u32) * get_height(FontSize::FS_NORMAL).cast_unsigned()
    }

    /// Compute width of the expenses categories in pixels.
    fn get_list_width(&self) -> u32 {
        let mut width = 0;
        for &et in self.items {
            let label = StringID::from_base(
                STR_FINANCES_SECTION_CONSTRUCTION.base() + u32::from(et.to_underlying()),
            );
            width = width.max(get_string_id_bounding_box(label, FontSize::FS_NORMAL).width);
        }
        width
    }
}

/// Types of expense lists (`_expenses_list_types`).
const EXPENSES_LIST_TYPES: &[ExpensesList] = &[
    ExpensesList {
        title: STR_FINANCES_REVENUE_TITLE,
        items: EXPENSES_LIST_REVENUE,
    },
    ExpensesList {
        title: STR_FINANCES_OPERATING_EXPENSES_TITLE,
        items: EXPENSES_LIST_OPERATING_COSTS,
    },
    ExpensesList {
        title: STR_FINANCES_CAPITAL_EXPENSES_TITLE,
        items: EXPENSES_LIST_CAPITAL_COSTS,
    },
];

/// `GetTotalCategoriesHeight`: get the total height of the "categories" column in pixels.
fn get_total_categories_height() -> u32 {
    let dims = widget_dimensions();
    let line_height = get_height(FontSize::FS_NORMAL).cast_unsigned();

    // There's an empty line and blockspace on the year row
    let mut total_height = line_height + dims.vsep_wide.cast_unsigned();

    for list in EXPENSES_LIST_TYPES {
        // Title + expense list + total line + total + blockspace after category
        total_height += line_height
            + list.get_height()
            + dims.vsep_normal.cast_unsigned()
            + line_height
            + dims.vsep_wide.cast_unsigned();
    }

    // Total income
    total_height += dims.vsep_normal.cast_unsigned() + line_height + dims.vsep_wide.cast_unsigned();

    total_height
}

/// `GetMaxCategoriesWidth`: get the required width of the "categories" column, equal to the widest
/// element.
fn get_max_categories_width() -> u32 {
    let dims = widget_dimensions();
    let caption = if using_wallclock_units(false) {
        STR_FINANCES_PERIOD_CAPTION
    } else {
        STR_FINANCES_YEAR_CAPTION
    };
    let mut max_width = get_string_id_bounding_box(caption, FontSize::FS_NORMAL).width;

    // Loop through categories to check max widths.
    for list in EXPENSES_LIST_TYPES {
        // Title of category
        max_width =
            max_width.max(get_string_id_bounding_box(list.title, FontSize::FS_NORMAL).width);
        // Entries in category
        max_width = max_width.max(list.get_list_width() + dims.hsep_indent.cast_unsigned());
    }

    max_width
}

/// `DrawCategory`: draw a category of expenses (revenue, operating expenses, capital expenses).
fn draw_category(r: Rect, start_y: i32, list: &ExpensesList) {
    let mut tr = r.indent(
        widget_dimensions().hsep_indent,
        current_text_dir() == TextDirection::TD_RTL,
    );
    let line_height = get_height(FontSize::FS_NORMAL);

    tr.top = start_y;

    for &et in list.items {
        let label = StringID::from_base(
            STR_FINANCES_SECTION_CONSTRUCTION.base() + u32::from(et.to_underlying()),
        );
        draw_string_in(tr, &get_string(label, []), TextStyle::DEFAULT);
        tr.top += line_height;
    }
}

/// `DrawCategories`: draw the expenses categories. The environment must provide padding at the
/// left and right of `r`.
fn draw_categories(r: Rect) {
    let dims = widget_dimensions();
    let line_height = get_height(FontSize::FS_NORMAL);
    let mut y = r.top;

    // Draw description of 12-minute economic period.
    let caption = if using_wallclock_units(false) {
        STR_FINANCES_PERIOD_CAPTION
    } else {
        STR_FINANCES_YEAR_CAPTION
    };
    draw_string(
        r.left,
        r.right,
        y,
        &get_string(caption, []),
        TextStyle {
            colour: TextColour::TC_FROMSTRING,
            align: StringAlignment::SA_LEFT,
            underline: true,
            fontsize: FontSize::FS_NORMAL,
        },
    );
    y += line_height + dims.vsep_wide;

    for list in EXPENSES_LIST_TYPES {
        // Draw category title and advance y
        draw_string(
            r.left,
            r.right,
            y,
            &get_string(list.title, []),
            TextStyle {
                align: StringAlignment::SA_LEFT,
                ..TextStyle::DEFAULT
            },
        );
        y += line_height;

        // Draw category items and advance y
        draw_category(r, y, list);
        y += list.get_height().cast_signed();

        // Advance y by the height of the horizontal line between amounts and subtotal
        y += dims.vsep_normal;

        // Draw category total and advance y
        draw_string(
            r.left,
            r.right,
            y,
            &get_string(STR_FINANCES_TOTAL_CAPTION, []),
            TextStyle {
                align: StringAlignment::SA_RIGHT,
                ..TextStyle::DEFAULT
            },
        );
        y += line_height;

        // Advance y by a blockspace after this category block
        y += dims.vsep_wide;
    }

    // Draw total profit/loss
    y += dims.vsep_normal;
    draw_string(
        r.left,
        r.right,
        y,
        &get_string(STR_FINANCES_PROFIT, []),
        TextStyle {
            align: StringAlignment::SA_LEFT,
            ..TextStyle::DEFAULT
        },
    );
}

/// `DrawPrice`: draw an amount of money.
fn draw_price(mut amount: i64, left: i32, right: i32, top: i32, colour: TextColour) {
    let mut str = STR_FINANCES_NEGATIVE_INCOME;
    if amount == 0 {
        str = STR_FINANCES_ZERO_INCOME;
    } else if amount < 0 {
        amount = amount.saturating_neg();
        str = STR_FINANCES_POSITIVE_INCOME;
    }
    draw_string(
        left,
        right,
        top,
        &get_string(str, [Integer(amount.cast_unsigned())]),
        TextStyle {
            colour,
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            ..TextStyle::DEFAULT
        },
    );
}

/// `DrawYearCategory`: draw a category of expenses/revenues in the year column, returning the
/// income sum of the category.
fn draw_year_category(
    r: Rect,
    start_y: i32,
    list: &ExpensesList,
    tbl: &[i64; ExpensesType::EXPENSES_END.to_underlying() as usize],
) -> i64 {
    let dims = widget_dimensions();
    let line_height = get_height(FontSize::FS_NORMAL);
    let mut y = start_y;
    let mut sum: i64 = 0;

    for &et in list.items {
        let cost = tbl[usize::from(et.to_underlying())];
        sum = sum.saturating_add(cost);
        if cost != 0 {
            draw_price(cost, r.left, r.right, y, TextColour::TC_BLACK);
        }
        y += line_height;
    }

    // Draw the total at the bottom of the category.
    gfx_fill_rect(
        Rect {
            left: r.left,
            top: y,
            right: r.right,
            bottom: y + i32::from(dims.bevel.top) - 1,
        },
        Fill::Opaque(PC_BLACK),
    );
    y += dims.vsep_normal;
    if sum != 0 {
        draw_price(sum, r.left, r.right, y, TextColour::TC_WHITE);
    }

    // Return the sum for the yearly total.
    sum
}

/// `DrawYearColumn`: draw a column with prices for `year`. The environment must provide padding at
/// the left and right of `r`.
fn draw_year_column(
    r: Rect,
    year: i32,
    tbl: &[i64; ExpensesType::EXPENSES_END.to_underlying() as usize],
) {
    let dims = widget_dimensions();
    let line_height = get_height(FontSize::FS_NORMAL);
    let mut y = r.top;
    let mut sum: i64 = 0;

    // Year header
    draw_string(
        r.left,
        r.right,
        y,
        &get_string(
            STR_FINANCES_YEAR,
            [Integer(i64::from(year).cast_unsigned())],
        ),
        TextStyle {
            colour: TextColour::TC_FROMSTRING,
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            underline: true,
            fontsize: FontSize::FS_NORMAL,
        },
    );
    y += line_height + dims.vsep_wide;

    // Categories
    for list in EXPENSES_LIST_TYPES {
        y += line_height;
        sum = sum.saturating_add(draw_year_category(r, y, list, tbl));
        // Expense list + expense category title + expense category total + blockspace after category
        y += list.get_height().cast_signed() + dims.vsep_normal + line_height + dims.vsep_wide;
    }

    // Total income.
    gfx_fill_rect(
        Rect {
            left: r.left,
            top: y,
            right: r.right,
            bottom: y + i32::from(dims.bevel.top) - 1,
        },
        Fill::Opaque(PC_BLACK),
    );
    y += dims.vsep_normal;
    draw_price(sum, r.left, r.right, y, TextColour::TC_WHITE);
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "WidgetDimensions::UNSCALED.vsep_normal is 2, which fits in i16"
)]
const BALANCE_LINE_HEIGHT: i16 = WidgetDimensions::UNSCALED.vsep_normal as i16;

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_COMPANY_FINANCES_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_CF_CAPTION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_CF_TOGGLE_SIZE), set_sprite_tip(SPR_LARGE_SMALL_WINDOW, STR_TOOLTIP_TOGGLE_LARGE_SMALL_WINDOW), set_aspect(WidgetDimensions::ASPECT_TOGGLE_SIZE, AspectFlags::from_element(AspectFlag::ResizeX)),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_CF_SEL_PANEL),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            ncontainer(WidgetType::NWID_HORIZONTAL), set_padding_rect(WidgetDimensions::UNSCALED.framerect), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_CF_EXPS_CATEGORY), set_minimal_size(120, 0), set_fill(0, 0),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_CF_EXPS_PRICE1), set_minimal_size(86, 0), set_fill(0, 0),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_CF_EXPS_PRICE2), set_minimal_size(86, 0), set_fill(0, 0),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_CF_EXPS_PRICE3), set_minimal_size(86, 0), set_fill(0, 0),
            end_container(),
        end_container(),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_HORIZONTAL), set_padding_rect(WidgetDimensions::UNSCALED.framerect), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0), set_pip_ratio(0, 1, 2),
            ncontainer(WidgetType::NWID_VERTICAL), // Vertical column with 'bank balance', 'loan'
                nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_FINANCES_OWN_FUNDS_TITLE, STR_NULL),
                nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_FINANCES_LOAN_TITLE, STR_NULL),
                nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_FINANCES_BANK_BALANCE_TITLE, STR_NULL), set_padding(pip(WidgetDimensions::UNSCALED.vsep_normal), 0, 0, 0),
            end_container(),
            ncontainer(WidgetType::NWID_VERTICAL), // Vertical column with bank balance amount, loan amount, and total.
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CF_OWN_VALUE), set_alignment(StringAlignment::SA_VERT_CENTER.with(StringAlignment::SA_RIGHT).with(StringAlignment::SA_FORCE)),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CF_LOAN_VALUE), set_alignment(StringAlignment::SA_VERT_CENTER.with(StringAlignment::SA_RIGHT).with(StringAlignment::SA_FORCE)),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_CF_BALANCE_LINE), set_minimal_size(0, BALANCE_LINE_HEIGHT),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CF_BALANCE_VALUE), set_alignment(StringAlignment::SA_VERT_CENTER.with(StringAlignment::SA_RIGHT).with(StringAlignment::SA_FORCE)),
            end_container(),
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_CF_SEL_MAXLOAN),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip_ratio(0, 0, 1), // Max loan information
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CF_INTEREST_RATE),
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CF_MAXLOAN_VALUE),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
    nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_CF_SEL_BUTTONS),
        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_CF_INCREASE_LOAN), set_fill(1, 0), set_tool_tip(STR_FINANCES_BORROW_TOOLTIP),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_CF_REPAY_LOAN), set_fill(1, 0), set_tool_tip(STR_FINANCES_REPAY_TOOLTIP),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_CF_INFRASTRUCTURE), set_fill(1, 0), set_string_tip(STR_FINANCES_INFRASTRUCTURE_BUTTON, STR_COMPANY_VIEW_INFRASTRUCTURE_TOOLTIP),
        end_container(),
    end_container(),
];

/// First conservative estimate of the maximum amount of money (`CompanyFinancesWindow::max_money`).
static MAX_MONEY: GameState<Cell<i64>> = GameState::new(Cell::new(i32::MAX as i64));

/// The process-wide `CompanyFinancesWindow::max_money` cell.
#[expect(
    unsafe_code,
    reason = "names a process-wide static under the game-state mutex"
)]
fn max_money_cell() -> &'static Cell<i64> {
    // SAFETY: Serialised under the game-state mutex; nothing borrows the static mutably.
    unsafe { &*MAX_MONEY.get() }
}

/// `_company_finances_desc`: description of [`CompanyFinancesWindow`].
pub(crate) static COMPANY_FINANCES_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "company_finances",
    (0, 0),
    WindowClass::WC_FINANCES,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_COMPANY_FINANCES_WIDGETS,
);

/// Window class displaying the company finances (`CompanyFinancesWindow`).
struct CompanyFinancesWindow {
    /// Window is toggled to 'small'.
    small: Cell<bool>,
    /// First visible expenses column. The last column (current) is always visible.
    first_visible: Cell<u8>,
    /// Check on a regular interval if the maximum amount of money has changed.
    _rescale_interval: IntervalTimer<Self>,
}

impl CompanyFinancesWindow {
    /// Setup the widgets in the nested tree, such that the finances window is displayed properly.
    /// After setup, the window must be (re-)initialized.
    fn setup_widgets(&self, w: WindowRef) {
        let plane = if self.small.get() { SZSP_NONE } else { 0 };
        w.set_displayed_plane(WID_CF_SEL_PANEL, plane);
        w.set_displayed_plane(WID_CF_SEL_MAXLOAN, plane);

        let company = w.company_number();
        let plane = if company == local_company(shared()) {
            0
        } else {
            SZSP_NONE
        };
        w.set_displayed_plane(WID_CF_SEL_BUTTONS, plane);
    }

    fn refresh_visible_columns(&self, w: WindowRef) {
        for period in 0..usize::from(self.first_visible.get()) {
            let c = CompanyRef::from_id(w.company_number());
            let expenses = c.yearly_expenses(NUM_PERIODS - period - 1);
            // Show expenses column if it has any non-zero value in it.
            if expenses.iter().any(|&value| value != 0) {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "period < NUM_PERIODS (3) fits in uint8_t (company_gui.cpp)"
                )]
                self.first_visible.set(period as u8);
                break;
            }
        }
    }
}

impl WindowHandler for CompanyFinancesWindow {
    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let company = w.company_number();
        match widget {
            WID_CF_CAPTION => get_string(
                STR_FINANCES_CAPTION,
                [
                    Integer(u64::from(company.base())),
                    Integer(u64::from(company.base())),
                ],
            ),
            WID_CF_BALANCE_VALUE => {
                let c = CompanyRef::from_id(company);
                get_string(
                    STR_FINANCES_BANK_BALANCE,
                    [Integer(c.money().cast_unsigned())],
                )
            }
            WID_CF_LOAN_VALUE => {
                let c = CompanyRef::from_id(company);
                get_string(
                    STR_FINANCES_TOTAL_CURRENCY,
                    [Integer(c.current_loan().cast_unsigned())],
                )
            }
            WID_CF_OWN_VALUE => {
                let c = CompanyRef::from_id(company);
                let own = c.money().saturating_sub(c.current_loan());
                get_string(STR_FINANCES_TOTAL_CURRENCY, [Integer(own.cast_unsigned())])
            }
            WID_CF_INTEREST_RATE => get_string(
                STR_FINANCES_INTEREST_RATE,
                [Integer(u64::from(
                    settings_game().difficulty.initial_interest.get(),
                ))],
            ),
            WID_CF_MAXLOAN_VALUE => {
                let c = CompanyRef::from_id(company);
                get_string(
                    STR_FINANCES_MAX_LOAN,
                    [Integer(c.max_loan().cast_unsigned())],
                )
            }
            WID_CF_INCREASE_LOAN => get_string(
                STR_FINANCES_BORROW_BUTTON,
                [Integer(u64::from(LOAN_INTERVAL.cast_unsigned()))],
            ),
            WID_CF_REPAY_LOAN => get_string(
                STR_FINANCES_REPAY_BUTTON,
                [Integer(u64::from(LOAN_INTERVAL.cast_unsigned()))],
            ),
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_CF_EXPS_CATEGORY => {
                size.size.width = get_max_categories_width();
                size.size.height = get_total_categories_height();
            }
            WID_CF_EXPS_PRICE1 | WID_CF_EXPS_PRICE2 | WID_CF_EXPS_PRICE3 | WID_CF_BALANCE_VALUE
            | WID_CF_LOAN_VALUE | WID_CF_OWN_VALUE => {
                if matches!(
                    widget,
                    WID_CF_EXPS_PRICE1 | WID_CF_EXPS_PRICE2 | WID_CF_EXPS_PRICE3
                ) {
                    size.size.height = get_total_categories_height();
                }
                let max_value = get_param_max_value(
                    max_money_cell().get().cast_unsigned(),
                    0,
                    FontSize::FS_NORMAL,
                );
                size.size.width = get_string_bounding_box(
                    &get_string(STR_FINANCES_NEGATIVE_INCOME, [Integer(max_value)]),
                    FontSize::FS_NORMAL,
                )
                .width
                .max(
                    get_string_bounding_box(
                        &get_string(STR_FINANCES_POSITIVE_INCOME, [Integer(max_value)]),
                        FontSize::FS_NORMAL,
                    )
                    .width,
                );
                size.size.width += size.padding.width;
            }
            WID_CF_INTEREST_RATE => {
                size.size.height = get_height(FontSize::FS_NORMAL).cast_unsigned();
            }
            _ => {}
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_CF_EXPS_CATEGORY => draw_categories(r),
            WID_CF_EXPS_PRICE1 | WID_CF_EXPS_PRICE2 | WID_CF_EXPS_PRICE3 => {
                let period = usize::try_from(widget - WID_CF_EXPS_PRICE1)
                    .expect("period index is non-negative");
                if period < usize::from(self.first_visible.get()) {
                    return;
                }

                let c = CompanyRef::from_id(w.company_number());
                let offset = NUM_PERIODS - period - 1;
                let expenses = c.yearly_expenses(offset);
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_possible_wrap,
                    reason = "offset < NUM_PERIODS (3) fits in int32_t (company_gui.cpp)"
                )]
                draw_year_column(
                    r,
                    economy_year().base().wrapping_sub(offset as i32),
                    &expenses,
                );
            }
            WID_CF_BALANCE_LINE => {
                gfx_fill_rect(
                    Rect {
                        left: r.left,
                        top: r.top,
                        right: r.right,
                        bottom: r.top + i32::from(widget_dimensions().bevel.top) - 1,
                    },
                    Fill::Opaque(PC_BLACK),
                );
            }
            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        if !w.is_shaded() {
            if !self.small.get() {
                // Check that the expenses panel height matches the height needed for the layout.
                if get_total_categories_height() != w.core_widget(WID_CF_EXPS_CATEGORY).current_y()
                {
                    self.setup_widgets(w);
                    w.re_init(0, 0, false);
                    return;
                }
            }

            // Check that the loan buttons are shown only when the user owns the company.
            let company = w.company_number();
            let req_plane = if company == local_company(shared()) {
                0
            } else {
                SZSP_NONE
            };
            let sel_buttons = w
                .widget(WID_CF_SEL_BUTTONS)
                .expect("CompanyFinancesWindow has WID_CF_SEL_BUTTONS");
            if req_plane != sel_buttons.shown_plane() {
                self.setup_widgets(w);
                w.re_init(0, 0, false);
                return;
            }

            let c = CompanyRef::from_id(company);
            // Borrow button only shows when there is any more money to loan.
            w.set_widget_disabled_state(WID_CF_INCREASE_LOAN, c.current_loan() >= c.max_loan());
            // Repay button only shows when there is any more money to repay.
            w.set_widget_disabled_state(
                WID_CF_REPAY_LOAN,
                company != local_company(shared()) || c.current_loan() == 0,
            );
        }

        w.draw_widgets();
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_CF_TOGGLE_SIZE => {
                // toggle size
                self.small.set(!self.small.get());
                self.setup_widgets(w);
                if w.is_shaded() {
                    // Finances window is not resizable, so size hints given during unshading have
                    // no effect on the changed appearance of the window.
                    w.set_shaded(false);
                } else {
                    w.re_init(0, 0, false);
                }
            }
            WID_CF_INCREASE_LOAN => {
                // increase loan
                let _ = CmdIncreaseLoan {
                    cmd: if ctrl_pressed() {
                        LoanCommand::Max
                    } else {
                        LoanCommand::Interval
                    },
                    amount: 0,
                }
                .post(STR_ERROR_CAN_T_BORROW_ANY_MORE_MONEY, CommandCallback::NONE);
            }
            WID_CF_REPAY_LOAN => {
                // repay loan
                let _ = CmdDecreaseLoan {
                    cmd: if ctrl_pressed() {
                        LoanCommand::Max
                    } else {
                        LoanCommand::Interval
                    },
                    amount: 0,
                }
                .post(STR_ERROR_CAN_T_REPAY_LOAN, CommandCallback::NONE);
            }
            WID_CF_INFRASTRUCTURE => {
                // show infrastructure details
                show_company_infrastructure(w.company_number());
            }
            _ => {}
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, _gui_scope: bool) {
        self.refresh_visible_columns(w);
    }
}

/// `ShowCompanyFinances`: open the finances window of a company.
pub(crate) fn show_company_finances(company: CompanyID) {
    if !CompanyRef::is_valid_id(company) {
        return;
    }
    if bring_window_to_front_by_id(WindowClass::WC_FINANCES, company.into()).is_some() {
        return;
    }

    new_window(
        &COMPANY_FINANCES_DESC,
        |w| CompanyFinancesWindow {
            small: Cell::new(false),
            #[expect(
                clippy::cast_possible_truncation,
                reason = "NUM_PERIODS - 1 (2) fits in uint8_t (company_gui.cpp)"
            )]
            first_visible: Cell::new((NUM_PERIODS - 1) as u8),
            _rescale_interval: IntervalTimer::new(w, 3000, |this: &CompanyFinancesWindow, w, _| {
                let c = CompanyRef::from_id(w.company_number());
                let max_money = max_money_cell();
                if c.money() > max_money.get() {
                    max_money.set(
                        c.money()
                            .saturating_mul(2)
                            .max(max_money.get().saturating_mul(4)),
                    );
                    this.setup_widgets(w);
                    w.re_init(0, 0, false);
                }
            }),
        },
        |this, w| {
            w.create_nested_tree();
            this.setup_widgets(w);
            w.finish_init_nested(company.into());

            w.set_owner(w.company_number());
            w.invalidate_data(0, true);
        },
    );
}
