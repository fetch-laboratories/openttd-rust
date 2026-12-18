/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `_cheats` of `cheat.cpp`: all the cheats, a process-wide static that C++ aliases in place.
//!
//! Every access runs under the game-state mutex, or at startup; each is a field-sized load or
//! store that creates no reference and ends before the next call.
use crate::cheat_type::Cheats;
use crate::game_state::GameState;
use crate::raw_field::read_field;

/// `_cheats`: all the cheats.
static CHEATS: GameState<Cheats> = GameState::new(Cheats::NONE);

/// `_cheats`, for field-sized accesses.
pub(crate) fn cheats() -> *mut Cheats {
    CHEATS.get()
}

/// `_cheats.magic_bulldozer.value`.
#[expect(
    unsafe_code,
    reason = "a field-sized load of the serialized static, under the module contract"
)]
pub(crate) fn magic_bulldozer() -> bool {
    read_field!(cheats(), magic_bulldozer.value)
}

/// `_cheats.crossing_tunnels.value`.
#[expect(
    unsafe_code,
    reason = "a field-sized load of the serialized static, under the module contract"
)]
pub(crate) fn crossing_tunnels() -> bool {
    read_field!(cheats(), crossing_tunnels.value)
}

/// `_cheats.no_jetcrash.value`.
#[expect(
    unsafe_code,
    reason = "a field-sized load of the serialized static, under the module contract"
)]
pub(crate) fn no_jetcrash() -> bool {
    read_field!(cheats(), no_jetcrash.value)
}

/// `_cheats.station_rating.value`.
#[expect(
    unsafe_code,
    reason = "a field-sized load of the serialized static, under the module contract"
)]
pub(crate) fn station_rating() -> bool {
    read_field!(cheats(), station_rating.value)
}

/// `_cheats`, which C++ aliases in place.
#[expect(unsafe_code, reason = "exports the storage under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cheats() -> *mut Cheats {
    cheats()
}

/// The cheats a test sets, restored when it ends; the test holds `town::GLOBAL_LOCK`.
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
        // SAFETY: The caller holds the test lock that serializes the static.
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
        // SAFETY: The guard's holder still holds the test lock.
        unsafe { self::cheats().write(self.0) };
    }
}
