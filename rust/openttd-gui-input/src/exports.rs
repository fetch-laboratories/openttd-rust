/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The functions the library answers in place of the C library and SDL 2.
//!
//! # Safety
//!
//! Each has the signature and contract of the function it replaces: the game passes the
//! pointers that function takes, live and writable where it writes. The games draw and poll
//! on one thread, and the launcher lets them start no other.
//!
//! A game that swaps a window's buffers has the window's OpenGL context current on that thread.
//! Neither game binds a `GL_PIXEL_PACK_BUFFER` or sets a `GL_PACK_*` parameter, so OpenGL writes
//! the pixels it reads to the memory that the call names, row after row without a gap.

use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uint, c_void};
use std::fs::File;
use std::io::Write;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use crate::clock::{Clock, SECOND};
use crate::screen::{Pixels, Rect, Screen, step_start, turned_over};
use crate::script::{Event, EventBytes, Keyboard, Player};

/// The byte that every random byte is.
const RANDOM: u8 = 0x5A;
/// The largest record; a scenario this restless needs another view or fewer rounds.
const RECORD_LIMIT: usize = 512 << 20;

static CLOCK: Clock = Clock::new();
static KEYBOARD: Keyboard = Keyboard::new();
static SESSION: LazyLock<Mutex<Session>> = LazyLock::new(|| Mutex::new(Session::open()));

/// End the game with a message that the scenario's report quotes from its log.
fn stop(message: &str) -> ! {
    eprintln!("gui-input: {message}");
    std::process::abort();
}

/// The script being played and the record being written.
struct Session {
    player: Player,
    screen: Screen,
    record: File,
    written: usize,
}

impl Session {
    /// The harness gives each game a folder of its own as `HOME`.
    fn open() -> Self {
        let folder = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let script = std::fs::read_to_string(folder.join("gui-script.txt"))
            .unwrap_or_else(|error| stop(&format!("no script: {error}")));
        let player =
            Player::new(&script).unwrap_or_else(|line| stop(&format!("script line {line:?}")));
        let record = File::create(folder.join("gui-record.bin"))
            .unwrap_or_else(|error| stop(&format!("no record: {error}")));
        Self {
            player,
            screen: Screen::default(),
            record,
            written: 0,
        }
    }

    fn lock() -> MutexGuard<'static, Self> {
        SESSION.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Write at once, so that a game that crashes leaves its record up to there.
    fn write(&mut self, words: &[u32]) {
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        self.written += bytes.len();
        if self.written > RECORD_LIMIT {
            stop("the record is over its limit of 512 MiB");
        }
        if let Err(error) = self.record.write_all(&bytes) {
            stop(&format!("the record cannot be written: {error}"));
        }
    }

    /// Record what an update of the window changes on the screen.
    fn show(&mut self, pixels: &Pixels<'_>, rects: &[Rect]) {
        let (round, step) = (self.player.round, self.player.step.unwrap_or(0));
        let record = self.screen.update(round, step, pixels, rects);
        self.write(&record);
    }

    fn poll(&mut self) -> Option<Event> {
        let before = self.player.step;
        let event = self.player.poll().unwrap_or_else(|message| stop(message));
        if let Some(step) = self.player.step.filter(|_| self.player.step != before) {
            self.write(&step_start(self.player.round, step));
            openttd_gui_input_step(step);
        }
        if let Some(text) = self.player.clipboard.take() {
            set_clipboard(&text);
        }
        if let Some(event) = &event {
            KEYBOARD.follow(event);
        }
        event
    }
}

/// Where a debugger stops the game as a step begins (`gui_where.py`).
#[expect(unsafe_code, reason = "a debugger finds it by its name")]
#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn openttd_gui_input_step(step: u32) {
    std::hint::black_box(step);
}

/// A `struct timespec`.
#[repr(C)]
struct TimeSpec {
    seconds: i64,
    nanoseconds: c_long,
}

impl TimeSpec {
    fn total(&self) -> i64 {
        self.seconds
            .saturating_mul(SECOND)
            .saturating_add(self.nanoseconds)
    }
}

