/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `_cheats` of `cheat.cpp`: all the cheats, a process-wide static that C++ aliases in place.
//!
//! Every access runs under the game-state mutex, or at startup; each is a field-sized load or
//! store that creates no reference and ends before the next call.
use crate::afterload::sequence::reload_newgrf_data_from_gui;
use crate::cheat_type::{Cheat, Cheats};
use crate::command_post;
use crate::company;
use crate::company_base;
use crate::company_func::local_company;
use crate::company_type::CompanyID;
use crate::engine;
use crate::error::{WarningLevel, show_error_message};
use crate::game_state::GameState;
use crate::linkgraph_schedule;
use crate::map_func::{Map, World};
use crate::math::clamp;
use crate::services_assert::shared;
use crate::settings_type::settings_game;
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::table::strings::STR_CONFIG_SETTING_TOO_HIGH_MOUNTAIN;
use crate::tile_type::{MAX_MAP_HEIGHT_LIMIT, MIN_MAP_HEIGHT_LIMIT};
use crate::timer_game_calendar::{self, CalendarTime, CalendarYear};
use crate::timer_game_common::{
    calendar_date, calendar_date_fract, calendar_year, economy_date, economy_date_fract,
};
use crate::timer_game_economy::{self, EconomyDate};
use crate::vehicle_base::vehicles;
use crate::window::installed::reset_signal_variant;
use crate::window_func::{invalidate_window_classes_data, set_window_dirty};
use crate::window_type::{WindowClass, WindowNumber};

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

/// One `Cheat` entry inside `_cheats`, accessed field-by-field through `record_accessors!`.
struct CheatRef(*mut Cheat);

impl CheatRef {
    crate::raw_field::record_accessors! {
        self => self.0;
        /// `Cheat::been_used`: has this cheat been used before?
        @private set been_used, set_been_used: bool;
        /// `Cheat::value`: whether this boolean cheat is active.
        @private both value, set_value: bool;
    }
}

/// Which `Cheat` entry of `_cheats` to project.
#[derive(Clone, Copy)]
enum CheatSlot {
    MagicBulldozer,
    SwitchCompany,
    Money,
    CrossingTunnels,
    NoJetcrash,
    ChangeDate,
    SetupProd,
    EditMaxHl,
    StationRating,
}

/// Live raw pointer to one `Cheat` member of `_cheats`, without forming a reference to `_cheats`.
#[expect(
    unsafe_code,
    reason = "projects a field pointer from the live serialized `_cheats` static"
)]
fn cheat_ref(slot: CheatSlot) -> CheatRef {
    let base = cheats();
    // SAFETY: The module's contract keeps `_cheats` live; `addr_of_mut!` creates no reference.
    let ptr = unsafe {
        match slot {
            CheatSlot::MagicBulldozer => std::ptr::addr_of_mut!((*base).magic_bulldozer),
            CheatSlot::SwitchCompany => std::ptr::addr_of_mut!((*base).switch_company),
            CheatSlot::Money => std::ptr::addr_of_mut!((*base).money),
            CheatSlot::CrossingTunnels => std::ptr::addr_of_mut!((*base).crossing_tunnels),
            CheatSlot::NoJetcrash => std::ptr::addr_of_mut!((*base).no_jetcrash),
            CheatSlot::ChangeDate => std::ptr::addr_of_mut!((*base).change_date),
            CheatSlot::SetupProd => std::ptr::addr_of_mut!((*base).setup_prod),
            CheatSlot::EditMaxHl => std::ptr::addr_of_mut!((*base).edit_max_hl),
            CheatSlot::StationRating => std::ptr::addr_of_mut!((*base).station_rating),
        }
    };
    CheatRef(ptr)
}

/// `_cheats.magic_bulldozer.value`.
#[must_use]
pub fn magic_bulldozer() -> bool {
    cheat_ref(CheatSlot::MagicBulldozer).value()
}

/// Store `_cheats.magic_bulldozer.value`.
pub fn set_magic_bulldozer(val: bool) {
    cheat_ref(CheatSlot::MagicBulldozer).set_value(val);
}

