/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The mouse cursor: its position, its sprites and their animation, and drawing it.

use super::screen::{draw_to_screen, gui_zoom, screen};
use super::sprites::draw_sprite;
use crate::bitmath_func::gb;
use crate::blitter::current_blitter;
use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::gfx_type::{
    AnimCursor, CursorID, CursorSprite, CursorVarsRecord, PalSpriteID, PaletteID, SpriteType,
};
use crate::gfxinit;
use crate::industrytype::NativeVec;
use crate::services::ffi_slice;
use crate::services_assert::native_assert;
use crate::spritecache::{get_max_sprite_id, get_sprite};
use crate::sprites::{PAL_NONE, SPR_CURSOR_MOUSE, SPR_CURSOR_ZZZ, SPRITE_WIDTH};
use crate::zoom_func::un_scale_by_zoom;
use std::cell::{Cell, UnsafeCell};

/// The point that C++ initializes a member to.
const fn origin() -> Cell<Point> {
    Cell::new(Point { x: 0, y: 0 })
}

/// `_cursor`.
#[unsafe(export_name = "_cursor")]
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
static CURSOR: GameState<CursorVarsRecord> = GameState::new(CursorVarsRecord {
    pos: origin(),
    delta: origin(),
    wheel: Cell::new(0),
    fix_at: Cell::new(false),
    wheel_moved: Cell::new(false),
    v_wheel: Cell::new(0.0),
    h_wheel: Cell::new(0.0),
    sprites: UnsafeCell::new(NativeVec::new()),
    total_offs: origin(),
    total_size: origin(),
    draw_pos: origin(),
    draw_size: origin(),
    visible: Cell::new(false),
    dirty: Cell::new(false),
    in_window: Cell::new(false),
    vehchain: Cell::new(false),
});

/// The members of `CursorVars` that only this module uses, and what lies below the cursor.
struct CursorState {
    /// `animate_list`: in case of animated cursor, list of frames
    animate_list: &'static [AnimCursor],
    /// `animate_cur`: in case of animated cursor, the index of the current frame
    animate_cur: usize,
    /// `animate_timeout`: in case of animated cursor, number of ticks to show the current cursor
    animate_timeout: u32,
    /// `_cursor_backup`: the screen below the cursor, as the blitter stored it.
    backup: Vec<u8>,
}

static STATE: GameState<CursorState> = GameState::new(CursorState {
    animate_list: &[],
    animate_cur: 0,
    animate_timeout: 0,
    backup: Vec::new(),
});

/// Use the module's own state. `access` makes no call that leaves this module.
#[expect(unsafe_code, reason = "the one borrow of the module's static")]
fn with_state<R>(access: impl FnOnce(&mut CursorState) -> R) -> R {
    // SAFETY: The contract of `gfx_func`; the borrow ends before anything else runs.
    access(unsafe { &mut *STATE.get() })
}

/// `_cursor`.
#[expect(unsafe_code, reason = "borrows the process-wide record")]
pub(crate) fn cursor() -> &'static CursorVarsRecord {
    // SAFETY: The contract of `gfx_func`: every member is in a cell, so a shared reference
    // permits the writes of both languages.
    unsafe { &*CURSOR.get() }
}

/// The sprite at `index` of `_cursor.sprites`.
#[expect(unsafe_code, reason = "copies an element of the record's vector")]
fn sprite(index: usize) -> Option<CursorSprite> {
    // SAFETY: The contract of `gfx_func`; the borrow ends with the copy.
    unsafe { &*cursor().sprites.get() }.get(index).copied()
}

/// Change `_cursor.sprites`. `change` makes no call that leaves this module.
#[expect(unsafe_code, reason = "the one mutable borrow of the record's vector")]
fn with_sprites(change: impl FnOnce(&mut NativeVec<CursorSprite>)) {
    // SAFETY: The contract of `gfx_func`; the borrow ends before anything else runs.
    change(unsafe { &mut *cursor().sprites.get() });
}

