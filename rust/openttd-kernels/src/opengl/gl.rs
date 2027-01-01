/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The part of OpenGL that the back-end uses: its types, its values, and its functions, which
//! the video driver's callback finds by their names.
//!
//! Contract: only the main thread comes here, while the driver's context is current on it. As in
//! the original, no function is called before the `bind_*` functions have found it; its pointer
//! lives for the process, like those of the last context, and may be null. OpenGL copies the
//! memory that a call names before it returns. The exception is [`debug_output_callback`], which
//! OpenGL may call on a thread of its own, and which only prints.

#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use crate::debug::{Bytes, debug, level};
use crate::game_state::GameState;
use openttd_core::string_consumer::{SeparatorUsage, StringConsumer};
use std::ffi::{CStr, c_char, c_int, c_void};
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use std::ptr::null;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, Ordering::Relaxed};

/// An enumerated value.
pub(super) type GLenum = u32;
/// A signed integer.
pub(super) type GLint = c_int;
/// The name of an object.
pub(super) type GLuint = u32;

/// OpenGL scalar aliases used only by the active GL back-end, kept free of item-level `#[cfg]`
/// attributes so Clippy checks casts into `GLsizei` and `GLsizeiptr` normally.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
mod backend_types {
    use std::ffi::{c_int, c_void};

    /// A set of flags.
    pub(in super::super) type GLbitfield = u32;
    /// A size.
    pub(in super::super) type GLsizei = c_int;
    /// A size or an offset in a buffer.
    pub(super) type GLsizeiptr = isize;
    /// A sync object.
    pub(in super::super) type GLsync = *mut c_void;
}
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
use backend_types::GLsizeiptr;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(super) use backend_types::{GLbitfield, GLsizei, GLsync};

/// Declare the values under their own names.
macro_rules! values {
    ($type:ty: $($name:ident = $value:expr;)+) => {$(
        #[doc = concat!("`", stringify!($name), "`.")]
        pub(super) const $name: $type = $value;
    )+};
    (backend $type:ty: $($name:ident = $value:expr;)+) => {$(
        #[cfg(all(not(openttd_dedicated), any(all(feature = "sdl2", feature = "opengl"), all(windows, any(feature = "opengl", test)))))]
        #[doc = concat!("`", stringify!($name), "`.")]
        pub(super) const $name: $type = $value;
    )+};
}
values! { GLenum:
    GL_EXTENSIONS = 0x1F03;
}
values! { backend GLenum:
    GL_ARRAY_BUFFER = 0x8892;
    GL_BGRA = 0x80E1;
    GL_BLEND = 0x0BE2;
    GL_DEBUG_OUTPUT = 0x92E0;
    GL_DEBUG_OUTPUT_SYNCHRONOUS = 0x8242;
    GL_DEBUG_SEVERITY_HIGH = 0x9146;
    GL_DEBUG_SEVERITY_LOW = 0x9148;
    GL_DEBUG_SEVERITY_MEDIUM = 0x9147;
    GL_DEBUG_TYPE_DEPRECATED_BEHAVIOR = 0x824D;
    GL_DEBUG_TYPE_ERROR = 0x824C;
    GL_DEBUG_TYPE_PERFORMANCE = 0x8250;
    GL_DEBUG_TYPE_PORTABILITY = 0x824F;
    GL_DEBUG_TYPE_UNDEFINED_BEHAVIOR = 0x824E;
    GL_DEPTH_TEST = 0x0B71;
    GL_DONT_CARE = 0x1100;
    GL_DYNAMIC_DRAW = 0x88E8;
    GL_FLOAT = 0x1406;
    GL_FRAGMENT_SHADER = 0x8B30;
    GL_NO_ERROR = 0;
    GL_ONE_MINUS_SRC_ALPHA = 0x0303;
    GL_PIXEL_UNPACK_BUFFER = 0x88EC;
    GL_READ_WRITE = 0x88BA;
    GL_RED = 0x1903;
    GL_RENDERER = 0x1F01;
    GL_SHADING_LANGUAGE_VERSION = 0x8B8C;
    GL_SRC_ALPHA = 0x0302;
    GL_STATIC_DRAW = 0x88E4;
    GL_SYNC_GPU_COMMANDS_COMPLETE = 0x9117;
    GL_TEXTURE0 = 0x84C0;
    GL_TEXTURE1 = 0x84C1;
    GL_TEXTURE2 = 0x84C2;
    GL_TEXTURE_1D = 0x0DE0;
    GL_TEXTURE_2D = 0x0DE1;
    GL_TEXTURE_MAG_FILTER = 0x2800;
    GL_TEXTURE_MAX_LEVEL = 0x813D;
    GL_TEXTURE_MIN_FILTER = 0x2801;
    GL_TEXTURE_WRAP_S = 0x2802;
    GL_TEXTURE_WRAP_T = 0x2803;
    GL_TRIANGLE_STRIP = 0x0005;
    GL_UNPACK_ROW_LENGTH = 0x0CF2;
    GL_UNSIGNED_BYTE = 0x1401;
    GL_UNSIGNED_INT_8_8_8_8_REV = 0x8367;
    GL_VENDOR = 0x1F00;
    GL_VERSION = 0x1F02;
    GL_VERTEX_SHADER = 0x8B31;
}
values! { backend GLint:
    GL_CLAMP_TO_EDGE = 0x812F;
    GL_NEAREST = 0x2600;
    GL_NEAREST_MIPMAP_NEAREST = 0x2700;
    GL_R8 = 0x8229;
    GL_RGBA8 = 0x8058;
    GL_TRUE = 1;
}
/// The name of a value that is one integer.
#[derive(Clone, Copy)]
pub(super) struct IntegerName(GLenum);
values! { IntegerName:
    GL_NUM_EXTENSIONS = IntegerName(0x821D);
}
values! { backend IntegerName:
    GL_COMPILE_STATUS = IntegerName(0x8B81);
    GL_INFO_LOG_LENGTH = IntegerName(0x8B84);
    GL_LINK_STATUS = IntegerName(0x8B82);
    GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS = IntegerName(0x8B4D);
    GL_MAX_TEXTURE_SIZE = IntegerName(0x0D33);
}
values! { backend GLbitfield:
    GL_CLIENT_STORAGE_BIT = 0x0200;
    GL_COLOR_BUFFER_BIT = 0x4000;
    GL_MAP_COHERENT_BIT = 0x0080;
    GL_MAP_PERSISTENT_BIT = 0x0040;
    GL_MAP_READ_BIT = 0x0001;
    GL_MAP_WRITE_BIT = 0x0002;
    GL_SYNC_FLUSH_COMMANDS_BIT = 0x0001;
}

