/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for goals (`goal_gui.cpp`): the list of goals, and the questions of a game script.

use crate::league_gui::{company_of, go_to_tile};
use crate::story_gui::show_story_book;
use openttd_core::bitmath_func::SetBitIterator;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::{CompanyID, Owner};
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::goal_type::{GOAL_QUESTION_BUTTON_COUNT, GoalQuestionType, GoalType};
use openttd_kernels::gui_api::{
    CmdGoalQuestionAnswer, CommandCallback, GoalRef, IndustryRef, NWidContainerFlag,
    NWidContainerFlags, NWidgetPart, Point, PostedCommand, Rect, RustWindowDesc, SZSP_HORIZONTAL,
    StoryPageRef, TextStyle, TownRef, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, World, allocate_window_desc_front, draw_string,
    draw_string_multi_line, get_height, get_string, get_string_bounding_box, get_string_height,
    is_inside_mm, is_valid_company, iterate_goals, local_company, maxdim, new_window, show_company,
    widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::strings_type::{EncodedString, StringID};
use openttd_kernels::table::strings::{
    STR_GOAL_QUESTION_BUTTON_CANCEL, STR_GOAL_QUESTION_CAPTION_ERROR,
    STR_GOAL_QUESTION_CAPTION_INFORMATION, STR_GOAL_QUESTION_CAPTION_QUESTION,
    STR_GOAL_QUESTION_CAPTION_WARNING, STR_GOALS_CAPTION, STR_GOALS_COMPANY_BUTTON,
    STR_GOALS_COMPANY_BUTTON_HELPTEXT, STR_GOALS_GLOBAL_BUTTON, STR_GOALS_GLOBAL_BUTTON_HELPTEXT,
    STR_GOALS_NONE, STR_GOALS_PROGRESS, STR_GOALS_PROGRESS_COMPLETE, STR_GOALS_SPECTATOR_CAPTION,
    STR_GOALS_TEXT, STR_GOALS_TOOLTIP_CLICK_ON_SERVICE_TO_CENTER,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill, set_minimal_size,
    set_minimal_text_lines, set_padding_rect, set_pip, set_resize, set_scrollbar, set_string_tip,
    set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_GOAL_CAPTION, WID_GOAL_COMPANY_BUTTON, WID_GOAL_GLOBAL_BUTTON, WID_GOAL_LIST,
    WID_GOAL_SCROLLBAR, WID_GOAL_SELECT_BUTTONS, WID_GQ_BUTTON_1, WID_GQ_BUTTON_2, WID_GQ_BUTTON_3,
    WID_GQ_BUTTONS, WID_GQ_CAPTION, WID_GQ_QUESTION,
};

/// `GoalColumn`: goal list columns.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct GoalColumn(u8);

impl GoalColumn {
    /// Goal text column.
    const GC_GOAL: Self = Self(0);
    /// Goal progress column.
    const GC_PROGRESS: Self = Self(1);
}

/// `IsInsideMM(pos, 0, cap)`, for a line of the list.
#[expect(
    clippy::cast_sign_loss,
    reason = "IsInsideMM takes the int pos and cap as size_t (core/math_func.hpp)"
)]
const fn is_visible(pos: i32, cap: i32) -> bool {
    is_inside_mm(pos as usize, 0, cap as usize)
}

/// `GoalListWindow`: window for displaying goals. Its number is the company whose goals it shows.
struct GoalListWindow;

/// The company that is the number of a window for goals or for a story book.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "static_cast<CompanyID>(this->window_number) (goal_gui.cpp)"
)]
pub(crate) fn company_of_window(w: WindowRef) -> CompanyID {
    CompanyID::from_base(w.window_number().base() as u8)
}

/// The goals that a window shows.
fn goals_of(w: WindowRef) -> impl Iterator<Item = GoalRef> {
    let company = company_of_window(w);
    iterate_goals().filter(move |s| s.company() == company)
}

/// The progress of a goal as the list shows it, if it has any.
fn progress_text(s: GoalRef) -> Option<Vec<u8>> {
    let progress = s.progress()?;
    let str = if s.completed() {
        STR_GOALS_PROGRESS_COMPLETE
    } else {
        STR_GOALS_PROGRESS
    };
    Some(get_string(str, [String(&progress)]))
}

