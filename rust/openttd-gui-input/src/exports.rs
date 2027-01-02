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
use std::mem::MaybeUninit;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use crate::clock::{Clock, SECOND};
use crate::peer::{Listener, Peers};
use crate::screen::{Pixels, Rect, Screen, step_start, turned_over};
use crate::script::{Action, EventBytes, Keyboard, Player};
use crate::{next, set_errno, stop};

/// The byte that every random byte is.
const RANDOM: u8 = 0x5A;
/// The largest record; a scenario this restless needs another view or fewer rounds.
const RECORD_LIMIT: usize = 512 << 20;

/// The files that a process may have open at once.
const FILES: usize = 1024;

static CLOCK: Clock = Clock::new();
static KEYBOARD: Keyboard = Keyboard::new();
/// The window that the game last created or updated, for `resize` and call logging.
static WINDOW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// The sockets by which the game is connected to a peer. The library's own files pass through its
/// `send` and `close` as well, some of them while the session is locked; this tells them apart.
static CONNECTED: [AtomicBool; FILES] = [const { AtomicBool::new(false) }; FILES];
/// The game's listening socket, or `-1` while it is not listening.
static LISTENING: Listener = Listener::new();
static SESSION: LazyLock<Mutex<Session>> = LazyLock::new(|| Mutex::new(Session::open()));

/// The script being played and the record being written.
struct Session {
    player: Player,
    screen: Screen,
    record: File,
    written: usize,
    peers: Peers,
    /// What the game did on the network, a line each: the round, the step, the other end, and the
    /// bytes in hexadecimal or a word.
    traffic: File,
    /// SDL calls whose effect no frame shows, a line each: the round, the step, the call and its
    /// arguments.
    calls: File,
    /// Whether `SDL_PollEvent` is currently draining `SDL_WINDOWEVENT`s from SDL itself.
    draining_system: bool,
}

