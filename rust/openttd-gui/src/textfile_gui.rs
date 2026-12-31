/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The window of a text file (`textfile_gui.cpp`), which shows a readme, a changelog or a license, or
//! a page of the manual. What reads the files is in `textfile_gui.rs` of the core.
//!
//! The original derives six classes from `TextfileWindow`. Here the window is one, and generic over
//! where its text is from, a [`TextfileSource`]. Each source stands in the file that is named after
//! the original's: `help_gui.rs`, `network_content_gui.rs`, `network_gui.rs`, `newgrf_gui.rs`,
//! `script_gui.rs` and `settings_gui.rs`.
//!
//! An iterator of the original's is a position in the lines.

mod markdown;

use markdown::{HyperlinkType, classify_hyperlink, make_anchor_slug, next_link};
use openttd_core::control_codes::{
    SCC_GREEN, SCC_LTBLUE, SCC_LTBROWN, SCC_POP_COLOUR, SCC_PUSH_COLOUR,
};
use openttd_core::string_builder::put_utf8;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AlternatingIterator, ArrowWidgetValues, DropDownList, DropDownOptions, Fill, Layouter,
    NWidgetPart, PATHSEPCHAR, PC_WHITE, Point, Rect, RustWindowDesc, SZSP_HORIZONTAL,
    SearchedLines, Subdirectory, TextStyle, TextfileType, TooltipCloseCondition, WidgetDimensions,
    WidgetID, WidgetSize, WidgetType, WindowCell, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, can_continue_realtime_tick, ceil_div,
    check_for_missing_glyphs, debug, draw_clipped_to, draw_string,
    draw_string_multi_line_with_clipping, fio_check_file_exists, get_encoded_string, get_height,
    get_string, get_string_bounding_box, get_string_height, gfx_fill_rect,
    make_drop_down_list_string_item, make_valid, native_str_ends_with_ignore_case, new_window,
    open_browser, read_textfile, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::native_assert;
use openttd_kernels::string_type::{StringValidationSetting, StringValidationSettings};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_JUST_RAW_STRING, STR_TEXTFILE_JUMPLIST, STR_TEXTFILE_JUMPLIST_ITEM,
    STR_TEXTFILE_JUMPLIST_TOOLTIP, STR_TEXTFILE_NAVBACK_TOOLTIP, STR_TEXTFILE_NAVFORWARD_TOOLTIP,
    STR_TEXTFILE_README_CAPTION, STR_TEXTFILE_WRAP_TEXT, STR_TEXTFILE_WRAP_TEXT_TOOLTIP,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_arrow_widget_type_tip, set_fill,
    set_minimal_size, set_minimal_text_lines, set_pip, set_resize, set_scrollbar, set_string_tip,
    set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_TF_BACKGROUND, WID_TF_CAPTION, WID_TF_HSCROLLBAR, WID_TF_JUMPLIST, WID_TF_NAVBACK,
    WID_TF_NAVFORWARD, WID_TF_SEL_JUMPLIST, WID_TF_VSCROLLBAR, WID_TF_WRAPTEXT,
};
use std::cell::Cell;
use std::fmt;

use crate::dropdown::show_drop_down_list;
use crate::misc_gui::gui_show_tooltips;

/// `_nested_textfile_widgets`: widgets for the textfile window.
#[rustfmt::skip]
const NESTED_TEXTFILE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_MAUVE),
        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_MAUVE, WID_TF_NAVBACK), set_fill(0, 1), set_minimal_size(15, 1), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_DECREASE, STR_TEXTFILE_NAVBACK_TOOLTIP),
        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_MAUVE, WID_TF_NAVFORWARD), set_fill(0, 1), set_minimal_size(15, 1), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_INCREASE, STR_TEXTFILE_NAVFORWARD_TOOLTIP),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_MAUVE, WID_TF_CAPTION), set_tool_tip(STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_MAUVE, WID_TF_WRAPTEXT), set_string_tip(STR_TEXTFILE_WRAP_TEXT, STR_TEXTFILE_WRAP_TEXT_TOOLTIP),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_MAUVE),
    end_container(),
    nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_TF_SEL_JUMPLIST),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_MAUVE),
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(WidgetDimensions::UNSCALED.frametext.left, 0, WidgetDimensions::UNSCALED.frametext.right),
                // As this widget can be toggled, it needs to be a multiplier of FS_MONO. So add a spacer that ensures this.
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(1, 0), set_minimal_text_lines(2, 0, FontSize::FS_MONO),
                ncontainer(WidgetType::NWID_VERTICAL),
                    ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_MAUVE, WID_TF_JUMPLIST), set_string_tip(STR_TEXTFILE_JUMPLIST, STR_TEXTFILE_JUMPLIST_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                    ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(1, 0),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_MAUVE, WID_TF_BACKGROUND), set_minimal_size(200, 125), set_resize(1, 12), set_scrollbar(WID_TF_VSCROLLBAR),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_MAUVE, WID_TF_VSCROLLBAR),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::NWID_HSCROLLBAR, Colours::COLOUR_MAUVE, WID_TF_HSCROLLBAR),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_MAUVE),
    end_container(),
];