impl GoalListWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &GOALS_LIST_DESC,
            |_| Self,
            |this, w| {
                w.create_nested_tree();
                w.finish_init_nested(window_number);
                let company = company_of_window(w);
                w.set_owner(Owner::from_base(company.base()));
                let plane = i32::from(company == CompanyID::Invalid);
                w.set_displayed_plane(WID_GOAL_SELECT_BUTTONS, plane);
                this.on_invalidate_data(w, 0, true);
            },
        )
    }

    /// `HandleClick`: handle clicking at a goal.
    fn handle_click(w: WindowRef, s: GoalRef) {
        // Determine dst coordinate for goal and try to scroll to it.
        let xy = match s.r#type() {
            GoalType::GT_NONE => return,

            GoalType::GT_COMPANY => {
                // s->dst here is not a tile, but a CompanyID.
                // Show the window with the overview of the company instead.
                show_company(company_of(s.dst()));
                return;
            }

            GoalType::GT_TILE => {
                let tile = TileIndex::from_base(s.dst());
                World::new(shared()).is_valid_tile(tile).then_some(tile)
            }

            GoalType::GT_INDUSTRY => {
                IndustryRef::get_if_valid(s.dst()).map(IndustryRef::location_tile)
            }

            GoalType::GT_TOWN => TownRef::get_if_valid(s.dst()).map(TownRef::xy),

            GoalType::GT_STORY_PAGE => {
                let Some(page) = StoryPageRef::get_if_valid(s.dst()) else {
                    return;
                };

                // Verify that:
                // - if global goal: story page must be global.
                // - if company goal: story page must be global or of the same company.
                let story_company = page.company();
                if story_company != CompanyID::Invalid && story_company != s.company() {
                    return;
                }

                show_story_book(company_of_window(w), page.index(), false);
                return;
            }

            _ => not_reached(),
        };

        if let Some(xy) = xy {
            go_to_tile(xy);
        }
    }

    /// `CountLines`: count the number of lines in this window.
    fn count_lines(w: WindowRef) -> usize {
        // Count number of (non) awarded goals.
        let num = goals_of(w).count();

        // Count the 'none' lines.
        num.max(1)
    }

    /// `DrawListColumn`: draws a given column of the goal list, whose widget is at `r`.
    /// `progress_col_width` is the width of the progress column.
    fn draw_list_column(w: WindowRef, column: GoalColumn, r: Rect, progress_col_width: u32) {
        // Get column draw area.
        let framerect = widget_dimensions().framerect;
        let mut r = r.shrink(framerect);
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let draw = |r: Rect, str: &[u8], align: StringAlignment| {
            let style = TextStyle {
                align,
                ..TextStyle::DEFAULT
            };
            draw_string(r.left, r.right, r.top, str, style);
        };

        let vscroll = w.scrollbar(WID_GOAL_SCROLLBAR);
        let mut pos = -vscroll.pos();
        let cap = vscroll.cap();

        let mut num = 0;
        for s in goals_of(w) {
            if is_visible(pos, cap) {
                match column {
                    GoalColumn::GC_GOAL => {
                        // Display the goal.
                        let width_reduction = if progress_col_width > 0 {
                            progress_col_width + framerect.horizontal()
                        } else {
                            0
                        };
                        let text = get_string(STR_GOALS_TEXT, [String(&s.text())]);
                        let area = r.indent(width_reduction.cast_signed(), !rtl);
                        draw(area, &text, StringAlignment::SA_LEFT);
                    }

                    GoalColumn::GC_PROGRESS => {
                        if let Some(text) = progress_text(s) {
                            let area = r.with_width(progress_col_width.cast_signed(), !rtl);
                            let align = StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE);
                            draw(area, &text, align);
                        }
                    }

                    _ => {}
                }
                r.top += get_height(FontSize::FS_NORMAL);
            }
            pos += 1;
            num += 1;
        }

        if num == 0 && column == GoalColumn::GC_GOAL && is_visible(pos, cap) {
            let none = get_string(STR_GOALS_NONE, []);
            draw(r, &none, StringAlignment::SA_LEFT);
        }
    }
}

