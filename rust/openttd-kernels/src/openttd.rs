/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `openttd.h`: some generic types.

/// `GameMode : uint8_t`: mode which defines the state of the game, retaining every underlying
/// `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameMode(u8);
crate::enum_type::impl_underlying!(GameMode, u8; to_underlying, #[cfg(test)] from_underlying);
impl GameMode {
    /// `GM_MENU`.
    pub const GM_MENU: Self = Self(0);
    /// `GM_NORMAL`.
    pub const GM_NORMAL: Self = Self(1);
    /// `GM_EDITOR`.
    pub const GM_EDITOR: Self = Self(2);
    /// `GM_BOOTSTRAP`.
    pub const GM_BOOTSTRAP: Self = Self(3);
}

/// Mode which defines what mode we're switching to. `SwitchMode : uint8_t`, retaining every
/// underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SwitchMode(u8);
impl SwitchMode {
    /// `SM_NONE`.
    pub const SM_NONE: Self = Self(0);
    /// New Game --> 'Random game'.
    pub const SM_NEWGAME: Self = Self(1);
    /// Restart --> 'Random game' with current settings.
    pub const SM_RESTARTGAME: Self = Self(2);
    /// Reload the savegame / scenario / heightmap you started the game with.
    pub const SM_RELOADGAME: Self = Self(3);
    /// Switch to scenario editor.
    pub const SM_EDITOR: Self = Self(4);
    /// Load game, Play Scenario.
    pub const SM_LOAD_GAME: Self = Self(5);
    /// Switch to game intro menu.
    pub const SM_MENU: Self = Self(6);
    /// Save game.
    pub const SM_SAVE_GAME: Self = Self(7);
    /// Save heightmap.
    pub const SM_SAVE_HEIGHTMAP: Self = Self(8);
    /// Generate random land within scenario editor.
    pub const SM_GENRANDLAND: Self = Self(9);
    /// Load scenario from scenario editor.
    pub const SM_LOAD_SCENARIO: Self = Self(10);
    /// Load a heightmap and start a new game from it.
    pub const SM_START_HEIGHTMAP: Self = Self(11);
    /// Load heightmap from scenario editor.
    pub const SM_LOAD_HEIGHTMAP: Self = Self(12);
    /// Load a heightmap and start a new game from it with current settings.
    pub const SM_RESTART_HEIGHTMAP: Self = Self(13);
    /// Join a network game.
    pub const SM_JOIN_GAME: Self = Self(14);
}

use crate::cargo_type::CargoType;
use crate::game_state::{GameState, ServiceSlot};
use crate::pool::PoolTypes;
use crate::session::Services;
use crate::timer_game_common::{
    Priority, TPeriod, TimerBody, Trigger, economy_month, register_calendar, register_economy,
};
use std::sync::atomic::{AtomicBool, Ordering};

/// `_save_config`: whether a change of a setting is saved to the configuration file. C++ reads and
/// writes it in place, under the game-state mutex.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_save_config")]
pub(crate) static SAVE_CONFIG: GameState<bool> = GameState::new(false);

/// `_save_config`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn save_config() -> bool {
    // SAFETY: The static's contract.
    unsafe { SAVE_CONFIG.get().read() }
}

/// `_exit_game`: whether the game ends. Every access is sequentially consistent, as those of the
/// C++ `std::atomic<bool>` are: a signal handler stores it, and the video driver's threads and
/// the save thread load it.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_exit_game")]
static EXIT_GAME: AtomicBool = AtomicBool::new(false);

/// `_exit_game`.
pub(crate) fn exit_game() -> bool {
    EXIT_GAME.load(Ordering::SeqCst)
}
/// `_exit_game = value`.
pub(crate) fn set_exit_game(value: bool) {
    EXIT_GAME.store(value, Ordering::SeqCst);
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The original C++ that start, exit and a new game call and that no other table holds.
    "OpenTTDStartupServices" ["startup"] => pub struct StartupServices {
        /// `PoolBase::Clean(pt)`, over the pools whose shells are C++.
        pub(crate) clean_pools: extern "C" fn(PoolTypes),
        /// `_vehicle_viewport_hash.fill(nullptr)`, the viewport part of `ResetVehicleHash`.
        pub(crate) reset_vehicle_viewport_hash: extern "C" fn(),
    }
}
static STARTUP_SERVICES: ServiceSlot<StartupServices> = ServiceSlot::null();

