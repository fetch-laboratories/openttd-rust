/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The creation of screenshots! (`screenshot.h`, `screenshot.cpp`)
//!
//! Everything here runs under the game-state mutex. A picture is taken on the main thread, or by
//! the handler of a crash. C++ reads and writes `_screenshot_format_name` in place; a view of a
//! string ends before the next assignment.
//!
//! An encoder has the game draw some lines at a time to a [`LineBuffer`]. While it draws, C++ and
//! the blitter reach the buffer through `_screen` and `_cur_dpi`, so the function that draws
//! ([`Draw`]) has a raw pointer, and the lines are borrowed only when it has returned.

use crate::blitter::current_blitter;
use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_func::{file_exists, fios_get_screenshot_dir, personal_dir};
use crate::game_state::{GameState, ServiceSlot};
use crate::geometry_type::Rect;
use crate::gfx_func::cursor::undraw_mouse_cursor;
use crate::gfx_func::screen::{ScreenBackup, draw_dirty_blocks, screen};
use crate::gfx_type::{Colour, DrawPixelInfo};
use crate::industrytype::NativeVec;
use crate::landscape::remap_coords;
use crate::map_func::World;
use crate::openttd::GameMode;
use crate::palette::cur_palette_colour;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::settings_type::{settings_client, settings_game};
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringParameterData};
use crate::table::strings::{
    STR_ERROR_SCREENSHOT_FAILED, STR_MESSAGE_HEIGHTMAP_SUCCESSFULLY,
    STR_MESSAGE_SCREENSHOT_SUCCESSFULLY, STR_WARNING_SCREENSHOT_SIZE_CAPTION,
    STR_WARNING_SCREENSHOT_SIZE_MESSAGE,
};
use crate::tile_type::TILE_SIZE;
use crate::vehicle_type::VehicleID;
use crate::viewport::viewport_do_draw;
use crate::viewport_type::Viewport;
use crate::window_func::get_main_window;
use crate::zoom_func::{scale_by_zoom, un_scale_by_zoom};
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;

/// `ScreenshotType`: type of requested screenshot.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScreenshotType(u8);
crate::enum_type::impl_underlying!(ScreenshotType, u8);
impl ScreenshotType {
    /// Screenshot of viewport.
    pub(crate) const SC_VIEWPORT: Self = Self(0);
    /// Raw screenshot from blitter buffer.
    pub(crate) const SC_CRASHLOG: Self = Self(1);
    /// Fully zoomed in screenshot of the visible area.
    pub(crate) const SC_ZOOMEDIN: Self = Self(2);
    /// Zoomed to default zoom level screenshot of the visible area.
    pub(crate) const SC_DEFAULTZOOM: Self = Self(3);
    /// World screenshot.
    pub(crate) const SC_WORLD: Self = Self(4);
    /// Heightmap of the world.
    pub(crate) const SC_HEIGHTMAP: Self = Self(5);
    /// Minimap screenshot.
    pub(crate) const SC_MINIMAP: Self = Self(6);
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The original bodies that screenshots call and that are still C++.
    "OpenTTDScreenshotServices" ["screenshot"] => pub struct Services {
        /// `_file_to_saveload.name`, which lives until the next file is chosen.
        pub file_to_saveload_name: extern "C" fn() -> ByteSpan,
        /// Assign `GenerateDefaultSaveName()` to the `RustVector<uint8_t>`.
        pub generate_default_save_name: extern "C" fn(*mut c_void),
        /// Construct a `VideoDriver::VideoBufferLocker`, which lives until the other slot.
        pub lock_video_buffer: extern "C" fn(),
        /// `VideoDriver::QueueOnMainThread` of a call of
        /// [`openttd_rust_real_make_screenshot`] with a copy of these arguments.
        pub queue_screenshot: extern "C" fn(u8, ByteSpan, u32, u32),
        /// `SetScreenshotWindowVisibility(hide)`.
        pub set_screenshot_window_visibility: extern "C" fn(u8),
        /// `ShowQuery` of an encoded caption and message, whose answer goes to
        /// [`openttd_rust_screenshot_confirmation`].
        pub show_query: extern "C" fn(ByteSpan, ByteSpan),
        /// `GetSmallMapOwnerPixels(tile, type, IncludeHeightmap::Never)`.
        pub small_map_owner_pixels: extern "C" fn(u32, u8) -> u32,
        /// Destroy the `VideoDriver::VideoBufferLocker`.
        pub unlock_video_buffer: extern "C" fn(),
    }
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
fn services() -> &'static Services {
    // SAFETY: C++ binds its table before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// Bind the native table.
///
/// # Safety
/// `services` lives for the process.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_screenshot_bind(services: *const Services) {
    SERVICES.exchange(services);
}