impl Session {
    /// The harness gives each game a folder of its own as `HOME`.
    fn open() -> Self {
        let folder = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let script = std::fs::read_to_string(folder.join("gui-script.txt"))
            .unwrap_or_else(|error| stop(&format!("no script: {error}")));
        let player =
            Player::new(&script).unwrap_or_else(|line| stop(&format!("script line {line:?}")));
        let create = |name| {
            File::create(folder.join(name))
                .unwrap_or_else(|error| stop(&format!("no {name}: {error}")))
        };
        let record = create("gui-record.bin");
        let traffic = create("gui-network.txt");
        let calls = create("gui-calls.txt");
        Self {
            player,
            screen: Screen::default(),
            record,
            written: 0,
            peers: Peers::default(),
            traffic,
            calls,
            draining_system: false,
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

    /// Where the script is, for a line of the record.
    fn place(&self) -> String {
        format!("{} {}", self.player.round, self.player.step.unwrap_or(0))
    }

    /// Record what the game did on the network.
    fn note(&mut self, end: &str, what: &str) {
        let line = format!("{} {end} {what}\n", self.place());
        if let Err(error) = self.traffic.write_all(line.as_bytes()) {
            stop(&format!("the traffic cannot be written: {error}"));
        }
    }

    /// Record an SDL call and its arguments.
    fn call(&mut self, what: &str) {
        let line = format!("{} {what}\n", self.place());
        if let Err(error) = self.calls.write_all(line.as_bytes()) {
            stop(&format!("the calls cannot be written: {error}"));
        }
    }

    /// Advance the script by one action, returning any clipboard update to apply outside the lock.
    fn poll(&mut self) -> (Option<String>, Option<Action>) {
        let before = self.player.step;
        let action = self.player.poll().unwrap_or_else(|message| stop(message));
        if let Some(step) = self.player.step.filter(|_| self.player.step != before) {
            self.write(&step_start(self.player.round, step));
            openttd_gui_input_step(step);
        }
        let clipboard = self.player.clipboard.take();
        for order in std::mem::take(&mut self.player.orders) {
            self.peers
                .carry_out(order, LISTENING.get())
                .unwrap_or_else(|message| stop(&format!("{}: {message}", self.place())));
        }
        if let Some(Action::Event(event)) = &action {
            KEYBOARD.follow(event);
        }
        (clipboard, action)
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

/// Linux `CLOCK_REALTIME` (`time.h`), used by libstdc++'s `high_resolution_clock`.
const CLOCK_REALTIME: c_int = 0;

/// Cached per-process opt-in for deterministic stepped `CLOCK_REALTIME` reads (`OPENTTD_GUI_PERF_CLOCK=1`).
static PERF_CLOCK: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("OPENTTD_GUI_PERF_CLOCK").is_some_and(|value| value == "1"));

/// `SDL_AudioCallback`.
type AudioCallback = unsafe extern "C" fn(*mut c_void, *mut u8, c_int);

/// `SDL_AudioSpec`.
#[repr(C)]
struct AudioSpec {
    freq: c_int,
    format: u16,
    channels: u8,
    silence: u8,
    samples: u16,
    padding: u16,
    size: u32,
    callback: Option<AudioCallback>,
    userdata: *mut c_void,
}

/// Cached per-process opt-in for synchronous SDL audio callbacks (`OPENTTD_GUI_SOUND_TICKS=1`).
static SOUND_TICKS: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("OPENTTD_GUI_SOUND_TICKS").is_some_and(|value| value == "1"));

/// State of the emulated SDL audio device when `SOUND_TICKS` is enabled.
struct SoundDevice {
    callback: Option<AudioCallback>,
    buffer_size: usize,
    paused: bool,
}

static SOUND_DEVICE: Mutex<SoundDevice> = Mutex::new(SoundDevice {
    callback: None,
    buffer_size: 0,
    paused: true,
});

/// Drive one synchronous SDL audio mix callback when `SOUND_TICKS` is active and unpaused.
#[expect(
    unsafe_code,
    reason = "invokes the game's SDL audio callback synchronously with a live buffer"
)]
fn pump_sound_tick() {
    if !*SOUND_TICKS {
        return;
    }
    let (callback, buffer_size) = {
        let device = SOUND_DEVICE.lock().unwrap_or_else(PoisonError::into_inner);
        if device.paused {
            return;
        }
        let Some(callback) = device.callback else {
            return;
        };
        (callback, device.buffer_size)
    };
    let mut buffer = vec![0_u8; buffer_size];
    let len = c_int::try_from(buffer_size).unwrap_or_else(|_| stop("audio buffer too large"));
    // SAFETY: `callback` is the game's live `SDL_AudioCallback`, and `buffer` has `len` bytes.
    unsafe { callback(std::ptr::null_mut(), buffer.as_mut_ptr(), len) };
}