/// `_textfile_desc`: window definition for the textfile window.
pub(crate) static TEXTFILE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "textfile",
    (630, 460),
    WindowClass::WC_TEXTFILE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_TEXTFILE_WIDGETS,
);

/// How the lines are drawn, in their colour.
const LINE_STYLE: TextStyle = TextStyle {
    colour: TextColour::TC_WHITE,
    align: StringAlignment::SA_LEFT, // And `SA_TOP`, which is no bit.
    underline: false,
    fontsize: FontSize::FS_MONO,
};

/// Where the text of a window is from: what the classes that derive from `TextfileWindow` override.
/// An implementation holds the members that its class adds.
pub(crate) trait TextfileSource: fmt::Debug + Sized + 'static {
    /// The text of the caption, of which `stringid` is the string. The default is the base's.
    fn caption(&self, _this: &TextfileWindow<Self>, stringid: StringID) -> Vec<u8> {
        WindowRef::base_get_widget_string(stringid)
    }

    /// What `AfterLoadText` does before that of `TextfileWindow`.
    fn before_after_load_text(_this: &TextfileWindow<Self>) {}

    /// `OnInvalidateData`.
    fn on_invalidate_data(this: &TextfileWindow<Self>, w: WindowRef, gui_scope: bool) {
        this.base_on_invalidate_data(w, gui_scope);
    }
}

/// `TextfileWindow::Line`.
#[derive(Debug)]
pub(crate) struct Line {
    /// Number of visual lines for this line.
    num_lines: i32,
    wrapped_width: i32,
    max_width: i32,
    /// Colour to render text line in.
    colour: TextColour,
    /// Contents of the line.
    pub(crate) text: Vec<u8>,
}

impl Line {
    fn new(text: &[u8]) -> Self {
        Self {
            num_lines: 1,
            wrapped_width: 0,
            max_width: -1,
            colour: TextColour::TC_WHITE,
            text: text.to_vec(),
        }
    }
}

/// `TextfileWindow::Hyperlink`.
#[derive(Debug)]
struct Hyperlink {
    /// Which line the link is on.
    line: usize,
    /// Character position on line the link begins.
    begin: usize,
    /// Character position on line the link end.
    end: usize,
    /// Destination for the link.
    destination: Vec<u8>,
}

/// `TextfileWindow::HistoryEntry`.
#[derive(Debug)]
struct HistoryEntry {
    /// File the history entry is in.
    filepath: Vec<u8>,
    /// Scrolling position the file was at at navigation time.
    scrollpos: i32,
}

/// The text and what was found in it.
#[derive(Debug, Default)]
pub(crate) struct Text {
    /// The text, split into lines in a table with lines.
    pub(crate) lines: Vec<Line>,
    /// Table of contents list, line numbers.
    jumplist: Vec<usize>,
    /// Clickable links in lines. As in the original, those of the texts before stay.
    links: Vec<Hyperlink>,
    /// Anchor names of headings that can be linked to.
    link_anchors: Vec<Hyperlink>,
}

impl Text {
    /// `GetIteratorFromPosition`: the line at a position of the scrollbar.
    fn line_from_position(&self, mut pos: i32) -> usize {
        let found = self.lines.iter().position(|line| {
            pos = pos.wrapping_sub(line.num_lines);
            pos <= 0
        });
        found.unwrap_or(self.lines.len())
    }

    /// The line of the heading that a link names, with its `#`.
    fn anchor_line(&self, destination: &[u8]) -> Option<usize> {
        let mut anchors = self.link_anchors.iter();
        let anchor = anchors.find(|anchor| anchor.destination == destination)?;
        Some(anchor.line)
    }

