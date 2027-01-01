/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base for the GUIs that have an edit box in them (`querystring_gui.h`): what a window keeps of an
//! edit box, its drawing, and its clicks. Its keys are in `window/input.rs`, and its text is a
//! [`Textbuf`].
//!
//! Safety contract: that of `window_gui.rs`. A [`QueryStringRef`] is live as long as the window that
//! holds the [`QueryString`], or the C++ object, which outlives its child windows. The windows of
//! both languages have the same record. A borrow of its text lasts for one call of
//! [`QueryStringRef::with_text`], in which nothing enters a window.

use crate::backup_type::CurDpiBackup;
use crate::fontcache::get_height;
use crate::geometry_type::{Point, Rect, centre_bounds};
use crate::gfx_func::get_character_width;
use crate::gfx_func::screen::fill_draw_pixel_info;
use crate::gfx_func::shapes::gfx_fill_rect;
use crate::gfx_func::sprites::draw_sprite_ignore_padding;
use crate::gfx_func::text::{TextStyle, draw_string};
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::gfx_type::WindowKeyCodes;
use crate::gfx_type::{Fill, FontSize, SpriteID, StringAlignment, TextColour};
use crate::industrytype::NativeVec;
use crate::language::current_text_dir;
use crate::math::is_inside_mm;
use crate::palette::get_colour_gradient;
use crate::palette_func::{ColourShade, PC_BLACK, PC_GREY};
use crate::raw_field::record_accessors;
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::sprites::{PAL_NONE, SPR_IMG_DELETE_LEFT, SPR_IMG_DELETE_RIGHT};
use crate::stringfilter_type::StringFilter;
use crate::strings_type::StringID;
use crate::textbuf_type::Textbuf;
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::textbuf_type::{HandleKeyPressResult, clipboard_for};
use crate::widget::get_scaled_sprite_size;
use crate::widget_type::{WidgetRef, WidgetType};
use crate::window::handler::WindowHandler;
use crate::window::installed::{is_osk_opened_for, show_on_screen_keyboard};
use crate::window_gui::{FrameFlag, FrameFlags, WindowRef, draw_frame_rect, widget_dimensions};
use crate::window_type::{WidgetID, WindowClass};
use openttd_core::strings_type::TextDirection;
use std::ops::Deref;
use std::ptr::NonNull;

crate::abi::shared_records! {
    fn abi_record;
    /// `QueryString`: data stored about a string that can be modified in the GUI.
    #[derive(Debug)]
    "OpenTTDQueryString" ["querystring_gui"] => pub struct QueryStringRecord {
        /// The title of the keyboard on the screen, where the edit box has no string of its own.
        pub caption: StringID => "StringID",
        /// Widget button of parent window to simulate when pressing OK in OSK.
        pub ok_button: i32,
        /// Widget button of parent window to simulate when pressing CANCEL in OSK.
        pub cancel_button: i32,
        /// Whether there is an original text.
        pub has_orig: bool,
        /// The text and its caret.
        pub text: Textbuf => "Textbuf",
        /// The original text, if there is one, which the query window does not send.
        pub orig: NativeVec<u8> => "RustText",
    }
}

impl QueryStringRecord {
    /// `QueryString(size, chars)`.
    fn new(size: u16, chars: u16) -> Self {
        Self {
            caption: StringID::from_base(0),
            ok_button: QueryString::ACTION_NOTHING,
            cancel_button: QueryString::ACTION_DESELECT,
            has_orig: false,
            text: Textbuf::new(size, chars),
            orig: NativeVec::new(),
        }
    }
}

/// `OskActivation`: how to activate the keyboard on the screen (OSK).
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct OskActivation(u8);
impl OskActivation {
    /// The OSK shall not be activated at all.
    const OSKA_DISABLED: Self = Self(0);
    /// Double click on the edit box opens OSK.
    const OSKA_DOUBLE_CLICK: Self = Self(1);
    /// Focusing click already opens OSK.
    const OSKA_IMMEDIATELY: Self = Self(3);
}

