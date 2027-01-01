/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for settings (`settings_gui.cpp`): what widgets need of it. The rest is still C++.

use crate::geometry_type::{Point, Rect};
use crate::gfx_func::shapes::gfx_fill_rect;
use crate::gfx_func::sprites::draw_sprite_ignore_padding;
use crate::gfx_type::{Colours, Fill, StringAlignment};
use crate::language::current_text_dir;
use crate::palette::get_colour_gradient;
use crate::palette_func::ColourShade;
use crate::sprites::{PAL_NONE, SPR_ARROW_DOWN, SPR_ARROW_LEFT, SPR_ARROW_RIGHT, SPR_ARROW_UP};
use crate::widget::{get_horizontal_dimension, setting_button_size};
use crate::window_gui::{FrameFlag, FrameFlags, draw_frame_rect, widget_dimensions};
use openttd_core::strings_type::TextDirection;

/// The arguments of `DrawBoolButton`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BoolButton {
    /// The position to draw.
    pub(crate) corner: Point,
    /// The colour of the button.
    pub(crate) button_colour: Colours,
    /// Background colour.
    pub(crate) background: Colours,
    /// true = lowered
    pub(crate) state: bool,
    /// Is the button clickable?
    pub(crate) clickable: bool,
}

/// `DrawBoolButton`: draw a toggle button.
pub(crate) fn draw_bool_button(button: BoolButton) {
    let size = setting_button_size();
    let (width, height) = (size.width.cast_signed(), size.height.cast_signed());
    let Point { x, y } = button.corner;
    let r = Rect {
        left: x,
        top: y,
        right: x.wrapping_add(width).wrapping_sub(1),
        bottom: y.wrapping_add(height).wrapping_sub(1),
    };
    let lowered = FrameFlags::from_element(FrameFlag::Lowered);
    let (background, flags) = if button.state {
        (Colours::COLOUR_GREEN, lowered)
    } else {
        (button.background, lowered.set(FrameFlag::BorderOnly))
    };
    let grey_out = |r: Rect, colour: Colours| {
        if !button.clickable {
            let dark = get_colour_gradient(colour, ColourShade::SHADE_DARKER);
            gfx_fill_rect(r.shrink(widget_dimensions().bevel), Fill::Checker(dark));
        }
    };
    draw_frame_rect(r, background, flags);
    grey_out(r, background);

    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let button_rect = r.with_width(width / 3, button.state != rtl);
    draw_frame_rect(button_rect, button.button_colour, FrameFlags::EMPTY);
    grey_out(button_rect, button.button_colour);
}

/// The arguments of `DrawUpDownButtons`.
#[derive(Clone, Copy, Debug)]
pub struct UpDownButtons {
    /// The position to draw.
    pub corner: Point,
    /// The colour of the button.
    pub button_colour: Colours,
    /// 0 = none clicked, 1 = first clicked, 2 = second clicked
    pub state: u8,
    /// Is the up button clickable?
    pub clickable_up: bool,
    /// Is the down button clickable?
    pub clickable_down: bool,
}

/// `DrawUpDownButtons`: draw \[^\]\[v\] buttons.
pub fn draw_up_down_buttons(buttons: UpDownButtons) {
    let colour = get_colour_gradient(buttons.button_colour, ColourShade::SHADE_DARKER);

    let size = setting_button_size();
    let (width, height) = (size.width.cast_signed(), size.height.cast_signed());
    let Point { x, y } = buttons.corner;
    let r = Rect {
        left: x,
        top: y,
        right: x.wrapping_add(width).wrapping_sub(1),
        bottom: y.wrapping_add(height).wrapping_sub(1),
    };
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let ur = r.with_width(width / 2, rtl);
    let dr = r.with_width(width / 2, !rtl);

    let flags = |state| {
        if buttons.state == state {
            FrameFlags::from_element(FrameFlag::Lowered)
        } else {
            FrameFlags::EMPTY
        }
    };
    draw_frame_rect(ur, buttons.button_colour, flags(1));
    draw_frame_rect(dr, buttons.button_colour, flags(2));
    draw_sprite_ignore_padding(SPR_ARROW_UP, PAL_NONE, ur, StringAlignment::SA_CENTER);
    draw_sprite_ignore_padding(SPR_ARROW_DOWN, PAL_NONE, dr, StringAlignment::SA_CENTER);

    /* Grey out the buttons that aren't clickable */
    let bevel = widget_dimensions().bevel;
    if !buttons.clickable_up {
        gfx_fill_rect(ur.shrink(bevel), Fill::Checker(colour));
    }
    if !buttons.clickable_down {
        gfx_fill_rect(dr.shrink(bevel), Fill::Checker(colour));
    }
}

