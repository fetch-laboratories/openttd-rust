/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `core/random_func.hpp` and `core/random_func.cpp`: the pseudo random number generators.
//!
//! Safety contract: both streams are process-wide statics that the game-state mutex
//! serializes, and no borrow of a stream outlives one draw or one call that draws from it.
//! Each `SAFETY` line below cites this contract.
use crate::debug::debug;
use crate::game_state::GameState;
use crate::services_assert::native_assert;
use std::sync::atomic::{AtomicBool, Ordering};
/// `ScaleToLimit`: scale a `uint32_t` number to be within the range `[0, limit)`, without
/// changing the caller's RNG observation point.
pub fn scale_to_limit(value: u32, limit: u32) -> u32 {
    ((u64::from(value) * u64::from(limit)) >> 32) as u32
}
/// `Chance16I`: checks if a given randomize-number is below a given probability.
///
/// This function is used to check if the given probability by the fraction of (a/b) is
/// greater than low 16 bits of the given randomize-number `r`.
///
/// Do not use this function twice on the same random 16 bits as it will yield the same
/// result. One can use a random number for two calls to `Chance16I`, where one call sends
/// the low 16 bits and the other the high 16 bits.
///
/// `b` is the denominator of the fraction and must of course not be zero. Returns true if
/// the probability given by `r` is less or equal to (a/b). Computed as uint32
/// multiplication and addition after the uint16 truncation.
#[must_use]
pub fn chance16_i(a: u32, b: u32, r: u32) -> bool {
    native_assert!(b != 0);
    (((r & 65535).wrapping_mul(b).wrapping_add(b / 2)) >> 16) < a
}

/// `Chance16`: flips a coin with a given probability. This function returns true with
/// (a/b) probability, drawing one value from the shared random stream.
#[must_use]
pub fn chance16(a: u32, b: u32) -> bool {
    chance16_i(a, b, random())
}

/// `Chance16R`: flips a coin with a given probability and saves the randomize-number in a
/// variable. The drawn value is stored in `r` before the comparison.
#[must_use]
pub fn chance16r(a: u32, b: u32, r: &mut u32) -> bool {
    *r = random();
    chance16_i(a, b, *r)
}

/// `Randomizer`: structure to encapsulate the pseudo random number generators. It has the
/// native layout, so either language draws in place from any randomizer.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Randomizer {
    /// The state of the randomizer.
    pub state: [u32; 2],
}
impl Randomizer {
    /// `Randomizer::Next`: generate the next pseudo random number.
    pub fn next(&mut self) -> u32 {
        let s = self.state[0];
        let t = self.state[1];

        self.state[0] = s
            .wrapping_add((t ^ 0x1234_567F).rotate_right(7))
            .wrapping_add(1);
        self.state[1] = s.rotate_right(3).wrapping_sub(1);
        self.state[1]
    }
    /// `Randomizer::Next(limit)`: generate the next pseudo random number scaled to `limit`,
    /// so it is in the interval `[0, limit)`.
    pub fn next_limited(&mut self, limit: u32) -> u32 {
        scale_to_limit(self.next(), limit)
    }
    /// `Randomizer::SetSeed`: (re)set the state of the random number generator.
    pub fn set_seed(&mut self, seed: u32) {
        self.state[0] = seed;
        self.state[1] = seed;
    }
}

/// `_random`: random used in the game state calculations. C++ reads and writes it in place.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(export_name = "_random")]
static RANDOM: GameState<Randomizer> = GameState::new(Randomizer { state: [0; 2] });

/// `_interactive_random`: random used everywhere else, where it does not (directly)
/// influence the game state. C++ reads and writes it in place.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(export_name = "_interactive_random")]
static INTERACTIVE_RANDOM: GameState<Randomizer> = GameState::new(Randomizer { state: [0; 2] });

/// `&_random`, for a callee that takes the randomizer to draw from.
pub(crate) fn random_stream() -> *mut Randomizer {
    RANDOM.get()
}

/// `&_interactive_random`, for a callee that takes the randomizer to draw from.
pub(crate) fn interactive_random_stream() -> *mut Randomizer {
    INTERACTIVE_RANDOM.get()
}

/// `Random`: one draw from `_random`.
#[expect(unsafe_code, reason = "one draw from the process-wide stream")]
pub(crate) fn random() -> u32 {
    // SAFETY: The module's contract.
    unsafe { (*random_stream()).next() }
}

/// `RandomRange`: one draw from `_random`, scaled into `[0, limit)`.
pub(crate) fn random_range(limit: u32) -> u32 {
    scale_to_limit(random(), limit)
}