#[expect(
    unsafe_code,
    reason = "replaces SDL's function to avoid non-deterministic OS audio threads under SOUND_TICKS"
)]
#[unsafe(no_mangle)]
extern "C" fn SDL_OpenAudioDevice(
    device: *const c_char,
    iscapture: c_int,
    desired: *const AudioSpec,
    obtained: *mut AudioSpec,
    allowed_changes: c_int,
) -> u32 {
    if !*SOUND_TICKS {
        type OpenAudioDevice =
            extern "C" fn(*const c_char, c_int, *const AudioSpec, *mut AudioSpec, c_int) -> u32;
        // SAFETY: SDL 2 declares the function with this type.
        let real = unsafe {
            std::mem::transmute::<*mut c_void, OpenAudioDevice>(next(c"SDL_OpenAudioDevice"))
        };
        return real(device, iscapture, desired, obtained, allowed_changes);
    }
    if desired.is_null() {
        return 0;
    }
    // SAFETY: Read only the fields that OpenTTD's `SoundDriver_SDL::Start` initializes (`sdl2_s.cpp`
    // leaves `silence`, `padding`, `size`, and `userdata` uninitialized).
    let (freq, format, channels, samples, callback) = unsafe {
        (
            (&raw const (*desired).freq).read(),
            (&raw const (*desired).format).read(),
            (&raw const (*desired).channels).read(),
            (&raw const (*desired).samples).read(),
            (&raw const (*desired).callback).read(),
        )
    };
    let bytes_per_sample = u32::from(format & 0xFF) / 8;
    let buffer_size = u32::from(samples) * u32::from(channels) * bytes_per_sample;
    if !obtained.is_null() {
        // SAFETY: The caller passes a live writable `SDL_AudioSpec` for `obtained`.
        unsafe {
            obtained.write(AudioSpec {
                freq,
                format,
                channels,
                silence: 0,
                samples,
                padding: 0,
                size: buffer_size,
                callback,
                userdata: std::ptr::null_mut(),
            });
        }
    }
    let mut dev = SOUND_DEVICE.lock().unwrap_or_else(PoisonError::into_inner);
    dev.callback = callback;
    dev.buffer_size = buffer_size as usize;
    dev.paused = true;
    2
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_PauseAudioDevice(dev: u32, pause_on: c_int) {
    if !*SOUND_TICKS {
        type PauseAudioDevice = extern "C" fn(u32, c_int);
        // SAFETY: SDL 2 declares the function with this type.
        let real = unsafe {
            std::mem::transmute::<*mut c_void, PauseAudioDevice>(next(c"SDL_PauseAudioDevice"))
        };
        real(dev, pause_on);
        return;
    }
    if dev != 0 {
        SOUND_DEVICE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .paused = pause_on != 0;
    }
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_CloseAudio() {
    if !*SOUND_TICKS {
        type CloseAudio = extern "C" fn();
        // SAFETY: SDL 2 declares the function with this type.
        let real =
            unsafe { std::mem::transmute::<*mut c_void, CloseAudio>(next(c"SDL_CloseAudio")) };
        real();
        return;
    }
    let mut dev = SOUND_DEVICE.lock().unwrap_or_else(PoisonError::into_inner);
    dev.callback = None;
    dev.buffer_size = 0;
    dev.paused = true;
}

fn now() -> i64 {
    CLOCK
        .read()
        .unwrap_or_else(|| stop("the game reads the clock without ever sleeping"))
}

fn now_for(clock: c_int) -> i64 {
    if clock == CLOCK_REALTIME && *PERF_CLOCK {
        CLOCK
            .read_realtime_stepped()
            .unwrap_or_else(|| stop("the game reads the clock without ever sleeping"))
    } else {
        now()
    }
}

#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn clock_gettime(clock: c_int, time: *mut TimeSpec) -> c_int {
    let now = now_for(clock);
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

#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
unsafe extern "C" fn stat(path: *const c_char, place: *mut c_void) -> c_int {
    // SAFETY: The module's contract; the caller passes a path and a writable `struct stat`.
    unsafe { crate::certs::stat(path, place) }
}

#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
unsafe extern "C" fn stat64(path: *const c_char, place: *mut c_void) -> c_int {
    // SAFETY: The module's contract; the caller passes a path and a writable `struct stat64`.
    unsafe { crate::certs::stat64(path, place) }
}

#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
unsafe extern "C" fn statx(
    dirfd: c_int,
    path: *const c_char,
    flags: c_int,
    mask: c_uint,
    place: *mut c_void,
) -> c_int {
    // SAFETY: The module's contract; the caller passes a path and a writable `struct statx`.
    unsafe { crate::certs::statx(dirfd, path, flags, mask, place) }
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

fn hex(bytes: &[u8]) -> String {
    let digit = |value| char::from_digit(u32::from(value), 16).unwrap_or_default();
    bytes
        .iter()
        .flat_map(|byte| [digit(byte >> 4), digit(byte & 15)])
        .collect()
}

/// Whether the game is connected to a peer by this file.
fn connected(file: c_int) -> Option<&'static AtomicBool> {
    CONNECTED
        .get(usize::try_from(file).ok()?)
        .filter(|flag| flag.load(Relaxed))
}

/// The address and the port of a `struct sockaddr_in`, or `None` for another family.
#[expect(unsafe_code, reason = "reads the address that the game passes")]
fn internet_address(address: *const u8) -> Option<SocketAddrV4> {
    // SAFETY: The module's contract; an address begins with its family, and one of this family
    // has the port and the address after it.
    unsafe {
        (address.cast::<u16>().read_unaligned() == crate::AF_INET).then(|| {
            SocketAddrV4::new(
                Ipv4Addr::from(address.add(4).cast::<[u8; 4]>().read()),
                u16::from_be_bytes(address.add(2).cast::<[u8; 2]>().read()),
            )
        })
    }
}

/// Lead the game to a peer of the script, and refuse it any other address.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn connect(file: c_int, address: *const u8, length: c_uint) -> c_int {
    type Connect = extern "C" fn(c_int, *const u8, c_uint) -> c_int;
    const AF_UNIX: u16 = 1;
    const EINPROGRESS: c_int = 115;
    const ECONNREFUSED: c_int = 111;
    // SAFETY: The C library declares the function with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, Connect>(next(c"connect")) };
    // SAFETY: The module's contract; an address begins with its family.
    if unsafe { address.cast::<u16>().read_unaligned() } == AF_UNIX {
        return real(file, address, length);
    }
    let wanted = internet_address(address);
    let mut session = Session::lock();
    let Some((wanted, place)) =
        wanted.and_then(|wanted| Some((wanted, session.peers.place(wanted)?)))
    else {
        let refused = wanted.map_or_else(|| "IPv6".to_owned(), |wanted| wanted.to_string());
        session.note(&refused, "refused");
        set_errno(ECONNREFUSED);
        return -1;
    };
    let bytes = crate::encode_ipv4(place);
    // The games' sockets do not wait, so the call says that it is still connecting. The game is
    // told so however fast the kernel was, and finds itself connected when it next looks.
    if real(file, bytes.as_ptr(), 16) != 0
        && std::io::Error::last_os_error().raw_os_error() != Some(EINPROGRESS)
    {
        stop("the game cannot reach a peer");
    }
    let name = match session.peers.accept(file, wanted.port()) {
        Ok(name) => name.to_owned(),
        Err(message) => stop(&message),
    };
    session.note(&name, "connected");
    match usize::try_from(file)
        .ok()
        .and_then(|file| CONNECTED.get(file))
    {
        Some(flag) => flag.store(true, Relaxed),
        None => stop("the game has too many files open"),
    }
    set_errno(EINPROGRESS);
    -1
}

/// Record what the game sends to a peer.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn send(file: c_int, bytes: *const c_void, count: usize, flags: c_int) -> isize {
    type Send = extern "C" fn(c_int, *const c_void, usize, c_int) -> isize;
    // SAFETY: The C library declares the function with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, Send>(next(c"send")) };
    let sent = real(file, bytes, count, flags);
    if connected(file).is_some()
        && let Ok(sent) = usize::try_from(sent)
    {
        let mut session = Session::lock();
        let (name, bytes) = match session.peers.read(file, sent) {
            Ok((name, bytes)) => (name.to_owned(), bytes),
            Err(message) => stop(&message),
        };
        session.note(&name, &hex(&bytes));
    }
    sent
}

