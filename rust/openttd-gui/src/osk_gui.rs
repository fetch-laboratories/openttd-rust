/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The On Screen Keyboard GUI (`osk_gui.cpp`): the keyboard that edits the text of an edit box of its
//! parent window.

use openttd_core::bitmath_func::{has_bit, toggle_bit8};
use openttd_core::string_consumer::StringConsumer;
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour, WindowKeyCodes};
use openttd_kernels::gui_api::{
    GameState, NWidgetPart, OSK_KEYBOARD_ENTRIES, Point, QueryStringRef, Rect, RustWindowDesc,
    SPR_OSK_BACKSPACE, SPR_OSK_CAPS, SPR_OSK_LEFT, SPR_OSK_RIGHT, SPR_OSK_SHIFT, SPR_OSK_SPECIAL,
    Textbuf, WidgetID, WidgetRef, WidgetType, WindowCell, WindowClass, WindowDefaultFlags,
    WindowHandler, WindowNumber, WindowPosition, WindowRecord, WindowRef, close_window_by_id,
    debug, draw_char_centered, edit_box_lost_focus, find_window_by_id, get_string, is_printable,
    is_valid_char, keyboard_opt, make_nwidget_tree, new_window, show_info,
};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::table::strings::{
    STR_BUTTON_CANCEL, STR_BUTTON_OK, STR_EMPTY, STR_NULL, STR_OSK_KEYBOARD_LAYOUT,
    STR_OSK_KEYBOARD_LAYOUT_CAPS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_function, nwidget_id, set_minimal_size,
    set_minimal_text_lines, set_padding, set_padding_all, set_pip, set_sprite_tip, set_string_tip,
    set_text_style,
};
use openttd_kernels::widgets::{
    WID_OSK_ASDFG_FIRST, WID_OSK_ASDFG_LAST, WID_OSK_BACKSPACE, WID_OSK_CANCEL, WID_OSK_CAPS,
    WID_OSK_CAPTION, WID_OSK_LEFT, WID_OSK_LETTERS, WID_OSK_NUMBERS_FIRST, WID_OSK_NUMBERS_LAST,
    WID_OSK_OK, WID_OSK_QWERTY_FIRST, WID_OSK_QWERTY_LAST, WID_OSK_RIGHT, WID_OSK_SHIFT,
    WID_OSK_SPACE, WID_OSK_SPECIAL, WID_OSK_TEXT, WID_OSK_ZXCVB_FIRST, WID_OSK_ZXCVB_LAST,
};
use std::cell::Cell;

/// The characters of the keys, without and with shift.
type Keyboard = [[u32; OSK_KEYBOARD_ENTRIES]; 2];

/// `_keyboard`.
static KEYBOARD: GameState<Keyboard> = GameState::new([[0; OSK_KEYBOARD_ENTRIES]; 2]);

/// `KeyStateBits`: a bit of `_keystate`.
#[repr(transparent)]
#[derive(Clone, Copy)]
struct KeyStateBits(u8);

impl KeyStateBits {
    const KEYS_NONE: Self = Self(0);
    const KEYS_SHIFT: Self = Self(1);
    const KEYS_CAPS: Self = Self(2);
}

/// `_keystate`. Caps lock outlives the window.
static KEYSTATE: GameState<u8> = GameState::new(KeyStateBits::KEYS_NONE.0);

/// `_keyboard[shift][key]`.
#[expect(unsafe_code, reason = "loads an element of the module's static")]
fn keyboard(shift: bool, key: usize) -> u32 {
    // SAFETY: The contract of `GameState`; the borrow ends with the statement.
    unsafe { (&*KEYBOARD.get())[usize::from(shift)][key] }
}

/// `HasBit(_keystate, bit)`.
#[expect(unsafe_code, reason = "loads the module's static")]
fn has_keystate(bit: KeyStateBits) -> bool {
    // SAFETY: The contract of `GameState`; the load takes no reference.
    let keystate = unsafe { KEYSTATE.get().read() };
    has_bit(keystate, bit.0)
}

