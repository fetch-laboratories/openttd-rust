/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Class that contains basic functions like `Rand` and `Sleep` (`script/api/script_base.cpp`):
//! the draws of the scripts and of other script API bodies. Each comes from the randomizer of the script's root
//! company, whatever its company mode.

use crate::math::clamp;
use crate::script_error::enforce_precondition;
use crate::script_host::get_root_company;
use crate::script_object::{get_randomizer, random_next};

/// `ScriptBase::Rand`: get a random value.
#[expect(
    unsafe_code,
    reason = "one draw from the script's process-wide randomizer"
)]
pub(crate) fn rand() -> u32 {
    // SAFETY: `script_object.rs`'s contract: the state is live process-wide storage, and the
    // borrow ends with the draw.
    unsafe { (*get_randomizer(get_root_company())).next() }
}

/// `ScriptBase::RandRange` of a `max` its `Clamp<SQInteger>(max, 0, UINT32_MAX)` leaves as it
/// is: get a random value in the range `[0, max)`.
pub(crate) fn rand_range(max: u32) -> u32 {
    random_next(get_root_company(), max)
}

/// `Clamp<SQInteger>(value, 0, UINT32_MAX)`, as the draw's `uint32_t` limit.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptBase::RandRange gives the clamped SQInteger to Randomizer::Next(uint32_t)"
)]
fn clamp_limit(value: i64) -> u32 {
    clamp(value, 0, i64::from(u32::MAX)) as u32
}

/// `ScriptBase::Chance`: returns approximately `out` times true when called `max` times.
pub(crate) fn chance(out: i64, max: i64) -> bool {
    let out = clamp_limit(out);
    let max = clamp_limit(max);
    if !enforce_precondition(out <= max) {
        return false;
    }
    rand_range(max) < out
}

/// `ScriptBase::Rand`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_base_rand() -> u32 {
    rand()
}

/// `ScriptBase::RandRange`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_base_rand_range(max: i64) -> u32 {
    rand_range(clamp_limit(max))
}

/// `ScriptBase::Chance`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_base_chance(out: i64, max: i64) -> u8 {
    u8::from(chance(out, max))
}
