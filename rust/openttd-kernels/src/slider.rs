/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of the horizontal slider widget (`slider.cpp`). The windows that have one are
//! still C++. The safety contract is that of `gfx_func`.

use crate::fontcache::get_height;
use crate::geometry_type::{Point, Rect};
use crate::gfx_func::shapes::{gfx_draw_line, gfx_fill_polygon};
use crate::gfx_func::text::{TextStyle, draw_string, get_string_bounding_box};
use crate::gfx_type::{Colours, Fill, FontSize, StringAlignment, TextColour};
use crate::language::current_text_dir;
use crate::math::clamp;
use crate::news_func::Sink;
use crate::palette::get_colour_gradient;
use crate::palette_func::ColourShade;
use crate::strings_func::sink_into;
use crate::window_gui::{FrameFlags, draw_frame_rect, widget_dimensions};
use crate::zoom_func::scale_gui_trad;
use openttd_core::strings_type::TextDirection;
use std::ffi::c_void;

const SLIDER_WIDTH: i32 = 3;

crate::abi::shared_records! {
    fn abi_record;
    /// The arguments of `DrawSliderWidget`, except for the function that names the marks.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDSlider" ["slider"] => pub struct Slider {
        /// Rectangle to draw the widget in.
        pub r: Rect => "Rect",
        /// Minimum value of slider.
        pub min_value: i32,
        /// Maximum value of slider.
        pub max_value: i32,
        /// Number of marks to display (when they have names).
        pub nmarks: i32,
        /// Value to put the slider at.
        pub value: i32,
        /// Colour of text.
        pub text_colour: TextColour => "TextColour",
        /// Colour to draw wedge.
        pub wedge_colour: Colours => "Colours",
        /// Colour to draw handle.
        pub handle_colour: Colours => "Colours",
    }
}

/// `SliderMarkFunc`: the text to draw on a mark, of which there are `nmarks`, from `nmarks`, `mark`
/// and `value`. There is no mark if there is no text, and a mark alone if the text is empty.
pub(crate) type SliderMarkFunc<'a> = &'a dyn Fn(i32, i32, i32) -> Option<Vec<u8>>;

/// `DrawSliderWidget`: draw a slider widget with knob at given value.
pub(crate) fn draw_slider_widget(slider: &Slider, mark_func: Option<SliderMarkFunc<'_>>) {
    let mut r = slider.r;
    let scaled = widget_dimensions();
    if mark_func.is_some() {
        // Allow space for labels. We assume they are in the small font.
        r.bottom = r
            .bottom
            .wrapping_sub(get_height(FontSize::FS_SMALL))
            .wrapping_sub(scaled.hsep_normal);
    }

    let min_value = slider.min_value;
    let max_value = slider.max_value.wrapping_sub(min_value);

    // Draw a wedge indicating low to high value.
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let ha = r.bottom.wrapping_sub(r.top) / 5;
    let sw = scale_gui_trad(SLIDER_WIDTH);
    let t = i32::from(scaled.bevel.top); // Thickness of lines
    let mut wx1 = r.left.wrapping_add(sw / 2);
    let mut wx2 = r.right.wrapping_sub(sw / 2);
    if rtl {
        std::mem::swap(&mut wx1, &mut wx2);
    }
    let shadow = get_colour_gradient(slider.wedge_colour, ColourShade::SHADE_DARK);
    let fill = get_colour_gradient(slider.wedge_colour, ColourShade::SHADE_LIGHTER);
    let light = get_colour_gradient(slider.wedge_colour, ColourShade::SHADE_LIGHTEST);
    let low = Point {
        x: wx1,
        y: r.bottom.wrapping_sub(ha),
    };
    let high_top = Point {
        x: wx2,
        y: r.top.wrapping_add(ha),
    };
    let high_bottom = Point {
        x: wx2,
        y: r.bottom.wrapping_sub(ha),
    };
    let line = |from: Point, to: Point, colour| {
        gfx_draw_line(from.x, from.y, to.x, to.y, colour, t, 0);
    };
    gfx_fill_polygon(&[low, high_top, high_bottom], Fill::Opaque(fill));
    line(low, high_bottom, light);
    line(high_top, high_bottom, if rtl { shadow } else { light });
    line(low, high_top, shadow);

    // How far the handle can move, and how far a value moves it.
    let range = r.right.wrapping_sub(r.left).wrapping_sub(sw);
    let place = |value: i32| {
        let value = if rtl {
            max_value.wrapping_sub(value)
        } else {
            value
        };
        r.left.wrapping_add(value.wrapping_mul(range) / max_value)
    };

    if let Some(mark_func) = mark_func {
        for mark in 0..slider.nmarks {
            let mark_value = max_value.wrapping_mul(mark) / slider.nmarks.wrapping_sub(1);

            let value = mark_value.wrapping_add(min_value);
            let Some(str) = mark_func(slider.nmarks, mark, value) else {
                continue;
            };

            let x = place(mark_value).wrapping_add(sw / 2);
            let from = Point {
                x,
                y: r.bottom.wrapping_sub(ha).wrapping_add(1),
            };
            let length = if str.is_empty() {
                0
            } else {
                scaled.hsep_normal
            };
            let y = r.bottom.wrapping_add(length);
            line(from, Point { x, y }, shadow);
            if str.is_empty() {
                continue;
            }

            let width = get_string_bounding_box(&str, FontSize::FS_SMALL).width;
            let x = clamp(
                x.wrapping_sub((width / 2).cast_signed()),
                r.left,
                r.right.wrapping_sub(width.cast_signed()),
            );
            draw_string(
                x,
                x.wrapping_add(width.cast_signed()),
                r.bottom.wrapping_add(1).wrapping_add(scaled.hsep_normal),
                &str,
                TextStyle {
                    colour: slider.text_colour,
                    align: StringAlignment::SA_CENTER,
                    underline: false,
                    fontsize: FontSize::FS_SMALL,
                },
            );
        }
    }

    // Draw a slider handle indicating current value.
    let x = place(slider.value.wrapping_sub(min_value));
    let handle = r.with_x(x, x.wrapping_add(sw));
    draw_frame_rect(handle, slider.handle_colour, FrameFlags::EMPTY);
}

