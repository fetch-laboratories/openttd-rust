/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing the widgets of a window. The safety contract is that of `widget_type.rs`.

use super::scrollbar::{
    get_horizontal_dimension, get_vertical_dimension, handle_scrollbar_hittest, setting_button_size,
};
use super::{dropdown_dimension, get_square_scaled_sprite_size, get_string_for_widget};
use crate::backup_type::CurDpiBackup;
use crate::fontcache::get_height;
use crate::game_state::GameState;
use crate::geometry_type::{Dimension, Point, Rect, RectPadding, centre_bounds};
use crate::gfx_func::screen::{cur_dpi, fill_draw_pixel_info, gui_zoom};
use crate::gfx_func::shapes::{draw_rect_outline, gfx_fill_rect};
use crate::gfx_func::sprites::{
    draw_sprite, draw_sprite_ignore_padding, get_aligned_position, get_sprite_size_without_offset,
};
use crate::gfx_func::text::{TextStyle, draw_string, get_string_bounding_box};
use crate::gfx_type::{Colours, Fill, FontSize, SpriteID, StringAlignment, TextColour};
use crate::language::current_text_dir;
use crate::palette::get_colour_gradient;
use crate::palette_func::{ColourShade, PC_BLACK, PC_WHITE};
use crate::services_assert::{native_assert, not_reached};
use crate::settings_gui::{BoolButton, draw_bool_button};
use crate::sprites::{
    PAL_NONE, PALETTE_NEWSPAPER, PALETTE_TEXT_RECOLOUR, PALETTE_TO_TRANSPARENT, SPR_ARROW_DOWN,
    SPR_ARROW_LEFT, SPR_ARROW_RIGHT, SPR_ARROW_UP, SPR_CLOSEBOX, SPR_PIN_DOWN, SPR_PIN_UP,
    SPR_WINDOW_DEBUG, SPR_WINDOW_DEFSIZE, SPR_WINDOW_RESIZE_LEFT, SPR_WINDOW_RESIZE_RIGHT,
    SPR_WINDOW_SHADE, SPR_WINDOW_UNSHADE,
};
use crate::table::string_colours::STRING_COLOURMAP;
use crate::transparency::{TransparencyOption, set_transparency_opt, transparency_opt};
use crate::viewport::draw_window_viewport;
use crate::widget_type::stacked_zero_size_planes::SZSP_BEGIN;
use crate::widget_type::{
    ArrowWidgetValues, NWidgetClass, NWidgetDisplayFlag, ResizeWidgetValues, ScrollbarRef,
    SizingType, WidgetRef, WidgetType,
};
use crate::window_gui::{
    FrameFlag, FrameFlags, SortButtonState, WindowFlag, WindowRef, draw_caption, draw_frame_rect,
    widget_dimensions, window_highlight_colour,
};
use crate::window_type::WidgetID;
use crate::zoom_func::{scale_gui_trad, scale_sprite_trad};
use openttd_core::strings_type::TextDirection;

/// `_draw_widget_outlines`: whether to outline all widgets.
static DRAW_WIDGET_OUTLINES: GameState<bool> = GameState::new(false);

/// `_draw_widget_outlines`.
#[expect(unsafe_code, reason = "one load of the module's static")]
pub(crate) fn draw_widget_outlines() -> bool {
    // SAFETY: The contract of `widget_type.rs`; the load takes no reference.
    unsafe { DRAW_WIDGET_OUTLINES.get().read() }
}

/// Store `_draw_widget_outlines`.
#[expect(unsafe_code, reason = "one store to the module's static")]
pub(crate) fn set_draw_widget_outlines(value: bool) {
    // SAFETY: The contract of `widget_type.rs`; the store takes no reference.
    unsafe { DRAW_WIDGET_OUTLINES.get().write(value) };
}

/// Whether the texts of the interface go from right to left.
fn is_rtl() -> bool {
    current_text_dir() == TextDirection::TD_RTL
}

/// Fill an area with a shade of a colour.
fn fill_shade(r: Rect, colour: Colours, shade: ColourShade) {
    gfx_fill_rect(r, Fill::Opaque(get_colour_gradient(colour, shade)));
}

/// Fill the inside of a frame in checkers, which shows that a widget is disabled.
fn grey_out(r: Rect, colour: Colours) {
    let dark = get_colour_gradient(colour, ColourShade::SHADE_DARKER);
    gfx_fill_rect(r.shrink(widget_dimensions().bevel), Fill::Checker(dark));
}

/// Whether nothing of an area lies in what is drawn to.
fn is_outside(r: Rect) -> bool {
    let dpi = cur_dpi();
    dpi.left > r.right
        || dpi.left.wrapping_add(dpi.width) <= r.left
        || dpi.top > r.bottom
        || dpi.top.wrapping_add(dpi.height) <= r.top
}