/// `QueryString`, as the member of a window that has the edit box. Make it with the window's data
/// and hand it to [`WindowRef::set_query_string`] in the constructor. Its functions are those of
/// [`QueryStringRef`].
#[derive(Debug)]
pub struct QueryString(QueryStringRef);

impl QueryString {
    /// Special action when hitting ENTER or ESC (only keyboard, not OSK): nothing.
    pub const ACTION_NOTHING: i32 = -1;
    /// Special action when hitting ENTER or ESC (only keyboard, not OSK): leave the edit box.
    pub const ACTION_DESELECT: i32 = -2;
    /// Special action when hitting ENTER or ESC (only keyboard, not OSK): clear the edit box.
    pub const ACTION_CLEAR: i32 = -3;

    /// Initialize string. `size` is the maximum size in bytes, and `chars` that in characters, by
    /// default `u16::MAX` in the original.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's constructor takes uint16_t"
    )]
    #[must_use]
    pub fn new(size: usize, chars: usize) -> Self {
        let query = Box::new(QueryStringRecord::new(size as u16, chars as u16));
        Self(QueryStringRef(NonNull::from(Box::leak(query))))
    }
}

impl Deref for QueryString {
    type Target = QueryStringRef;
    fn deref(&self) -> &QueryStringRef {
        &self.0
    }
}

impl Drop for QueryString {
    #[expect(unsafe_code, reason = "frees the record that `new` made")]
    fn drop(&mut self) {
        // SAFETY: `new` leaked the box, and the window whose data ends here uses it no more.
        drop(unsafe { Box::from_raw(self.0.0.as_ptr()) });
    }
}

/// A live `QueryString` of a window of either language. It is a plain address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryStringRef(NonNull<QueryStringRecord>);

/// An edit box as it is drawn: its button that deletes the text, and beside it the text.
struct EditBox {
    wi: WidgetRef,
    /// The image of the button.
    sprite: SpriteID,
    /// The button.
    button: Rect,
    /// The frame of the text.
    frame: Rect,
}

impl EditBox {
    /// Whether the text goes from right to left, and the button is at the left of it.
    fn is_rtl() -> bool {
        current_text_dir() == TextDirection::TD_RTL
    }

    /// The edit box `wid` of the window `w`.
    fn new(w: WindowRef, wid: WidgetID) -> Self {
        let wi = w.widget(wid).expect("the window has the edit box");

        native_assert!(wi.r#type().masked() == WidgetType::WWT_EDITBOX);

        let rtl = Self::is_rtl();
        let sprite = if rtl {
            SPR_IMG_DELETE_RIGHT
        } else {
            SPR_IMG_DELETE_LEFT
        };
        let sprite_size = get_scaled_sprite_size(sprite);
        let imgbtn = widget_dimensions().imgbtn;
        let clearbtn_width = sprite_size.width.wrapping_add(imgbtn.horizontal());
        let clearbtn_width = clearbtn_width.cast_signed();

        let r = wi.get_current_rect();
        Self {
            wi,
            sprite,
            button: r.with_width(clearbtn_width, !rtl),
            frame: r.indent(clearbtn_width, !rtl),
        }
    }

    /// The area of the text, which the caller moves by [`scroll_edit_box_text_rect`].
    fn text_rect(&self) -> Rect {
        self.frame.shrink(widget_dimensions().framerect)
    }
}

/// `GetCaretWidth`.
fn get_caret_width() -> i32 {
    get_character_width(FontSize::FS_NORMAL, u32::from(b'_')).into()
}

/// `ScrollEditBoxTextRect`: reposition edit text box rect based on textbuf length can caret
/// position. `r` is the initial rect of edit text box, and `tb` the [`Textbuf`] being processed.
/// Returns the updated rect.
fn scroll_edit_box_text_rect(r: Rect, tb: &Textbuf) -> Rect {
    let linewidth = i32::from(tb.pixels) + get_caret_width();
    let boxwidth = r.width();
    if linewidth <= boxwidth {
        return r;
    }

    // Extend to cover whole string. This is left-aligned, adjusted by caret position.
    let r = r.with_width(linewidth, false);

    // Slide so that the caret is at the centre unless limited by bounds of the line, i.e. near
    // either end.
    let slide = (i32::from(tb.caretxoffs) - boxwidth / 2).clamp(0, linewidth - boxwidth);
    r.translate(-slide, 0)
}

impl QueryStringRef {
    record_accessors! {
        self => self.0.as_ptr();
        /// The title of the keyboard on the screen, where the edit box has no string of its own.
        @public both caption, set_caption: StringID;
        /// The button to click for Return: a widget ID or an action.
        @public both ok_button, set_ok_button: i32;
        /// The button to click for Escape: a widget ID or an action.
        @public both cancel_button, set_cancel_button: i32;
    }