    /// `FindHyperlinksInMarkdown`: find any hyperlinks in a given line.
    fn find_hyperlinks_in_markdown(&mut self, line_index: usize, trusted: bool) {
        let text = &self.lines[line_index].text;
        let mut last_match_end = 0;
        let mut fixed_line = Vec::new();

        let mut from = 0;
        while let Some(found) = next_link(text, from) {
            let destination = &text[found.destination];
            let link_colour = match classify_hyperlink(destination, trusted) {
                HyperlinkType::Internal => Some(SCC_GREEN),
                HyperlinkType::Web => Some(SCC_LTBLUE),
                HyperlinkType::File => Some(SCC_LTBROWN),
                // Don't make other link types fancy as they aren't handled (yet).
                HyperlinkType::Unknown => None,
            };

            let mut link = Hyperlink {
                line: line_index,
                begin: 0,
                end: 0,
                destination: destination.to_vec(),
            };
            if let Some(link_colour) = link_colour {
                // Format the link to look like a link.
                fixed_line.extend_from_slice(&text[last_match_end..found.start]);
                link.begin = fixed_line.len();
                put_utf8(&mut fixed_line, SCC_PUSH_COLOUR);
                put_utf8(&mut fixed_line, link_colour);
                fixed_line.extend_from_slice(&text[found.text]);
                link.end = fixed_line.len();
                put_utf8(&mut fixed_line, SCC_POP_COLOUR);
                last_match_end = found.end;
            }
            self.links.push(link);

            // Find next link.
            from = found.end;
        }
        if last_match_end == 0 {
            return; // nothing found
        }

        // Add remaining text on line.
        fixed_line.extend_from_slice(&text[last_match_end..]);

        // Overwrite original line text with "fixed" line text.
        self.lines[line_index].text = fixed_line;
    }

    /// `AfterLoadMarkdown`: post-processing of markdown files.
    fn after_load_markdown(&mut self, trusted: bool) {
        for line_index in 0..self.lines.len() {
            // Find and mark all hyperlinks in the line.
            self.find_hyperlinks_in_markdown(line_index, trusted);

            // All lines beginning with # are headings.
            let line = &mut self.lines[line_index];
            if line.text.starts_with(b"#") {
                line.colour = TextColour::TC_GOLD;
                self.link_anchors.push(Hyperlink {
                    line: line_index,
                    begin: 0,
                    end: 0,
                    destination: make_anchor_slug(&line.text),
                });
                self.jumplist.push(line_index);
            }
        }
    }
}

/// `TextfileWindow::ReflowState`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReflowState {
    /// Nothing has been reflowed.
    None,
    /// Content has been reflowed.
    Reflowed,
    /// Visible content has been reflowed.
    VisibleReflowed,
}

/// `TextfileWindow`: window for displaying a textfile.
#[derive(Debug)]
pub(crate) struct TextfileWindow<S: TextfileSource> {
    /// Type of textfile to view.
    pub(crate) file_type: TextfileType,
    /// Filename of the textfile.
    pub(crate) filename: WindowCell<Vec<u8>>,
    /// Full path to the filename.
    pub(crate) filepath: WindowCell<Vec<u8>>,
    pub(crate) text: WindowCell<Text>,
    /// Browsing history in this window.
    history: WindowCell<Vec<HistoryEntry>>,
    /// Position in browsing history (for forward movement).
    history_pos: Cell<usize>,
    /// Whether the content is trusted (read: not from content like `NewGRF`s, etc).
    pub(crate) trusted: Cell<bool>,
    /// Maximum length of unwrapped text line.
    max_width: Cell<i32>,
    /// Number of lines of text, taking account of wrapping.
    num_lines: Cell<usize>,
    /// The lines that are still to be reflowed.
    reflow: WindowCell<AlternatingIterator>,
    /// The first and the last visible line.
    visible: Cell<(usize, usize)>,
    /// The members of the derived class.
    source: S,
}

/// The original's `static_cast<int>` of a `size_t`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original casts the number of a line and a part of a width to int"
)]
const fn to_int(value: usize) -> i32 {
    value as i32
}

/// The part of a path behind its last separator.
fn name_of(filepath: &[u8]) -> Vec<u8> {
    let mut parts = filepath.rsplit(|&c| c == PATHSEPCHAR);
    parts.next().unwrap_or_default().to_vec()
}

impl<S: TextfileSource> TextfileWindow<S> {
    /// The constructor, `ConstructWindow`, and then `load`, the rest of the derived constructor.
    pub(crate) fn open(
        parent: Option<WindowRef>,
        file_type: TextfileType,
        source: S,
        load: impl FnOnce(&Self, WindowRef),
    ) -> WindowRef {
        new_window(
            &TEXTFILE_DESC,
            |_| Self {
                file_type,
                filename: WindowCell::default(),
                filepath: WindowCell::default(),
                text: WindowCell::default(),
                history: WindowCell::default(),
                history_pos: Cell::new(0),
                trusted: Cell::new(false),
                max_width: Cell::new(0),
                num_lines: Cell::new(0),
                reflow: WindowCell::default(),
                visible: Cell::new((0, 0)),
                source,
            },
            |this, w| {
                w.set_parent(parent);

                w.create_nested_tree();
                let file_type = file_type.to_underlying();
                let caption = w.core_widget(WID_TF_CAPTION);
                caption.set_string(StringID::from_base(
                    STR_TEXTFILE_README_CAPTION.base() + u32::from(file_type),
                ));
                caption.set_tool_tip(STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS);
                w.set_displayed_plane(WID_TF_SEL_JUMPLIST, SZSP_HORIZONTAL);
                w.finish_init_nested(WindowNumber::from_base(file_type.into()));

                w.disable_widget(WID_TF_NAVBACK);
                w.disable_widget(WID_TF_NAVFORWARD);
                w.scrollbar(WID_TF_HSCROLLBAR).set_step_size(10); // Speed up horizontal scrollbar

                load(this, w);
            },
        )
    }