/// `InteractiveRandom`: one draw from `_interactive_random`.
#[expect(unsafe_code, reason = "one draw from the process-wide stream")]
pub(crate) fn interactive_random() -> u32 {
    // SAFETY: The module's contract.
    unsafe { (*interactive_random_stream()).next() }
}

/// `InteractiveRandomRange`: one draw from `_interactive_random`, scaled into `[0, limit)`.
pub(crate) fn interactive_random_range(limit: u32) -> u32 {
    scale_to_limit(interactive_random(), limit)
}

/// A copy of `_random`, whose draws leave the stream as it is.
#[expect(unsafe_code, reason = "a copy of the process-wide stream")]
pub(crate) fn random_state() -> Randomizer {
    // SAFETY: The module's contract; the state is copied out.
    unsafe { *random_stream() }
}

/// `draw(_random)`.
///
/// # Safety
/// `draw` reaches the stream only through its argument: it calls nothing that draws from,
/// seeds or reads `_random` by another way.
#[expect(unsafe_code, reason = "one borrow of the process-wide stream")]
pub(crate) unsafe fn with_random_stream<R>(draw: impl FnOnce(&mut Randomizer) -> R) -> R {
    // SAFETY: The module's contract and this function's: the borrow is the only one, and
    // ends with `draw`.
    draw(unsafe { &mut *random_stream() })
}

/// `SetRandomSeed`: (re)set the state of the random number generators.
#[expect(unsafe_code, reason = "stores to the process-wide streams")]
pub(crate) fn set_random_seed(seed: u32) {
    // SAFETY: The module's contract; each borrow ends with its store.
    unsafe {
        (*random_stream()).set_seed(seed);
        (*interactive_random_stream()).set_seed(seed.wrapping_mul(0x0123_4567));
    }
}

/// `SavedRandomSeeds`: stores the state of all random number generators.
pub(crate) struct SavedRandomSeeds {
    random: Randomizer,
    interactive_random: Randomizer,
}

/// `SaveRandomSeeds`: saves the current seeds.
#[expect(unsafe_code, reason = "copies of the process-wide streams")]
pub(crate) fn save_random_seeds() -> SavedRandomSeeds {
    // SAFETY: The module's contract; the states are copied out.
    unsafe {
        SavedRandomSeeds {
            random: *random_stream(),
            interactive_random: *interactive_random_stream(),
        }
    }
}

/// `RestoreRandomSeeds`: restores previously saved seeds.
#[expect(unsafe_code, reason = "stores to the process-wide streams")]
pub(crate) fn restore_random_seeds(storage: &SavedRandomSeeds) {
    // SAFETY: The module's contract; no borrow of a stream is live.
    unsafe {
        *random_stream() = storage.random;
        *interactive_random_stream() = storage.interactive_random;
    }
}

/// The system's cryptographically strong bytes; false when it has none to give.
#[cfg(windows)]
#[expect(unsafe_code, reason = "one system call over a live buffer")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "`static_cast<ULONG>(buf.size())`"
)]
fn system_random_bytes(buf: &mut [u8]) -> bool {
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 2;
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(
            algorithm: *mut std::ffi::c_void,
            buffer: *mut u8,
            size: u32,
            flags: u32,
        ) -> i32;
    }
    let size = buf.len() as u32;
    // SAFETY: The buffer is live and exclusively borrowed for `size` bytes; the system's own
    // generator takes no algorithm handle.
    let res = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            size,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    res >= 0
}

/// The system's cryptographically strong bytes, which it always has.
#[cfg(any(
    target_os = "macos",
    target_os = "netbsd",
    target_os = "freebsd",
    target_os = "openbsd"
))]
#[expect(unsafe_code, reason = "one system call over a live buffer")]
fn system_random_bytes(buf: &mut [u8]) -> bool {
    // SAFETY: The buffer is live and exclusively borrowed for its length.
    unsafe { libc::arc4random_buf(buf.as_mut_ptr().cast(), buf.len()) };
    true
}

/// The system's cryptographically strong bytes; false when it did not fill the buffer.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[expect(unsafe_code, reason = "one system call over a live buffer")]
fn system_random_bytes(buf: &mut [u8]) -> bool {
    // SAFETY: The buffer is live and exclusively borrowed for its length.
    let res = unsafe { libc::getrandom(buf.as_mut_ptr().cast(), buf.len(), 0) };
    res > 0 && res.cast_unsigned() == buf.len()
}

/// No cryptographically strong random generator is available: always use the fallback.
#[cfg(not(any(
    windows,
    target_os = "macos",
    target_os = "netbsd",
    target_os = "freebsd",
    target_os = "openbsd",
    all(target_os = "linux", target_env = "gnu")
)))]
fn system_random_bytes(_: &mut [u8]) -> bool {
    false
}