/// Use `_file_to_saveload.name`; `f` chooses no other file.
#[expect(unsafe_code, reason = "views the native string for one call")]
pub(crate) fn with_file_to_saveload_name<R>(f: impl FnOnce(&[u8]) -> R) -> R {
    // SAFETY: The string is live, and nothing assigns it while `f` runs.
    f(unsafe { (services().file_to_saveload_name)().bytes() })
}

/// Default filename of a saved screenshot.
const SCREENSHOT_NAME: &[u8] = b"screenshot";
/// Default filename of a saved heightmap.
const HEIGHTMAP_NAME: &[u8] = b"heightmap";

/// `_screenshot_format_name`: extension of the current screenshot format.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_screenshot_format_name")]
pub(crate) static SCREENSHOT_FORMAT_NAME: GameState<NativeVec<u8>> =
    GameState::new(NativeVec::new());

/// The file-static variables of `screenshot.cpp`.
struct State {
    /// `_screenshot_name`: filename of the screenshot file.
    screenshot_name: Vec<u8>,
    /// `_full_screenshot_path`: pathname of the screenshot file.
    full_screenshot_path: Vec<u8>,
    /// `_heightmap_highest_peak`: when saving a heightmap, this contains the highest peak on the
    /// map.
    heightmap_highest_peak: u32,
    /// `_confirmed_screenshot_type`: screenshot type the current query is about to confirm.
    confirmed_screenshot_type: ScreenshotType,
}

static STATE: GameState<State> = GameState::new(State {
    screenshot_name: Vec::new(),
    full_screenshot_path: Vec::new(),
    heightmap_highest_peak: 0,
    confirmed_screenshot_type: ScreenshotType::SC_VIEWPORT,
});

/// Use the module's variables. `f` calls nothing that comes back to this module.
#[expect(unsafe_code, reason = "the one borrow of the module's static")]
fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends before anything else runs.
    f(unsafe { &mut *STATE.get() })
}

/// Generate lines of pixel data to be written to the screenshot file (`ScreenshotCallback`):
///
/// - the destination, for `n` lines of `pitch` pixels;
/// - line number of the first line to write;
/// - number of pixels to write (1 byte for 8bpp, 4 bytes for 32bpp);
/// - `n`, the number of lines to write.
pub(crate) type Draw<'a> = &'a mut dyn FnMut(*mut c_void, u32, u32, u32);

/// What an encoder makes a file of, beside the function that draws.
pub(crate) struct Picture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Bits per pixel, 8 or 32.
    pub(crate) pixelformat: u32,
    /// The colours of 8 bits a pixel.
    pub(crate) palette: [Colour; 256],
}

/// The lines that are drawn at a time, in memory that is aligned for the pixels of every blitter.
pub(crate) struct LineBuffer {
    pixels: Vec<Colour>,
    /// The pixels of a line.
    width: usize,
}

