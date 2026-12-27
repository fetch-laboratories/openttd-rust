/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types related to the drop down widget (`dropdown_type.h`): the item, the list and the options of
//! a menu. `dropdown_common_type.rs` has the components that items are made of, and
//! `openttd-gui/src/dropdown.rs` the window that shows a list.
//!
//! # Items of C++
//!
//! A window that is still C++ builds its list from items of C++, some of a class of its own. They
//! are handed over with the list ([`DropDownList::from_native`]), and [`NativeItem`] calls their
//! virtual methods through one table. The table, the hand-over and `NativeItem` go with the last
//! list that is built in C++.
//!
//! Contract: an address of a C++ item is that of a live `DropDownListItem`, which nothing changes
//! after the hand-over. Rust owns it from there, and frees it once.

use crate::game_state::ServiceSlot;
use crate::geometry_type::{Dimension, Point, Rect};
use crate::gfx_func::shapes::gfx_fill_rect;
use crate::gfx_type::{Colours, Fill, TextColour};
use crate::palette::get_colour_gradient;
use crate::palette_func::ColourShade;
use crate::strings_type::StringID;
use crate::window_gui::widget_dimensions;
use crate::window_type::WidgetID;
use std::ptr::NonNull;

crate::abi::shared_records! {
    fn abi_record;
    /// `DropDownListItem`: the members of the base class of every item. As a component it is the
    /// innermost one, an item without anything on it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "OpenTTDDropDownListItem" ["dropdown"] => pub struct DropDownListItemRecord {
        /// Result value to return to window on selection.
        pub result: i32,
        /// Masked and unselectable item.
        pub masked: bool,
        /// Shaded item, affects text colour.
        pub shaded: bool,
    }

    /// The items of a list that C++ hands over.
    #[derive(Debug)]
    "OpenTTDDropDownItems" ["dropdown"] => pub struct NativeItems {
        /// The items, each of which Rust owns from the call on.
        pub items: *const *mut DropDownListItemRecord => "OpenTTDDropDownListItem *const *",
        /// Their number.
        pub count: usize => "std::size_t",
    }

    /// The arguments of `ShowDropDownMenu` but for its window.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDDropDownMenu" ["dropdown"] => pub struct NativeMenu {
        /// Menu list.
        pub strings: *const StringID => "const StringID *",
        /// The number of its strings.
        pub count: usize => "std::size_t",
        /// Index of initial selected item.
        pub selected: i32,
        /// Button widget number of the parent window that wants the dropdown menu.
        pub button: WidgetID,
        /// Bitmask for disabled items.
        pub disabled_mask: u32,
        /// Bitmask for hidden items.
        pub hidden_mask: u32,
        /// Minimum width of the dropdown menu.
        pub width: u32,
    }
}

impl NativeMenu {
    /// The strings of the menu.
    ///
    /// # Safety
    /// They live for the borrow.
    #[expect(unsafe_code, reason = "borrows the strings of the caller")]
    #[must_use]
    pub unsafe fn strings(&self) -> &[StringID] {
        // SAFETY: This function's contract.
        unsafe { crate::services::ffi_slice(self.strings, self.count) }
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The virtual methods of the C++ class `DropDownListItem`.
    "OpenTTDDropDownItemServices" ["dropdown_item"] => pub struct Services {
        /// `delete item`.
        pub delete_item: extern "C" fn(*mut DropDownListItemRecord),
        /// `item->Draw(full, r, sel, click_result, bg_colour)`.
        pub draw: extern "C" fn(*const DropDownListItemRecord, *const Rect, *const Rect, bool, i32, Colours),
        /// `item->Height()`.
        pub height: extern "C" fn(*const DropDownListItemRecord) -> u32,
        /// `item->OnClick(r, pt)`.
        pub on_click: extern "C" fn(*const DropDownListItemRecord, *const Rect, Point) -> i32,
        /// `item->Selectable()`.
        pub selectable: extern "C" fn(*const DropDownListItemRecord) -> u8,
        /// `item->Width()`.
        pub width: extern "C" fn(*const DropDownListItemRecord) -> u32,
    }
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
fn services() -> &'static Services {
    // SAFETY: C++ binds its table before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// Bind the native table.
///
/// # Safety
/// `services` lives for the process.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_drop_down_item_bind(services: *const Services) {
    SERVICES.exchange(services);
}

/// `DropDownListItem`: base list item class from which others are derived.
///
/// The original derives a class for each kind of item, or puts one together from templates that
/// derive from their argument. Here a component holds its base, and calls it where the original
/// names `TBase::`.
pub trait DropDownListItem {
    /// The members of the original's base class.
    fn record(&self) -> &DropDownListItemRecord;

    /// `Selectable`: whether the item can be chosen, if it is not masked.
    fn selectable(&self) -> bool;

    /// `Height`: the height of the item in pixels.
    fn height(&self) -> u32;

    /// `Width`: the width of the item in pixels.
    fn width(&self) -> u32;

    /// `OnClick`: the click result of a click at `pt` on the item, which occupies `r`; negative if
    /// the click is on the item as a whole.
    fn on_click(&self, r: Rect, pt: Point) -> i32;

    /// `Draw`: draw the item. `full` is its whole row and `r` the part for its content.
    fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours);

