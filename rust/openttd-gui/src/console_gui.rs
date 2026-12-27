/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The in-game console (`console_gui.cpp`): its window, the lines that it shows, its command line
//! with the completion of commands, and the history of what was typed. The commands and the prints
//! are in the core (`console_func.rs`), which calls the functions here through `RustWindows`.
//!
//! What the console keeps outlives its window, and is [`CONSOLE`]. The safety contract is that of
//! `GameState`: the game-state mutex or startup serializes its use. [`with_console`] lends it to
//! a closure that enters no window, prints nothing and runs no command, as each of them may come
//! back here.

use openttd_core::byte_strings::{WHITESPACE_NO_NEWLINE, trim_view};
use openttd_core::string_builder::put_utf8;
use openttd_core::string_type::CHAR_TD_LRM;
use openttd_kernels::gfx_type::{
    Colours, Fill, FontSize, StringAlignment, TextColour, WindowKeyCodes,
};
use openttd_kernels::gui_api::{
    AutoCompletion, CC_COMMAND, CC_WHITE, EventState, GameState, HandleKeyPressResult,
    ICON_CMDLN_SIZE, IConsoleModes, IntervalTimer, NWidgetPart, PC_BLACK, PC_DARK_RED, Point, Rect,
    RustWindowDesc, Suggestions, TextStyle, Textbuf, WidgetID, WidgetType, WindowClass,
    WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef, clipboard_for,
    close_window_by_id, draw_string, draw_string_multi_line, edit_box_gained_focus,
    edit_box_lost_focus, focused_window, get_character_width, get_height, get_string,
    get_string_bounding_box, gfx_fill_rect, iconsole_exec_typed, iconsole_print, is_whitespace,
    mark_whole_screen_dirty, names_that_start_with, new_window, openttd_revision, resize_window,
    screen_size, set_window_dirty, settings_client, widget_dimensions,
};
use openttd_kernels::services_assert::native_assert;
use openttd_kernels::strings_type::StringParameterData;
use openttd_kernels::table::strings::STR_JUST_RAW_STRING;
use openttd_kernels::widget::part_functions::{nwidget_id, set_resize};
use openttd_kernels::widgets::WID_C_BACKGROUND;
use std::cell::Cell;
use std::collections::VecDeque;

const ICON_HISTORY_SIZE: usize = 20;
const ICON_RIGHT_BORDERWIDTH: i32 = 10;
const ICON_BOTTOM_BORDERWIDTH: i32 = 12;

/// `IConsoleLine`: container for a single line of console output.
struct IConsoleLine {
    /// The data to store.
    buffer: Vec<u8>,
    /// The colour of the line.
    colour: TextColour,
    /// The amount of time the line is in the backlog.
    time: u16,
}

/// What the original's file and its window class keep in statics.
struct Console {
    /// `_iconsole_buffer`: the console backlog buffer. Item index 0 is the newest line.
    buffer: VecDeque<IConsoleLine>,
    /// `_iconsole_cmdline`: main console cmd buffer.
    cmdline: Textbuf,
    /// `_iconsole_tab_completion`.
    tab_completion: AutoCompletion,
    /// `_iconsole_history`: what was typed, the latest first.
    history: VecDeque<Vec<u8>>,
    /// `_iconsole_historypos`: the place in the history that the command line shows, or -1.
    historypos: isize,
    /// `IConsoleWindow::scroll`: how many lines the window is scrolled back.
    scroll: usize,
}

static CONSOLE: GameState<Option<Console>> = GameState::new(None);

/// `_iconsole_mode`, which the windows of the chat read.
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
#[unsafe(export_name = "_iconsole_mode")]
static ICONSOLE_MODE: GameState<IConsoleModes> = GameState::new(IConsoleModes::ICONSOLE_FULL);

/// Make the console before `main`, as the original's statics are. No language is loaded yet, so
/// its command line has the words of English for good.
#[expect(unsafe_code, reason = "stores the module's static")]
pub(crate) fn make_console() {
    let console = Console {
        buffer: VecDeque::new(),
        cmdline: Textbuf::new(ICON_CMDLN_SIZE, u16::MAX),
        tab_completion: AutoCompletion::default(),
        history: VecDeque::new(),
        historypos: 0,
        scroll: 0,
    };
    // SAFETY: The module's contract; nothing has borrowed it yet.
    unsafe { *CONSOLE.get() = Some(console) };
}