impl LineBuffer {
    /// Room for `lines` lines of `width` pixels with `pixelformat` bits.
    pub(crate) fn new(width: u32, lines: u32, pixelformat: u32) -> Self {
        let bytes = width as usize * lines as usize * pixelformat as usize / 8;
        Self {
            pixels: vec![Colour::default(); bytes.div_ceil(size_of::<Colour>())],
            width: width as usize,
        }
    }

    /// Draw `n` lines from line `y` on.
    pub(crate) fn draw(&mut self, draw: Draw<'_>, y: u32, pitch: u32, n: u32) {
        draw(self.pixels.as_mut_ptr().cast(), y, pitch, n);
    }

    /// Line `i` of those drawn last, with 32 bits a pixel.
    pub(crate) fn colours(&self, i: u32) -> &[Colour] {
        &self.pixels[i as usize * self.width..][..self.width]
    }

    /// Line `i` of those drawn last, with 8 bits a pixel.
    #[expect(unsafe_code, reason = "views the pixels as bytes")]
    pub(crate) fn line(&self, i: u32) -> &[u8] {
        let bytes = size_of_val(&*self.pixels);
        // SAFETY: The vector's memory is initialized, a `Colour` has no padding, and the view
        // borrows the buffer.
        let pixels =
            unsafe { std::slice::from_raw_parts(self.pixels.as_ptr().cast::<u8>(), bytes) };
        &pixels[i as usize * self.width..][..self.width]
    }
}

/// `ScreenshotProvider`: a format of screenshots.
struct Provider {
    /// The format's name, and the extension of its files.
    name: &'static [u8],
    /// `MakeImage`: write the picture that the function draws to the file with this name; whether
    /// it was written.
    make_image: fn(&[u8], Draw<'_>, &Picture) -> bool,
}

/// `ProviderManager<ScreenshotProvider>::GetProviders()`, in the order of their priorities.
static PROVIDERS: &[Provider] = &[
    #[cfg(feature = "zlib")]
    Provider {
        name: b"png",
        make_image: crate::screenshot_png::make_image,
    },
    Provider {
        name: b"bmp",
        make_image: crate::screenshot_bmp::make_image,
    },
    Provider {
        name: b"pcx",
        make_image: crate::screenshot_pcx::make_image,
    },
];

/// `GetScreenshotProvider`: get the screenshot provider for the selected format.
/// If the selected provider is not found, then the first provider will be used instead.
#[expect(unsafe_code, reason = "reads the format C++ also reaches")]
fn get_screenshot_provider() -> &'static Provider {
    // SAFETY: The module's contract; the borrow ends with this function.
    let format = unsafe { &*SCREENSHOT_FORMAT_NAME.get() };
    let selected = PROVIDERS.iter().find(|p| p.name == format.as_slice());
    selected.unwrap_or(&PROVIDERS[0])
}

/// `GetCurrentScreenshotExtension`: get filename extension of current screenshot file format.
pub(crate) fn get_current_screenshot_extension() -> &'static [u8] {
    get_screenshot_provider().name
}

/// A copy of `_cur_palette.palette`.
fn current_colours() -> [Colour; 256] {
    let mut index = 0;
    [(); 256].map(|()| {
        let colour = cur_palette_colour(index);
        index = index.wrapping_add(1);
        colour
    })
}

/// `CurrentScreenCallback`: callback of the screenshot generator that dumps the current video
/// buffer.
#[expect(
    clippy::cast_possible_wrap,
    reason = "the original passes these uints to int parameters"
)]
fn current_screen_callback(buf: *mut c_void, y: u32, pitch: u32, n: u32) {
    let blitter = current_blitter();
    let screen = screen();
    let src = blitter.move_to(screen.dst_ptr, 0, y as i32);
    blitter.copy_image_to_buffer(src, buf, screen.width, n as i32, pitch as i32);
}