/// `RandomBytesWithFallback`: fill the given buffer with random bytes.
///
/// This function will attempt to use a cryptographically-strong random generator, but will
/// fall back to a weaker random generator if none is available.
///
/// In the end, the buffer will always be filled with some form of random bytes when this
/// function returns.
pub(crate) fn random_bytes_with_fallback(buf: &mut [u8]) {
    if !system_random_bytes(buf) {
        fallback_random_bytes(buf);
    }
}

/// The weaker generator of [`random_bytes_with_fallback`]: the interactive stream.
fn fallback_random_bytes(buf: &mut [u8]) {
    static WARNED_ONCE: AtomicBool = AtomicBool::new(false);
    debug!(
        misc,
        i32::from(WARNED_ONCE.swap(true, Ordering::Relaxed)),
        "Cryptographically-strong random generator unavailable; using fallback"
    );

    for byte in buf {
        *byte = interactive_random().to_le_bytes()[0];
    }
}

/// `Randomizer::Next` for C++, on any randomizer.
///
/// # Safety
/// `randomizer` is live and nothing else reaches it during the call.
#[expect(
    unsafe_code,
    reason = "the exported symbol and the caller's randomizer"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_randomizer_next(randomizer: *mut Randomizer) -> u32 {
    // SAFETY: This function's contract.
    unsafe { (*randomizer).next() }
}

/// [`set_random_seed`] for C++'s `SetRandomSeed`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_random_seed(seed: u32) {
    set_random_seed(seed);
}

/// [`random_bytes_with_fallback`] for C++'s `RandomBytesWithFallback`.
///
/// # Safety
/// `data` has room for `size` bytes that nothing else reaches during the call. They need not
/// be initialized: both C++ callers pass a fresh stack array.
#[expect(unsafe_code, reason = "the exported symbol and the caller's buffer")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_random_bytes_with_fallback(data: *mut u8, size: usize) {
    // SAFETY: This function's contract; the zeros initialize every byte the slice covers.
    let buf = unsafe {
        if size != 0 {
            data.write_bytes(0, size);
        }
        crate::game_state::ffi_slice_mut(data, size)
    };
    random_bytes_with_fallback(buf);
}

/// The streams as the tests choose and count their draws. It only reads and writes the
/// statics: a test draws through the production body.
#[cfg(test)]
pub(crate) mod testing {
    use super::{GameState, INTERACTIVE_RANDOM, RANDOM, Randomizer};

    /// One stream, with its state when the test last looked at it.
    pub(crate) struct Stream {
        live: &'static GameState<Randomizer>,
        known: GameState<Randomizer>,
    }
    /// `_random`.
    pub(crate) static GAME: Stream = Stream::new(&RANDOM);
    /// `_interactive_random`.
    pub(crate) static INTERACTIVE: Stream = Stream::new(&INTERACTIVE_RANDOM);

    impl Stream {
        const fn new(live: &'static GameState<Randomizer>) -> Self {
            Self {
                live,
                known: GameState::new(Randomizer { state: [0; 2] }),
            }
        }
        /// A copy of the stream, whose draws are the ones the stream gives next.
        #[expect(unsafe_code, reason = "a copy of the process-wide stream")]
        pub(crate) fn copy(&self) -> Randomizer {
            // SAFETY: The module's contract; the state is copied out.
            unsafe { *self.live.get() }
        }
        /// Make `state` the stream's state and forget the draws before it.
        #[expect(unsafe_code, reason = "stores to the process-wide states")]
        pub(crate) fn store(&self, state: Randomizer) {
            // SAFETY: The module's contract; no borrow of either state is live.
            unsafe {
                *self.live.get() = state;
                *self.known.get() = state;
            }
        }
        /// `Randomizer::SetSeed` of the stream.
        pub(crate) fn seed(&self, seed: u32) {
            self.store(Randomizer { state: [seed; 2] });
        }
        /// Store the one state whose next two draws are `first` and `second`.
        pub(crate) fn set(&self, first: u32, second: u32) {
            // `Next` returns `rotr(state[0], 3) - 1`, and `state[1]` only enters the
            // `state[0]` that the draw after it returns.
            let before = |draw: u32| draw.wrapping_add(1).rotate_left(3);
            let state = before(first);
            let mixed = before(second).wrapping_sub(state).wrapping_sub(1);
            self.store(Randomizer {
                state: [state, mixed.rotate_left(7) ^ 0x1234_567F],
            });
        }
        /// The number of draws since the last call, or since the test chose the state.
        #[expect(unsafe_code, reason = "steps the state last looked at")]
        pub(crate) fn taken(&self) -> u32 {
            let live = self.copy();
            // SAFETY: The module's contract; only this function and `store` use `known`.
            let known = unsafe { &mut *self.known.get() };
            let mut draws = 0;
            while known.state != live.state {
                known.next();
                draws += 1;
                assert!(draws < 1 << 20, "the stream was reseeded, not drawn from");
            }
            draws
        }
    }

