/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Windows that are Rust without the C++ object around them, for the tests of `openttd-gui`. Each
//! test has a process of its own.

use super::{Services, openttd_rust_rust_window_bind};
use crate::blitter::{
    BlitterKind, Services as BlitterServices, openttd_rust_blitter_bind,
    openttd_rust_blitter_select,
};
use crate::geometry_type::Dimension;
use crate::gfx_func::screen::screen_address;
use crate::services::ByteSpan;
use crate::services_assert::native_check;
use crate::window::desc::WindowDesc;
use crate::window_gui::{
    Services as SystemServices, WindowHandlerTable, WindowRecord, openttd_rust_window_destroy,
    openttd_rust_window_init, openttd_rust_window_system_bind,
};

/// `new RustWindow(desc, handler)`: the record alone.
#[expect(unsafe_code, reason = "makes the record of a window")]
extern "C" fn new_rust_window(
    desc: *mut WindowDesc,
    handler: *const WindowHandlerTable,
) -> *mut WindowRecord {
    let window = Box::into_raw(Box::<WindowRecord>::new_uninit()).cast::<WindowRecord>();
    // SAFETY: The memory is new, and the descriptions and tables are statics.
    unsafe { openttd_rust_window_init(window, handler, desc) };
    window
}

/// `delete w`, but for the memory, which the test leaks.
#[expect(unsafe_code, reason = "ends the record of a window of a test")]
extern "C" fn delete_window(w: *mut WindowRecord) {
    // SAFETY: Only the list frees a window, which nothing uses afterwards.
    unsafe { openttd_rust_window_destroy(w) };
}

extern "C" fn no_edit_box() {}
extern "C" fn get_toolbar_maximal_image_size(_: *mut Dimension) {}

static WINDOWS: Services = Services {
    delete_window,
    new_rust_window,
    ..Services::TEST_TABLE
};
static SYSTEM: SystemServices = SystemServices {
    edit_box_gained_focus: no_edit_box,
    edit_box_lost_focus: no_edit_box,
    get_toolbar_maximal_image_size,
    ..SystemServices::TEST_TABLE
};

extern "C" fn no_anim_buffer() -> u8 {
    0
}
static BLITTERS: BlitterServices = BlitterServices {
    has_anim_buffer: no_anim_buffer,
    ..BlitterServices::TEST_TABLE
};

/// Bind what a window needs to open and to close, and give the screen a size and a blitter that draws
/// nothing.
///
/// # Panics
/// There is no such blitter.
#[expect(unsafe_code, reason = "binds statics and stores to the screen")]
pub fn install_windows(width: i32, height: i32) {
    // SAFETY: The tables are statics, and one test uses the screen of its process.
    unsafe {
        openttd_rust_rust_window_bind(&raw const WINDOWS);
        openttd_rust_window_system_bind(&raw const SYSTEM);
        openttd_rust_blitter_bind(&raw const BLITTERS);
        let selected = openttd_rust_blitter_select(ByteSpan::of(b"null"));
        native_check!(selected != BlitterKind::INVALID);
        ((*screen_address()).width, (*screen_address()).height) = (width, height);
    }
    crate::gfx_func::screen::resize_dirty_blocks();
}