/// `LargeWorldCallback`: generate a large piece of the world.
///
/// - `vp`: viewport area to draw
/// - `buf`: videobuffer with same bitdepth as current blitter
/// - `y`: first line to render
/// - `pitch`: pitch of the videobuffer
/// - `n`: number of lines to render
#[expect(
    clippy::cast_possible_wrap,
    reason = "the original casts these uints to int"
)]
fn large_world_callback(vp: &Viewport, buf: *mut c_void, y: u32, pitch: u32, n: u32) {
    let (y, pitch, n) = (y as i32, pitch as i32, n as i32);
    let mut dpi = DrawPixelInfo {
        dst_ptr: buf,
        left: 0,
        top: y,
        width: vp.width,
        height: n,
        pitch,
        zoom: ZoomLevel::WorldScreenshot,
    };

    // We are no longer rendering to the screen
    let _screen_backup = ScreenBackup::draw_without_animation(
        DrawPixelInfo {
            dst_ptr: buf,
            left: 0,
            top: 0,
            width: pitch,
            height: n,
            pitch,
            zoom: ZoomLevel::Min,
        },
        &raw mut dpi,
    );

    let across = |x: i32| scale_by_zoom(x - vp.left, vp.zoom).wrapping_add(vp.virtual_left);
    let down = |y: i32| scale_by_zoom(y - vp.top, vp.zoom).wrapping_add(vp.virtual_top);

    // Render viewport in blocks of 1600 pixels width
    let mut left = 0;
    while vp.width - left != 0 {
        let wx = (vp.width - left).min(1600);
        left += wx;

        viewport_do_draw(
            vp,
            Rect {
                left: across(left - wx),
                top: down(y),
                right: across(left),
                bottom: down(y + n),
            },
            false,
        );
    }
}

/// `MakeScreenshotName`: construct a pathname for a screenshot file.
///
/// - `default_fn`: default filename.
/// - `ext`: extension to use.
/// - `crashlog`: create path for crash.png
fn make_screenshot_name(default_fn: &[u8], ext: &[u8], crashlog: bool) -> Vec<u8> {
    let mut name = with_state(|state| std::mem::take(&mut state.screenshot_name));
    let mut generate = name.is_empty();

    if generate {
        let mode = crate::session::game_mode();
        let local_company = (crate::services_assert::shared().local_company)();
        name = if mode == GameMode::GM_EDITOR
            || mode == GameMode::GM_MENU
            || CompanyID::from_base(local_company) == CompanyID::COMPANY_SPECTATOR
        {
            default_fn.to_vec()
        } else {
            let mut name = NativeVec::<u8>::new();
            (services().generate_default_save_name)((&raw mut name).cast());
            name.as_slice().to_vec()
        };
    }

    // Handle user-specified filenames ending in # with automatic numbering
    if name.ends_with(b"#") {
        generate = true;
        name.pop();
    }

    let len = name.len();
    // Add extension to screenshot file
    name.push(b'.');
    name.extend_from_slice(ext);

    let screenshot_dir = if crashlog {
        personal_dir()
    } else {
        fios_get_screenshot_dir().to_vec()
    };

    let mut serial = 1_u32;
    let path = loop {
        let path = [&*screenshot_dir, &name].concat();
        // allow overwriting of non-automatic filenames
        if !generate || !file_exists(&path) {
            break path;
        }
        // If file exists try another one with same name, but just with a higher index
        name.truncate(len);
        name.extend_from_slice(format!("#{serial}.").as_bytes());
        name.extend_from_slice(ext);
        serial = serial.wrapping_add(1);
    };

    with_state(|state| {
        state.screenshot_name = name;
        state.full_screenshot_path.clone_from(&path);
    });
    path
}

/// `MakeSmallScreenshot`: make a screenshot of the current screen.
fn make_small_screenshot(crashlog: bool) -> bool {
    let provider = get_screenshot_provider();
    let name = make_screenshot_name(SCREENSHOT_NAME, provider.name, crashlog);
    let screen = screen();
    let picture = Picture {
        width: screen.width.cast_unsigned(),
        height: screen.height.cast_unsigned(),
        pixelformat: u32::from(current_blitter().screen_depth()),
        palette: current_colours(),
    };
    (provider.make_image)(&name, &mut current_screen_callback, &picture)
}