/// `ToggleBit(_keystate, bit)`.
#[expect(unsafe_code, reason = "changes the module's static")]
fn toggle_keystate(bit: KeyStateBits) {
    // SAFETY: The contract of `GameState`; the borrow ends with the statement.
    toggle_bit8(unsafe { &mut *KEYSTATE.get() }, bit.0);
}

/// The place of a key in a row of [`Keyboard`].
fn letter(widget: WidgetID) -> usize {
    let key = widget - WID_OSK_LETTERS;
    key.unsigned_abs() as usize
}

/// `OskWindow`.
struct OskWindow {
    /// The caption for this window.
    caption: StringID,
    /// Widget number of parent's text field.
    text_btn: WidgetID,
    /// Original string.
    orig_str: WindowCell<Vec<u8>>,
    /// Is the shift effectively pressed?
    shift: Cell<bool>,
}

/// The parent of the keyboard, whose text it edits. The parent closes the keyboard with itself.
fn parent_of(w: WindowRef) -> WindowRef {
    w.parent().expect("the keyboard has a parent")
}

/// `qs`: the text-input.
fn query_string_of(w: WindowRef) -> QueryStringRef {
    let qs = w.query_string(WID_OSK_TEXT);
    qs.expect("the keyboard has the edit box of its parent")
}

/// Change the text, which enters no window.
fn edit_text(w: WindowRef, edit: impl FnOnce(&mut Textbuf) -> bool) -> bool {
    query_string_of(w).with_text(edit)
}

impl OskWindow {
    /// The constructor.
    fn open(parent: WindowRef, button: WidgetID) {
        let par_wid = parent.core_widget(button);
        let qs = parent.query_string(button);
        let qs = qs.expect("the parent has the edit box");
        let string = par_wid.widget_data().string;
        let caption = if string == STR_NULL {
            qs.caption()
        } else {
            string
        };

        new_window(
            &OSK_DESC,
            |_| Self {
                caption,
                text_btn: button,
                // make a copy in case we need to reset later
                orig_str: WindowCell::new(qs.text()),
                shift: Cell::new(false),
            },
            |this, w| {
                w.set_parent(Some(parent));
                w.set_query_string_of_parent(WID_OSK_TEXT, button);

                w.init_nested(WindowNumber::from_base(0));
                w.set_focused_widget(WID_OSK_TEXT);

                // Not needed by default.
                w.disable_widget(WID_OSK_SPECIAL);

                this.update_osk_state(w);
            },
        );
    }

    /// `UpdateOskState`: only show valid characters; do not show characters that would
    /// only insert a space when we have a spacebar to do that or
    /// characters that are not allowed to be entered.
    fn update_osk_state(&self, w: WindowRef) {
        self.shift
            .set(has_keystate(KeyStateBits::KEYS_CAPS) ^ has_keystate(KeyStateBits::KEYS_SHIFT));
        let afilter = query_string_of(w).with_text(|text| text.afilter);

        for widget in WID_OSK_LETTERS..=WID_OSK_ZXCVB_LAST {
            let c = keyboard(self.shift.get(), letter(widget));
            w.set_widget_disabled_state(widget, !is_valid_char(c, afilter) || c == u32::from(b' '));
        }
        w.set_widget_disabled_state(WID_OSK_SPACE, !is_valid_char(b' '.into(), afilter));

        w.set_widget_lowered_state(WID_OSK_SHIFT, has_keystate(KeyStateBits::KEYS_SHIFT));
        w.set_widget_lowered_state(WID_OSK_CAPS, has_keystate(KeyStateBits::KEYS_CAPS));
    }

    /// Press or release shift or caps lock.
    fn toggle_key(&self, w: WindowRef, bit: KeyStateBits) {
        toggle_keystate(bit);
        self.update_osk_state(w);
        w.set_dirty();
    }
}

