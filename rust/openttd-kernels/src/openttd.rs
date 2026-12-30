/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `openttd.h`: some generic types; and `openttd.cpp`: how the game starts and ends.
//!
//! The start is in [`startup`], its command line in [`options`], the end in [`shutdown`] and the
//! timer of the autosaves in [`autosave`]. The modes, the game loop and the state loop are in
//! `session.rs`.
//!
//! Start and exit run on the main thread. No borrow and no lock spans the video driver's main loop,
//! as its game thread enters the game loop meanwhile. No static here has a destructor: C++ statics
//! are destroyed after `main` returned, and their timers still leave Rust's sets then.

pub(crate) mod autosave;
mod options;
pub(crate) mod shutdown;
pub(crate) mod startup;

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
use crate::genworld::WorldServices;
use crate::pool::PoolTypes;
use crate::services::ByteSpan;
use crate::session::Services;
use crate::settings_type::settings_client;
use crate::timer_game_common::{
    ConsoleException, IntervalTimer, Priority, TPeriod, Trigger, economy_month,
};
use crate::window_openers::openers;
use std::ffi::c_void;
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

/// `_save_config = save`.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_save_config(save: bool) {
    // SAFETY: The static's contract.
    unsafe { SAVE_CONFIG.get().write(save) }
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
        /// `ALLOW_INVALID_SIGNATURE`: whether the build loads plugins without a valid signature.
        pub(crate) allow_invalid_signature: bool,
        /// `AskExitGame()`.
        pub(crate) ask_exit_game: extern "C" fn(),
        /// `VideoDriver::GetInstance()->ClaimMousePointer()`.
        pub(crate) claim_mouse_pointer: extern "C" fn(),
        /// `PoolBase::Clean(pt)`, over the pools whose shells are C++.
        pub(crate) clean_pools: extern "C" fn(PoolTypes),
        /// `HandleBootstrap()`.
        pub(crate) handle_bootstrap: extern "C" fn() -> u8,
        /// `InitializeGUI()`.
        pub(crate) initialize_gui: extern "C" fn(),
        /// `InitializeLanguagePacks()`.
        pub(crate) initialize_language_packs: extern "C" fn(),
        /// `VideoDriver::GetInstance()->MainLoop()`.
        pub(crate) main_loop: extern "C" fn(),
        /// `MusicDriver::GetInstance()->SetVolume(vol)`.
        pub(crate) music_set_volume: extern "C" fn(u8),
        /// The folders of the build, which `DeterminePaths` uses.
        pub(crate) path_setup: *const crate::fileio_func::paths::PathSetup,
        /// `_survey.Transmit(NetworkSurveyHandler::Reason::EXIT, true)`.
        pub(crate) transmit_survey: extern "C" fn(),
        /// `VideoDriver::GetInstance()->HasGUI()`.
        pub(crate) video_has_gui: extern "C" fn(*mut c_void) -> u8,
    }
}
static STARTUP_SERVICES: ServiceSlot<StartupServices> = ServiceSlot::null();

/// The bound table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn startup_services() -> &'static StartupServices {
    // SAFETY: C++ binds its table before `main`, for the process.
    unsafe { STARTUP_SERVICES.table() }
}
/// Bind `services` for a test's process.
#[cfg(test)]
pub(crate) fn bind_startup_services_for_test(services: &'static StartupServices) {
    STARTUP_SERVICES.exchange(services);
}
/// The folders of the build.
#[expect(unsafe_code, reason = "borrows the table's constant record")]
fn path_setup() -> &'static crate::fileio_func::paths::PathSetup {
    // SAFETY: The table names a constant, which lives for the process.
    unsafe { &*startup_services().path_setup }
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

/// `OpenBrowser`: open the site `url`.
fn open_browser(url: &[u8]) {
    /* Make sure we only accept urls that are sure to open a browser. */
    if url.starts_with(b"http://") || url.starts_with(b"https://") {
        crate::os::os_open_browser(url);
    }
}
/// [`open_browser`] for `OpenBrowser`.
///
/// # Safety
/// `url` views live bytes.
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
#[unsafe(no_mangle)]
unsafe extern "C" fn openttd_rust_open_browser(url: ByteSpan) {
    // SAFETY: This function's contract.
    open_browser(unsafe { url.bytes() });
}