    /// The members of the derived class.
    pub(crate) const fn source(&self) -> &S {
        &self.source
    }

    /// `ReflowContent`: reset the reflow process to start on the next UI tick.
    fn reflow_content(&self, w: WindowRef) {
        let pos = w.scrollbar(WID_TF_VSCROLLBAR).pos();
        self.text.with(|text| {
            // Minimum number of lines that will be flowed.
            if self.num_lines.get() == 0 {
                self.num_lines.set(text.lines.len());
            }

            let middle = text.line_from_position(pos);
            let lines = AlternatingIterator::new(text.lines.len(), middle);
            self.reflow.with_mut(|reflow| *reflow = lines);
        });
    }

    /// `SetupScrollbars`: set scrollbars to the right lengths.
    fn setup_scrollbars(&self, w: WindowRef) {
        let wrapped = Self::is_text_wrapped(w);
        w.scrollbar(WID_TF_VSCROLLBAR)
            .set_count(self.num_lines.get());
        let columns = if wrapped {
            0
        } else {
            ceil_div(self.max_width.get().cast_unsigned(), w.resize().step_width)
        };
        w.scrollbar(WID_TF_HSCROLLBAR).set_count(columns as usize);

        w.set_widget_dirty(WID_TF_VSCROLLBAR);
        w.set_widget_dirty(WID_TF_HSCROLLBAR);
        w.set_widget_disabled_state(WID_TF_HSCROLLBAR, wrapped);
    }

    /// `GetHyperlink`: the destination of the hyperlink at the given position, or none if there is
    /// no hyperlink.
    fn get_hyperlink(&self, w: WindowRef, pt: Point) -> Option<Vec<u8>> {
        let frametext = widget_dimensions().frametext;
        // Which line was clicked.
        let row = w.get_row_from_widget(
            pt.y,
            WID_TF_BACKGROUND,
            frametext.top.into(),
            get_height(FontSize::FS_MONO),
        );
        let clicked_row = row.wrapping_add(w.scrollbar(WID_TF_VSCROLLBAR).pos());

        self.text.with(|text| {
            if text.links.is_empty() {
                return None;
            }

            let mut visible_line = 0;
            let line_index = text.lines.iter().position(|l| {
                visible_line += l.num_lines;
                (visible_line - l.num_lines) <= clicked_row && visible_line > clicked_row
            })?;

            let line = &text.lines[line_index];
            let top = visible_line - line.num_lines;
            let subline = (clicked_row - top).cast_unsigned() as usize;
            debug!(
                misc,
                4,
                "TextfileWindow check hyperlink: clicked_row={clicked_row}, line_index={line_index}, line.top={top}, subline={subline}"
            );

            // Find hyperlinks in this line.
            let mut found_links = text
                .links
                .iter()
                .filter(|link| link.line == line_index)
                .peekable();
            found_links.peek()?;

            // Build line layout to figure out character position that was clicked.
            let width = if line.wrapped_width == 0 {
                i32::MAX
            } else {
                line.wrapped_width
            };
            let layout = Layouter::new(&line.text, width, FontSize::FS_MONO);
            native_assert!(subline < layout.num_lines());
            let x = pt.x - i32::from(frametext.left);
            let char_index = layout.get_char_at_position(&line.text, x, subline)?;
            debug!(
                misc,
                4,
                "TextfileWindow check hyperlink click: line={line_index}, subline={subline}, char_index={char_index}"
            );

            // Found character index in line, check if any links are at that position.
            let found = found_links.find(|link| {
                debug!(
                    misc,
                    4,
                    "Checking link from char {} to {}", link.begin, link.end
                );
                char_index >= link.begin && char_index < link.end
            })?;
            debug!(
                misc,
                4,
                "Returning link with destination: {}",
                String::from_utf8_lossy(&found.destination)
            );
            Some(found.destination.clone())
        })
    }

