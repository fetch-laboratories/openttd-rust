/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The screen and the area that is drawn to, the blocks of the screen that need a repaint, the
//! interface scale, and the state of the keys and the mouse buttons.

pub(crate) mod opengl;

use super::cursor::{cursor, undraw_mouse_cursor, update_cursor_size};
use super::load_string_width_table;
use crate::backup_type::CurDpiBackup;
use crate::blitter::{ScrollArea, current_blitter};
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::driver::CUR_RESOLUTION;
use crate::fontcache::clear_font_caches;
use crate::game_state::GameState;
use crate::geometry_type::{Rect, rect_height, rect_width};
use crate::gfx_type::{DrawPixelInfo, FontSizes, Support8bpp};
use crate::gfxinit;
use crate::math::{ceil_div, clamp};
use crate::network_chat_gui::network_undraw_chat_message_if_networking;
use crate::raw_field::read_field;
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::raw_field::write_field;
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::spritecache::gfx_clear_font_sprite_cache;
use crate::window::draw_overlapped_window_for_all;
use crate::window::opening::{re_init_all_windows, rescale_windows};
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::window::placing::relocate_all_windows;
use crate::window_gui::setup_widget_dimensions;
use crate::zoom_func::scale_gui_trad;
use crate::zoom_type::{MAX_INTERFACE_SCALE, MIN_INTERFACE_SCALE, ZoomLevel};
use std::sync::atomic::{AtomicU16, Ordering};