/// Store `_cheats.magic_bulldozer.been_used`.
pub fn set_magic_bulldozer_been_used(val: bool) {
    cheat_ref(CheatSlot::MagicBulldozer).set_been_used(val);
}

/// Store `_cheats.switch_company.been_used`.
pub fn set_switch_company_been_used(val: bool) {
    cheat_ref(CheatSlot::SwitchCompany).set_been_used(val);
}

/// Store `_cheats.money.been_used`.
pub fn set_money_been_used(val: bool) {
    cheat_ref(CheatSlot::Money).set_been_used(val);
}

/// `_cheats.crossing_tunnels.value`.
#[must_use]
pub fn crossing_tunnels() -> bool {
    cheat_ref(CheatSlot::CrossingTunnels).value()
}

/// Store `_cheats.crossing_tunnels.value`.
pub fn set_crossing_tunnels(val: bool) {
    cheat_ref(CheatSlot::CrossingTunnels).set_value(val);
}

/// Store `_cheats.crossing_tunnels.been_used`.
pub fn set_crossing_tunnels_been_used(val: bool) {
    cheat_ref(CheatSlot::CrossingTunnels).set_been_used(val);
}

/// `_cheats.no_jetcrash.value`.
#[must_use]
pub fn no_jetcrash() -> bool {
    cheat_ref(CheatSlot::NoJetcrash).value()
}

/// Store `_cheats.no_jetcrash.value`.
pub fn set_no_jetcrash(val: bool) {
    cheat_ref(CheatSlot::NoJetcrash).set_value(val);
}

/// Store `_cheats.no_jetcrash.been_used`.
pub fn set_no_jetcrash_been_used(val: bool) {
    cheat_ref(CheatSlot::NoJetcrash).set_been_used(val);
}

/// Store `_cheats.change_date.been_used`.
pub fn set_change_date_been_used(val: bool) {
    cheat_ref(CheatSlot::ChangeDate).set_been_used(val);
}

/// `_cheats.setup_prod.value`.
#[must_use]
pub fn setup_prod() -> bool {
    cheat_ref(CheatSlot::SetupProd).value()
}

/// Store `_cheats.setup_prod.value`.
pub fn set_setup_prod(val: bool) {
    cheat_ref(CheatSlot::SetupProd).set_value(val);
}

/// Store `_cheats.setup_prod.been_used`.
pub fn set_setup_prod_been_used(val: bool) {
    cheat_ref(CheatSlot::SetupProd).set_been_used(val);
}

/// Store `_cheats.edit_max_hl.been_used`.
pub fn set_edit_max_hl_been_used(val: bool) {
    cheat_ref(CheatSlot::EditMaxHl).set_been_used(val);
}

/// `_cheats.station_rating.value`.
#[must_use]
pub fn station_rating() -> bool {
    cheat_ref(CheatSlot::StationRating).value()
}

/// Store `_cheats.station_rating.value`.
pub fn set_station_rating(val: bool) {
    cheat_ref(CheatSlot::StationRating).set_value(val);
}

/// Store `_cheats.station_rating.been_used`.
pub fn set_station_rating_been_used(val: bool) {
    cheat_ref(CheatSlot::StationRating).set_been_used(val);
}

/// `ClickChangeCompanyCheat`: handle changing of company (`change_direction` is `-1` or `+1`).
/// Returns the new company ID.
#[expect(
    clippy::cast_possible_truncation,
    reason = "pool_size is at most MAX_COMPANIES (15), so new_value < pool_size fits in u8"
)]
#[must_use]
pub fn change_company_cheat(mut new_value: i32, change_direction: i32) -> i32 {
    let s = shared();
    let pool_size = company_base::get_pool_size(s);
    while (new_value.cast_unsigned() as usize) < pool_size {
        let cid = CompanyID::from_base(new_value.cast_unsigned() as u8);
        if company_base::is_valid_id(s, cid) {
            let company_services = (command_post::services().session)().company();
            company::set_local_company(company_services, cid);
            return i32::from(local_company(s).base());
        }
        new_value = new_value.wrapping_add(change_direction);
    }

    i32::from(local_company(s).base())
}