    /// `AppendHistory`: append the new location to the history, so the user can go back.
    /// `filepath` is the location the user is navigating to.
    fn append_history(&self, w: WindowRef, filepath: &[u8]) {
        self.history
            .with_mut(|history| history.truncate(self.history_pos.get() + 1));
        self.update_history_scrollpos(w);
        let entries = self.history.with_mut(|history| {
            history.push(HistoryEntry {
                filepath: filepath.to_vec(),
                scrollpos: 0,
            });
            history.len()
        });
        w.set_widget_disabled_state(WID_TF_NAVBACK, false);
        w.disable_widget(WID_TF_NAVFORWARD);
        self.history_pos.set(entries - 1);
    }

    /// `UpdateHistoryScrollpos`: update the scroll position to the current, so we can restore there
    /// if we go back.
    fn update_history_scrollpos(&self, w: WindowRef) {
        let scrollpos = w.scrollbar(WID_TF_VSCROLLBAR).pos();
        self.history
            .with_mut(|history| history[self.history_pos.get()].scrollpos = scrollpos);
    }

    /// `NavigateHistory`: navigate through the history, either forward or backward. `delta` is the
    /// direction to navigate.
    fn navigate_history(&self, w: WindowRef, delta: isize) {
        let entries = self.history.with(Vec::len);
        let Some(history_pos) = self.history_pos.get().checked_add_signed(delta) else {
            return;
        };
        if history_pos >= entries {
            return;
        }

        self.update_history_scrollpos(w);
        self.history_pos.set(history_pos);

        let (filepath, scrollpos) = self.history.with(|history| {
            let entry = &history[history_pos];
            (entry.filepath.clone(), entry.scrollpos)
        });
        if self.filepath.with(|current| *current != filepath) {
            self.filename.with_mut(|name| *name = name_of(&filepath));
            self.filepath.with_mut(|path| path.clone_from(&filepath));
            self.load_textfile(w, &filepath, Subdirectory::NO_DIRECTORY);
        }

        w.set_widget_disabled_state(WID_TF_NAVFORWARD, history_pos + 1 >= entries);
        w.set_widget_disabled_state(WID_TF_NAVBACK, history_pos == 0);
        let _ = w.scrollbar(WID_TF_VSCROLLBAR).set_position(scrollpos);
        let _ = w.scrollbar(WID_TF_HSCROLLBAR).set_position(0);
        w.set_dirty();
    }

    /// `OnHyperlinkClick`: handle the clicking on a hyperlink, by its destination.
    fn on_hyperlink_click(&self, w: WindowRef, destination: &[u8]) {
        match classify_hyperlink(destination, self.trusted.get()) {
            HyperlinkType::Internal => {
                if let Some(line) = self.text.with(|text| text.anchor_line(destination)) {
                    let filepath = self.filepath.with(Clone::clone);
                    self.append_history(w, &filepath);
                    self.scroll_to_line(w, line);
                    self.update_history_scrollpos(w);
                }
            }

            HyperlinkType::Web => open_browser(destination),

            HyperlinkType::File => self.navigate_to_file(w, destination),

            // Do nothing
            HyperlinkType::Unknown => {}
        }
    }

    /// `NavigateToFile`: navigate to the requested file. The line to scroll to, which the original
    /// takes too, is always the first.
    fn navigate_to_file(&self, w: WindowRef, newfile: &[u8]) {
        // Double-check that the file link begins with ./ as a relative path.
        let Some(newfile) = newfile.strip_prefix(b"./") else {
            return;
        };

        // Get the path portion of the current file path.
        let mut newpath = self.filepath.with(Clone::clone);
        let pos = newpath.iter().rposition(|&c| c == PATHSEPCHAR);
        newpath.truncate(pos.map_or(0, |pos| pos + 1));

        // Check and remove for anchor in link. Do this before we find the filename, as people might
        // have a / after the hash.
        let anchor_pos = newfile.iter().position(|&c| c == b'#');
        let (newfile, anchor) = newfile.split_at(anchor_pos.unwrap_or(newfile.len()));

        // Now the anchor is gone, check if this is a markdown or textfile.
        if !native_str_ends_with_ignore_case(newfile, b".md")
            && !native_str_ends_with_ignore_case(newfile, b".txt")
        {
            return;
        }

        // Convert link destination to acceptable local filename (replace forward slashes with
        // correct path separator), and paste the two together.
        let separated = newfile
            .iter()
            .map(|&c| if c == b'/' { PATHSEPCHAR } else { c });
        newpath.extend(separated);

        // Check file exists.
        if !fio_check_file_exists(&newpath, Subdirectory::NO_DIRECTORY) {
            return;
        }

        // Update history.
        self.append_history(w, &newpath);

        // Load the new file.
        self.filepath.with_mut(|path| path.clone_from(&newpath));
        self.filename.with_mut(|name| *name = name_of(&newpath));

        self.load_textfile(w, &newpath, Subdirectory::NO_DIRECTORY);

        let _ = w.scrollbar(WID_TF_HSCROLLBAR).set_position(0);
        let _ = w.scrollbar(WID_TF_VSCROLLBAR).set_position(0);

        if anchor.is_empty() {
            self.scroll_to_line(w, 0);
        } else if let Some(line) = self.text.with(|text| text.anchor_line(anchor)) {
            self.scroll_to_line(w, line);
            self.update_history_scrollpos(w);
        } else {
            self.scroll_to_line(w, 0);
        }
    }