/// `DrawImageButtons`: draw an image button of a type (`WWT_IMGBTN` or `WWT_IMGBTN_2`), with the
/// sprite `img` in it.
fn draw_image_buttons(
    r: Rect,
    tp: WidgetType,
    colour: Colours,
    clicked: bool,
    mut img: SpriteID,
    align: StringAlignment,
) {
    native_assert!(img != 0);
    draw_frame_rect(r, colour, FrameFlags::lowered_if(clicked));

    if tp.masked() == WidgetType::WWT_IMGBTN_2 && clicked {
        // Show different image when clicked for `WWT_IMGBTN_2`.
        img = img.wrapping_add(1);
    }
    draw_sprite_ignore_padding(img, PAL_NONE, r, align);
}

/// `DrawImageTextButtons`: draw a button with the image `img` and a text.
fn draw_image_text_buttons(
    r: Rect,
    colour: Colours,
    clicked: bool,
    img: SpriteID,
    text: &[u8],
    style: TextStyle,
) {
    draw_frame_rect(r, colour, FrameFlags::lowered_if(clicked));

    let rtl = is_rtl();
    let scaled = widget_dimensions();
    let inside = r.shrink(scaled.framerect);
    let image_width = if img == 0 {
        0
    } else {
        let width = get_square_scaled_sprite_size(img).width.cast_signed();
        width.max(inside.height())
    };
    let r_img = inside.with_width(image_width, rtl);
    let r_text = inside.indent(image_width.wrapping_add(scaled.hsep_wide), rtl);

    if img != 0 {
        let align = StringAlignment::SA_HOR_CENTER.with(style.align.vertical());
        draw_sprite_ignore_padding(img, PAL_NONE, r_img, align);
    }

    draw_label(r_text, text, style);
}

/// `DrawLabel` and `DrawText`: draw the label-part or the text of a widget, whose background is
/// `r`.
fn draw_label(r: Rect, str: &[u8], style: TextStyle) {
    if str.is_empty() {
        return;
    }

    let d = get_string_bounding_box(str, style.fontsize);
    let p = get_aligned_position(r, d, style.align);
    draw_string(r.left, r.right, p.y, str, style);
}

/// `DrawInset`: draw an inset widget with a text.
fn draw_inset(r: Rect, colour: Colours, str: &[u8], style: TextStyle) {
    let flags = FrameFlags::from_element(FrameFlag::Lowered).set(FrameFlag::Darkened);
    draw_frame_rect(r, colour, flags);
    if !str.is_empty() {
        let inside = r.shrink(widget_dimensions().inset);
        draw_string(inside.left, inside.right, inside.top, str, style);
    }
}

/// The size of a single column or row of a matrix `extent` pixels wide or high, and their number:
/// `num`, or as many as fit at `resize` pixels each if that is zero.
#[expect(
    clippy::cast_sign_loss,
    reason = "DrawMatrix divides an int by an unsigned number of columns or rows (widget.cpp)"
)]
fn matrix_step(extent: i32, num: u32, resize: u32) -> (i32, i32) {
    if let Some(step) = (extent as u32).checked_div(num) {
        (step.cast_signed(), num.cast_signed())
    } else {
        let step = resize.cast_signed();
        (step, extent / step)
    }
}

/// `DrawMatrix`: draw a matrix widget, rendered lowered if it is `clicked`.
///
/// `num` is the number of columns and rows in the matrix, and `resize` the matrix resize unit
/// size, which counts where that number is zero.
fn draw_matrix(r: Rect, colour: Colours, clicked: bool, num: Dimension, resize: Dimension) {
    draw_frame_rect(r, colour, FrameFlags::lowered_if(clicked));

    // Width of a single column in the matrix.
    let (column_width, num_columns) = matrix_step(r.width(), num.width, resize.width);
    // Height of a single row in the matrix.
    let (row_height, num_rows) = matrix_step(r.height(), num.height, resize.height);

    let bevel = widget_dimensions().bevel;
    let inside = r.shrink(bevel);

    let col = Fill::Opaque(get_colour_gradient(colour, ColourShade::SHADE_LIGHTER));

    let mut x = r.left;
    for _ in 1..num_columns {
        x = x.wrapping_add(column_width);
        let right = x.wrapping_add(bevel.left.into()).wrapping_sub(1);
        gfx_fill_rect(inside.with_x(x, right), col);
    }

    let mut y = r.top;
    for _ in 1..num_rows {
        y = y.wrapping_add(row_height);
        let bottom = y.wrapping_add(bevel.top.into()).wrapping_sub(1);
        gfx_fill_rect(inside.with_y(y, bottom), col);
    }

    let col = Fill::Opaque(get_colour_gradient(colour, ColourShade::SHADE_NORMAL));

    let mut x = r.left.wrapping_sub(1);
    for _ in 1..num_columns {
        x = x.wrapping_add(column_width);
        let left = x.wrapping_sub(bevel.right.into()).wrapping_add(1);
        gfx_fill_rect(inside.with_x(left, x), col);
    }

    let mut y = r.top.wrapping_sub(1);
    for _ in 1..num_rows {
        y = y.wrapping_add(row_height);
        let top = y.wrapping_sub(bevel.bottom.into()).wrapping_add(1);
        gfx_fill_rect(inside.with_y(top, y), col);
    }
}

