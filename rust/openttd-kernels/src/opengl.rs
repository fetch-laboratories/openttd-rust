/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The platform-independent back-end of the `OpenGL` video drivers (`video/opengl.cpp`).
//!
//! The feature `opengl` builds this module for the game, and `CMake` sets it where it finds the
//! library. The module links nothing: the driver's callback finds each function.
//!
//! Contract: the main thread alone creates, uses and destroys the back-end, while the driver's
//! context is current on it ([`gl`]). [`clear_cursor_cache`] is the exception; it can run on the
//! game thread, and only stores a flag. [`populate_cursor_cache`] holds the game-state mutex, as
//! the driver's calls that change the size of the screen do. Painting does not: it reads what
//! [`populate_cursor_cache`] copied, `_screen`, and stores `_cur_dpi`, which the main thread alone
//! uses ([`crate::gfx_func`]).

#[cfg(any(
    test,
    all(
        not(openttd_dedicated),
        any(
            all(feature = "sdl2", feature = "opengl"),
            all(windows, any(feature = "opengl", test))
        )
    )
))]
mod gl;
#[cfg(test)]
mod tests;

#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::alloc_type::ReusableBuffer;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::bitmath_func::gb;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::blitter::current_blitter;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::debug::level;
#[cfg(any(
    test,
    all(
        not(openttd_dedicated),
        any(
            all(feature = "sdl2", feature = "opengl"),
            all(windows, any(feature = "opengl", test))
        )
    )
))]
use crate::debug::{Bytes, debug};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::game_state::GameState;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::geometry_func::is_empty_rect;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::geometry_type::{Dimension, Point, Rect};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::gfx_func::cursor::{cursor, cursor_sprites};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::gfx_func::screen::opengl::set_screen_size;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::gfx_func::screen::{draw_to_screen, gui_zoom, screen_pitch, screen_size};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::gfx_type::{Colour, CursorSprite, PaletteID, SpriteID, SpriteType};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::lrucache::LRUCache;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::math::align;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::raw_field::read_field;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::services_assert::{native_assert, not_reached};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::spritecache::{get_non_sprite, get_raw_sprite};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::spritecache_type::Sprite as CachedSprite;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::spriteloader::{
    CommonPixel, Sprite, SpriteAllocator, SpriteCollection, SpriteComponent, SpriteComponents,
    SpriteEncoder,
};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::sprites::{PAL_NONE, PALETTE_CRASH, PALETTE_WIDTH};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::table::opengl_shader::{
    FRAG_SHADER_DIRECT, FRAG_SHADER_DIRECT_150, FRAG_SHADER_PALETTE, FRAG_SHADER_PALETTE_150,
    FRAG_SHADER_RGB_MASK_BLEND, FRAG_SHADER_RGB_MASK_BLEND_150, FRAG_SHADER_SPRITE_BLEND,
    FRAG_SHADER_SPRITE_BLEND_150, VERTEX_SHADER_SPRITE, VERTEX_SHADER_SPRITE_150,
};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::zoom_func::{scale_by_zoom, un_scale_by_zoom, un_scale_by_zoom_lower};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::zoom_type::ZoomLevel;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use gl::{
    GL_ARRAY_BUFFER, GL_BLEND, GL_CLAMP_TO_EDGE, GL_CLIENT_STORAGE_BIT, GL_COLOR_BUFFER_BIT,
    GL_COMPILE_STATUS, GL_DEPTH_TEST, GL_DYNAMIC_DRAW, GL_FRAGMENT_SHADER, GL_INFO_LOG_LENGTH,
    GL_LINK_STATUS, GL_MAP_COHERENT_BIT, GL_MAP_PERSISTENT_BIT, GL_MAP_READ_BIT, GL_MAP_WRITE_BIT,
    GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS, GL_MAX_TEXTURE_SIZE, GL_NEAREST,
    GL_NEAREST_MIPMAP_NEAREST, GL_NO_ERROR, GL_ONE_MINUS_SRC_ALPHA, GL_PIXEL_UNPACK_BUFFER,
    GL_READ_WRITE, GL_RENDERER, GL_SHADING_LANGUAGE_VERSION, GL_SRC_ALPHA, GL_STATIC_DRAW,
    GL_SYNC_FLUSH_COMMANDS_BIT, GL_SYNC_GPU_COMMANDS_COMPLETE, GL_TEXTURE_1D, GL_TEXTURE_2D,
    GL_TEXTURE_MAG_FILTER, GL_TEXTURE_MAX_LEVEL, GL_TEXTURE_MIN_FILTER, GL_TEXTURE_WRAP_S,
    GL_TEXTURE_WRAP_T, GL_TEXTURE0, GL_TEXTURE1, GL_TEXTURE2, GL_TRIANGLE_STRIP, GL_TRUE,
    GL_UNPACK_ROW_LENGTH, GL_VENDOR, GL_VERSION, GL_VERTEX_SHADER, GLbitfield, GLenum, GLint,
    GLsizei, GLsync, GLuint, GetOGLProcAddressProc, PixelFormat, active_texture, attach_shader,
    bind_basic_info_procs, bind_basic_opengl_procs, bind_buffer, bind_frag_data_location,
    bind_persistent_buffer_extensions, bind_shader_extensions, bind_texture,
    bind_texture_extensions, bind_vba_extension, bind_vbo_extension, bind_vertex_array, blend_func,
    buffer_data, buffer_data_empty, buffer_storage, buffer_sub_data, clear, clear_buffer_sub_data,
    clear_color, client_wait_sync, compile_shader, create_program, create_shader, delete_buffer,
    delete_program, delete_shader, delete_sync, delete_textures, delete_vertex_array, disable,
    draw_arrays, enable, enable_vertex_attrib_array, fence_sync, gen_buffer, gen_textures,
    gen_vertex_array, get_attrib_location, get_error, get_integer, get_program_info_log,
    get_program_integer, get_shader_info_log, get_shader_integer, get_uniform_location,
    is_opengl_extension_supported, link_program, map_buffer, map_buffer_range, pixel_storei,
    set_get_proc_address, set_opengl_version, setup_debug_output, shader_source, tex_image_1d,
    tex_image_2d, tex_parameteri, tex_sub_image_1d, tex_sub_image_2d, uniform1f, uniform1i,
    uniform2f, uniform4f, unmap_buffer, use_program, vertex_attrib_pointer, viewport,
    with_gl_strings,
};
#[cfg(any(
    test,
    all(
        not(openttd_dedicated),
        any(
            all(feature = "sdl2", feature = "opengl"),
            all(windows, any(feature = "opengl", test))
        )
    )
))]
use gl::{is_opengl_version_at_least, procs};
#[cfg(any(
    test,
    all(
        not(openttd_dedicated),
        any(
            all(feature = "sdl2", feature = "opengl"),
            all(windows, any(feature = "opengl", test))
        )
    )
))]
use openttd_core::string_consumer::StringConsumer;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use std::cell::RefCell;
#[cfg(any(
    test,
    all(
        not(openttd_dedicated),
        any(
            all(feature = "sdl2", feature = "opengl"),
            all(windows, any(feature = "opengl", test))
        )
    )
))]
use std::convert::Infallible;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use std::ffi::{CStr, c_void};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// `Simple2DVertex`: a simple 2D vertex with just position and texture.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[repr(C)]
#[derive(Clone, Copy)]
struct Simple2DVertex {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
}

/// `MAX_CACHED_CURSORS`: maximum number of cursor sprites to cache.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
const MAX_CACHED_CURSORS: usize = 48;

/// `(PaletteID)-1`: no remap palette is uploaded.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
const NO_SPRITE_PAL: PaletteID = PaletteID::MAX;

/// The access of a buffer that stays mapped.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
const PERSISTENT_ACCESS: GLbitfield =
    GL_MAP_READ_BIT | GL_MAP_WRITE_BIT | GL_MAP_PERSISTENT_BIT | GL_MAP_COHERENT_BIT;

/// The texture unit of the palette of a sprite, `GL_TEXTURE0 + 3`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
const PAL_TEXTURE_UNIT: GLenum = GL_TEXTURE0 + 3;

/// `OpenGLBackend::clear_cursor_cache`: a clear of the cursor cache is pending.
static CLEAR_CURSOR_CACHE: AtomicBool = AtomicBool::new(false);

/// `OpenGLBackend`: platform-independent back-end class for `OpenGL` video drivers.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
struct OpenGLBackend {
    /// Persistent pixel buffer mapping supported.
    persistent_mapping_supported: bool,
    /// Sync object for the persistently mapped video buffer.
    sync_vid_mapping: GLsync,
    /// Sync object for the persistently mapped animation buffer.
    sync_anim_mapping: GLsync,

    /// Pointer to the mapped video buffer.
    vid_buffer: *mut c_void,
    /// Pixel buffer object storing the memory used for the video driver to draw to.
    vid_pbo: GLuint,
    /// Texture handle for the video buffer texture.
    vid_texture: GLuint,
    /// Shader program for rendering a RGBA video buffer.
    vid_program: GLuint,
    /// Shader program for rendering a paletted video buffer.
    pal_program: GLuint,
    /// Vertex array object storing the rendering state for the fullscreen quad.
    vao_quad: GLuint,
    /// Vertex buffer with a fullscreen quad.
    vbo_quad: GLuint,
    /// Palette lookup texture.
    pal_texture: GLuint,