    /// The query string of an entry of a window, which C++ or [`WindowRef::set_query_string`] put
    /// there.
    pub(crate) const fn from_ptr(query: *mut QueryStringRecord) -> Option<Self> {
        match NonNull::new(query) {
            Some(query) => Some(Self(query)),
            None => None,
        }
    }

    /// Use the text in place. `use_text` enters no window and reads no clipboard: either could
    /// change the same text or close its window.
    #[expect(unsafe_code, reason = "borrows the text of the live record")]
    pub fn with_text<R>(self, use_text: impl FnOnce(&mut Textbuf) -> R) -> R {
        // SAFETY: The module's contract: the record lives, and `use_text` holds the only borrow.
        use_text(unsafe { &mut (*self.0.as_ptr()).text })
    }

    /// `filter.SetFilterTerm(text.GetText())`: make the text the term of a filter.
    pub fn set_filter_term_of(self, filter: &mut StringFilter) {
        self.with_text(|text| filter.set_filter_term(text.text()));
    }

    /// `std::string{text.GetText()}`: a copy of the text, for a command.
    #[must_use]
    pub fn text(self) -> Vec<u8> {
        self.with_text(|text| text.text().to_vec())
    }

    /// `text.Assign(text)`: replace the text, as much of it as fits, and put the caret at its end.
    pub fn assign(self, text: &[u8]) {
        self.with_text(|textbuf| textbuf.assign(text));
    }

    /// `text.DeleteAll()`: delete the text.
    pub fn delete_all(self) {
        self.with_text(Textbuf::delete_all);
    }

    /// `orig = text.GetText()`: keep the text as the original one, which the query window does not
    /// send.
    #[expect(unsafe_code, reason = "changes two members of the live record")]
    pub fn keep_original(self) {
        let text = self.text();
        // SAFETY: The module's contract: the record lives, and the borrows end with their statements.
        unsafe {
            NativeVec::assign(&raw mut (*self.0.as_ptr()).orig, text.as_ptr(), text.len());
            (*self.0.as_ptr()).has_orig = true;
        }
    }

    /// `!has_orig || text.GetText() != orig`: whether there is something to send.
    #[expect(unsafe_code, reason = "reads two members of the live record")]
    #[must_use]
    pub fn is_changed(self) -> bool {
        // SAFETY: The module's contract; the borrow ends with the comparison.
        let query = unsafe { self.0.as_ref() };
        !query.has_orig || query.text.text() != &*query.orig
    }

    /// `text.GetText().empty()`.
    pub(crate) fn is_empty(self) -> bool {
        self.with_text(|text| text.text().is_empty())
    }

