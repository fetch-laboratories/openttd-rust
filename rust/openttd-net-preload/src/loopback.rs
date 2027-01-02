/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Loopback-only network guard, UDP broadcast redirection, numeric `getaddrinfo`, and exact
//! game-thread `#1016` resolver ordering (`OPENTTD_NET_LOOPBACK=1`, `OPENTTD_NET_UDP_PORT`).

use std::ffi::{c_char, c_int, c_long, c_uint, c_void};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use crate::clock::real_monotonic_nanos;

/// Linux address families (`sys/socket.h`).
pub(crate) const AF_UNIX: u16 = 1;
pub(crate) const AF_INET: u16 = 2;
pub(crate) const AF_INET6: u16 = 10;
pub(crate) const AF_NETLINK: u16 = 16;

/// Linux x86-64 `SYS_gettid` syscall number.
const SYS_GETTID: c_long = 186;

/// Maximum real-time wait for a resolver barrier before logging `RESOLVE expired` (2 seconds).
const RESOLVER_TIMEOUT_NANOS: i64 = 2_000_000_000;
/// Wait slice so clock jumps on `CLOCK_MONOTONIC` cannot hang or shorten the 2-second deadline.
const WAIT_SLICE: Duration = Duration::from_millis(200);

/// Linux `struct addrinfo`.
#[repr(C)]
pub(crate) struct AddrInfo {
    pub(crate) flags: c_int,
    pub(crate) family: c_int,
    pub(crate) socktype: c_int,
    pub(crate) protocol: c_int,
    pub(crate) addrlen: c_uint,
    pub(crate) addr: *mut c_void,
    pub(crate) canonname: *mut c_char,
    pub(crate) next: *mut Self,
}

impl AddrInfo {
    /// Zero-initialized `addrinfo` hints.
    pub(crate) const fn zeroed() -> Self {
        Self {
            flags: 0,
            family: 0,
            socktype: 0,
            protocol: 0,
            addrlen: 0,
            addr: std::ptr::null_mut(),
            canonname: std::ptr::null_mut(),
            next: std::ptr::null_mut(),
        }
    }
}

static LOOPBACK_ENABLED: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("OPENTTD_NET_LOOPBACK").is_some_and(|value| value == "1"));

static UDP_REDIRECT_PORT: LazyLock<Option<u16>> = LazyLock::new(|| {
    std::env::var("OPENTTD_NET_UDP_PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
});

/// `pthread_t` recorded when `"ottd:game"` names itself, or `0` when single-threaded (`-D`/`-vnull`).
static GAME_THREAD: AtomicU64 = AtomicU64::new(0);

/// Whether `OPENTTD_NET_LOOPBACK=1` is active for this process.
pub(crate) fn enabled() -> bool {
    *LOOPBACK_ENABLED
}

/// Optional loopback port for redirecting IPv4 `SO_BROADCAST` datagrams (`OPENTTD_NET_UDP_PORT`).
pub(crate) fn udp_redirect_port() -> Option<u16> {
    *UDP_REDIRECT_PORT
}

/// Record the `pthread_t` handle of the `"ottd:game"` thread.
pub(crate) fn record_game_thread(thread: u64) {
    GAME_THREAD.store(thread, Ordering::Release);
}

/// Pure predicate deciding whether the caller is the game-loop thread.
///
/// When `"ottd:game"` has been registered (`game_thread != 0`, as under `-vsdl`), only that
/// thread matches; the display/main thread, HTTP worker, savegame thread, and resolver all return
/// `false`. When no `"ottd:game"` exists (`game_thread == 0`, as under `-D` or `-vnull`), only the
/// process main thread (`is_main_thread`) matches.
pub(crate) const fn is_game_thread_state(
    game_thread: u64,
    current_thread: u64,
    is_main_thread: bool,
) -> bool {
    if game_thread != 0 {
        current_thread == game_thread
    } else {
        is_main_thread
    }
}

/// Whether the calling thread is the active game-loop thread.
#[expect(
    unsafe_code,
    reason = "queries pthread_self, getpid and SYS_gettid to identify the game thread"
)]
pub(crate) fn is_game_thread() -> bool {
    unsafe extern "C" {
        fn pthread_self() -> usize;
        fn getpid() -> c_int;
        fn syscall(number: c_long, ...) -> c_long;
    }
    let game_thread = GAME_THREAD.load(Ordering::Acquire);
    if game_thread != 0 {
        // SAFETY: `pthread_self()` is always safe to call on any thread.
        let current = unsafe { pthread_self() } as u64;
        return is_game_thread_state(game_thread, current, false);
    }
    // SAFETY: `getpid()` and `syscall(SYS_gettid)` take no pointers and cannot fail on Linux.
    let is_main = unsafe { syscall(SYS_GETTID) == c_long::from(getpid()) };
    is_game_thread_state(0, 0, is_main)
}

