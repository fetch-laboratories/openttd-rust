/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for league tables (`league_gui.cpp`): the companies by their performance, and the tables of
//! a game script.
//!
//! The original's lists hold pointers to companies and to elements of a table. The lists here hold
//! IDs, and an element is looked up each time it is drawn or clicked.

use crate::company_gui::show_company;
use crate::story_gui::show_story_book;
use crate::viewport_gui::show_extra_viewport_window;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::{CompanyID, MAX_COMPANIES};
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    CompanyRef, Dimension, GUIList, IndustryRef, LeagueTableElementRef, LeagueTableRef,
    NWidgetPart, Point, Rect, RustWindowDesc, SPR_COMPANY_ICON, StoryPageRef, TextStyle, TownRef,
    WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowCell, WindowClass,
    WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef, World,
    allocate_window_desc_front, ctrl_pressed, draw_company_icon, draw_string,
    draw_string_multi_line, get_height, get_sprite_size, get_string, get_string_bounding_box,
    get_string_height, gui_zoom, iterate_league_table_elements, iterate_league_tables, new_window,
    scroll_main_window_to_tile, std_sort, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::league_type::{LeagueTableElementID, LeagueTableID, Link, LinkType};
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::strings_type::{EncodedString, StringID};
use openttd_kernels::table::strings::{
    STR_COMPANY_LEAGUE_COMPANY_NAME, STR_COMPANY_LEAGUE_COMPANY_RANK,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_CHAIRMAN,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_CHIEF_EXECUTIVE,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_DIRECTOR, STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_ENGINEER,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_PRESIDENT,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_ROUTE_SUPERVISOR,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_TRAFFIC_MANAGER,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_TRANSPORT_COORDINATOR,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_TYCOON, STR_COMPANY_LEAGUE_TABLE_CAPTION, STR_NULL,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_minimal_size, set_minimal_text_lines,
    set_string_tip,
};
use openttd_kernels::widgets::{WID_PLT_BACKGROUND, WID_SLT_BACKGROUND, WID_SLT_CAPTION};
use std::cell::Cell;

/// `_performance_titles`.
const PERFORMANCE_TITLES: [StringID; 16] = [
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_ENGINEER,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_ENGINEER,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_TRAFFIC_MANAGER,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_TRAFFIC_MANAGER,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_TRANSPORT_COORDINATOR,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_TRANSPORT_COORDINATOR,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_ROUTE_SUPERVISOR,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_ROUTE_SUPERVISOR,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_DIRECTOR,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_DIRECTOR,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_CHIEF_EXECUTIVE,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_CHIEF_EXECUTIVE,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_CHAIRMAN,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_CHAIRMAN,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_PRESIDENT,
    STR_COMPANY_LEAGUE_PERFORMANCE_TITLE_TYCOON,
];

/// `GetPerformanceTitleFromValue`. A negative rating is a large `uint` in the original.
fn get_performance_title_from_value(value: u32) -> StringID {
    PERFORMANCE_TITLES[(value.min(1000) >> 6) as usize]
}

/// `GetString(STR_COMPANY_LEAGUE_COMPANY_RANK, rank)`.
fn rank_text(rank: u32) -> Vec<u8> {
    get_string(STR_COMPANY_LEAGUE_COMPANY_RANK, [Integer(rank.into())])
}

/// `GetString(STR_COMPANY_LEAGUE_COMPANY_NAME, company, company, title)`.
fn company_text(company: CompanyID, title: StringID) -> Vec<u8> {
    let company = Integer(company.base().into());
    let title = Integer(title.base().into());
    get_string(STR_COMPANY_LEAGUE_COMPANY_NAME, [company, company, title])
}

/// `GetStringBoundingBox(str).width`.
fn width_of(str: &[u8]) -> u32 {
    get_string_bounding_box(str, FontSize::FS_NORMAL).width
}

/// `_current_text_dir == TD_RTL`.
fn is_rtl() -> bool {
    current_text_dir() == TextDirection::TD_RTL
}

/// `DrawString` from one side of a column to the other, at a height.
fn draw_in_column(column: Rect, top: i32, str: &[u8], style: TextStyle) {
    draw_string(column.left, column.right, top, str, style);
}

/// `PerformanceLeagueWindow`.
struct PerformanceLeagueWindow {
    companies: WindowCell<GUIList<CompanyID>>,
    /// The width of the rank
    rank_width: Cell<u32>,
    /// Height of the text lines
    line_height: Cell<i32>,
    /// Dimension of the company icon.
    icon: Cell<Dimension>,
}