impl WindowHandler for GoalListWindow {
    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget != WID_GOAL_CAPTION {
            return WindowRef::base_get_widget_string(stringid);
        }

        let company = company_of_window(w);
        if company == CompanyID::Invalid {
            return get_string(STR_GOALS_SPECTATOR_CAPTION, []);
        }
        get_string(STR_GOALS_CAPTION, [Integer(company.base().into())])
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_GOAL_GLOBAL_BUTTON => show_goals_list(CompanyID::Invalid),

            WID_GOAL_COMPANY_BUTTON => show_goals_list(local_company(shared())),

            WID_GOAL_LIST => {
                let y = w
                    .scrollbar(WID_GOAL_SCROLLBAR)
                    .get_scrolled_row_from_widget(
                        pt.y,
                        w,
                        WID_GOAL_LIST,
                        widget_dimensions().framerect.top.into(),
                        -1,
                    );
                let row = usize::try_from(y).ok();
                if let Some(s) = row.and_then(|row| goals_of(w).nth(row)) {
                    Self::handle_click(w, s);
                }
            }

            _ => {}
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_GOAL_LIST {
            return;
        }
        let mut d = get_string_bounding_box(&get_string(STR_GOALS_NONE, []), FontSize::FS_NORMAL);

        size.resize.width = 1;
        size.resize.height = d.height;
        size.fill.height = d.height;

        let framerect = widget_dimensions().framerect;
        d.height *= 5;
        d.width += framerect.horizontal();
        d.height += framerect.vertical();
        size.size = maxdim(size.size, d);
    }

    fn on_paint(&self, w: WindowRef) {
        w.draw_widgets();

        if w.is_shaded() {
            return; // Don't draw anything when the window is shaded.
        }

        // Calculate progress column width, over the goals of every company.
        let max_width = iterate_goals()
            .filter_map(progress_text)
            .map(|text| get_string_bounding_box(&text, FontSize::FS_NORMAL).width)
            .max()
            .unwrap_or(0);

        let wid = w.core_widget(WID_GOAL_LIST);
        let progress_col_width = max_width.min(wid.current_x());

        // Draw goal list.
        let r = wid.get_current_rect();
        Self::draw_list_column(w, GoalColumn::GC_PROGRESS, r, progress_col_width);
        Self::draw_list_column(w, GoalColumn::GC_GOAL, r, progress_col_width);
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_GOAL_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_GOAL_LIST,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        w.scrollbar(WID_GOAL_SCROLLBAR)
            .set_count(Self::count_lines(w));
        w.set_widget_disabled_state(
            WID_GOAL_COMPANY_BUTTON,
            local_company(shared()) == CompanyID::COMPANY_SPECTATOR,
        );
        w.set_widget_dirty(WID_GOAL_COMPANY_BUTTON);
        w.set_widget_dirty(WID_GOAL_LIST);
    }
}

/// `_nested_goals_list_widgets`: widgets of the [`GoalListWindow`].
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_GOALS_LIST_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_GOAL_CAPTION),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_GOAL_SELECT_BUTTONS),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GOAL_GLOBAL_BUTTON), set_minimal_size(50, 0), set_string_tip(STR_GOALS_GLOBAL_BUTTON, STR_GOALS_GLOBAL_BUTTON_HELPTEXT),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_GOAL_COMPANY_BUTTON), set_minimal_size(50, 0), set_string_tip(STR_GOALS_COMPANY_BUTTON, STR_GOALS_COMPANY_BUTTON_HELPTEXT),
        end_container(),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_GOAL_LIST), set_tool_tip(STR_GOALS_TOOLTIP_CLICK_ON_SERVICE_TO_CENTER), set_scrollbar(WID_GOAL_SCROLLBAR), set_resize(1, 1), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_GOAL_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
        end_container(),
    end_container(),
];

/// `_goals_list_desc`.
pub(crate) static GOALS_LIST_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "list_goals",
    (500, 127),
    WindowClass::WC_GOALS_LIST,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_GOALS_LIST_WIDGETS,
);

