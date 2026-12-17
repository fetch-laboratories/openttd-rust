/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `script_object.cpp` and `script_object.hpp`: the randomizers each script draws from, and
//! the planned command a script API wrapper hands to the native command driver.
//!
//! The states are one process-wide array, which C++ reads and writes in place through
//! `ScriptObject::GetRandomizer` (the script API, the randomizer chunk and afterload). Every
//! access holds the game-state mutex or runs while loading or generating, so no two
//! accesses overlap, and no Rust borrow of a state outlives the draw it makes.
//!
//! A wrapper's Rust body runs everything its original runs before
//! `ScriptObject::Command<cmd>::Do`: the company-mode check, the preconditions and the
//! argument computation. It writes the command's arguments to a [`CommandPlan`] on the native
//! wrapper's stack and returns, and the native `ScriptObject::DoPlanned<cmd>` decodes them and
//! calls `Do`, whose `DoCommandPrep` and `DoCommandProcessResult` throw into the Squirrel VM.
//! No Rust frame is on the stack when they throw.

use crate::company_type::Owner;
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::game_state::GameState;
use crate::random_func::Randomizer;

/// The bytes a [`CommandPlan`] holds: the longest packed argument tuple of a planned command
/// fits.
const COMMAND_PLAN_CAPACITY: usize = 32;

crate::abi::shared_records! {
    fn abi_record;
    /// A script API wrapper's planned command, written by its Rust body on the native
    /// wrapper's stack and read by `ScriptObject::DoPlanned`, which names the command.
    "OpenTTDScriptCommandPlan" ["script_object"] => pub struct CommandPlan {
        /// The command's arguments as `EndianBufferWriter::FromValue(args)` gives them for
        /// `CommandTraits<cmd>::Args`.
        pub args: [u8; 32],
        /// The number of bytes of `args` written.
        pub size: u32,
        /// Whether `Do` takes the wrapper's callback.
        pub use_callback: bool,
    }
}

/// A command's argument struct, packed as the command's argument tuple.
pub(crate) trait PackCommand {
    /// The packed size: the sum of the widths of the command's parameters.
    const PACKED_SIZE: usize;

    /// `EndianBufferWriter::operator <<(const std::tuple<Targs...> &data)`: each parameter in
    /// the command's order.
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>);
}

impl Destination for CommandPlan {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the size is at most COMMAND_PLAN_CAPACITY"
    )]
    fn append(&mut self, bytes: &[u8]) {
        let start = self.size as usize;
        let end = start + bytes.len();
        self.args[start..end].copy_from_slice(bytes);
        self.size = end as u32;
    }
}

impl CommandPlan {
    /// An empty plan, as the native wrapper declares it.
    #[cfg(test)]
    pub(crate) const fn new() -> Self {
        Self {
            args: [0; COMMAND_PLAN_CAPACITY],
            size: 0,
            use_callback: false,
        }
    }

    /// Plan `args` for `ScriptObject::Command<cmd>::Do(args...)`, without a callback.
    pub(crate) fn write<A: PackCommand>(&mut self, args: &A) {
        self.write_planned(args, false);
    }

    /// Plan `args` for `ScriptObject::Command<cmd>::Do(callback, args...)`, with the
    /// wrapper's callback.
    pub(crate) fn write_with_callback<A: PackCommand>(&mut self, args: &A) {
        self.write_planned(args, true);
    }

    fn write_planned<A: PackCommand>(&mut self, args: &A, use_callback: bool) {
        const { assert!(A::PACKED_SIZE <= COMMAND_PLAN_CAPACITY) };
        self.size = 0;
        args.pack(&mut EndianBufferWriter::new(&mut *self));
        self.use_callback = use_callback;
    }

    /// The packed arguments.
    #[cfg(test)]
    pub(crate) fn packed(&self) -> &[u8] {
        &self.args[..self.size as usize]
    }
}

/// The bytes `args` packs to, for the packing tests of the command modules.
#[cfg(test)]
pub(crate) fn packed<A: PackCommand>(args: &A) -> Vec<u8> {
    let bytes = EndianBufferWriter::from_value(|w| args.pack(w));
    assert_eq!(bytes.len(), A::PACKED_SIZE);
    bytes
}

/// `OWNER_END` as the array's length.
const OWNER_COUNT: usize = Owner::OWNER_END.base() as usize;