/// Record a datagram, which goes nowhere.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn sendto(
    _file: c_int,
    bytes: *const u8,
    count: usize,
    _flags: c_int,
    address: *const u8,
    _length: c_uint,
) -> isize {
    if address.is_null() {
        stop("sendto is answered for datagrams only");
    }
    // SAFETY: The module's contract; the caller passes this many bytes.
    let bytes = unsafe { std::slice::from_raw_parts(bytes, count) };
    let end = internet_address(address).map_or_else(|| "IPv6".to_owned(), |end| end.to_string());
    Session::lock().note(&end, &hex(bytes));
    count.cast_signed()
}

/// Record the game's listening socket so scripted peers can join it, ignoring the library's own
/// `TcpListener::bind` calls.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn listen(file: c_int, backlog: c_int) -> c_int {
    type Listen = extern "C" fn(c_int, c_int) -> c_int;
    // SAFETY: The C library declares the function with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, Listen>(next(c"listen")) };
    let result = real(file, backlog);
    LISTENING.observe_listen(file, result);
    result
}

/// Record a scripted peer that the game accepts on its listening socket.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn accept(file: c_int, address: *mut u8, length: *mut c_uint) -> c_int {
    type Accept = extern "C" fn(c_int, *mut u8, *mut c_uint) -> c_int;
    // SAFETY: The C library declares the function with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, Accept>(next(c"accept")) };
    let accepted = real(file, address, length);
    if accepted >= 0 && LISTENING.is(file) {
        let peer = crate::peer::peer_addr(accepted)
            .unwrap_or_else(|message| stop(&format!("accepted socket: {message}")));
        let mut session = Session::lock();
        let name = match session.peers.joined(accepted, peer) {
            Ok(name) => name.to_owned(),
            Err(message) => stop(&message),
        };
        session.note(&name, "joined");
        match usize::try_from(accepted)
            .ok()
            .and_then(|fd| CONNECTED.get(fd))
        {
            Some(flag) => flag.store(true, Relaxed),
            None => stop("the game has too many files open"),
        }
    }
    accepted
}