/// `OGLProc`: a function of OpenGL, whose own type its caller knows, or a null pointer.
pub(crate) type OGLProc = Option<unsafe extern "C" fn()>;
/// `GetOGLProcAddressProc`: finds a function of OpenGL by its name.
pub(crate) type GetOGLProcAddressProc = extern "C" fn(*const c_char) -> OGLProc;

/// `GetOGLProcAddress`: the callback of the video driver.
static GET_OGL_PROC_ADDRESS: GameState<Option<GetOGLProcAddressProc>> = GameState::new(None);

/// `GetOGLProcAddress = get_proc`.
#[expect(unsafe_code, reason = "a store to this module's static")]
pub(super) fn set_get_proc_address(get_proc: GetOGLProcAddressProc) {
    // SAFETY: The module's contract; the store takes no reference.
    unsafe { GET_OGL_PROC_ADDRESS.get().write(Some(get_proc)) };
}

/// The pointer to a function of OpenGL that we load dynamically.
pub(super) struct Proc(AtomicPtr<c_void>);

impl Proc {
    /// A pointer that nothing was loaded into.
    const fn new() -> Self {
        Self(AtomicPtr::new(null_mut()))
    }

    /// `BindGLProc`: try loading an OpenGL function. Whether the function could be bound.
    #[expect(unsafe_code, reason = "a load of this module's static")]
    fn bind(&self, name: &CStr) -> bool {
        // SAFETY: The module's contract; the load takes no reference.
        let get_proc = unsafe { GET_OGL_PROC_ADDRESS.get().read() };
        let get_proc = get_proc.expect("the back-end stores the callback first");
        let function =
            get_proc(name.as_ptr()).map_or(null_mut(), |function| function as *mut c_void);
        self.0.store(function, Relaxed);
        self.is_bound()
    }

    /// Whether the pointer is not null.
    pub(super) fn is_bound(&self) -> bool {
        !self.0.load(Relaxed).is_null()
    }

    /// Set the pointer to null.
    fn unbind(&self) {
        self.0.store(null_mut(), Relaxed);
    }
}

/// Call the function that a pointer of [`procs`] leads to, which has the type that OpenGL's own
/// headers declare.
macro_rules! call {
    ($name:ident: fn($($type:ty),*) $(-> $ret:ty)?; $($arg:expr),*) => {{
        type Function = unsafe extern "system" fn($($type),*) $(-> $ret)?;
        let function = procs::$name.0.load(Relaxed);
        // SAFETY: The module's contract: the pointer is null or that of a function of this type.
        let function = unsafe { std::mem::transmute::<*mut c_void, Option<Function>>(function) };
        let function = function.expect("the back-end binds a function before it calls it");
        // SAFETY: The module's contract, and that of the function around this.
        unsafe { function($($arg),*) }
    }};
}