impl PerformanceLeagueWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &PERFORMANCE_LEAGUE_DESC,
            |_| Self {
                companies: WindowCell::new(GUIList::new()),
                rank_width: Cell::new(0),
                line_height: Cell::new(0),
                icon: Cell::new(Dimension::default()),
            },
            |this, w| {
                w.init_nested(window_number);
                this.companies.with_mut(|companies| {
                    companies.force_rebuild();
                    companies.need_resort();
                });
            },
        )
    }

    /// `BuildCompanyList`: (re)build the company league list.
    fn build_company_list(&self) {
        self.companies.with_mut(|companies| {
            if !companies.need_rebuild() {
                return;
            }

            companies.reserve(CompanyRef::get_num_items());
            companies.rebuild(CompanyRef::iterate_all().map(CompanyRef::index));
        });
    }
}

/// `c->old_economy[0].performance_history`.
fn performance_history(company: CompanyID) -> i32 {
    CompanyRef::from_id(company)
        .old_economy(0)
        .performance_history()
}

/// `PerformanceSorter`: sort the company league by performance history.
fn performance_sorter(c1: CompanyID, c2: CompanyID) -> bool {
    performance_history(c2) < performance_history(c1)
}

impl WindowHandler for PerformanceLeagueWindow {
    fn on_paint(&self, w: WindowRef) {
        self.build_company_list();
        self.companies.with_mut(|companies| {
            companies.sort(|&c1, &c2| performance_sorter(c1, c2));
        });

        w.draw_widgets();
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_PLT_BACKGROUND {
            return;
        }

        let dimensions = widget_dimensions();
        let (line_height, icon) = (self.line_height.get(), self.icon.get());
        let mut ir = r.shrink(dimensions.framerect);
        let icon_y_offset = (line_height - icon.height.cast_signed()) / 2;
        let text_y_offset = (line_height - get_height(FontSize::FS_NORMAL)) / 2;

        let rtl = is_rtl();
        let rank_width = self.rank_width.get().cast_signed();
        let icon_width = icon.width.cast_signed();
        let rank_rect = ir.with_width(rank_width, rtl);
        let icon_rect = ir
            .indent(rank_width + dimensions.hsep_wide, rtl)
            .with_width(icon_width, rtl);
        let text_rect = ir.indent(rank_width + icon_width + dimensions.hsep_wide * 2, rtl);

        self.companies.with(|companies| {
            for (rank, &c) in (1..).zip(companies.iter()) {
                let text_top = ir.top + text_y_offset;
                draw_in_column(rank_rect, text_top, &rank_text(rank), TextStyle::DEFAULT);

                draw_company_icon(c, icon_rect.left, ir.top + icon_y_offset);

                let title =
                    get_performance_title_from_value(performance_history(c).cast_unsigned());
                let text = company_text(c, title);
                draw_in_column(text_rect, text_top, &text, TextStyle::DEFAULT);
                ir.top += line_height;
            }
        });
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_PLT_BACKGROUND {
            return;
        }

        let dimensions = widget_dimensions();
        let ranks = 1..=u32::from(MAX_COMPANIES);
        let rank_width = ranks.map(|rank| width_of(&rank_text(rank))).max();
        let rank_width = rank_width.unwrap_or(0);
        self.rank_width.set(rank_width);

        let mut widest_width = 0;
        let mut widest_title = STR_NULL;
        for title in PERFORMANCE_TITLES {
            let width = width_of(&get_string(title, []));
            if width > widest_width {
                widest_title = title;
                widest_width = width;
            }
        }

        let (icon, _) = get_sprite_size(SPR_COMPANY_ICON, gui_zoom());
        self.icon.set(icon);
        let line_height = (icon.height.cast_signed() + dimensions.vsep_normal)
            .max(get_height(FontSize::FS_NORMAL));
        self.line_height.set(line_height);

        for c in CompanyRef::iterate_all() {
            widest_width = widest_width.max(width_of(&company_text(c.index(), widest_title)));
        }

        // Keep some extra spacing
        let text_width = widest_width + (dimensions.hsep_indent * 3).cast_unsigned();

        let hsep_wide = dimensions.hsep_wide.cast_unsigned();
        size.size = Dimension {
            width: dimensions.framerect.horizontal()
                + rank_width
                + hsep_wide
                + icon.width
                + hsep_wide
                + text_width,
            height: line_height.cast_unsigned() * u32::from(MAX_COMPANIES)
                + dimensions.framerect.vertical(),
        };
    }