/// A `struct statvfs`.
#[repr(C)]
struct FileSystem {
    _block_size: u64,
    fragment_size: u64,
    _blocks: u64,
    _blocks_free: u64,
    blocks_available: u64,
    _rest: [u64; 9],
}

/// The start of an `SDL_Surface`.
#[repr(C)]
struct Surface {
    _flags: u32,
    _format: *const c_void,
    width: c_int,
    height: c_int,
    pitch: c_int,
    pixels: *const u32,
}

/// The function that this library's own `name` hides, or one that it only calls.
#[expect(unsafe_code, reason = "a search by name in the loaded libraries")]
fn next(name: &CStr) -> *mut c_void {
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    let rtld_next = std::ptr::without_provenance_mut(usize::MAX);
    // SAFETY: The name ends with a zero byte, and RTLD_NEXT is a handle that dlsym defines.
    let found = unsafe { dlsym(rtld_next, name.as_ptr()) };
    if found.is_null() {
        stop(&format!("no function {name:?}"));
    }
    found
}

fn size(value: c_int) -> usize {
    usize::try_from(value).unwrap_or_else(|_| stop("a negative size"))
}

/// Put a text on SDL's own clipboard, which its dummy and offscreen drivers keep to themselves.
#[expect(unsafe_code, reason = "calls SDL's function")]
fn set_clipboard(text: &str) {
    type SetClipboardText = extern "C" fn(*const c_char) -> c_int;
    let text = CString::new(text).unwrap_or_else(|_| stop("a clipboard with a NUL"));
    // SAFETY: SDL 2 declares the function with this type.
    let set = unsafe {
        std::mem::transmute::<*mut c_void, SetClipboardText>(next(c"SDL_SetClipboardText"))
    };
    if set(text.as_ptr()) != 0 {
        stop("SDL takes no text for its clipboard");
    }
}

fn now() -> i64 {
    CLOCK
        .read()
        .unwrap_or_else(|| stop("the game reads the clock without ever sleeping"))
}

#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn clock_gettime(_clock: c_int, time: *mut TimeSpec) -> c_int {
    let now = now();
    // SAFETY: The module's contract; the caller passes a place for the time.
    unsafe {
        time.write(TimeSpec {
            seconds: now / SECOND,
            nanoseconds: now % SECOND,
        });
    };
    0
}

#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn time(place: *mut i64) -> i64 {
    let seconds = now() / SECOND;
    if !place.is_null() {
        // SAFETY: The module's contract; the caller passes null or a place for the time.
        unsafe { place.write(seconds) };
    }
    seconds
}

#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn nanosleep(request: *const TimeSpec, _rest: *mut TimeSpec) -> c_int {
    // SAFETY: The module's contract; the caller passes the time to sleep.
    CLOCK.sleep(unsafe { &*request }.total());
    0
}

#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn clock_nanosleep(
    _clock: c_int,
    flags: c_int,
    request: *const TimeSpec,
    _rest: *mut TimeSpec,
) -> c_int {
    const TIMER_ABSTIME: c_int = 1;
    // SAFETY: The module's contract; the caller passes the time to sleep or to wake at.
    let request = unsafe { &*request }.total();
    if flags & TIMER_ABSTIME == 0 {
        CLOCK.sleep(request);
    } else {
        CLOCK.sleep_until(request);
    }
    0
}

#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn getrandom(buffer: *mut u8, length: usize, _flags: c_uint) -> isize {
    // SAFETY: The module's contract; the caller passes a buffer of this length.
    unsafe { buffer.write_bytes(RANDOM, length) };
    length.cast_signed()
}

/// The free space that the windows for saving and loading show: 1 GiB.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn statvfs(path: *const c_char, place: *mut FileSystem) -> c_int {
    type StatVfs = extern "C" fn(*const c_char, *mut FileSystem) -> c_int;
    // SAFETY: The C library declares the function with this type.
    let found = unsafe { std::mem::transmute::<*mut c_void, StatVfs>(next(c"statvfs")) };
    let result = found(path, place);
    if result == 0 {
        // SAFETY: The module's contract; the function filled the caller's place.
        let system = unsafe { &mut *place };
        (system.fragment_size, system.blocks_available) = (4096, 1 << 18);
    }
    result
}