    /// Pointer to the mapped animation buffer.
    anim_buffer: *mut c_void,
    /// Pixel buffer object storing the memory used for the animation buffer.
    anim_pbo: GLuint,
    /// Texture handle for the animation buffer texture.
    anim_texture: GLuint,

    /// Shader program for blending and rendering a RGBA + remap texture.
    remap_program: GLuint,
    /// Uniform location for sprite parameters.
    remap_sprite_loc: GLint,
    /// Uniform location for screen size.
    remap_screen_loc: GLint,
    /// Uniform location for sprite zoom.
    remap_zoom_loc: GLint,
    /// Uniform location for RGB mode flag.
    remap_rgb_loc: GLint,

    /// Shader program for blending and rendering a sprite to the video buffer.
    sprite_program: GLuint,
    /// Uniform location for sprite parameters.
    sprite_sprite_loc: GLint,
    /// Uniform location for screen size.
    sprite_screen_loc: GLint,
    /// Uniform location for sprite zoom.
    sprite_zoom_loc: GLint,
    /// Uniform location for RGB mode flag.
    sprite_rgb_loc: GLint,
    /// Uniform location for crash remap mode flag.
    sprite_crash_loc: GLint,

    /// Cache of encoded cursor sprites.
    cursor_cache: LRUCache<SpriteID, OpenGLSprite>,
    /// Last uploaded remap palette.
    last_sprite_pal: PaletteID,

    /// Cursor position
    cursor_pos: Point,
    /// Cursor inside this window
    cursor_in_window: bool,
    /// Sprites comprising cursor
    cursor_sprites: Vec<StagedSprite>,
    /// `_gui_zoom`, as it was when the sprites were copied.
    cursor_zoom: ZoomLevel,
}

/// A sprite of the cursor with what drawing it needs.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
struct StagedSprite {
    /// The sprite and its place.
    sprite: CursorSprite,
    /// The colours of its remap palette, if drawing it uploads them.
    remap: Option<[u8; 256]>,
}

/// `OpenGLBackend::instance`: the singleton instance.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
static INSTANCE: GameState<Option<OpenGLBackend>> = GameState::new(None);

/// `OpenGLBackend::Get()`, for `access`, which loads no sprite.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "the one borrow of the module's static")]
fn with_backend<R>(access: impl FnOnce(&mut OpenGLBackend) -> R) -> R {
    // SAFETY: The module's contract; what `access` calls does not come back here.
    let instance = unsafe { &mut *INSTANCE.get() };
    access(
        instance
            .as_mut()
            .expect("the driver creates the back-end before it uses it"),
    )
}

/// `DecodeVersion`: the major and the minor number at the start of a version. "1.30" has the
/// minor number 30.
#[cfg(any(
    test,
    all(
        not(openttd_dedicated),
        any(
            all(feature = "sdl2", feature = "opengl"),
            all(windows, any(feature = "opengl", test))
        )
    )
))]
fn decode_version(ver: &[u8]) -> (u8, u8) {
    let mut consumer = StringConsumer::new(ver);
    let mut number = |after: &[u8]| {
        if !consumer.read_if(after) {
            return 0;
        }
        let Ok(number) = consumer.read_integer_base::<u8, _>(10, |message| {
            debug!(misc, 0, "{}", Bytes(&message));
            Ok::<(), Infallible>(())
        });
        number
    };
    (number(b""), number(b"."))
}

/// `glsl_150` of `InitShaders`: whether the shaders for GLSL 1.50 can be used.
#[cfg(any(
    test,
    all(
        not(openttd_dedicated),
        any(
            all(feature = "sdl2", feature = "opengl"),
            all(windows, any(feature = "opengl", test))
        )
    )
))]
fn has_glsl_150(shading_language_version: &[u8]) -> bool {
    let (glsl_major, glsl_minor) = decode_version(shading_language_version);

    (is_opengl_version_at_least(3, 2) || glsl_major > 1 || (glsl_major == 1 && glsl_minor >= 5))
        && procs::bind_frag_data_location.is_bound()
}

/// `(float)value`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(
    clippy::cast_possible_truncation,
    reason = "`(float)` of an int (opengl.cpp), rounded once as an f64 holds every i32"
)]
fn float(value: i32) -> f32 {
    f64::from(value) as f32
}

/// `log_buf` of `VerifyShader`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
static SHADER_LOG_BUF: GameState<ReusableBuffer<u8>> = GameState::new(ReusableBuffer::new());
/// `log_buf` of `VerifyProgram`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
static PROGRAM_LOG_BUF: GameState<ReusableBuffer<u8>> = GameState::new(ReusableBuffer::new());

/// Output the log of a shader or a program, if there is one.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "borrows the buffer of the log")]
fn output_log(
    log_buf: *mut ReusableBuffer<u8>,
    log_len: GLint,
    valid: bool,
    get_log: impl FnOnce(&mut [u8]),
) {
    if log_len > 0 {
        // SAFETY: The module's contract for its statics; printing the log does not come back here.
        let log_buf = unsafe { &mut *log_buf };
        let log = log_buf.allocate(usize::try_from(log_len).unwrap_or_default());
        get_log(log);
        let log = CStr::from_bytes_until_nul(log).unwrap_or_default();
        // Always print on failure.
        debug!(
            driver,
            if valid { 2 } else { 0 },
            "{}",
            Bytes(log.to_bytes())
        );
    }
}

/// `VerifyShader`: check a shader for compilation errors and log them if necessary. True if the
/// shader is valid.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
fn verify_shader(shader: GLuint) -> bool {
    let valid = get_shader_integer(shader, GL_COMPILE_STATUS) == GL_TRUE;

    /* Output log if there is one. */
    let log_len = get_shader_integer(shader, GL_INFO_LOG_LENGTH);
    output_log(SHADER_LOG_BUF.get(), log_len, valid, |log| {
        get_shader_info_log(shader, log);
    });

    valid
}

/// `VerifyProgram`: check a program for link errors and log them if necessary. True if the
/// program is valid.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
fn verify_program(program: GLuint) -> bool {
    let valid = get_program_integer(program, GL_LINK_STATUS) == GL_TRUE;

    /* Output log if there is one. */
    let log_len = get_program_integer(program, GL_INFO_LOG_LENGTH);
    output_log(PROGRAM_LOG_BUF.get(), log_len, valid, |log| {
        get_program_info_log(program, log);
    });

    valid
}