    fn on_game_tick(&self, w: WindowRef) {
        if self.companies.with_mut(GUIList::need_resort) {
            w.set_dirty();
        }
    }

    fn on_invalidate_data(&self, _w: WindowRef, data: i32, _gui_scope: bool) {
        self.companies.with_mut(|companies| {
            if data == 0 {
                // This needs to be done in command-scope to enforce rebuilding before resorting
                // invalid data
                companies.force_rebuild();
            } else {
                companies.force_resort();
            }
        });
    }
}

/// The empty lines that both tables have room for.
const TEXT_LINES: NWidgetPart = set_minimal_text_lines(
    15,
    WidgetDimensions::UNSCALED.framerect.top + WidgetDimensions::UNSCALED.framerect.bottom,
    FontSize::FS_NORMAL,
);

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_PERFORMANCE_LEAGUE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_COMPANY_LEAGUE_TABLE_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_PLT_BACKGROUND), set_minimal_size(400, 0), TEXT_LINES,
    end_container(),
];

/// `_performance_league_desc`.
pub(crate) static PERFORMANCE_LEAGUE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "performance_league",
    (0, 0),
    WindowClass::WC_COMPANY_LEAGUE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_PERFORMANCE_LEAGUE_WIDGETS,
);

/// `ShowPerformanceLeagueTable`.
pub(crate) fn show_performance_league_table() {
    let number = WindowNumber::from_base(0);
    allocate_window_desc_front(
        &PERFORMANCE_LEAGUE_DESC,
        number,
        PerformanceLeagueWindow::open,
    );
}

/// `HandleLinkClick`.
fn handle_link_click(link: Link) {
    let xy = match link.r#type {
        LinkType::LT_NONE => return,

        LinkType::LT_TILE => {
            let tile = TileIndex::from_base(link.target);
            World::new(shared()).is_valid_tile(tile).then_some(tile)
        }

        LinkType::LT_INDUSTRY => {
            IndustryRef::get_if_valid(link.target).map(IndustryRef::location_tile)
        }

        LinkType::LT_TOWN => TownRef::get_if_valid(link.target).map(TownRef::xy),

        LinkType::LT_COMPANY => {
            show_company(company_of(link.target));
            return;
        }

        LinkType::LT_STORY_PAGE => {
            if let Some(page) = StoryPageRef::get_if_valid(link.target) {
                show_story_book(page.company(), page.index(), false);
            }
            return;
        }

        _ => not_reached(),
    };

    if let Some(xy) = xy {
        go_to_tile(xy);
    }
}

/// `(CompanyID)target`: a company that a link or a goal names.
#[expect(
    clippy::cast_possible_truncation,
    reason = "(CompanyID)link.target (league_gui.cpp) and (CompanyID)s->dst (goal_gui.cpp)"
)]
pub(crate) const fn company_of(target: u32) -> CompanyID {
    CompanyID::from_base(target as u8)
}

/// What a click on a link or a goal does with the tile it names: open an extra viewport there with
/// Ctrl, and otherwise scroll the main view.
pub(crate) fn go_to_tile(xy: TileIndex) {
    if ctrl_pressed() {
        show_extra_viewport_window(xy);
    } else {
        scroll_main_window_to_tile(xy, false);
    }
}

/// `ScriptLeagueWindow`.
struct ScriptLeagueWindow {
    table: LeagueTableID,
    /// The rank and the element of each row.
    rows: WindowCell<Vec<(u32, LeagueTableElementID)>>,
    /// The width of the rank ordinal
    rank_width: Cell<u32>,
    /// The width of the actual text
    text_width: Cell<u32>,
    /// The width of the score text
    score_width: Cell<u32>,
    /// Height of the table header
    header_height: Cell<u32>,
    /// Height of the text lines
    line_height: Cell<i32>,
    /// Dimension of the company icon.
    icon_size: Cell<Dimension>,
    /// The title, which is decoded each time it is shown: a company it names can get another name.
    title: WindowCell<EncodedString>,
}