/// `SetupScreenshotViewport`: configure a viewport for rendering (a part of) the map into a
/// screenshot.
///
/// - `width`: the width of the screenshot, or 0 for current viewport width (needs to be 0 with
///   `SC_VIEWPORT`, `SC_CRASHLOG`, and `SC_WORLD`).
/// - `height`: the height of the screenshot, or 0 for current viewport height (likewise).
fn setup_screenshot_viewport(t: ScreenshotType, width: u32, height: u32) -> Viewport {
    let mut vp = Viewport {
        left: 0,
        top: 0,
        width: 0,
        height: 0,
        virtual_left: 0,
        virtual_top: 0,
        virtual_width: 0,
        virtual_height: 0,
        zoom: ZoomLevel::Min,
        follow_vehicle: VehicleID::from_base(0),
        scrollpos_x: 0,
        scrollpos_y: 0,
        dest_scrollpos_x: 0,
        dest_scrollpos_y: 0,
    };

    match t {
        ScreenshotType::SC_VIEWPORT | ScreenshotType::SC_CRASHLOG => {
            native_assert!(width == 0 && height == 0);

            let main = main_viewport();
            vp.virtual_left = main.virtual_left;
            vp.virtual_top = main.virtual_top;
            vp.virtual_width = main.virtual_width;
            vp.virtual_height = main.virtual_height;

            // Compute pixel coordinates
            let screen = screen();
            vp.width = screen.width;
            vp.height = screen.height;
        }
        ScreenshotType::SC_WORLD => {
            native_assert!(width == 0 && height == 0);

            // Determine world coordinates of screenshot
            vp.zoom = ZoomLevel::WorldScreenshot;

            let world = World::new(crate::services_assert::shared());
            let map = world.dimensions;
            let north = u32::from(settings_game().construction.freeform_edges.get());
            let north_tile = map.tile_xy(north, north);
            let (south_x, south_y) = (map.max_x(), world.size_y() - 1);
            let south_tile = map.tile_xy(south_x, south_y);

            // We need to account for a hill or high building at tile 0,0.
            let extra_height_top = world.tile_pixel_height(north_tile) + 150;
            // If there is a hill at the bottom don't create a large black area.
            let reclaim_height_bottom = world.tile_pixel_height(south_tile);

            let at = |x: u32, y: u32, z| {
                remap_coords(
                    (x * TILE_SIZE).cast_signed(),
                    (y * TILE_SIZE).cast_signed(),
                    z,
                )
            };
            vp.virtual_left = at(south_x, north, 0).x;
            vp.virtual_top = at(north, north, extra_height_top).y;
            vp.virtual_width = at(north, south_y, 0).x - vp.virtual_left + 1;
            vp.virtual_height = at(south_x, south_y, reclaim_height_bottom).y - vp.virtual_top + 1;

            // Compute pixel coordinates
            vp.width = un_scale_by_zoom(vp.virtual_width, vp.zoom);
            vp.height = un_scale_by_zoom(vp.virtual_height, vp.zoom);
        }
        _ => {
            vp.zoom = if t == ScreenshotType::SC_ZOOMEDIN {
                settings_client().gui.zoom_min.get()
            } else {
                ZoomLevel::Viewport
            };

            let main = main_viewport();
            vp.virtual_left = main.virtual_left;
            vp.virtual_top = main.virtual_top;

            if width == 0 || height == 0 {
                vp.virtual_width = main.virtual_width;
                vp.virtual_height = main.virtual_height;
            } else {
                let zoom = u32::from(vp.zoom.to_underlying().cast_unsigned());
                vp.virtual_width = (width << zoom).cast_signed();
                vp.virtual_height = (height << zoom).cast_signed();
            }

            // Compute pixel coordinates
            vp.width = un_scale_by_zoom(vp.virtual_width, vp.zoom);
            vp.height = un_scale_by_zoom(vp.virtual_height, vp.zoom);
        }
    }

    vp
}

