/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Interposed C library and SDL 2 functions for `openttd-net-preload`.
//!
//! # Safety
//!
//! Each exported symbol matches the C ABI and pointer preconditions of the Linux x86-64 C library
//! or SDL 2 function it interposes: callers pass valid readable/writable buffers according to the
//! standard contract of each function.

use std::ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void};
use std::sync::atomic::{AtomicPtr, Ordering};

use crate::clock::{offset_secs, real_clock_gettime};
use crate::lifecycle::{
    client_sync_enabled, observes_fwrite, on_game_select_after, on_game_select_before,
    on_pthread_join, on_stderr_write, on_thread_named,
};
use crate::loopback::{
    AF_INET, AF_INET6, AddrInfo, advance_game_turn, enabled as loopback_enabled,
    encode_ipv4_loopback, is_game_thread, is_local_sockaddr, record_game_thread, udp_redirect_port,
    wait_for_game_turn,
};
use crate::sdl_control::{
    fast_forward_enabled, fast_forward_keyboard_state, has_pending_event, next_event,
    set_text_input_active,
};
use crate::sdl_quit::{SDL_EVENT_SIZE, has_quit_trigger, take_quit_trigger, write_sdl_quit_event};
use crate::{CLOCK_MONOTONIC, TimeSpec, next, write_stderr};

/// Linux `AF_UNSPEC` (`sys/socket.h`).
const AF_UNSPEC: c_int = 0;
/// Linux `SOL_SOCKET` / `SO_BROADCAST` (`sys/socket.h`).
const SOL_SOCKET: c_int = 1;
const SO_BROADCAST: c_int = 6;
/// Linux `getaddrinfo` flags (`netdb.h`).
const AI_NUMERICHOST: c_int = 4;
const AI_ADDRCONFIG: c_int = 0x0020;

/// Resolve and cache an `RTLD_NEXT` symbol pointer once per process.
fn cached_next(slot: &AtomicPtr<c_void>, name: &CStr) -> *mut c_void {
    let ptr = slot.load(Ordering::Acquire);
    if !ptr.is_null() {
        return ptr;
    }
    let resolved = next(name);
    slot.store(resolved, Ordering::Release);
    resolved
}

/// Advance the `#1016` resolver barrier when loopback mode is active and the caller is the
/// game-loop thread.
fn maybe_advance_game_turn() {
    if loopback_enabled() && is_game_thread() {
        advance_game_turn();
    }
}

/// Interpose `clock_gettime` to add the IPC offset on `CLOCK_MONOTONIC` (shifting both Rust's
/// `libc::clock_gettime` and libstdc++'s `steady_clock::now()` once) and advance the `#1016`
/// barrier on game-thread reads.
#[expect(unsafe_code, reason = "replaces the C library's clock_gettime")]
#[unsafe(no_mangle)]
extern "C" fn clock_gettime(clock: c_int, tp: *mut TimeSpec) -> c_int {
    let res = real_clock_gettime(clock, tp);
    if res == 0 && clock == CLOCK_MONOTONIC && !tp.is_null() {
        maybe_advance_game_turn();
        let offset = offset_secs();
        if offset != 0 {
            // SAFETY: The module's contract; `clock_gettime` succeeded on a live writable `tp`.
            unsafe {
                (*tp).tv_sec = (*tp).tv_sec.wrapping_add(offset);
            }
        }
    }
    res
}

/// Interpose `pthread_setname_np` to record `"ottd:game"`, optionally log thread starts, and
/// hold `"ottd:savegame"` when `OPENTTD_NET_HOLD_SAVE_DIR` requests it.
#[expect(unsafe_code, reason = "replaces pthread_setname_np")]
#[unsafe(no_mangle)]
extern "C" fn pthread_setname_np(thread: usize, name: *const c_char) -> c_int {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type SetName = extern "C" fn(usize, *const c_char) -> c_int;
    // SAFETY: glibc declares `pthread_setname_np` with this signature.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, SetName>(cached_next(&REAL, c"pthread_setname_np"))
    };
    let res = real(thread, name);
    if res == 0 && !name.is_null() {
        // SAFETY: `name` is a live NUL-terminated thread name string.
        let bytes = unsafe { CStr::from_ptr(name) }.to_bytes();
        if bytes == b"ottd:game" {
            record_game_thread(thread as u64);
        }
        on_thread_named(thread as u64, bytes);
    }
    res
}