/// Use the console in place. `use_console` enters no window, prints nothing and runs no command.
#[expect(unsafe_code, reason = "borrows the module's static")]
fn with_console<R>(use_console: impl FnOnce(&mut Console) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends with `use_console`.
    let console = unsafe { &mut *CONSOLE.get() };
    use_console(console.as_mut().expect("openttd_rust_gui_bind makes it"))
}

/// `_iconsole_mode`.
#[expect(unsafe_code, reason = "one load of the module's static")]
fn iconsole_mode() -> IConsoleModes {
    // SAFETY: The module's contract.
    unsafe { ICONSOLE_MODE.get().read() }
}

/// `_iconsole_mode = mode`.
#[expect(unsafe_code, reason = "one store of the module's static")]
fn set_iconsole_mode(mode: IConsoleModes) {
    // SAFETY: The module's contract.
    unsafe { ICONSOLE_MODE.get().write(mode) };
}

/// `ConsoleAutoCompletion`: the commands and aliases.
struct ConsoleSuggestions;

impl Suggestions for ConsoleSuggestions {
    fn get_suggestions(&self, prefix: &[u8], query: &[u8]) -> Vec<Vec<u8>> {
        let prefix = trim_view(prefix, WHITESPACE_NO_NEWLINE);

        // We only suggest commands or aliases, so we only do it for the first token or an argument
        // to help command.
        if !prefix.is_empty() && prefix != b"help" {
            return Vec::new();
        }

        names_that_start_with(query)
    }

    fn apply_suggestion(&self, textbuf: &mut Textbuf, prefix: &[u8], suggestion: &[u8]) {
        textbuf.assign(&[prefix, suggestion, b" "].concat());
    }
}

impl Console {
    /// The most lines that a window with room for `visible_lines` can be scrolled back.
    fn max_scroll(&self, visible_lines: usize) -> usize {
        if visible_lines > self.buffer.len() {
            0
        } else {
            self.buffer.len() + 1 - visible_lines
        }
    }

    /// `IConsoleResetHistoryPos`.
    const fn reset_history_pos(&mut self) {
        self.historypos = -1;
    }

    /// What follows a change of the command line by a key or an input method.
    fn end_scrolling(&mut self) {
        self.scroll = 0;
        self.reset_history_pos();
    }

    /// `IConsoleHistoryAdd`: add the entered line into the history so you can look it back
    /// scroll, etc. Put it to the beginning as it is the latest text. The text to be entered
    /// into the 'history' is that of the command line. Returns the command to execute.
    fn history_add(&mut self) -> Option<Vec<u8>> {
        let cmd = self.cmdline.text();

        // Strip all spaces at the begin
        let begin = cmd.iter().position(|&c| !is_whitespace(c.into()));

        // Do not put empty command in history
        let cmd = &cmd[begin?..];

        // Do not put in history if command is same as previous
        if self.history.front().is_none_or(|front| front != cmd) {
            self.history.push_front(cmd.to_vec());
            self.history.truncate(ICON_HISTORY_SIZE);
        }

        // Reset the history position
        self.reset_history_pos();
        self.history.front().cloned()
    }

    /// `IConsoleHistoryNavigate`: navigate Up/Down in the history of typed commands. `step`:
    /// go further back in history (+1), go to recently typed commands (-1).
    fn history_navigate(&mut self, step: isize) {
        if self.history.is_empty() {
            return; // Empty history
        }
        let last = self.history.len().cast_signed() - 1;
        self.historypos = (self.historypos + step).clamp(-1, last);

        match usize::try_from(self.historypos) {
            Err(_) => self.cmdline.delete_all(),
            Ok(position) => self.cmdline.assign(&self.history[position]),
        }
        self.tab_completion.reset();
    }