/// Declare the pointer of each function that takes numbers and names alone, and the function.
macro_rules! functions {
    (
        shader: $($scpp:literal $sname:ident($($sarg:ident: $stype:ty),*) $(-> $sret:ty)?;)+
        backend: $($bcpp:literal $bname:ident($($barg:ident: $btype:ty),*) $(-> $bret:ty)?;)+
        shader_pointers: [$($spointer:ident)+]
        backend_pointers: [$($bpointer:ident)+]
    ) => {
        /// The pointers to the functions.
        pub(super) mod procs {
            use super::Proc;
            $(
                #[doc = concat!("`_", $scpp, "`.")]
                pub(in super::super) static $sname: Proc = Proc::new();
            )+
            $(
                #[cfg(all(not(openttd_dedicated), any(all(feature = "sdl2", feature = "opengl"), all(windows, any(feature = "opengl", test)))))]
                #[doc = concat!("`_", $bcpp, "`.")]
                pub(in super::super) static $bname: Proc = Proc::new();
            )+
            $(
                /// Likewise, of a function that takes memory, or that is not called.
                pub(in super::super) static $spointer: Proc = Proc::new();
            )+
            $(
                /// Likewise, of a function that takes memory, or that is not called.
                #[cfg(all(not(openttd_dedicated), any(all(feature = "sdl2", feature = "opengl"), all(windows, any(feature = "opengl", test)))))]
                pub(in super::super) static $bpointer: Proc = Proc::new();
            )+
        }
        $(
            #[cfg(all(not(openttd_dedicated), any(all(feature = "sdl2", feature = "opengl"), all(windows, any(feature = "opengl", test)))))]
            #[doc = concat!("`_", $scpp, "`.")]
            #[expect(unsafe_code, reason = "calls OpenGL")]
            pub(super) fn $sname($($sarg: $stype),*) $(-> $sret)? {
                call!($sname: fn($($stype),*) $(-> $sret)?; $($sarg),*)
            }
        )+
        $(
            #[cfg(all(not(openttd_dedicated), any(all(feature = "sdl2", feature = "opengl"), all(windows, any(feature = "opengl", test)))))]
            #[doc = concat!("`_", $bcpp, "`.")]
            #[expect(unsafe_code, reason = "calls OpenGL")]
            pub(super) fn $bname($($barg: $btype),*) $(-> $bret)? {
                call!($bname: fn($($btype),*) $(-> $bret)?; $($barg),*)
            }
        )+
    };
}
functions! {
    shader:
        "glAttachShader" attach_shader(program: GLuint, shader: GLuint);
        "glCompileShader" compile_shader(shader: GLuint);
        "glCreateProgram" create_program() -> GLuint;
        "glCreateShader" create_shader(r#type: GLenum) -> GLuint;
        "glDeleteProgram" delete_program(program: GLuint);
        "glDeleteShader" delete_shader(shader: GLuint);
        "glEnableVertexAttribArray" enable_vertex_attrib_array(index: GLuint);
        "glLinkProgram" link_program(program: GLuint);
        "glUniform1f" uniform1f(location: GLint, v0: f32);
        "glUniform1i" uniform1i(location: GLint, v0: GLint);
        "glUniform2f" uniform2f(location: GLint, v0: f32, v1: f32);
        "glUniform4f" uniform4f(location: GLint, v0: f32, v1: f32, v2: f32, v3: f32);
        "glUseProgram" use_program(program: GLuint);
    backend:
        "glActiveTexture" active_texture(texture: GLenum);
        "glBindBuffer" bind_buffer(target: GLenum, buffer: GLuint);
        "glBindTexture" bind_texture(target: GLenum, texture: GLuint);
        "glBindVertexArray" bind_vertex_array(array: GLuint);
        "glBlendFunc" blend_func(sfactor: GLenum, dfactor: GLenum);
        "glClear" clear(mask: GLbitfield);
        "glClearColor" clear_color(red: f32, green: f32, blue: f32, alpha: f32);
        "glClientWaitSync" client_wait_sync(sync: GLsync, flags: GLbitfield, timeout: u64) -> GLenum;
        "glDeleteSync" delete_sync(sync: GLsync);
        "glDisable" disable(cap: GLenum);
        "glDrawArrays" draw_arrays(mode: GLenum, first: GLint, count: GLsizei);
        "glEnable" enable(cap: GLenum);
        "glFenceSync" fence_sync(condition: GLenum, flags: GLbitfield) -> GLsync;
        "glGetError" get_error() -> GLenum;
        "glMapBuffer" map_buffer(target: GLenum, access: GLenum) -> *mut c_void;
        "glMapBufferRange" map_buffer_range(
            target: GLenum, offset: isize, length: GLsizeiptr, access: GLbitfield
        ) -> *mut c_void;
        "glPixelStorei" pixel_storei(pname: GLenum, param: GLint);
        "glTexParameteri" tex_parameteri(target: GLenum, pname: GLenum, param: GLint);
        "glUnmapBuffer" unmap_buffer(target: GLenum) -> u8;
        "glViewport" viewport(x: GLint, y: GLint, width: GLsizei, height: GLsizei);
    shader_pointers: [
        bind_frag_data_location
        disable_vertex_attrib_array
        get_attrib_location
        get_integerv
        get_program_info_log
        get_programiv
        get_shader_info_log
        get_shaderiv
        get_string
        get_stringi
        get_uniform_location
        shader_source
        vertex_attrib_pointer
    ]
    backend_pointers: [
        buffer_data
        buffer_storage
        buffer_sub_data
        clear_buffer_sub_data
        debug_message_callback
        debug_message_control
        delete_buffers
        delete_textures
        delete_vertex_arrays
        gen_buffers
        gen_textures
        gen_vertex_arrays
        tex_image_1d
        tex_image_2d
        tex_sub_image_1d
        tex_sub_image_2d
    ]
}

/// How the pixels of a texture lie in memory and in OpenGL.
///
/// OpenGL reads the pixels of a call in rows. From one row to the next it goes on by as many
/// pixels as `GL_UNPACK_ROW_LENGTH` says, or by the call's width where that is 0, and then to a
/// multiple of 4 bytes: the back-end sets the row length alone, and leaves `GL_UNPACK_ALIGNMENT` at
/// 4 and the counts of skipped rows and pixels at 0. The *span* of a call is all bytes from its
/// first pixel to its last in this layout, for its format, size and the row length that is set.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[derive(Clone, Copy)]
pub(super) struct PixelFormat {
    /// The sized format that OpenGL keeps the pixels in.
    internal: GLint,
    /// The channels of a pixel in memory.
    format: GLenum,
    /// The type of the channels.
    r#type: GLenum,
}

#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
impl PixelFormat {
    /// The pixels of [`crate::gfx_type::Colour`].
    pub(super) const COLOUR: Self = Self {
        internal: GL_RGBA8,
        format: GL_BGRA,
        r#type: GL_UNSIGNED_INT_8_8_8_8_REV,
    };
    /// One byte for a pixel.
    pub(super) const BYTE: Self = Self {
        internal: GL_R8,
        format: GL_RED,
        r#type: GL_UNSIGNED_BYTE,
    };
}

/// A number of elements as OpenGL takes it.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "a GLsizei takes a size_t (opengl.cpp)"
)]
const fn count<T>(elements: &[T]) -> GLsizei {
    elements.len() as GLsizei
}