/// `ShowGoalsList`: open a goal list window. `company` is the company to display the goals for; use
/// `CompanyID::Invalid` to display global goals.
pub(crate) fn show_goals_list(mut company: CompanyID) {
    if !is_valid_company(company) {
        company = CompanyID::Invalid;
    }

    let number = WindowNumber::from(company);
    allocate_window_desc_front(&GOALS_LIST_DESC, number, GoalListWindow::open);
}

/// `GoalQuestionWindow`: ask a question about a goal.
struct GoalQuestionWindow {
    /// Question to ask (private copy).
    question: EncodedString,
    /// Number of valid buttons in `button`.
    buttons: u8,
    /// Buttons to display.
    button: [u8; 3],
    /// Colour of the question text.
    colour: TextColour,
}

impl GoalQuestionWindow {
    /// The constructor.
    fn open(
        desc: &'static RustWindowDesc,
        window_number: WindowNumber,
        colour: TextColour,
        button_mask: u32,
        question: EncodedString,
    ) -> WindowRef {
        // Figure out which buttons we have to enable.
        let mut button = [0; 3];
        let mut n = 0;
        for bit in SetBitIterator::new(button_mask.into()) {
            if u32::from(bit) >= GOAL_QUESTION_BUTTON_COUNT {
                break;
            }
            button[usize::from(n)] = bit;
            n += 1;
            if n == 3 {
                break;
            }
        }
        let buttons: u8 = n;
        native_assert!(buttons < 4);

        new_window(
            desc,
            |_| Self {
                question,
                buttons,
                button,
                colour,
            },
            |this, w| {
                w.create_nested_tree();
                let plane = match this.buttons {
                    0 => SZSP_HORIZONTAL,
                    buttons => i32::from(buttons) - 1,
                };
                w.set_displayed_plane(WID_GQ_BUTTONS, plane);
                w.finish_init_nested(window_number);
            },
        )
    }

    /// The answer that a widget gives, if it is a button.
    const fn answer_of(&self, widget: WidgetID) -> Option<u8> {
        match widget {
            WID_GQ_BUTTON_1 => Some(self.button[0]),
            WID_GQ_BUTTON_2 => Some(self.button[1]),
            WID_GQ_BUTTON_3 => Some(self.button[2]),
            _ => None,
        }
    }
}

impl WindowHandler for GoalQuestionWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let Some(answer) = self.answer_of(widget) else {
            return WindowRef::base_get_widget_string(stringid);
        };
        let str = STR_GOAL_QUESTION_BUTTON_CANCEL.base() + u32::from(answer);
        get_string(StringID::from_base(str), [])
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "CMD_GOAL_QUESTION_ANSWER takes this->window_number as uint16_t (goal_gui.cpp)"
    )]
    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if let Some(button) = self.answer_of(widget) {
            CmdGoalQuestionAnswer {
                uniqueid: w.window_number().base() as u16,
                button,
            }
            .post(StringID::from_base(0), CommandCallback::NONE);
            w.close(0);
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_GQ_QUESTION {
            return;
        }

        let question = self.question.get_decoded_string();
        let width = size.size.width.cast_signed();
        let height = get_string_height(&question, width, FontSize::FS_NORMAL);
        size.size.height = height.cast_unsigned();
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_GQ_QUESTION {
            return;
        }

        let style = TextStyle {
            colour: self.colour,
            align: StringAlignment::SA_TOP.with(StringAlignment::SA_HOR_CENTER),
            ..TextStyle::DEFAULT
        };
        draw_string_multi_line(r, &self.question.get_decoded_string(), style);
    }
}

/// The spaces of a question, unscaled.
const UNSCALED: WidgetDimensions = WidgetDimensions::UNSCALED;
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's SetPIP takes uint8_t"
)]
const VSEP_WIDE: u8 = UNSCALED.vsep_wide as u8;
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's SetPIP takes uint8_t"
)]
const HSEP_WIDE: u8 = UNSCALED.hsep_wide as u8;
/// `NWidContainerFlag::EqualSize`.
const EQUAL_SIZE: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);