/// Declare the variables of `gfx_func.h` and `zoom_type.h` that both languages use in place, each
/// under its C++ name.
macro_rules! globals {
    ($($(#[$doc:meta])* $name:ident ($cpp:literal): $type:ty = $value:expr;)+) => {$(
        $(#[$doc])*
        #[unsafe(export_name = $cpp)]
        #[expect(unsafe_code, reason = "exports the storage under its C++ name")]
        pub(crate) static $name: GameState<$type> = GameState::new($value);
    )+};
}
/// `_dirkeys`: 1 = left, 2 = up, 4 = right, 8 = down.
pub(crate) static DIRKEYS: GameState<u8> = GameState::new(0);
/// `_right_button_down`: is right mouse button pressed?
pub(crate) static RIGHT_BUTTON_DOWN: GameState<bool> = GameState::new(false);
/// `_right_button_clicked`: is right mouse button clicked?
pub(crate) static RIGHT_BUTTON_CLICKED: GameState<bool> = GameState::new(false);

globals! {
    /// `_fullscreen`.
    FULLSCREEN ("_fullscreen"): bool = false;
    /// `_support8bpp`.
    SUPPORT8BPP ("_support8bpp"): Support8bpp = Support8bpp::S8BPP_NONE;
    /// `_ctrl_pressed`: is Ctrl pressed?
    CTRL_PRESSED ("_ctrl_pressed"): bool = false;
    /// `_shift_pressed`: is Shift pressed?
    SHIFT_PRESSED ("_shift_pressed"): bool = false;
    /// `_game_speed`: current game-speed; 100 is 1x, 0 is infinite. The game thread reads it
    /// without the game-state mutex.
    GAME_SPEED ("_game_speed"): u16 = 100;
    /// `_left_button_down`: is left mouse button pressed?
    LEFT_BUTTON_DOWN ("_left_button_down"): bool = false;
    /// `_left_button_clicked`: is left mouse button clicked?
    LEFT_BUTTON_CLICKED ("_left_button_clicked"): bool = false;
    /// `_screen`.
    SCREEN ("_screen"): DrawPixelInfo = DrawPixelInfo {
        dst_ptr: std::ptr::null_mut(),
        left: 0,
        top: 0,
        width: 0,
        height: 0,
        pitch: 0,
        zoom: ZoomLevel::Min,
    };
    /// `_screen_disable_anim`: disable palette animation (important for 32bpp-anim blitter during
    /// giant screenshot)
    SCREEN_DISABLE_ANIM ("_screen_disable_anim"): bool = false;
    /// `_cur_dpi`: where the drawing goes, a record that lives while this points at it.
    CUR_DPI ("_cur_dpi"): *mut DrawPixelInfo = std::ptr::null_mut();
    /// `_gui_zoom`: GUI Zoom level
    GUI_ZOOM ("_gui_zoom"): ZoomLevel = ZoomLevel::Normal;
    /// `_font_zoom`: sprite font Zoom level (not clamped)
    FONT_ZOOM ("_font_zoom"): ZoomLevel = ZoomLevel::Normal;
    /// `_gui_scale`: GUI scale, 100 is 100%.
    GUI_SCALE ("_gui_scale"): i32 = MIN_INTERFACE_SCALE;
    /// `_gui_scale_cfg`: GUI scale in config.
    GUI_SCALE_CFG ("_gui_scale_cfg"): i32 = 0;
    /// `_dirty_block_colour`: the colour of the dirty blocks that are shown.
    DIRTY_BLOCK_COLOUR ("_dirty_block_colour"): u32 = 0;
}

/// Declare a load of each of these variables, with this visibility.
macro_rules! loads {
    ($vis:vis, $($(#[$doc:meta])* $function:ident: $type:ty = $name:ident;)+) => {$(
        $(#[$doc])*
        #[expect(unsafe_code, reason = "one load of a variable of this module")]
        #[must_use]
        $vis fn $function() -> $type {
            // SAFETY: The contract of `gfx_func`; the load takes no reference.
            unsafe { $name.get().read() }
        }
    )+};
}
loads! {
    pub,
    /// `_ctrl_pressed`: is Ctrl pressed?
    ctrl_pressed: bool = CTRL_PRESSED;
    /// `_fullscreen`.
    fullscreen: bool = FULLSCREEN;
    /// `_gui_scale`: GUI scale, 100 is 100%.
    gui_scale: i32 = GUI_SCALE;
    /// `_gui_scale_cfg`: GUI scale in config.
    gui_scale_cfg: i32 = GUI_SCALE_CFG;
    /// `_gui_zoom`: GUI zoom level.
    gui_zoom: ZoomLevel = GUI_ZOOM;
    /// `_shift_pressed`: is Shift pressed?
    shift_pressed: bool = SHIFT_PRESSED;
    /// `_left_button_clicked`: is left mouse button clicked?
    left_button_clicked: bool = LEFT_BUTTON_CLICKED;
    /// `_left_button_down`: is left mouse button pressed?
    left_button_down: bool = LEFT_BUTTON_DOWN;
    /// `_right_button_down`: is right mouse button pressed?
    right_button_down: bool = RIGHT_BUTTON_DOWN;
}
loads! {
    pub(crate),
    /// `_dirkeys`: 1 = left, 2 = up, 4 = right, 8 = down
    dirkeys: u8 = DIRKEYS;
    /// `_dirty_block_colour`: the colour of the dirty blocks that are shown.
    dirty_block_colour: u32 = DIRTY_BLOCK_COLOUR;
    /// `_font_zoom`: sprite font zoom level (not clamped).
    font_zoom: ZoomLevel = FONT_ZOOM;
    /// `_right_button_clicked`: is right mouse button clicked?
    right_button_clicked: bool = RIGHT_BUTTON_CLICKED;
    /// A copy of `_screen`, for the thread that draws alone, which also stores its `dst_ptr`.
    screen: DrawPixelInfo = SCREEN;
    /// `_screen_disable_anim`.
    screen_disable_anim: bool = SCREEN_DISABLE_ANIM;
    /// `_support8bpp`.
    support8bpp: Support8bpp = SUPPORT8BPP;
}

/// `_gui_scale_cfg = value`.
#[expect(unsafe_code, reason = "one store of a variable of this module")]
pub fn set_gui_scale_cfg(value: i32) {
    // SAFETY: The contract of `gfx_func`; the store takes no reference.
    unsafe { GUI_SCALE_CFG.get().write(value) };
}

/// `_left_button_clicked = clicked`.
#[expect(unsafe_code, reason = "one store of a variable of this module")]
pub fn set_left_button_clicked(clicked: bool) {
    // SAFETY: The contract of `gfx_func`; the store takes no reference.
    unsafe { LEFT_BUTTON_CLICKED.get().write(clicked) };
}

/// `_left_button_down = down`, for video drivers and Windows messages.
#[cfg(any(
    windows,
    all(not(openttd_dedicated), any(feature = "sdl2", feature = "allegro"))
))]
#[expect(unsafe_code, reason = "one store of a variable of this module")]
pub(crate) fn set_left_button_down(down: bool) {
    // SAFETY: The contract of `gfx_func`; the store takes no reference.
    unsafe { LEFT_BUTTON_DOWN.get().write(down) };
}

/// `_right_button_down = down`.
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
#[expect(unsafe_code, reason = "one store of a variable of this module")]
pub(crate) fn set_right_button_down(down: bool) {
    // SAFETY: The contract of `gfx_func`; the store takes no reference.
    unsafe { RIGHT_BUTTON_DOWN.get().write(down) };
}

/// `_right_button_clicked = clicked`.
#[expect(unsafe_code, reason = "one store of a variable of this module")]
pub(crate) fn set_right_button_clicked(clicked: bool) {
    // SAFETY: The contract of `gfx_func`; the store takes no reference.
    unsafe { RIGHT_BUTTON_CLICKED.get().write(clicked) };
}

/// `_ctrl_pressed = pressed`.
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
#[expect(unsafe_code, reason = "one store of a variable of this module")]
pub(crate) fn set_ctrl_pressed(pressed: bool) {
    // SAFETY: The contract of `gfx_func`; the store takes no reference.
    unsafe { CTRL_PRESSED.get().write(pressed) };
}

/// `_dirkeys = dirkeys`.
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
#[expect(unsafe_code, reason = "one store of a variable of this module")]
pub(crate) fn set_dirkeys(dirkeys: u8) {
    // SAFETY: The contract of `gfx_func`; the store takes no reference.
    unsafe { DIRKEYS.get().write(dirkeys) };
}

/// `_fullscreen = fullscreen`.
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
#[expect(unsafe_code, reason = "one store of a variable of this module")]
pub(crate) fn set_fullscreen(fullscreen: bool) {
    // SAFETY: The contract of `gfx_func`; the store takes no reference.
    unsafe { FULLSCREEN.get().write(fullscreen) };
}

/// Press or release Ctrl and the left mouse button for a test.
#[cfg(test)]
#[expect(unsafe_code, reason = "stores of variables of this module")]
pub(crate) fn set_ctrl_and_left_button(ctrl: bool, left_button: bool) {
    // SAFETY: The contract of `gfx_func`; the stores take no reference.
    unsafe {
        CTRL_PRESSED.get().write(ctrl);
        LEFT_BUTTON_DOWN.get().write(left_button);
    }
}

/// Press or release the right mouse button for a test.
#[cfg(test)]
#[expect(unsafe_code, reason = "stores of variables of this module")]
pub(crate) fn press_right_button(down: bool) {
    // SAFETY: The contract of `gfx_func`; the stores take no reference.
    unsafe {
        RIGHT_BUTTON_DOWN.get().write(down);
        RIGHT_BUTTON_CLICKED.get().write(down);
    }
}

/// `_shift_pressed = pressed`.
#[cfg(any(
    test,
    all(
        not(openttd_dedicated),
        any(windows, feature = "sdl2", feature = "allegro")
    )
))]
#[expect(unsafe_code, reason = "one store of a variable of this module")]
pub(crate) fn set_shift_pressed(pressed: bool) {
    // SAFETY: The contract of `gfx_func`; the store takes no reference.
    unsafe { SHIFT_PRESSED.get().write(pressed) }
}