/// Create and compile a shader, or `None` if it is not valid.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
fn compile(r#type: GLenum, source: &[&CStr]) -> Option<GLuint> {
    let shader = create_shader(r#type);
    shader_source(shader, source);
    compile_shader(shader);
    verify_shader(shader).then_some(shader)
}

/// Create a program of two shaders.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
fn program_of(vert_shader: GLuint, frag_shader: GLuint) -> GLuint {
    let program = create_program();
    attach_shader(program, vert_shader);
    attach_shader(program, frag_shader);
    program
}

/// Set how the bound texture is sampled: its filters, its last level and its edges.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
fn texture_parameters(target: GLenum, min_filter: GLint, max_level: GLint) {
    tex_parameteri(target, GL_TEXTURE_MIN_FILTER, min_filter);
    tex_parameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    tex_parameteri(target, GL_TEXTURE_MAX_LEVEL, max_level);
    tex_parameteri(target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    tex_parameteri(target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
}

/// `ClearPixelBuffer`: clear the bound pixel buffer, of `len` pixels, to a specific value.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "writes a buffer that OpenGL maps")]
fn clear_pixel_buffer<T>(len: usize, data: T)
where
    T: Copy,
{
    let buf: *mut T = map_buffer(GL_PIXEL_UNPACK_BUFFER, GL_READ_WRITE).cast();
    for i in 0..len {
        // SAFETY: `Resize` gave the buffer at least `len` pixels of this type.
        unsafe { buf.add(i).write(data) };
    }
    unmap_buffer(GL_PIXEL_UNPACK_BUFFER);
}

/// Take a new buffer of `size` bytes, that can stay mapped, in place of the one in `pbo`, or give
/// that one the size. It stays bound.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
fn resize_pixel_buffer(persistent_mapping_supported: bool, pbo: &mut GLuint, size: usize) {
    if persistent_mapping_supported {
        delete_buffer(*pbo);
        gen_buffer(pbo);
        bind_buffer(GL_PIXEL_UNPACK_BUFFER, *pbo);
        let flags = PERSISTENT_ACCESS | GL_CLIENT_STORAGE_BIT;
        buffer_storage(GL_PIXEL_UNPACK_BUFFER, size, flags);
    } else {
        bind_buffer(GL_PIXEL_UNPACK_BUFFER, *pbo);
        buffer_data_empty(GL_PIXEL_UNPACK_BUFFER, size, GL_DYNAMIC_DRAW);
    }
}

/// `GLsizeiptr{_screen.pitch} * _screen.height`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
fn screen_pixels() -> isize {
    let (_, height) = screen_size();
    screen_pitch() as isize * height as isize
}

/// Update the part `update_rect` of the bound texture from the bound buffer, whose rows are as
/// long as the screen's.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "passes an offset to OpenGL")]
#[expect(
    clippy::cast_sign_loss,
    reason = "`(size_t)` of an int offset (opengl.cpp)"
)]
fn upload(update_rect: &Rect, format: PixelFormat, pixel_size: i32) {
    let pitch = screen_pitch();
    pixel_storei(GL_UNPACK_ROW_LENGTH, pitch);
    let offset = update_rect.top * pitch * pixel_size + update_rect.left * pixel_size;
    // SAFETY: The driver's rectangle lies on the screen, whose rows of the pitch, the row length
    // that is set, the bound buffer holds from the offset 0 on.
    unsafe {
        tex_sub_image_2d(
            0,
            format,
            (update_rect.left, update_rect.top),
            (
                update_rect.right - update_rect.left,
                update_rect.bottom - update_rect.top,
            ),
            std::ptr::without_provenance(offset as usize),
        );
    };
}

#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
impl OpenGLBackend {
    /// `OpenGLBackend()`: construct `OpenGL` back-end class.
    fn new() -> Self {
        Self {
            persistent_mapping_supported: false,
            sync_vid_mapping: null_mut(),
            sync_anim_mapping: null_mut(),
            vid_buffer: null_mut(),
            vid_pbo: 0,
            vid_texture: 0,
            vid_program: 0,
            pal_program: 0,
            vao_quad: 0,
            vbo_quad: 0,
            pal_texture: 0,
            anim_buffer: null_mut(),
            anim_pbo: 0,
            anim_texture: 0,
            remap_program: 0,
            remap_sprite_loc: 0,
            remap_screen_loc: 0,
            remap_zoom_loc: 0,
            remap_rgb_loc: 0,
            sprite_program: 0,
            sprite_sprite_loc: 0,
            sprite_screen_loc: 0,
            sprite_zoom_loc: 0,
            sprite_rgb_loc: 0,
            sprite_crash_loc: 0,
            cursor_cache: LRUCache::new(MAX_CACHED_CURSORS),
            last_sprite_pal: NO_SPRITE_PAL,
            cursor_pos: Point { x: 0, y: 0 },
            cursor_in_window: false,
            cursor_sprites: Vec::new(),
            cursor_zoom: ZoomLevel::Min,
        }
    }

    /// `Init`: check for the needed `OpenGL` functionality and allocate all resources.
    /// `screen_res` is the current display resolution. An error string, or nothing if successful.
    fn init(&mut self, screen_res: Dimension) -> Result<(), &'static str> {
        if !bind_basic_info_procs() {
            return Err("OpenGL not supported");
        }

        /* Always query the supported OpenGL version as the current context might have changed. */
        let version = with_gl_strings(
            [GL_VERSION, GL_VENDOR, GL_RENDERER],
            |[ver, vend, renderer]| {
                let (Some(ver), Some(vend), Some(renderer)) = (ver, vend, renderer) else {
                    return Err("OpenGL not supported");
                };

                debug!(
                    driver,
                    1,
                    "OpenGL driver: {} - {} ({})",
                    Bytes(vend),
                    Bytes(renderer),
                    Bytes(ver)
                );

                /* Don't use MESA software rendering backends as they are slower than
                 * just using a non-OpenGL video driver. */
                if renderer.starts_with(b"llvmpipe") || renderer.starts_with(b"softpipe") {
                    return Err("Software renderer detected, not using OpenGL");
                }

                Ok(decode_version(ver))
            },
        )?;

        set_opengl_version(version);

        /* Old drivers on Windows (especially if made by Intel) seem to be
         * unstable, so cull the oldest stuff here.  */
        if cfg!(windows) && !is_opengl_version_at_least(3, 2) {
            return Err("Need at least OpenGL version 3.2 on Windows");
        }

        if !bind_basic_opengl_procs() {
            return Err("Failed to bind basic OpenGL functions.");
        }

        setup_debug_output();

        Self::check_extensions()?;

        self.persistent_mapping_supported = is_opengl_version_at_least(3, 0)
            && (is_opengl_version_at_least(4, 4)
                || is_opengl_extension_supported("GL_ARB_buffer_storage"));
        self.persistent_mapping_supported = self.persistent_mapping_supported
            && (is_opengl_version_at_least(3, 2) || is_opengl_extension_supported("GL_ARB_sync"));

        if self.persistent_mapping_supported && !bind_persistent_buffer_extensions() {
            debug!(
                driver,
                1,
                "OpenGL claims to support persistent buffer mapping but doesn't export all functions, not using persistent mapping."
            );
            self.persistent_mapping_supported = false;
        }
        if self.persistent_mapping_supported {
            debug!(driver, 3, "OpenGL: Using persistent buffer mapping");
        }

        /* Check maximum texture size against screen resolution. */
        let max_tex_size = get_integer(GL_MAX_TEXTURE_SIZE);
        if screen_res.width.max(screen_res.height) > max_tex_size.cast_unsigned() {
            return Err("Max supported texture size is too small");
        }

        /* Check available texture units. */
        let max_tex_units = get_integer(GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS);
        if max_tex_units < 4 {
            return Err("Not enough simultaneous textures supported");
        }

        if level(|levels| levels.driver) >= 2 {
            with_gl_strings([GL_SHADING_LANGUAGE_VERSION], |[ver]| {
                debug!(
                    driver,
                    2,
                    "OpenGL shading language version: {}, texture units = {max_tex_units}",
                    Bytes(ver.unwrap_or(b"Unknown version"))
                );
            });
        }

        if !self.init_shaders() {
            return Err("Failed to initialize shaders");
        }

        self.create_textures()?;
        self.bind_uniforms();
        self.create_buffers()?;

        /* Create resources for sprite rendering. */
        if !OpenGLSprite::create() {
            return Err("Failed to create sprite rendering resources");
        }

        prepare_context();
        get_error(); // Clear errors.

        Ok(())
    }

    /// The part of `Init` that checks the version and the extensions and binds what they have.
    fn check_extensions() -> Result<(), &'static str> {
        /* OpenGL 1.3 is the absolute minimum. */
        if !is_opengl_version_at_least(1, 3) {
            return Err("OpenGL version >= 1.3 required");
        }
        /* Check for non-power-of-two texture support. */
        if !is_opengl_version_at_least(2, 0)
            && !is_opengl_extension_supported("GL_ARB_texture_non_power_of_two")
        {
            return Err("Non-power-of-two textures not supported");
        }
        /* Check for single element texture formats. */
        if !is_opengl_version_at_least(3, 0) && !is_opengl_extension_supported("GL_ARB_texture_rg")
        {
            return Err("Single element texture formats not supported");
        }
        if !bind_texture_extensions() {
            return Err("Failed to bind texture extension functions");
        }
        /* Check for vertex buffer objects. */
        if !is_opengl_version_at_least(1, 5)
            && !is_opengl_extension_supported("ARB_vertex_buffer_object")
        {
            return Err("Vertex buffer objects not supported");
        }
        if !bind_vbo_extension() {
            return Err("Failed to bind VBO extension functions");
        }
        /* Check for pixel buffer objects. */
        if !is_opengl_version_at_least(2, 1)
            && !is_opengl_extension_supported("GL_ARB_pixel_buffer_object")
        {
            return Err("Pixel buffer objects not supported");
        }
        /* Check for vertex array objects. */
        if !is_opengl_version_at_least(3, 0)
            && (!is_opengl_extension_supported("GL_ARB_vertex_array_object")
                || !is_opengl_extension_supported("GL_APPLE_vertex_array_object"))
        {
            return Err("Vertex array objects not supported");
        }
        if !bind_vba_extension() {
            return Err("Failed to bind VBA extension functions");
        }
        /* Check for shader objects. */
        if !is_opengl_version_at_least(2, 0)
            && (!is_opengl_extension_supported("GL_ARB_shader_objects")
                || !is_opengl_extension_supported("GL_ARB_fragment_shader")
                || !is_opengl_extension_supported("GL_ARB_vertex_shader"))
        {
            return Err("No shader support");
        }
        if !bind_shader_extensions() {
            return Err("Failed to bind shader extension functions");
        }
        if is_opengl_version_at_least(3, 2) && !procs::bind_frag_data_location.is_bound() {
            return Err(
                "OpenGL claims to support version 3.2 but doesn't have glBindFragDataLocation",
            );
        }
        Ok(())
    }

    /// The part of `Init` that makes the textures of the buffers and of the palette.
    #[expect(unsafe_code, reason = "calls OpenGL")]
    fn create_textures(&mut self) -> Result<(), &'static str> {
        /* Setup video buffer texture. */
        gen_textures(std::slice::from_mut(&mut self.vid_texture));
        bind_texture(GL_TEXTURE_2D, self.vid_texture);
        texture_parameters(GL_TEXTURE_2D, GL_NEAREST, 0);
        bind_texture(GL_TEXTURE_2D, 0);
        if get_error() != GL_NO_ERROR {
            return Err("Can't generate video buffer texture");
        }

        /* Setup video buffer texture. */
        gen_textures(std::slice::from_mut(&mut self.anim_texture));
        bind_texture(GL_TEXTURE_2D, self.anim_texture);
        texture_parameters(GL_TEXTURE_2D, GL_NEAREST, 0);
        bind_texture(GL_TEXTURE_2D, 0);
        if get_error() != GL_NO_ERROR {
            return Err("Can't generate animation buffer texture");
        }

        /* Setup palette texture. */
        gen_textures(std::slice::from_mut(&mut self.pal_texture));
        bind_texture(GL_TEXTURE_1D, self.pal_texture);
        texture_parameters(GL_TEXTURE_1D, GL_NEAREST, 0);
        // SAFETY: Without pixels; no buffer is bound yet.
        unsafe { tex_image_1d(PixelFormat::COLOUR, 256, null()) };
        bind_texture(GL_TEXTURE_1D, 0);
        if get_error() != GL_NO_ERROR {
            return Err("Can't generate palette lookup texture");
        }
        Ok(())
    }

    /// The part of `Init` that finds the uniforms of the programs and sets the constant ones.
    fn bind_uniforms(&mut self) {
        /* Bind uniforms in rendering shader program, and in palette rendering shader program. */
        for program in [self.vid_program, self.pal_program] {
            let tex_location = get_uniform_location(program, c"colour_tex");
            let palette_location = get_uniform_location(program, c"palette");
            let sprite_location = get_uniform_location(program, c"sprite");
            let screen_location = get_uniform_location(program, c"screen");
            use_program(program);
            uniform1i(tex_location, 0); // Texture unit 0.
            uniform1i(palette_location, 1); // Texture unit 1.

            /* Values that result in no transform. */
            uniform4f(sprite_location, 0.0, 0.0, 1.0, 1.0);
            uniform2f(screen_location, 1.0, 1.0);
        }

        /* Bind uniforms in remap shader program. */
        let tex_location = get_uniform_location(self.remap_program, c"colour_tex");
        let palette_location = get_uniform_location(self.remap_program, c"palette");
        let remap_location = get_uniform_location(self.remap_program, c"remap_tex");
        self.remap_sprite_loc = get_uniform_location(self.remap_program, c"sprite");
        self.remap_screen_loc = get_uniform_location(self.remap_program, c"screen");
        self.remap_zoom_loc = get_uniform_location(self.remap_program, c"zoom");
        self.remap_rgb_loc = get_uniform_location(self.remap_program, c"rgb");
        use_program(self.remap_program);
        uniform1i(tex_location, 0); // Texture unit 0.
        uniform1i(palette_location, 1); // Texture unit 1.
        uniform1i(remap_location, 2); // Texture unit 2.

        /* Bind uniforms in sprite shader program. */
        let tex_location = get_uniform_location(self.sprite_program, c"colour_tex");
        let palette_location = get_uniform_location(self.sprite_program, c"palette");
        let remap_location = get_uniform_location(self.sprite_program, c"remap_tex");
        let pal_location = get_uniform_location(self.sprite_program, c"pal");
        self.sprite_sprite_loc = get_uniform_location(self.sprite_program, c"sprite");
        self.sprite_screen_loc = get_uniform_location(self.sprite_program, c"screen");
        self.sprite_zoom_loc = get_uniform_location(self.sprite_program, c"zoom");
        self.sprite_rgb_loc = get_uniform_location(self.sprite_program, c"rgb");
        self.sprite_crash_loc = get_uniform_location(self.sprite_program, c"crash");
        use_program(self.sprite_program);
        uniform1i(tex_location, 0); // Texture unit 0.
        uniform1i(palette_location, 1); // Texture unit 1.
        uniform1i(remap_location, 2); // Texture unit 2.
        uniform1i(pal_location, 3); // Texture unit 3.
        get_error(); // Clear errors.
    }

    /// The part of `Init` that makes the pixel buffers and the full-screen quad.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "`sizeof(Simple2DVertex)` as a GLsizei (opengl.cpp)"
    )]
    fn create_buffers(&mut self) -> Result<(), &'static str> {
        /* Prime vertex buffer with a full-screen quad and store
         * the corresponding state in a vertex array object. */
        const fn vertex(x: f32, y: f32, u: f32, v: f32) -> Simple2DVertex {
            Simple2DVertex { x, y, u, v }
        }
        static VERT_ARRAY: [Simple2DVertex; 4] = [
            //      x    y    u    v
            vertex(1.0, -1.0, 1.0, 1.0),
            vertex(1.0, 1.0, 1.0, 0.0),
            vertex(-1.0, -1.0, 0.0, 1.0),
            vertex(-1.0, 1.0, 0.0, 0.0),
        ];
        const STRIDE: GLsizei = size_of::<Simple2DVertex>() as GLsizei;

        /* Create pixel buffer object as video buffer storage. */
        gen_buffer(&mut self.vid_pbo);
        bind_buffer(GL_PIXEL_UNPACK_BUFFER, self.vid_pbo);
        gen_buffer(&mut self.anim_pbo);
        bind_buffer(GL_PIXEL_UNPACK_BUFFER, self.anim_pbo);
        if get_error() != GL_NO_ERROR {
            return Err("Can't allocate pixel buffer for video buffer");
        }

        /* Create VAO. */
        gen_vertex_array(&mut self.vao_quad);
        bind_vertex_array(self.vao_quad);

        /* Create and fill VBO. */
        gen_buffer(&mut self.vbo_quad);
        bind_buffer(GL_ARRAY_BUFFER, self.vbo_quad);
        buffer_data(GL_ARRAY_BUFFER, &VERT_ARRAY, GL_STATIC_DRAW);
        if get_error() != GL_NO_ERROR {
            return Err("Can't generate VBO for fullscreen quad");
        }

        /* Set vertex state. */
        let loc_position = get_attrib_location(self.vid_program, c"position");
        let colour_position = get_attrib_location(self.vid_program, c"colour_uv");
        enable_vertex_attrib_array(loc_position);
        enable_vertex_attrib_array(colour_position);
        let (x, u) = (
            std::mem::offset_of!(Simple2DVertex, x),
            std::mem::offset_of!(Simple2DVertex, u),
        );
        vertex_attrib_pointer(loc_position, 2, STRIDE, x);
        vertex_attrib_pointer(colour_position, 2, STRIDE, u);
        bind_vertex_array(0);
        Ok(())
    }

    /// `InitShaders`: create all needed shader programs. True if successful, false otherwise.
    fn init_shaders(&mut self) -> bool {
        self.create_programs().is_some()
    }

    /// The body of `InitShaders`; `None` stands for false.
    fn create_programs(&mut self) -> Option<()> {
        let glsl_150 =
            with_gl_strings([GL_SHADING_LANGUAGE_VERSION], |[ver]| ver.map(has_glsl_150))?;
        let choose = |for_150, other| if glsl_150 { for_150 } else { other };

        /* Create vertex shader. */
        let vert_shader = compile(
            GL_VERTEX_SHADER,
            choose(VERTEX_SHADER_SPRITE_150, VERTEX_SHADER_SPRITE),
        )?;

        /* Create fragment shader for plain RGBA. */
        let frag_shader_rgb = compile(
            GL_FRAGMENT_SHADER,
            choose(FRAG_SHADER_DIRECT_150, FRAG_SHADER_DIRECT),
        )?;

        /* Create fragment shader for paletted only. */
        let frag_shader_pal = compile(
            GL_FRAGMENT_SHADER,
            choose(FRAG_SHADER_PALETTE_150, FRAG_SHADER_PALETTE),
        )?;

        /* Sprite remap fragment shader. */
        let remap_shader = compile(
            GL_FRAGMENT_SHADER,
            choose(FRAG_SHADER_RGB_MASK_BLEND_150, FRAG_SHADER_RGB_MASK_BLEND),
        )?;

        /* Sprite fragment shader. */
        let sprite_shader = compile(
            GL_FRAGMENT_SHADER,
            choose(FRAG_SHADER_SPRITE_BLEND_150, FRAG_SHADER_SPRITE_BLEND),
        )?;

        /* Link shaders to program. */
        self.vid_program = program_of(vert_shader, frag_shader_rgb);
        self.pal_program = program_of(vert_shader, frag_shader_pal);
        self.remap_program = program_of(vert_shader, remap_shader);
        self.sprite_program = program_of(vert_shader, sprite_shader);
        let programs = [
            self.vid_program,
            self.pal_program,
            self.remap_program,
            self.sprite_program,
        ];

        if glsl_150 {
            /* Bind fragment shader outputs. */
            for program in programs {
                bind_frag_data_location(program, 0, c"colour");
            }
        }

        for program in programs {
            link_program(program);
            if !verify_program(program) {
                return None;
            }
        }

        delete_shader(vert_shader);
        delete_shader(frag_shader_rgb);
        delete_shader(frag_shader_pal);
        delete_shader(remap_shader);
        delete_shader(sprite_shader);

        Some(())
    }

    /// `Resize`: change the size of the drawing window and allocate matching resources. `force`
    /// recreates them even if the size didn't change. False if nothing had to be done, true
    /// otherwise.
    #[expect(unsafe_code, reason = "passes pixels to OpenGL")]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "the original aligns the `int` width and counts pixels in `size_t`"
    )]
    fn resize(&mut self, w: i32, h: i32, force: bool) -> bool {
        if !force && screen_size() == (w, h) {
            return false;
        }

        let bpp = current_blitter().screen_depth();
        let pitch = align(w as usize, 4) as i32;
        let line_pixel_count = pitch as usize * h as usize;

        viewport(0, 0, w, h);

        pixel_storei(GL_UNPACK_ROW_LENGTH, pitch);

        self.vid_buffer = null_mut();
        /* Re-allocate video buffer texture and backing store. */
        let size = line_pixel_count * usize::from(bpp) / 8;
        resize_pixel_buffer(self.persistent_mapping_supported, &mut self.vid_pbo, size);

        if bpp == 32 {
            /* Initialize backing store alpha to opaque for 32bpp modes. */
            let black = Colour::new(0, 0, 0, 0xFF);
            if procs::clear_buffer_sub_data.is_bound() {
                let format = PixelFormat::COLOUR;
                let pixel = black.data().to_ne_bytes();
                // SAFETY: A colour is one pixel of the format.
                unsafe { clear_buffer_sub_data(GL_PIXEL_UNPACK_BUFFER, format, size, &pixel) };
            } else {
                clear_pixel_buffer(line_pixel_count, black.data());
            }
        } else if bpp == 8 {
            Self::clear_byte_buffer(line_pixel_count);
        }

        active_texture(GL_TEXTURE0);
        bind_texture(GL_TEXTURE_2D, self.vid_texture);
        let format = if bpp == 8 {
            PixelFormat::BYTE
        } else {
            PixelFormat::COLOUR
        };
        // SAFETY: The offset 0 in the video buffer, which is bound and has `h` rows of the pitch,
        // the row length that is set.
        unsafe { tex_image_2d(0, format, (w, h), null()) };
        bind_buffer(GL_PIXEL_UNPACK_BUFFER, 0);

        /* Does this blitter need a separate animation buffer? */
        if current_blitter().needs_animation_buffer() {
            self.anim_buffer = null_mut();
            let persistent = self.persistent_mapping_supported;
            resize_pixel_buffer(persistent, &mut self.anim_pbo, line_pixel_count);

            /* Initialize buffer as 0 == no remap. */
            Self::clear_byte_buffer(line_pixel_count);

            bind_texture(GL_TEXTURE_2D, self.anim_texture);
            // SAFETY: Likewise in the animation buffer.
            unsafe { tex_image_2d(0, PixelFormat::BYTE, (w, h), null()) };
            bind_buffer(GL_PIXEL_UNPACK_BUFFER, 0);
        } else {
            if !self.anim_buffer.is_null() {
                bind_buffer(GL_PIXEL_UNPACK_BUFFER, self.anim_pbo);
                unmap_buffer(GL_PIXEL_UNPACK_BUFFER);
                bind_buffer(GL_PIXEL_UNPACK_BUFFER, 0);
                self.anim_buffer = null_mut();
            }

            /* Allocate dummy texture that always reads as 0 == no remap. */
            let dummy = 0_u32;
            pixel_storei(GL_UNPACK_ROW_LENGTH, 0);
            bind_texture(GL_TEXTURE_2D, self.anim_texture);
            // SAFETY: One pixel, in a row of 4 bytes; no buffer is bound.
            unsafe {
                let dummy = (&raw const dummy).cast();
                tex_image_2d(0, PixelFormat::BYTE, (1, 1), dummy);
            };
        }

        bind_texture(GL_TEXTURE_2D, 0);

        /* Set new viewport. */
        set_screen_size(w, h, pitch);

        /* Update screen size in remap shader program. */
        use_program(self.remap_program);
        uniform2f(self.remap_screen_loc, float(w), float(h));

        clear(GL_COLOR_BUFFER_BIT);

        true
    }

    /// Clear the bound pixel buffer, of one byte for a pixel, to 0.
    #[expect(unsafe_code, reason = "passes a pixel to OpenGL")]
    fn clear_byte_buffer(line_pixel_count: usize) {
        if procs::clear_buffer_sub_data.is_bound() {
            let format = PixelFormat::BYTE;
            // SAFETY: A byte is one pixel of the format.
            unsafe {
                clear_buffer_sub_data(GL_PIXEL_UNPACK_BUFFER, format, line_pixel_count, &[0]);
            };
        } else {
            clear_pixel_buffer(line_pixel_count, 0_u8);
        }
    }

    /// `UpdatePalette`: update the stored palette with `colours`, from the entry `first` on.
    #[expect(unsafe_code, reason = "passes the colours to OpenGL")]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "a GLsizei takes a uint (opengl.cpp)"
    )]
    fn update_palette(&self, colours: &[Colour], first: u32) {
        native_assert!(first as usize + colours.len() <= 256);

        pixel_storei(GL_UNPACK_ROW_LENGTH, 0);
        bind_buffer(GL_PIXEL_UNPACK_BUFFER, 0);
        active_texture(GL_TEXTURE1);
        bind_texture(GL_TEXTURE_1D, self.pal_texture);
        // SAFETY: One row of as many pixels as there are colours; no buffer is bound.
        unsafe {
            tex_sub_image_1d(
                PixelFormat::COLOUR,
                first as GLint,
                colours.len() as GLsizei,
                colours.as_ptr().cast(),
            );
        };
    }

    /// `Paint`: render video buffer to the screen.
    fn paint(&self) {
        clear(GL_COLOR_BUFFER_BIT);

        disable(GL_BLEND);

        /* Blit video buffer to screen. */
        active_texture(GL_TEXTURE0);
        bind_texture(GL_TEXTURE_2D, self.vid_texture);
        active_texture(GL_TEXTURE1);
        bind_texture(GL_TEXTURE_1D, self.pal_texture);
        /* Is the blitter relying on a separate animation buffer? */
        if current_blitter().needs_animation_buffer() {
            active_texture(GL_TEXTURE2);
            bind_texture(GL_TEXTURE_2D, self.anim_texture);
            use_program(self.remap_program);
            uniform4f(self.remap_sprite_loc, 0.0, 0.0, 1.0, 1.0);
            uniform2f(self.remap_screen_loc, 1.0, 1.0);
            uniform1f(self.remap_zoom_loc, 0.0);
            uniform1i(self.remap_rgb_loc, 1);
        } else {
            use_program(if current_blitter().screen_depth() == 8 {
                self.pal_program
            } else {
                self.vid_program
            });
        }
        bind_vertex_array(self.vao_quad);
        draw_arrays(GL_TRIANGLE_STRIP, 0, 4);

        enable(GL_BLEND);
    }

    /// `DrawMouseCursor`: draw mouse cursor on screen.
    fn draw_mouse_cursor(&mut self) {
        if !self.cursor_in_window {
            return;
        }

        /* Draw cursor on screen */
        draw_to_screen();
        for index in 0..self.cursor_sprites.len() {
            let cs = self.cursor_sprites[index].sprite;
            /* Sprites are cached by PopulateCursorCache(). */
            let Some(spr) = self.cursor_cache.get(&cs.image.sprite) else {
                continue;
            };

            let zoom = self.cursor_zoom;
            let x = un_scale_by_zoom(spr.x_offs.into(), zoom);
            let y = un_scale_by_zoom(spr.y_offs.into(), zoom);
            let image = CursorImage {
                rgb: spr.bind_textures(),
                dim: spr.get_size(zoom),
                pal: cs.image.pal,
                x: self.cursor_pos.x.wrapping_add(cs.pos.x).wrapping_add(x),
                y: self.cursor_pos.y.wrapping_add(cs.pos.y).wrapping_add(y),
            };
            self.render_ogl_sprite(&image, index);
        }
    }

    /// `RenderOglSprite`: render the sprite `index` of the cursor, whose textures are bound, to the
    /// back buffer.
    #[expect(unsafe_code, reason = "field-sized loads of the module's static")]
    fn render_ogl_sprite(&mut self, image: &CursorImage, index: usize) {
        /* Set textures. */
        active_texture(GL_TEXTURE1);
        bind_texture(GL_TEXTURE_1D, self.pal_texture);

        /* Set palette remap. */
        active_texture(PAL_TEXTURE_UNIT);
        let pal = image.pal;
        if pal == PAL_NONE {
            bind_texture(
                GL_TEXTURE_1D,
                read_field!(SPRITE_RESOURCES.get(), pal_identity),
            );
        } else {
            bind_texture(GL_TEXTURE_1D, read_field!(SPRITE_RESOURCES.get(), pal_tex));
            if pal != self.last_sprite_pal {
                /* Different remap palette in use, update texture. */
                bind_buffer(
                    GL_PIXEL_UNPACK_BUFFER,
                    read_field!(SPRITE_RESOURCES.get(), pal_pbo),
                );
                pixel_storei(GL_UNPACK_ROW_LENGTH, 0);

                let remap = self.cursor_sprites[index]
                    .remap
                    .as_ref()
                    .expect("PopulateCursorCache looked up each palette that this uploads");
                buffer_sub_data(GL_PIXEL_UNPACK_BUFFER, remap);
                tex_sub_image_1d_from_buffer();

                bind_buffer(GL_PIXEL_UNPACK_BUFFER, 0);

                self.last_sprite_pal = pal;
            }
        }

        /* Set up shader program. */
        let (width, height) = screen_size();
        let Dimension {
            width: sprite_width,
            height: sprite_height,
        } = image.dim;
        use_program(self.sprite_program);
        uniform4f(
            self.sprite_sprite_loc,
            float(image.x),
            float(image.y),
            float(sprite_width.cast_signed()),
            float(sprite_height.cast_signed()),
        );
        uniform1f(
            self.sprite_zoom_loc,
            f32::from(self.cursor_zoom.to_underlying()),
        );
        uniform2f(self.sprite_screen_loc, float(width), float(height));
        uniform1i(self.sprite_rgb_loc, image.rgb.into());
        uniform1i(self.sprite_crash_loc, (pal == PALETTE_CRASH).into());

        bind_vertex_array(self.vao_quad);
        draw_arrays(GL_TRIANGLE_STRIP, 0, 4);
    }

    /// `InternalClearCursorCache`: clear all cached cursor sprites.
    fn internal_clear_cursor_cache(&mut self) {
        self.cursor_cache.clear();
    }

    /// `GetVideoBuffer`: get a pointer to the memory for the video driver to draw to.
    fn get_video_buffer(&mut self) -> *mut c_void {
        if !self.sync_vid_mapping.is_null() {
            client_wait_sync(
                self.sync_vid_mapping,
                GL_SYNC_FLUSH_COMMANDS_BIT,
                100_000_000,
            ); // 100ms timeout.
        }

        if !self.persistent_mapping_supported {
            native_assert!(self.vid_buffer.is_null());
            bind_buffer(GL_PIXEL_UNPACK_BUFFER, self.vid_pbo);
            self.vid_buffer = map_buffer(GL_PIXEL_UNPACK_BUFFER, GL_READ_WRITE);
        } else if self.vid_buffer.is_null() {
            bind_buffer(GL_PIXEL_UNPACK_BUFFER, self.vid_pbo);
            let depth = isize::from(current_blitter().screen_depth());
            self.vid_buffer = map_buffer_range(
                GL_PIXEL_UNPACK_BUFFER,
                0,
                screen_pixels() * depth / 8,
                PERSISTENT_ACCESS,
            );
        }

        self.vid_buffer
    }

    /// `GetAnimBuffer`: get a pointer to the memory for the separate animation buffer.
    fn get_anim_buffer(&mut self) -> *mut c_void {
        if self.anim_pbo == 0 {
            return null_mut();
        }

        if !self.sync_anim_mapping.is_null() {
            client_wait_sync(
                self.sync_anim_mapping,
                GL_SYNC_FLUSH_COMMANDS_BIT,
                100_000_000,
            ); // 100ms timeout.
        }

        if !self.persistent_mapping_supported {
            bind_buffer(GL_PIXEL_UNPACK_BUFFER, self.anim_pbo);
            self.anim_buffer = map_buffer(GL_PIXEL_UNPACK_BUFFER, GL_READ_WRITE);
        } else if self.anim_buffer.is_null() {
            bind_buffer(GL_PIXEL_UNPACK_BUFFER, self.anim_pbo);
            self.anim_buffer = map_buffer_range(
                GL_PIXEL_UNPACK_BUFFER,
                0,
                screen_pixels(),
                PERSISTENT_ACCESS,
            );
        }

        self.anim_buffer
    }

    /// `ReleaseVideoBuffer`: update video buffer texture after the video buffer was filled.
    /// `update_rect` is the rectangle encompassing the dirty region of the video buffer.
    fn release_video_buffer(&mut self, update_rect: &Rect) {
        native_assert!(self.vid_pbo != 0);

        bind_buffer(GL_PIXEL_UNPACK_BUFFER, self.vid_pbo);
        if self.persistent_mapping_supported {
            delete_sync(self.sync_vid_mapping);
            self.sync_vid_mapping = null_mut();
        } else {
            unmap_buffer(GL_PIXEL_UNPACK_BUFFER);
            self.vid_buffer = null_mut();
        }

        /* Update changed rect of the video buffer texture. */
        if !is_empty_rect(update_rect) {
            active_texture(GL_TEXTURE0);
            bind_texture(GL_TEXTURE_2D, self.vid_texture);
            if current_blitter().screen_depth() == 8 {
                upload(update_rect, PixelFormat::BYTE, 1);
            } else {
                upload(update_rect, PixelFormat::COLOUR, 4);
            }

            if self.persistent_mapping_supported {
                self.sync_vid_mapping = fence_sync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            }
        }
    }

    /// `ReleaseAnimBuffer`: update animation buffer texture after the animation buffer was
    /// filled. `update_rect` is the rectangle encompassing the dirty region of the animation
    /// buffer.
    fn release_anim_buffer(&mut self, update_rect: &Rect) {
        if self.anim_pbo == 0 {
            return;
        }

        bind_buffer(GL_PIXEL_UNPACK_BUFFER, self.anim_pbo);
        if self.persistent_mapping_supported {
            delete_sync(self.sync_anim_mapping);
            self.sync_anim_mapping = null_mut();
        } else {
            unmap_buffer(GL_PIXEL_UNPACK_BUFFER);
            self.anim_buffer = null_mut();
        }

        /* Update changed rect of the video buffer texture. */
        if update_rect.left != update_rect.right {
            active_texture(GL_TEXTURE0);
            bind_texture(GL_TEXTURE_2D, self.anim_texture);
            upload(update_rect, PixelFormat::BYTE, 1);

            if self.persistent_mapping_supported {
                self.sync_anim_mapping = fence_sync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            }
        }
    }
}