    /// `AfterLoadText`: post-processing after the text is loaded.
    fn after_load_text(&self, w: WindowRef) {
        S::before_after_load_text(self);

        let is_markdown = self
            .filename
            .with(|filename| native_str_ends_with_ignore_case(filename, b".md"));
        let has_headings = self.text.with_mut(|text| {
            text.link_anchors.clear();

            if is_markdown {
                text.after_load_markdown(self.trusted.get());
            }
            !text.jumplist.is_empty()
        });

        let plane = if has_headings { 0 } else { SZSP_HORIZONTAL };
        if w.set_displayed_plane(WID_TF_SEL_JUMPLIST, plane) {
            w.re_init(0, 0, false);
        }
    }

    /// `OnInvalidateData` of `TextfileWindow`.
    fn base_on_invalidate_data(&self, w: WindowRef, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        self.reflow_content(w);
        self.setup_scrollbars(w);
    }

    /// `ContinueReflow`.
    fn continue_reflow(&self, w: WindowRef) -> ReflowState {
        let mut reflow = self.reflow.with(Clone::clone);
        if reflow.len() == 0 {
            return ReflowState::None;
        }

        let window_width = w
            .core_widget(WID_TF_BACKGROUND)
            .current_x()
            .wrapping_sub(widget_dimensions().frametext.horizontal())
            .cast_signed();

        let wrapped = Self::is_text_wrapped(w);
        let mut dirty = false;
        let vscroll = w.scrollbar(WID_TF_VSCROLLBAR);
        let mut pos = vscroll.pos();
        let (visible_first, visible_last) = self.visible.get();

        self.text.with_mut(|text| {
            loop {
                let mut after = reflow.clone();
                let Some(index) = after.next() else {
                    break;
                };
                let line = &mut text.lines[index];

                let old_lines = line.num_lines;
                if wrapped {
                    if line.wrapped_width != window_width {
                        line.num_lines =
                            get_string_height(&line.text, window_width, FontSize::FS_MONO)
                                / get_height(FontSize::FS_MONO);
                        line.wrapped_width = window_width;
                    }
                } else {
                    if line.max_width == -1 {
                        let size = get_string_bounding_box(&line.text, FontSize::FS_MONO);
                        line.max_width = size.width.cast_signed();
                        self.max_width.set(self.max_width.get().max(line.max_width));
                    }
                    line.num_lines = 1;
                    line.wrapped_width = 0;
                }

                // Adjust the total number of lines.
                let added = line.num_lines - old_lines;
                self.num_lines
                    .set(self.num_lines.get().wrapping_add_signed(added as isize));

                // Maintain scroll position.
                if visible_first > index {
                    pos += added;
                }

                // Mark dirty if visible range is touched.
                if index >= visible_first && index <= visible_last {
                    dirty = true;
                }

                if !can_continue_realtime_tick() {
                    // The next tick starts with this line again.
                    break;
                }
                reflow = after;
            }
        });
        self.reflow.with_mut(|left| *left = reflow);

        if vscroll.set_position(pos) {
            dirty = true;
        }

        if dirty {
            ReflowState::VisibleReflowed
        } else {
            ReflowState::Reflowed
        }
    }

    /// `UpdateVisibleIterators`.
    fn update_visible_iterators(&self, w: WindowRef) {
        let vscroll = w.scrollbar(WID_TF_VSCROLLBAR);
        let (pos, cap) = (vscroll.pos(), vscroll.cap());
        self.visible.set(self.text.with(|text| {
            let first = text.line_from_position(pos);

            // The last visible iterator ignores line wrapping so that it does not need to change
            // when line heights change.
            let last = first + cap.cast_unsigned() as usize + 1;
            (first, last.min(text.lines.len()))
        }));
    }

    /// `ScrollToLine`.
    fn scroll_to_line(&self, w: WindowRef, line: usize) {
        let sb = w.scrollbar(WID_TF_VSCROLLBAR);
        let newpos = self.text.with(|text| {
            text.lines
                .iter()
                .take(line)
                .map(|l| l.num_lines)
                .sum::<i32>()
        });
        let _ = sb.set_position(newpos.min(sb.count() - sb.cap()));
        self.update_visible_iterators(w);
        self.reflow_content(w);
        w.set_dirty();
    }