/// The address of `_screen`, of which a reader loads one field at a time.
pub(crate) const fn screen_address() -> *mut DrawPixelInfo {
    SCREEN.get()
}

/// `_screen.width` and `_screen.height`.
#[expect(unsafe_code, reason = "field-sized loads of this module's variable")]
#[must_use]
pub fn screen_size() -> (i32, i32) {
    let screen = SCREEN.get();
    (read_field!(screen, width), read_field!(screen, height))
}

/// `_screen.pitch`.
#[expect(unsafe_code, reason = "a field-sized load of this module's variable")]
pub(crate) fn screen_pitch() -> i32 {
    read_field!(SCREEN.get(), pitch)
}

/// `_screen.dst_ptr`.
#[expect(unsafe_code, reason = "a field-sized load of this module's variable")]
pub(crate) fn screen_dst_ptr() -> *mut std::ffi::c_void {
    read_field!(SCREEN.get(), dst_ptr)
}

/// A copy of `*_cur_dpi`.
#[expect(unsafe_code, reason = "copies the record the drawing goes to")]
pub(crate) fn cur_dpi() -> DrawPixelInfo {
    // SAFETY: The contract of `gfx_func`: `_cur_dpi` points at a live record whenever anything
    // is drawn; the copy takes no reference.
    unsafe { CUR_DPI.get().read().read() }
}

/// `_cur_dpi`: the address of the record the drawing goes to.
#[expect(unsafe_code, reason = "a load of this module's variable")]
pub(crate) fn cur_dpi_address() -> *mut DrawPixelInfo {
    // SAFETY: The contract of `gfx_func`; one load.
    unsafe { CUR_DPI.get().read() }
}