/// Whether the video driver draws the cursor.
fn use_system_cursor() -> bool {
    (gfxinit::services().use_system_cursor)() != 0
}

/// `VideoDriver::GetInstance()->MakeDirty` of the area of the cursor.
fn make_cursor_dirty(pos: Point, size: Point) {
    (crate::blitter::services().make_dirty)(pos.x, pos.y, size.x, size.y);
}

/// `UndrawMouseCursor`.
pub(crate) fn undraw_mouse_cursor() {
    // Don't undraw mouse cursor if it is handled by the video driver.
    if use_system_cursor() {
        return;
    }

    // Don't undraw the mouse cursor if the screen is not ready
    let screen = screen();
    if screen.dst_ptr.is_null() {
        return;
    }

    let cursor = cursor();
    if cursor.visible.get() {
        let blitter = current_blitter();
        cursor.visible.set(false);
        let (pos, size) = (cursor.draw_pos.get(), cursor.draw_size.get());
        let backup = with_state(|state| state.backup.as_ptr());
        blitter.copy_from_buffer(
            blitter.move_to(screen.dst_ptr, pos.x, pos.y),
            backup.cast(),
            size.x,
            size.y,
        );
        make_cursor_dirty(pos, size);
    }
}

/// The visible part of the cursor along one axis: its first pixel and its number of pixels.
fn visible_range(pos: i32, offs: i32, size: i32, screen: i32) -> Option<(i32, i32)> {
    let mut first = pos.wrapping_add(offs);
    let mut count = size;
    if first < 0 {
        count = count.wrapping_add(first);
        first = 0;
    }
    if first.wrapping_add(count) > screen {
        count = screen.wrapping_sub(first);
    }
    (count > 0).then_some((first, count))
}

/// `DrawMouseCursor`.
pub(crate) fn draw_mouse_cursor() {
    // Don't draw mouse cursor if it is handled by the video driver.
    if use_system_cursor() {
        return;
    }

    // Don't draw the mouse cursor if the screen is not ready
    let screen = screen();
    if screen.dst_ptr.is_null() {
        return;
    }

    let blitter = current_blitter();
    let cursor = cursor();

    // Redraw mouse cursor but only when it's inside the window
    if !cursor.in_window.get() {
        return;
    }

    // Don't draw the mouse cursor if it's already drawn
    if cursor.visible.get() {
        if !cursor.dirty.get() {
            return;
        }
        undraw_mouse_cursor();
    }

    // Determine visible area
    let (pos, offs, size) = (
        cursor.pos.get(),
        cursor.total_offs.get(),
        cursor.total_size.get(),
    );
    let Some((left, width)) = visible_range(pos.x, offs.x, size.x, screen.width) else {
        return;
    };
    let Some((top, height)) = visible_range(pos.y, offs.y, size.y, screen.height) else {
        return;
    };

    let draw_pos = Point { x: left, y: top };
    let draw_size = Point {
        x: width,
        y: height,
    };
    cursor.draw_pos.set(draw_pos);
    cursor.draw_size.set(draw_size);

    let count = blitter.buffer_size(width.cast_unsigned(), height.cast_unsigned());
    let buffer = with_state(|state| {
        // `ReusableBuffer::Allocate`: the buffer might be bigger
        if state.backup.len() < count {
            state.backup.resize(count, 0);
        }
        state.backup.as_mut_ptr()
    });

    // Make backup of stuff below cursor
    blitter.copy_to_buffer(
        blitter.move_to(screen.dst_ptr, left, top),
        buffer.cast(),
        width,
        height,
    );

    // Draw cursor on screen
    draw_to_screen();
    let mut index = 0;
    while let Some(cs) = sprite(index) {
        draw_sprite(
            cs.image.sprite,
            cs.image.pal,
            cursor.pos.get().x.wrapping_add(cs.pos.x),
            cursor.pos.get().y.wrapping_add(cs.pos.y),
            None,
            gui_zoom(),
        );
        index += 1;
    }

    make_cursor_dirty(draw_pos, draw_size);

    cursor.visible.set(true);
    cursor.dirty.set(false);
}