/// Interpose `pthread_join` to log `NET574 save awaited` when the game thread awaits a held
/// savegame thread (C++ `std::thread::join` calls `pthread_join@plt` directly).
#[expect(unsafe_code, reason = "replaces pthread_join")]
#[unsafe(no_mangle)]
extern "C" fn pthread_join(thread: usize, retval: *mut *mut c_void) -> c_int {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type Join = extern "C" fn(usize, *mut *mut c_void) -> c_int;
    on_pthread_join(thread as u64);
    // SAFETY: glibc declares `pthread_join` with this signature.
    let real =
        unsafe { std::mem::transmute::<*mut c_void, Join>(cached_next(&REAL, c"pthread_join")) };
    real(thread, retval)
}

/// Interpose `fwrite` to observe unbuffered stderr `SendSync` / `Receive_SERVER_SYNC` lines
/// strictly after `RTLD_NEXT` `fwrite` finishes.
#[expect(unsafe_code, reason = "replaces the C library's fwrite")]
#[unsafe(no_mangle)]
extern "C" fn fwrite(ptr: *const c_void, size: usize, nmemb: usize, stream: *mut c_void) -> usize {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type FWrite = extern "C" fn(*const c_void, usize, usize, *mut c_void) -> usize;
    unsafe extern "C" {
        fn fileno(stream: *mut c_void) -> c_int;
    }
    // SAFETY: The C library declares `fwrite` with this signature.
    let real = unsafe { std::mem::transmute::<*mut c_void, FWrite>(cached_next(&REAL, c"fwrite")) };
    let written = real(ptr, size, nmemb, stream);
    if observes_fwrite()
        && written > 0
        && size > 0
        && !ptr.is_null()
        && !stream.is_null()
        // SAFETY: `stream` is a live `FILE *` accepted by `real` above.
        && unsafe { fileno(stream) } == 2
        && let Some(byte_len) = size.checked_mul(written)
    {
        // SAFETY: `real` just read `byte_len` bytes from `ptr`.
        let slice = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), byte_len) };
        on_stderr_write(slice);
    }
    written
}

/// Whether any descriptor bit `< nfds` (capped at `FD_SETSIZE = 1024`) is set in `fd_set`.
///
/// # Safety
/// `set` must be a valid initialized Linux `fd_set` (`128` bytes).
#[expect(unsafe_code, reason = "inspects a Linux fd_set returned by select")]
unsafe fn fd_set_has_any(set: *const c_void, nfds: c_int) -> bool {
    let Ok(bits) = usize::try_from(nfds) else {
        return false;
    };
    let bits = bits.min(1024);
    if bits == 0 {
        return false;
    }
    let full_bytes = bits / 8;
    let rem_bits = bits % 8;
    let total_bytes = full_bytes + usize::from(rem_bits != 0);
    // SAFETY: Linux `fd_set` is 128 bytes (`1024` bits) and `total_bytes <= 128`.
    let bytes = unsafe { std::slice::from_raw_parts(set.cast::<u8>(), total_bytes) };
    if bytes[..full_bytes].iter().any(|&b| b != 0) {
        return true;
    }
    rem_bits != 0 && (bytes[full_bytes] & ((1_u8 << rem_bits) - 1)) != 0
}

/// Interpose `select` to advance the `#1016` resolver barrier and client sync turn-completion
/// markers on the game-loop thread.
#[expect(unsafe_code, reason = "replaces the C library's select")]
#[unsafe(no_mangle)]
extern "C" fn select(
    nfds: c_int,
    readfds: *mut c_void,
    writefds: *mut c_void,
    exceptfds: *mut c_void,
    timeout: *mut c_void,
) -> c_int {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type Select = extern "C" fn(c_int, *mut c_void, *mut c_void, *mut c_void, *mut c_void) -> c_int;
    let game_thread = is_game_thread();
    if loopback_enabled() && game_thread {
        advance_game_turn();
    }
    let track_sync = client_sync_enabled() && game_thread;
    if track_sync {
        on_game_select_before();
    }
    // SAFETY: The C library declares `select` with this signature.
    let real = unsafe { std::mem::transmute::<*mut c_void, Select>(cached_next(&REAL, c"select")) };
    let res = real(nfds, readfds, writefds, exceptfds, timeout);
    if track_sync {
        // SAFETY: `real` succeeded on a live `readfds` `fd_set`.
        let read_ready = res > 0 && !readfds.is_null() && unsafe { fd_set_has_any(readfds, nfds) };
        on_game_select_after(read_ready);
    }
    res
}