/// A copy of the main window's viewport.
fn main_viewport() -> Viewport {
    let viewport = get_main_window().viewport();
    viewport.expect("the main window has a viewport").get()
}

/// `MakeLargeWorldScreenshot`: make a screenshot of the map, of the world or the viewport.
///
/// - `width`: the width of the screenshot of, or 0 for current viewport width.
/// - `height`: the height of the screenshot of, or 0 for current viewport height.
fn make_large_world_screenshot(t: ScreenshotType, width: u32, height: u32) -> bool {
    let provider = get_screenshot_provider();

    let vp = setup_screenshot_viewport(t, width, height);

    let name = make_screenshot_name(SCREENSHOT_NAME, provider.name, false);
    let picture = Picture {
        width: vp.width.cast_unsigned(),
        height: vp.height.cast_unsigned(),
        pixelformat: u32::from(current_blitter().screen_depth()),
        palette: current_colours(),
    };
    let mut draw = |buf: *mut c_void, y, pitch, n| large_world_callback(&vp, buf, y, pitch, n);
    (provider.make_image)(&name, &mut draw, &picture)
}

/// `HeightmapCallback`: callback for generating a heightmap. Supports 8bpp greyscale only.
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    reason = "stores the encoder's lines; 256 * height / (1 + peak) is less than 256"
)]
fn heightmap_callback(world: &World<'_>, peak: u32, buf: *mut c_void, y: u32, n: u32) {
    let mut buf = buf.cast::<u8>();
    let map = world.dimensions;
    for row in y..y + n {
        for x in (0..map.size_x()).rev() {
            let height = world.tile_height(map.tile_xy(x, row)).cast_unsigned();
            // SAFETY: The encoder's buffer has room for `n` lines of the map's width.
            unsafe {
                buf.write((256 * height / (1 + peak)) as u8);
                buf = buf.add(1);
            }
        }
    }
}

/// `MakeHeightmapScreenshot`: make a heightmap of the current map, in the file `filename`.
pub(crate) fn make_heightmap_screenshot(filename: &[u8]) -> bool {
    let provider = get_screenshot_provider();

    let mut level = 0;
    let palette = [(); 256].map(|()| {
        let grey = Colour::new(level, level, level, 0xFF);
        level = level.wrapping_add(1);
        grey
    });

    let world = World::new(crate::services_assert::shared());
    let peak = crate::map_func::Map::iterate(world.types.count())
        .map(|tile| world.tile_height(tile).cast_unsigned())
        .fold(0, u32::max);
    with_state(|state| state.heightmap_highest_peak = peak);

    let (width, height) = world.size();
    let picture = Picture {
        width,
        height,
        pixelformat: 8,
        palette,
    };
    let mut draw = |buf: *mut c_void, y, _pitch, n| heightmap_callback(&world, peak, buf, y, n);
    (provider.make_image)(filename, &mut draw, &picture)
}

/// `ScreenshotConfirmationCallback`: callback on the confirmation window for huge screenshots.
/// `confirmed` is nonzero on confirmation.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_screenshot_confirmation(confirmed: u8) {
    if confirmed != 0 {
        let t = with_state(|state| state.confirmed_screenshot_type);
        make_screenshot(t, b"", 0, 0);
    }
}