/// Which parts of a scrollbar are pressed.
#[derive(Clone, Copy)]
struct ScrollbarClicks {
    /// Up-arrow, or left-arrow, is clicked.
    up: bool,
    /// Bar is dragged.
    bar: bool,
    /// Down-arrow, or right-arrow, is clicked.
    down: bool,
}

/// The two tracks of a scrollbar `extent` pixels wide or high that starts at `start`.
fn tracks(start: i32, extent: i32) -> [i32; 2] {
    [3, 8].map(|part| start.wrapping_add(extent.wrapping_mul(part) / 11))
}

/// `DrawVerticalScrollbar`: draw a vertical scrollbar, whose position, count and capacity are those
/// of `scrollbar`.
fn draw_vertical_scrollbar(
    r: Rect,
    colour: Colours,
    clicks: ScrollbarClicks,
    scrollbar: ScrollbarRef,
) {
    let height = get_vertical_dimension().height.cast_signed();
    let tp = WidgetType::NWID_VSCROLLBAR;
    let centre = StringAlignment::SA_CENTER;

    // draw up/down buttons
    let (up, down) = (r.with_height(height, false), r.with_height(height, true));
    draw_image_buttons(up, tp, colour, clicks.up, SPR_ARROW_UP, centre);
    draw_image_buttons(down, tp, colour, clicks.down, SPR_ARROW_DOWN, centre);

    let c1 = get_colour_gradient(colour, ColourShade::SHADE_DARK);
    let c2 = get_colour_gradient(colour, ColourShade::SHADE_LIGHTEST);

    // draw "shaded" background
    let bg = r.shrink_by(0, height);
    gfx_fill_rect(bg, Fill::Opaque(c2));
    gfx_fill_rect(bg, Fill::Checker(c1));

    // track positions. These fractions are based on original 1x dimensions, but scale better.
    // left track is positioned 3/11ths from the left
    // right track is positioned 8/11ths from the left
    // draw shaded lines
    let bevel = widget_dimensions().bevel;
    for x in tracks(r.left, r.width()) {
        let dark = bg.with_x(x.wrapping_sub(bevel.left.into()), x.wrapping_sub(1));
        gfx_fill_rect(dark, Fill::Opaque(c1));
        let light = bg.with_x(x, x.wrapping_add(bevel.right.into()).wrapping_sub(1));
        gfx_fill_rect(light, Fill::Opaque(c2));
    }

    let (top, bottom) = handle_scrollbar_hittest(scrollbar, r.top, r.bottom, false);
    let bar = r.with_y(top, bottom);
    draw_frame_rect(bar, colour, FrameFlags::lowered_if(clicks.bar));
}

/// `DrawHorizontalScrollbar`: draw a horizontal scrollbar, whose position, count and capacity are
/// those of `scrollbar`.
fn draw_horizontal_scrollbar(
    r: Rect,
    colour: Colours,
    clicks: ScrollbarClicks,
    scrollbar: ScrollbarRef,
) {
    let width = get_horizontal_dimension().width.cast_signed();
    let tp = WidgetType::NWID_HSCROLLBAR;
    let centre = StringAlignment::SA_CENTER;

    let (left, right) = (r.with_width(width, false), r.with_width(width, true));
    draw_image_buttons(left, tp, colour, clicks.up, SPR_ARROW_LEFT, centre);
    draw_image_buttons(right, tp, colour, clicks.down, SPR_ARROW_RIGHT, centre);

    let c1 = get_colour_gradient(colour, ColourShade::SHADE_DARK);
    let c2 = get_colour_gradient(colour, ColourShade::SHADE_LIGHTEST);

    // draw "shaded" background
    let bg = r.shrink_by(width, 0);
    gfx_fill_rect(bg, Fill::Opaque(c2));
    gfx_fill_rect(bg, Fill::Checker(c1));

    // track positions. These fractions are based on original 1x dimensions, but scale better.
    // top track is positioned 3/11ths from the top
    // bottom track is positioned 8/11ths from the top
    // draw shaded lines
    let bevel = widget_dimensions().bevel;
    for y in tracks(r.top, r.height()) {
        let dark = bg.with_y(y.wrapping_sub(bevel.top.into()), y.wrapping_sub(1));
        gfx_fill_rect(dark, Fill::Opaque(c1));
        let light = bg.with_y(y, y.wrapping_add(bevel.bottom.into()).wrapping_sub(1));
        gfx_fill_rect(light, Fill::Opaque(c2));
    }

    // draw actual scrollbar
    let (left, right) = handle_scrollbar_hittest(scrollbar, r.left, r.right, true);
    let bar = r.with_x(left, right);
    draw_frame_rect(bar, colour, FrameFlags::lowered_if(clicks.bar));
}

