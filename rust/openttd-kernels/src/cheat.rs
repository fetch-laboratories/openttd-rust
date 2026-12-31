/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `_cheats` of `cheat.cpp`: all the cheats, a process-wide static that C++ aliases in place.
//!
//! Every access runs under the game-state mutex, or at startup; each is a field-sized load or
//! store that creates no reference and ends before the next call.
use crate::cheat_type::Cheats;
use crate::game_state::GameState;
use std::mem::offset_of;

/// `_cheats`: all the cheats.
static CHEATS: GameState<Cheats> = GameState::new(Cheats::NONE);

/// `_cheats`, for field-sized accesses.
pub(crate) fn cheats() -> *mut Cheats {
    CHEATS.get()
}

/// `InitializeCheats`: reinitialise all the cheats.
#[expect(
    unsafe_code,
    reason = "a store to the serialized static, under the module contract"
)]
pub(crate) fn initialize_cheats() {
    // SAFETY: The module's contract.
    unsafe { cheats().write(Cheats::NONE) };
}

/// The `value` of the cheat at `offset` in `_cheats`: one field-sized load.
#[expect(
    unsafe_code,
    reason = "a field-sized load of the serialized static, under the module contract"
)]
fn value(offset: usize) -> bool {
    // SAFETY: The module's contract; `offset` names a `bool` member of `Cheats`.
    unsafe { cheats().wrapping_byte_add(offset).cast::<bool>().read() }
}

/// `_cheats.magic_bulldozer.value`.
pub(crate) fn magic_bulldozer() -> bool {
    value(offset_of!(Cheats, magic_bulldozer.value))
}

/// `_cheats.crossing_tunnels.value`.
pub(crate) fn crossing_tunnels() -> bool {
    value(offset_of!(Cheats, crossing_tunnels.value))
}

/// `_cheats.no_jetcrash.value`.
pub(crate) fn no_jetcrash() -> bool {
    value(offset_of!(Cheats, no_jetcrash.value))
}

/// `_cheats.setup_prod.value`.
#[must_use]
pub fn setup_prod() -> bool {
    value(offset_of!(Cheats, setup_prod.value))
}

/// `_cheats.station_rating.value`.
pub(crate) fn station_rating() -> bool {
    value(offset_of!(Cheats, station_rating.value))
}

/// `_cheats`, which C++ aliases in place.
#[expect(unsafe_code, reason = "exports the storage under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cheats() -> *mut Cheats {
    cheats()
}

/// The cheats a test sets, restored when it ends.
#[cfg(test)]
pub(crate) struct TestCheats(Cheats);

#[cfg(test)]
impl TestCheats {
    /// Set `_cheats` to `cheats` until the guard drops.
    #[expect(
        unsafe_code,
        reason = "the serialized static, under the module contract"
    )]
    pub(crate) fn set(cheats: Cheats) -> Self {
        // SAFETY: The process runs one test, so nothing else reaches the static.
        Self(unsafe { std::ptr::replace(self::cheats(), cheats) })
    }

    /// Set `_cheats` to no cheats but `magic_bulldozer.value` until the guard drops.
    pub(crate) fn magic_bulldozer(value: bool) -> Self {
        Self::set(Cheats {
            magic_bulldozer: crate::cheat_type::Cheat {
                been_used: false,
                value,
            },
            ..Cheats::NONE
        })
    }
}

#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the serialized static, under the module contract"
)]
impl Drop for TestCheats {
    fn drop(&mut self) {
        // SAFETY: As in `set`.
        unsafe { self::cheats().write(self.0) };
    }
}