/// The two games of a scenario run in folders of their own, whose path the windows for saving
/// and loading show. `OPENTTD_GUI_FOLDER` names the link that leads each game to its folder;
/// the game asks for the path behind the link and gets the link.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn realpath(path: *const c_char, place: *mut c_char) -> *mut c_char {
    unsafe extern "C" {
        fn free(place: *mut c_void);
        fn strdup(text: *const c_char) -> *mut c_char;
    }
    type RealPath = extern "C" fn(*const c_char, *mut c_char) -> *mut c_char;
    // SAFETY: The C library declares the function with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, RealPath>(next(c"realpath")) };
    let Some(link) = std::env::var_os("OPENTTD_GUI_FOLDER").filter(|_| place.is_null()) else {
        return real(path, place);
    };
    let link = CString::new(link.into_vec()).unwrap_or_else(|_| stop("a link with a NUL"));
    let (folder, found) = (
        real(link.as_ptr(), std::ptr::null_mut()),
        real(path, std::ptr::null_mut()),
    );
    if folder.is_null() || found.is_null() {
        // SAFETY: The function allocated the folder, or it is null.
        unsafe { free(folder.cast()) };
        return found;
    }
    // SAFETY: Both are strings that the function allocated.
    let (from, whole) = unsafe { (CStr::from_ptr(folder), CStr::from_ptr(found)) };
    let shown = whole
        .to_bytes()
        .strip_prefix(from.to_bytes())
        .filter(|rest| rest.is_empty() || rest.starts_with(b"/"))
        .map(|rest| [link.to_bytes(), rest].concat())
        .and_then(|bytes| CString::new(bytes).ok());
    // SAFETY: The function allocated the folder, whose last use is above.
    unsafe { free(folder.cast()) };
    let Some(shown) = shown else { return found };
    // SAFETY: The function allocated the path; the caller frees the copy instead.
    unsafe {
        free(found.cast());
        strdup(shown.as_ptr())
    }
}

/// It asks SDL for nothing, so no event of the system arrives.
#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_PollEvent(place: *mut EventBytes) -> c_int {
    let Some(event) = Session::lock().poll() else {
        return 0;
    };
    // SAFETY: The module's contract; the games pass a place for the event.
    unsafe { place.write(event.bytes()) };
    1
}

/// The games ask only for the motions that wait behind the one they handle.
#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_PeepEvents(
    place: *mut EventBytes,
    count: c_int,
    _action: c_int,
    first: u32,
    last: u32,
) -> c_int {
    const SDL_MOUSEMOTION: u32 = 0x400;
    if (count, first, last) != (1, SDL_MOUSEMOTION, SDL_MOUSEMOTION) {
        stop("SDL_PeepEvents is answered for one mouse motion only");
    }
    let Some(event) = Session::lock().player.poll_motion() else {
        return 0;
    };
    // SAFETY: The module's contract; the games pass a place for one event.
    unsafe { place.write(event.bytes()) };
    1
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_GetModState() -> c_uint {
    KEYBOARD.modifiers.load(Relaxed)
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_GetKeyboardState(count: *mut c_int) -> *const u8 {
    if !count.is_null() {
        // SAFETY: The module's contract; the caller passes null or a place for the count.
        unsafe { count.write(512) };
    }
    KEYBOARD.keys.as_ptr().cast()
}

/// Record the update, then let SDL make it.
#[expect(
    unsafe_code,
    reason = "replaces SDL's function and reads the window's surface"
)]
#[unsafe(no_mangle)]
extern "C" fn SDL_UpdateWindowSurfaceRects(
    window: *mut c_void,
    rects: *const Rect,
    count: c_int,
) -> c_int {
    type GetSurface = extern "C" fn(*mut c_void) -> *const Surface;
    type Update = extern "C" fn(*mut c_void, *const Rect, c_int) -> c_int;
    // SAFETY: SDL 2 declares the two functions with these types.
    let (get_surface, update) = unsafe {
        (
            std::mem::transmute::<*mut c_void, GetSurface>(next(c"SDL_GetWindowSurface")),
            std::mem::transmute::<*mut c_void, Update>(next(c"SDL_UpdateWindowSurfaceRects")),
        )
    };
    // SAFETY: SDL returns the surface it updates from, or null, and keeps it until the window
    // changes its size, which the game does itself.
    let surface = unsafe { get_surface(window).as_ref() }
        .unwrap_or_else(|| stop("the window has no surface"));
    let (width, height, pitch) = (
        size(surface.width),
        size(surface.height),
        size(surface.pitch) / 4,
    );
    // SAFETY: A window's surface under SDL's dummy driver has 4 bytes a pixel, rows of `pitch`
    // bytes and no lock; the caller passes `count` rectangles. Nothing writes either meanwhile.
    let (words, rects) = unsafe {
        (
            std::slice::from_raw_parts(surface.pixels, pitch * height),
            std::slice::from_raw_parts(rects, size(count)),
        )
    };
    let pixels = Pixels {
        width,
        height,
        pitch,
        words,
    };
    Session::lock().show(&pixels, rects);
    update(window, rects.as_ptr(), count)
}