/// `ScriptObject::random_states`: random states for each of the scripts (game script uses
/// `OWNER_DEITY`).
static RANDOM_STATES: GameState<[Randomizer; OWNER_COUNT]> =
    GameState::new([Randomizer { state: [0, 0] }; OWNER_COUNT]);

/// `ScriptObject::GetRandomizer`: the randomizer that brings this script random values. The
/// index is unchecked, as `std::array::operator[]` is; callers pass an owner below
/// `OWNER_END`, as the original's do.
pub(crate) fn get_randomizer(owner: Owner) -> *mut Randomizer {
    RANDOM_STATES
        .get()
        .cast::<Randomizer>()
        .wrapping_add(usize::from(owner.base()))
}

/// `ScriptObject::GetRandomizer(owner).Next(limit)`: one draw from the owner's state, scaled
/// to `[0, limit)`.
#[allow(unsafe_code, reason = "one draw from the process-wide state")]
pub(crate) fn random_next(owner: Owner, limit: u32) -> u32 {
    // SAFETY: The module's contract: the state is live process-wide storage, and the borrow
    // ends with the draw.
    unsafe { (*get_randomizer(owner)).next_limited(limit) }
}

/// `ScriptObject::InitializeRandomizers`: initialize/reset the script random states. The
/// state of the scripts are based on the current `_random` seed, but `_random` does not get
/// changed: each owner is seeded from successive draws of a copy of it.
///
/// # Safety
/// `random` points to the live `_random`, which nothing writes during the call.
#[allow(
    unsafe_code,
    reason = "reads `_random` through the pointer C++ publishes"
)]
pub(crate) unsafe fn initialize_randomizers(random: *const Randomizer) {
    // SAFETY: The caller's contract.
    let mut random = unsafe { *random };
    let mut owner = Owner::OWNER_BEGIN;
    while owner < Owner::OWNER_END {
        let seed = random.next();
        // SAFETY: The module's contract; the borrow ends with the store.
        unsafe { (*get_randomizer(owner)).set_seed(seed) };
        owner.increment();
    }
}

/// [`get_randomizer`] for `ScriptObject::GetRandomizer`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_object_randomizer(owner: u8) -> *mut Randomizer {
    get_randomizer(Owner::from_base(owner))
}

/// [`initialize_randomizers`] for `ScriptObject::InitializeRandomizers`.
///
/// # Safety
/// As [`initialize_randomizers`].
#[allow(unsafe_code, reason = "the exported symbol and the caller's `_random`")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_object_initialize_randomizers(
    random: *const Randomizer,
) {
    // SAFETY: The caller meets the contract, which is this export's.
    unsafe { initialize_randomizers(random) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `core/random_func.cpp`'s `Randomizer::Next`, written out for the expectations.
    fn reference_next(state: &mut [u32; 2]) -> u32 {
        let s = state[0];
        let t = state[1];
        state[0] = s
            .wrapping_add((t ^ 0x1234_567F).rotate_right(7))
            .wrapping_add(1);
        state[1] = s.rotate_right(3).wrapping_sub(1);
        state[1]
    }

    /// Each owner's seed is a successive draw of a copy of `_random`, which is left unchanged.
    #[test]
    #[allow(unsafe_code, reason = "reads the process-wide states the test writes")]
    fn initialize_seeds_each_owner_from_a_copy_of_random() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        // SAFETY: Serialized by the lock.
        let saved = unsafe { *RANDOM_STATES.get() };
        let random = Randomizer {
            state: [0x0123_4567, 0x89AB_CDEF],
        };
        // The states are process-wide: seeded on one thread, read on another, as the GUI
        // and the game loop's threads share them.
        let random = std::thread::spawn(move || {
            // SAFETY: `random` is live and unchanged during the call.
            unsafe { initialize_randomizers(&raw const random) };
            random
        })
        .join()
        .unwrap();
        assert_eq!(random.state, [0x0123_4567, 0x89AB_CDEF]);
        let mut copy = [0x0123_4567, 0x89AB_CDEF];
        for owner in 0..OWNER_COUNT {
            let seed = reference_next(&mut copy);
            // SAFETY: Serialized by the lock.
            let state = unsafe { (*RANDOM_STATES.get())[owner].state };
            assert_eq!(state, [seed, seed], "owner {owner}");
        }
        // SAFETY: Serialized by the lock.
        unsafe { *RANDOM_STATES.get() = saved };
    }
}
