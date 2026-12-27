/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `misc.cpp`: misc functions that shouldn't be here.

use crate::byte_strings::array_as_hex;
use crate::cheat_type::Cheats;
use crate::company::cur_company_tick_index_storage;
use crate::crypto::generate_uid_hash;
use crate::pool::{PoolType, PoolTypes};
use crate::random_func::random_bytes_with_fallback;
use crate::session::{Outcome, Session};
use crate::settings_type::settings_game;
use crate::timer_game_calendar::{self, CalendarYear};
use crate::timer_game_common::{Day, Month};
use crate::timer_game_economy::{self, EconomyDate, EconomyYear};
use crate::window_openers::openers;

/// `std::chrono::steady_clock::now().time_since_epoch()` in nanoseconds.
#[cfg(unix)]
#[expect(unsafe_code, reason = "reads the system's monotonic clock")]
fn steady_clock_nanoseconds() -> i64 {
    /// A count of either width.
    fn wide(count: impl Into<i64>) -> i64 {
        count.into()
    }
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: The call stores to the live local alone.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut now) };
    wide(now.tv_sec) * 1_000_000_000 + wide(now.tv_nsec)
}

/// `std::chrono::steady_clock::now().time_since_epoch()` in nanoseconds: the performance
/// counter, its whole seconds first so that the product does not overflow.
#[cfg(windows)]
#[expect(unsafe_code, reason = "reads the system's performance counter")]
fn steady_clock_nanoseconds() -> i64 {
    use windows_sys::Win32::System::Performance::{
        QueryPerformanceCounter, QueryPerformanceFrequency,
    };
    let (mut frequency, mut counter) = (0, 0);
    // SAFETY: Each call stores to its live local alone.
    unsafe {
        QueryPerformanceFrequency(&raw mut frequency);
        QueryPerformanceCounter(&raw mut counter);
    }
    let whole = (counter / frequency) * 1_000_000_000;
    whole + (counter % frequency) * 1_000_000_000 / frequency
}

/// `GenerateUid`: generate an unique ID.
///
/// It isn't as much of an unique ID but more a hashed digest of a random string and a time. It is
/// very likely to be unique, but it does not follow any UUID standard.
pub(crate) fn generate_uid(subject: &[u8]) -> Vec<u8> {
    let mut random_bytes = [0; 32];
    random_bytes_with_fallback(&mut random_bytes);

    let mut coding_string = steady_clock_nanoseconds().to_string().into_bytes();
    coding_string.extend_from_slice(subject);

    let mut digest = [0; 16];
    generate_uid_hash(&mut digest, &random_bytes, &coding_string);

    array_as_hex(&digest)
}

/// `GenerateSavegameId`: generate an unique savegame ID.
pub(crate) fn generate_savegame_id() {
    crate::session::set_savegame_id(&generate_uid(b"OpenTTD Savegame ID"));
}

/// `TimerGameCalendar::ConvertYMDToDate(year, 0, 1)`'s month and day.
const NEW_YEAR: (Month, Day) = (0, 1);

/// The date of `InitializeGame`'s `if (reset_date)`: the start of the starting year.
fn reset_date_to_start(starting_year: CalendarYear) {
    let (month, day) = NEW_YEAR;
    let new_date = timer_game_calendar::convert_ymd_to_date(starting_year, month, day);
    timer_game_calendar::set_date(new_date, 0);

    if timer_game_economy::using_wallclock_units(false) {
        /* If using wallclock units, start at year 1. */
        timer_game_economy::set_date(
            timer_game_economy::convert_ymd_to_date(EconomyYear::from_base(1), month, day),
            0,
        );
    } else {
        /* Otherwise, we always keep the economy date synced with the calendar date. */
        timer_game_economy::set_date(EconomyDate::from_base(new_date.base()), 0);
    }
}

/// `InitializeVehicles`, without the binding of the effects' table, which C++ binds once.
#[expect(unsafe_code, reason = "the vehicles' process-wide tables")]
fn initialize_vehicles(session: &Session<'_>) {
    // SAFETY: The module's contract of `session.rs`: serial access under the game-state mutex, on
    // the scheduler table's live pool, which the reset neither fills nor empties.
    unsafe {
        crate::fleet::pending::clear();
        crate::vehicle::occupancy::reset_vehicle_tile_hash(
            &session.services().clock().scheduler().pool(),
        );
    }
    (crate::openttd::startup_services().reset_vehicle_viewport_hash)();
}