    /// `TruncateBuffer`: remove old lines from the backlog buffer.
    ///
    /// The buffer is limited by a maximum size and a minimum age. Every time truncation runs, all
    /// lines in the buffer are aged by one. When a line exceeds both the maximum position and also
    /// the maximum age, it gets removed. Returns true if any lines were removed.
    fn truncate_buffer(&mut self) -> bool {
        let gui = &settings_client().gui;
        let timeout = gui.console_backlog_timeout.get();
        let length = usize::from(gui.console_backlog_length.get());

        let expired = self.buffer.iter_mut().enumerate().position(|(i, line)| {
            line.time = line.time.wrapping_add(1);
            line.time > timeout && i + 1 > length
        });

        // Any messages after this are older and need to be truncated
        if let Some(expired) = expired {
            self.buffer.truncate(expired);
        }
        expired.is_some()
    }
}

/// `IConsoleClearCommand`.
fn iconsole_clear_command() {
    with_console(|console| {
        console.cmdline.delete_all();
        console.tab_completion.reset();
    });
    set_window_dirty(WindowClass::WC_CONSOLE, WindowNumber::from_base(0));
}

/// `_nested_console_window_widgets`.
#[rustfmt::skip]
const NESTED_CONSOLE_WINDOW_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_C_BACKGROUND), set_resize(1, 1),
];

/// `_console_window_desc`.
pub(crate) static CONSOLE_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_CONSOLE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_CONSOLE_WINDOW_WIDGETS,
);

/// What `on_paint` and `get_caret_position` need of the command line.
struct CommandLine {
    pixels: i32,
    caretxoffs: i32,
}

/// `IConsoleWindow`.
struct IConsoleWindow {
    /// Height of one line of text in the console.
    line_height: Cell<i32>,
    line_offset: Cell<i32>,
    cursor_width: Cell<i32>,
    /// Check on a regular interval if the console buffer needs truncating.
    _truncate_interval: IntervalTimer<Self>,
}

impl IConsoleWindow {
    /// The constructor.
    fn open() {
        new_window(
            &CONSOLE_WINDOW_DESC,
            |w| Self {
                line_height: Cell::new(0),
                line_offset: Cell::new(0),
                cursor_width: Cell::new(0),
                _truncate_interval: IntervalTimer::new(w, 3000, |this: &Self, w, _| {
                    this.truncate(w);
                }),
            },
            |_, w| {
                set_iconsole_mode(IConsoleModes::ICONSOLE_OPENED);

                w.init_nested(WindowNumber::from_base(0));
                let (width, height) = screen_size();
                resize_window(w, width, height / 3, true, true);
            },
        );
    }

    /// How many lines there is room for.
    #[expect(
        clippy::cast_sign_loss,
        reason = "the original casts the int to size_t"
    )]
    fn visible_lines(&self, w: WindowRef) -> usize {
        native_assert!(w.height() >= 0 && self.line_height.get() > 0);
        (w.height() / self.line_height.get()) as usize
    }

    /// `Scroll`: scroll the content of the console. `amount` is the number of lines to scroll
    /// back.
    fn scroll(&self, w: WindowRef, amount: i32) {
        let lines = amount.unsigned_abs() as usize;
        if amount < 0 {
            with_console(|console| console.scroll = console.scroll.saturating_sub(lines));
        } else {
            let visible_lines = self.visible_lines(w);
            with_console(|console| {
                let max_scroll = console.max_scroll(visible_lines);
                console.scroll = (console.scroll + lines).min(max_scroll);
            });
        }
        w.set_dirty();
    }

    /// The callback of `truncate_interval`.
    fn truncate(&self, w: WindowRef) {
        let visible_lines = self.visible_lines(w);

        let scrolled = with_console(|console| {
            if !console.truncate_buffer() || console.scroll + visible_lines <= console.buffer.len()
            {
                return false;
            }
            console.scroll = console.scroll.min(console.max_scroll(visible_lines));
            true
        });
        if scrolled {
            w.set_dirty();
        }
    }

    /// Return or Enter: run the command line.
    fn run_command_line() {
        // We always want the ] at the left side; we always force these strings to be left
        // aligned anyway. So enforce this in all cases by adding a left-to-right marker,
        // otherwise it will be drawn at the wrong side with right-to-left texts.
        let mut line = Vec::new();
        put_utf8(&mut line, CHAR_TD_LRM);
        line.extend_from_slice(b"] ");
        with_console(|console| line.extend_from_slice(console.cmdline.text()));
        iconsole_print(CC_COMMAND, &line);
        let cmd = with_console(Console::history_add);
        iconsole_clear_command();

        if let Some(cmd) = cmd {
            iconsole_exec_typed(&cmd);
        }
    }
}