// One character for each key.
const _: [(); OSK_KEYBOARD_ENTRIES] = [(); (WID_OSK_ZXCVB_LAST - WID_OSK_LETTERS + 1) as usize];

impl WindowHandler for OskWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_OSK_CAPTION {
            return get_string(self.caption, []);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget < WID_OSK_LETTERS {
            return;
        }

        let c = keyboard(self.shift.get(), letter(widget));
        draw_char_centered(c, r, TextColour::TC_BLACK);
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        // clicked a letter
        if widget >= WID_OSK_LETTERS {
            let c = keyboard(self.shift.get(), letter(widget));

            let qs = query_string_of(w);
            if !is_valid_char(c, qs.with_text(|text| text.afilter)) {
                return;
            }

            if qs.with_text(|text| text.insert_char(c)) {
                self.on_editbox_changed(w, WID_OSK_TEXT);
            }

            if has_keystate(KeyStateBits::KEYS_SHIFT) {
                self.toggle_key(w, KeyStateBits::KEYS_SHIFT);
            }
            return;
        }

        match widget {
            WID_OSK_BACKSPACE => {
                if edit_text(w, |text| text.delete_char(WindowKeyCodes::WKC_BACKSPACE)) {
                    self.on_editbox_changed(w, WID_OSK_TEXT);
                }
            }

            WID_OSK_CAPS => self.toggle_key(w, KeyStateBits::KEYS_CAPS),

            WID_OSK_SHIFT => self.toggle_key(w, KeyStateBits::KEYS_SHIFT),

            WID_OSK_SPACE => {
                if edit_text(w, |text| text.insert_char(b' '.into())) {
                    self.on_editbox_changed(w, WID_OSK_TEXT);
                }
            }

            WID_OSK_LEFT => {
                if edit_text(w, |text| text.move_pos(WindowKeyCodes::WKC_LEFT)) {
                    w.invalidate_data(0, true);
                }
            }

            WID_OSK_RIGHT => {
                if edit_text(w, |text| text.move_pos(WindowKeyCodes::WKC_RIGHT)) {
                    w.invalidate_data(0, true);
                }
            }

            WID_OSK_OK => {
                let qs = query_string_of(w);
                if qs.is_changed() {
                    // pass information by simulating a button press on parent window
                    let ok_button = qs.ok_button();
                    if ok_button >= 0 {
                        parent_of(w).on_click(pt, ok_button, 1);
                        // Window gets deleted when the parent window removes itself.
                        return;
                    }
                }
                w.close(0);
            }

            WID_OSK_CANCEL => {
                let qs = query_string_of(w);
                let cancel_button = qs.cancel_button();
                if cancel_button >= 0 {
                    // pass a cancel event to the parent window
                    parent_of(w).on_click(pt, cancel_button, 1);
                    // Window gets deleted when the parent window removes itself.
                } else {
                    // or reset to original string
                    self.orig_str.with(|orig_str| qs.assign(orig_str));
                    edit_text(w, |text| text.move_pos(WindowKeyCodes::WKC_END));
                    self.on_editbox_changed(w, WID_OSK_TEXT);
                    w.close(0);
                }
            }

            // `WID_OSK_SPECIAL` has no arm of its own.
            _ => {
                // Anything device specific can go here.
                // The button itself is hidden by default, and when you need it you
                // can not hide it in the create event.
            }
        }
    }

    fn on_editbox_changed(&self, w: WindowRef, widget: WidgetID) {
        if widget == WID_OSK_TEXT {
            w.set_widget_dirty(WID_OSK_TEXT);
            let parent = parent_of(w);
            parent.on_editbox_changed(self.text_btn);
            parent.set_widget_dirty(self.text_btn);
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        w.set_widget_dirty(WID_OSK_TEXT);
        parent_of(w).set_widget_dirty(self.text_btn);
    }

    fn on_focus_lost(&self, w: WindowRef, closing: bool) {
        edit_box_lost_focus();
        if !closing {
            w.close(0);
        }
    }
}