/// `UpdateCursorSize`: update cursor dimension.
/// Called when changing cursor sprite resp. reloading grfs.
#[expect(unsafe_code, reason = "reads the header of a loaded sprite")]
pub(crate) fn update_cursor_size() {
    // Ignore setting any cursor before the sprites are loaded.
    if get_max_sprite_id() == 0 {
        return;
    }

    let cursor = cursor();
    let un_scale_gui = |value: u16| un_scale_by_zoom(value.into(), gui_zoom());
    let un_scale_offs = |value: i16| un_scale_by_zoom(value.into(), gui_zoom());
    let mut index = 0;
    while let Some(cs) = sprite(index) {
        // SAFETY: The sprite cache returned the sprite just now; the borrow ends before the next
        // one is loaded.
        let p = unsafe { &*get_sprite(gb(cs.image.sprite, 0, SPRITE_WIDTH), SpriteType::Normal) };
        let offs = Point {
            x: un_scale_offs(p.x_offs).wrapping_add(cs.pos.x),
            y: un_scale_offs(p.y_offs).wrapping_add(cs.pos.y),
        };
        let size = Point {
            x: un_scale_gui(p.width),
            y: un_scale_gui(p.height),
        };

        if index == 0 {
            // First sprite sets the total.
            cursor.total_offs.set(offs);
            cursor.total_size.set(size);
        } else {
            // Additional sprites expand the total.
            let (old_offs, old_size) = (cursor.total_offs.get(), cursor.total_size.get());
            let right = old_offs
                .x
                .wrapping_add(old_size.x)
                .max(offs.x.wrapping_add(size.x));
            let bottom = old_offs
                .y
                .wrapping_add(old_size.y)
                .max(offs.y.wrapping_add(size.y));
            let new_offs = Point {
                x: offs.x.min(old_offs.x),
                y: offs.y.min(old_offs.y),
            };
            cursor.total_offs.set(new_offs);
            cursor.total_size.set(Point {
                x: right.wrapping_sub(new_offs.x),
                y: bottom.wrapping_sub(new_offs.y),
            });
        }
        index += 1;
    }

    cursor.dirty.set(true);
}

/// `SetCursorSprite`: switch cursor to different sprite. `pal` is the palette to use for
/// recolouring.
fn set_cursor_sprite(cursor: CursorID, pal: PaletteID) {
    let image = PalSpriteID {
        sprite: cursor,
        pal,
    };
    if sprite(1).is_none() && sprite(0).is_some_and(|cs| cs.image == image) {
        return;
    }

    with_sprites(|sprites| {
        sprites.clear();
        sprites.push(CursorSprite {
            image,
            pos: Point { x: 0, y: 0 },
        });
    });

    update_cursor_size();
}

/// `_cursor.sprites[0]`, which every cursor has.
fn first_sprite() -> CursorSprite {
    let first = sprite(0);
    native_assert!(first.is_some());
    first.expect("a cursor has a sprite once the windows exist")
}

/// `SwitchAnimatedCursor`.
fn switch_animated_cursor() {
    let frame = with_state(|state| {
        if state.animate_cur == state.animate_list.len() {
            state.animate_cur = 0;
        }
        state.animate_list[state.animate_cur]
    });

    set_cursor_sprite(frame.sprite, first_sprite().image.pal);

    with_state(|state| {
        state.animate_timeout = frame.display_time.into();
        state.animate_cur += 1;
    });
}

/// `CursorTick`.
pub(crate) fn cursor_tick() {
    let switch = with_state(|state| {
        if state.animate_timeout == 0 {
            return false;
        }
        state.animate_timeout -= 1;
        state.animate_timeout == 0
    });
    if switch {
        switch_animated_cursor();
    }
}

/// `SetMouseCursorBusy`: set or unset the ZZZ cursor.
pub(crate) fn set_mouse_cursor_busy(busy: bool) {
    let sprite = first_sprite().image.sprite;
    if busy {
        if sprite == SPR_CURSOR_MOUSE {
            set_mouse_cursor(SPR_CURSOR_ZZZ, PAL_NONE);
        }
    } else if sprite == SPR_CURSOR_ZZZ {
        set_mouse_cursor(SPR_CURSOR_MOUSE, PAL_NONE);
    }
}

