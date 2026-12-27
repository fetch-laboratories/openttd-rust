/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Common drop down list components (`dropdown_common_type.h`).
//!
//! A component adds something to the item that it holds as its `base`, at the start of the row or,
//! if its parameter `END` is set, at the end. From right to left the two change places. So
//! `DropDownIcon<DropDownString<DropDownListItemRecord>>` is an icon with a text beside it.
//!
//! An item made for one window belongs in that window's file. It holds one of these as its base, or
//! implements [`DropDownListItem`] itself.

use crate::dropdown_type::{DropDownListItem, DropDownListItemRecord};
use crate::fontcache::get_height;
use crate::geometry_type::{Dimension, Point, Rect, centre_bounds};
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::shapes::gfx_fill_rect;
use crate::gfx_func::sprites::{draw_sprite, get_sprite_size};
use crate::gfx_func::text::{TextStyle, draw_string_multi_line, get_string_bounding_box};
use crate::gfx_type::{Colours, Fill, FontSize, PaletteID, SpriteID, StringAlignment, TextColour};
use crate::language::current_text_dir;
use crate::palette::get_colour_gradient;
use crate::palette_func::ColourShade;
use crate::settings_gui::{BoolButton, draw_bool_button};
use crate::std_sort;
use crate::string_func::str_natural_compare;
use crate::strings_func::get_string;
use crate::table::strings::STR_JUST_CHECKMARK;
use crate::widget::setting_button_size;
use crate::window_gui::widget_dimensions;
use openttd_core::strings_type::TextDirection;

/// `FS_NORMAL`, as a parameter of a component.
pub const FS_NORMAL: u8 = FontSize::FS_NORMAL.to_underlying();
/// `FS_SMALL`, as a parameter of a component.
pub const FS_SMALL: u8 = FontSize::FS_SMALL.to_underlying();

/// Whether a component stands at the right: at the end from left to right, or at the start from
/// right to left.
fn at_right(end: bool) -> bool {
    end ^ (current_text_dir() == TextDirection::TD_RTL)
}

/// Draw a text in the middle of its rectangle.
fn draw_centred(r: Rect, str: &[u8], colour: TextColour, fontsize: FontSize) {
    let style = TextStyle {
        colour,
        align: StringAlignment::SA_CENTER,
        underline: false,
        fontsize,
    };
    draw_string_multi_line(r, str, style);
}

/// The methods of a component that the original's class does not override.
macro_rules! of_base {
    ($($method:ident),+) => { $(of_base!(@$method);)+ };
    (@record) => {
        fn record(&self) -> &DropDownListItemRecord {
            self.base.record()
        }
    };
    (@selectable) => {
        fn selectable(&self) -> bool {
            self.base.selectable()
        }
    };
    (@height) => {
        fn height(&self) -> u32 {
            self.base.height()
        }
    };
    (@width) => {
        fn width(&self) -> u32 {
            self.base.width()
        }
    };
    (@on_click) => {
        fn on_click(&self, r: Rect, pt: Point) -> i32 {
            self.base.on_click(r, pt)
        }
    };
    (@draw) => {
        fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours) {
            self.base.draw(full, r, sel, click_result, bg_colour);
        }
    };
}

/// `DropDownDivider`: drop down divider component. `FS` is the font size that determines the
/// height.
#[derive(Clone, Debug)]
pub struct DropDownDivider<B, const FS: u8 = FS_NORMAL> {
    base: B,
}

impl<B, const FS: u8> DropDownDivider<B, FS> {
    /// Make the item a divider.
    pub const fn new(base: B) -> Self {
        Self { base }
    }
}

impl<B: DropDownListItem, const FS: u8> DropDownListItem for DropDownDivider<B, FS> {
    of_base!(record, width, on_click);

    fn selectable(&self) -> bool {
        false
    }

    fn height(&self) -> u32 {
        let height = get_height(FontSize::from_underlying(FS)).cast_unsigned();
        height.max(self.base.height())
    }