    /// `IsTextWrapped`.
    fn is_text_wrapped(w: WindowRef) -> bool {
        w.is_widget_lowered(WID_TF_WRAPTEXT)
    }

    /// `LoadTextfile`: loads the textfile text from file and setup the lines.
    pub(crate) fn load_textfile(&self, w: WindowRef, textfile: &[u8], dir: Subdirectory) {
        self.text.with_mut(|text| {
            text.lines.clear();
            text.jumplist.clear();
        });
        // The original's iterators of an unfinished reflow would now point into freed lines.
        self.reflow
            .with_mut(|reflow| *reflow = AlternatingIterator::default());

        if w.set_displayed_plane(WID_TF_SEL_JUMPLIST, SZSP_HORIZONTAL) {
            w.re_init(0, 0, false);
        }

        if textfile.is_empty() {
            return;
        }

        let Some(buf) = read_textfile(textfile, dir) else {
            return;
        };

        // Check for the byte-order-mark, and skip it if needed.
        let buf = buf.strip_prefix("\u{feff}".as_bytes()).unwrap_or(&buf);

        // Update the filename.
        self.filepath.with_mut(|path| *path = textfile.to_vec());
        self.filename.with_mut(|name| *name = name_of(textfile));
        // If it's the first file being loaded, add to history.
        self.history.with_mut(|history| {
            if history.is_empty() {
                history.push(HistoryEntry {
                    filepath: textfile.to_vec(),
                    scrollpos: 0,
                });
            }
        });

        // Process the loaded text into lines, and do any further parsing needed.
        self.load_text(w, buf);
    }

    /// `LoadText`: load a text into the textfile viewer. This will split the text into newlines and
    /// stores it for fast drawing.
    pub(crate) fn load_text(&self, w: WindowRef, buf: &[u8]) {
        let settings = StringValidationSettings::from_element(
            StringValidationSetting::ReplaceWithQuestionMark,
        ) | StringValidationSettings::from_element(
            StringValidationSetting::AllowNewline,
        ) | StringValidationSettings::from_element(
            StringValidationSetting::ReplaceTabCrNlWithSpace,
        );
        let valid = make_valid(buf, settings);

        // Split the string on newlines.
        self.text.with_mut(|text| {
            text.lines = valid.split(|&c| c == b'\n').map(Line::new).collect();
        });

        self.after_load_text(w);
        self.reflow_content(w);

        check_for_missing_glyphs(Some(self));

        // The font may have changed when searching for glyphs, so ensure widget sizes are updated
        // just in case.
        w.re_init(0, 0, false);
    }
}

impl<S: TextfileSource> SearchedLines for TextfileWindow<S> {
    fn any_line(&self, test: &mut dyn FnMut(&[u8]) -> bool) -> bool {
        self.text
            .with(|text| text.lines.iter().any(|line| test(&line.text)))
    }
}

impl<S: TextfileSource> WindowHandler for TextfileWindow<S> {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_TF_CAPTION {
            return self.source.caption(self, stringid);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_TF_BACKGROUND {
            let line_height = get_height(FontSize::FS_MONO).cast_unsigned();
            size.resize.width = line_height; // Width is not available here as the font may not be loaded yet.
            size.resize.height = line_height;
            size.fill.height = line_height;

            // At least 4 lines are visible.
            size.size.height = 4 * line_height + widget_dimensions().frametext.vertical();
            size.size.width = size.size.width.max(200); // At least 200 pixels wide.
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_TF_WRAPTEXT => {
                w.toggle_widget_lowered_state(WID_TF_WRAPTEXT);
                w.invalidate_data(0, true);
            }

            WID_TF_JUMPLIST => {
                let list = self.text.with(|text| {
                    let mut list = DropDownList::new();
                    for &line in &text.jumplist {
                        let heading = StringParameterData::String(&text.lines[line].text);
                        list.push(make_drop_down_list_string_item(
                            get_string(STR_TEXTFILE_JUMPLIST_ITEM, [heading]),
                            to_int(line),
                            false,
                            false,
                        ));
                    }
                    list
                });
                show_drop_down_list(w, list, -1, widget, 0, DropDownOptions::EMPTY);
            }

            WID_TF_NAVBACK => self.navigate_history(w, -1),

            WID_TF_NAVFORWARD => self.navigate_history(w, 1),

            WID_TF_BACKGROUND => {
                if let Some(link) = self.get_hyperlink(w, pt) {
                    self.on_hyperlink_click(w, &link);
                }
            }

            _ => {}
        }
    }

