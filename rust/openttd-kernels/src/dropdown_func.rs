/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to the drop down widget (`dropdown_func.h`) that make commonly used items. The
//! ones that open a menu are in `openttd-gui/src/dropdown.rs`.
//!
//! `value` is what the window gets when the item is chosen. A `masked` item is drawn greyed out and
//! cannot be chosen, and the text of a `shaded` one is grey; both are off by default in the
//! original.

use crate::dropdown_common_type::{
    DropDownCheck, DropDownIcon, DropDownIndent, DropDownListCheckedItem, DropDownListDividerItem,
    DropDownListIconItem, DropDownListStringItem,
};
use crate::dropdown_type::DropDownListItemRecord;
use crate::geometry_type::Dimension;
use crate::gfx_type::{PaletteID, SpriteID};

/// `MakeDropDownListDividerItem`: a line between two groups of items.
#[must_use]
pub const fn make_drop_down_list_divider_item() -> DropDownListDividerItem {
    DropDownListDividerItem::new(DropDownListItemRecord::new(-1, false, false))
}

/// `MakeDropDownListStringItem`: a text.
#[must_use]
pub fn make_drop_down_list_string_item(
    str: Vec<u8>,
    value: i32,
    masked: bool,
    shaded: bool,
) -> DropDownListStringItem {
    DropDownListStringItem::new(str, DropDownListItemRecord::new(value, masked, shaded))
}

/// `MakeDropDownListIconItem`: an icon and a text. With `dim`, the icon is in the middle of a place
/// of those dimensions.
#[must_use]
pub fn make_drop_down_list_icon_item(
    dim: Option<Dimension>,
    (sprite, palette): (SpriteID, PaletteID),
    str: Vec<u8>,
    value: i32,
    masked: bool,
    shaded: bool,
) -> DropDownListIconItem {
    let text = make_drop_down_list_string_item(str, value, masked, shaded);
    match dim {
        Some(dim) => DropDownIcon::with_bounds(dim, sprite, palette, text),
        None => DropDownIcon::new(sprite, palette, text),
    }
}

/// `MakeDropDownListCheckedItem`: a text behind a checkmark or the place for one, indented by a
/// number of steps, 0 by default in the original.
#[must_use]
pub fn make_drop_down_list_checked_item(
    checked: bool,
    str: Vec<u8>,
    value: i32,
    masked: bool,
    shaded: bool,
    indent: u32,
) -> DropDownListCheckedItem {
    let text = make_drop_down_list_string_item(str, value, masked, shaded);
    DropDownIndent::new(indent, DropDownCheck::new(checked, text))
}