/// The style of what the console draws, which stays at the left from right to left too.
fn style(colour: TextColour, align: StringAlignment) -> TextStyle {
    TextStyle {
        colour,
        align: align.with(StringAlignment::SA_FORCE),
        ..TextStyle::DEFAULT
    }
}

impl WindowHandler for IConsoleWindow {
    fn on_init(&self, _w: WindowRef) {
        let dimensions = widget_dimensions();
        self.line_height
            .set(get_height(FontSize::FS_NORMAL).wrapping_add(dimensions.hsep_normal));
        let prompt = get_string_bounding_box(b"] ", FontSize::FS_NORMAL);
        self.line_offset
            .set(prompt.width.cast_signed() + i32::from(dimensions.frametext.left));
        self.cursor_width
            .set(get_character_width(FontSize::FS_NORMAL, b'_'.into()).into());
    }

    fn close(&self, w: WindowRef, _data: i32) {
        set_iconsole_mode(IConsoleModes::ICONSOLE_CLOSED);
        edit_box_lost_focus();
        w.base_close();
    }

    fn on_paint(&self, w: WindowRef) {
        let dimensions = widget_dimensions();
        let left = i32::from(dimensions.frametext.left);
        let right = w.width() - i32::from(dimensions.frametext.right);
        let (line_height, line_offset) = (self.line_height.get(), self.line_offset.get());

        let whole = Rect {
            left: 0,
            top: 0,
            right: w.width() - 1,
            bottom: w.height() - 1,
        };
        gfx_fill_rect(whole, Fill::Opaque(PC_BLACK));
        let mut ypos = w.height() - line_height - dimensions.hsep_normal;
        let first = with_console(|console| console.scroll);
        for line_index in first.. {
            // `GetString(STR_JUST_RAW_STRING, print.buffer)` with `print.colour`.
            let print = with_console(|console| {
                let print = console.buffer.get(line_index)?;
                let str = [StringParameterData::String(&print.buffer)];
                Some((get_string(STR_JUST_RAW_STRING, str), print.colour))
            });
            let Some((str, colour)) = print else { break };
            let r = Rect {
                left,
                top: -line_height,
                right,
                bottom: ypos,
            };
            let style = style(colour, StringAlignment::SA_BOTTOM);
            ypos = draw_string_multi_line(r, &str, style) - dimensions.hsep_normal;
            if ypos < 0 {
                break;
            }
        }

        let (line, mark, caret) = with_console(|console| {
            let cmdline = &console.cmdline;
            let mark = (i32::from(cmdline.markxoffs), i32::from(cmdline.marklength));
            (CommandLine::of(cmdline), mark, cmdline.caret)
        });
        let top = w.height() - line_height;
        let draw = |left: i32, str: &[u8], colour| {
            let style = style(colour, StringAlignment::SA_LEFT);
            draw_string(left, right, top, str, style);
        };
        // If the text is longer than the window, don't show the starting ']'
        let mut delta =
            right - self.cursor_width.get() - line_offset - line.pixels - ICON_RIGHT_BORDERWIDTH;
        if delta > 0 {
            draw(left, b"]", CC_COMMAND);
            delta = 0;
        }

        // If we have a marked area, draw a background highlight.
        let (markxoffs, marklength) = mark;
        if marklength != 0 {
            let left = line_offset + delta + markxoffs;
            let area = Rect {
                left,
                top,
                right: left + marklength,
                bottom: w.height() - 1,
            };
            gfx_fill_rect(area, Fill::Opaque(PC_DARK_RED));
        }

        with_console(|console| draw(line_offset + delta, console.cmdline.text(), CC_COMMAND));

        if focused_window() == Some(w) && caret {
            draw(
                line_offset + delta + line.caretxoffs,
                b"_",
                TextColour::TC_WHITE,
            );
        }
    }