/// `SetMouseCursor`: assign a single non-animated sprite to the cursor. `pal` is the palette to
/// use for recolouring.
pub(crate) fn set_mouse_cursor(sprite: CursorID, pal: PaletteID) {
    // Turn off animation
    with_state(|state| state.animate_timeout = 0);
    // Set cursor
    set_cursor_sprite(sprite, pal);
}

/// `SetAnimatedMouseCursor`: assign an animation to the cursor. `table` is the array of
/// animation states.
pub(crate) fn set_animated_mouse_cursor(table: &'static [AnimCursor]) {
    let mut first = first_sprite();
    with_state(|state| {
        state.animate_list = table;
        state.animate_cur = table.len();
    });
    first.image.pal = PAL_NONE;
    with_sprites(|sprites| sprites[0] = first);
    switch_animated_cursor();
}

/// `CursorVars::UpdateCursorPositionRelative`: update cursor position based on a relative change.
fn update_cursor_position_relative(delta_x: i32, delta_y: i32) {
    let cursor = cursor();
    native_assert!(cursor.fix_at.get());

    cursor.delta.set(Point {
        x: delta_x,
        y: delta_y,
    });
}

/// `CursorVars::UpdateCursorPosition`: update cursor position on mouse movement. True, if the OS
/// cursor position should be warped back to `pos`.
fn update_cursor_position(x: i32, y: i32) -> bool {
    let cursor = cursor();
    let new = Point { x, y };
    let pos = cursor.pos.get();
    let delta = Point {
        x: x.wrapping_sub(pos.x),
        y: y.wrapping_sub(pos.y),
    };
    cursor.delta.set(delta);

    if cursor.fix_at.get() {
        return delta.x != 0 || delta.y != 0;
    } else if pos != new {
        cursor.dirty.set(true);
        cursor.pos.set(new);
    }

    false
}

/// `CursorTick`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cursor_tick() {
    cursor_tick();
}

/// `DrawMouseCursor`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_mouse_cursor() {
    draw_mouse_cursor();
}

/// `SetAnimatedMouseCursor`.
///
/// # Safety
/// `table` has `count` elements that live for the process and never change.
#[expect(unsafe_code, reason = "a C ABI export that borrows a constant table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_set_animated_mouse_cursor(
    table: *const AnimCursor,
    count: usize,
) {
    // SAFETY: This function's contract.
    set_animated_mouse_cursor(unsafe { ffi_slice(table, count) });
}

/// `_cursor.sprites` = these, which may be several, and `UpdateCursorSize`.
///
/// # Safety
/// `sprites` has `count` elements that live for the call.
#[expect(unsafe_code, reason = "a C ABI export that borrows its sprites")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_set_cursor_sprites(
    sprites: *const CursorSprite,
    count: usize,
) {
    // SAFETY: This function's contract, and that of `gfx_func`: nothing borrows the vector.
    unsafe { NativeVec::assign(cursor().sprites.get(), sprites, count) };
    update_cursor_size();
}

/// `SetMouseCursor`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_mouse_cursor(sprite: CursorID, pal: PaletteID) {
    set_mouse_cursor(sprite, pal);
}

/// `SetMouseCursorBusy`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_mouse_cursor_busy(busy: bool) {
    set_mouse_cursor_busy(busy);
}

/// `UndrawMouseCursor`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_undraw_mouse_cursor() {
    undraw_mouse_cursor();
}

/// `CursorVars::UpdateCursorPosition` of `_cursor`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_update_cursor_position(x: i32, y: i32) -> u8 {
    update_cursor_position(x, y).into()
}

/// `CursorVars::UpdateCursorPositionRelative` of `_cursor`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_update_cursor_position_relative(delta_x: i32, delta_y: i32) {
    update_cursor_position_relative(delta_x, delta_y);
}