#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
impl Drop for OpenGLBackend {
    /// `~OpenGLBackend`: free allocated resources. `Init` can fail before it bound the functions.
    fn drop(&mut self) {
        if procs::delete_program.is_bound() {
            delete_program(self.remap_program);
            delete_program(self.vid_program);
            delete_program(self.pal_program);
            delete_program(self.sprite_program);
        }
        if procs::delete_vertex_arrays.is_bound() {
            delete_vertex_array(self.vao_quad);
        }
        if procs::delete_buffers.is_bound() {
            delete_buffer(self.vbo_quad);
            delete_buffer(self.vid_pbo);
            delete_buffer(self.anim_pbo);
        }
        if procs::delete_textures.is_bound() {
            self.internal_clear_cursor_cache();
            OpenGLSprite::destroy();

            delete_textures(&[self.vid_texture]);
            delete_textures(&[self.anim_texture]);
            delete_textures(&[self.pal_texture]);
        }
    }
}

/// What [`OpenGLBackend::render_ogl_sprite`] draws.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
struct CursorImage {
    /// Whether the sprite has RGBA data.
    rgb: bool,
    /// The size of the sprite at the zoom level.
    dim: Dimension,
    /// The remap palette.
    pal: PaletteID,
    /// X position of the sprite.
    x: i32,
    /// Y position of the sprite.
    y: i32,
}