/// `MakeScreenshotWithConfirm`: make a screenshot.
/// Ask for confirmation first if the screenshot will be huge.
fn make_screenshot_with_confirm(t: ScreenshotType) {
    let vp = setup_screenshot_viewport(t, 0, 0);

    let (width, height) = if t == ScreenshotType::SC_HEIGHTMAP || t == ScreenshotType::SC_MINIMAP {
        let world = World::new(crate::services_assert::shared());
        let (width, height) = world.size();
        (u64::from(width), u64::from(height))
    } else {
        // The original's conversion of an int to uint64_t.
        (
            i64::from(vp.width).cast_unsigned(),
            i64::from(vp.height).cast_unsigned(),
        )
    };

    if width.wrapping_mul(height) > 8192 * 8192 {
        // Ask for confirmation
        with_state(|state| state.confirmed_screenshot_type = t);
        let caption = get_encoded_string(STR_WARNING_SCREENSHOT_SIZE_CAPTION, &[]);
        let message = get_encoded_string(
            STR_WARNING_SCREENSHOT_SIZE_MESSAGE,
            &[
                StringParameterData::Integer(width),
                StringParameterData::Integer(height),
            ],
        );
        (services().show_query)(caption.span(), message.span());
    } else {
        // Less than 64M pixels, just do it
        make_screenshot(t, b"", 0, 0);
    }
}

/// Show the result of a screenshot: a summary alone.
fn show_message(summary: &EncodedString, wl: WarningLevel) {
    show_error_message(
        summary,
        &EncodedString::default(),
        wl,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `RealMakeScreenshot`: make a screenshot.
///
/// - `t`: the type of screenshot to make.
/// - `name`: the name to give to the screenshot.
/// - `width`: the width of the screenshot of, or 0 for current viewport width (only works for
///   `SC_ZOOMEDIN` and `SC_DEFAULTZOOM`).
/// - `height`: the height of the screenshot of, or 0 for current viewport height (likewise).
///
/// Returns true iff the screenshot was made successfully.
fn real_make_screenshot(t: ScreenshotType, name: &[u8], width: u32, height: u32) -> bool {
    if t == ScreenshotType::SC_VIEWPORT {
        // First draw the dirty parts of the screen and only then change the name
        // of the screenshot. This way the screenshot will always show the name
        // of the previous screenshot in the 'successful' message instead of the
        // name of the new screenshot (or an empty name).
        (services().set_screenshot_window_visibility)(1);
        undraw_mouse_cursor();
        draw_dirty_blocks();
        (services().set_screenshot_window_visibility)(0);
    }

    with_state(|state| state.screenshot_name = name.to_vec());

    let ret = match t {
        ScreenshotType::SC_VIEWPORT => make_small_screenshot(false),
        ScreenshotType::SC_CRASHLOG => make_small_screenshot(true),
        ScreenshotType::SC_ZOOMEDIN | ScreenshotType::SC_DEFAULTZOOM => {
            make_large_world_screenshot(t, width, height)
        }
        ScreenshotType::SC_WORLD => make_large_world_screenshot(t, 0, 0),
        ScreenshotType::SC_HEIGHTMAP => {
            let ext = get_current_screenshot_extension();
            make_heightmap_screenshot(&make_screenshot_name(HEIGHTMAP_NAME, ext, false))
        }
        ScreenshotType::SC_MINIMAP => make_minimap_world_screenshot(),
        _ => crate::services_assert::not_reached(),
    };

    if ret {
        let (name, peak) =
            with_state(|state| (state.screenshot_name.clone(), state.heightmap_highest_peak));
        let name = StringParameterData::String(&name);
        let message = if t == ScreenshotType::SC_HEIGHTMAP {
            let peak = StringParameterData::Integer(u64::from(peak));
            get_encoded_string(STR_MESSAGE_HEIGHTMAP_SUCCESSFULLY, &[name, peak])
        } else {
            get_encoded_string(STR_MESSAGE_SCREENSHOT_SUCCESSFULLY, &[name])
        };
        show_message(&message, WarningLevel::WL_WARNING);
    } else {
        let message = get_encoded_string(STR_ERROR_SCREENSHOT_FAILED, &[]);
        show_message(&message, WarningLevel::WL_ERROR);
    }

    ret
}

/// `MakeScreenshot`: schedule making a screenshot.
/// Unconditionally take a screenshot of the requested type. The arguments are those of
/// [`real_make_screenshot`].
///
/// Returns true iff the screenshot was successfully made.
pub(crate) fn make_screenshot(t: ScreenshotType, name: &[u8], width: u32, height: u32) -> bool {
    if t == ScreenshotType::SC_CRASHLOG {
        // Video buffer might or might not be locked.
        (services().lock_video_buffer)();
        let made = real_make_screenshot(t, name, width, height);
        (services().unlock_video_buffer)();
        return made;
    }

    (services().queue_screenshot)(t.to_underlying(), ByteSpan::of(name), width, height);

    true
}

/// `MinimapScreenCallback`: one pixel for the owner of each tile.
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    reason = "stores the encoder's lines, and the original's & 0xFF"
)]
fn minimap_screen_callback(world: &World<'_>, buf: *mut c_void, y: u32, pitch: u32, n: u32) {
    let map = world.dimensions;
    let mut ubuf = buf.cast::<Colour>();
    for row in y..y + n {
        for i in 0..pitch {
            let tile = map.tile_xy(map.max_x() - i, row);
            let val =
                (services().small_map_owner_pixels)(tile.base(), world.kind(tile).to_underlying())
                    as u8;
            let colour = cur_palette_colour(val);
            // Skip alpha
            let pixel = Colour::from_data(
                u32::from(colour.b) | u32::from(colour.g) << 8 | u32::from(colour.r) << 16,
            );
            // SAFETY: The encoder's buffer is aligned for its pixels and has room for `n` lines
            // of `pitch` of them.
            unsafe {
                ubuf.write(pixel);
                ubuf = ubuf.add(1);
            }
        }
    }
}