/// Width of 1/2 key in pixels.
const HALF_KEY_WIDTH: i16 = 7;
/// Number of pixels between two keys.
const INTER_KEY_SPACE: u8 = 2;

/// Vertical padding for the top row of keys.
const TOP_KEY_PADDING: u8 = 2;
/// Vertical padding for remaining key rows.
const KEY_PADDING: u8 = 6;

/// A row of the keyboard, as the parts that make it.
struct Row {
    parts: Vec<NWidgetPart>,
    /// Vertical padding of the keys (all keys in a row should have equal padding).
    pad_y: u8,
}

impl Row {
    /// A row in a container of the type `tp`.
    fn new(tp: WidgetType, pad_y: u8) -> Self {
        let parts = vec![ncontainer(tp), set_pip(0, INTER_KEY_SPACE, 0)];
        Self { parts, pad_y }
    }

    /// `AddKey`: add a key widget to a row of the keyboard: `widget`, with the part `data` for its
    /// text or image if it has one. `num_half` is the number of 1/2 key widths that this key has.
    ///
    /// Note: Key width is measured in 1/2 keys to allow for 1/2 key shifting between rows.
    fn add_key(
        mut self,
        num_half: i16,
        widget: NWidgetPart,
        data: impl IntoIterator<Item = NWidgetPart>,
    ) -> Self {
        let key_width =
            HALF_KEY_WIDTH + (i16::from(INTER_KEY_SPACE) + HALF_KEY_WIDTH) * (num_half - 1);

        self.parts.push(widget);
        self.parts.extend(data);
        self.parts.push(set_minimal_size(key_width, 0));
        self.parts
            .push(set_minimal_text_lines(1, self.pad_y, FontSize::FS_NORMAL));
        self
    }

    /// An invisible key.
    fn add_spacer(self, num_half: i16) -> Self {
        let spacer = nwidget(WidgetType::NWID_SPACER, Colours::INVALID_COLOUR);
        self.add_key(num_half, spacer, [])
    }

    /// The keys of the characters `first` to `last`.
    fn add_letters(self, first: WidgetID, last: WidgetID) -> Self {
        (first..=last).fold(self, |row, widnum| {
            row.add_key(2, key(WidgetType::WWT_PUSHBTN, widnum), [])
        })
    }

    /// The widgets of the row.
    fn make(mut self) -> Option<WidgetRef> {
        self.parts.push(end_container());
        make_nwidget_tree(&self.parts)
    }
}

/// A key, whose widget type is `widtype` and number `widnum`.
const fn key(widtype: WidgetType, widnum: WidgetID) -> NWidgetPart {
    nwidget_id(widtype, Colours::COLOUR_GREY, widnum)
}

/// `MakeTopKeys`: construct the top row keys (cancel, ok, backspace).
fn make_top_keys() -> Option<WidgetRef> {
    use WidgetType as T;
    Row::new(T::NWID_HORIZONTAL, TOP_KEY_PADDING)
        .add_key(
            6 * 2,
            key(T::WWT_TEXTBTN, WID_OSK_CANCEL),
            [set_string_tip(STR_BUTTON_CANCEL, STR_NULL)],
        )
        .add_key(
            6 * 2,
            key(T::WWT_TEXTBTN, WID_OSK_OK),
            [set_string_tip(STR_BUTTON_OK, STR_NULL)],
        )
        .add_key(
            2 * 2,
            key(T::WWT_PUSHIMGBTN, WID_OSK_BACKSPACE),
            [set_sprite_tip(SPR_OSK_BACKSPACE, STR_NULL)],
        )
        .make()
}

/// `MakeNumberKeys`: construct the row containing the digit keys.
fn make_number_keys() -> Option<WidgetRef> {
    Row::new(WidgetType::NWID_HORIZONTAL_LTR, KEY_PADDING)
        .add_letters(WID_OSK_NUMBERS_FIRST, WID_OSK_NUMBERS_LAST)
        .make()
}