/// `_glTexImage1D` for the first level of `GL_TEXTURE_1D`.
///
/// # Safety
/// Without a bound `GL_PIXEL_UNPACK_BUFFER`, `pixels` is null, which leaves the texture without
/// contents, or leads to the call's whole span ([`PixelFormat`]). With one, `pixels` is an offset
/// in it, 0 included, from which on it has the whole span.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) unsafe fn tex_image_1d(format: PixelFormat, width: GLsizei, pixels: *const c_void) {
    call!(
        tex_image_1d: fn(GLenum, GLint, GLint, GLsizei, GLint, GLenum, GLenum, *const c_void);
        GL_TEXTURE_1D, 0, format.internal, width, 0, format.format, format.r#type, pixels
    );
}

/// `_glTexImage2D` for a level of `GL_TEXTURE_2D`.
///
/// # Safety
/// As for [`tex_image_1d`].
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) unsafe fn tex_image_2d(
    level: GLint,
    format: PixelFormat,
    (width, height): (GLsizei, GLsizei),
    pixels: *const c_void,
) {
    call!(
        tex_image_2d: fn(
            GLenum, GLint, GLint, GLsizei, GLsizei, GLint, GLenum, GLenum, *const c_void
        );
        GL_TEXTURE_2D, level, format.internal, width, height, 0, format.format, format.r#type,
        pixels
    );
}

/// `_glTexSubImage1D` for the first level of `GL_TEXTURE_1D`.
///
/// # Safety
/// Without a bound `GL_PIXEL_UNPACK_BUFFER`, `pixels` leads to the call's whole span
/// ([`PixelFormat`]). With one, `pixels` is an offset in it, 0 included, from which on it has the
/// whole span.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) unsafe fn tex_sub_image_1d(
    format: PixelFormat,
    xoffset: GLint,
    width: GLsizei,
    pixels: *const c_void,
) {
    call!(
        tex_sub_image_1d: fn(GLenum, GLint, GLint, GLsizei, GLenum, GLenum, *const c_void);
        GL_TEXTURE_1D, 0, xoffset, width, format.format, format.r#type, pixels
    );
}

/// `_glTexSubImage2D` for a level of `GL_TEXTURE_2D`.
///
/// # Safety
/// As for [`tex_sub_image_1d`].
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) unsafe fn tex_sub_image_2d(
    level: GLint,
    format: PixelFormat,
    (xoffset, yoffset): (GLint, GLint),
    (width, height): (GLsizei, GLsizei),
    pixels: *const c_void,
) {
    call!(
        tex_sub_image_2d: fn(
            GLenum, GLint, GLint, GLint, GLsizei, GLsizei, GLenum, GLenum, *const c_void
        );
        GL_TEXTURE_2D, level, xoffset, yoffset, width, height, format.format, format.r#type,
        pixels
    );
}

/// `_glGenTextures`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn gen_textures(textures: &mut [GLuint]) {
    call!(gen_textures: fn(GLsizei, *mut GLuint); count(textures), textures.as_mut_ptr());
}

/// `_glDeleteTextures`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn delete_textures(textures: &[GLuint]) {
    call!(delete_textures: fn(GLsizei, *const GLuint); count(textures), textures.as_ptr());
}

/// `_glGenBuffers` of one buffer.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn gen_buffer(buffer: &mut GLuint) {
    call!(gen_buffers: fn(GLsizei, *mut GLuint); 1, buffer);
}

/// `_glDeleteBuffers` of one buffer.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn delete_buffer(buffer: GLuint) {
    call!(delete_buffers: fn(GLsizei, *const GLuint); 1, &raw const buffer);
}

/// `_glGenVertexArrays` of one array.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn gen_vertex_array(array: &mut GLuint) {
    call!(gen_vertex_arrays: fn(GLsizei, *mut GLuint); 1, array);
}