/// Upload the 256 colours in the bound buffer to the bound texture for palette remap.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "passes an offset to OpenGL")]
fn tex_sub_image_1d_from_buffer() {
    // SAFETY: The offset 0 in the buffer for remap upload, which is bound and has the one row of
    // 256 bytes.
    unsafe { tex_sub_image_1d(PixelFormat::BYTE, 0, 256, null_mut()) };
}

/// `PrepareContext`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
fn prepare_context() {
    clear_color(0.0, 0.0, 0.0, 1.0);
    disable(GL_DEPTH_TEST);
    /* Enable alpha blending using the src alpha factor. */
    enable(GL_BLEND);
    blend_func(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
}

#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) use gl::OGLProc;
#[cfg(all(windows, not(openttd_dedicated), any(feature = "opengl", test)))]
pub(crate) use gl::has_string_in_extension_list;

/// `Create`: create and initialize the singleton back-end class. `get_proc` is the callback to
/// get an `OpenGL` function from the OS driver.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "stores the module's static")]
pub(crate) fn create(
    get_proc: GetOGLProcAddressProc,
    screen_res: Dimension,
) -> Result<(), &'static str> {
    destroy();

    set_get_proc_address(get_proc);

    CLEAR_CURSOR_CACHE.store(false, Relaxed);
    // SAFETY: The module's contract; nothing borrows the instance.
    unsafe { *INSTANCE.get() = Some(OpenGLBackend::new()) };
    with_backend(|backend| backend.init(screen_res))
}