    fn draw(&self, full: Rect, _r: Rect, _sel: bool, _click_result: i32, bg_colour: Colours) {
        let c1 = get_colour_gradient(bg_colour, ColourShade::SHADE_DARK);
        let c2 = get_colour_gradient(bg_colour, ColourShade::SHADE_LIGHTEST);

        let bevel = widget_dimensions().bevel;
        let mid = centre_bounds(full.top, full.bottom, 0);
        let above = mid.wrapping_sub(bevel.bottom.into());
        let below = mid.wrapping_add(bevel.top.into());
        gfx_fill_rect(full.with_y(above, mid.wrapping_sub(1)), Fill::Opaque(c1));
        gfx_fill_rect(full.with_y(mid, below.wrapping_sub(1)), Fill::Opaque(c2));
    }
}

/// `DropDownString`: drop down string component, in the font size `FS`.
#[derive(Clone, Debug)]
pub struct DropDownString<B, const FS: u8 = FS_NORMAL, const END: bool = false> {
    /// String to be drawn.
    string: Vec<u8>,
    /// Dimensions of string.
    dim: Dimension,
    base: B,
}

impl<B, const FS: u8, const END: bool> DropDownString<B, FS, END> {
    /// Add a string to the item.
    pub fn new(string: Vec<u8>, base: B) -> Self {
        let dim = get_string_bounding_box(&string, FontSize::from_underlying(FS));
        Self { string, dim, base }
    }

    /// `std::sort` of the items by `NatSortFunc`, the natural sorting comparator function. Sort them
    /// before they go into a list.
    ///
    /// # Panics
    /// Never: a sort names each place once.
    #[must_use]
    pub fn sort_naturally(items: Vec<Self>) -> Vec<Self> {
        let mut order: Vec<usize> = (0..items.len()).collect();
        std_sort::sort(&mut order, |&first, &second| {
            str_natural_compare(&items[first].string, &items[second].string, false) < 0
        });
        let mut items: Vec<_> = items.into_iter().map(Some).collect();
        let sorted = order.into_iter().map(|place| items[place].take());
        sorted
            .map(|item| item.expect("a sort names each place once"))
            .collect()
    }

    fn indent(&self) -> i32 {
        self.dim.width.cast_signed()
    }
}

impl<B: DropDownListItem, const FS: u8, const END: bool> DropDownListItem
    for DropDownString<B, FS, END>
{
    of_base!(record, selectable);

    fn height(&self) -> u32 {
        self.dim.height.max(self.base.height())
    }

    fn width(&self) -> u32 {
        self.dim.width.wrapping_add(self.base.width())
    }

    fn on_click(&self, r: Rect, pt: Point) -> i32 {
        self.base
            .on_click(r.indent(self.indent(), at_right(END)), pt)
    }

    fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours) {
        let rtl = at_right(END);
        draw_centred(
            r.with_width(self.indent(), rtl),
            &self.string,
            self.get_colour(sel),
            FontSize::from_underlying(FS),
        );
        let r = r.indent(self.indent(), rtl);
        self.base.draw(full, r, sel, click_result, bg_colour);
    }
}

/// `DropDownIcon`: drop down icon component.
#[derive(Clone, Debug)]
pub struct DropDownIcon<B, const END: bool = false> {
    /// Sprite ID to be drawn.
    sprite: SpriteID,
    /// Palette ID to use.
    palette: PaletteID,
    /// Bounding box dimensions of sprite.
    dsprite: Dimension,
    /// Bounding box dimensions of bounds.
    dbounds: Dimension,
    base: B,
}

impl<B, const END: bool> DropDownIcon<B, END> {
    /// Add an icon to the item.
    pub fn new(sprite: SpriteID, palette: PaletteID, base: B) -> Self {
        let (dsprite, _) = get_sprite_size(sprite, gui_zoom());
        Self {
            sprite,
            palette,
            dsprite,
            dbounds: dsprite,
            base,
        }
    }

    /// Add an icon to the item, in the middle of a place with the given dimensions.
    pub fn with_bounds(dim: Dimension, sprite: SpriteID, palette: PaletteID, base: B) -> Self {
        Self {
            dbounds: dim,
            ..Self::new(sprite, palette, base)
        }
    }

    fn indent(&self) -> i32 {
        let width = self.dbounds.width.cast_signed();
        width.wrapping_add(widget_dimensions().hsep_normal)
    }
}

impl<B: DropDownListItem, const END: bool> DropDownListItem for DropDownIcon<B, END> {
    of_base!(record, selectable);