/// `_glDeleteVertexArrays` of one array.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn delete_vertex_array(array: GLuint) {
    call!(delete_vertex_arrays: fn(GLsizei, *const GLuint); 1, &raw const array);
}

/// A size in bytes as OpenGL takes it.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(
    clippy::cast_possible_wrap,
    reason = "a GLsizeiptr takes a size_t (opengl.cpp)"
)]
const fn size(bytes: usize) -> GLsizeiptr {
    bytes as GLsizeiptr
}

/// `_glBufferData` with contents.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn buffer_data<T: Copy>(target: GLenum, data: &[T], usage: GLenum) {
    call!(
        buffer_data: fn(GLenum, GLsizeiptr, *const c_void, GLenum);
        target, size(size_of_val(data)), data.as_ptr().cast(), usage
    );
}

/// `_glBufferData` without contents, for `bytes` bytes.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn buffer_data_empty(target: GLenum, bytes: usize, usage: GLenum) {
    call!(
        buffer_data: fn(GLenum, GLsizeiptr, *const c_void, GLenum);
        target, size(bytes), null(), usage
    );
}

/// `_glBufferSubData` from the start of the buffer.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn buffer_sub_data(target: GLenum, data: &[u8]) {
    call!(
        buffer_sub_data: fn(GLenum, isize, GLsizeiptr, *const c_void);
        target, 0, size(data.len()), data.as_ptr().cast()
    );
}

/// `_glBufferStorage` without contents.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn buffer_storage(target: GLenum, bytes: usize, flags: GLbitfield) {
    call!(
        buffer_storage: fn(GLenum, GLsizeiptr, *const c_void, GLbitfield);
        target, size(bytes), null(), flags
    );
}

/// `_glClearBufferSubData` of `bytes` bytes from the start of the buffer.
///
/// # Safety
/// `pixel` has at least the bytes of one pixel of the format.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) unsafe fn clear_buffer_sub_data(
    target: GLenum,
    format: PixelFormat,
    bytes: usize,
    pixel: &[u8],
) {
    call!(
        clear_buffer_sub_data: fn(
            GLenum, GLenum, isize, GLsizeiptr, GLenum, GLenum, *const c_void
        );
        target, format.internal.cast_unsigned(), 0, size(bytes), format.format, format.r#type,
        pixel.as_ptr().cast()
    );
}

/// `_glGetIntegerv` of a value that is one integer.
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn get_integer(IntegerName(pname): IntegerName) -> GLint {
    let mut value = 0;
    call!(get_integerv: fn(GLenum, *mut GLint); pname, &raw mut value);
    value
}

/// `_glGetProgramiv`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn get_program_integer(program: GLuint, IntegerName(pname): IntegerName) -> GLint {
    let mut value = 0;
    call!(get_programiv: fn(GLuint, GLenum, *mut GLint); program, pname, &raw mut value);
    value
}

/// `_glGetShaderiv`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn get_shader_integer(shader: GLuint, IntegerName(pname): IntegerName) -> GLint {
    let mut value = 0;
    call!(get_shaderiv: fn(GLuint, GLenum, *mut GLint); shader, pname, &raw mut value);
    value
}

/// `_glGetProgramInfoLog`. The text ends with a zero byte.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn get_program_info_log(program: GLuint, log: &mut [u8]) {
    call!(
        get_program_info_log: fn(GLuint, GLsizei, *mut GLsizei, *mut c_char);
        program, count(log), null_mut(), log.as_mut_ptr().cast()
    );
}

/// `_glGetShaderInfoLog`. The text ends with a zero byte.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn get_shader_info_log(shader: GLuint, log: &mut [u8]) {
    call!(
        get_shader_info_log: fn(GLuint, GLsizei, *mut GLsizei, *mut c_char);
        shader, count(log), null_mut(), log.as_mut_ptr().cast()
    );
}

/// The most strings that a shader has.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
const MAX_SHADER_STRINGS: usize = 48;

/// `_glShaderSource`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn shader_source(shader: GLuint, source: &[&CStr]) {
    let mut strings = [null(); MAX_SHADER_STRINGS];
    let strings = &mut strings[..source.len()];
    for (place, string) in strings.iter_mut().zip(source) {
        *place = string.as_ptr();
    }
    call!(
        shader_source: fn(GLuint, GLsizei, *const *const c_char, *const GLint);
        shader, count(strings), strings.as_ptr(), null()
    );
}

/// `_glGetUniformLocation`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn get_uniform_location(program: GLuint, name: &CStr) -> GLint {
    call!(get_uniform_location: fn(GLuint, *const c_char) -> GLint; program, name.as_ptr())
}

/// `_glGetAttribLocation`, as the number that the functions of attributes take.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn get_attrib_location(program: GLuint, name: &CStr) -> GLuint {
    call!(get_attrib_location: fn(GLuint, *const c_char) -> GLint; program, name.as_ptr())
        .cast_unsigned()
}

/// `_glBindFragDataLocation`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn bind_frag_data_location(program: GLuint, colour: GLuint, name: &CStr) {
    call!(
        bind_frag_data_location: fn(GLuint, GLuint, *const c_char);
        program, colour, name.as_ptr()
    );
}

