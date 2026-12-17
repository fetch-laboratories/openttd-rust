/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `core/random_func.hpp` shared arithmetic.
use crate::services_assert::native_assert;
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
pub fn chance16(shared: &crate::services::Services, a: u32, b: u32) -> bool {
    chance16_i(a, b, shared.random())
}

/// `Chance16R`: flips a coin with a given probability and saves the randomize-number in a
/// variable. The drawn value is stored in `r` before the comparison.
#[must_use]
pub fn chance16r(shared: &crate::services::Services, a: u32, b: u32, r: &mut u32) -> bool {
    *r = shared.random();
    chance16_i(a, b, *r)
}

/// `Randomizer`: a local pseudo random number generator, independent of the shared
/// random streams. It has the native layout, so Rust draws in place from a native
/// randomizer such as `_random`.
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

crate::abi::layouts! {
    fn abi_layout;
    "Randomizer" ["company_economy"] => Randomizer { state, };
}

#[cfg(test)]
mod tests {
    use super::chance16_i;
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
        if crate::services_assert::isolate_test_exit(
            "random_func::tests::chance_asserts_a_nonzero_denominator",
        ) {
            return;
        }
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
        if crate::services_assert::isolate_test_check(
            "random_func::tests::chance_with_the_policy_off_keeps_the_arithmetic",
            fails,
        ) {
            return;
        }
        crate::services_assert::bind_test_table(crate::test_tables::SHARED.not_reached, false);
        assert!(chance16_i(1, 0, 0xffff));
        assert!(!chance16_i(0, 0, 0xffff));
    }
}