/// `InitializeGame`: reset everything a game holds, for a map of `size_x` by `size_y`.
/// `reset_date` also resets the date and the old names, and `reset_settings` makes the settings of
/// a new game live. `Err` where a script raised: the frame then holds the exception.
#[expect(
    unsafe_code,
    reason = "stores to serialized statics and the process-lifetime landscape table"
)]
pub(crate) fn initialize_game(
    session: &Session<'_>,
    size_x: u32,
    size_y: u32,
    reset_date: bool,
    reset_settings: bool,
) -> Outcome {
    let shared = session.services().shared();
    /* Make sure there isn't any window that can influence anything
     * related to the new game we're about to start/load. */
    crate::window::opening::uninit_window_system();

    crate::map::allocate(shared, size_x, size_y);

    crate::session::set_pause_mode(crate::openttd::PauseModes::default());
    crate::gfx_func::screen::set_game_speed(100);
    crate::timer_game_tick::set_tick_counter(0);
    crate::timer_game_common::set_days_since_last_month(0);
    // SAFETY: The serialized cursor's one store.
    unsafe { crate::tile_loop::cur_tileloop_tile_storage().write(1) };
    crate::viewport::placing::forget_red_error_square();
    if reset_settings {
        crate::session::make_newgame_settings_live();
    }

    crate::newgrf_profiling::clear();

    if reset_date {
        reset_date_to_start(settings_game().game_creation.starting_year.get());
        crate::saveload::strings_sl::initialize_old_names();
    }

    crate::linkgraph_schedule::clear();
    crate::openttd::clean_pools(PoolTypes::from_element(PoolType::Normal));

    crate::station::spatial::rebuild_station_kdtree(shared);
    crate::town::spatial::rebuild_town_kdtree(shared);
    crate::viewport::kdtree::rebuild_viewport_kdtree(shared);

    crate::newgrf_loading::reset_persistent_new_grf_data();

    crate::sound::initialize_sound();
    (openers().initialize_music)();

    initialize_vehicles(session);

    (openers().init_news_item_structs)();
    // SAFETY: The process-lifetime table the world generation's table names.
    unsafe { crate::landscape_generation::initialize_landscape(session.world().landscape()) };
    (openers().initialize_rail_gui)();
    (openers().initialize_road_gui)();
    (openers().initialize_airport_gui)();
    (openers().initialize_dock_gui)();
    (openers().initialize_graph_gui)();
    (openers().initialize_object_gui)();
    crate::town::spatial::hide_local_authorities();
    (openers().initialize_script_gui)();
    crate::trees::initialize_trees();
    crate::industry::initialize_industries();
    crate::objects::reset_type_counts();

    // SAFETY: `InitializeCompanies`: the serialized index's one store.
    unsafe { cur_company_tick_index_storage().write(0) };
    session.script(crate::ai::initialize)?;
    session.script(crate::game::initialize)?;
    // SAFETY: `InitializeCheats`: one store to the serialized static.
    unsafe { crate::cheat::cheats().write(Cheats::NONE) };

    crate::texteff::init_text_effects();
    (openers().network_init_chat_message)();
    crate::animated_tile::initialize_animated_tiles();

    crate::company::initialize_economy();

    crate::viewport::placing::reset_object_to_place();

    crate::gamelog::start_new_game(shared);
    Ok(())
}

/// [`initialize_game`] for `InitializeGame`, which a load calls.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_initialize_game(
    s: &crate::session::Services,
    frame: *mut crate::session::Frame,
    size_x: u32,
    size_y: u32,
    reset_date: bool,
    reset_settings: bool,
) {
    let session = Session::new(s, frame);
    // The frame holds the exception, which its caller rethrows.
    let _ = initialize_game(&session, size_x, size_y, reset_date, reset_settings);
}

/// What a test's `InitializeGame` runs over.
#[cfg(test)]
pub(crate) mod testing {
    use crate::base_media_base::Set;
    use crate::base_media_sounds::SoundsSet;
    use crate::openttd::{StartupServices, openttd_rust_startup_bind};
    use crate::pool::PoolTypes;
    use crate::script_instance::ScriptUnwind;
    use crate::script_scanner::ScriptScanner;
    use crate::services::Services as Shared;
    use crate::session::{Frame, Services};
    use crate::test_kit::leak;
    use crate::test_tables::{self, noop0};
    use crate::window_openers::{Openers, openttd_rust_window_openers_bind};