/// `_glVertexAttribPointer` for `size` floats at `offset` in each `stride` bytes of the bound
/// `GL_ARRAY_BUFFER`.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn vertex_attrib_pointer(index: GLuint, size: GLint, stride: GLsizei, offset: usize) {
    call!(
        vertex_attrib_pointer: fn(GLuint, GLint, GLenum, u8, GLsizei, *const c_void);
        index, size, GL_FLOAT, 0, stride, std::ptr::without_provenance(offset)
    );
}

/// The bytes of a text of OpenGL's, or `None` for a null pointer.
///
/// # Safety
/// `str` is null or a text that ends with a zero byte and lives as long as the caller uses it.
#[expect(unsafe_code, reason = "a view of a text of OpenGL's")]
unsafe fn text<'a>(str: *const c_char) -> Option<&'a [u8]> {
    // SAFETY: This function's contract.
    (!str.is_null()).then(|| unsafe { CStr::from_ptr(str) }.to_bytes())
}

/// `GlGetString` of each name, for `read` alone: the texts belong to the context.
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn with_gl_strings<const N: usize, R>(
    names: [GLenum; N],
    read: impl FnOnce([Option<&[u8]>; N]) -> R,
) -> R {
    read(names.map(|name| {
        let str = call!(get_string: fn(GLenum) -> *const c_char; name);
        // SAFETY: The module's contract: the context, which owns the texts, outlives `read`.
        unsafe { text(str) }
    }))
}

/// `HasStringInExtensionList`: find a substring in a string made of space delimited elements. The
/// substring has to match the complete element, partial matches don't count.
pub(crate) fn has_string_in_extension_list(string: &[u8], substring: &[u8]) -> bool {
    let mut consumer = StringConsumer::new(string);
    while consumer.any_bytes_left() {
        if substring == consumer.read_until_char(b' ', SeparatorUsage::SKIP_ALL_SEPARATORS) {
            return true;
        }
    }

    false
}

/// `IsOpenGLExtensionSupported`: check if an OpenGL extension is supported by the current context.
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn is_opengl_extension_supported(extension: &str) -> bool {
    static GET_STRINGI_LOADED: AtomicBool = AtomicBool::new(false);

    /* Starting with OpenGL 3.0 the preferred API to get the extensions
     * has changed. Try to load the required function once. */
    if !GET_STRINGI_LOADED.load(Relaxed) {
        if is_opengl_version_at_least(3, 0) {
            procs::get_stringi.bind(c"glGetStringi");
        }
        GET_STRINGI_LOADED.store(true, Relaxed);
    }

    if procs::get_stringi.is_bound() {
        /* New style: Each supported extension can be queried and compared independently. */
        let num_exts = get_integer(GL_NUM_EXTENSIONS);
        (0..num_exts).any(|i| {
            let entry = call!(
                get_stringi: fn(GLenum, GLuint) -> *const c_char;
                GL_EXTENSIONS, i.cast_unsigned()
            );
            // SAFETY: The context owns the text, and only this comparison reads it.
            unsafe { text(entry) == Some(extension.as_bytes()) }
        })
    } else {
        /* Old style: A single, space-delimited string for all extensions. */
        with_gl_strings([GL_EXTENSIONS], |[str]| {
            str.is_some_and(|str| has_string_in_extension_list(str, extension.as_bytes()))
        })
    }
}

/// `_gl_major_ver`: major OpenGL version.
static GL_MAJOR_VER: AtomicU8 = AtomicU8::new(0);
/// `_gl_minor_ver`: minor OpenGL version.
static GL_MINOR_VER: AtomicU8 = AtomicU8::new(0);

/// `std::tie(_gl_major_ver, _gl_minor_ver) = version`.
pub(super) fn set_opengl_version((major, minor): (u8, u8)) {
    GL_MAJOR_VER.store(major, Relaxed);
    GL_MINOR_VER.store(minor, Relaxed);
}

/// `IsOpenGLVersionAtLeast`: check if the current OpenGL version is equal or higher than a given
/// one, once the back-end has read it.
pub(super) fn is_opengl_version_at_least(major: u8, minor: u8) -> bool {
    (GL_MAJOR_VER.load(Relaxed), GL_MINOR_VER.load(Relaxed)) >= (major, minor)
}

/// `if (!BindGLProc(...)) return false` for each function, in this order.
macro_rules! bind {
    ($($proc:ident $name:literal,)+) => {
        $(if !procs::$proc.bind($name) { return false; })+
    };
}

/// `BindBasicInfoProcs`: bind basic information functions.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(super) fn bind_basic_info_procs() -> bool {
    bind! {
        get_string c"glGetString",
        get_integerv c"glGetIntegerv",
        get_error c"glGetError",
    }

    true
}