/// `Destroy`: free resources and destroy singleton back-end class.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn destroy() {
    drop(INSTANCE.take());
}

/// `GetDriverName`: `join` makes the name of the renderer and the version, with ", " between them.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn get_driver_name(join: impl FnOnce(&[u8], &[u8])) {
    with_gl_strings([GL_RENDERER, GL_VERSION], |[renderer, version]| {
        /* Skipping GL_VENDOR as it tends to be "obvious" from the renderer and version data, and just makes the string pointlessly longer */
        join(
            renderer.unwrap_or(b"Unknown renderer"),
            version.unwrap_or(b"Unknown version"),
        );
    });
}

/// `PopulateCursorCache`: copy the cursor and cache its sprites. No borrow of the back-end lasts
/// while a sprite is loaded, which can show an error or load another sprite.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn populate_cursor_cache() {
    with_backend(|backend| {
        if CLEAR_CURSOR_CACHE.load(Relaxed) {
            /* We have a pending cursor cache clear to do first. */
            CLEAR_CURSOR_CACHE.store(false, Relaxed);
            backend.last_sprite_pal = NO_SPRITE_PAL;

            backend.internal_clear_cursor_cache();
        }

        backend.cursor_pos = cursor().pos.get();
        backend.cursor_in_window = cursor().in_window.get();
        backend.cursor_zoom = gui_zoom();

        backend.cursor_sprites.clear();
    });
    for sc in cursor_sprites() {
        let sprite = sc.image.sprite;
        let cached = with_backend(|backend| {
            backend.cursor_sprites.push(StagedSprite {
                sprite: sc,
                remap: None,
            });
            backend.cursor_cache.contains(&sprite)
        });

        if !cached {
            let encoder = CursorEncoder::default();
            let mut allocator = SpriteAllocator {
                context: null_mut(),
                allocate: allocate_ptr,
            };
            get_raw_sprite(
                sprite,
                SpriteType::Normal,
                Some(&mut allocator),
                Some(&encoder),
            );
            if let Some(encoded) = encoder.sprite.into_inner() {
                with_backend(|backend| backend.cursor_cache.insert(sprite, encoded));
            }
        }
    }
    look_up_remaps();
}