/// Interpose `pselect` to advance the `#1016` resolver barrier on the game-loop thread.
#[expect(unsafe_code, reason = "replaces the C library's pselect")]
#[unsafe(no_mangle)]
extern "C" fn pselect(
    nfds: c_int,
    readfds: *mut c_void,
    writefds: *mut c_void,
    exceptfds: *mut c_void,
    timeout: *const c_void,
    sigmask: *const c_void,
) -> c_int {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type PSelect = extern "C" fn(
        c_int,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *const c_void,
        *const c_void,
    ) -> c_int;
    maybe_advance_game_turn();
    // SAFETY: The C library declares `pselect` with this signature.
    let real =
        unsafe { std::mem::transmute::<*mut c_void, PSelect>(cached_next(&REAL, c"pselect")) };
    real(nfds, readfds, writefds, exceptfds, timeout, sigmask)
}

/// Interpose `poll` to advance the `#1016` resolver barrier on the game-loop thread.
#[expect(unsafe_code, reason = "replaces the C library's poll")]
#[unsafe(no_mangle)]
extern "C" fn poll(fds: *mut c_void, nfds: c_ulong, timeout: c_int) -> c_int {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type Poll = extern "C" fn(*mut c_void, c_ulong, c_int) -> c_int;
    maybe_advance_game_turn();
    // SAFETY: The C library declares `poll` with this signature.
    let real = unsafe { std::mem::transmute::<*mut c_void, Poll>(cached_next(&REAL, c"poll")) };
    real(fds, nfds, timeout)
}

/// Interpose `nanosleep` to advance the `#1016` resolver barrier on the game-loop thread.
#[expect(unsafe_code, reason = "replaces the C library's nanosleep")]
#[unsafe(no_mangle)]
extern "C" fn nanosleep(req: *const TimeSpec, rem: *mut TimeSpec) -> c_int {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type NanoSleep = extern "C" fn(*const TimeSpec, *mut TimeSpec) -> c_int;
    maybe_advance_game_turn();
    // SAFETY: The C library declares `nanosleep` with this signature.
    let real =
        unsafe { std::mem::transmute::<*mut c_void, NanoSleep>(cached_next(&REAL, c"nanosleep")) };
    real(req, rem)
}

/// Interpose `clock_nanosleep` to advance the `#1016` resolver barrier on the game-loop thread
/// and keep `TIMER_ABSTIME` sleeps consistent with any active `CLOCK_MONOTONIC` offset.
#[expect(unsafe_code, reason = "replaces the C library's clock_nanosleep")]
#[unsafe(no_mangle)]
extern "C" fn clock_nanosleep(
    clockid: c_int,
    flags: c_int,
    req: *const TimeSpec,
    rem: *mut TimeSpec,
) -> c_int {
    const TIMER_ABSTIME: c_int = 1;
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type ClockNanoSleep = extern "C" fn(c_int, c_int, *const TimeSpec, *mut TimeSpec) -> c_int;
    maybe_advance_game_turn();
    // SAFETY: The C library declares `clock_nanosleep` with this signature.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, ClockNanoSleep>(cached_next(&REAL, c"clock_nanosleep"))
    };
    if clockid == CLOCK_MONOTONIC && (flags & TIMER_ABSTIME) != 0 && !req.is_null() {
        let offset = offset_secs();
        if offset != 0 {
            // SAFETY: The module's contract; `req` is a live `TimeSpec`.
            let mut adjusted = unsafe { *req };
            adjusted.tv_sec = adjusted.tv_sec.saturating_sub(offset);
            return real(clockid, flags, &raw const adjusted, rem);
        }
    }
    real(clockid, flags, req, rem)
}

/// Whether the calling thread's pthread name is `"ottd:resolve"`.
#[expect(
    unsafe_code,
    reason = "queries pthread_getname_np on the current thread"
)]
fn is_resolver_thread() -> bool {
    unsafe extern "C" {
        fn pthread_self() -> usize;
        fn pthread_getname_np(thread: usize, name: *mut c_char, len: usize) -> c_int;
    }
    let mut name = [0_u8; 16];
    // SAFETY: `name` is a 16-byte writable buffer on the stack.
    let res = unsafe { pthread_getname_np(pthread_self(), name.as_mut_ptr().cast(), name.len()) };
    if res != 0 {
        return false;
    }
    let end = name
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(name.len());
    &name[..end] == b"ottd:resolve"
}