impl ScriptLeagueWindow {
    /// The constructor.
    fn open(table: LeagueTableID) -> WindowRef {
        new_window(
            &SCRIPT_LEAGUE_DESC,
            |_| Self {
                table,
                rows: WindowCell::new(Vec::new()),
                rank_width: Cell::new(0),
                text_width: Cell::new(0),
                score_width: Cell::new(0),
                header_height: Cell::new(0),
                line_height: Cell::new(0),
                icon_size: Cell::new(Dimension::default()),
                title: WindowCell::new(EncodedString::default()),
            },
            |this, w| {
                this.build_table();
                w.init_nested(WindowNumber::from(table));
            },
        )
    }

    /// `BuildTable`: rebuild the company league list.
    fn build_table(&self) {
        self.rows.with_mut(Vec::clear);
        self.title
            .with_mut(|title| *title = EncodedString::default());

        let Some(lt) = LeagueTableRef::get_if_valid(self.table) else {
            return;
        };

        // We store title in the window class so we can safely reference the string later
        self.title.with_mut(|title| *title = lt.encoded_title());

        let mut elements: Vec<LeagueTableElementRef> = iterate_league_table_elements()
            .filter(|lte| lte.table() == self.table)
            .collect();
        std_sort(&mut elements, |a, b| a.rating() > b.rating());

        // Calculate rank, companies with the same rating share the ranks
        self.rows.with_mut(|rows| {
            let mut rank = 0;
            let mut previous = None;
            for (i, lte) in (0..).zip(elements) {
                let rating = lte.rating();
                if previous.is_some_and(|previous| previous != rating) {
                    rank = i;
                }
                previous = Some(rating);
                rows.push((rank, lte.index()));
            }
        });
    }

    /// Visit the rank and the element of each row. An element that is deleted has no row: each
    /// deletion makes the rows new.
    fn for_each_row(&self, mut visit: impl FnMut(u32, LeagueTableElementRef)) {
        self.rows.with(|rows| {
            for &(rank, index) in rows {
                if let Some(lte) = LeagueTableElementRef::get_if_valid(index) {
                    visit(rank, lte);
                }
            }
        });
    }
}