/// Copy the remap palettes that drawing the cursor uploads. The original looks each up as it
/// draws, without the game-state mutex. Each lookup counts in the sprite cache's order of use, and
/// can load a sprite or warn of one, so these are the same lookups in the same order.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
fn look_up_remaps() {
    let (mut last_sprite_pal, sprites) = with_backend(|backend| {
        let sprites = if backend.cursor_in_window {
            backend.cursor_sprites.len()
        } else {
            0
        };
        (backend.last_sprite_pal, sprites)
    });
    for index in 0..sprites {
        let (pal, cached) = with_backend(|backend| {
            let image = backend.cursor_sprites[index].sprite.image;
            (image.pal, backend.cursor_cache.contains(&image.sprite))
        });
        if cached && pal != PAL_NONE && pal != last_sprite_pal {
            let remap = remap_colours(pal);
            with_backend(|backend| backend.cursor_sprites[index].remap = Some(remap));
            last_sprite_pal = pal;
        }
    }
}

/// The colours of a recolour sprite.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "reads a recolour sprite")]
fn remap_colours(pal: PaletteID) -> [u8; 256] {
    let sprite = get_non_sprite(gb(pal, 0, PALETTE_WIDTH), SpriteType::Recolour);
    // SAFETY: A recolour sprite has 256 colours after its first byte, and lives until the sprite
    // cache next loads one.
    unsafe { sprite.add(1).cast::<[u8; 256]>().read() }
}

/// `ClearCursorCache`: queue a request for cursor cache clear.
pub(crate) fn clear_cursor_cache() {
    /* If the game loop is threaded, this function might be called
     * from the game thread. As we can call OpenGL functions only
     * on the main thread, just set a flag that is handled the next
     * time we prepare the cursor cache for drawing. */
    CLEAR_CURSOR_CACHE.store(true, Relaxed);
}

/// The back-end's `SpriteEncoder`, with the sprite that it made, which goes into the cursor cache.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[derive(Default)]
struct CursorEncoder {
    sprite: RefCell<Option<OpenGLSprite>>,
}

/// `OpenGLSpriteAllocator::AllocatePtr`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
extern "C" fn allocate_ptr(_: *mut c_void, _: usize) -> *mut c_void {
    not_reached()
}

#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
impl SpriteEncoder for CursorEncoder {
    fn is_32bpp_supported(&self) -> bool {
        true
    }

    fn sprite_alignment(&self) -> u32 {
        scale_by_zoom(1, ZoomLevel::Max).cast_unsigned()
    }

    fn encode(
        &self,
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        _allocator: &mut SpriteAllocator,
    ) -> *mut CachedSprite {
        /* This encoding is only called for mouse cursors. We don't need real sprites but OpenGLSprites to show as cursor. These need to be put in the LRU cache. */
        let encoded = OpenGLSprite::new(sprite_type, sprite);
        self.sprite.replace(Some(encoded));

        null_mut()
    }
}

/// `OpenGLSprite::TEX_RGBA`: RGBA texture part.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
const TEX_RGBA: usize = 0;
/// `OpenGLSprite::TEX_REMAP`: remap texture part.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
const TEX_REMAP: usize = 1;
/// `OpenGLSprite::NUM_TEX`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
const NUM_TEX: usize = 2;

/// `OpenGLSprite`: class that encapsulates a RGBA texture together with a paletted remap texture.
/// No support for moving/copying the textures is implemented.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
struct OpenGLSprite {
    dim: Dimension,
    /// The texture objects.
    tex: [GLuint; NUM_TEX],
    /// Number of pixels to shift the sprite to the right.
    x_offs: i16,
    /// Number of pixels to shift the sprite downwards.
    y_offs: i16,
}

/// The static members of `OpenGLSprite`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
struct SpriteResources {
    /// 1x1 dummy textures to substitute for unused sprite components.
    dummy_tex: [GLuint; NUM_TEX],

    /// Identity texture mapping.
    pal_identity: GLuint,
    /// Texture for palette remap.
    pal_tex: GLuint,
    /// Pixel buffer object for remap upload.
    pal_pbo: GLuint,
}

#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
static SPRITE_RESOURCES: GameState<SpriteResources> = GameState::new(SpriteResources {
    dummy_tex: [0; NUM_TEX],
    pal_identity: 0,
    pal_tex: 0,
    pal_pbo: 0,
});

/// `buf_rgba` of `OpenGLSprite::Update`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
static BUF_RGBA: GameState<ReusableBuffer<Colour>> = GameState::new(ReusableBuffer::new());
/// `buf_pal` of `OpenGLSprite::Update`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
static BUF_PAL: GameState<ReusableBuffer<u8>> = GameState::new(ReusableBuffer::new());

