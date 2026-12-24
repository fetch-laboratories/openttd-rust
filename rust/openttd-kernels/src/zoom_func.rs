/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Functions related to zooming, from `zoom_func.h`. The functions that read `_gui_zoom` and
//! `_gui_scale` are still C++.
//!
//! Every shift is by a level from `ZoomLevel::MIN` to `ZoomLevel::MAX`, as in the original.
use crate::zoom_type::ZoomLevel;

/// `ScaleByZoom`: scale by zoom level, usually shift left (when zoom > `ZoomLevel::MIN`).
#[must_use]
pub const fn scale_by_zoom(value: i32, zoom: ZoomLevel) -> i32 {
    value << zoom.to_underlying()
}

/// `UnScaleByZoom`: scale by zoom level, usually shift right (when zoom > `ZoomLevel::MIN`).
/// The value is rounded up.
#[must_use]
pub const fn un_scale_by_zoom(value: i32, zoom: ZoomLevel) -> i32 {
    value
        .wrapping_add(1 << zoom.to_underlying())
        .wrapping_sub(1)
        >> zoom.to_underlying()
}

/// `UnScaleByZoomLower`: scale by zoom level, usually shift right (when zoom >
/// `ZoomLevel::MIN`).
#[must_use]
pub const fn un_scale_by_zoom_lower(value: i32, zoom: ZoomLevel) -> i32 {
    value >> zoom.to_underlying()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_down_rounds_up_and_its_lower_form_rounds_down() {
        for (value, up, down) in [(0, 0, 0), (1, 1, 0), (8, 1, 1), (9, 2, 1), (-1, 0, -1)] {
            assert_eq!(un_scale_by_zoom(value, ZoomLevel::OUT_2X), up);
            assert_eq!(un_scale_by_zoom_lower(value, ZoomLevel::OUT_2X), down);
        }
        assert_eq!(scale_by_zoom(-3, ZoomLevel::MAX), -96);
        assert_eq!(scale_by_zoom(5, ZoomLevel::MIN), 5);
    }
}