/// `MakeMinimapWorldScreenshot`: make a minimap screenshot.
fn make_minimap_world_screenshot() -> bool {
    let provider = get_screenshot_provider();
    let name = make_screenshot_name(SCREENSHOT_NAME, provider.name, false);
    let world = World::new(crate::services_assert::shared());
    let (width, height) = world.size();
    let picture = Picture {
        width,
        height,
        pixelformat: 32,
        palette: current_colours(),
    };
    let mut draw =
        |buf: *mut c_void, y, pitch, n| minimap_screen_callback(&world, buf, y, pitch, n);
    (provider.make_image)(&name, &mut draw, &picture)
}

/* Exports for the C++ callers. */

/// `MakeScreenshot`.
///
/// # Safety
/// `name` views live bytes.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_make_screenshot(
    t: u8,
    name: ByteSpan,
    width: u32,
    height: u32,
) -> u8 {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    make_screenshot(ScreenshotType::from_underlying(t), name, width, height).into()
}

/// `MakeScreenshotWithConfirm`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_make_screenshot_with_confirm(t: u8) {
    make_screenshot_with_confirm(ScreenshotType::from_underlying(t));
}

/// `RealMakeScreenshot`, which the video driver calls on the main thread.
///
/// # Safety
/// `name` views live bytes.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_real_make_screenshot(
    t: u8,
    name: ByteSpan,
    width: u32,
    height: u32,
) {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    real_make_screenshot(ScreenshotType::from_underlying(t), name, width, height);
}

/// `_full_screenshot_path`, which lives until the next screenshot.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_full_screenshot_path() -> ByteSpan {
    with_state(|state| ByteSpan::of(&state.full_screenshot_path))
}

/// Choose the format of the screenshots for a test.
#[cfg(test)]
#[expect(unsafe_code, reason = "a store to this module's static")]
pub(crate) fn set_screenshot_format(name: &[u8]) {
    // SAFETY: The module's contract; nothing borrows the name.
    unsafe { *SCREENSHOT_FORMAT_NAME.get() = NativeVec::from_vec(name.to_vec()) };
}
