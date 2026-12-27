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
//! `DropDownIcon<DropDownString<DropDownListItemBase>>` is an icon with a text beside it.
//!
//! An item made for one window belongs in that window's file. It holds one of these as its base, or
//! implements [`DropDownListItem`] itself.

use crate::dropdown_type::{DropDownListItem, DropDownListItemBase};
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
use crate::strings_func::get_string;
use crate::table::strings::STR_JUST_CHECKMARK;
use crate::widget::setting_button_size;
use crate::window_gui::widget_dimensions;
use openttd_core::strings_type::TextDirection;

/// Whether a component stands at the right: at the end from left to right, or at the start from
/// right to left.
#[must_use]
pub fn at_right(end: bool) -> bool {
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
    let _ = draw_string_multi_line(r, str, style);
}

/// The methods of a component that the original's class does not override.
#[macro_export]
macro_rules! of_base {
    ($($method:ident),+) => { $($crate::of_base!(@$method);)+ };
    (@members) => {
        $crate::of_base!(result, masked, shaded);
    };
    (@result) => {
        fn result(&self) -> i32 {
            self.base.result()
        }
    };
    (@masked) => {
        fn masked(&self) -> bool {
            self.base.masked()
        }
    };
    (@shaded) => {
        fn shaded(&self) -> bool {
            self.base.shaded()
        }
    };
    (@sort_string) => {
        fn sort_string(&self) -> Option<&[u8]> {
            self.base.sort_string()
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
        fn on_click(&self, r: $crate::gui_api::Rect, pt: $crate::gui_api::Point) -> i32 {
            self.base.on_click(r, pt)
        }
    };
    (@draw) => {
        fn draw(
            &self,
            full: $crate::gui_api::Rect,
            r: $crate::gui_api::Rect,
            sel: bool,
            click_result: i32,
            bg_colour: $crate::gfx_type::Colours,
        ) {
            self.base.draw(full, r, sel, click_result, bg_colour);
        }
    };
}
pub use of_base;

/// `DropDownDivider`: drop down divider component.
#[derive(Clone, Debug)]
pub struct DropDownDivider<B> {
    /// Font size, which determines the height.
    fontsize: FontSize,
    base: B,
}

impl<B> DropDownDivider<B> {
    /// Make the item a divider.
    pub const fn new(base: B) -> Self {
        Self::with_font_size(FontSize::FS_NORMAL, base)
    }

    /// Make the item a divider as high as a text in a font size.
    pub const fn with_font_size(fontsize: FontSize, base: B) -> Self {
        Self { fontsize, base }
    }
}

impl<B: DropDownListItem> DropDownListItem for DropDownDivider<B> {
    of_base!(members, sort_string, width, on_click);

    fn selectable(&self) -> bool {
        false
    }

    fn height(&self) -> u32 {
        let height = get_height(self.fontsize).cast_unsigned();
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

/// `DropDownString`: drop down string component.
#[derive(Clone, Debug)]
pub struct DropDownString<B, const END: bool = false> {
    /// String to be drawn.
    string: Vec<u8>,
    /// Dimensions of string.
    dim: Dimension,
    /// Font size.
    fontsize: FontSize,
    base: B,
}

impl<B, const END: bool> DropDownString<B, END> {
    /// Add a string to the item.
    pub fn new(string: Vec<u8>, base: B) -> Self {
        Self::with_font_size(FontSize::FS_NORMAL, string, base)
    }

    /// Add a string in a font size to the item.
    pub fn with_font_size(fontsize: FontSize, string: Vec<u8>, base: B) -> Self {
        Self {
            dim: get_string_bounding_box(&string, fontsize),
            string,
            fontsize,
            base,
        }
    }

    fn indent(&self) -> i32 {
        self.dim.width.cast_signed()
    }
}

impl<B: DropDownListItem, const END: bool> DropDownListItem for DropDownString<B, END> {
    of_base!(members, selectable);

    fn sort_string(&self) -> Option<&[u8]> {
        self.base.sort_string().or(Some(&self.string))
    }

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
            self.fontsize,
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
    of_base!(members, sort_string, selectable);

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

/// `DropDownCheck`: drop down checkmark component.
#[derive(Clone, Debug)]
pub struct DropDownCheck<B, const END: bool = false> {
    /// Is item checked.
    checked: bool,
    /// Dimension of checkmark.
    dim: Dimension,
    /// Font size.
    fontsize: FontSize,
    base: B,
}

impl<B, const END: bool> DropDownCheck<B, END> {
    /// Add a checkmark to the item, or the place for one.
    pub fn new(checked: bool, base: B) -> Self {
        Self::with_font_size(FontSize::FS_NORMAL, checked, base)
    }

    /// Add a checkmark in a font size to the item, or the place for one.
    pub fn with_font_size(fontsize: FontSize, checked: bool, base: B) -> Self {
        let checkmark = get_string(STR_JUST_CHECKMARK, []);
        Self {
            checked,
            dim: get_string_bounding_box(&checkmark, fontsize),
            fontsize,
            base,
        }
    }

    fn indent(&self) -> i32 {
        let width = self.dim.width.cast_signed();
        width.wrapping_add(widget_dimensions().hsep_wide)
    }
}

impl<B: DropDownListItem, const END: bool> DropDownListItem for DropDownCheck<B, END> {
    of_base!(members, sort_string, selectable);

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
                self.fontsize,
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
    of_base!(members, sort_string, selectable);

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
    of_base!(members, sort_string, selectable, height);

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
    of_base!(members, sort_string, selectable, height);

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
    of_base!(members, sort_string, height, width, on_click, draw);

    fn selectable(&self) -> bool {
        false
    }
}

// Commonly used drop down list items.

/// `DropDownListDividerItem`.
pub type DropDownListDividerItem = DropDownDivider<DropDownListItemBase>;
/// `DropDownListStringItem`.
pub type DropDownListStringItem = DropDownString<DropDownListItemBase>;
/// `DropDownListIconItem`.
pub type DropDownListIconItem = DropDownIcon<DropDownString<DropDownListItemBase>>;
/// `DropDownListCheckedItem`.
pub type DropDownListCheckedItem =
    DropDownIndent<DropDownCheck<DropDownString<DropDownListItemBase>>>;

#[cfg(test)]
mod tests;