/// `BindBasicOpenGLProcs`: bind OpenGL 1.0 and 1.1 functions.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(super) fn bind_basic_opengl_procs() -> bool {
    bind! {
        disable c"glDisable",
        enable c"glEnable",
        viewport c"glViewport",
        tex_image_1d c"glTexImage1D",
        tex_image_2d c"glTexImage2D",
        tex_parameteri c"glTexParameteri",
        tex_sub_image_1d c"glTexSubImage1D",
        tex_sub_image_2d c"glTexSubImage2D",
        bind_texture c"glBindTexture",
        delete_textures c"glDeleteTextures",
        gen_textures c"glGenTextures",
        pixel_storei c"glPixelStorei",
        clear c"glClear",
        clear_color c"glClearColor",
        blend_func c"glBlendFunc",
        draw_arrays c"glDrawArrays",
    }

    true
}

/// `BindTextureExtensions`: bind texture-related extension functions.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(super) fn bind_texture_extensions() -> bool {
    procs::active_texture.bind(if is_opengl_version_at_least(1, 3) {
        c"glActiveTexture"
    } else {
        c"glActiveTextureARB"
    })
}

/// `BindVBOExtension`: bind vertex buffer object extension functions.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(super) fn bind_vbo_extension() -> bool {
    if is_opengl_version_at_least(1, 5) {
        bind! {
            gen_buffers c"glGenBuffers",
            delete_buffers c"glDeleteBuffers",
            bind_buffer c"glBindBuffer",
            buffer_data c"glBufferData",
            buffer_sub_data c"glBufferSubData",
            map_buffer c"glMapBuffer",
            unmap_buffer c"glUnmapBuffer",
        }
    } else {
        bind! {
            gen_buffers c"glGenBuffersARB",
            delete_buffers c"glDeleteBuffersARB",
            bind_buffer c"glBindBufferARB",
            buffer_data c"glBufferDataARB",
            buffer_sub_data c"glBufferSubDataARB",
            map_buffer c"glMapBufferARB",
            unmap_buffer c"glUnmapBufferARB",
        }
    }

    if is_opengl_version_at_least(4, 3)
        || is_opengl_extension_supported("GL_ARB_clear_buffer_object")
    {
        procs::clear_buffer_sub_data.bind(c"glClearBufferSubData");
    } else {
        procs::clear_buffer_sub_data.unbind();
    }

    true
}

/// `BindVBAExtension`: bind vertex array object extension functions.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(super) fn bind_vba_extension() -> bool {
    /* The APPLE and ARB variants have different semantics (that don't matter for us).
     *  Successfully getting pointers to one variant doesn't mean it is supported for
     *  the current context. Always check the extension strings as well. */
    if is_opengl_version_at_least(3, 0)
        || is_opengl_extension_supported("GL_ARB_vertex_array_object")
    {
        bind! {
            gen_vertex_arrays c"glGenVertexArrays",
            delete_vertex_arrays c"glDeleteVertexArrays",
            bind_vertex_array c"glBindVertexArray",
        }
    } else if is_opengl_extension_supported("GL_APPLE_vertex_array_object") {
        bind! {
            gen_vertex_arrays c"glGenVertexArraysAPPLE",
            delete_vertex_arrays c"glDeleteVertexArraysAPPLE",
            bind_vertex_array c"glBindVertexArrayAPPLE",
        }
    }

    true
}

/// `BindShaderExtensions`: bind extension functions for shader support.
pub(super) fn bind_shader_extensions() -> bool {
    if is_opengl_version_at_least(2, 0) {
        bind! {
            create_program c"glCreateProgram",
            delete_program c"glDeleteProgram",
            link_program c"glLinkProgram",
            use_program c"glUseProgram",
            get_programiv c"glGetProgramiv",
            get_program_info_log c"glGetProgramInfoLog",
            create_shader c"glCreateShader",
            delete_shader c"glDeleteShader",
            shader_source c"glShaderSource",
            compile_shader c"glCompileShader",
            attach_shader c"glAttachShader",
            get_shaderiv c"glGetShaderiv",
            get_shader_info_log c"glGetShaderInfoLog",
            get_uniform_location c"glGetUniformLocation",
            uniform1i c"glUniform1i",
            uniform1f c"glUniform1f",
            uniform2f c"glUniform2f",
            uniform4f c"glUniform4f",

            get_attrib_location c"glGetAttribLocation",
            enable_vertex_attrib_array c"glEnableVertexAttribArray",
            disable_vertex_attrib_array c"glDisableVertexAttribArray",
            vertex_attrib_pointer c"glVertexAttribPointer",
        }
    } else {
        /* In the ARB extension programs and shaders are in the same object space. */
        bind! {
            create_program c"glCreateProgramObjectARB",
            delete_program c"glDeleteObjectARB",
            link_program c"glLinkProgramARB",
            use_program c"glUseProgramObjectARB",
            get_programiv c"glGetObjectParameterivARB",
            get_program_info_log c"glGetInfoLogARB",
            create_shader c"glCreateShaderObjectARB",
            delete_shader c"glDeleteObjectARB",
            shader_source c"glShaderSourceARB",
            compile_shader c"glCompileShaderARB",
            attach_shader c"glAttachObjectARB",
            get_shaderiv c"glGetObjectParameterivARB",
            get_shader_info_log c"glGetInfoLogARB",
            get_uniform_location c"glGetUniformLocationARB",
            uniform1i c"glUniform1iARB",
            uniform1f c"glUniform1fARB",
            uniform2f c"glUniform2fARB",
            uniform4f c"glUniform4fARB",

            get_attrib_location c"glGetAttribLocationARB",
            enable_vertex_attrib_array c"glEnableVertexAttribArrayARB",
            disable_vertex_attrib_array c"glDisableVertexAttribArrayARB",
            vertex_attrib_pointer c"glVertexAttribPointerARB",
        }
    }

    /* Bind functions only needed when using GLSL 1.50 shaders. */
    if is_opengl_version_at_least(3, 0) {
        procs::bind_frag_data_location.bind(c"glBindFragDataLocation");
    } else if is_opengl_extension_supported("GL_EXT_gpu_shader4") {
        procs::bind_frag_data_location.bind(c"glBindFragDataLocationEXT");
    } else {
        procs::bind_frag_data_location.unbind();
    }

    true
}

