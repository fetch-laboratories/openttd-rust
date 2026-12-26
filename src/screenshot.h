/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file screenshot.h Functions to make screenshots. The bodies are Rust (`screenshot.rs`). */

#ifndef SCREENSHOT_H
#define SCREENSHOT_H

#include "rust/owned_bytes.h"
#include "rust/screenshot_ffi.h"
#include "rust/string_services.h"

/** Type of requested screenshot */
enum ScreenshotType : uint8_t {
	SC_VIEWPORT,    ///< Screenshot of viewport.
	SC_CRASHLOG,    ///< Raw screenshot from blitter buffer.
	SC_ZOOMEDIN,    ///< Fully zoomed in screenshot of the visible area.
	SC_DEFAULTZOOM, ///< Zoomed to default zoom level screenshot of the visible area.
	SC_WORLD,       ///< World screenshot.
	SC_HEIGHTMAP,   ///< Heightmap of the world.
	SC_MINIMAP,     ///< Minimap screenshot.
};

inline void MakeScreenshotWithConfirm(ScreenshotType t) { openttd_rust_make_screenshot_with_confirm(t); }
inline bool MakeScreenshot(ScreenshotType t, std::string_view name, uint32_t width = 0, uint32_t height = 0) { return openttd_rust_make_screenshot(t, RustByteSpan(name), width, height) != 0; }

extern "C" RustVector<uint8_t> _screenshot_format_name; ///< Extension of the current screenshot format: Rust's static (screenshot.rs).

#endif /* SCREENSHOT_H */