/// Record that the game closes its connection to a peer.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
unsafe extern "C" fn close(file: c_int) -> c_int {
    type Close = extern "C" fn(c_int) -> c_int;
    LISTENING.clear(file);
    if let Some(flag) = connected(file) {
        flag.store(false, Relaxed);
        let mut session = Session::lock();
        let name = match session.peers.closed(file) {
            Ok(name) => name.to_owned(),
            Err(message) => stop(&message),
        };
        session.note(&name, "closed");
    }
    // SAFETY: The C library declares the function with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, Close>(next(c"close")) };
    real(file)
}

/// A `struct addrinfo`, as far as hints may set it: the rest of theirs is zero.
#[repr(C)]
struct AddressHints {
    flags: c_int,
    family: c_int,
    kind: c_int,
    protocol: c_int,
    length: c_uint,
    address: *const c_void,
    name: *const c_char,
    next: *const c_void,
}

/// Read an address as it stands, so that no name is looked up.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn getaddrinfo(
    host: *const c_char,
    service: *const c_char,
    hints: *const AddressHints,
    found: *mut c_void,
) -> c_int {
    type GetAddrInfo =
        extern "C" fn(*const c_char, *const c_char, *const AddressHints, *mut c_void) -> c_int;
    const AI_NUMERICHOST: c_int = 4;
    // SAFETY: The module's contract; the caller passes null or its hints.
    let given = unsafe { hints.as_ref() };
    let hints = AddressHints {
        flags: given.map_or(0, |hints| hints.flags) | AI_NUMERICHOST,
        family: given.map_or(0, |hints| hints.family),
        kind: given.map_or(0, |hints| hints.kind),
        protocol: given.map_or(0, |hints| hints.protocol),
        length: 0,
        address: std::ptr::null(),
        name: std::ptr::null(),
        next: std::ptr::null(),
    };
    // SAFETY: The C library declares the function with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, GetAddrInfo>(next(c"getaddrinfo")) };
    real(host, service, &raw const hints, found)
}

/// A `struct sockaddr_in`.
#[repr(C)]
struct InternetAddress {
    family: u16,
    port: u16,
    address: [u8; 4],
    zero: [u8; 8],
}

/// A `struct ifaddrs`.
#[repr(C)]
struct Interface {
    next: *const c_void,
    name: *const c_char,
    flags: c_uint,
    address: *const InternetAddress,
    mask: *const InternetAddress,
    broadcast: *const InternetAddress,
    data: *const c_void,
}