/// `NestedGoalWidgets`: widgets of the goal question window. `bg_colour` is the background colour,
/// `btn_colour` the button colour, and `caption` the window caption string.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const fn nested_goal_widgets(bg_colour: Colours, btn_colour: Colours, caption: StringID) -> [NWidgetPart; 37] {
    [
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget(WidgetType::WWT_CLOSEBOX, bg_colour),
            nwidget_id(WidgetType::WWT_CAPTION, bg_colour, WID_GQ_CAPTION), set_string_tip(caption, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        end_container(),
        nwidget(WidgetType::WWT_PANEL, bg_colour),
            ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(UNSCALED.modalpopup), set_pip(0, VSEP_WIDE, 0),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GQ_QUESTION), set_minimal_size(300, 0), set_fill(1, 0),
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_GQ_BUTTONS),
                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE), set_pip(85, HSEP_WIDE, 85),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, btn_colour, WID_GQ_BUTTON_1), set_fill(1, 0),
                    end_container(),
                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE), set_pip(65, HSEP_WIDE, 65),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, btn_colour, WID_GQ_BUTTON_1), set_fill(1, 0),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, btn_colour, WID_GQ_BUTTON_2), set_fill(1, 0),
                    end_container(),
                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE), set_pip(25, HSEP_WIDE, 25),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, btn_colour, WID_GQ_BUTTON_1), set_fill(1, 0),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, btn_colour, WID_GQ_BUTTON_2), set_fill(1, 0),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, btn_colour, WID_GQ_BUTTON_3), set_fill(1, 0),
                    end_container(),
                end_container(),
            end_container(),
        end_container(),
    ]
}

const NESTED_GOAL_QUESTION_WIDGETS_QUESTION: &[NWidgetPart] = &nested_goal_widgets(
    Colours::COLOUR_LIGHT_BLUE,
    Colours::COLOUR_LIGHT_BLUE,
    STR_GOAL_QUESTION_CAPTION_QUESTION,
);
const NESTED_GOAL_QUESTION_WIDGETS_INFO: &[NWidgetPart] = &nested_goal_widgets(
    Colours::COLOUR_LIGHT_BLUE,
    Colours::COLOUR_LIGHT_BLUE,
    STR_GOAL_QUESTION_CAPTION_INFORMATION,
);
const NESTED_GOAL_QUESTION_WIDGETS_WARNING: &[NWidgetPart] = &nested_goal_widgets(
    Colours::COLOUR_YELLOW,
    Colours::COLOUR_YELLOW,
    STR_GOAL_QUESTION_CAPTION_WARNING,
);
const NESTED_GOAL_QUESTION_WIDGETS_ERROR: &[NWidgetPart] = &nested_goal_widgets(
    Colours::COLOUR_RED,
    Colours::COLOUR_YELLOW,
    STR_GOAL_QUESTION_CAPTION_ERROR,
);

/// The description of one type of question.
const fn question_desc(widgets: &'static [NWidgetPart]) -> RustWindowDesc {
    RustWindowDesc::new(
        WindowPosition::WDP_CENTER,
        "",
        (0, 0),
        WindowClass::WC_GOAL_QUESTION,
        WindowClass::WC_NONE,
        WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
        widgets,
    )
}

/// `_goal_question_list_desc`.
pub(crate) static GOAL_QUESTION_LIST_DESC: [RustWindowDesc; 4] = [
    question_desc(NESTED_GOAL_QUESTION_WIDGETS_QUESTION),
    question_desc(NESTED_GOAL_QUESTION_WIDGETS_INFO),
    question_desc(NESTED_GOAL_QUESTION_WIDGETS_WARNING),
    question_desc(NESTED_GOAL_QUESTION_WIDGETS_ERROR),
];

/// `ShowGoalQuestion`: display a goal question. `id` is the window number to use, `type` the type
/// of question, `button_mask` the buttons to display, and `question` the question to ask.
pub(crate) fn show_goal_question(
    id: u16,
    r#type: GoalQuestionType,
    button_mask: u32,
    question: EncodedString,
) {
    native_assert!(r#type < GoalQuestionType::GQT_END);
    let colour = if r#type == GoalQuestionType::GQT_ERROR {
        TextColour::TC_WHITE
    } else {
        TextColour::TC_BLACK
    };
    GoalQuestionWindow::open(
        &GOAL_QUESTION_LIST_DESC[usize::from(r#type.to_underlying())],
        WindowNumber::from_base(id.into()),
        colour,
        button_mask,
        question,
    );
}
