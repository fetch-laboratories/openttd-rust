/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file slider_ffi.h Sliders, which Rust owns (`slider.rs`). */
#ifndef RUST_SLIDER_FFI_H
#define RUST_SLIDER_FFI_H
#include <cstdint>
#include "../core/geometry_type.hpp"
#include "../gfx_type.h"
#include "abi-record-slider.h"
#include "call_ffi.h"
#include "string_sink_ffi.h"
extern "C" {
/** Names a mark of a slider through the sink, and returns whether there is one. */
using OpenTTDSliderMark = uint8_t (*)(const void *context, int32_t nmarks, int32_t mark, int32_t value, OpenTTDRustStringSink sink, void *target) noexcept;
int32_t OPENTTD_RUST_CALL openttd_rust_click_slider_widget(const Rect *r, Point pt, int32_t min_value, int32_t max_value, int32_t nmarks);
void OPENTTD_RUST_CALL openttd_rust_draw_slider_widget(const OpenTTDSlider *slider, OpenTTDSliderMark mark_func, const void *context);
}
#endif /* RUST_SLIDER_FFI_H */
