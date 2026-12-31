/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! OpenGL shader programs (`table/opengl_shader.h`), each as the strings that OpenGL joins to one
//! source.

use std::ffi::CStr;

/// `_frag_shader_remap_func`: the strings of a shader, with the function for remap brightness
/// modulation where `remap_func` stands.
macro_rules! with_remap_func {
    ($($before:literal,)* remap_func, $($after:literal,)*) => {
        &[
            $($before,)*
            c"float max3(vec3 v) {",
            c"  return max(max(v.x, v.y), v.z);",
            c"}",
            c"",
            c"vec3 adj_brightness(vec3 colour, float brightness) {",
            c"  vec3 adj = colour * (brightness > 0.0 ? brightness / 0.5 : 1.0);",
            c"  vec3 ob_vec = clamp(adj - 1.0, 0.0, 1.0);",
            c"  float ob = (ob_vec.r + ob_vec.g + ob_vec.b) / 2.0;",
            c"",
            c"  return clamp(adj + ob * (1.0 - adj), 0.0, 1.0);",
            c"}",
            $($after,)*
        ]
    };
}

/// `_vertex_shader_sprite`: vertex shader that positions a sprite on screen.
pub(crate) const VERTEX_SHADER_SPRITE: &[&CStr] = &[
    c"#version 110\n",
    c"uniform vec4 sprite;",
    c"uniform vec2 screen;",
    c"attribute vec2 position, colour_uv;",
    c"varying vec2 colour_tex_uv;",
    c"void main() {",
    c"  vec2 size = sprite.zw / screen.xy;",
    c"  vec2 offset = ((2.0 * sprite.xy + sprite.zw) / screen.xy - 1.0) * vec2(1.0, -1.0);",
    c"  colour_tex_uv = colour_uv;",
    c"  gl_Position = vec4(position * size + offset, 0.0, 1.0);",
    c"}",
];

/// `_vertex_shader_sprite_150`: GLSL 1.50 vertex shader that positions a sprite on screen.
pub(crate) const VERTEX_SHADER_SPRITE_150: &[&CStr] = &[
    c"#version 150\n",
    c"uniform vec4 sprite;",
    c"uniform vec2 screen;",
    c"in vec2 position, colour_uv;",
    c"out vec2 colour_tex_uv;",
    c"void main() {",
    c"  vec2 size = sprite.zw / screen.xy;",
    c"  vec2 offset = ((2.0 * sprite.xy + sprite.zw) / screen.xy - 1.0) * vec2(1.0, -1.0);",
    c"  colour_tex_uv = colour_uv;",
    c"  gl_Position = vec4(position * size + offset, 0.0, 1.0);",
    c"}",
];

/// `_frag_shader_direct`: fragment shader that reads the fragment colour from a 32bpp texture.
pub(crate) const FRAG_SHADER_DIRECT: &[&CStr] = &[
    c"#version 110\n",
    c"uniform sampler2D colour_tex;",
    c"varying vec2 colour_tex_uv;",
    c"void main() {",
    c"  gl_FragData[0] = texture2D(colour_tex, colour_tex_uv);",
    c"}",
];

/// `_frag_shader_direct_150`: GLSL 1.50 fragment shader that reads the fragment colour from a 32bpp texture.
pub(crate) const FRAG_SHADER_DIRECT_150: &[&CStr] = &[
    c"#version 150\n",
    c"uniform sampler2D colour_tex;",
    c"in vec2 colour_tex_uv;",
    c"out vec4 colour;",
    c"void main() {",
    c"  colour = texture(colour_tex, colour_tex_uv);",
    c"}",
];

/// `_frag_shader_palette`: fragment shader that performs a palette lookup to read the colour from an 8bpp texture.
pub(crate) const FRAG_SHADER_PALETTE: &[&CStr] = &[
    c"#version 110\n",
    c"uniform sampler2D colour_tex;",
    c"uniform sampler1D palette;",
    c"varying vec2 colour_tex_uv;",
    c"void main() {",
    c"  float idx = texture2D(colour_tex, colour_tex_uv).r;",
    c"  gl_FragData[0] = texture1D(palette, idx);",
    c"}",
];

/// `_frag_shader_palette_150`: GLSL 1.50 fragment shader that performs a palette lookup to read the colour from an 8bpp texture.
pub(crate) const FRAG_SHADER_PALETTE_150: &[&CStr] = &[
    c"#version 150\n",
    c"uniform sampler2D colour_tex;",
    c"uniform sampler1D palette;",
    c"in vec2 colour_tex_uv;",
    c"out vec4 colour;",
    c"void main() {",
    c"  float idx = texture(colour_tex, colour_tex_uv).r;",
    c"  colour = texture(palette, idx);",
    c"}",
];