/// The bound table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn startup_services() -> &'static StartupServices {
    // SAFETY: C++ binds its table before `main`, for the process.
    unsafe { STARTUP_SERVICES.table() }
}
/// Bind the native table.
///
/// # Safety
/// `services` lives for the process.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_startup_bind(services: *const StartupServices) {
    STARTUP_SERVICES.exchange(services);
}

/// `PoolBase::Clean`: clean all pools of the given types.
pub(crate) fn clean_pools(pt: PoolTypes) {
    (startup_services().clean_pools)(pt);
}

/// Register the timers of the simulation, each on the tables that `s` names. Every one but the
/// euro's has a priority of its own, so the order here does not show.
#[expect(
    unsafe_code,
    reason = "the owners' entries, on the session's process-lifetime tables"
)]
fn register_simulation_timers(s: &'static Services) {
    let calendar = |trigger, priority, body: TimerBody| {
        register_calendar(TPeriod { trigger, priority }, body, s);
    };
    let economy = |trigger, priority, body: TimerBody| {
        register_economy(TPeriod { trigger, priority }, body, s);
    };

    calendar(Trigger::MONTH, Priority::COMPANY, |_| {
        crate::company::calendar_inflation_monthly();
    });
    calendar(Trigger::DAY, Priority::ENGINE, |s| {
        crate::engine::calendar_engines_daily(s.engine());
    });
    calendar(Trigger::MONTH, Priority::ENGINE, |s| {
        crate::engine::calendar_engines_monthly_loop(s.engine());
    });
    calendar(Trigger::YEAR, Priority::NONE, |_| {
        crate::currency::check_switch_to_euro();
    });

    economy(Trigger::YEAR, Priority::COMPANY, |s| {
        crate::company::economy_companies_yearly(s.company());
    });
    economy(Trigger::MONTH, Priority::COMPANY, |s| {
        crate::company::economy_companies_monthly(s.company());
    });
    // A clock's `Elapsed` calls each body under the game-state mutex, and the tables live for the
    // process: the contract of `session.rs`.
    economy(Trigger::DAY, Priority::DISASTER, |s| {
        // SAFETY: The contract above.
        unsafe {
            crate::disaster::economy_disaster_daily(s.disaster);
        }
    });
    economy(Trigger::DAY, Priority::INDUSTRY, |s| {
        // SAFETY: The contract above.
        unsafe {
            crate::industry::economy_industries_daily(s.industry());
        }
    });
    economy(Trigger::MONTH, Priority::INDUSTRY, |s| {
        // SAFETY: The contract above.
        unsafe {
            crate::industry::economy_industries_monthly(s.industry());
        }
    });
    economy(Trigger::MONTH, Priority::STATION, |s| {
        // SAFETY: The contract above.
        unsafe {
            crate::station_service::station_monthly_loop(&*s.station);
        }
    });
    economy(Trigger::MONTH, Priority::SUBSIDY, |s| {
        let mut cargo = [0; CargoType::NUM_CARGO.base() as usize];
        // SAFETY: The contract above.
        let subsidy = unsafe { &*s.subsidy };
        subsidy.monthly(crate::subsidy::Cargo {
            data: cargo.as_mut_ptr(),
        });
    });
    economy(Trigger::MONTH, Priority::TOWN, |s| {
        // SAFETY: The contract above.
        unsafe {
            crate::town::economy_towns_monthly(s.town, s.shared, economy_month());
        }
    });
    economy(Trigger::YEAR, Priority::TOWN, |s| {
        // SAFETY: The contract above.
        unsafe {
            crate::town::house::economy_towns_yearly(s.town, s.shared);
        }
    });
    economy(Trigger::YEAR, Priority::VEHICLE, |s| {
        crate::vehicle::lifecycle::economy_vehicles_yearly(s.shared().vehicles());
    });
}
/// [`register_simulation_timers`] for `openttd_main`, which calls it once, first of all.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_register_simulation_timers(s: &'static Services) {
    register_simulation_timers(s);
}

