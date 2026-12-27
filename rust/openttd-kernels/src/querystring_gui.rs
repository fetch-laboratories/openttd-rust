/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base for the GUIs that have an edit box in them (`querystring_gui.h`).
//!
//! The text and its keys are C++ until #1508, in `misc_gui.cpp` and `textbuf.cpp`. A
//! [`QueryString`] of Rust owns the C++ object; its plain members are the record, which both
//! languages use in place. No function here enters a window.
//!
//! Safety contract: that of `window_gui.rs`. A [`QueryStringRef`] is live as long as the window that
//! holds the [`QueryString`], which outlives its child windows.

use crate::raw_field::record_accessors;
use crate::services::ByteSpan;
use crate::stringfilter_type::StringFilter;
use crate::strings_type::StringID;
use crate::window::handler::WindowHandler;
use crate::window_gui::{WindowRef, services};
use crate::window_type::WidgetID;
use std::ops::Deref;
use std::ptr::NonNull;

crate::abi::shared_records! {
    fn abi_record;
    /// The plain members of a `QueryString`: data stored about a string that can be modified in
    /// the GUI.
    #[derive(Debug)]
    "OpenTTDQueryString" ["querystring_gui"] => pub struct QueryStringRecord {
        /// The title of the keyboard on the screen, where the edit box has no string of its own.
        pub caption: StringID => "StringID",
        /// Widget button of parent window to simulate when pressing OK in OSK.
        pub ok_button: i32,
        /// Widget button of parent window to simulate when pressing CANCEL in OSK.
        pub cancel_button: i32,
    }
}

/// `QueryString`, as the member of a window that has the edit box. Make it with the window's data
/// and hand it to [`WindowRef::set_query_string`] in the constructor. Its functions are those of
/// [`QueryStringRef`].
#[derive(Debug)]
pub struct QueryString(QueryStringRef);

impl QueryString {
    /// Special action when hitting ENTER or ESC (only keyboard, not OSK): clear the edit box.
    pub const ACTION_CLEAR: i32 = -3;

    /// Initialize string. `size` is the maximum size in bytes, and `chars` that in characters, by
    /// default `u16::MAX` in the original.
    ///
    /// # Panics
    /// Never: C++ makes the object.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's constructor takes uint16_t"
    )]
    #[must_use]
    pub fn new(size: usize, chars: usize) -> Self {
        let query = NonNull::new((services().new_query_string)(size as u16, chars as u16));
        Self(QueryStringRef(query.expect("C++ makes a QueryString")))
    }
}

impl Deref for QueryString {
    type Target = QueryStringRef;
    fn deref(&self) -> &QueryStringRef {
        &self.0
    }
}

impl Drop for QueryString {
    fn drop(&mut self) {
        (services().delete_query_string)(self.0.0.as_ptr());
    }
}

/// A live `QueryString` of a window of either language. It is a plain address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryStringRef(NonNull<QueryStringRecord>);

impl QueryStringRef {
    record_accessors! {
        self => self.0.as_ptr();
        /// The title of the keyboard on the screen, where the edit box has no string of its own.
        @public both caption, set_caption: StringID;
        /// The button to click for Return: a widget ID or an action.
        @public set ok_button, set_ok_button: i32;
        /// The button to click for Escape: a widget ID or an action.
        @public set cancel_button, set_cancel_button: i32;
    }

    /// `text.GetText()`: a view of the text, which the next key, [`Self::assign`] and
    /// [`Self::delete_all`] end. So it stays in the two functions below.
    fn view(self) -> ByteSpan {
        let mut text = ByteSpan::EMPTY;
        (services().query_string_text)(self.0.as_ptr(), &raw mut text);
        text
    }

    /// `filter.SetFilterTerm(text.GetText())`: make the text the term of a filter.
    #[expect(unsafe_code, reason = "borrows the text of the C++ object")]
    pub fn set_filter_term_of(self, filter: &mut StringFilter) {
        // SAFETY: The module's contract: the object lives, and the filter only reads the text.
        filter.set_filter_term(unsafe { self.view().bytes() });
    }

    /// `std::string{text.GetText()}`: a copy of the text, for a command.
    #[expect(unsafe_code, reason = "copies the text of the C++ object")]
    pub fn text(self) -> Vec<u8> {
        // SAFETY: The module's contract: the object lives, and the borrow ends with the copy.
        unsafe { self.view().bytes() }.to_vec()
    }

    /// `text.Assign(text)`: replace the text, as much of it as fits, and put the caret at its end.
    pub fn assign(self, text: &[u8]) {
        (services().query_string_assign)(self.0.as_ptr(), ByteSpan::of(text));
    }

    /// `text.DeleteAll()`: delete the text.
    pub fn delete_all(self) {
        (services().query_string_delete_all)(self.0.as_ptr());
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
    /// text outlives this window's use of it. Returns the text.
    #[expect(dead_code, reason = "#1508: the keyboard on the screen (osk_gui.cpp)")]
    pub(crate) fn set_query_string_of_parent(
        self,
        widget: WidgetID,
        button: WidgetID,
    ) -> QueryStringRef {
        let parent = self.parent().expect("the window has a parent");
        let query = parent.query_string(button);
        let query = query.expect("the parent has the edit box");
        self.put_query_string(widget, query);
        query
    }

    /// `GetQueryString`: return the query string associated to an edit box.
    fn query_string(self, widget: WidgetID) -> Option<QueryStringRef> {
        (0..)
            .map_while(|position| self.query_string_at(position))
            .find(|entry| entry.first == widget)
            .and_then(|entry| NonNull::new(entry.second.cast()))
            .map(QueryStringRef)
    }

    fn put_query_string(self, widget: WidgetID, query: QueryStringRef) {
        // C++ has the same address for a `QueryString` and its record, which `CheckAbi_widget`
        // compares.
        self.set_query_string_entry(widget, query.0.as_ptr().cast());
    }
}