/// `DrawFrame`: draw a frame widget with a text.
fn draw_frame(r: Rect, colour: Colours, str: &[u8], style: TextStyle) {
    let scaled = widget_dimensions();
    let (bevel, frametext) = (scaled.bevel, scaled.frametext);
    let text = r.shrink(frametext);

    // by default the left side is the left side of the widget
    let x2 = if str.is_empty() {
        r.left
    } else {
        draw_string(text.left, text.right, r.top, str, style)
    };

    let c1 = Fill::Opaque(get_colour_gradient(colour, ColourShade::SHADE_DARK));
    let c2 = Fill::Opaque(get_colour_gradient(colour, ColourShade::SHADE_LIGHTEST));

    // If the frame has text, adjust the top bar to fit half-way through
    let border = scale_gui_trad(1);
    let mut inner = r.shrink_by(border, border);
    if !str.is_empty() {
        inner.top = r.top.wrapping_add(get_height(FontSize::FS_NORMAL) / 2);
    }

    let outer = inner.expand(bevel);
    let inside = inner.shrink(bevel);

    // Line from upper left corner to start of text
    // Line from end of text to upper right corner
    let (start, end) = if current_text_dir() == TextDirection::TD_LTR {
        (text.left, x2)
    } else {
        (x2, text.right)
    };
    let start = start.wrapping_sub(bevel.left.into()).wrapping_sub(1);
    let end = end.wrapping_add(bevel.right.into());
    let dark = outer.with_y(outer.top, inner.top.wrapping_sub(1));
    let light = inner.with_y(inner.top, inside.top.wrapping_sub(1));
    gfx_fill_rect(dark.with_x(outer.left, start), c1);
    gfx_fill_rect(light.with_x(inner.left, start), c2);
    gfx_fill_rect(dark.with_x(end, inner.right), c1);
    gfx_fill_rect(light.with_x(end, inside.right), c2);

    // Line from upper left corner to bottom left corner
    let dark = inner.with_x(outer.left, inner.left.wrapping_sub(1));
    gfx_fill_rect(dark, c1);
    let light = inside.with_x(inner.left, inside.left.wrapping_sub(1));
    gfx_fill_rect(light, c2);

    // Line from upper right corner to bottom right corner
    let dark = inner.with_x(inside.right.wrapping_add(1), inner.right);
    gfx_fill_rect(dark.with_y(inner.top, inside.bottom), c1);
    let light = outer.with_x(inner.right.wrapping_add(1), outer.right);
    gfx_fill_rect(light.with_y(outer.top, inner.bottom), c2);

    // Line from bottom left corner to bottom right corner
    let dark = inner.with_y(inside.bottom.wrapping_add(1), inner.bottom);
    gfx_fill_rect(dark, c1);
    let light = outer.with_y(inner.bottom.wrapping_add(1), outer.bottom);
    gfx_fill_rect(light, c2);
}

/// `DrawResizeBox`: draw a resize box, at the left side of the window if `at_left` is set. It has a
/// bevel if `bevel` is set.
fn draw_resize_box(r: Rect, colour: Colours, at_left: bool, clicked: bool, bevel: bool) {
    if bevel {
        draw_frame_rect(r, colour, FrameFlags::lowered_if(clicked));
    } else if clicked {
        let inside = r.shrink(widget_dimensions().bevel);
        fill_shade(inside, colour, ColourShade::SHADE_LIGHTER);
    }
    let (img, side) = if at_left {
        (SPR_WINDOW_RESIZE_LEFT, StringAlignment::SA_LEFT)
    } else {
        (SPR_WINDOW_RESIZE_RIGHT, StringAlignment::SA_RIGHT)
    };
    let align = side
        .with(StringAlignment::SA_BOTTOM)
        .with(StringAlignment::SA_FORCE);
    let border = scale_gui_trad(2);
    draw_sprite_ignore_padding(img, PAL_NONE, r.shrink_by(border, border), align);
}

/// `DrawCloseBox`: draw a close box.
fn draw_close_box(r: Rect, colour: Colours) {
    let text_colour = if colour == Colours::COLOUR_WHITE {
        TextColour::TC_SILVER
    } else {
        draw_frame_rect(r, colour, FrameFlags::EMPTY);
        TextColour::TC_BLACK
    };
    let (d, offset) = get_sprite_size_without_offset(SPR_CLOSEBOX);
    // Offset to account for shadow of `SPR_CLOSEBOX`
    let s = scale_sprite_trad(1);
    let place = |min: i32, max: i32, size: u32, offset: i32| {
        centre_bounds(min, max, size.cast_signed().wrapping_sub(s)).wrapping_sub(offset)
    };
    draw_sprite(
        SPR_CLOSEBOX,
        u32::from(text_colour.to_underlying()) | (1 << PALETTE_TEXT_RECOLOUR),
        place(r.left, r.right, d.width, offset.x),
        place(r.top, r.bottom, d.height, offset.y),
        None,
        gui_zoom(),
    );
}