/// Interpose `getaddrinfo` to order `"ottd:resolve"` behind a post-spawn game-loop turn and
/// resolve numerically (`localhost` -> `::1` then `127.0.0.1`).
#[expect(unsafe_code, reason = "replaces the C library's getaddrinfo")]
#[unsafe(no_mangle)]
extern "C" fn getaddrinfo(
    node: *const c_char,
    service: *const c_char,
    hints: *const AddrInfo,
    res: *mut *mut AddrInfo,
) -> c_int {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type GetAddrInfo =
        extern "C" fn(*const c_char, *const c_char, *const AddrInfo, *mut *mut AddrInfo) -> c_int;
    unsafe extern "C" {
        fn freeaddrinfo(res: *mut AddrInfo);
    }
    // SAFETY: The C library declares `getaddrinfo` with this signature.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, GetAddrInfo>(cached_next(&REAL, c"getaddrinfo"))
    };
    if !loopback_enabled() {
        return real(node, service, hints, res);
    }

    if is_resolver_thread() {
        let ordered = wait_for_game_turn();
        write_stderr(if ordered {
            b"RESOLVE ordered\n"
        } else {
            b"RESOLVE expired\n"
        });
    }

    let mut numeric = if hints.is_null() {
        AddrInfo::zeroed()
    } else {
        // SAFETY: The module's contract; non-null `hints` points to a readable `AddrInfo`.
        unsafe { hints.read() }
    };
    numeric.flags |= AI_NUMERICHOST;

    let is_localhost = !node.is_null()
        // SAFETY: The module's contract; non-null `node` is a NUL-terminated string.
        && unsafe { CStr::from_ptr(node) }.to_bytes() == b"localhost";
    if !is_localhost {
        return real(node, service, &raw const numeric, res);
    }

    numeric.flags &= !AI_ADDRCONFIG;
    if numeric.family == c_int::from(AF_INET) {
        return real(c"127.0.0.1".as_ptr(), service, &raw const numeric, res);
    }
    if numeric.family == c_int::from(AF_INET6) {
        return real(c"::1".as_ptr(), service, &raw const numeric, res);
    }
    if numeric.family != AF_UNSPEC {
        return real(node, service, &raw const numeric, res);
    }

    let err = real(c"::1".as_ptr(), service, &raw const numeric, res);
    if err != 0 {
        return err;
    }
    // SAFETY: `real` succeeded and wrote a non-null `AddrInfo` head to `*res`.
    let next_slot = unsafe { &raw mut (**res).next };
    let err2 = real(
        c"127.0.0.1".as_ptr(),
        service,
        &raw const numeric,
        next_slot,
    );
    if err2 != 0 {
        // SAFETY: `*res` was allocated by `getaddrinfo` above and has not been handed back.
        unsafe {
            freeaddrinfo(*res);
            *res = std::ptr::null_mut();
        }
    }
    err2
}

/// Interpose `connect` to forbid off-machine connections when `OPENTTD_NET_LOOPBACK=1`.
#[expect(unsafe_code, reason = "replaces the C library's connect")]
#[unsafe(no_mangle)]
extern "C" fn connect(sock: c_int, address: *const u8, length: c_uint) -> c_int {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type Connect = extern "C" fn(c_int, *const u8, c_uint) -> c_int;
    // SAFETY: The C library declares `connect` with this signature.
    let real =
        unsafe { std::mem::transmute::<*mut c_void, Connect>(cached_next(&REAL, c"connect")) };
    if loopback_enabled()
        // SAFETY: The module's contract; `address` is readable for `length` bytes.
        && !unsafe { is_local_sockaddr(address, length) }
    {
        write_stderr(b"CONNECT leaves this machine\n");
        std::process::abort();
    }
    real(sock, address, length)
}

/// Interpose `sendto` to forbid off-machine datagrams (redirecting IPv4 `SO_BROADCAST` when
/// `OPENTTD_NET_UDP_PORT` is set).
#[expect(unsafe_code, reason = "replaces the C library's sendto")]
#[unsafe(no_mangle)]
extern "C" fn sendto(
    sock: c_int,
    data: *const c_void,
    size: usize,
    flags: c_int,
    address: *const u8,
    length: c_uint,
) -> isize {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type SendTo = extern "C" fn(c_int, *const c_void, usize, c_int, *const u8, c_uint) -> isize;
    unsafe extern "C" {
        fn getsockopt(
            sockfd: c_int,
            level: c_int,
            optname: c_int,
            optval: *mut c_void,
            optlen: *mut c_uint,
        ) -> c_int;
    }
    // SAFETY: The C library declares `sendto` with this signature.
    let real = unsafe { std::mem::transmute::<*mut c_void, SendTo>(cached_next(&REAL, c"sendto")) };
    if !loopback_enabled()
        || address.is_null()
        // SAFETY: The module's contract; non-null `address` is readable for `length` bytes.
        || unsafe { is_local_sockaddr(address, length) }
    {
        return real(sock, data, size, flags, address, length);
    }

    let is_ipv4 = length >= 2
        // SAFETY: `length >= 2` and `address` is non-null.
        && unsafe { address.cast::<u16>().read_unaligned() } == AF_INET;
    let mut broadcast: c_int = 0;
    let mut optlen: c_uint = 4;
    let can_redirect = is_ipv4
        && udp_redirect_port().is_some()
        // SAFETY: `broadcast` is a live writable `c_int` of size 4.
        && unsafe {
            getsockopt(
                sock,
                SOL_SOCKET,
                SO_BROADCAST,
                (&raw mut broadcast).cast(),
                &raw mut optlen,
            ) == 0
        }
        && broadcast != 0;
    if let Some(port) = udp_redirect_port().filter(|_| can_redirect) {
        let peer = encode_ipv4_loopback(port);
        return real(sock, data, size, flags, peer.as_ptr(), 16);
    }

    write_stderr(b"SENDTO leaves this machine\n");
    std::process::abort();
}

