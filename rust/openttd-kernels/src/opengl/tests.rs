/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Tests of what `OpenGLBackend::Init` decides from texts.

use super::gl::{
    OGLProc, bind_shader_extensions, has_string_in_extension_list, set_get_proc_address,
    set_opengl_version,
};
use super::{decode_version, has_glsl_150};
use std::ffi::{CStr, c_char};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[test]
fn a_version_is_two_numbers_and_the_rest_does_not_count() {
    for (version, decoded) in [
        ("4.5 (Core)", (4, 5)),
        ("1.30", (1, 30)),
        ("3", (3, 0)),
        ("", (0, 0)),
    ] {
        assert_eq!(decode_version(version.as_bytes()), decoded, "{version}");
    }
}

#[test]
fn an_extension_is_a_whole_element_of_the_list() {
    let list = b"GL_ARB_sync  GL_EXT_gpu_shader4 GL_ARB_texture_rg";
    for (name, found) in [
        ("GL_ARB_sync", true),
        ("GL_EXT_gpu_shader4", true),
        ("GL_ARB_texture_rg", true),
        ("GL_ARB_texture", false),
        ("ARB_sync", false),
    ] {
        assert_eq!(
            has_string_in_extension_list(list, name.as_bytes()),
            found,
            "{name}"
        );
    }
    assert!(!has_string_in_extension_list(b"", b""));
}

/// Stands for a function of OpenGL that nothing calls.
extern "C" fn found() {}

/// Whether the callback finds `glBindFragDataLocation`.
static HAS_BIND_FRAG_DATA_LOCATION: AtomicBool = AtomicBool::new(false);

/// Finds every function, but for that one.
#[expect(unsafe_code, reason = "reads the name of a function")]
extern "C" fn get_proc(name: *const c_char) -> OGLProc {
    // SAFETY: The callers pass a literal.
    let name = unsafe { CStr::from_ptr(name) };
    if name == c"glBindFragDataLocation" && !HAS_BIND_FRAG_DATA_LOCATION.load(Relaxed) {
        None
    } else {
        Some(found)
    }
}

#[test]
fn the_shaders_for_glsl_1_50_need_the_version_and_the_function() {
    // Below 3.2 the version of the language decides, whose "1.30" counts as later than "1.5".
    for (opengl, glsl, chosen) in [
        ((3, 1), "1.4", false),
        ((3, 1), "1.5", true),
        ((3, 1), "1.30", true),
        ((3, 1), "2.0", true),
        ((3, 2), "1.4", true),
    ] {
        for bound in [true, false] {
            HAS_BIND_FRAG_DATA_LOCATION.store(bound, Relaxed);
            set_get_proc_address(get_proc);
            set_opengl_version(opengl);
            assert!(bind_shader_extensions());
            assert_eq!(
                has_glsl_150(glsl.as_bytes()),
                chosen && bound,
                "OpenGL {opengl:?}, GLSL {glsl}, glBindFragDataLocation {bound}"
            );
        }
    }
}