/// `ClickSliderWidget`: handle click on a slider widget to change the value, which is returned.
///
/// `r` is the rectangle of the widget, `pt` the clicked point, and `nmarks` the number of marks
/// displayed. The value is rounded to the nearest mark, counted from zero and not from
/// `min_value`, as in the original.
pub(crate) fn click_slider_widget(
    r: Rect,
    pt: Point,
    min_value: i32,
    max_value: i32,
    nmarks: i32,
) -> i32 {
    let max_value = max_value.wrapping_sub(min_value);

    let sw = scale_gui_trad(SLIDER_WIDTH);
    let clicked = pt.x.wrapping_sub(r.left).wrapping_sub(sw / 2);
    let range = r.right.wrapping_sub(r.left).wrapping_sub(sw);
    let mut new_value = clamp(clicked.wrapping_mul(max_value) / range, 0, max_value);
    if current_text_dir() == TextDirection::TD_RTL {
        new_value = max_value.wrapping_sub(new_value);
    }
    new_value = new_value.wrapping_add(min_value);

    if nmarks > 0 {
        let step = max_value / nmarks.wrapping_sub(1);
        new_value = (new_value.wrapping_add(step / 2) / step).wrapping_mul(step);
    }

    new_value
}

/// A C++ `SliderMarkFunc`: from its context, `nmarks`, `mark` and `value` it gives the text to the
/// sink, and returns whether there is a mark.
type NativeMarkFunc = extern "C" fn(*const c_void, i32, i32, i32, Sink, *mut c_void) -> u8;

/// `DrawSliderWidget`. `mark_func` is null if the marks have no names.
///
/// # Safety
/// `slider` is live for the call, and so is the context that `mark_func` takes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "a C ABI export that reads its record")]
pub unsafe extern "C" fn openttd_rust_draw_slider_widget(
    slider: *const Slider,
    mark_func: Option<NativeMarkFunc>,
    context: *const c_void,
) {
    // SAFETY: This function's contract.
    let slider = unsafe { slider.read() };
    let Some(mark_func) = mark_func else {
        draw_slider_widget(&slider, None);
        return;
    };
    let text = |nmarks: i32, mark: i32, value: i32| {
        let mut text = Vec::new();
        let (sink, target) = sink_into(&mut text);
        (mark_func(context, nmarks, mark, value, sink, target) != 0).then_some(text)
    };
    draw_slider_widget(&slider, Some(&text));
}

/// `ClickSliderWidget`: returns the new value.
///
/// # Safety
/// `r` is live for the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "a C ABI export that reads its record")]
pub unsafe extern "C" fn openttd_rust_click_slider_widget(
    r: *const Rect,
    pt: Point,
    min_value: i32,
    max_value: i32,
    nmarks: i32,
) -> i32 {
    // SAFETY: This function's contract.
    click_slider_widget(unsafe { r.read() }, pt, min_value, max_value, nmarks)
}