/// Interpose `SDL_StartTextInput` to track focused text-input state for password injection.
#[expect(unsafe_code, reason = "replaces SDL 2's SDL_StartTextInput")]
#[unsafe(no_mangle)]
extern "C" fn SDL_StartTextInput() {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type StartTextInput = extern "C" fn();
    // SAFETY: SDL 2 declares `SDL_StartTextInput` with this signature.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, StartTextInput>(cached_next(
            &REAL,
            c"SDL_StartTextInput",
        ))
    };
    real();
    set_text_input_active(true);
}

/// Interpose `SDL_StopTextInput` to track unfocused text-input state for password injection.
#[expect(unsafe_code, reason = "replaces SDL 2's SDL_StopTextInput")]
#[unsafe(no_mangle)]
extern "C" fn SDL_StopTextInput() {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type StopTextInput = extern "C" fn();
    set_text_input_active(false);
    // SAFETY: SDL 2 declares `SDL_StopTextInput` with this signature.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, StopTextInput>(cached_next(&REAL, c"SDL_StopTextInput"))
    };
    real();
}

/// Interpose `SDL_GetKeyboardState` to hold `SDL_SCANCODE_TAB` when `OPENTTD_NET_FAST_FORWARD=1`.
#[expect(unsafe_code, reason = "replaces SDL 2's SDL_GetKeyboardState")]
#[unsafe(no_mangle)]
extern "C" fn SDL_GetKeyboardState(numkeys: *mut c_int) -> *const u8 {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type GetKeyboardState = extern "C" fn(*mut c_int) -> *const u8;
    if fast_forward_enabled() {
        let (ptr, len) = fast_forward_keyboard_state();
        if !numkeys.is_null() {
            // SAFETY: The module's contract; non-null `numkeys` points to a writable `c_int`.
            unsafe {
                numkeys.write(c_int::try_from(len).unwrap_or(512));
            }
        }
        return ptr;
    }
    // SAFETY: SDL 2 declares `SDL_GetKeyboardState` with this signature.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, GetKeyboardState>(cached_next(
            &REAL,
            c"SDL_GetKeyboardState",
        ))
    };
    real(numkeys)
}

/// Interpose `SDL_PollEvent` to inject `SDL_QUIT` (`OPENTTD_NET_SDL_QUIT_FILE`) or queued
/// console/password/exit events (`OPENTTD_NET_SDL_CMD_FILE`).
#[expect(unsafe_code, reason = "replaces SDL 2's SDL_PollEvent")]
#[unsafe(no_mangle)]
extern "C" fn SDL_PollEvent(event: *mut u8) -> c_int {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    type PollEvent = extern "C" fn(*mut u8) -> c_int;
    if event.is_null() {
        if has_quit_trigger() || has_pending_event() {
            return 1;
        }
    } else if take_quit_trigger() {
        // SAFETY: The module's contract; non-null `event` points to a writable `SDL_Event`.
        unsafe { write_sdl_quit_event(event) };
        return 1;
    } else if let Some(bytes) = next_event() {
        // SAFETY: The module's contract; non-null `event` is writable for `SDL_EVENT_SIZE` bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), event, SDL_EVENT_SIZE);
        }
        return 1;
    }
    // SAFETY: SDL 2 declares `SDL_PollEvent` with this signature.
    let real = unsafe {
        std::mem::transmute::<*mut c_void, PollEvent>(cached_next(&REAL, c"SDL_PollEvent"))
    };
    real(event)
}