    fn on_mouse_loop(&self, w: WindowRef) {
        if with_console(|console| console.cmdline.handle_caret()) {
            w.set_dirty();
        }
    }

    fn on_key_press(&self, w: WindowRef, key: u32, keycode: u16) -> EventState {
        const SHIFT: WindowKeyCodes = WindowKeyCodes::WKC_SHIFT;
        const SHIFT_PAGEDOWN: WindowKeyCodes = SHIFT.with(WindowKeyCodes::WKC_PAGEDOWN);
        const SHIFT_PAGEUP: WindowKeyCodes = SHIFT.with(WindowKeyCodes::WKC_PAGEUP);
        const SHIFT_DOWN: WindowKeyCodes = SHIFT.with(WindowKeyCodes::WKC_DOWN);
        const SHIFT_UP: WindowKeyCodes = SHIFT.with(WindowKeyCodes::WKC_UP);
        const CTRL_RETURN: WindowKeyCodes =
            WindowKeyCodes::WKC_CTRL.with(WindowKeyCodes::WKC_RETURN);
        const CTRL_L: WindowKeyCodes = WindowKeyCodes::WKC_CTRL.with_character(b'L');

        if focused_window() != Some(w) {
            return EventState::ES_NOT_HANDLED;
        }

        let scroll_height = (w.height() / self.line_height.get()) - 1;
        let keycode = WindowKeyCodes::from_underlying(keycode);
        match keycode {
            WindowKeyCodes::WKC_UP => {
                with_console(|console| console.history_navigate(1));
                w.set_dirty();
            }

            WindowKeyCodes::WKC_DOWN => {
                with_console(|console| console.history_navigate(-1));
                w.set_dirty();
            }

            SHIFT_PAGEDOWN => self.scroll(w, -scroll_height),

            SHIFT_PAGEUP => self.scroll(w, scroll_height),

            SHIFT_DOWN => self.scroll(w, -1),

            SHIFT_UP => self.scroll(w, 1),

            WindowKeyCodes::WKC_BACKQUOTE => iconsole_switch(),

            WindowKeyCodes::WKC_RETURN | WindowKeyCodes::WKC_NUM_ENTER => Self::run_command_line(),

            CTRL_RETURN => {
                set_iconsole_mode(if iconsole_mode() == IConsoleModes::ICONSOLE_FULL {
                    IConsoleModes::ICONSOLE_OPENED
                } else {
                    IConsoleModes::ICONSOLE_FULL
                });
                iconsole_resize(w);
                mark_whole_screen_dirty();
            }

            CTRL_L => iconsole_exec_typed(b"clear"),

            WindowKeyCodes::WKC_TAB => {
                let completed = with_console(|console| {
                    let cmdline = &mut console.cmdline;
                    let completion = &mut console.tab_completion;
                    completion.auto_complete(cmdline, &ConsoleSuggestions)
                });
                if completed {
                    w.set_dirty();
                }
            }

            _ => {
                let clipboard = clipboard_for(keycode);
                let handled = with_console(|console| {
                    let clipboard = clipboard.as_deref();
                    let handle_result = console.cmdline.handle_key_press(key, keycode, clipboard);
                    if handle_result == HandleKeyPressResult::HKPR_NOT_HANDLED {
                        return false;
                    }
                    if handle_result == HandleKeyPressResult::HKPR_EDITING {
                        console.tab_completion.reset();
                    }
                    console.end_scrolling();
                    true
                });
                if !handled {
                    return EventState::ES_NOT_HANDLED;
                }
                w.set_dirty();
            }
        }
        EventState::ES_HANDLED
    }

    fn insert_text_string(
        &self,
        w: WindowRef,
        _wid: WidgetID,
        str: &[u8],
        marked: bool,
        caret: Option<usize>,
    ) {
        let inserted = with_console(|console| {
            let inserted = console.cmdline.insert_string(str, marked, caret);
            if inserted {
                console.tab_completion.reset();
                console.end_scrolling();
            }
            inserted
        });
        if inserted {
            w.set_dirty();
        }
    }