    extern "C" fn unwind(_: *mut Frame) -> *mut ScriptUnwind {
        std::ptr::null_mut()
    }
    /// `AIScannerInfo`'s construction, which raises.
    extern "C" fn raise(_: *mut ScriptUnwind, _: *mut *mut ScriptScanner) -> u8 {
        0
    }
    extern "C" fn scanner() -> &'static crate::script_scanner::Services {
        const TABLE: crate::script_scanner::Services = crate::script_scanner::Services {
            ai_scanner_info_new: raise,
            ..crate::script_scanner::Services::TEST_TABLE
        };
        &TABLE
    }
    std::thread_local! {
        static WORLD: std::cell::Cell<*const crate::genworld::WorldServices> =
            const { std::cell::Cell::new(std::ptr::null()) };
    }
    extern "C" fn world() -> *const crate::genworld::WorldServices {
        WORLD.get()
    }

    /// Bind what `InitializeGame` reaches, over a map, no windows and empty pools, until
    /// `AI::Initialize` raises. `clean_pools` stands for `PoolBase::Clean`.
    #[expect(unsafe_code, reason = "binds the tables of the test's process")]
    pub(crate) fn a_script_raises(
        shared: &Shared,
        clean_pools: extern "C" fn(PoolTypes),
    ) -> Services {
        let shared: &'static Shared = leak(Shared {
            map: crate::map::storage(),
            station_pool: test_tables::NO_STATIONS,
            vehicle_pool: test_tables::NO_VEHICLES,
            ..*shared
        });
        crate::script_instance::slot().exchange(leak(crate::script_instance::Services {
            scanner,
            ..crate::script_instance::Services::TEST_TABLE
        }));
        // SAFETY: Both tables are leaked.
        unsafe {
            openttd_rust_startup_bind(leak(StartupServices {
                clean_pools,
                reset_vehicle_viewport_hash: noop0,
            }));
            openttd_rust_window_openers_bind(leak(Openers {
                init_news_item_structs: noop0,
                initialize_airport_gui: noop0,
                initialize_dock_gui: noop0,
                initialize_graph_gui: noop0,
                initialize_music: noop0,
                initialize_object_gui: noop0,
                initialize_rail_gui: noop0,
                initialize_road_gui: noop0,
                initialize_script_gui: noop0,
                show_first_error: noop0,
                unshow_critical_error: noop0,
                ..Openers::TEST_TABLE
            }));
        }
        SoundsSet::media().use_new_set(SoundsSet::new());
        WORLD.set(leak(crate::genworld::WorldServices {
            landscape: leak(crate::landscape_generation::GenerationServices {
                shared,
                ..crate::landscape_generation::GenerationServices::TEST_TABLE
            }),
            ..test_tables::WORLD
        }));
        Services {
            clock: leak(crate::timer_game_common::ClockServices {
                scheduler: leak(crate::vehicle::scheduler::SchedulerServices {
                    pool: test_tables::NO_VEHICLES,
                    ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
                }),
                shared,
                ..test_tables::CLOCK
            }),
            script_unwind: unwind,
            shared,
            world,
            ..test_tables::SESSION
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{NEW_YEAR, generate_uid, initialize_game, testing};
    use crate::openttd::{PauseMode, PauseModes};
    use crate::pool::{PoolType, PoolTypes};
    use crate::session::Session;
    use crate::timer_game_calendar::CalendarYear;

    /// Two IDs of one subject differ, by the random bytes and by the time; each is 32 uppercase
    /// hexadecimal digits.
    #[test]
    fn unique_ids_are_hexadecimal_and_differ() {
        let ids = [generate_uid(b"subject"), generate_uid(b"subject")];
        assert_ne!(ids[0], ids[1]);
        for id in ids {
            assert_eq!(id.len(), 32);
            assert!(id.iter().all(|digit| b"0123456789ABCDEF".contains(digit)));
        }
        assert!(super::steady_clock_nanoseconds() <= super::steady_clock_nanoseconds());
    }

    /// Where a script raises, `InitializeGame` has reset what comes before the scripts, in both
    /// clocks and the map, and leaves the rest: no scenario has a script that raises there.
    #[test]
    fn a_script_that_raises_stops_the_reset_of_the_game() {
        extern "C" fn clean_pools(pt: PoolTypes) {
            assert_eq!(pt, PoolTypes::from_element(PoolType::Normal));
        }
        let services = testing::a_script_raises(&crate::test_tables::SHARED, clean_pools);
        let session = Session::new(&services, std::ptr::null_mut());
        crate::session::set_pause_mode(PauseModes::from_element(PauseMode::Normal));
        crate::timer_game_tick::set_tick_counter(9);
        let _cheats = crate::cheat::TestCheats::magic_bulldozer(true);
        let settings = crate::settings_type::settings_game();
        settings
            .game_creation
            .starting_year
            .set(CalendarYear::from_base(1950));

        assert_eq!(initialize_game(&session, 64, 128, true, false), Err(()));

        assert_eq!(crate::session::pause_mode(), PauseModes::default());
        assert_eq!(crate::timer_game_tick::tick_counter(), 0);
        let (month, day) = NEW_YEAR;
        let date = crate::timer_game_calendar::convert_ymd_to_date(
            CalendarYear::from_base(1950),
            month,
            day,
        );
        assert_eq!(crate::timer_game_common::calendar_date(), date);
        assert_eq!(crate::timer_game_common::economy_date().base(), date.base());
        let map = services.shared().map();
        assert_eq!((map.size_x(), services.shared().map_size()), (64, 64 * 128));
        assert!(crate::cheat::magic_bulldozer());
    }
}