/// Every machine has one network, of addresses that are kept for examples, so that a search of the
/// LAN sends the same on each.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn getifaddrs(place: *mut *const Interface) -> c_int {
    const IFF_UP_AND_BROADCAST: c_uint = 3;
    let of = |address| {
        std::ptr::from_ref(&*Box::leak(Box::new(InternetAddress {
            family: crate::AF_INET,
            port: 0,
            address,
            zero: [0; 8],
        })))
    };
    let interface = Interface {
        next: std::ptr::null(),
        name: c"lan".as_ptr(),
        flags: IFF_UP_AND_BROADCAST,
        address: of([192, 0, 2, 1]),
        mask: of([255, 255, 255, 0]),
        broadcast: of([192, 0, 2, 255]),
        data: std::ptr::null(),
    };
    // SAFETY: The module's contract; the caller passes a place for the list.
    unsafe { place.write(std::ptr::from_ref(&*Box::leak(Box::new(interface)))) };
    0
}

/// The list above stays: a game asks for it once.
#[expect(unsafe_code, reason = "replaces the C library's function")]
#[unsafe(no_mangle)]
extern "C" fn freeifaddrs(_list: *const Interface) {}

/// Format a nullable C string for `gui-calls.txt`.
#[expect(unsafe_code, reason = "reads the C string passed to an SDL function")]
fn c_text(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return "null".to_owned();
    }
    // SAFETY: The module's contract; the caller passes a NUL-terminated string or null.
    format!("{:?}", unsafe { CStr::from_ptr(pointer) }.to_string_lossy())
}

/// Describe a window pointer without leaking its address.
fn window_label(window: *mut c_void) -> &'static str {
    if window.is_null() {
        "null"
    } else if window == WINDOW.load(Relaxed) {
        "window"
    } else {
        "other"
    }
}

/// Resize the window that the game last created or updated.
#[expect(unsafe_code, reason = "calls SDL's function")]
fn resize_window(width: i32, height: i32) {
    type SetWindowSize = extern "C" fn(*mut c_void, c_int, c_int);
    let window = WINDOW.load(Relaxed);
    if window.is_null() {
        stop("no window to resize");
    }
    // SAFETY: SDL 2 declares the function with this type.
    let set_size =
        unsafe { std::mem::transmute::<*mut c_void, SetWindowSize>(next(c"SDL_SetWindowSize")) };
    set_size(window, width, height);
}

/// `SDL_Event` storage matching its size (56 bytes) and alignment (8 bytes on x86-64, since the
/// C union contains pointer members), kept in `MaybeUninit` because SDL leaves inactive union
/// tail bytes uninitialized when copying an `SDL_WindowEvent`.
#[repr(C, align(8))]
struct RawEvent([MaybeUninit<u8>; 56]);

/// Pull the next `SDL_WINDOWEVENT` from SDL's own event queue directly into `place` via a raw
/// byte copy, dropping other system events without materializing uninitialized tail bytes as `u8`.
#[expect(
    unsafe_code,
    reason = "calls SDL's function and copies raw SDL_Event bytes"
)]
unsafe fn poll_system_window_event(place: *mut EventBytes) -> bool {
    type PollEvent = unsafe extern "C" fn(*mut RawEvent) -> c_int;
    const SDL_WINDOWEVENT: u32 = 0x200;
    // SAFETY: SDL 2 declares `SDL_PollEvent(SDL_Event *)` taking an 8-byte-aligned 56-byte union,
    // which `RawEvent` matches on Linux x86-64.
    let real = unsafe { std::mem::transmute::<*mut c_void, PollEvent>(next(c"SDL_PollEvent")) };
    let mut raw = RawEvent([MaybeUninit::uninit(); 56]);
    // SAFETY: `raw` is 8-byte aligned and 56 bytes, valid for SDL to write an `SDL_Event`.
    while unsafe { real(&raw mut raw) } != 0 {
        // SAFETY: Every `SDL_Event` returned by `SDL_PollEvent` initializes its leading
        // `Uint32 type` discriminant at offset 0, and `raw` is 8-byte aligned.
        let kind = unsafe { (&raw const raw).cast::<u32>().read() };
        if kind == SDL_WINDOWEVENT {
            // SAFETY: Caller guarantees `place` is a live writable 56-byte `SDL_Event` slot that
            // does not overlap the local `raw`; copying `MaybeUninit<u8>` preserves uninitialized
            // tail bytes without creating an initialized `[u8; 56]` in Rust.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const raw).cast::<MaybeUninit<u8>>(),
                    place.cast::<MaybeUninit<u8>>(),
                    std::mem::size_of::<EventBytes>(),
                );
            }
            return true;
        }
    }
    false
}