    fn height(&self) -> u32 {
        self.dbounds.height.max(self.base.height())
    }

    fn width(&self) -> u32 {
        self.base.width().wrapping_add_signed(self.indent())
    }

    fn on_click(&self, r: Rect, pt: Point) -> i32 {
        self.base
            .on_click(r.indent(self.indent(), at_right(END)), pt)
    }

    fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours) {
        let rtl = at_right(END);
        let ir = r.with_width(self.dbounds.width.cast_signed(), rtl);
        draw_sprite(
            self.sprite,
            self.palette,
            centre_bounds(ir.left, ir.right, self.dsprite.width.cast_signed()),
            centre_bounds(r.top, r.bottom, self.dsprite.height.cast_signed()),
            None,
            gui_zoom(),
        );
        let r = r.indent(self.indent(), rtl);
        self.base.draw(full, r, sel, click_result, bg_colour);
    }
}

/// `DropDownCheck`: drop down checkmark component, in the font size `FS`.
#[derive(Clone, Debug)]
pub struct DropDownCheck<B, const END: bool = false, const FS: u8 = FS_NORMAL> {
    /// Is item checked.
    checked: bool,
    /// Dimension of checkmark.
    dim: Dimension,
    base: B,
}

impl<B, const END: bool, const FS: u8> DropDownCheck<B, END, FS> {
    /// Add a checkmark to the item, or the place for one.
    pub fn new(checked: bool, base: B) -> Self {
        let checkmark = get_string(STR_JUST_CHECKMARK, []);
        let dim = get_string_bounding_box(&checkmark, FontSize::from_underlying(FS));
        Self { checked, dim, base }
    }

    fn indent(&self) -> i32 {
        let width = self.dim.width.cast_signed();
        width.wrapping_add(widget_dimensions().hsep_wide)
    }
}

impl<B: DropDownListItem, const END: bool, const FS: u8> DropDownListItem
    for DropDownCheck<B, END, FS>
{
    of_base!(record, selectable);

    fn height(&self) -> u32 {
        self.dim.height.max(self.base.height())
    }

    fn width(&self) -> u32 {
        self.base.width().wrapping_add_signed(self.indent())
    }

    fn on_click(&self, r: Rect, pt: Point) -> i32 {
        self.base
            .on_click(r.indent(self.indent(), at_right(END)), pt)
    }

    fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours) {
        let rtl = at_right(END);
        if self.checked {
            draw_centred(
                r.with_width(self.dim.width.cast_signed(), rtl),
                &get_string(STR_JUST_CHECKMARK, []),
                self.get_colour(sel),
                FontSize::from_underlying(FS),
            );
        }
        let r = r.indent(self.indent(), rtl);
        self.base.draw(full, r, sel, click_result, bg_colour);
    }
}

/// `DropDownToggle`: drop down boolean toggle component.
#[derive(Clone, Debug)]
pub struct DropDownToggle<B, const END: bool = false> {
    /// Is item on.
    on: bool,
    /// Click result when toggle used.
    click: i32,
    /// Colour of toggle button.
    button_colour: Colours,
    /// Colour of toggle background.
    background_colour: Colours,
    base: B,
}

impl<B, const END: bool> DropDownToggle<B, END> {
    /// Add a toggle to the item. A click on it gives `click` as the click result.
    pub const fn new(
        on: bool,
        click: i32,
        button_colour: Colours,
        background_colour: Colours,
        base: B,
    ) -> Self {
        Self {
            on,
            click,
            button_colour,
            background_colour,
            base,
        }
    }

    /// The place of the button in the rectangle of the item, and what is left for the base.
    fn split(r: Rect) -> (Rect, Rect) {
        let rtl = at_right(END);
        let size = setting_button_size();
        let w = size.width.cast_signed();
        let button = r.with_width(w, rtl);
        (
            button.centre_to_height(size.height.cast_signed()),
            r.indent(w.wrapping_add(widget_dimensions().hsep_wide), rtl),
        )
    }
}

impl<B: DropDownListItem, const END: bool> DropDownListItem for DropDownToggle<B, END> {
    of_base!(record, selectable);