/// `ClickChangeDateCheat`: handle changing of the current year. Returns the new year.
#[must_use]
pub fn change_date_cheat(new_value: i32) -> i32 {
    // Don't allow changing to an invalid year, or the current year.
    let new_year = clamp(
        CalendarYear::from_base(new_value),
        CalendarTime::MIN_YEAR,
        CalendarTime::MAX_YEAR,
    );
    if new_year == calendar_year() {
        return calendar_year().base();
    }

    let ymd = timer_game_calendar::convert_date_to_ymd(calendar_date());
    let new_calendar_date = timer_game_calendar::convert_ymd_to_date(new_year, ymd.month, ymd.day);

    timer_game_calendar::set_date(new_calendar_date, calendar_date_fract());

    // If not using wallclock units, we keep economy date in sync with calendar date and must change it also.
    if !timer_game_economy::using_wallclock_units(false) {
        // Keep economy and calendar dates synced.
        let new_economy_date = EconomyDate::from_base(new_calendar_date.base());
        let delta = new_economy_date - economy_date();

        // Shift cached dates before we change the date.
        for v in vehicles(shared()) {
            v.shift_dates(delta);
        }
        let schedule = (command_post::services().session)().schedule();
        linkgraph_schedule::shift_dates(schedule, delta);

        // Now it's safe to actually change the date.
        timer_game_economy::set_date(new_economy_date, economy_date_fract());
    }

    engine::calendar_engines_monthly_loop(command_post::engines());
    set_window_dirty(WindowClass::WC_STATUS_BAR, WindowNumber::from_base(0));
    invalidate_window_classes_data(WindowClass::WC_BUILD_STATION, 0, false);
    invalidate_window_classes_data(WindowClass::WC_BUS_STATION, 0, false);
    invalidate_window_classes_data(WindowClass::WC_TRUCK_STATION, 0, false);
    invalidate_window_classes_data(WindowClass::WC_BUILD_OBJECT, 0, false);
    invalidate_window_classes_data(WindowClass::WC_FINANCES, 0, false);
    reset_signal_variant();
    calendar_year().base()
}

/// `ClickChangeMaxHlCheat`: allow (or disallow) a change of the maximum allowed heightlevel.
/// Returns the new value (or unchanged old value) of the maximum allowed heightlevel.
#[expect(
    clippy::cast_possible_truncation,
    reason = "clamped to MIN_MAP_HEIGHT_LIMIT..=MAX_MAP_HEIGHT_LIMIT (15..=255), which fits in u8"
)]
#[must_use]
pub fn change_max_hl_cheat(new_value: i32) -> i32 {
    let new_value = clamp(
        new_value,
        MIN_MAP_HEIGHT_LIMIT.cast_signed(),
        MAX_MAP_HEIGHT_LIMIT.cast_signed(),
    );

    // Check if at least one mountain on the map is higher than the new value.
    // If yes, disallow the change.
    let s = shared();
    let world = World::new(s);
    for t in Map::iterate(s.map_size()) {
        if world.tile_height(t) > new_value {
            let summary = get_encoded_string(STR_CONFIG_SETTING_TOO_HIGH_MOUNTAIN, &[]);
            show_error_message(
                &summary,
                &EncodedString::default(),
                WarningLevel::WL_ERROR,
                0,
                0,
                &EncodedString::default(),
                CompanyID::Invalid,
            );
            // Return old, unchanged value
            return i32::from(settings_game().construction.map_height_limit.get());
        }
    }

    // Execute the change and reload GRF Data
    settings_game()
        .construction
        .map_height_limit
        .set(new_value.cast_unsigned() as u8);
    reload_newgrf_data_from_gui();

    // The smallmap uses an index from heightlevels to colours. Trigger rebuilding it.
    invalidate_window_classes_data(WindowClass::WC_SMALLMAP, 2, false);

    i32::from(settings_game().construction.map_height_limit.get())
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