    fn get_caret_position(&self, w: WindowRef) -> Point {
        let line = with_console(|console| CommandLine::of(&console.cmdline));
        let line_offset = self.line_offset.get();
        let delta = (w.width() - line_offset - line.pixels - ICON_RIGHT_BORDERWIDTH).min(0);

        Point {
            x: line_offset + delta + line.caretxoffs,
            y: w.height() - self.line_height.get(),
        }
    }

    fn on_mouse_wheel(&self, w: WindowRef, wheel: i32, widget: WidgetID) {
        if widget != WID_C_BACKGROUND {
            return;
        }
        self.scroll(w, -wheel);
    }

    fn on_focus(&self, _w: WindowRef) {
        edit_box_gained_focus();
    }

    fn on_focus_lost(&self, _w: WindowRef, _closing: bool) {
        edit_box_lost_focus();
    }
}

impl CommandLine {
    /// The numbers of a command line.
    fn of(cmdline: &Textbuf) -> Self {
        Self {
            pixels: cmdline.pixels.into(),
            caretxoffs: cmdline.caretxoffs.into(),
        }
    }
}

/// `IConsoleGUIInit`.
pub(crate) fn iconsole_gui_init() {
    with_console(Console::reset_history_pos);
    set_iconsole_mode(IConsoleModes::ICONSOLE_CLOSED);

    iconsole_clear_buffer();

    let title = [b"OpenTTD Game Console Revision 7 - ", openttd_revision()].concat();
    iconsole_print(TextColour::TC_LIGHT_BLUE, &title);
    iconsole_print(CC_WHITE, b"------------------------------------");
    iconsole_print(CC_WHITE, b"use \"help\" for more information.");
    iconsole_print(CC_WHITE, b"");
    iconsole_clear_command();
}

/// `IConsoleClearBuffer`.
pub(crate) fn iconsole_clear_buffer() {
    with_console(|console| console.buffer.clear());
}

/// `IConsoleGUIFree`.
pub(crate) fn iconsole_gui_free() {
    iconsole_clear_buffer();
}

/// `IConsoleResize`: change the size of the in-game console window after the screen size changed,
/// or the window state changed.
pub(crate) fn iconsole_resize(w: WindowRef) {
    let (width, height) = screen_size();
    match iconsole_mode() {
        IConsoleModes::ICONSOLE_OPENED => {
            w.set_height(height / 3);
            w.set_width(width);
        }
        IConsoleModes::ICONSOLE_FULL => {
            w.set_height(height - ICON_BOTTOM_BORDERWIDTH);
            w.set_width(width);
        }
        _ => return,
    }

    mark_whole_screen_dirty();
}

/// `IConsoleSwitch`: toggle in-game console between opened and closed.
pub(crate) fn iconsole_switch() {
    match iconsole_mode() {
        IConsoleModes::ICONSOLE_CLOSED => IConsoleWindow::open(),

        IConsoleModes::ICONSOLE_OPENED | IConsoleModes::ICONSOLE_FULL => {
            close_window_by_id(WindowClass::WC_CONSOLE, WindowNumber::from_base(0), true, 0);
        }

        _ => {}
    }

    mark_whole_screen_dirty();
}

/// `IConsoleClose`: close the in-game console.
pub(crate) fn iconsole_close() {
    if iconsole_mode() == IConsoleModes::ICONSOLE_OPENED {
        iconsole_switch();
    }
}

/// `IConsoleGUIPrint`: handle the printing of text entered into the console or redirected there by
/// any other means. Text can be redirected to other clients in a network game as well as to a
/// logfile. If the network server is a dedicated server, all activities are also logged. All lines
/// to print are added to a temporary buffer which can be used as a history to print them onscreen.
/// `colour_code` is the colour of the command, red in case of errors, etc., and `str` the message
/// entered or output on the console (notice, error, etc.).
pub(crate) fn iconsole_gui_print(colour_code: TextColour, str: &[u8]) {
    with_console(|console| {
        console.buffer.push_front(IConsoleLine {
            buffer: str.to_vec(),
            colour: colour_code,
            time: 0,
        });
    });
    set_window_dirty(WindowClass::WC_CONSOLE, WindowNumber::from_base(0));
}

/// `IConsoleSwitch`, for the toolbar and the main window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_iconsole_switch() {
    iconsole_switch();
}