    /// `text.HandleKeyPress(key, keycode)`.
    #[cfg(all(
        not(openttd_dedicated),
        any(windows, feature = "sdl2", feature = "allegro")
    ))]
    pub(crate) fn handle_key_press(
        self,
        key: u32,
        keycode: WindowKeyCodes,
    ) -> HandleKeyPressResult {
        let clipboard = clipboard_for(keycode);
        self.with_text(|text| text.handle_key_press(key, keycode, clipboard.as_deref()))
    }

    /// `HandleEditBox`: blink the caret of the edit box `wid` of the window `w`.
    pub(crate) fn handle_edit_box(self, w: WindowRef, wid: WidgetID) {
        if w.is_widget_globally_focused(wid) && self.with_text(Textbuf::handle_caret) {
            w.set_widget_dirty(wid);

            // For the OSK also invalidate the parent window
            if w.window_class() == WindowClass::WC_OSK {
                w.invalidate_data(0, true);
            }
        }
    }

    /// `DrawEditBox`: draw the edit box `wid` of the window `w`.
    pub(crate) fn draw_edit_box(self, w: WindowRef, wid: WidgetID) {
        let edit_box = EditBox::new(w, wid);
        let (wi, cr, fr) = (edit_box.wi, edit_box.button, edit_box.frame);
        let colour = wi.colour();
        let bevel = widget_dimensions().bevel;

        draw_frame_rect(cr, colour, FrameFlags::lowered_if(wi.is_lowered()));
        draw_sprite_ignore_padding(edit_box.sprite, PAL_NONE, cr, StringAlignment::SA_CENTER);
        if self.is_empty() {
            let dark = get_colour_gradient(colour, ColourShade::SHADE_DARKER);
            gfx_fill_rect(cr.shrink(bevel), Fill::Checker(dark));
        }

        let sunken = FrameFlags::from_element(FrameFlag::Lowered).set(FrameFlag::Darkened);
        draw_frame_rect(fr, colour, sunken);
        gfx_fill_rect(fr.shrink(bevel), Fill::Opaque(PC_BLACK));

        let fr = edit_box.text_rect();
        // Limit the drawing of the string inside the widget boundaries
        let Some(mut dpi) = fill_draw_pixel_info(fr) else {
            return;
        };
        // Keep coordinates relative to the window.
        dpi.left = dpi.left.wrapping_add(fr.left);
        dpi.top = dpi.top.wrapping_add(fr.top);

        let _dpi_backup = CurDpiBackup::with(&raw mut dpi);

        let focussed = w.is_widget_globally_focused(wid) || is_osk_opened_for(w, wid);
        self.with_text(|tb| {
            // We will take the current widget length as maximum width, with a small
            // space reserved at the end for the caret to show
            let fr = scroll_edit_box_text_rect(fr, tb);
            let top = centre_bounds(fr.top, fr.bottom, get_height(FontSize::FS_NORMAL));
            let draw = |left, right, str: &[u8], colour| {
                let style = TextStyle {
                    colour,
                    ..TextStyle::DEFAULT
                };
                draw_string(left, right, top, str, style);
            };

            // If we have a marked area, draw a background highlight.
            if tb.marklength != 0 {
                let left = fr.left + i32::from(tb.markxoffs);
                let right = left + i32::from(tb.marklength) - 1;
                gfx_fill_rect(Rect { left, right, ..fr }, Fill::Opaque(PC_GREY));
            }

            draw(fr.left, fr.right, tb.text(), TextColour::TC_YELLOW);
            if focussed && tb.caret {
                let (pixels, caretxoffs) = (i32::from(tb.pixels), i32::from(tb.caretxoffs));
                let caret_width = get_caret_width();
                if EditBox::is_rtl() {
                    let right = fr.right - pixels + caretxoffs;
                    draw(right - caret_width, right, b"_", TextColour::TC_WHITE);
                } else {
                    let left = fr.left + caretxoffs;
                    draw(left, left + caret_width, b"_", TextColour::TC_WHITE);
                }
            }
        });
    }

    /// `GetCaretPosition`: get the current caret position. `w` is the window the edit box is in,
    /// and `wid` the widget index. Returns the top-left location of the caret, relative to the
    /// window.
    pub(crate) fn get_caret_position(self, w: WindowRef, wid: WidgetID) -> Point {
        let r = EditBox::new(w, wid).text_rect();

        self.with_text(|tb| {
            // Clamp caret position to be inside out current width.
            let r = scroll_edit_box_text_rect(r, tb);

            Point {
                x: r.left + i32::from(tb.caretxoffs),
                y: r.top,
            }
        })
    }

    /// `ClickEditBox`: a click on the edit box `wid` of the window `w`. `focus_changed` is set if
    /// that gave the edit box its focus.
    #[expect(clippy::cast_sign_loss, reason = "IsInsideMM takes the ints as size_t")]
    pub(crate) fn click_edit_box(
        self,
        w: WindowRef,
        pt: Point,
        wid: WidgetID,
        click_count: i32,
        focus_changed: bool,
    ) {
        let cr = EditBox::new(w, wid).button;

        if is_inside_mm(pt.x as usize, cr.left as usize, cr.right as usize) {
            if !self.is_empty() {
                self.delete_all();
                w.handle_button_click(wid);
                w.on_editbox_changed(wid);
            }
            return;
        }

        let osk_activation = OskActivation(settings_client().gui.osk_activation.get());
        if w.window_class() != WindowClass::WC_OSK
            && osk_activation != OskActivation::OSKA_DISABLED
            && (!focus_changed || osk_activation == OskActivation::OSKA_IMMEDIATELY)
            && (click_count == 2 || osk_activation != OskActivation::OSKA_DOUBLE_CLICK)
        {
            // Open the OSK window
            show_on_screen_keyboard(w, wid);
        }
    }
}

