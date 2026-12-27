/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Functions related to zooming, from `zoom_func.h`.
//!
//! Every shift is by a level from `ZoomLevel::Min` to `ZoomLevel::Max`, as in the original.
use crate::gfx_func::screen::{gui_scale, gui_zoom};
use crate::math::clamp;
use crate::zoom_type::{ZOOM_BASE, ZoomLevel};

/// `ScaleByZoom`: scale by zoom level, usually shift left (when zoom > `ZoomLevel::Min`).
#[must_use]
pub const fn scale_by_zoom(value: i32, zoom: ZoomLevel) -> i32 {
    value << zoom.to_underlying()
}

/// `UnScaleByZoom`: scale by zoom level, usually shift right (when zoom > `ZoomLevel::Min`).
/// The value is rounded up.
#[must_use]
pub const fn un_scale_by_zoom(value: i32, zoom: ZoomLevel) -> i32 {
    value
        .wrapping_add(1 << zoom.to_underlying())
        .wrapping_sub(1)
        >> zoom.to_underlying()
}

/// `UnScaleByZoomLower`: scale by zoom level, usually shift right (when zoom >
/// `ZoomLevel::Min`).
#[must_use]
pub const fn un_scale_by_zoom_lower(value: i32, zoom: ZoomLevel) -> i32 {
    value >> zoom.to_underlying()
}

/// `UnScaleGUI`: short-hand to apply GUI zoom level. `value` is the pixel amount at
/// `ZoomLevel::Min` (full zoom in); returns the pixel amount at the current interface size.
#[must_use]
pub fn un_scale_gui(value: i32) -> i32 {
    un_scale_by_zoom(value, gui_zoom())
}

/// `ScaleZoomGUI`: scale zoom level relative to GUI zoom.
#[must_use]
pub fn scale_zoom_gui(value: ZoomLevel) -> ZoomLevel {
    let scaled =
        value.to_underlying() + (gui_zoom().to_underlying() - ZoomLevel::Normal.to_underlying());
    clamp(
        ZoomLevel::from_underlying(scaled),
        ZoomLevel::Min,
        ZoomLevel::Max,
    )
}

/// `ScaleSpriteTrad`: scale traditional pixel dimensions to GUI zoom level, for drawing sprites.
///
/// `value` is the pixel amount at `ZOOM_BASE` (traditional "normal" interface size); returns the
/// pixel amount at the current interface size.
#[must_use]
pub fn scale_sprite_trad(value: i32) -> i32 {
    un_scale_gui(value.wrapping_mul(ZOOM_BASE))
}

/// `ScaleGUITrad`: scale traditional pixel dimensions to GUI zoom level.
///
/// `value` is the pixel amount at `ZOOM_BASE` (traditional "normal" interface size); returns the
/// pixel amount at the current interface size.
#[must_use]
pub fn scale_gui_trad(value: i32) -> i32 {
    value.wrapping_mul(gui_scale()) / 100
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_down_rounds_up_and_its_lower_form_rounds_down() {
        for (value, up, down) in [(0, 0, 0), (1, 1, 0), (8, 1, 1), (9, 2, 1), (-1, 0, -1)] {
            assert_eq!(un_scale_by_zoom(value, ZoomLevel::Out2x), up);
            assert_eq!(un_scale_by_zoom_lower(value, ZoomLevel::Out2x), down);
        }
        assert_eq!(scale_by_zoom(-3, ZoomLevel::Max), -96);
        assert_eq!(scale_by_zoom(5, ZoomLevel::Min), 5);
    }
}