/// `DisplayOptions : uint8_t`: display options, bit numbers of `_display_opt`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayOptions(u8);
crate::enum_type::impl_underlying!(DisplayOptions, u8; to_underlying);
impl DisplayOptions {
    /// Display town names.
    pub const DO_SHOW_TOWN_NAMES: Self = Self(0);
    /// Display station names.
    pub const DO_SHOW_STATION_NAMES: Self = Self(1);
    /// Display signs.
    pub const DO_SHOW_SIGNS: Self = Self(2);
    /// Perform palette animation.
    pub const DO_FULL_ANIMATION: Self = Self(3);
    /// Also draw details of track and roads.
    pub const DO_FULL_DETAIL: Self = Self(5);
    /// Display waypoint names.
    pub const DO_SHOW_WAYPOINT_NAMES: Self = Self(6);
    /// Display signs, station names and waypoint names of opponent companies. Buoys and
    /// oilrig-stations are always shown, even if this option is turned off.
    pub const DO_SHOW_COMPETITOR_SIGNS: Self = Self(7);
}

/// Modes of pausing we've got. `enum class PauseMode : uint8_t`, retaining every underlying
/// `u8` value, as a command's input may hold any.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PauseMode(u8);
crate::enum_type::impl_underlying!(PauseMode, u8; to_underlying, from_underlying);
impl PauseMode {
    /// A game normally paused
    pub const Normal: Self = Self(0);
    /// A game paused for saving/loading
    pub const SaveLoad: Self = Self(1);
    /// A game paused for '`pause_on_join`'
    pub const Join: Self = Self(2);
    /// A game paused because a (critical) error
    pub const Error: Self = Self(3);
    /// A game paused for '`min_active_clients`'
    pub const ActiveClients: Self = Self(4);
    /// A game paused by a game script
    pub const GameScript: Self = Self(5);
    /// A game paused due to the link graph schedule lagging
    pub const LinkGraph: Self = Self(6);
    /// A game paused, and a command executed during the pause; resets on autosave
    pub const CommandDuringPause: Self = Self(7);
}

/// `PauseModes`, `EnumBitSet<PauseMode, uint8_t>`, retaining every underlying `u8` value. The
/// default is the empty set, `{}`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PauseModes(u8);
crate::strong_typedef_type::impl_base!(PauseModes, u8);
crate::base_bitset_type::impl_enum_bitset!(PauseModes, PauseMode, u8; from_element, test);
impl PauseModes {
    /// `BaseBitSet::Set(Tvalue_type value)`: set the value-th bit.
    pub fn set(&mut self, value: PauseMode) -> &mut Self {
        self.0 = crate::base_bitset_type::set_u8(self.0, value.0);
        self
    }
    /// `BaseBitSet::Reset(Tvalue_type value)`: reset the value-th bit.
    pub fn reset(&mut self, value: PauseMode) -> &mut Self {
        self.0 = crate::base_bitset_type::reset_u8(self.0, value.0);
        self
    }
    /// `BaseBitSet::Any()`: test if any of the bits are set.
    #[must_use]
    pub const fn any(self) -> bool {
        self.0 != 0
    }
    /// `BaseBitSet::None()`: test if none of the bits are set.
    #[must_use]
    pub const fn none(self) -> bool {
        self.0 == 0
    }
}

#[cfg(test)]
mod tests {
    use super::register_simulation_timers;
    use crate::timer_game_common::testing::{calendar_periods, economy_periods};
    use crate::timer_game_common::{Priority, Trigger};

    /// Each timer of the simulation is in its clock's set once, with the period and the priority
    /// that the original's file gives it.
    #[test]
    fn the_simulation_has_fourteen_timers() {
        crate::services_assert::isolate_test!(isolate_test_record);
        register_simulation_timers(&crate::test_tables::SESSION);

        assert_eq!(
            calendar_periods(),
            [
                (Trigger::DAY, Priority::ENGINE),
                (Trigger::MONTH, Priority::COMPANY),
                (Trigger::MONTH, Priority::ENGINE),
                (Trigger::YEAR, Priority::NONE),
            ]
        );
        assert_eq!(
            economy_periods(),
            [
                (Trigger::DAY, Priority::DISASTER),
                (Trigger::DAY, Priority::INDUSTRY),
                (Trigger::MONTH, Priority::COMPANY),
                (Trigger::MONTH, Priority::INDUSTRY),
                (Trigger::MONTH, Priority::STATION),
                (Trigger::MONTH, Priority::SUBSIDY),
                (Trigger::MONTH, Priority::TOWN),
                (Trigger::YEAR, Priority::COMPANY),
                (Trigger::YEAR, Priority::TOWN),
                (Trigger::YEAR, Priority::VEHICLE),
            ]
        );
    }
}