/// `_frag_shader_rgb_mask_blend`: fragment shader that performs a palette lookup to read the colour from an 8bpp texture.
pub(crate) const FRAG_SHADER_RGB_MASK_BLEND: &[&CStr] = with_remap_func![
    c"#version 110\n",
    c"#extension GL_ATI_shader_texture_lod: enable\n",
    c"#extension GL_ARB_shader_texture_lod: enable\n",
    c"uniform sampler2D colour_tex;",
    c"uniform sampler1D palette;",
    c"uniform sampler2D remap_tex;",
    c"uniform bool rgb;",
    c"uniform float zoom;",
    c"varying vec2 colour_tex_uv;",
    c"",
    remap_func,
    c"",
    c"void main() {",
    c"  float idx = texture2DLod(remap_tex, colour_tex_uv, zoom).r;",
    c"  vec4 remap_col = texture1D(palette, idx);",
    c"  vec4 rgb_col = texture2DLod(colour_tex, colour_tex_uv, zoom);",
    c"",
    c"  gl_FragData[0].a = rgb ? rgb_col.a : remap_col.a;",
    c"  gl_FragData[0].rgb = idx > 0.0 ? adj_brightness(remap_col.rgb, max3(rgb_col.rgb)) : rgb_col.rgb;",
    c"}",
];

/// `_frag_shader_rgb_mask_blend_150`: GLSL 1.50 fragment shader that performs a palette lookup to read the colour from an 8bpp texture.
pub(crate) const FRAG_SHADER_RGB_MASK_BLEND_150: &[&CStr] = with_remap_func![
    c"#version 150\n",
    c"uniform sampler2D colour_tex;",
    c"uniform sampler1D palette;",
    c"uniform sampler2D remap_tex;",
    c"uniform float zoom;",
    c"uniform bool rgb;",
    c"in vec2 colour_tex_uv;",
    c"out vec4 colour;",
    c"",
    remap_func,
    c"",
    c"void main() {",
    c"  float idx = textureLod(remap_tex, colour_tex_uv, zoom).r;",
    c"  vec4 remap_col = texture(palette, idx);",
    c"  vec4 rgb_col = textureLod(colour_tex, colour_tex_uv, zoom);",
    c"",
    c"  colour.a = rgb ? rgb_col.a : remap_col.a;",
    c"  colour.rgb = idx > 0.0 ? adj_brightness(remap_col.rgb, max3(rgb_col.rgb)) : rgb_col.rgb;",
    c"}",
];

/// `_frag_shader_sprite_blend`: fragment shader that performs a palette lookup to read the colour from a sprite texture.
pub(crate) const FRAG_SHADER_SPRITE_BLEND: &[&CStr] = with_remap_func![
    c"#version 110\n",
    c"#extension GL_ATI_shader_texture_lod: enable\n",
    c"#extension GL_ARB_shader_texture_lod: enable\n",
    c"uniform sampler2D colour_tex;",
    c"uniform sampler1D palette;",
    c"uniform sampler2D remap_tex;",
    c"uniform sampler1D pal;",
    c"uniform float zoom;",
    c"uniform bool rgb;",
    c"uniform bool crash;",
    c"varying vec2 colour_tex_uv;",
    c"",
    remap_func,
    c"",
    c"void main() {",
    c"  float idx = texture2DLod(remap_tex, colour_tex_uv, zoom).r;",
    c"  float r = texture1D(pal, idx).r;",
    c"  vec4 remap_col = texture1D(palette, idx);",
    c"  vec4 rgb_col = texture2DLod(colour_tex, colour_tex_uv, zoom);",
    c"",
    c"  if (crash && idx == 0.0) rgb_col.rgb = vec2(dot(rgb_col.rgb, vec3(0.199325561523, 0.391342163085, 0.076004028320)), 0.0).rrr;",
    c"  gl_FragData[0].a = rgb && (r > 0.0 || idx == 0.0) ? rgb_col.a : remap_col.a;",
    c"  gl_FragData[0].rgb = idx > 0.0 ? adj_brightness(remap_col.rgb, max3(rgb_col.rgb)) : rgb_col.rgb;",
    c"}",
];

/// `_frag_shader_sprite_blend_150`: GLSL 1.50 fragment shader that performs a palette lookup to read the colour from a sprite texture.
pub(crate) const FRAG_SHADER_SPRITE_BLEND_150: &[&CStr] = with_remap_func![
    c"#version 150\n",
    c"uniform sampler2D colour_tex;",
    c"uniform sampler1D palette;",
    c"uniform sampler2D remap_tex;",
    c"uniform sampler1D pal;",
    c"uniform float zoom;",
    c"uniform bool rgb;",
    c"uniform bool crash;",
    c"in vec2 colour_tex_uv;",
    c"out vec4 colour;",
    c"",
    remap_func,
    c"",
    c"void main() {",
    c"  float idx =  textureLod(remap_tex, colour_tex_uv, zoom).r;",
    c"  float r = texture(pal, idx).r;",
    c"  vec4 remap_col = texture(palette, r);",
    c"  vec4 rgb_col = textureLod(colour_tex, colour_tex_uv, zoom);",
    c"",
    c"  if (crash && idx == 0.0) rgb_col.rgb = vec2(dot(rgb_col.rgb, vec3(0.199325561523, 0.391342163085, 0.076004028320)), 0.0).rrr;",
    c"  colour.a = rgb && (r > 0.0 || idx == 0.0) ? rgb_col.a : remap_col.a;",
    c"  colour.rgb = idx > 0.0 ? adj_brightness(remap_col.rgb, max3(rgb_col.rgb)) : rgb_col.rgb;",
    c"}",
];