/// `*_cur_dpi = dpi`: change where the drawing goes, in the record that a caller made for it.
#[expect(unsafe_code, reason = "writes the record the drawing goes to")]
pub(crate) fn set_cur_dpi(dpi: DrawPixelInfo) {
    // SAFETY: The contract of `gfx_func`: `_cur_dpi` points at a live record; the store takes no
    // reference.
    unsafe { CUR_DPI.get().read().write(dpi) };
}

/// Point `_cur_dpi` at a record that lives until it points elsewhere, and return the old one.
#[expect(unsafe_code, reason = "a store to this module's variable")]
pub(crate) fn replace_cur_dpi(dpi: *mut DrawPixelInfo) -> *mut DrawPixelInfo {
    // SAFETY: The contract of `gfx_func`.
    unsafe { CUR_DPI.get().replace(dpi) }
}

/// `_cur_dpi = &_screen`.
#[expect(unsafe_code, reason = "a store to this module's variable")]
pub(crate) fn draw_to_screen() {
    // SAFETY: The contract of `gfx_func`.
    unsafe { CUR_DPI.get().write(SCREEN.get()) };
}

/// The `AutoRestoreBackup`s with which a screenshot draws elsewhere than on the screen: of
/// `_screen`, `_screen_disable_anim` and `_cur_dpi`. All three are restored when it goes out of
/// scope.
#[must_use]
pub(crate) struct ScreenBackup {
    screen: DrawPixelInfo,
    disable_anim: bool,
    _dpi: CurDpiBackup,
}

impl ScreenBackup {
    /// Draw to `screen`, without palette animation, through the record `dpi`, which outlives this.
    #[expect(unsafe_code, reason = "stores to this module's variables")]
    pub(crate) fn draw_without_animation(screen: DrawPixelInfo, dpi: *mut DrawPixelInfo) -> Self {
        // SAFETY: The contract of `gfx_func`; the stores take no reference.
        unsafe {
            Self {
                screen: SCREEN.get().replace(screen),
                disable_anim: SCREEN_DISABLE_ANIM.get().replace(true),
                _dpi: CurDpiBackup::with(dpi),
            }
        }
    }
}

impl Drop for ScreenBackup {
    #[expect(unsafe_code, reason = "stores to this module's variables")]
    fn drop(&mut self) {
        // SAFETY: As above.
        unsafe {
            SCREEN_DISABLE_ANIM.get().write(self.disable_anim);
            SCREEN.get().write(self.screen);
        }
    }
}

/// Set `_support8bpp`, as the settings do.
#[cfg(test)]
#[expect(unsafe_code, reason = "a store to this module's variable")]
pub(crate) fn set_support8bpp(value: Support8bpp) {
    // SAFETY: The contract of `gfx_func`.
    unsafe { SUPPORT8BPP.get().write(value) };
}

/// Set `_screen_disable_anim` and return its old value.
#[cfg(test)]
#[expect(unsafe_code, reason = "a store to this module's variable")]
pub(crate) fn replace_screen_disable_anim(value: bool) -> bool {
    // SAFETY: The contract of `gfx_func`.
    unsafe { SCREEN_DISABLE_ANIM.get().replace(value) }
}

const DIRTY_BLOCK_HEIGHT: i32 = 8;
const DIRTY_BLOCK_WIDTH: i32 = 64;

/// The blocks of the screen that need a repaint.
struct DirtyBlocks {
    /// `_dirty_blocks_per_row`.
    per_row: usize,
    /// `_dirty_blocks_per_column`.
    per_column: usize,
    /// `_dirty_blocks`: nonzero for a dirty block, column by column.
    blocks: Vec<u8>,
    /// `_invalid_rect`: the rect for repaint.
    ///
    /// This rectangle defines the area which should be repaint by the video driver.
    invalid_rect: Rect,
}

static DIRTY_BLOCKS: GameState<DirtyBlocks> = GameState::new(DirtyBlocks {
    per_row: 0,
    per_column: 0,
    blocks: Vec::new(),
    invalid_rect: Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    },
});

/// Use the dirty blocks. `access` makes no call that leaves this module.
#[expect(unsafe_code, reason = "the one borrow of the module's static")]
fn with_dirty_blocks<R>(access: impl FnOnce(&mut DirtyBlocks) -> R) -> R {
    // SAFETY: The contract of `gfx_func`; the borrow ends before anything else runs.
    access(unsafe { &mut *DIRTY_BLOCKS.get() })
}

