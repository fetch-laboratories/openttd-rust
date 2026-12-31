/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file opengl_ffi.h Rust's OpenGL back-end (opengl.rs), which opengl.h gives the video drivers. */
#ifndef RUST_OPENGL_FFI_H
#define RUST_OPENGL_FFI_H
#include "byte_span_ffi.h"
#include "../core/geometry_type.hpp"
#include "../gfx_type.h"
typedef void (*OGLProc)();
typedef OGLProc (*GetOGLProcAddressProc)(const char *proc) noexcept;
extern "C" {
/** An error message that lives for the process, or a null pointer on success. */
OpenTTDByteSpan openttd_rust_opengl_create(GetOGLProcAddressProc get_proc, uint32_t width, uint32_t height);
void openttd_rust_opengl_destroy();
void openttd_rust_opengl_draw_mouse_cursor();
void *openttd_rust_opengl_get_anim_buffer();
/** Give join the target with the renderer and the version, which live during the call. */
void openttd_rust_opengl_get_driver_name(void *target, void (*join)(void *target, OpenTTDByteSpan renderer, OpenTTDByteSpan version) noexcept);
void *openttd_rust_opengl_get_video_buffer();
uint8_t openttd_rust_opengl_has_string_in_extension_list(OpenTTDByteSpan string, OpenTTDByteSpan substring);
void openttd_rust_opengl_paint();
void openttd_rust_opengl_populate_cursor_cache();
void openttd_rust_opengl_release_anim_buffer(const Rect *update_rect);
void openttd_rust_opengl_release_video_buffer(const Rect *update_rect);
uint8_t openttd_rust_opengl_resize(int32_t w, int32_t h, uint8_t force);
void openttd_rust_opengl_update_palette(const Colour *pal, uint32_t first, uint32_t length);
}
#endif /* RUST_OPENGL_FFI_H */