/// `MakeQwertyKeys`: construct the qwerty row keys.
fn make_qwerty_keys() -> Option<WidgetRef> {
    let special = key(WidgetType::WWT_PUSHIMGBTN, WID_OSK_SPECIAL);
    Row::new(WidgetType::NWID_HORIZONTAL_LTR, KEY_PADDING)
        .add_key(3, special, [set_sprite_tip(SPR_OSK_SPECIAL, STR_NULL)])
        .add_letters(WID_OSK_QWERTY_FIRST, WID_OSK_QWERTY_LAST)
        .add_spacer(1)
        .make()
}

/// `MakeAsdfgKeys`: construct the asdfg row keys.
fn make_asdfg_keys() -> Option<WidgetRef> {
    let caps = key(WidgetType::WWT_IMGBTN, WID_OSK_CAPS);
    Row::new(WidgetType::NWID_HORIZONTAL_LTR, KEY_PADDING)
        .add_key(4, caps, [set_sprite_tip(SPR_OSK_CAPS, STR_NULL)])
        .add_letters(WID_OSK_ASDFG_FIRST, WID_OSK_ASDFG_LAST)
        .make()
}

/// `MakeZxcvbKeys`: construct the zxcvb row keys.
fn make_zxcvb_keys() -> Option<WidgetRef> {
    let shift = key(WidgetType::WWT_IMGBTN, WID_OSK_SHIFT);
    Row::new(WidgetType::NWID_HORIZONTAL_LTR, KEY_PADDING)
        .add_key(3, shift, [set_sprite_tip(SPR_OSK_SHIFT, STR_NULL)])
        .add_letters(WID_OSK_ZXCVB_FIRST, WID_OSK_ZXCVB_LAST)
        .add_spacer(1)
        .make()
}

/// `MakeSpacebarKeys`: construct the spacebar row keys.
fn make_spacebar_keys() -> Option<WidgetRef> {
    use WidgetType as T;
    Row::new(T::NWID_HORIZONTAL, KEY_PADDING)
        .add_spacer(8)
        .add_key(
            13,
            key(T::WWT_PUSHTXTBTN, WID_OSK_SPACE),
            [set_string_tip(STR_EMPTY, STR_NULL)],
        )
        .add_spacer(3)
        .add_key(
            2,
            key(T::WWT_PUSHIMGBTN, WID_OSK_LEFT),
            [set_sprite_tip(SPR_OSK_LEFT, STR_NULL)],
        )
        .add_key(
            2,
            key(T::WWT_PUSHIMGBTN, WID_OSK_RIGHT),
            [set_sprite_tip(SPR_OSK_RIGHT, STR_NULL)],
        )
        .make()
}

/// `_nested_osk_widgets`.
#[rustfmt::skip]
const NESTED_OSK_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_OSK_CAPTION), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_OSK_TEXT), set_minimal_size(252, 0), set_padding(2, 2, 2, 2),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_padding_all(3), set_pip(0, INTER_KEY_SPACE, 0),
            nwidget_function(make_top_keys),
            nwidget_function(make_number_keys),
            nwidget_function(make_qwerty_keys),
            nwidget_function(make_asdfg_keys),
            nwidget_function(make_zxcvb_keys),
            nwidget_function(make_spacebar_keys),
        end_container(),
    end_container(),
];

/// `_osk_desc`.
pub(crate) static OSK_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_OSK,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_OSK_WIDGETS,
);

