/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file opengl.h The OpenGL back-end of Rust (opengl.rs), for the video drivers. */

#ifndef VIDEO_OPENGL_H
#define VIDEO_OPENGL_H

#include "../core/format.hpp"
#include "../gfx_type.h"
#include "../rust/opengl_ffi.h"

/** Whether a list of space delimited elements has this one. */
inline bool HasStringInExtensionList(std::string_view string, std::string_view substring) { return openttd_rust_opengl_has_string_in_extension_list(RustByteSpan(string), RustByteSpan(substring)) != 0; }

/** Platform-independent back-end class for OpenGL video drivers. Rust owns the one instance. */
class OpenGLBackend {
public:
	static OpenGLBackend *Get()
	{
		static OpenGLBackend instance;
		return &instance;
	}
	static std::optional<std::string_view> Create(GetOGLProcAddressProc get_proc, const Dimension &screen_res)
	{
		OpenTTDByteSpan error = openttd_rust_opengl_create(get_proc, screen_res.width, screen_res.height);
		if (error.data == nullptr) return std::nullopt;
		return RustByteSpanView(error);
	}
	static void Destroy() { openttd_rust_opengl_destroy(); }

	std::string GetDriverName()
	{
		std::string name;
		openttd_rust_opengl_get_driver_name(&name, [](void *target, OpenTTDByteSpan renderer, OpenTTDByteSpan version) noexcept {
			*static_cast<std::string *>(target) = fmt::format("{}, {}", RustByteSpanView(renderer), RustByteSpanView(version));
		});
		return name;
	}

	void UpdatePalette(const Colour *pal, uint first, uint length) { openttd_rust_opengl_update_palette(pal, first, length); }
	bool Resize(int w, int h, bool force = false) { return openttd_rust_opengl_resize(w, h, force) != 0; }
	void Paint() { openttd_rust_opengl_paint(); }

	void DrawMouseCursor() { openttd_rust_opengl_draw_mouse_cursor(); }
	void PopulateCursorCache() { openttd_rust_opengl_populate_cursor_cache(); }

	void *GetVideoBuffer() { return openttd_rust_opengl_get_video_buffer(); }
	uint8_t *GetAnimBuffer() { return static_cast<uint8_t *>(openttd_rust_opengl_get_anim_buffer()); }
	void ReleaseVideoBuffer(const Rect &update_rect) { openttd_rust_opengl_release_video_buffer(&update_rect); }
	void ReleaseAnimBuffer(const Rect &update_rect) { openttd_rust_opengl_release_anim_buffer(&update_rect); }
};

#endif /* VIDEO_OPENGL_H */