/// A count of blocks as an index.
#[expect(
    clippy::cast_sign_loss,
    reason = "a coordinate within the screen, which is not negative"
)]
const fn index(value: i32) -> usize {
    value as usize
}

/// A number of blocks as the coordinate of its edge.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original's static_cast<int>"
)]
const fn coordinate(blocks: usize, size: i32) -> i32 {
    (blocks as i32).wrapping_mul(size)
}

/// `CeilDiv` of a size of the screen.
const fn blocks_in(size: i32, block: i32) -> usize {
    ceil_div(size.cast_unsigned(), block.cast_unsigned()) as usize
}

impl DirtyBlocks {
    /// The next group of dirty blocks from the block `next` on, which it moves on, clipped to
    /// the rectangle for repaint; the group is clean afterwards. `None` after the last one.
    fn take_group(&mut self, next: &mut usize) -> Option<Rect> {
        let is_dirty = |block: &u8| *block != 0;
        let column = self.per_column;

        let block = *next
            + self
                .blocks
                .get(*next..self.per_row * column)?
                .iter()
                .position(is_dirty)?;
        *next = block + 1;
        let (x, y) = (block / column, block % column);

        // First try coalescing downwards
        let last_of_column = (x + 1) * column;
        let height = self.blocks[block..last_of_column]
            .iter()
            .take_while(|block| is_dirty(block))
            .count();
        let mut width = 1;

        // Clear dirty state.
        self.blocks[block..block + height].fill(0);

        // Try coalescing to the right too.
        while x + width < self.per_row {
            let block_right = block + width * column;
            let right = &mut self.blocks[block_right..block_right + height];
            if !right.iter().all(is_dirty) {
                break;
            }

            // Clear dirty state.
            right.fill(0);
            width += 1;
        }

        let left = coordinate(x, DIRTY_BLOCK_WIDTH);
        let top = coordinate(y, DIRTY_BLOCK_HEIGHT);
        let right = left + coordinate(width, DIRTY_BLOCK_WIDTH);
        let bottom = top + coordinate(height, DIRTY_BLOCK_HEIGHT);

        let invalid = self.invalid_rect;
        Some(Rect {
            left: invalid.left.max(left),
            top: invalid.top.max(top),
            right: invalid.right.min(right),
            bottom: invalid.bottom.min(bottom),
        })
    }
}

/// The rectangle for repaint, which is left as [`draw_dirty_blocks`] does; the blocks stay marked.
#[cfg(any(test, feature = "native-test-support"))]
pub(crate) fn take_invalid_rect() -> Rect {
    let empty = empty_invalid_rect();
    with_dirty_blocks(|dirty| std::mem::replace(&mut dirty.invalid_rect, empty))
}

/// Whether the whole screen was marked since the last call. The rectangle for repaint is left as
/// [`draw_dirty_blocks`] does, and the blocks stay marked.
#[cfg(any(test, feature = "native-test-support"))]
pub(crate) fn take_whole_screen_dirty() -> bool {
    let marked = take_invalid_rect();
    let (right, bottom) = screen_size();
    let whole = Rect {
        left: 0,
        top: 0,
        right,
        bottom,
    };
    right > 0 && bottom > 0 && marked == whole
}

/// `_invalid_rect` when nothing is marked.
fn empty_invalid_rect() -> Rect {
    let (width, height) = screen_size();
    Rect {
        left: width,
        top: height,
        right: 0,
        bottom: 0,
    }
}

/// `GfxScroll`.
pub(crate) fn gfx_scroll(left: i32, top: i32, width: i32, height: i32, xo: i32, yo: i32) {
    if xo == 0 && yo == 0 {
        return;
    }

    if cursor().visible.get() {
        undraw_mouse_cursor();
    }

    network_undraw_chat_message_if_networking();

    let mut area = ScrollArea {
        left,
        top,
        width,
        height,
    };
    current_blitter().scroll_buffer(screen().dst_ptr, &mut area, xo, yo);
    // This part of the screen is now dirty.
    crate::video_driver::instance().make_dirty(area.left, area.top, area.width, area.height);
}

/// Give the dirty blocks the size of the screen.
pub(crate) fn resize_dirty_blocks() {
    let (width, height) = screen_size();
    with_dirty_blocks(|dirty| {
        dirty.per_row = blocks_in(width, DIRTY_BLOCK_WIDTH);
        dirty.per_column = blocks_in(height, DIRTY_BLOCK_HEIGHT);
        // The marks stay at their indices, also when a column has another height now.
        dirty.blocks.resize(dirty.per_column * dirty.per_row, 0);

        // check the dirty rect
        if dirty.invalid_rect.right >= width {
            dirty.invalid_rect.right = width;
        }
        if dirty.invalid_rect.bottom >= height {
            dirty.invalid_rect.bottom = height;
        }
    });
}