/// The keys of two layouts, and what to print about them if one has invalid characters.
fn read_keyboard_layout(layouts: &[Vec<u8>; 2]) -> (Keyboard, Option<[Vec<u8>; 5]>) {
    let mut keys: Keyboard = [[0; OSK_KEYBOARD_ENTRIES]; 2];
    // used for marking invalid chars
    let mut errormark = [Vec::new(), Vec::new()];
    // true when an invalid char is detected
    let mut has_error = false;

    for ((layout, keys), errormark) in layouts.iter().zip(&mut keys).zip(&mut errormark) {
        let mut consumer = StringConsumer::new(layout);
        for key in keys {
            // Be lenient when the last characters are missing (is quite normal)
            *key = if consumer.any_bytes_left() {
                consumer.read_utf8(|error| debug!(misc, 0, "{}", error))
            } else {
                b' '.into()
            };

            if is_printable(*key) {
                errormark.push(b' ');
            } else {
                has_error = true;
                errormark.push(b'^');
                *key = b' '.into();
            }
        }
    }

    let lines = has_error.then(|| {
        let line = |name: &str, text: &[u8]| [name.as_bytes(), text].concat();
        [
            line("The keyboard layout you selected contains invalid chars. Please check those chars marked with ^.", b""),
            line("Normal keyboard:  ", &layouts[0]),
            line("                  ", &errormark[0]),
            line("Caps Lock:        ", &layouts[1]),
            line("                  ", &errormark[1]),
        ]
    });
    (keys, lines)
}

/// `GetKeyboardLayout`: retrieve keyboard layout from language string or (if set) config file.
/// Also check for invalid characters.
#[expect(unsafe_code, reason = "stores to the module's static")]
fn get_keyboard_layout() {
    let [mut normal, mut caps] = keyboard_opt();
    if normal.is_empty() {
        normal = get_string(STR_OSK_KEYBOARD_LAYOUT, []);
    }
    if caps.is_empty() {
        caps = get_string(STR_OSK_KEYBOARD_LAYOUT_CAPS, []);
    }

    let (keys, lines) = read_keyboard_layout(&[normal, caps]);
    // SAFETY: The contract of `GameState`; the store takes no reference.
    unsafe { KEYBOARD.get().write(keys) };
    for line in lines.iter().flatten() {
        show_info(line);
    }
}

/// `ShowOnScreenKeyboard`: show the on-screen keyboard (osk) associated with a given textbox.
/// `parent` is the window where this keyboard originated from, and `button` the widget number of
/// parent's textbox.
pub(crate) fn show_on_screen_keyboard(parent: WindowRef, button: WidgetID) {
    close_window_by_id(WindowClass::WC_OSK, WindowNumber::from_base(0), false, 0);

    get_keyboard_layout();
    OskWindow::open(parent, button);
}

/// The keyboard, if it is open for the textbox `button` of `parent`.
fn osk_of(parent: WindowRef, button: WidgetID) -> Option<WindowRef> {
    let osk = find_window_by_id(WindowClass::WC_OSK, WindowNumber::from_base(0))?;
    let text_btn = osk.with_state(|this: &OskWindow| this.text_btn);
    (osk.parent() == Some(parent) && text_btn == Some(button)).then_some(osk)
}

/// `UpdateOSKOriginalText`: updates the original text of the OSK so when the 'parent' changes the
/// original and you press on cancel you won't get the 'old' original text
/// but the updated one.
///
/// `parent` is the window that just updated its original text, and `button` the widget number of
/// parent's textbox to update.
fn update_osk_original_text(parent: WindowRef, button: WidgetID) {
    let Some(osk) = osk_of(parent, button) else {
        return;
    };

    let text = query_string_of(osk).text();
    osk.with_state(|this: &OskWindow| this.orig_str.with_mut(|orig_str| *orig_str = text));

    osk.set_dirty();
}

/// `IsOSKOpenedFor`: check whether the OSK is opened for a specific editbox: the editbox `button` of
/// the window `w`.
pub(crate) fn is_osk_opened_for(w: WindowRef, button: WidgetID) -> bool {
    osk_of(w, button).is_some()
}

/// `UpdateOSKOriginalText`, for the window to found a town.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_update_osk_original_text(
    parent: *const WindowRecord,
    button: WidgetID,
) {
    update_osk_original_text(WindowRef::new(parent.cast_mut()), button);
}

#[cfg(test)]
mod tests;