/// Record the frame that the game drew through OpenGL, then let SDL show it.
///
/// SDL's offscreen driver keeps the buffer it made with the window, so a window that grew
/// has pixels which that buffer lacks; OpenGL leaves those as they are here, black.
#[expect(
    unsafe_code,
    reason = "replaces SDL's function and reads the window's back buffer"
)]
#[unsafe(no_mangle)]
extern "C" fn SDL_GL_SwapWindow(window: *mut c_void) {
    type GetProcAddress = extern "C" fn(*const c_char) -> *mut c_void;
    type GetDrawableSize = extern "C" fn(*mut c_void, *mut c_int, *mut c_int);
    type SwapWindow = extern "C" fn(*mut c_void);
    type ReadPixels = unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_uint, c_uint, *mut u32);
    const GL_BGRA: c_uint = 0x80E1;
    const GL_UNSIGNED_BYTE: c_uint = 0x1401;
    // SAFETY: SDL 2 declares the three functions with these types.
    let (get_proc_address, get_drawable_size, swap_window) = unsafe {
        (
            std::mem::transmute::<*mut c_void, GetProcAddress>(next(c"SDL_GL_GetProcAddress")),
            std::mem::transmute::<*mut c_void, GetDrawableSize>(next(c"SDL_GL_GetDrawableSize")),
            std::mem::transmute::<*mut c_void, SwapWindow>(next(c"SDL_GL_SwapWindow")),
        )
    };
    let read_pixels = get_proc_address(c"glReadPixels".as_ptr());
    if read_pixels.is_null() {
        stop("OpenGL has no glReadPixels");
    }
    // SAFETY: OpenGL declares the function with this type.
    let read_pixels = unsafe { std::mem::transmute::<*mut c_void, ReadPixels>(read_pixels) };
    let (mut columns, mut rows) = (0, 0);
    get_drawable_size(window, &raw mut columns, &raw mut rows);
    let (width, height) = (size(columns), size(rows));
    let mut words = vec![0; width * height];
    // SAFETY: The module's contract for OpenGL, so this fills exactly the window's pixels, of 4
    // bytes each.
    unsafe {
        read_pixels(
            0,
            0,
            columns,
            rows,
            GL_BGRA,
            GL_UNSIGNED_BYTE,
            words.as_mut_ptr(),
        );
    };
    let pixels = Pixels {
        width,
        height,
        pitch: width,
        words: &turned_over(&words, width),
    };
    let whole = Rect {
        x: 0,
        y: 0,
        w: columns,
        h: rows,
    };
    Session::lock().show(&pixels, &[whole]);
    swap_window(window);
}