/// `DrawButtonDropdown`: draw a button with a dropdown (`WWT_DROPDOWN` and `NWID_BUTTON_DROPDOWN`),
/// with the text `str` in it. The text has neither the colour nor the font size of the widget.
///
/// Note: Magic constants are also used in [`WidgetRef::button_hit`].
fn draw_button_dropdown(
    r: Rect,
    colour: Colours,
    clicked_button: bool,
    clicked_dropdown: bool,
    str: &[u8],
    align: StringAlignment,
) {
    let rtl = is_rtl();
    let width = dropdown_dimension().width.cast_signed();

    let text = r.indent(width, !rtl);
    draw_frame_rect(text, colour, FrameFlags::lowered_if(clicked_button));
    if !str.is_empty() {
        let text = text
            .centre_to_height(get_height(FontSize::FS_NORMAL))
            .shrink_across(widget_dimensions().dropdowntext, RectPadding::ZERO);
        let style = TextStyle {
            colour: TextColour::TC_BLACK,
            align,
            ..TextStyle::DEFAULT
        };
        draw_string(text.left, text.right, text.top, str, style);
    }

    draw_image_buttons(
        r.with_width(width, !rtl),
        WidgetType::WWT_DROPDOWN,
        colour,
        clicked_dropdown,
        SPR_ARROW_DOWN,
        StringAlignment::SA_CENTER,
    );
}

/// What a window draws.
impl WindowRef {
    /// `DrawWidgets`: paint all widgets of a window.
    ///
    /// # Panics
    /// The window has no widgets yet.
    pub fn draw_widgets(self) {
        self.root()
            .expect("a window has widgets before it is drawn")
            .draw(self);

        if self.flags().test(WindowFlag::WhiteBorder) {
            let border = Rect {
                left: 0,
                top: 0,
                right: self.width().wrapping_sub(1),
                bottom: self.height().wrapping_sub(1),
            };
            let flags = FrameFlags::from_element(FrameFlag::BorderOnly);
            draw_frame_rect(border, Colours::COLOUR_WHITE, flags);
        }

        if self.flags().test(WindowFlag::Highlighted) {
            for widget in self.widgets().filter(|widget| widget.is_highlighted()) {
                widget.draw_highlight();
            }
        }
    }

    /// `DrawSortButtonState`: draw a sort button's up or down arrow symbol.
    ///
    /// # Panics
    /// The window does not have the widget.
    pub fn draw_sort_button_state(self, widget: WidgetID, state: SortButtonState) {
        if state == SortButtonState::SBS_OFF {
            return;
        }

        let widget = self
            .widget(widget)
            .expect("the window has the sort button that it draws");
        let r = widget.get_current_rect();

        // Sort button uses the same sprites as vertical scrollbar
        let width = get_vertical_dimension().width.cast_signed();
        let img = if state == SortButtonState::SBS_DOWN {
            SPR_ARROW_DOWN
        } else {
            SPR_ARROW_UP
        };
        let at_end = current_text_dir() == TextDirection::TD_LTR;
        let r = r.with_width(width, at_end);
        draw_sprite_ignore_padding(img, PAL_NONE, r, StringAlignment::SA_CENTER);
    }
}

/// Drawing a widget of any class.
impl WidgetRef {
    /// `Draw`: draw the widgets of the tree. The function calls [`WindowRef::draw_widget`] of the
    /// window `w`, which owns the tree, for each widget with a non-negative index, after the
    /// widget itself is painted.
    pub(crate) fn draw(self, w: WindowRef) {
        if let Some(custom) = self.custom_table() {
            (custom.draw)(self.as_ptr(), w.as_ptr());
        } else {
            self.base_draw(w);
        }
    }

    /// `Draw` of the widget's own class.
    pub fn base_draw(self, w: WindowRef) {
        match self.widget_class() {
            NWidgetClass::Container
            | NWidgetClass::Horizontal
            | NWidgetClass::HorizontalLTR
            | NWidgetClass::Vertical => self.container_draw(w),
            NWidgetClass::Stacked => self.stacked_draw(w),
            NWidgetClass::Layer => self.layer_draw(w),
            NWidgetClass::Matrix => self.matrix_draw(w),
            NWidgetClass::Spacer => self.spacer_draw(),
            NWidgetClass::Background => self.background_draw(w),
            NWidgetClass::Viewport => self.viewport_draw(w),
            NWidgetClass::Scrollbar => self.scrollbar_draw(w),
            NWidgetClass::Leaf => self.leaf_draw(w),
            // Pure virtual: the class of the window file draws all of it.
            _ => not_reached(),
        }
    }

    /// Whether the widget has no size.
    fn is_empty(self) -> bool {
        self.current_x() == 0 || self.current_y() == 0
    }

    /// `DrawOutline`: outline the widget, if all widgets are to be outlined.
    fn draw_outline(self) {
        if !draw_widget_outlines() || self.is_empty() {
            return;
        }

        draw_rect_outline(self.get_current_rect(), PC_WHITE, 1, 4);
    }

    /// Draw the frame that a game script puts around a widget.
    fn draw_highlight(self) {
        let outer = self.get_current_rect();
        let inner = outer.shrink(widget_dimensions().bevel).shrink_by(-1, -1);

        let colour = if window_highlight_colour() {
            self.highlight_colour()
        } else {
            TextColour::TC_WHITE
        };
        let colour = Fill::Opaque(STRING_COLOURMAP[usize::from(colour.to_underlying())]);

        let left = outer.with_y(outer.top, inner.bottom);
        gfx_fill_rect(left.with_x(outer.left, inner.left), colour);
        let across =
            |left: i32, right: i32| outer.with_x(left.wrapping_add(1), right.wrapping_sub(1));
        let top = across(inner.left, inner.right).with_y(outer.top, inner.top);
        gfx_fill_rect(top, colour);
        gfx_fill_rect(left.with_x(inner.right, outer.right), colour);
        let bottom = across(outer.left, outer.right).with_y(inner.bottom, outer.bottom);
        gfx_fill_rect(bottom, colour);
    }

