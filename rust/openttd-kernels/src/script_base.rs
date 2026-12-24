/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Class that contains basic functions like `Rand` and `Sleep` (`script/api/script_base.cpp`):
//! the draws other script API bodies make. Each comes from the randomizer of the script's root
//! company, whatever its company mode.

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

/// `ScriptBase::RandRange`: get a random value in the range `[0, max)`; the original's clamp
/// changes no `uint32_t`.
pub(crate) fn rand_range(max: u32) -> u32 {
    random_next(get_root_company(), max)
}