    fn height(&self) -> u32 {
        let button = setting_button_size().height;
        let height = button.wrapping_add_signed(widget_dimensions().vsep_normal);
        height.max(self.base.height())
    }

    fn width(&self) -> u32 {
        let button = setting_button_size().width;
        let width = button.wrapping_add_signed(widget_dimensions().hsep_wide);
        width.wrapping_add(self.base.width())
    }

    fn on_click(&self, r: Rect, pt: Point) -> i32 {
        let (button, rest) = Self::split(r);
        if button.contains(pt) {
            return self.click;
        }

        self.base.on_click(rest, pt)
    }

    fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours) {
        let (br, rest) = Self::split(r);
        draw_bool_button(BoolButton {
            corner: Point {
                x: br.left,
                y: br.top,
            },
            button_colour: self.button_colour,
            background: self.background_colour,
            state: self.on,
            clickable: true,
        });

        self.base.draw(full, rest, sel, click_result, bg_colour);
    }
}

/// `DropDownIndent`: drop down indent component.
#[derive(Clone, Debug)]
pub struct DropDownIndent<B, const END: bool = false> {
    indent: u32,
    base: B,
}

impl<B, const END: bool> DropDownIndent<B, END> {
    /// Indent the item by a number of steps.
    pub const fn new(indent: u32, base: B) -> Self {
        Self { indent, base }
    }

    fn indent(&self) -> i32 {
        let steps = self.indent.cast_signed();
        steps.wrapping_mul(widget_dimensions().hsep_indent)
    }
}

impl<B: DropDownListItem, const END: bool> DropDownListItem for DropDownIndent<B, END> {
    of_base!(record, selectable, height);

    fn width(&self) -> u32 {
        self.base.width().wrapping_add_signed(self.indent())
    }

    fn on_click(&self, r: Rect, pt: Point) -> i32 {
        self.base
            .on_click(r.indent(self.indent(), at_right(END)), pt)
    }

    fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours) {
        let r = r.indent(self.indent(), at_right(END));
        self.base.draw(full, r, sel, click_result, bg_colour);
    }
}

/// `DropDownSpacer`: drop down spacer component.
#[derive(Clone, Debug)]
pub struct DropDownSpacer<B, const END: bool = false> {
    base: B,
}

impl<B, const END: bool> DropDownSpacer<B, END> {
    /// Add an empty space to the item.
    pub const fn new(base: B) -> Self {
        Self { base }
    }
}

impl<B: DropDownListItem, const END: bool> DropDownListItem for DropDownSpacer<B, END> {
    of_base!(record, selectable, height);

    fn width(&self) -> u32 {
        let space = widget_dimensions().hsep_wide;
        self.base.width().wrapping_add_signed(space)
    }

    fn on_click(&self, r: Rect, pt: Point) -> i32 {
        let space = widget_dimensions().hsep_wide;
        self.base.on_click(r.indent(space, at_right(END)), pt)
    }

    fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours) {
        let r = r.indent(widget_dimensions().hsep_wide, at_right(END));
        self.base.draw(full, r, sel, click_result, bg_colour);
    }
}

/// `DropDownUnselectable`: drop down component that makes the item unselectable.
#[derive(Clone, Debug)]
pub struct DropDownUnselectable<B> {
    base: B,
}

impl<B> DropDownUnselectable<B> {
    /// Make the item unselectable.
    pub const fn new(base: B) -> Self {
        Self { base }
    }
}

impl<B: DropDownListItem> DropDownListItem for DropDownUnselectable<B> {
    of_base!(record, height, width, on_click, draw);

    fn selectable(&self) -> bool {
        false
    }
}

// Commonly used drop down list items.

/// `DropDownListDividerItem`.
pub type DropDownListDividerItem = DropDownDivider<DropDownListItemRecord>;
/// `DropDownListStringItem`.
pub type DropDownListStringItem = DropDownString<DropDownListItemRecord>;
/// `DropDownListIconItem`.
pub type DropDownListIconItem = DropDownIcon<DropDownString<DropDownListItemRecord>>;
/// `DropDownListCheckedItem`.
pub type DropDownListCheckedItem =
    DropDownIndent<DropDownCheck<DropDownString<DropDownListItemRecord>>>;

#[cfg(test)]
mod tests;