/// `BindPersistentBufferExtensions`: bind extension functions for persistent buffer mapping.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(super) fn bind_persistent_buffer_extensions() -> bool {
    /* Optional functions for persistent buffer mapping. */
    if is_opengl_version_at_least(3, 0) {
        bind! { map_buffer_range c"glMapBufferRange", }
    }
    if is_opengl_version_at_least(4, 4) || is_opengl_extension_supported("GL_ARB_buffer_storage") {
        bind! { buffer_storage c"glBufferStorage", }
    }
    if is_opengl_version_at_least(3, 2) || is_opengl_extension_supported("GL_ARB_sync") {
        bind! {
            client_wait_sync c"glClientWaitSync",
            fence_sync c"glFenceSync",
            delete_sync c"glDeleteSync",
        }
    }

    true
}

/// `DebugOutputCallback`: callback to receive OpenGL debug messages.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "reads the message that OpenGL lends")]
extern "system" fn debug_output_callback(
    _source: GLenum,
    r#type: GLenum,
    _id: GLuint,
    severity: GLenum,
    _length: GLsizei,
    message: *const c_char,
    _user_param: *const c_void,
) {
    /* Make severity human readable. */
    let severity_str = match severity {
        GL_DEBUG_SEVERITY_HIGH => "high",
        GL_DEBUG_SEVERITY_MEDIUM => "medium",
        GL_DEBUG_SEVERITY_LOW => "low",
        _ => "",
    };

    /* Make type human readable.*/
    let type_str = match r#type {
        GL_DEBUG_TYPE_ERROR => "Error",
        GL_DEBUG_TYPE_DEPRECATED_BEHAVIOR => "Deprecated",
        GL_DEBUG_TYPE_UNDEFINED_BEHAVIOR => "Undefined behaviour",
        GL_DEBUG_TYPE_PERFORMANCE => "Performance",
        GL_DEBUG_TYPE_PORTABILITY => "Portability",
        _ => "Other",
    };

    // SAFETY: OpenGL passes a text that ends with a zero byte and lives during this call.
    let message = unsafe { text(message) }.unwrap_or_default();
    debug!(
        driver,
        6,
        "OpenGL: {type_str} ({severity_str}) - {}",
        Bytes(message)
    );
}

/// `_glDebugMessageControl` of all messages of a type.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
fn debug_message_control(r#type: GLenum, enabled: bool) {
    call!(
        debug_message_control: fn(GLenum, GLenum, GLenum, GLsizei, *const GLuint, u8);
        GL_DONT_CARE, r#type, GL_DONT_CARE, 0, null(), enabled.into()
    );
}

/// `SetupDebugOutput`: enable OpenGL debug messages if supported.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "calls OpenGL")]
pub(super) fn setup_debug_output() {
    type Callback =
        extern "system" fn(GLenum, GLenum, GLuint, GLenum, GLsizei, *const c_char, *const c_void);
    let debug_driver_level = level(|levels| levels.driver);
    if debug_driver_level < 6 {
        return;
    }

    if is_opengl_version_at_least(4, 3) {
        procs::debug_message_control.bind(c"glDebugMessageControl");
        procs::debug_message_callback.bind(c"glDebugMessageCallback");
    } else if is_opengl_extension_supported("GL_ARB_debug_output") {
        procs::debug_message_control.bind(c"glDebugMessageControlARB");
        procs::debug_message_callback.bind(c"glDebugMessageCallbackARB");
    }

    if procs::debug_message_control.is_bound() && procs::debug_message_callback.is_bound() {
        /* Enable debug output. As synchronous debug output costs performance, we only enable it with a high debug level. */
        enable(GL_DEBUG_OUTPUT);
        if debug_driver_level >= 8 {
            enable(GL_DEBUG_OUTPUT_SYNCHRONOUS);
        }

        call!(debug_message_callback: fn(Callback, *const c_void); debug_output_callback, null());
        /* Enable all messages on highest debug level.*/
        debug_message_control(GL_DONT_CARE, debug_driver_level >= 9);
        /* Get debug messages for errors and undefined/deprecated behaviour. */
        debug_message_control(GL_DEBUG_TYPE_ERROR, true);
        debug_message_control(GL_DEBUG_TYPE_UNDEFINED_BEHAVIOR, true);
        debug_message_control(GL_DEBUG_TYPE_DEPRECATED_BEHAVIOR, true);
    }
}