/// `ScreenSizeChanged`.
pub(crate) fn screen_size_changed() {
    resize_dirty_blocks();

    // screen size changed and the old bitmap is invalid now, so we don't want to undraw it
    cursor().visible.set(false);

    if crate::video_driver::has_instance() && adjust_gui_zoom(true) {
        re_init_all_windows(true);
    }
}

/// `GameSizeChanged` (`main_gui.cpp`): size of the application screen changed. Adapt the game
/// screen-size, re-allocate the open windows, and repaint everything.
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
#[expect(unsafe_code, reason = "field-sized stores to the driver's static")]
pub(crate) fn game_size_changed() {
    let resolution = CUR_RESOLUTION.get();
    write_field!(resolution, width, screen_size().0.cast_unsigned());
    write_field!(resolution, height, screen_size().1.cast_unsigned());
    screen_size_changed();
    let (width, height) = screen_size();
    relocate_all_windows(width, height);
    mark_whole_screen_dirty();
}

/// `RedrawScreenRect`: repaints a specific rectangle of the screen.
///
/// The rectangle should have been previously marked dirty with [`add_dirty_block`].
pub(crate) fn redraw_screen_rect(left: i32, top: i32, right: i32, bottom: i32) {
    let (width, height) = screen_size();
    native_assert!(right <= width && bottom <= height);
    let cursor = cursor();
    if cursor.visible.get() {
        let (pos, size) = (cursor.draw_pos.get(), cursor.draw_size.get());
        if right > pos.x && left < pos.x + size.x && bottom > pos.y && top < pos.y + size.y {
            undraw_mouse_cursor();
        }
    }

    network_undraw_chat_message_if_networking();

    draw_overlapped_window_for_all(Rect {
        left,
        top,
        right,
        bottom,
    });

    crate::video_driver::instance().make_dirty(
        left,
        top,
        right.wrapping_sub(left),
        bottom.wrapping_sub(top),
    );
}

/// `DrawDirtyBlocks`: repaints the rectangle blocks which are marked as 'dirty'.
///
/// A window may mark blocks while it paints. This pass still draws a block that it has not
/// reached yet. One behind stays marked for the next pass, but no longer widens the rectangle
/// for repaint, which is reset only here at the end.
#[expect(unsafe_code, reason = "counts this module's variable up")]
pub(crate) fn draw_dirty_blocks() {
    let mut next = 0;
    while let Some(area) = with_dirty_blocks(|dirty| dirty.take_group(&mut next)) {
        if area.left < area.right && area.top < area.bottom {
            redraw_screen_rect(area.left, area.top, area.right, area.bottom);
        }
    }

    let colour = DIRTY_BLOCK_COLOUR.get();
    // SAFETY: The contract of `gfx_func`; one load and one store.
    unsafe { colour.write(colour.read().wrapping_add(1)) };
    let empty = empty_invalid_rect();
    with_dirty_blocks(|dirty| dirty.invalid_rect = empty);
}

/// `AddDirtyBlock`: extend the internal `_invalid_rect` rectangle to contain the rectangle
/// defined by the given parameters. Note the point (0,0) is top left.
pub fn add_dirty_block(mut left: i32, mut top: i32, mut right: i32, mut bottom: i32) {
    let (width, height) = screen_size();
    left = left.max(0);
    top = top.max(0);
    right = right.min(width);
    bottom = bottom.min(height);

    if left >= right || top >= bottom {
        return;
    }

    with_dirty_blocks(|dirty| {
        let invalid = &mut dirty.invalid_rect;
        invalid.left = invalid.left.min(left);
        invalid.top = invalid.top.min(top);
        invalid.right = invalid.right.max(right);
        invalid.bottom = invalid.bottom.max(bottom);

        // The area is not empty, so each range has a block, as the original asserts.
        let rows = index(top / DIRTY_BLOCK_HEIGHT)..blocks_in(bottom, DIRTY_BLOCK_HEIGHT);
        for x in index(left / DIRTY_BLOCK_WIDTH)..blocks_in(right, DIRTY_BLOCK_WIDTH) {
            let offset = dirty.per_column * x;
            dirty.blocks[offset + rows.start..offset + rows.end].fill(0xFF);
        }
    });
}