    fn on_tooltip(
        &self,
        w: WindowRef,
        pt: Point,
        widget: WidgetID,
        close_cond: TooltipCloseCondition,
    ) -> bool {
        if widget != WID_TF_BACKGROUND {
            return false;
        }

        let Some(link) = self.get_hyperlink(w, pt) else {
            return false;
        };

        let text = get_encoded_string(STR_JUST_RAW_STRING, &[StringParameterData::String(&link)]);
        gui_show_tooltips(Some(w), &text, close_cond);

        true
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        let dimensions = widget_dimensions();
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let remaining = self.reflow.with(ExactSizeIterator::len);
        if widget == WID_TF_CAPTION && remaining != 0 {
            // Draw a progress bar in the caption.
            let fr = r
                .shrink(dimensions.captiontext)
                .with_height(dimensions.vsep_normal, true);
            let lines = self.text.with(|text| text.lines.len());
            let width = to_int(remaining * fr.width().cast_unsigned() as usize / lines);
            gfx_fill_rect(fr.with_width(width, !rtl), Fill::Checker(PC_WHITE));
        }

        if widget != WID_TF_BACKGROUND {
            return;
        }

        let fr = r.shrink(dimensions.frametext);

        draw_clipped_to(fr, || {
            // Draw content (now coordinates given to DrawString* are local to the new clipping
            // region).
            let mut fr = fr.translate(-fr.left, -fr.top);
            let line_height = get_height(FontSize::FS_MONO);

            if !Self::is_text_wrapped(w) {
                let step_width = w.resize().step_width.cast_signed();
                fr = w.scrollbar(WID_TF_HSCROLLBAR).scroll_rect(fr, step_width);
            }

            let vscroll = w.scrollbar(WID_TF_VSCROLLBAR);
            let pos = vscroll.pos();
            let cap = vscroll.cap();
            let mut cur_line = 0;
            self.text.with(|text| {
                for line in &text.lines {
                    let top = cur_line;
                    cur_line += line.num_lines;
                    if cur_line <= pos {
                        continue;
                    }
                    if top > pos + cap {
                        break;
                    }

                    let y_offset = (top - pos) * line_height;
                    let style = TextStyle {
                        colour: line.colour,
                        ..LINE_STYLE
                    };
                    if line.wrapped_width != 0 {
                        let tr = fr
                            .with_width(line.wrapped_width, rtl)
                            .with_y(y_offset, y_offset + line.num_lines * line_height);
                        let _ = draw_string_multi_line_with_clipping(tr, &line.text, style);
                    } else {
                        draw_string(fr.left, fr.right, y_offset, &line.text, style);
                    }
                }
            });
        });
    }

    fn on_resize(&self, w: WindowRef) {
        let dimensions = widget_dimensions();
        let (vertical, horizontal) = (
            dimensions.frametext.vertical().cast_signed(),
            dimensions.framerect.horizontal().cast_signed(),
        );
        w.scrollbar(WID_TF_VSCROLLBAR)
            .set_capacity_from_widget(w, WID_TF_BACKGROUND, vertical);
        w.scrollbar(WID_TF_HSCROLLBAR)
            .set_capacity_from_widget(w, WID_TF_BACKGROUND, horizontal);

        self.update_visible_iterators(w);
        self.reflow_content(w);
        self.setup_scrollbars(w);
    }

    fn on_init(&self, w: WindowRef) {
        // If font has changed we need to recalculate the maximum width.
        self.num_lines.set(0);
        self.max_width.set(0);
        self.text.with_mut(|text| {
            for line in &mut text.lines {
                line.max_width = -1;
                line.num_lines = 1;
                line.wrapped_width = 0;
            }
        });

        self.reflow_content(w);
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        S::on_invalidate_data(self, w, gui_scope);
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if widget != WID_TF_JUMPLIST {
            return;
        }

        self.scroll_to_line(w, index.cast_unsigned() as usize);
    }

    fn on_realtime_tick(&self, w: WindowRef, _delta_ms: u32) {
        let r = self.continue_reflow(w);
        if r == ReflowState::None {
            return;
        }

        self.setup_scrollbars(w);

        if r == ReflowState::VisibleReflowed {
            w.set_widget_dirty(WID_TF_BACKGROUND);
            self.update_visible_iterators(w);
        }

        // Caption is always dirty.
        w.set_widget_dirty(WID_TF_CAPTION);
    }

    fn on_scrollbar_scroll(&self, w: WindowRef, widget: WidgetID) {
        if widget != WID_TF_VSCROLLBAR {
            return;
        }

        self.update_visible_iterators(w);
        self.reflow_content(w);
    }
}

/// `parent->CloseChildWindowById(WC_TEXTFILE, file_type)`, with which each opener starts.
pub(crate) fn close_textfile_of(parent: WindowRef, file_type: TextfileType) {
    let number = WindowNumber::from_base(file_type.to_underlying().into());
    parent.close_child_window_by_id(WindowClass::WC_TEXTFILE, number);
}