/// Record the call, then create the window and remember it.
#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_CreateWindow(
    title: *const c_char,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    window_flags: u32,
) -> *mut c_void {
    type CreateWindow =
        extern "C" fn(*const c_char, c_int, c_int, c_int, c_int, u32) -> *mut c_void;
    Session::lock().call(&format!(
        "SDL_CreateWindow {} {x} {y} {width} {height} {window_flags:#x}",
        c_text(title)
    ));
    // SAFETY: SDL 2 declares the function with this type.
    let real =
        unsafe { std::mem::transmute::<*mut c_void, CreateWindow>(next(c"SDL_CreateWindow")) };
    let window = real(title, x, y, width, height, window_flags);
    if !window.is_null() {
        WINDOW.store(window, Relaxed);
    }
    window
}

#[expect(
    unsafe_code,
    reason = "replaces SDL's function and reads the icon size"
)]
#[unsafe(no_mangle)]
extern "C" fn SDL_SetWindowIcon(window: *mut c_void, icon: *const Surface) {
    type SetWindowIcon = extern "C" fn(*mut c_void, *const Surface);
    // SAFETY: The module's contract; the caller passes null or a live `SDL_Surface`.
    let icon_size = unsafe { icon.as_ref() }.map_or_else(
        || "null".to_owned(),
        |s| format!("{}x{}", s.width, s.height),
    );
    Session::lock().call(&format!(
        "SDL_SetWindowIcon {} {icon_size}",
        window_label(window)
    ));
    // SAFETY: SDL 2 declares the function with this type.
    let real =
        unsafe { std::mem::transmute::<*mut c_void, SetWindowIcon>(next(c"SDL_SetWindowIcon")) };
    real(window, icon);
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_SetHint(name: *const c_char, value: *const c_char) -> c_int {
    type SetHint = extern "C" fn(*const c_char, *const c_char) -> c_int;
    Session::lock().call(&format!("SDL_SetHint {} {}", c_text(name), c_text(value)));
    // SAFETY: SDL 2 declares the function with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, SetHint>(next(c"SDL_SetHint")) };
    real(name, value)
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_ShowCursor(toggle: c_int) -> c_int {
    type ShowCursor = extern "C" fn(c_int) -> c_int;
    Session::lock().call(&format!("SDL_ShowCursor {toggle}"));
    // SAFETY: SDL 2 declares the function with this type.
    let real = unsafe { std::mem::transmute::<*mut c_void, ShowCursor>(next(c"SDL_ShowCursor")) };
    real(toggle)
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_WarpMouseInWindow(window: *mut c_void, x: c_int, y: c_int) {
    type WarpMouseInWindow = extern "C" fn(*mut c_void, c_int, c_int);
    Session::lock().call(&format!(
        "SDL_WarpMouseInWindow {} {x} {y}",
        window_label(window)
    ));
    // SAFETY: SDL 2 declares the function with this type.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, WarpMouseInWindow>(next(c"SDL_WarpMouseInWindow"))
    };
    real(window, x, y);
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_SetRelativeMouseMode(enabled: c_int) -> c_int {
    type SetRelativeMouseMode = extern "C" fn(c_int) -> c_int;
    Session::lock().call(&format!("SDL_SetRelativeMouseMode {enabled}"));
    // SAFETY: SDL 2 declares the function with this type.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, SetRelativeMouseMode>(next(c"SDL_SetRelativeMouseMode"))
    };
    real(enabled)
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_StartTextInput() {
    type StartTextInput = extern "C" fn();
    Session::lock().call("SDL_StartTextInput");
    // SAFETY: SDL 2 declares the function with this type.
    let real =
        unsafe { std::mem::transmute::<*mut c_void, StartTextInput>(next(c"SDL_StartTextInput")) };
    real();
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_StopTextInput() {
    type StopTextInput = extern "C" fn();
    Session::lock().call("SDL_StopTextInput");
    // SAFETY: SDL 2 declares the function with this type.
    let real =
        unsafe { std::mem::transmute::<*mut c_void, StopTextInput>(next(c"SDL_StopTextInput")) };
    real();
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_SetWindowFullscreen(window: *mut c_void, window_flags: u32) -> c_int {
    type SetWindowFullscreen = extern "C" fn(*mut c_void, u32) -> c_int;
    Session::lock().call(&format!(
        "SDL_SetWindowFullscreen {} {window_flags:#x}",
        window_label(window)
    ));
    // SAFETY: SDL 2 declares the function with this type.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, SetWindowFullscreen>(next(c"SDL_SetWindowFullscreen"))
    };
    real(window, window_flags)
}

/// `SDL_DisplayMode`.
#[repr(C)]
struct DisplayMode {
    format: u32,
    width: c_int,
    height: c_int,
    refresh_rate: c_int,
    driverdata: *mut c_void,
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_GetDisplayMode(
    display_index: c_int,
    mode_index: c_int,
    mode: *mut DisplayMode,
) -> c_int {
    type GetDisplayMode = extern "C" fn(c_int, c_int, *mut DisplayMode) -> c_int;
    // SAFETY: SDL 2 declares the function with this type.
    let real =
        unsafe { std::mem::transmute::<*mut c_void, GetDisplayMode>(next(c"SDL_GetDisplayMode")) };
    let result = real(display_index, mode_index, mode);
    if result == 0
        && display_index == 0
        && mode_index == 0
        && !mode.is_null()
        && let Ok(rate) = std::env::var("OPENTTD_GUI_REFRESH_RATE")
        && let Ok(rate) = rate.parse::<c_int>()
    {
        // SAFETY: SDL filled `mode` cleanly when returning 0.
        unsafe { (*mode).refresh_rate = rate };
    }
    result
}

#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_GL_SetSwapInterval(interval: c_int) -> c_int {
    type SetSwapInterval = extern "C" fn(c_int) -> c_int;
    Session::lock().call(&format!("SDL_GL_SetSwapInterval {interval}"));
    // SAFETY: SDL 2 declares the function with this type.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, SetSwapInterval>(next(c"SDL_GL_SetSwapInterval"))
    };
    real(interval)
}

/// Answer from the script, or drain SDL's own `SDL_WINDOWEVENT`s when the script asks for `system`.
#[expect(unsafe_code, reason = "replaces SDL's function")]
#[unsafe(no_mangle)]
extern "C" fn SDL_PollEvent(place: *mut EventBytes) -> c_int {
    loop {
        if Session::lock().draining_system {
            // SAFETY: The module's contract; the games pass a live writable `SDL_Event` slot.
            if unsafe { poll_system_window_event(place) } {
                return 1;
            }
            Session::lock().draining_system = false;
        }
        let (clipboard, action) = Session::lock().poll();
        if let Some(text) = clipboard {
            set_clipboard(&text);
        }
        match action {
            None => {
                pump_sound_tick();
                return 0;
            }
            Some(Action::Event(event)) => {
                // SAFETY: The module's contract; the games pass a place for the event.
                unsafe { place.write(event.bytes()) };
                return 1;
            }
            Some(Action::Resize { width, height }) => resize_window(width, height),
            Some(Action::System) => Session::lock().draining_system = true,
        }
    }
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
    WINDOW.store(window, Relaxed);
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
    WINDOW.store(window, Relaxed);
    Session::lock().show(&pixels, &[whole]);
    swap_window(window);
}