    /// Feeds `_random` a sequence longer than the two draws a state holds. The test's
    /// recording callbacks call [`Script::sync`], so no more than two draws may lie between
    /// two calls.
    pub(crate) struct Script<I> {
        next: [u32; 2],
        rest: I,
    }
    impl<I: Iterator<Item = u32>> Script<I> {
        /// Feed `draws`, which never ends, to `_random` in order.
        pub(crate) fn new(mut draws: I) -> Self {
            let next = std::array::from_fn(|_| draws.next().expect("an endless sequence"));
            GAME.set(next[0], next[1]);
            Self { next, rest: draws }
        }
        /// Feed the two values after the ones drawn since the last call; return how many
        /// were drawn.
        pub(crate) fn sync(&mut self) -> u32 {
            let taken = GAME.taken();
            assert!(taken <= 2, "{taken} draws between two calls");
            for _ in 0..taken {
                let after = self.rest.next().expect("an endless sequence");
                self.next = [self.next[1], after];
            }
            GAME.set(self.next[0], self.next[1]);
            taken
        }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "Randomizer" ["company_economy"] => Randomizer { state, };
}

#[cfg(test)]
mod tests {
    use super::testing::{GAME, INTERACTIVE};
    use super::{Randomizer, chance16_i, fallback_random_bytes, interactive_random, random};

    /// Each stream belongs to the process: what one thread draws, another no longer gets.
    #[test]
    fn the_streams_are_shared_across_threads() {
        for (stream, draw) in [
            (&GAME, random as fn() -> u32),
            (&INTERACTIVE, interactive_random),
        ] {
            stream.set(3, 4);
            assert_eq!(std::thread::spawn(draw).join().unwrap(), 3);
            assert_eq!(draw(), 4);
            assert_eq!(stream.taken(), 2);
        }
    }

    /// Without a system generator, each byte is the low byte of an interactive draw, the
    /// game's stream stays as it is, and only the first call warns at debug level 0.
    #[test]
    fn the_fallback_bytes_are_interactive_draws() {
        use crate::debug::tests::take;
        const TEXT: &str = "Cryptographically-strong random generator unavailable; using fallback";
        take();
        let mut expected = Randomizer { state: [5, 6] };
        INTERACTIVE.store(expected);
        for lines in [
            vec![("misc".to_owned(), 0, TEXT.as_bytes().to_vec())],
            vec![], // Level 1, which the recording table hides.
        ] {
            let mut buf = [0; 5];
            fallback_random_bytes(&mut buf);
            assert_eq!(buf, [(); 5].map(|()| expected.next().to_le_bytes()[0]));
            assert_eq!(take(), lines);
        }
        assert_eq!((INTERACTIVE.taken(), GAME.taken()), (10, 0));
    }

    #[test]
    fn chance_retains_low_word_rounding_and_u32_wrap() {
        assert!(chance16_i(1, 200, 0));
        assert!(chance16_i(1, 200, 327));
        assert!(!chance16_i(1, 200, 328));
        assert!(!chance16_i(1, 200, 65535));
        assert!(chance16_i(1, 200, 0xffff_0000));
        // 0xffff_ffff + 0x7fff_ffff wraps to 0x7fff_fffe, so the quotient is 32767.
        assert!(chance16_i(32768, u32::MAX, 1));
        assert!(!chance16_i(32767, u32::MAX, 1));
    }

    /// `Chance16I` asserts `b != 0`.
    #[test]
    fn chance_asserts_a_nonzero_denominator() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        let _ = chance16_i(1, 0, 0);
        unreachable!("a zero denominator fails the assertion");
    }

    /// Where the native build does not assert, a zero denominator computes the original's
    /// arithmetic: `(r16 * 0 + 0) >> 16` is zero, below any nonzero numerator.
    #[test]
    fn chance_with_the_policy_off_keeps_the_arithmetic() {
        extern "C" fn fails(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            panic!("an assertion was evaluated and failed");
        }
        crate::services_assert::isolate_test!(isolate_test_check, fails);
        crate::services_assert::bind_test_table(crate::test_tables::SHARED.not_reached, false);
        assert!(chance16_i(1, 0, 0xffff));
        assert!(!chance16_i(0, 0, 0xffff));
    }
}