/// Whether `raw` (`length` bytes of a Linux `struct sockaddr`) targets only this machine:
/// `AF_UNIX`, `AF_NETLINK`, IPv4 `127.0.0.0/8`, or IPv6 `::1`.
pub(crate) fn is_local_bytes(raw: &[u8]) -> bool {
    if raw.len() < 2 {
        return false;
    }
    let family = u16::from_ne_bytes([raw[0], raw[1]]);
    match family {
        AF_UNIX | AF_NETLINK => true,
        AF_INET => raw.len() >= 8 && raw[4] == 127,
        AF_INET6 => {
            raw.len() >= 24 && raw[8..24] == [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
        }
        _ => false,
    }
}

/// Whether a raw `struct sockaddr` pointer of `length` bytes is local to this machine.
///
/// # Safety
/// If `address` is non-null, it must be readable for `length` bytes.
#[expect(unsafe_code, reason = "reads the caller's sockaddr bytes")]
pub(crate) unsafe fn is_local_sockaddr(address: *const u8, length: c_uint) -> bool {
    if address.is_null() {
        return false;
    }
    let Ok(len) = usize::try_from(length) else {
        return false;
    };
    // SAFETY: The caller's contract guarantees `address` is readable for `len` bytes.
    let bytes = unsafe { std::slice::from_raw_parts(address, len) };
    is_local_bytes(bytes)
}

/// Encode `127.0.0.1:<port>` as a 16-byte Linux `struct sockaddr_in`.
pub(crate) fn encode_ipv4_loopback(port: u16) -> [u8; 16] {
    let mut bytes = [0_u8; 16];
    bytes[..2].copy_from_slice(&AF_INET.to_ne_bytes());
    bytes[2..4].copy_from_slice(&port.to_be_bytes());
    bytes[4..8].copy_from_slice(&[127, 0, 0, 1]);
    bytes
}

/// Decrements the barrier's waiter count when a `wait_for_turn` call returns.
struct WaiterGuard<'a>(&'a AtomicUsize);

impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Synchronizes `"ottd:resolve"` behind a post-spawn turn of the game-loop thread (#1016).
pub(crate) struct ResolverBarrier {
    waiters: AtomicUsize,
    generation: Mutex<u64>,
    changed: Condvar,
}

impl ResolverBarrier {
    /// Create a fresh barrier at generation 0.
    pub(crate) const fn new() -> Self {
        Self {
            waiters: AtomicUsize::new(0),
            generation: Mutex::new(0),
            changed: Condvar::new(),
        }
    }

    /// Advance the barrier when the game-loop thread reaches a post-spawn event.
    pub(crate) fn advance_turn(&self) {
        if self.waiters.load(Ordering::SeqCst) == 0 {
            return;
        }
        let mut generation = self
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *generation = generation.wrapping_add(1);
        drop(generation);
        self.changed.notify_all();
    }

    /// Wait until [`advance_turn`](Self::advance_turn) advances the generation past entry, or
    /// until `timeout_nanos` elapses on the real unshifted monotonic clock.
    pub(crate) fn wait_for_turn_with_clock(
        &self,
        timeout_nanos: i64,
        slice: Duration,
        now_nanos: impl Fn() -> i64,
    ) -> bool {
        let mut guard = self
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.waiters.fetch_add(1, Ordering::SeqCst);
        let _waiter = WaiterGuard(&self.waiters);
        let entered = *guard;
        let deadline = now_nanos().saturating_add(timeout_nanos);

        while *guard == entered {
            let remaining = deadline.saturating_sub(now_nanos());
            if remaining <= 0 {
                return false;
            }
            let wait_for = slice.min(Duration::from_nanos(remaining.cast_unsigned()));
            let (next_guard, _) = self
                .changed
                .wait_timeout(guard, wait_for)
                .unwrap_or_else(PoisonError::into_inner);
            guard = next_guard;
        }
        true
    }

    /// Wait up to 2 real seconds for a post-spawn game-loop turn.
    pub(crate) fn wait_for_turn(&self) -> bool {
        self.wait_for_turn_with_clock(RESOLVER_TIMEOUT_NANOS, WAIT_SLICE, real_monotonic_nanos)
    }
}

static BARRIER: ResolverBarrier = ResolverBarrier::new();

/// Advance the process-wide resolver barrier from the game-loop thread.
pub(crate) fn advance_game_turn() {
    BARRIER.advance_turn();
}

/// Wait on the process-wide resolver barrier from `"ottd:resolve"`.
pub(crate) fn wait_for_game_turn() -> bool {
    BARRIER.wait_for_turn()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn is_local_bytes_allows_only_loopback_and_local_families() {
        let unix = [AF_UNIX.to_ne_bytes()[0], AF_UNIX.to_ne_bytes()[1]];
        let netlink = [AF_NETLINK.to_ne_bytes()[0], AF_NETLINK.to_ne_bytes()[1]];
        assert!(is_local_bytes(&unix));
        assert!(is_local_bytes(&netlink));

        let loopback_v4 = encode_ipv4_loopback(3979);
        assert!(is_local_bytes(&loopback_v4));
        assert_eq!(u16::from_be_bytes([loopback_v4[2], loopback_v4[3]]), 3979);

        let mut other_127 = loopback_v4;
        other_127[7] = 42;
        assert!(is_local_bytes(&other_127));

        let mut public_v4 = loopback_v4;
        public_v4[4..8].copy_from_slice(&[192, 0, 2, 1]);
        assert!(!is_local_bytes(&public_v4));

        let mut v6 = [0_u8; 28];
        v6[..2].copy_from_slice(&AF_INET6.to_ne_bytes());
        assert!(!is_local_bytes(&v6));
        v6[23] = 1;
        assert!(is_local_bytes(&v6));
        v6[8] = 0x20;
        assert!(!is_local_bytes(&v6));

        // Truncated or unknown families are refused.
        assert!(!is_local_bytes(&AF_INET.to_ne_bytes()[..1]));
        assert!(!is_local_bytes(&loopback_v4[..7]));
        assert!(!is_local_bytes(&v6[..23]));
        let packet_family = 17_u16.to_ne_bytes();
        assert!(!is_local_bytes(&packet_family));
    }

    #[test]
    fn game_thread_predicate_isolates_sdl_display_thread() {
        // Single-threaded (-D / -vnull): game_thread == 0 -> main thread only.
        assert!(is_game_thread_state(0, 111, true));
        assert!(!is_game_thread_state(0, 222, false));

        // Threaded (-vsdl): game_thread != 0 -> only ottd:game, never display/main thread.
        assert!(is_game_thread_state(999, 999, false));
        assert!(!is_game_thread_state(999, 111, true));
        assert!(!is_game_thread_state(999, 222, false));
    }

    #[test]
    fn resolver_barrier_releases_on_advance_and_expires_on_deadline() {
        let barrier = Arc::new(ResolverBarrier::new());
        let ordered = Arc::new(AtomicBool::new(false));
        let b2 = Arc::clone(&barrier);
        let o2 = Arc::clone(&ordered);
        let waiter = std::thread::spawn(move || {
            let result = b2.wait_for_turn_with_clock(
                RESOLVER_TIMEOUT_NANOS,
                Duration::from_millis(20),
                real_monotonic_nanos,
            );
            o2.store(result, Ordering::Release);
        });

        while barrier.waiters.load(Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        barrier.advance_turn();
        waiter.join().expect("waiter exits");
        assert!(ordered.load(Ordering::Acquire));
        assert_eq!(barrier.waiters.load(Ordering::SeqCst), 0);

        // Without a game-thread turn, the bounded deadline expires cleanly.
        let expired = barrier.wait_for_turn_with_clock(
            20_000_000,
            Duration::from_millis(5),
            real_monotonic_nanos,
        );
        assert!(!expired);
        assert_eq!(barrier.waiters.load(Ordering::SeqCst), 0);
    }

    #[test]
    #[expect(
        unsafe_code,
        reason = "tests raw sockaddr and thread tracking on live buffers"
    )]
    fn defaults_and_helpers_cover_unused_exports_paths() {
        unsafe extern "C" {
            fn pthread_self() -> usize;
        }
        assert!(!enabled());
        assert_eq!(udp_redirect_port(), None);
        // SAFETY: `pthread_self()` is always safe to call on any thread.
        let self_tid = unsafe { pthread_self() } as u64;
        record_game_thread(self_tid);
        assert!(is_game_thread());
        let other = std::thread::spawn(is_game_thread)
            .join()
            .expect("spawned thread exits");
        assert!(
            !other,
            "non-game thread must not match recorded game thread"
        );
        record_game_thread(0);
        // Spawned thread is never the process main thread (gettid != getpid).
        let worker_is_game = std::thread::spawn(is_game_thread)
            .join()
            .expect("spawned thread exits");
        assert!(!worker_is_game);
        advance_game_turn();
        let zero = AddrInfo::zeroed();
        assert_eq!(zero.flags, 0);
        // SAFETY: Passing null is explicitly handled and returns false.
        assert!(!unsafe { is_local_sockaddr(std::ptr::null(), 0) });
        let loopback = encode_ipv4_loopback(1234);
        // SAFETY: `loopback` is a live 16-byte buffer.
        assert!(unsafe { is_local_sockaddr(loopback.as_ptr(), 16) });
        // Exercise `wait_for_game_turn` through the process-wide barrier by releasing it quickly.
        let releaser = std::thread::spawn(|| {
            while BARRIER.waiters.load(Ordering::SeqCst) == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
            advance_game_turn();
        });
        assert!(wait_for_game_turn());
        releaser.join().expect("releaser exits");
    }
}