    /// `GetColour`: the colour of the item's text.
    fn get_colour(&self, sel: bool) -> TextColour {
        if self.record().shaded {
            let colour = if sel {
                TextColour::TC_SILVER
            } else {
                TextColour::TC_GREY
            };
            return colour.with_flag(TextColour::TC_NO_SHADE);
        }
        if sel {
            TextColour::TC_WHITE
        } else {
            TextColour::TC_BLACK
        }
    }
}

impl DropDownListItemRecord {
    /// An item that gives `result`. `masked` makes it unselectable, and `shaded` changes the colour
    /// of its text; both are off by default in the original.
    #[must_use]
    pub const fn new(result: i32, masked: bool, shaded: bool) -> Self {
        Self {
            result,
            masked,
            shaded,
        }
    }
}

impl DropDownListItem for DropDownListItemRecord {
    fn record(&self) -> &DropDownListItemRecord {
        self
    }

    fn selectable(&self) -> bool {
        true
    }

    fn height(&self) -> u32 {
        0
    }

    fn width(&self) -> u32 {
        0
    }

    fn on_click(&self, _r: Rect, _pt: Point) -> i32 {
        -1
    }

    fn draw(&self, full: Rect, _r: Rect, _sel: bool, _click_result: i32, bg_colour: Colours) {
        if self.masked {
            let light = get_colour_gradient(bg_colour, ColourShade::SHADE_LIGHT);
            gfx_fill_rect(full, Fill::Checker(light));
        }
    }
}

/// An item of C++, which this owns.
#[derive(Debug)]
struct NativeItem(NonNull<DropDownListItemRecord>);

impl DropDownListItem for NativeItem {
    #[expect(unsafe_code, reason = "borrows the members of an item that this owns")]
    fn record(&self) -> &DropDownListItemRecord {
        // SAFETY: The module's contract.
        unsafe { self.0.as_ref() }
    }

    fn selectable(&self) -> bool {
        (services().selectable)(self.0.as_ptr()) != 0
    }

    fn height(&self) -> u32 {
        (services().height)(self.0.as_ptr())
    }

    fn width(&self) -> u32 {
        (services().width)(self.0.as_ptr())
    }

    fn on_click(&self, r: Rect, pt: Point) -> i32 {
        (services().on_click)(self.0.as_ptr(), &raw const r, pt)
    }

    fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours) {
        let (full, r) = (&raw const full, &raw const r);
        (services().draw)(self.0.as_ptr(), full, r, sel, click_result, bg_colour);
    }
}

impl Drop for NativeItem {
    fn drop(&mut self) {
        (services().delete_item)(self.0.as_ptr());
    }
}

/// An element of a list. One of C++ needs no allocation of its own.
enum Element {
    Native(NativeItem),
    Rust(Box<dyn DropDownListItem>),
}

/// `DropDownList`: a drop down list is a collection of drop down list items.
#[derive(Default)]
pub struct DropDownList(Vec<Element>);

impl std::fmt::Debug for DropDownList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let records = self.iter().map(DropDownListItem::record);
        f.debug_list().entries(records).finish()
    }
}

impl DropDownList {
    /// A list without items.
    #[must_use]
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// The list that a C++ window built.
    ///
    /// # Panics
    /// An item is null.
    ///
    /// # Safety
    /// `native` counts items under the module's contract, which nothing else frees.
    #[expect(unsafe_code, reason = "takes over the items of C++")]
    #[must_use]
    pub unsafe fn from_native(native: &NativeItems) -> Self {
        // SAFETY: This function's contract.
        let items = unsafe { crate::services::ffi_slice(native.items, native.count) };
        let owned = items.iter().map(|&item| {
            let item = NonNull::new(item).expect("a list holds items");
            Element::Native(NativeItem(item))
        });
        Self(owned.collect())
    }

    /// `push_back`: append an item.
    pub fn push(&mut self, item: impl DropDownListItem + 'static) {
        self.0.push(Element::Rust(Box::new(item)));
    }

    /// `empty`: whether the list has no items.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `size`: the number of items.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// The items in order.
    pub fn iter(&self) -> impl Iterator<Item = &dyn DropDownListItem> {
        self.0.iter().map(|element| match element {
            Element::Native(item) => item as &dyn DropDownListItem,
            Element::Rust(item) => item.as_ref(),
        })
    }

    /// `GetDropDownListDimension` (`dropdown.cpp`): determine width and height required to fully
    /// display the list.
    #[must_use]
    pub fn get_dimension(&self) -> Dimension {
        let mut dim = Dimension::default();
        for item in self.iter() {
            dim.height = dim.height.wrapping_add(item.height());
            dim.width = dim.width.max(item.width());
        }
        let padding = widget_dimensions().dropdowntext.horizontal();
        dim.width = dim.width.wrapping_add(padding);
        dim
    }
}

/// `DropDownOption`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropDownOption(u8);

impl DropDownOption {
    /// Set if releasing mouse button should close the list regardless of where the cursor is.
    pub const InstantClose: Self = Self(0);
    /// Set if this dropdown should stay open after an option is selected.
    pub const Persist: Self = Self(1);
}

/// `DropDownOptions`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropDownOptions(u8);
openttd_core::impl_enum_bitset!(DropDownOptions, DropDownOption, u8; EMPTY, from_element, test, reset);

#[cfg(test)]
mod tests;