    /// How the widget draws its text.
    fn text_style(self) -> TextStyle {
        TextStyle {
            colour: self.text_colour(),
            align: self.align(),
            underline: false,
            fontsize: self.text_size(),
        }
    }
}

/// The body of each class of widgets.
impl WidgetRef {
    fn container_draw(self, w: WindowRef) {
        for child_wid in self.children() {
            child_wid.draw(w);
        }

        self.draw_outline();
    }

    fn stacked_draw(self, w: WindowRef) {
        if self.shown_plane() >= SZSP_BEGIN {
            return;
        }

        let child = self.shown_child();
        native_assert!(child.is_some());
        if let Some(child) = child {
            child.draw(w);
        }
        self.draw_outline();
    }

    fn layer_draw(self, w: WindowRef) {
        // Draw in reverse order, as layers are arranged top-down.
        for child_wid in self.children_from_last() {
            child_wid.draw(w);
        }

        self.draw_outline();
    }

    /// Spacer widget is never normally visible.
    fn spacer_draw(self) {
        if draw_widget_outlines() && !self.is_empty() {
            // Spacers indicate a potential design issue, so get extra highlighting.
            gfx_fill_rect(self.get_current_rect(), Fill::Checker(PC_WHITE));

            self.draw_outline();
        }
    }

    fn matrix_draw(self, w: WindowRef) {
        // Fill the background.
        let r = self.get_current_rect();
        fill_shade(r, self.colour(), ColourShade::SHADE_LIGHT);

        // Set up a clipping area for the previews. The space above and below it is that at the
        // left, which the original takes for both directions.
        let rtl = is_rtl();
        let (pip_pre, pip_post) = (i32::from(self.pip_pre()), i32::from(self.pip_post()));
        let left = if rtl { pip_post } else { pip_pre };
        let space = pip_pre.wrapping_add(pip_post);
        let left = self.pos_x().wrapping_add(left);
        let top = self.pos_y().wrapping_add(pip_pre);
        let end = |start: i32, size: u32| {
            start
                .wrapping_add_unsigned(size)
                .wrapping_sub(space)
                .wrapping_sub(1)
        };
        let area = Rect {
            left,
            top,
            right: end(left, self.current_x()),
            bottom: end(top, self.current_y()),
        };
        let Some(mut tmp_dpi) = fill_draw_pixel_info(area) else {
            return;
        };

        {
            let _dpi_backup = CurDpiBackup::with(&raw mut tmp_dpi);
            self.draw_elements(w, rtl);
        }

        self.draw_outline();
    }

    /// Draw the child widget of a matrix once for each element that is visible. It keeps the last
    /// of these places.
    fn draw_elements(self, w: WindowRef, rtl: bool) {
        // Get the appropriate offsets so we can draw the right widgets.
        let child = self.child().expect("a matrix has one sub-widget");
        native_assert!(child.widget_class().is_core());
        let offsets = self.get_scroll_offsets();

        // The offset and the size add up to an unsigned number, which is never below zero.
        let is_before = |offs: i32, size: u32| offs.wrapping_add_unsigned(size) == 0;
        let (width, height) = (self.widget_w(), self.widget_h());
        let step_x = if rtl { width.wrapping_neg() } else { width };

        let mut offs_y = offsets.base_offs_y;
        for y in offsets.start_y..=offsets.start_y.wrapping_add(self.widgets_y()) {
            let this_y = offs_y;
            offs_y = offs_y.wrapping_add(height);

            // Are we within bounds?
            if is_before(this_y, child.smallest_y()) {
                continue;
            }
            if this_y >= self.current_y().cast_signed() {
                break;
            }

            // We've passed our amount of widgets.
            let first = y.wrapping_mul(self.widgets_x());
            if first >= self.count() {
                break;
            }

            let mut offs_x = offsets.base_offs_x;
            for x in offsets.start_x..=offsets.start_x.wrapping_add(self.widgets_x()) {
                let this_x = offs_x;
                offs_x = offs_x.wrapping_add(step_x);

                // Are we within bounds?
                if is_before(this_x, child.smallest_x()) {
                    continue;
                }
                if this_x >= self.current_x().cast_signed() {
                    continue;
                }

                // Do we have this many widgets?
                self.set_current_element(first.wrapping_add(x));
                if self.current_element() >= self.count() {
                    break;
                }

                child.assign_size_position(
                    SizingType::ST_RESIZE,
                    this_x,
                    this_y,
                    child.smallest_x(),
                    child.smallest_y(),
                    rtl,
                );
                child.set_lowered(self.clicked() == self.current_element());
                child.draw(w);
            }
        }
    }