/// `FillDrawPixelInfo`, and `AutoRestoreBackup` of `_cur_dpi` around `draw`, which draws relative to
/// `area` and cannot draw outside of it. Without a call of `draw` if nothing of the area is visible.
pub fn draw_clipped_to(area: Rect, draw: impl FnOnce()) {
    if let Some(mut tmp_dpi) = fill_draw_pixel_info(area) {
        let _dpi_backup = CurDpiBackup::with(&raw mut tmp_dpi);
        draw();
    }
}

/// `MarkWholeScreenDirty`: this function mark the whole screen as dirty.
///
/// This results in repainting the whole screen. Use this with care as this function will break the idea about
/// marking only parts of the screen as 'dirty'.
pub fn mark_whole_screen_dirty() {
    let (width, height) = screen_size();
    add_dirty_block(0, 0, width, height);
}

/// `FillDrawPixelInfo`: set up a clipping area for only drawing into a certain area. To do this,
/// back up `_cur_dpi` and point it at the returned record; when you are done, restore it.
///
/// `area` is relative to the current `_cur_dpi`. This will most likely be the offset from the
/// calling window coordinates. `None` if the requested rectangle is not possible with the
/// current dpi pointer.
#[must_use]
pub fn fill_draw_pixel_info(area: Rect) -> Option<DrawPixelInfo> {
    let o = cur_dpi();
    let mut width = rect_width(area.left, area.right);
    let mut height = rect_height(area.top, area.bottom);

    native_assert!(width > 0);
    native_assert!(height > 0);

    let mut n = DrawPixelInfo {
        dst_ptr: o.dst_ptr,
        left: 0,
        top: 0,
        width: 0,
        height: 0,
        pitch: o.pitch,
        zoom: ZoomLevel::Min,
    };

    let mut left = area.left.wrapping_sub(o.left);
    if left < 0 {
        width = width.wrapping_add(left);
        if width <= 0 {
            return None;
        }
        n.left = left.wrapping_neg();
        left = 0;
    }

    if width > o.width.wrapping_sub(left) {
        width = o.width.wrapping_sub(left);
        if width <= 0 {
            return None;
        }
    }
    n.width = width;

    let mut top = area.top.wrapping_sub(o.top);
    if top < 0 {
        height = height.wrapping_add(top);
        if height <= 0 {
            return None;
        }
        n.top = top.wrapping_neg();
        top = 0;
    }

    if height > o.height.wrapping_sub(top) {
        height = o.height.wrapping_sub(top);
        if height <= 0 {
            return None;
        }
    }
    n.height = height;

    n.dst_ptr = current_blitter().move_to(o.dst_ptr, left, top);
    Some(n)
}

/// `UpdateGUIZoom`: resolve GUI zoom level, if auto-suggestion is requested.
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "stores to this module's variables; the original computes the scale in `float` and cuts it to `int`"
)]
pub(crate) fn update_gui_zoom() {
    // SAFETY: The contract of `gfx_func`; one load.
    let gui_scale_cfg = unsafe { GUI_SCALE_CFG.get().read() };
    // Determine real GUI zoom to use.
    let scale = if gui_scale_cfg == -1 {
        // Minimum design size of the game is 640x480.
        let (width, height) = screen_size();
        let xs = width as f32 / 640.0;
        let ys = height as f32 / 480.0;
        let scale = (xs.min(ys) * 100.0) as i32;
        // Round down scaling to 25% increments and clamp to limits.
        (scale / 25) * 25
    } else {
        gui_scale_cfg
    };
    // SAFETY: As above; one store.
    unsafe {
        GUI_SCALE
            .get()
            .write(clamp(scale, MIN_INTERFACE_SCALE, MAX_INTERFACE_SCALE));
    };

    let new_zoom = match scale_gui_trad(1) {
        ..=1 => ZoomLevel::Normal,
        4.. => ZoomLevel::In4x,
        _ => ZoomLevel::In2x,
    };
    // Font glyphs should not be clamped to min/max zoom.
    // SAFETY: As above.
    unsafe { FONT_ZOOM.get().write(new_zoom) };
    // Ensure the gui_zoom is clamped between min/max.
    let gui = &settings_client().gui;
    let new_zoom = clamp(new_zoom, gui.zoom_min.get(), gui.zoom_max.get());
    // SAFETY: As above.
    unsafe { GUI_ZOOM.get().write(new_zoom) };
}