impl WindowRef {
    /// `querystrings[widget] = &query`: give the edit box of a widget its text, which is a member of
    /// the window's own data:
    ///
    /// ```ignore
    /// w.set_query_string(WID_TD_FILTER, |this: &Self| &this.townname_editbox);
    /// ```
    ///
    /// The core draws the edit box, gives it its keys and calls `on_editbox_changed` after a change.
    ///
    /// # Panics
    /// The window's own data is not of type `T`.
    pub fn set_query_string<T: WindowHandler>(
        self,
        widget: WidgetID,
        query: fn(&T) -> &QueryString,
    ) {
        let query = self.with_state(|this| query(this).0);
        self.put_query_string(widget, query.expect("the window's own data"));
    }

    /// `querystrings[widget] = parent->querystrings.find(button)->second`: let the edit box of a
    /// widget show and change the text of the edit box `button` of the parent window, as the
    /// keyboard on the screen does. The parent closes its children before it is freed itself, so the
    /// text outlives this window's use of it.
    ///
    /// # Panics
    /// The window has no parent, or the parent no such edit box.
    pub fn set_query_string_of_parent(self, widget: WidgetID, button: WidgetID) {
        let parent = self.parent().expect("the window has a parent");
        let query = parent.query_string(button);
        let query = query.expect("the parent has the edit box");
        self.put_query_string(widget, query);
    }

    /// `GetQueryString`: return the query string associated to an edit box.
    #[must_use]
    pub fn query_string(self, widget: WidgetID) -> Option<QueryStringRef> {
        (0..)
            .map_while(|position| self.query_string_at(position))
            .find(|entry| entry.first == widget)
            .and_then(|entry| QueryStringRef::from_ptr(entry.second))
    }

    fn put_query_string(self, widget: WidgetID, query: QueryStringRef) {
        // C++ has the same address for a `QueryString` and its record, which `CheckAbi_widget`
        // compares.
        self.set_query_string_entry(widget, query.0.as_ptr());
    }
}

/* Exports for the C++ face of querystring_gui.h. */

/// `QueryString(size, chars)`: make the record of a `QueryString` in place.
///
/// # Safety
/// `query` is writable, and holds nothing yet.
#[expect(unsafe_code, reason = "a C ABI export that fills the caller's object")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_query_string_new(
    query: *mut QueryStringRecord,
    size: u16,
    chars: u16,
) {
    // SAFETY: This function's contract.
    unsafe { query.write(QueryStringRecord::new(size, chars)) };
}

/// `~QueryString()`: free what the record owns.
///
/// # Safety
/// `query` is a record of [`openttd_rust_query_string_new`], which nothing uses afterwards.
#[expect(unsafe_code, reason = "a C ABI export that ends the caller's object")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_query_string_drop(query: *mut QueryStringRecord) {
    // SAFETY: This function's contract.
    unsafe { query.drop_in_place() };
}

#[cfg(test)]
mod tests;