    fn background_draw(self, w: WindowRef) {
        if self.is_empty() {
            return;
        }

        let r = self.get_current_rect();
        if is_outside(r) {
            return;
        }

        let colour = self.colour();
        let text = || get_string_for_widget(w, self, false);
        match self.r#type() {
            WidgetType::WWT_PANEL => {
                draw_frame_rect(r, colour, FrameFlags::lowered_if(self.is_lowered()));
            }
            WidgetType::WWT_FRAME => draw_frame(r, colour, &text(), self.text_style()),
            WidgetType::WWT_INSET => draw_inset(r, colour, &text(), self.text_style()),
            _ => not_reached(),
        }

        if self.index() >= 0 {
            w.draw_widget(r, self.index());
        }
        if let Some(child) = self.child() {
            child.draw(w);
        }

        if self.is_disabled() {
            grey_out(r, self.colour());
        }

        self.draw_outline();
    }

    fn viewport_draw(self, w: WindowRef) {
        if self.is_empty() {
            return;
        }

        let viewport = w
            .viewport()
            .expect("a window has the viewport that its widget shows");
        let corner = Point {
            x: w.left(),
            y: w.top(),
        };
        if self.has_disp_flag(NWidgetDisplayFlag::NoTransparency) {
            let to_backup = transparency_opt();
            // Disable all transparency, except textual stuff
            set_transparency_opt(
                to_backup
                    & (TransparencyOption::TO_SIGNS.bit() | TransparencyOption::TO_TEXT.bit()),
            );
            draw_window_viewport(w, viewport.as_ptr(), corner);
            set_transparency_opt(to_backup);
        } else {
            draw_window_viewport(w, viewport.as_ptr(), corner);
        }

        // Optionally shade the viewport.
        let dimmed = self.has_disp_flag(NWidgetDisplayFlag::ShadeDimmed);
        if dimmed || self.has_disp_flag(NWidgetDisplayFlag::ShadeGrey) {
            let palette = if dimmed {
                PALETTE_TO_TRANSPARENT
            } else {
                PALETTE_NEWSPAPER
            };
            gfx_fill_rect(self.get_current_rect(), Fill::Recolour(palette));
        }

        self.draw_outline();
    }

    fn scrollbar_draw(self, w: WindowRef) {
        if self.is_empty() {
            return;
        }

        let r = self.get_current_rect();
        if is_outside(r) {
            return;
        }

        let up = self.has_disp_flag(NWidgetDisplayFlag::ScrollbarUp);
        let down = self.has_disp_flag(NWidgetDisplayFlag::ScrollbarDown);
        let clicks = ScrollbarClicks {
            up,
            bar: !up && !down && w.mouse_capture_widget() == self.index(),
            down,
        };

        if self.r#type() == WidgetType::NWID_HSCROLLBAR {
            draw_horizontal_scrollbar(r, self.colour(), clicks, ScrollbarRef(self));
        } else {
            draw_vertical_scrollbar(r, self.colour(), clicks, ScrollbarRef(self));
        }

        if self.is_disabled() {
            grey_out(r, self.colour());
        }

        self.draw_outline();
    }

    fn leaf_draw(self, w: WindowRef) {
        if self.is_empty() {
            return;
        }

        // Setup a clipping rectangle... for WWT_EMPTY or WWT_TEXT, an extra scaled pixel is allowed
        // in case text shadow encroaches.
        let tp = self.r#type();
        let extra = if tp == WidgetType::WWT_EMPTY || tp == WidgetType::WWT_TEXT {
            scale_gui_trad(1)
        } else {
            0
        };
        let r = self.get_current_rect();
        let area = Rect {
            right: r.right.wrapping_add(extra),
            bottom: r.bottom.wrapping_add(extra),
            ..r
        };
        let Some(mut new_dpi) = fill_draw_pixel_info(area) else {
            return;
        };
        // ...but keep coordinates relative to the window.
        new_dpi.left = new_dpi.left.wrapping_add(self.pos_x());
        new_dpi.top = new_dpi.top.wrapping_add(self.pos_y());

        let _dpi_backup = CurDpiBackup::with(&raw mut new_dpi);

        self.draw_leaf_type(w, r);
        if self.index() >= 0 {
            w.draw_widget(r, self.index());
        }

        // WWT_BOOLBTN is excluded as it draws its own disabled state.
        if self.is_disabled() && self.r#type() != WidgetType::WWT_BOOLBTN {
            grey_out(r, self.colour());
        }

        self.draw_outline();
    }

    /// Draw what the type of a leaf widget shows in its rectangle.
    fn draw_leaf_type(self, w: WindowRef, r: Rect) {
        let tp = self.r#type();
        let colour = self.colour();
        let clicked = self.is_lowered();
        let text = || get_string_for_widget(w, self, false);
        let title_bar_box = |clicked: bool, img: SpriteID| {
            draw_image_buttons(r, tp, colour, clicked, img, StringAlignment::SA_CENTER);
        };
        match tp {
            WidgetType::WWT_EMPTY => {
                // WWT_EMPTY used as a spacer indicates a potential design issue.
                if self.index() == -1 && draw_widget_outlines() {
                    gfx_fill_rect(r, Fill::Checker(PC_BLACK));
                }
            }

            WidgetType::WWT_PUSHBTN => {
                draw_frame_rect(r, colour, FrameFlags::lowered_if(clicked));
            }

            WidgetType::WWT_BOOLBTN => {
                let mut button_colour = self.widget_data().alternate_colour;
                if button_colour == Colours::INVALID_COLOUR {
                    button_colour = colour;
                }
                draw_bool_button(BoolButton {
                    corner: get_aligned_position(r, setting_button_size(), self.align()),
                    button_colour,
                    background: colour,
                    state: clicked,
                    clickable: !self.is_disabled(),
                });
            }

            WidgetType::WWT_IMGBTN | WidgetType::WWT_PUSHIMGBTN | WidgetType::WWT_IMGBTN_2 => {
                let img = self.widget_data().sprite;
                draw_image_buttons(r, tp, colour, clicked, img, self.align());
            }

            WidgetType::WWT_TEXTBTN | WidgetType::WWT_PUSHTXTBTN | WidgetType::WWT_TEXTBTN_2 => {
                draw_frame_rect(r, colour, FrameFlags::lowered_if(clicked));
                let secondary = tp.masked() == WidgetType::WWT_TEXTBTN_2 && clicked;
                let text = get_string_for_widget(w, self, secondary);
                draw_label(r, &text, self.text_style());
            }

            WidgetType::WWT_IMGTEXTBTN | WidgetType::WWT_PUSHIMGTEXTBTN => {
                let img = self.widget_data().sprite;
                draw_image_text_buttons(r, colour, clicked, img, &text(), self.text_style());
            }

            WidgetType::WWT_ARROWBTN | WidgetType::WWT_PUSHARROWBTN => {
                let tp = WidgetType::WWT_PUSHIMGBTN;
                let img = self.arrow_sprite();
                draw_image_buttons(r, tp, colour, clicked, img, self.align());
            }

            WidgetType::WWT_LABEL | WidgetType::WWT_TEXT => {
                draw_label(r, &text(), self.text_style());
            }

            WidgetType::WWT_MATRIX => {
                let resize = Dimension {
                    width: self.resize_x(),
                    height: self.resize_y(),
                };
                draw_matrix(r, colour, clicked, self.widget_data().matrix, resize);
            }

            WidgetType::WWT_EDITBOX => w.draw_edit_box(self.index()),

            WidgetType::WWT_CAPTION => {
                draw_caption(r, colour, w.owner(), &text(), self.text_style());
            }

            WidgetType::WWT_SHADEBOX => {
                let shaded = w.is_shaded();
                title_bar_box(
                    shaded,
                    if shaded {
                        SPR_WINDOW_SHADE
                    } else {
                        SPR_WINDOW_UNSHADE
                    },
                );
            }

            WidgetType::WWT_DEBUGBOX => title_bar_box(clicked, SPR_WINDOW_DEBUG),

            WidgetType::WWT_STICKYBOX => {
                let sticky = w.flags().test(WindowFlag::Sticky);
                title_bar_box(sticky, if sticky { SPR_PIN_UP } else { SPR_PIN_DOWN });
            }

            WidgetType::WWT_DEFSIZEBOX => title_bar_box(clicked, SPR_WINDOW_DEFSIZE),

            WidgetType::WWT_RESIZEBOX => {
                let at_left = self.pos_x() < w.width() / 2;
                let sizing = w.flags().test(WindowFlag::SizingLeft)
                    || w.flags().test(WindowFlag::SizingRight);
                let bevel =
                    self.widget_data().resize_widget_type == ResizeWidgetValues::RWV_SHOW_BEVEL;
                draw_resize_box(r, colour, at_left, sizing, bevel);
            }

            WidgetType::WWT_CLOSEBOX => draw_close_box(r, colour),

            WidgetType::WWT_DROPDOWN => {
                draw_button_dropdown(r, colour, false, clicked, &text(), self.align());
            }

            WidgetType::NWID_BUTTON_DROPDOWN | WidgetType::NWID_PUSHBUTTON_DROPDOWN => {
                let active = self.has_disp_flag(NWidgetDisplayFlag::DropdownActive);
                draw_button_dropdown(r, colour, clicked, active, &text(), self.align());
            }

            _ => not_reached(),
        }
    }

    /// The image of an arrow widget.
    fn arrow_sprite(self) -> SpriteID {
        let (start, end) = if is_rtl() {
            (SPR_ARROW_RIGHT, SPR_ARROW_LEFT)
        } else {
            (SPR_ARROW_LEFT, SPR_ARROW_RIGHT)
        };
        match self.widget_data().arrow_widget_type {
            ArrowWidgetValues::AWV_DECREASE => start,
            ArrowWidgetValues::AWV_INCREASE => end,
            ArrowWidgetValues::AWV_LEFT => SPR_ARROW_LEFT,
            ArrowWidgetValues::AWV_RIGHT => SPR_ARROW_RIGHT,
            _ => not_reached(),
        }
    }
}
