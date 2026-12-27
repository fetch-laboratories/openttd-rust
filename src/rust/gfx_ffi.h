/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file gfx_ffi.h The screen, the cursor, and the drawing of shapes, sprites and text, which Rust owns (`gfx_func.rs`). */
#ifndef RUST_GFX_FFI_H
#define RUST_GFX_FFI_H
#include <cstddef>
#include <cstdint>
#include "../gfx_type.h"
#include "abi-record-gfx_text.h"
#include "byte_span_ffi.h"
#include "call_ffi.h"
extern "C" {
extern uint8_t _dirkeys;            ///< 1 = left, 2 = up, 4 = right, 8 = down
extern bool _fullscreen;
extern uint8_t _support8bpp;
extern CursorVars _cursor;
extern bool _ctrl_pressed;          ///< Is Ctrl pressed?
extern bool _shift_pressed;         ///< Is Shift pressed?
extern uint16_t _game_speed;        ///< Current game-speed; 100 is 1x, 0 is infinite.
extern bool _left_button_down;      ///< Is left mouse button pressed?
extern bool _left_button_clicked;   ///< Is left mouse button clicked?
extern bool _right_button_down;     ///< Is right mouse button pressed?
extern bool _right_button_clicked;  ///< Is right mouse button clicked?
extern DrawPixelInfo _screen;
extern bool _screen_disable_anim;   ///< Disable palette animation (important for 32bpp-anim blitter during giant screenshot)
extern DrawPixelInfo *_cur_dpi;
extern uint _dirty_block_colour;    ///< The colour of the dirty blocks that are shown.
extern const PixelColour _string_colourmap[17]; ///< Colour mapping for #TextColour.

void OPENTTD_RUST_CALL openttd_rust_add_dirty_block(int32_t left, int32_t top, int32_t right, int32_t bottom);
uint8_t OPENTTD_RUST_CALL openttd_rust_adjust_gui_zoom(bool automatic);
void OPENTTD_RUST_CALL openttd_rust_change_game_speed(bool enable_fast_forward);
void OPENTTD_RUST_CALL openttd_rust_cursor_tick();
void OPENTTD_RUST_CALL openttd_rust_draw_box(int32_t x, int32_t y, const Point *edges);
void OPENTTD_RUST_CALL openttd_rust_draw_char_centered(uint32_t c, const Rect *r, uint16_t colour);
void OPENTTD_RUST_CALL openttd_rust_draw_dirty_blocks();
void OPENTTD_RUST_CALL openttd_rust_draw_mouse_cursor();
void OPENTTD_RUST_CALL openttd_rust_draw_rect_outline(const Rect *r, uint8_t colour, int32_t width, int32_t dash);
void OPENTTD_RUST_CALL openttd_rust_draw_sprite(uint32_t img, uint32_t pal, int32_t x, int32_t y, const SubSprite *sub, int8_t zoom);
void OPENTTD_RUST_CALL openttd_rust_draw_sprite_ignore_padding(uint32_t img, uint32_t pal, const Rect *r, uint8_t align);
void OPENTTD_RUST_CALL openttd_rust_draw_sprite_viewport(uint32_t img, uint32_t pal, int32_t x, int32_t y, const SubSprite *sub);
int32_t OPENTTD_RUST_CALL openttd_rust_draw_string(int32_t left, int32_t right, int32_t top, OpenTTDByteSpan str, const TextStyle *style);
int32_t OPENTTD_RUST_CALL openttd_rust_draw_string_multi_line(const Rect *r, OpenTTDByteSpan str, const TextStyle *style);
uint8_t OPENTTD_RUST_CALL openttd_rust_draw_string_multi_line_with_clipping(const Rect *r, OpenTTDByteSpan str, const TextStyle *style);
uint8_t OPENTTD_RUST_CALL openttd_rust_fill_draw_pixel_info(DrawPixelInfo *n, int32_t left, int32_t top, int32_t width, int32_t height);
void OPENTTD_RUST_CALL openttd_rust_get_scaled_sprite_size(uint32_t sprid, Dimension *size);
void OPENTTD_RUST_CALL openttd_rust_get_sprite_size(uint32_t sprid, Point *offset, int8_t zoom, Dimension *size);
void OPENTTD_RUST_CALL openttd_rust_get_square_scaled_sprite_size(uint32_t sprid, Dimension *size);
void OPENTTD_RUST_CALL openttd_rust_get_string_bounding_box(OpenTTDByteSpan str, FontSize start_fontsize, Dimension *size);
int32_t OPENTTD_RUST_CALL openttd_rust_get_string_height(OpenTTDByteSpan str, int32_t maxw, FontSize fontsize);
int32_t OPENTTD_RUST_CALL openttd_rust_get_string_line_count(OpenTTDByteSpan str, int32_t maxw);
void OPENTTD_RUST_CALL openttd_rust_get_string_list_bounding_box(const uint32_t *list, size_t count, FontSize fontsize, Dimension *size);
uint32_t OPENTTD_RUST_CALL openttd_rust_get_string_list_width(const uint32_t *list, size_t count, FontSize fontsize);
void OPENTTD_RUST_CALL openttd_rust_gfx_draw_line(int32_t x, int32_t y, int32_t x2, int32_t y2, uint8_t colour, int32_t width, int32_t dash);
void OPENTTD_RUST_CALL openttd_rust_gfx_fill_polygon(const Point *shape, size_t count, uint32_t colour, uint8_t mode);
void OPENTTD_RUST_CALL openttd_rust_gfx_fill_rect(int32_t left, int32_t top, int32_t right, int32_t bottom, uint32_t colour, uint8_t mode);
void OPENTTD_RUST_CALL openttd_rust_gfx_scroll(int32_t left, int32_t top, int32_t width, int32_t height, int32_t xo, int32_t yo);
void OPENTTD_RUST_CALL openttd_rust_handle_ctrl_changed();
void OPENTTD_RUST_CALL openttd_rust_handle_text_input(OpenTTDByteSpan str, bool marked, const size_t *caret);
void OPENTTD_RUST_CALL openttd_rust_handle_keypress(uint32_t keycode, uint32_t key);
void OPENTTD_RUST_CALL openttd_rust_handle_mouse_events();
void OPENTTD_RUST_CALL openttd_rust_mark_whole_screen_dirty();
void OPENTTD_RUST_CALL openttd_rust_redraw_screen_rect(int32_t left, int32_t top, int32_t right, int32_t bottom);
void OPENTTD_RUST_CALL openttd_rust_screen_size_changed();
void OPENTTD_RUST_CALL openttd_rust_set_animated_mouse_cursor(const AnimCursor *table, size_t count);
/** Replace all sprites of the cursor, and update its size. */
void OPENTTD_RUST_CALL openttd_rust_set_cursor_sprites(const CursorSprite *sprites, size_t count);
void OPENTTD_RUST_CALL openttd_rust_set_mouse_cursor(uint32_t sprite, uint32_t pal);
void OPENTTD_RUST_CALL openttd_rust_set_mouse_cursor_busy(bool busy);
void OPENTTD_RUST_CALL openttd_rust_undraw_mouse_cursor();
uint8_t OPENTTD_RUST_CALL openttd_rust_update_cursor_position(int32_t x, int32_t y);
void OPENTTD_RUST_CALL openttd_rust_update_gui_zoom();
void OPENTTD_RUST_CALL openttd_rust_update_windows();
}
#endif /* RUST_GFX_FFI_H */