/// `AdjustGUIZoom`: resolve GUI zoom level and adjust GUI to new zoom.
///
/// `automatic` is set if the change is occurring due to OS DPI scaling being changed. Returns true
/// when the zoom level has changed; the caller must call `ReInitAllWindows(true)` after resizing
/// the application's window/buffer.
#[must_use]
pub fn adjust_gui_zoom(automatic: bool) -> bool {
    if !crate::video_driver::has_instance() {
        return false;
    }

    let old_gui_zoom = gui_zoom();
    let old_font_zoom = font_zoom();
    let old_scale = gui_scale();
    update_gui_zoom();
    if old_scale == gui_scale() && old_gui_zoom == gui_zoom() {
        return false;
    }

    // Update cursors if sprite zoom level has changed.
    if old_gui_zoom != gui_zoom() {
        gfxinit::clear_system_sprites();
        update_cursor_size();
    }
    if old_font_zoom != font_zoom() {
        gfx_clear_font_sprite_cache();
    }
    clear_font_caches(FontSizes::ALL);
    load_string_width_table(FontSizes::REQUIRED);

    setup_widget_dimensions();
    crate::afterload::sequence::update_all_virt_coords(crate::services_assert::shared());

    // Adjust all window sizes to match the new zoom level, so that they don't appear
    // to move around when the application is moved to a screen with different DPI.
    rescale_windows(automatic, old_scale, old_gui_zoom);

    true
}

/// `_game_speed`: percentage of the normal speed. Loaded atomically so the game thread may
/// snapshot it between loops while the main thread updates it on Tab.
#[expect(unsafe_code, reason = "relaxed atomic load of this module's variable")]
#[must_use]
pub fn game_speed() -> u16 {
    // SAFETY: The contract of `gfx_func`: `GAME_SPEED` lives for the process and is 2-byte aligned.
    unsafe { AtomicU16::from_ptr(GAME_SPEED.get()).load(Ordering::Relaxed) }
}

/// `_game_speed = speed`. Stored atomically to pair with [`game_speed`]'s unlocked reads.
#[expect(unsafe_code, reason = "relaxed atomic store to this module's variable")]
pub(crate) fn set_game_speed(speed: u16) {
    // SAFETY: The contract of `gfx_func`: `GAME_SPEED` lives for the process and is 2-byte aligned.
    unsafe { AtomicU16::from_ptr(GAME_SPEED.get()).store(speed, Ordering::Relaxed) };
}

/// `ChangeGameSpeed`.
pub fn change_game_speed(enable_fast_forward: bool) {
    let speed = if enable_fast_forward {
        settings_client().gui.fast_forward_speed_limit.get()
    } else {
        100
    };
    set_game_speed(speed);
}

/// `AddDirtyBlock`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_add_dirty_block(left: i32, top: i32, right: i32, bottom: i32) {
    add_dirty_block(left, top, right, bottom);
}

/// `AdjustGUIZoom`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_adjust_gui_zoom(automatic: bool) -> u8 {
    adjust_gui_zoom(automatic).into()
}

/// `ChangeGameSpeed`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_change_game_speed(enable_fast_forward: bool) {
    change_game_speed(enable_fast_forward);
}

/// `DrawDirtyBlocks`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_dirty_blocks() {
    draw_dirty_blocks();
}

/// `FillDrawPixelInfo`: whether `n` was filled.
///
/// # Safety
/// `n` is writable and has no borrow.
#[expect(unsafe_code, reason = "a C ABI export that fills the caller's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_fill_draw_pixel_info(
    n: *mut DrawPixelInfo,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
) -> u8 {
    let filled = fill_draw_pixel_info(Rect {
        left,
        top,
        right: left.wrapping_add(width).wrapping_sub(1),
        bottom: top.wrapping_add(height).wrapping_sub(1),
    });
    let Some(filled) = filled else {
        return 0;
    };
    // SAFETY: This function's contract.
    unsafe { n.write(filled) };
    1
}

/// `GfxScroll`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gfx_scroll(
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    xo: i32,
    yo: i32,
) {
    gfx_scroll(left, top, width, height, xo, yo);
}

/// `MarkWholeScreenDirty`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_mark_whole_screen_dirty() {
    mark_whole_screen_dirty();
}

/// `RedrawScreenRect`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_redraw_screen_rect(left: i32, top: i32, right: i32, bottom: i32) {
    redraw_screen_rect(left, top, right, bottom);
}

/// `ScreenSizeChanged`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_screen_size_changed() {
    screen_size_changed();
}

/// `UpdateGUIZoom`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_update_gui_zoom() {
    update_gui_zoom();
}