#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
impl OpenGLSprite {
    /// `Create`: create all common resources for sprite rendering. True if no error occurred.
    #[expect(
        unsafe_code,
        reason = "borrows the module's static and passes pixels to OpenGL"
    )]
    fn create() -> bool {
        // SAFETY: The module's contract; nothing that this calls comes back here.
        let resources = unsafe { &mut *SPRITE_RESOURCES.get() };
        gen_textures(&mut resources.dummy_tex);

        for texture in resources.dummy_tex {
            bind_texture(GL_TEXTURE_2D, texture);

            texture_parameters(GL_TEXTURE_2D, GL_NEAREST_MIPMAP_NEAREST, 0);
        }

        bind_buffer(GL_PIXEL_UNPACK_BUFFER, 0);
        pixel_storei(GL_UNPACK_ROW_LENGTH, 0);

        /* Load dummy RGBA texture. */
        let rgb_pixel = Colour::new(0, 0, 0, 0xFF);
        bind_texture(GL_TEXTURE_2D, resources.dummy_tex[TEX_RGBA]);
        // SAFETY: One pixel; no buffer is bound.
        unsafe {
            tex_image_2d(
                0,
                PixelFormat::COLOUR,
                (1, 1),
                (&raw const rgb_pixel).cast(),
            );
        };

        /* Load dummy remap texture. */
        let pal = 0_u32;
        bind_texture(GL_TEXTURE_2D, resources.dummy_tex[TEX_REMAP]);
        // SAFETY: One pixel, in a row of 4 bytes; no buffer is bound.
        unsafe { tex_image_2d(0, PixelFormat::BYTE, (1, 1), (&raw const pal).cast()) };

        /* Create palette remap textures. */
        let mut identity_pal = [0; 256];
        for (colour, index) in identity_pal.iter_mut().zip(0..=u8::MAX) {
            *colour = index;
        }

        /* Permanent texture for identity remap. */
        gen_textures(std::slice::from_mut(&mut resources.pal_identity));
        bind_texture(GL_TEXTURE_1D, resources.pal_identity);
        texture_parameters(GL_TEXTURE_1D, GL_NEAREST, 0);
        // SAFETY: 256 pixels; no buffer is bound.
        unsafe { tex_image_1d(PixelFormat::BYTE, 256, identity_pal.as_ptr().cast()) };

        /* Dynamically updated texture for remaps. */
        gen_textures(std::slice::from_mut(&mut resources.pal_tex));
        bind_texture(GL_TEXTURE_1D, resources.pal_tex);
        texture_parameters(GL_TEXTURE_1D, GL_NEAREST, 0);
        // SAFETY: 256 pixels; no buffer is bound.
        unsafe { tex_image_1d(PixelFormat::BYTE, 256, identity_pal.as_ptr().cast()) };

        /* Pixel buffer for remap updates. */
        gen_buffer(&mut resources.pal_pbo);
        bind_buffer(GL_PIXEL_UNPACK_BUFFER, resources.pal_pbo);
        buffer_data(GL_PIXEL_UNPACK_BUFFER, &identity_pal, GL_DYNAMIC_DRAW);
        bind_buffer(GL_PIXEL_UNPACK_BUFFER, 0);

        get_error() == GL_NO_ERROR
    }

    /// `Destroy`: free all common resources for sprite rendering.
    #[expect(unsafe_code, reason = "field-sized loads of the module's static")]
    fn destroy() {
        delete_textures(&read_field!(SPRITE_RESOURCES.get(), dummy_tex));
        delete_textures(&[read_field!(SPRITE_RESOURCES.get(), pal_identity)]);
        delete_textures(&[read_field!(SPRITE_RESOURCES.get(), pal_tex)]);
        if procs::delete_buffers.is_bound() {
            delete_buffer(read_field!(SPRITE_RESOURCES.get(), pal_pbo));
        }
    }

    /// `OpenGLSprite(sprite_type, sprite)`: create an `OpenGL` sprite with a palette remap part.
    #[expect(unsafe_code, reason = "calls OpenGL")]
    fn new(sprite_type: SpriteType, sprite: &SpriteCollection) -> Self {
        let root_sprite = sprite.root();
        let (width, height) = (root_sprite.width, root_sprite.height);
        let mut this = Self {
            dim: Dimension {
                width: width.into(),
                height: height.into(),
            },
            tex: [0; NUM_TEX],
            x_offs: root_sprite.x_offs,
            y_offs: root_sprite.y_offs,
        };

        let levels = if sprite_type == SpriteType::Font {
            1
        } else {
            GLint::from(ZoomLevel::End.to_underlying())
        };
        native_assert!(levels > 0);
        get_error();

        active_texture(GL_TEXTURE0);
        bind_buffer(GL_PIXEL_UNPACK_BUFFER, 0);

        for (t, format) in [
            (TEX_RGBA, PixelFormat::COLOUR),
            (TEX_REMAP, PixelFormat::BYTE),
        ] {
            /* Sprite component present? */
            if t == TEX_RGBA && root_sprite.colours == SpriteComponents::PALETTE {
                continue;
            }
            if t == TEX_REMAP && !root_sprite.colours.test(SpriteComponent::Palette) {
                continue;
            }

            /* Allocate texture. */
            gen_textures(std::slice::from_mut(&mut this.tex[t]));
            bind_texture(GL_TEXTURE_2D, this.tex[t]);

            texture_parameters(GL_TEXTURE_2D, GL_NEAREST_MIPMAP_NEAREST, levels - 1);

            /* Set size. */
            let (mut w, mut h) = (GLsizei::from(width), GLsizei::from(height));
            for i in 0..levels {
                native_assert!(w * h != 0);
                // SAFETY: Without pixels; no buffer is bound.
                unsafe { tex_image_2d(i, format, (w, h), null()) };
                w /= 2;
                h /= 2;
            }
        }

        /* Upload texture data. */
        let zoom_max = if sprite_type == SpriteType::Font {
            ZoomLevel::Min
        } else {
            ZoomLevel::Max
        };
        for zoom in ZoomLevel::range_inclusive(ZoomLevel::Min, zoom_max) {
            this.update(zoom.to_underlying().into(), &sprite[zoom]);
        }

        native_assert!(get_error() == GL_NO_ERROR);
        this
    }

    /// `Update`: update a single mip-map level with the pixel data of a sprite.
    #[expect(
        unsafe_code,
        reason = "borrows the module's buffers and passes their pixels to OpenGL"
    )]
    fn update(&self, level: GLint, sprite: &Sprite) {
        let (width, height) = (usize::from(sprite.width), usize::from(sprite.height));
        let size = (GLsizei::from(sprite.width), GLsizei::from(sprite.height));
        let data: &[CommonPixel] = sprite.pixels();

        active_texture(GL_TEXTURE0);
        bind_buffer(GL_PIXEL_UNPACK_BUFFER, 0);
        pixel_storei(GL_UNPACK_ROW_LENGTH, 0);

        if self.tex[TEX_RGBA] != 0 {
            /* Unpack pixel data */
            // SAFETY: The module's contract; nothing that this calls comes back here.
            let rgba = unsafe { &mut *BUF_RGBA.get() }.allocate(width * height);
            for (rgba, pixel) in rgba.iter_mut().zip(data) {
                *rgba = Colour::new(pixel.r, pixel.g, pixel.b, pixel.a);
            }

            bind_texture(GL_TEXTURE_2D, self.tex[TEX_RGBA]);
            // SAFETY: The pixels of the whole level, in rows of 4-byte pixels without a gap, as the
            // row length is 0; no buffer is bound.
            unsafe {
                tex_sub_image_2d(
                    level,
                    PixelFormat::COLOUR,
                    (0, 0),
                    size,
                    rgba.as_ptr().cast(),
                );
            };
        }

        if self.tex[TEX_REMAP] != 0 {
            /* Unpack and align pixel data. */
            let pitch = align(width, 4);

            // SAFETY: As above.
            let pal = unsafe { &mut *BUF_PAL.get() }.allocate(pitch * height);
            for y in 0..height {
                let row = &data[y * width..][..width];
                for (pal, pixel) in pal[y * pitch..].iter_mut().zip(row) {
                    *pal = pixel.m;
                }
            }

            bind_texture(GL_TEXTURE_2D, self.tex[TEX_REMAP]);
            // SAFETY: As above, in rows that begin at a multiple of 4 bytes.
            unsafe {
                tex_sub_image_2d(level, PixelFormat::BYTE, (0, 0), size, pal.as_ptr().cast());
            };
        }

        native_assert!(get_error() == GL_NO_ERROR);
    }

    /// `GetSize`: query the sprite size at a certain zoom level.
    const fn get_size(&self, level: ZoomLevel) -> Dimension {
        let Dimension { width, height } = self.dim;
        Dimension {
            width: un_scale_by_zoom_lower(width.cast_signed(), level).cast_unsigned(),
            height: un_scale_by_zoom_lower(height.cast_signed(), level).cast_unsigned(),
        }
    }

    /// `BindTextures`: bind textures for rendering this sprite. True if the sprite has RGBA data.
    #[expect(unsafe_code, reason = "field-sized loads of the module's static")]
    fn bind_textures(&self) -> bool {
        active_texture(GL_TEXTURE0);
        bind_texture(
            GL_TEXTURE_2D,
            if self.tex[TEX_RGBA] != 0 {
                self.tex[TEX_RGBA]
            } else {
                read_field!(SPRITE_RESOURCES.get(), dummy_tex[TEX_RGBA])
            },
        );
        active_texture(GL_TEXTURE2);
        bind_texture(
            GL_TEXTURE_2D,
            if self.tex[TEX_REMAP] != 0 {
                self.tex[TEX_REMAP]
            } else {
                read_field!(SPRITE_RESOURCES.get(), dummy_tex[TEX_REMAP])
            },
        );

        self.tex[TEX_RGBA] != 0
    }
}

#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
impl Drop for OpenGLSprite {
    fn drop(&mut self) {
        delete_textures(&self.tex);
    }
}

/// `OpenGLBackend::UpdatePalette`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn update_palette(colours: &[Colour], first: u32) {
    with_backend(|backend| backend.update_palette(colours, first));
}

/// `OpenGLBackend::Resize`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn resize(w: i32, h: i32, force: bool) -> bool {
    with_backend(|backend| backend.resize(w, h, force))
}

/// `OpenGLBackend::Paint`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn paint() {
    with_backend(|backend| backend.paint());
}

/// `OpenGLBackend::DrawMouseCursor`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn draw_mouse_cursor() {
    with_backend(OpenGLBackend::draw_mouse_cursor);
}

/// `OpenGLBackend::GetVideoBuffer`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn get_video_buffer() -> *mut c_void {
    with_backend(OpenGLBackend::get_video_buffer)
}

/// `OpenGLBackend::GetAnimBuffer`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn get_anim_buffer() -> *mut c_void {
    with_backend(OpenGLBackend::get_anim_buffer)
}

/// `OpenGLBackend::ReleaseVideoBuffer`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn release_video_buffer(update_rect: &Rect) {
    with_backend(|backend| backend.release_video_buffer(update_rect));
}

/// `OpenGLBackend::ReleaseAnimBuffer`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) fn release_anim_buffer(update_rect: &Rect) {
    with_backend(|backend| backend.release_anim_buffer(update_rect));
}