/// `PoolBase::Clean`: clean all pools of the given types.
pub(crate) fn clean_pools(pt: PoolTypes) {
    (startup_services().clean_pools)(pt);
}

/// The session's table for the callbacks of the simulation's timers, which
/// [`register_simulation_timers`] binds before it registers the first of them.
static TIMER_TABLE: ServiceSlot<Services> = ServiceSlot::null();
/// The world generation's table, which names the engines' and the industries', bound with
/// [`TIMER_TABLE`].
static TIMER_WORLD: ServiceSlot<WorldServices> = ServiceSlot::null();

/// The timers of one clock, each with the statements of its callback on [`TIMER_TABLE`] and
/// [`TIMER_WORLD`].
macro_rules! simulation_timers {
    ($(#[$meta:meta])* static $timers:ident: [IntervalTimer; $count:literal] = [
        $(($trigger:ident, $priority:ident) => $body:expr,)*
    ];) => {
        $(#[$meta])*
        static $timers: [IntervalTimer; $count] = [$({
            #[expect(unsafe_code, reason = "reads the bound tables")]
            extern "C" fn callback(_: *const c_void, _: *mut ConsoleException) -> u8 {
                const BODY: fn(&'static Services, &'static WorldServices) = $body;
                // SAFETY: The timer is registered, so its tables are bound, for the process. A
                // clock's `Elapsed` calls this under the game-state mutex.
                let (s, world) = unsafe { (TIMER_TABLE.table(), TIMER_WORLD.table()) };
                BODY(s, world);
                1
            }
            let period = TPeriod {
                trigger: Trigger::$trigger,
                priority: Priority::$priority,
            };
            IntervalTimer::new(period, callback)
        }),*];
    };
}

simulation_timers! {
    /// The timers of the calendar: static objects of their files in the original.
    static CALENDAR_TIMERS: [IntervalTimer; 5] = [
        // `_calendar_inflation_monthly` (`economy.cpp`).
        (MONTH, COMPANY) => |_, _| {
            crate::company::calendar_inflation_monthly();
        },
        // `_calendar_engines_daily` (`engine.cpp`).
        (DAY, ENGINE) => |_, world| {
            crate::engine::calendar_engines_daily(world.engines());
        },
        // `_calendar_engines_monthly` (`engine.cpp`).
        (MONTH, ENGINE) => |_, world| {
            crate::engine::calendar_engines_monthly_loop(world.engines());
        },
        // `_check_switch_to_euro` (`currency.cpp`).
        (YEAR, NONE) => |_, _| {
            crate::currency::check_switch_to_euro();
        },
        // `_check_reset_signal` (`rail_gui.cpp`).
        (YEAR, NONE) => |_, _| {
            let first_year = settings_client().gui.semaphore_build_before.get();
            if crate::timer_game_common::calendar_year() == first_year {
                crate::window::installed::reset_signal_variant();
            }
        },
    ];
}
simulation_timers! {
    /// The timers of the economy: static objects of their files in the original.
    static ECONOMY_TIMERS: [IntervalTimer; 10] = [
        // `_economy_companies_yearly` (`company_cmd.cpp`).
        (YEAR, COMPANY) => |s, _| {
            crate::company::economy_companies_yearly(s.company());
        },
        // `_economy_companies_monthly` (`economy.cpp`).
        (MONTH, COMPANY) => |s, _| {
            crate::company::economy_companies_monthly(s.company());
        },
        // `_economy_disaster_daily` (`disaster_vehicle.cpp`).
        (DAY, DISASTER) => |s, _| {
            // SAFETY: Serialized by the clock; the tables live for the process.
            unsafe {
                crate::disaster::economy_disaster_daily(s.disaster);
            }
        },
        // `_economy_industries_daily` (`industry_cmd.cpp`).
        (DAY, INDUSTRY) => |_, world| {
            // SAFETY: Serialized by the clock; the tables live for the process.
            unsafe {
                crate::industry::economy_industries_daily(world.industry());
            }
        },
        // `_economy_industries_monthly` (`industry_cmd.cpp`).
        (MONTH, INDUSTRY) => |_, world| {
            // SAFETY: Serialized by the clock; the tables live for the process.
            unsafe {
                crate::industry::economy_industries_monthly(world.industry());
            }
        },
        // `_economy_stations_monthly` (`station_cmd.cpp`).
        (MONTH, STATION) => |s, _| {
            // SAFETY: Serialized by the clock; the tables live for the process.
            unsafe {
                crate::station_service::station_monthly_loop(&*s.station);
            }
        },
        // `_economy_subsidies_monthly` (`subsidy.cpp`).
        (MONTH, SUBSIDY) => |s, _| {
            let mut cargo = [0; CargoType::NUM_CARGO.base() as usize];
            // SAFETY: Serialized by the clock; the tables live for the process.
            let subsidy = unsafe { &*s.subsidy };
            subsidy.monthly(crate::subsidy::Cargo {
                data: cargo.as_mut_ptr(),
            });
        },
        // `_economy_towns_monthly` (`town_cmd.cpp`).
        (MONTH, TOWN) => |s, _| {
            // SAFETY: Serialized by the clock; the tables live for the process.
            unsafe {
                crate::town::economy_towns_monthly(s.town, s.shared, economy_month());
            }
        },
        // `_economy_towns_yearly` (`town_cmd.cpp`).
        (YEAR, TOWN) => |s, _| {
            // SAFETY: Serialized by the clock; the tables live for the process.
            unsafe {
                crate::town::house::economy_towns_yearly(s.town, s.shared);
            }
        },
        // `_economy_vehicles_yearly` (`vehicle.cpp`).
        (YEAR, VEHICLE) => |s, _| {
            crate::vehicle::lifecycle::economy_vehicles_yearly(s.shared().vehicles());
        },
    ];
}

/// Register the timers of the simulation, on the tables that `s` names. Every one but the euro's
/// has a priority of its own, so the order here does not show.
fn register_simulation_timers(s: &'static Services) {
    TIMER_TABLE.exchange(s);
    TIMER_WORLD.exchange((s.world)());
    for timer in &CALENDAR_TIMERS {
        timer.register_calendar();
    }
    for timer in &ECONOMY_TIMERS {
        timer.register_economy();
    }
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

/// `ShowInfoI`: show some information on the console or, on Windows without one, in a window.
///
/// # Safety
/// `str` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_show_info(str: ByteSpan) {
    // SAFETY: This function's contract.
    crate::os::show_info(unsafe { str.bytes() });
}

/// `AskExitToGameMenu` (`openttd.h`): ask whether to leave the game for the title screen. It goes
/// with #1509.
pub fn ask_exit_to_game_menu() {
    (openers().ask_exit_to_game_menu)();
}

#[cfg(test)]
mod tests {
    use super::register_simulation_timers;
    use crate::timer_game_common::testing::{calendar_periods, economy_periods};
    use crate::timer_game_common::{Priority, Trigger};

    /// Each timer of the simulation is in its clock's set once, with the period and the priority
    /// that the original's file gives it.
    #[test]
    fn the_simulation_has_fifteen_timers() {
        extern "C" fn world() -> *const crate::genworld::WorldServices {
            const TABLE: &crate::genworld::WorldServices = &crate::test_tables::WORLD;
            TABLE
        }
        const SESSION: crate::session::Services = crate::session::Services {
            world,
            ..crate::test_tables::SESSION
        };
        crate::services_assert::isolate_test!(isolate_test_record);
        register_simulation_timers(&SESSION);

        assert_eq!(
            calendar_periods(),
            [
                (Trigger::DAY, Priority::ENGINE),
                (Trigger::MONTH, Priority::COMPANY),
                (Trigger::MONTH, Priority::ENGINE),
                (Trigger::YEAR, Priority::NONE),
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