/// The arguments of `DrawArrowButtons`.
#[derive(Clone, Copy, Debug)]
pub struct ArrowButtons {
    /// The position to draw.
    pub corner: Point,
    /// The colour of the button.
    pub button_colour: Colours,
    /// 0 = none clicked, 1 = first clicked, 2 = second clicked
    pub state: u8,
    /// Is the left button clickable?
    pub clickable_left: bool,
    /// Is the right button clickable?
    pub clickable_right: bool,
}

/// `DrawArrowButtons`: draw \[<\]\[>\] buttons.
pub fn draw_arrow_buttons(buttons: ArrowButtons) {
    let colour = get_colour_gradient(buttons.button_colour, ColourShade::SHADE_DARKER);
    let dim = get_horizontal_dimension();
    let (width, height) = (dim.width.cast_signed(), dim.height.cast_signed());

    let Point { x, y } = buttons.corner;
    let button = |left: i32| Rect {
        left,
        top: y,
        right: left.wrapping_add(width).wrapping_sub(1),
        bottom: y.wrapping_add(height).wrapping_sub(1),
    };
    let lr = button(x);
    let rr = button(x.wrapping_add(width));

    let flags = |state| {
        if buttons.state == state {
            FrameFlags::from_element(FrameFlag::Lowered)
        } else {
            FrameFlags::EMPTY
        }
    };
    draw_frame_rect(lr, buttons.button_colour, flags(1));
    draw_frame_rect(rr, buttons.button_colour, flags(2));
    draw_sprite_ignore_padding(SPR_ARROW_LEFT, PAL_NONE, lr, StringAlignment::SA_CENTER);
    draw_sprite_ignore_padding(SPR_ARROW_RIGHT, PAL_NONE, rr, StringAlignment::SA_CENTER);

    /* Grey out the buttons that aren't clickable */
    let bevel = widget_dimensions().bevel;
    let (left, right) = (buttons.clickable_left, buttons.clickable_right);
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let (left, right) = if rtl { (right, left) } else { (left, right) };
    if !left {
        gfx_fill_rect(lr.shrink(bevel), Fill::Checker(colour));
    }
    if !right {
        gfx_fill_rect(rr.shrink(bevel), Fill::Checker(colour));
    }
}

/// The arguments of `DrawDropDownButton`.
#[derive(Clone, Copy, Debug)]
pub struct DropDownButton {
    /// The position to draw.
    pub corner: Point,
    /// The colour of the button.
    pub button_colour: Colours,
    /// `true` = lowered.
    pub state: bool,
    /// Is the button clickable?
    pub clickable: bool,
}

/// `DrawDropDownButton`: draw a dropdown button.
pub fn draw_drop_down_button(button: DropDownButton) {
    let colour = get_colour_gradient(button.button_colour, ColourShade::SHADE_DARKER);

    let size = setting_button_size();
    let (width, height) = (size.width.cast_signed(), size.height.cast_signed());
    let Point { x, y } = button.corner;
    let r = Rect {
        left: x,
        top: y,
        right: x.wrapping_add(width).wrapping_sub(1),
        bottom: y.wrapping_add(height).wrapping_sub(1),
    };

    let flags = if button.state {
        FrameFlags::from_element(FrameFlag::Lowered)
    } else {
        FrameFlags::EMPTY
    };
    draw_frame_rect(r, button.button_colour, flags);
    draw_sprite_ignore_padding(SPR_ARROW_DOWN, PAL_NONE, r, StringAlignment::SA_CENTER);

    if !button.clickable {
        gfx_fill_rect(r.shrink(widget_dimensions().bevel), Fill::Checker(colour));
    }
}

/// `DrawArrowButtons`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_draw_arrow_buttons(
    x: i32,
    y: i32,
    button_colour: Colours,
    state: u8,
    clickable_left: bool,
    clickable_right: bool,
) {
    draw_arrow_buttons(ArrowButtons {
        corner: Point { x, y },
        button_colour,
        state,
        clickable_left,
        clickable_right,
    });
}

/// `DrawBoolButton`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_draw_bool_button(
    x: i32,
    y: i32,
    button_colour: Colours,
    background: Colours,
    state: bool,
    clickable: bool,
) {
    draw_bool_button(BoolButton {
        corner: Point { x, y },
        button_colour,
        background,
        state,
        clickable,
    });
}

/// `DrawDropDownButton`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_draw_drop_down_button(
    x: i32,
    y: i32,
    button_colour: Colours,
    state: bool,
    clickable: bool,
) {
    draw_drop_down_button(DropDownButton {
        corner: Point { x, y },
        button_colour,
        state,
        clickable,
    });
}