impl WindowHandler for ScriptLeagueWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget != WID_SLT_CAPTION {
            return WindowRef::base_get_widget_string(stringid);
        }

        self.title.with(EncodedString::get_decoded_string)
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_SLT_BACKGROUND {
            return;
        }

        let Some(lt) = LeagueTableRef::get_if_valid(self.table) else {
            return;
        };

        let dimensions = widget_dimensions();
        let black = TextStyle {
            colour: TextColour::TC_BLACK,
            ..TextStyle::DEFAULT
        };
        let mut ir = r.shrink(dimensions.framerect);

        if let Some(header) = lt.header() {
            ir.top = draw_string_multi_line(ir, &header, black) + dimensions.vsep_wide;
        }

        let (line_height, icon_size) = (self.line_height.get(), self.icon_size.get());
        let icon_y_offset = (line_height - icon_size.height.cast_signed()) / 2;
        let text_y_offset = (line_height - get_height(FontSize::FS_NORMAL)) / 2;

        // Calculate positions.of the columns
        let rtl = is_rtl();
        let spacer = dimensions.hsep_wide;
        let rank_width = self.rank_width.get().cast_signed();
        let icon_width = icon_size.width.cast_signed();
        let text_width = self.text_width.get().cast_signed();
        let score_width = self.score_width.get().cast_signed();
        let column = |indent: i32, width: i32| ir.indent(indent, rtl).with_width(width, rtl);
        let rank_rect = ir.with_width(rank_width, rtl);
        let icon_rect = column(rank_width + if rtl { 0 } else { spacer }, icon_width);
        let text_rect = column(rank_width + spacer + icon_width, text_width);
        let score_rect = column(
            rank_width + 2 * spacer + icon_width + text_width,
            score_width,
        );
        let right = TextStyle {
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            ..black
        };

        self.for_each_row(|rank, lte| {
            let text_top = ir.top + text_y_offset;
            draw_in_column(
                rank_rect,
                text_top,
                &rank_text(rank + 1),
                TextStyle::DEFAULT,
            );
            if icon_size.width > 0 && lte.company() != CompanyID::Invalid {
                draw_company_icon(lte.company(), icon_rect.left, ir.top + icon_y_offset);
            }
            draw_in_column(text_rect, text_top, &lte.text(), black);
            draw_in_column(score_rect, text_top, &lte.score(), right);
            ir.top += line_height;
        });

        if let Some(footer) = lt.footer() {
            ir.top += dimensions.vsep_wide;
            draw_string_multi_line(ir, &footer, black);
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_SLT_BACKGROUND {
            return;
        }

        let Some(lt) = LeagueTableRef::get_if_valid(self.table) else {
            return;
        };

        let dimensions = widget_dimensions();
        let (mut icon_size, _) = get_sprite_size(SPR_COMPANY_ICON, gui_zoom());
        let line_height = (icon_size.height + dimensions.fullbevel.vertical())
            .cast_signed()
            .max(get_height(FontSize::FS_NORMAL));
        self.line_height.set(line_height);

        // Calculate maximum width of every column
        let (mut rank_width, mut text_width, mut score_width) = (0, 0, 0);
        let mut show_icon_column = false;
        self.for_each_row(|rank, lte| {
            rank_width = width_of(&rank_text(rank + 1)).max(rank_width);
            text_width = width_of(&lte.text()).max(text_width);
            score_width = width_of(&lte.score()).max(score_width);
            if lte.company() != CompanyID::Invalid {
                show_icon_column = true;
            }
        });
        self.rank_width.set(rank_width);
        self.score_width.set(score_width);

        let hsep_wide = dimensions.hsep_wide.cast_unsigned();
        if show_icon_column {
            icon_size.width += hsep_wide;
        } else {
            icon_size.width = 0;
        }
        self.icon_size.set(icon_size);

        let framerect = dimensions.framerect;
        let non_text_width =
            rank_width + icon_size.width + score_width + framerect.horizontal() + hsep_wide * 2;
        size.size.width = size.size.width.max(non_text_width + text_width);
        let rows = self.rows.with(Vec::len).max(3);
        let rows = u32::try_from(rows).expect("the pool has at most 64000 elements");
        let mut used_height = line_height.cast_unsigned() * rows + framerect.vertical();

        // Adjust text_width to fill any space left over if the preset minimal width is larger than
        // our calculated width.
        self.text_width.set(size.size.width - non_text_width);

        // The height of a text above or below the rows, with the space between them.
        let max_width = (size.size.width - framerect.horizontal()).cast_signed();
        let height_of = |text: Option<Vec<u8>>| {
            text.map_or(0, |text| {
                let height = get_string_height(&text, max_width, FontSize::FS_NORMAL);
                (height + dimensions.vsep_wide).cast_unsigned()
            })
        };
        self.header_height.set(height_of(lt.header()));
        used_height += self.header_height.get();
        used_height += height_of(lt.footer());

        size.size.height = size.size.height.max(used_height);
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        if widget != WID_SLT_BACKGROUND {
            return;
        }

        // The original subtracts and divides in `uint`, so that a click in the header is far below
        // the last row.
        let top = i32::from(widget_dimensions().framerect.top);
        let row = (pt.y - top - w.core_widget(WID_SLT_BACKGROUND).pos_y())
            .cast_unsigned()
            .wrapping_sub(self.header_height.get())
            / self.line_height.get().cast_unsigned();
        let clicked = self.rows.with(|rows| rows.get(row as usize).copied());
        if let Some(lte) = clicked.and_then(|(_, index)| LeagueTableElementRef::get_if_valid(index))
        {
            handle_link_click(lte.link());
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, _gui_scope: bool) {
        self.build_table();
        w.re_init(0, 0, false);
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_SCRIPT_LEAGUE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_SLT_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_SLT_BACKGROUND), set_minimal_size(400, 0), TEXT_LINES,
    end_container(),
];

/// `_script_league_desc`.
pub(crate) static SCRIPT_LEAGUE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "script_league",
    (0, 0),
    WindowClass::WC_COMPANY_LEAGUE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SCRIPT_LEAGUE_WIDGETS,
);

/// `ShowScriptLeagueTable`.
pub(crate) fn show_script_league_table(table: LeagueTableID) {
    if LeagueTableRef::get_if_valid(table).is_none() {
        return;
    }
    allocate_window_desc_front(&SCRIPT_LEAGUE_DESC, WindowNumber::from(table), |_| {
        ScriptLeagueWindow::open(table)
    });
}

/// `ShowFirstLeagueTable`: open the first league table of a script, or that of the game if there is
/// none.
pub(crate) fn show_first_league_table() {
    if let Some(table) = iterate_league_tables().next() {
        show_script_league_table(table.index());
    } else {
        show_performance_league_table();
    }
}
