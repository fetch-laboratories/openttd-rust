/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for settings (`settings_gui.cpp`): what widgets need of it. The rest is still C++.

use crate::geometry_type::{Point, Rect};
use crate::gfx_func::shapes::gfx_fill_rect;
use crate::gfx_type::{Colours, Fill};
use crate::language::current_text_dir;
use crate::palette::get_colour_gradient;
use crate::palette_func::ColourShade;
use crate::widget::setting_button_size;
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
