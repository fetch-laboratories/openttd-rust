/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The engine record and the bodies of `engine.cpp`: reliability, start-up, previews,
//! availability, the four engine commands and the daily and monthly engine timers, with
//! `Engine::IsEnabled`, `Engine::IsVariantHidden` and `engine_base.h`'s
//! `Engine::GetDisplayVariant`.
//!
//! Native shells own each record through ordinary and indexed construction, temporary
//! staging and vector relocation; both languages read it in place. An engine handle names a
//! live record of the engine pool, or the detached record `StartupOneEngine` and
//! `CalcEngineReliability` may be given, which they read only where the original does; a
//! company pointer names a live record of the company pool. All entries run serialized by
//! the game-state mutex, and every field access is one field-sized load or store at its
//! observation point that ends before the next callback.
pub(crate) mod access;
pub(crate) mod bindings;
pub(crate) mod records;
#[cfg(test)]
mod tests;

use crate::command::PostedCommand;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::CompanyRef;
use crate::company_func::current_company;
use crate::company_type::{CompanyID, CompanyMask, MAX_COMPANIES};
use crate::endian_buffer::command_args;
use crate::engine_capabilities::{
    can_carry_cargo, get, get_if_valid, get_union_of_articulated_refit_masks, is_valid_id, iterate,
    iterate_type,
};
use crate::engine_type::{
    EngineFlag, EngineFlags, EngineID, EngineNameContext, ExtraEngineFlag,
    MAX_LENGTH_ENGINE_NAME_CHARS, RailVehicleTypes, pack_engine_name_d_param,
};
use crate::error::{WarningLevel, show_error_message};
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::group_type::GroupID;
use crate::industrytype::NativeVec;
use crate::news_func::{AddNewsItemArgs, add_news_item};
use crate::news_type::{NewsFlags, NewsReference, NewsStyle, NewsType};
use crate::rail::{
    add_date_introduced_rail_types, get_all_compatible_rail_types, get_all_introduces_rail_types,
    get_company_rail_types,
};
use crate::rail_type::RailTypes;
use crate::random_func;
use crate::raw_field::{read_field, write_field};
use crate::road::availability::{add_date_introduced_road_types, get_company_road_types};
use crate::road::get_road_type_info;
use crate::road_type::RoadType;
use crate::script_event_types::ScriptEvent;
use crate::services::{ByteSpan, CalendarYmd, CommandCost, Cost};
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::settings_game;
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringParameterData::Integer;
use crate::strings_type::{EncodedString, StringID};
use crate::table::engines::{
    ORIG_AIRCRAFT_VEHICLE_INFO, ORIG_ENGINE_INFO, ORIG_RAIL_VEHICLE_INFO, ORIG_ROAD_VEHICLE_INFO,
    ORIG_SHIP_VEHICLE_INFO,
};
use crate::table::strings::{
    STR_ERROR_NAME_MUST_BE_UNIQUE, STR_ERROR_NO_VEHICLES_AVAILABLE_AT_ALL,
    STR_ERROR_NO_VEHICLES_AVAILABLE_AT_ALL_EXPLANATION, STR_ERROR_NO_VEHICLES_AVAILABLE_YET,
    STR_ERROR_NO_VEHICLES_AVAILABLE_YET_EXPLANATION, STR_NEWGRF_INVALID_ENGINE,
    STR_NEWS_NEW_VEHICLE_NOW_AVAILABLE_WITH_TYPE,
};
use crate::timer_game_calendar::{
    CalendarDate, CalendarTime, CalendarYear, YearMonthDay, convert_date_to_ymd,
    convert_ymd_to_date,
};
use crate::timer_game_common::{calendar_date, calendar_year};
use crate::transport_type::TransportType;
use crate::vehicle::{EngineRef, VehicleRef};
use crate::vehicle_type::VehicleType;
use crate::window_func::{
    close_window_by_id, invalidate_window_classes_data, invalidate_window_data,
    set_window_classes_dirty,
};
use crate::window_type::{WindowClass, WindowNumber};
use crate::witness::{
    ENGINE_ACCEPT, ENGINE_CONTROL, ENGINE_CUTOFF, ENGINE_ENTRIES, ENGINE_JOIN, ENGINE_NEVER_EXPIRE,
    ENGINE_OFFER, ENGINE_PENALTY, ENGINE_RENAME, ENGINE_RETIRE, ENGINE_SYNC, ENGINE_VISIBILITY,
    hit,
};

/// `_engine_counts`: number of engines of each vehicle type in original engine data.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's `uint8_t` table of the original tables' lengths"
)]
pub(crate) const ENGINE_COUNTS: [u8; 4] = [
    ORIG_RAIL_VEHICLE_INFO.len() as u8,
    ORIG_ROAD_VEHICLE_INFO.len() as u8,
    ORIG_SHIP_VEHICLE_INFO.len() as u8,
    ORIG_AIRCRAFT_VEHICLE_INFO.len() as u8,
];

/// `_engine_offsets`: offset of the first engine of each vehicle type in original engine data.
pub(crate) const ENGINE_OFFSETS: [u8; 4] = [
    0,
    ENGINE_COUNTS[0],
    ENGINE_COUNTS[0] + ENGINE_COUNTS[1],
    ENGINE_COUNTS[0] + ENGINE_COUNTS[1] + ENGINE_COUNTS[2],
];

const _: () = assert!(
    ORIG_RAIL_VEHICLE_INFO.len()
        + ORIG_ROAD_VEHICLE_INFO.len()
        + ORIG_SHIP_VEHICLE_INFO.len()
        + ORIG_AIRCRAFT_VEHICLE_INFO.len()
        == ORIG_ENGINE_INFO.len()
);

crate::abi::shared_records! {
    fn abi_record;
    /// Canonical lifecycle and name, stable through temporary shell relocation.
    "OpenTTDEngine" ["engine"] => pub struct Lifecycle {
        /// The native shell, which binds this record; null for a staged record.
        pub shell: *mut crate::engine_type::NativeEngine => "Engine *",
        /// `Engine::index`, written once by the shell's constructor; a staged record holds its
        /// position in the staging.
        pub index: EngineID => "EngineID",
        pub company_avail: u16 => "CompanyMask",
        pub company_hidden: u16 => "CompanyMask",
        pub preview_asked: u16 => "CompanyMask",
        pub intro_date: i32 => "TimerGameCalendar::Date",
        pub age: i32,
        pub reliability: u16,
        pub reliability_spd_dec: u16,
        pub reliability_start: u16,
        pub reliability_max: u16,
        pub reliability_final: u16,
        pub duration_phase_1: u16,
        pub duration_phase_2: u16,
        pub duration_phase_3: u16,
        pub flags: u8 => "EngineFlags",
        pub preview_company: u8 => "CompanyID",
        pub preview_wait: u8,
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        pub info: records::EngineInfo,
        pub vehicle_info: records::VehicleInfo,
        pub vehicle_info_type: VehicleType => "VehicleType",
        pub original_image_index: u8,
        pub r#type: VehicleType => "VehicleType",
        pub list_position: u16,
        /// `Engine::display_flags`: NOSAVE client-side-only display flags for build engine list.
        pub display_flags: u8 => "EngineDisplayFlags",
        /// `Engine::display_last_variant`: NOSAVE client-side-only last variant selected.
        pub display_last_variant: u16 => "EngineID",
        pub bindings: bindings::Bindings,
    }
}
impl Drop for Lifecycle {
    fn drop(&mut self) {
        // Native binding members are destroyed before the lifecycle/name owner.
        drop(std::mem::take(&mut self.bindings));
    }
}
impl Default for Lifecycle {
    fn default() -> Self {
        Self {
            shell: std::ptr::null_mut(),
            index: EngineID::Invalid,
            company_avail: 0,
            company_hidden: 0,
            preview_asked: 0,
            intro_date: 0,
            age: 0,
            reliability: 0,
            reliability_spd_dec: 0,
            reliability_start: 0,
            reliability_max: 0,
            reliability_final: 0,
            duration_phase_1: 0,
            duration_phase_2: 0,
            duration_phase_3: 0,
            flags: 0,
            preview_company: CompanyID::Invalid.base(),
            preview_wait: 0,
            name: NativeVec::new(),
            info: records::EngineInfo::default(),
            vehicle_info: records::VehicleInfo::default(),
            vehicle_info_type: VehicleType::VEH_INVALID,
            original_image_index: 0,
            r#type: VehicleType::VEH_INVALID,
            list_position: 0,
            display_flags: crate::engine_type::EngineDisplayFlags::EMPTY.base(),
            display_last_variant: EngineID::Invalid.base(),
            bindings: bindings::Bindings::default(),
        }
    }
}
/// The shell's allocation of its record.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_new() -> *mut Lifecycle {
    hit(ENGINE_ENTRIES);
    Box::into_raw(Box::new(Lifecycle::default()))
}
/// The shell's release of its record.
///
/// # Safety
/// The shell transfers its sole live allocation at destruction.
#[allow(unsafe_code, reason = "the exported symbol and the shell's allocation")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_engine_destroy(state: *mut Lifecycle) {
    hit(ENGINE_ENTRIES);
    // SAFETY: The shell transfers its sole live allocation at destruction.
    drop(unsafe { Box::from_raw(state) });
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The tables and the unported GUI callees the engine bodies use.
    "OpenTTDEngineServices" ["engine"] => pub struct Services {
        /// `AddRemoveEngineFromAutoreplaceAndBuildWindows(type)` (`autoreplace_gui.cpp`).
        pub add_remove_engine_from_autoreplace_and_build_windows: extern "C" fn(VehicleType),
        /// The engine table: the engine pool's lookups and its walk.
        pub capabilities: &'static crate::engine_capabilities::Services = &crate::engine_capabilities::TEST_TABLE,
        /// The company table: the company pool, its members and the command result table.
        pub company: &'static crate::company::Services = &crate::test_tables::COMPANY,
        /// `GetEngineCategoryName(engine)` (`engine_gui.cpp`).
        pub get_engine_category_name: extern "C" fn(EngineID) -> StringID,
        /// The shared table. Only [`Services::shared`] dereferences it.
        pub shared: *const crate::services::Services,
        /// `ShowEnginePreviewWindow(engine)` (`engine_gui.cpp`).
        pub show_engine_preview_window: extern "C" fn(EngineID),
        /// The rail and road type availability table.
        pub types: &'static crate::type_availability::Services = &crate::test_tables::TYPE_AVAILABILITY,
    }
}

impl Services {
    /// The shared table.
    #[allow(unsafe_code, reason = "one borrow of the process-lifetime table")]
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: C++ fills the field with the process-lifetime shared table.
        unsafe { &*self.shared }
    }

    /// The company identity table.
    fn identity(&self) -> &crate::company_identity::Services {
        self.company.identity
    }
}

/// `_year_engine_aging_stops`: year that engine aging stops. Engines will not reduce in
/// reliability and no more engines will be introduced.
///
/// The original's static is process-wide; every engine entry runs serialized by the
/// game-state mutex, main-thread GUI commands and the game loop's timers alike.
static mut YEAR_ENGINE_AGING_STOPS: CalendarYear = CalendarYear::from_base(0);

/// `_year_engine_aging_stops`.
#[allow(
    unsafe_code,
    reason = "a load of the process-wide static the mutex serializes"
)]
fn year_engine_aging_stops() -> CalendarYear {
    // SAFETY: Every access runs serialized by the game-state mutex.
    unsafe { YEAR_ENGINE_AGING_STOPS }
}

/// `_year_engine_aging_stops = year`.
#[allow(
    unsafe_code,
    reason = "a store to the process-wide static the mutex serializes"
)]
fn set_year_engine_aging_stops_value(year: CalendarYear) {
    // SAFETY: Every access runs serialized by the game-state mutex.
    unsafe { YEAR_ENGINE_AGING_STOPS = year };
}

/// `for (Company *c : Company::Iterate())`. The next company is looked up after `body`
/// returns, from the index after the visited one, as the pool's iterator steps.
fn companies(s: &Services, mut body: impl FnMut(CompanyRef)) {
    let identity = s.identity();
    crate::company_identity::companies(identity, |c| {
        body(c);
        true
    });
}

/// `Company::Get(company)`.
fn company_get(s: &Services, company: CompanyID) -> CompanyRef {
    CompanyRef::get(s.identity(), company)
}

/// `for (const Vehicle *v : Vehicle::Iterate())`.
fn vehicles(s: &Services) -> impl Iterator<Item = VehicleRef> + '_ {
    crate::vehicle_base::vehicles(s.shared())
}

/// `_settings_game.vehicle.never_expire_vehicles`.
fn never_expire_vehicles() -> bool {
    let enabled = settings_game().vehicle.never_expire_vehicles.get();
    if enabled {
        hit(ENGINE_NEVER_EXPIRE);
    }
    enabled
}

/// `_settings_game.game_creation.landscape`.
fn landscape() -> crate::landscape_type::LandscapeType {
    settings_game().game_creation.landscape.get()
}

/// The window number of an engine.
fn engine_window(engine: EngineID) -> WindowNumber {
    WindowNumber::from_base(i32::from(engine.base()))
}

/// The window number of a transport type.
fn transport_window(transport: TransportType) -> WindowNumber {
    WindowNumber::from_base(i32::from(transport.to_underlying()))
}

/// `IsInteractiveCompany`: is the user representing `company`?
fn is_interactive_company(s: &Services, company: CompanyID) -> bool {
    company == CompanyID::from_base((s.shared().local_company)())
}

/// `Engine::IsEnabled`: checks whether the engine is a valid (non-articulated part of an)
/// engine.
pub(crate) fn is_enabled(e: EngineRef) -> bool {
    e.info().string_id() != STR_NEWGRF_INVALID_ENGINE && e.info().climates().test(landscape())
}

/// `Engine::GetDisplayVariant`: get the last display variant for an engine.
fn get_display_variant(s: &Services, e: EngineRef) -> EngineRef {
    let display_last_variant = e.display_last_variant();
    if display_last_variant == e.index() || display_last_variant == EngineID::Invalid {
        return e;
    }
    get(s.capabilities, display_last_variant)
}

/// `Engine::IsVariantHidden`: check whether the engine variant chain is hidden in the GUI for
/// the given company.
pub(crate) fn is_variant_hidden(s: &Services, e: EngineRef, c: CompanyID) -> bool {
    /* In case company is spectator. */
    if c >= MAX_COMPANIES {
        return false;
    }

    /* Shortcut if this engine is explicitly hidden. */
    if e.is_hidden(c) {
        return true;
    }

    /* Check for hidden parent variants. This is a bit convoluted as we must check hidden status of
     * the last display variant rather than the actual parent variant. */
    let mut re = e;
    let mut ve = get_display_variant(s, re);
    while !ve.is_hidden(c) && re.info().variant_id() != EngineID::Invalid {
        re = get(s.capabilities, re.info().variant_id());
        ve = get_display_variant(s, re);
    }

    ve.is_hidden(c)
}

/// `IsWagon`: determine whether an engine type is a wagon (and not a loco).
fn is_wagon(s: &Services, index: EngineID) -> bool {
    let e = get(s.capabilities, index);
    e.r#type() == VehicleType::VEH_TRAIN
        && e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_WAGON
}

/// `ClearLastVariant`: ensure engine is not set as the last used variant for any other
/// engine.
fn clear_last_variant(s: &Services, engine_id: EngineID, r#type: VehicleType) {
    for e in iterate_type(s.capabilities, r#type) {
        if e.display_last_variant() == engine_id {
            e.set_display_last_variant(EngineID::Invalid);
        }
    }
}

/// `CalcEngineReliability`: update `Engine::reliability` and (if needed) update the engine
/// GUIs.
#[allow(
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    reason = "the original's `uint32_t age = re->age`, its `int` casts and its `uint16_t` store of `reliability`"
)]
pub(crate) fn calc_engine_reliability(s: &Services, e: EngineRef, new_month: bool) {
    /* Get source engine for reliability age. This is normally our engine unless variant reliability syncing is requested. */
    let mut re = e;
    while re.info().variant_id() != EngineID::Invalid
        && re
            .info()
            .extra_flags()
            .test(ExtraEngineFlag::SyncReliability)
    {
        hit(ENGINE_SYNC);
        re = get(s.capabilities, re.info().variant_id());
    }

    let mut age = re.age() as u32;
    if new_month && re.index() > e.index() && age != i32::MAX as u32 {
        age = age.wrapping_add(1); /* parent variant's age has not yet updated. */
    }

    /* Check for early retirement */
    if e.company_avail().any()
        && !never_expire_vehicles()
        && e.info().base_life() != CalendarYear::from_base(0xFF)
    {
        let retire_early = i32::from(e.info().retire_early());
        let retire_early_max_age = 0_i32.max(
            i32::from(e.duration_phase_1()) + i32::from(e.duration_phase_2()) - retire_early * 12,
        ) as u32;
        if retire_early != 0 && age >= retire_early_max_age {
            /* Early retirement is enabled and we're past the date... */
            e.set_company_avail(CompanyMask::default());
            clear_last_variant(s, e.index(), e.r#type());
            (s.add_remove_engine_from_autoreplace_and_build_windows)(e.r#type());
        }
    }

    if age < u32::from(e.duration_phase_1()) {
        let start = u32::from(e.reliability_start());
        e.set_reliability(
            (age.wrapping_mul(u32::from(e.reliability_max()).wrapping_sub(start))
                / u32::from(e.duration_phase_1()))
            .wrapping_add(start) as u16,
        );
    } else {
        age = age.wrapping_sub(u32::from(e.duration_phase_1()));
        if age < u32::from(e.duration_phase_2())
            || never_expire_vehicles()
            || e.info().base_life() == CalendarYear::from_base(0xFF)
        {
            /* We are at the peak of this engines life. It will have max reliability.
             * This is also true if the engines never expire. They will not go bad over time */
            e.set_reliability(e.reliability_max());
        } else {
            age = age.wrapping_sub(u32::from(e.duration_phase_2()));
            if age < u32::from(e.duration_phase_3()) {
                let max = u32::from(e.reliability_max());
                e.set_reliability(
                    ((age as i32)
                        .wrapping_mul(u32::from(e.reliability_final()).wrapping_sub(max) as i32)
                        / i32::from(e.duration_phase_3()))
                    .cast_unsigned()
                    .wrapping_add(max) as u16,
                );
            } else {
                /* time's up for this engine.
                 * We will now completely retire this design */
                hit(ENGINE_RETIRE);
                e.set_company_avail(CompanyMask::default());
                e.set_reliability(e.reliability_final());
                /* Kick this engine out of the lists */
                clear_last_variant(s, e.index(), e.r#type());
                (s.add_remove_engine_from_autoreplace_and_build_windows)(e.r#type());
            }
        }
    }
}

/// `SetYearEngineAgingStops`: compute the value for `_year_engine_aging_stops`.
pub(crate) fn set_year_engine_aging_stops(s: &Services) {
    /* Determine last engine aging year, default to 2050 as previously. */
    set_year_engine_aging_stops_value(CalendarYear::from_base(2050));

    for e in iterate(s.capabilities) {
        let ei = e.info();

        /* Exclude certain engines */
        if !ei.climates().test(landscape()) {
            continue;
        }
        if e.r#type() == VehicleType::VEH_TRAIN
            && e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_WAGON
        {
            continue;
        }

        /* Base year ending date on half the model life */
        let ymd = convert_date_to_ymd(
            ei.base_intro()
                + ei.lifelength()
                    .base()
                    .wrapping_mul(CalendarTime::DAYS_IN_LEAP_YEAR)
                    / 2,
        );

        set_year_engine_aging_stops_value(year_engine_aging_stops().max(ymd.year));
    }
}

/// `StartupOneEngine`: start/initialise one engine; `aging_ymd` is the date used for age
/// calculations.
#[allow(
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original's `uint32_t` seed terms, its `int` and `TimerGameCalendar::Date` casts of `GB` and its `uint16_t` stores of the reliability members"
)]
pub(crate) fn startup_one_engine(s: &Services, e: EngineRef, aging_ymd: YearMonthDay, seed: u32) {
    /* Base reliability defined as a percentage of UINT16_MAX. The original declares these
     * before its second `Random()` draw; Rust items precede the statements. */
    const RELIABILITY_START: u16 = (u16::MAX as u32 * 48 / 100) as u16;
    const RELIABILITY_MAX: u16 = (u16::MAX as u32 * 75 / 100) as u16;
    const RELIABILITY_FINAL: u16 = (u16::MAX as u32 * 25 / 100) as u16;

    const _: () = assert!(RELIABILITY_START == 0x7AE0);
    const _: () = assert!(RELIABILITY_MAX == 0xBFFF);
    const _: () = assert!(RELIABILITY_FINAL == 0x3FFF);

    let ei = e.info();

    e.set_age(0);
    e.set_flags(EngineFlags::EMPTY);
    e.set_company_avail(CompanyMask::default());
    e.set_company_hidden(CompanyMask::default());

    /* Vehicles with the same base_intro date shall be introduced at the same time.
     * Make sure they use the same randomisation of the date. */
    let saved_seeds = random_func::save_random_seeds();
    random_func::set_random_seed(
        settings_game().game_creation.generation_seed.get()
            ^ seed
            ^ ei.base_intro().base() as u32
            ^ u32::from(e.r#type().to_underlying())
            ^ crate::engine_capabilities::get_grfid(s.capabilities, e),
    );
    let mut r = random_func::random();

    /* Don't randomise the start-date in the first two years after gamestart to ensure availability
     * of engines in early starting games.
     * Note: TTDP uses fixed 1922 */
    e.set_intro_date(
        if ei.base_intro()
            <= convert_ymd_to_date(settings_game().game_creation.starting_year.get() + 2, 0, 1)
        {
            ei.base_intro()
        } else {
            ei.base_intro() + crate::bitmath_func::gb(r, 0, 9) as i32
        },
    );
    if e.intro_date() <= calendar_date() {
        let intro_ymd = convert_date_to_ymd(e.intro_date());
        let aging_months = aging_ymd
            .year
            .base()
            .wrapping_mul(12)
            .wrapping_add(i32::from(aging_ymd.month));
        let mut intro_months = intro_ymd
            .year
            .base()
            .wrapping_mul(12)
            .wrapping_add(i32::from(intro_ymd.month));
        if intro_ymd.day > 1 {
            intro_months = intro_months.wrapping_add(1); // Engines are introduced at the first month start at/after intro date.
        }
        e.set_age(aging_months.wrapping_sub(intro_months));
        e.set_company_avail(*CompanyMask::default().set_all());
        e.set_flags(e.flags() | EngineFlags::from_element(EngineFlag::Available));
    }

    /* Get parent variant index for syncing reliability via random seed. */
    let mut re = e;
    while re.info().variant_id() != EngineID::Invalid
        && re
            .info()
            .extra_flags()
            .test(ExtraEngineFlag::SyncReliability)
    {
        hit(ENGINE_SYNC);
        re = get(s.capabilities, re.info().variant_id());
    }

    random_func::set_random_seed(
        settings_game().game_creation.generation_seed.get()
            ^ seed
            ^ (u32::from(re.index().base()) << 16)
            ^ ((re.info().base_intro().base() as u32) << 12)
            ^ (u32::from(re.info().decay_speed()) << 8)
            ^ ((re.info().lifelength().base() as u32) << 4)
            ^ i32::from(re.info().retire_early()) as u32
            ^ u32::from(e.r#type().to_underlying())
            ^ crate::engine_capabilities::get_grfid(s.capabilities, e),
    );

    r = random_func::random();
    /* 14 bits gives a value between 0 and 16383, which is up to an additional 25%p reliability on top of the base reliability. */
    e.set_reliability_start(crate::bitmath_func::gb(r, 16, 14) as u16 + RELIABILITY_START);
    e.set_reliability_max(crate::bitmath_func::gb(r, 0, 14) as u16 + RELIABILITY_MAX);

    r = random_func::random();
    e.set_reliability_final(crate::bitmath_func::gb(r, 16, 14) as u16 + RELIABILITY_FINAL);

    e.set_duration_phase_1(crate::bitmath_func::gb(r, 0, 5) as u16 + 7);
    e.set_duration_phase_2(
        0_i32.max(
            (crate::bitmath_func::gb(r, 5, 4) as i32)
                .wrapping_add(ei.base_life().base().wrapping_mul(12))
                .wrapping_sub(96),
        ) as u16,
    );
    e.set_duration_phase_3(crate::bitmath_func::gb(r, 9, 7) as u16 + 120);

    random_func::restore_random_seeds(&saved_seeds);

    e.set_reliability_spd_dec(u16::from(ei.decay_speed()) << 2);

    /* prevent certain engines from ever appearing. */
    if !ei.climates().test(landscape()) {
        e.set_flags(e.flags() | EngineFlags::from_element(EngineFlag::Available));
        e.set_company_avail(CompanyMask::default());
    }
}

/// `StartupEngines`: start/initialise all our engines. Must be called whenever there are
/// changes to the `NewGRF` config.
pub(crate) fn startup_engines(s: &Services) {
    /* Aging of vehicles stops, so account for that when starting late */
    let aging_date = calendar_date().min(convert_ymd_to_date(year_engine_aging_stops(), 0, 1));
    let aging_ymd = convert_date_to_ymd(aging_date);
    let seed = random_func::random();

    for e in iterate(s.capabilities) {
        startup_one_engine(s, e, aging_ymd, seed);
    }
    for e in iterate(s.capabilities) {
        calc_engine_reliability(s, e, false);
    }

    /* Update the bitmasks for the vehicle lists */
    companies(s, |c| {
        c.set_avail_railtypes(get_company_rail_types(s.types, c.index(), true));
        c.set_avail_roadtypes(get_company_road_types(s.types, c.index(), true));
    });

    /* Invalidate any open purchase lists */
    invalidate_window_classes_data(WindowClass::WC_BUILD_VEHICLE, 0, false);

    set_window_classes_dirty(WindowClass::WC_BUILD_VEHICLE);
    set_window_classes_dirty(WindowClass::WC_REPLACE_VEHICLE);
}

/// The toolbar update of `EnableEngineForCompany` and `NewVehicleAvailable`.
fn invalidate_build_toolbar(r#type: VehicleType) {
    if r#type == VehicleType::VEH_ROAD {
        invalidate_window_data(
            WindowClass::WC_BUILD_TOOLBAR,
            transport_window(TransportType::TRANSPORT_ROAD),
            0,
            false,
        );
    }
    if r#type == VehicleType::VEH_SHIP {
        invalidate_window_data(
            WindowClass::WC_BUILD_TOOLBAR,
            transport_window(TransportType::TRANSPORT_WATER),
            0,
            false,
        );
    }
    if r#type == VehicleType::VEH_AIRCRAFT {
        invalidate_window_data(
            WindowClass::WC_BUILD_TOOLBAR,
            transport_window(TransportType::TRANSPORT_AIR),
            0,
            false,
        );
    }
}

/// `EnableEngineForCompany`: allows engine `eid` to be used by a company `company`.
fn enable_engine_for_company(s: &Services, eid: EngineID, company: CompanyID) {
    let e = get(s.capabilities, eid);
    let c = CompanyRef::get(s.identity(), company);

    e.set_company_avail(*e.company_avail().set(company));
    if e.r#type() == VehicleType::VEH_TRAIN {
        c.set_avail_railtypes(get_company_rail_types(s.types, c.index(), true));
    } else if e.r#type() == VehicleType::VEH_ROAD {
        c.set_avail_roadtypes(get_company_road_types(s.types, c.index(), true));
    }

    if company == CompanyID::from_base((s.shared().local_company)()) {
        (s.add_remove_engine_from_autoreplace_and_build_windows)(e.r#type());

        /* Update the toolbar. */
        invalidate_window_data(
            WindowClass::WC_MAIN_TOOLBAR,
            WindowNumber::from_base(0),
            0,
            false,
        );
        invalidate_build_toolbar(e.r#type());
    }
}

/// `DisableEngineForCompany`: forbids engine `eid` to be used by a company `company`.
fn disable_engine_for_company(s: &Services, eid: EngineID, company: CompanyID) {
    let e = get(s.capabilities, eid);
    let c = CompanyRef::get(s.identity(), company);

    e.set_company_avail(*e.company_avail().reset(company));
    if e.r#type() == VehicleType::VEH_TRAIN {
        c.set_avail_railtypes(get_company_rail_types(s.types, c.index(), true));
    } else if e.r#type() == VehicleType::VEH_ROAD {
        c.set_avail_roadtypes(get_company_road_types(s.types, c.index(), true));
    }

    if company == CompanyID::from_base((s.shared().local_company)()) {
        clear_last_variant(s, e.index(), e.r#type());
        (s.add_remove_engine_from_autoreplace_and_build_windows)(e.r#type());
    }
}

/// `AcceptEnginePreview`: company `company` accepts engine `eid` for preview;
/// `recursion_depth` avoids an infinite loop (the original's default is 0).
fn accept_engine_preview(s: &Services, eid: EngineID, company: CompanyID, recursion_depth: i32) {
    hit(if recursion_depth == 0 {
        ENGINE_ACCEPT
    } else {
        ENGINE_JOIN
    });
    let e = get(s.capabilities, eid);

    e.set_preview_company(CompanyID::Invalid);
    e.set_preview_asked(*e.preview_asked().set_all());

    enable_engine_for_company(s, eid, company);

    /* Notify preview window, that it might want to close.
     * Note: We cannot directly close the window.
     *       In singleplayer this function is called from the preview window, so
     *       we have to use the GUI-scope scheduling of InvalidateWindowData.
     */
    invalidate_window_data(WindowClass::WC_ENGINE_PREVIEW, engine_window(eid), 0, false);

    /* Don't search for variants to include if we are 10 levels deep already. */
    if recursion_depth >= 10 {
        return;
    }

    /* Find variants to be included in preview. */
    for ve in iterate_type(s.capabilities, e.r#type()) {
        if ve.index() != eid
            && ve.info().variant_id() == eid
            && ve.info().extra_flags().test(ExtraEngineFlag::JoinPreview)
        {
            accept_engine_preview(s, ve.index(), company, recursion_depth + 1);
        }
    }
}

/// `GetPreviewCompany`: get the best company for an engine preview, or
/// `CompanyID::Invalid()` if none exists.
#[allow(
    unsafe_code,
    reason = "field-sized loads of the visited company's finance record"
)]
fn get_preview_company(s: &Services, e: EngineRef) -> CompanyID {
    let mut best_company = CompanyID::Invalid;

    /* For trains the cargomask has no useful meaning, since you can attach other wagons */
    let cargomask = if e.r#type() == VehicleType::VEH_TRAIN {
        crate::cargo_type::CargoTypes::ALL_CARGOTYPES
    } else {
        get_union_of_articulated_refit_masks(s.capabilities, e.index(), true)
    };

    let mut best_hist: i32 = -1;
    companies(s, |c| {
        if read_field!(c.finances(), block_preview) == 0
            && !e.preview_asked().test(c.index())
            && read_field!(c.finances(), old_economy[0].performance_history) > best_hist
        {
            /* Check whether the company uses similar vehicles */
            for v in vehicles(s) {
                if v.owner() != c.index() || v.r#type() != e.r#type() {
                    continue;
                }
                if !can_carry_cargo(v.get_engine(s.capabilities.vehicles))
                    || !cargomask.has_bit(v.cargo_type())
                {
                    continue;
                }

                best_hist = read_field!(c.finances(), old_economy[0].performance_history);
                best_company = c.index();
                break;
            }
        }
    });

    best_company
}

/// `IsVehicleTypeDisabled`: checks if a vehicle type is disabled for all/ai companies. If
/// `ai`, check if the type is disabled for AI companies, otherwise check if the vehicle type
/// is disabled for human companies.
fn is_vehicle_type_disabled(r#type: VehicleType, ai: bool) -> bool {
    let settings = settings_game();
    match r#type {
        VehicleType::VEH_TRAIN => {
            settings.vehicle.max_trains.get() == 0 || (ai && settings.ai.ai_disable_veh_train.get())
        }
        VehicleType::VEH_ROAD => {
            settings.vehicle.max_roadveh.get() == 0
                || (ai && settings.ai.ai_disable_veh_roadveh.get())
        }
        VehicleType::VEH_SHIP => {
            settings.vehicle.max_ships.get() == 0 || (ai && settings.ai.ai_disable_veh_ship.get())
        }
        VehicleType::VEH_AIRCRAFT => {
            settings.vehicle.max_aircraft.get() == 0
                || (ai && settings.ai.ai_disable_veh_aircraft.get())
        }

        _ => not_reached(),
    }
}

/// `_calendar_engines_daily`'s callback: daily check to offer an exclusive engine preview to
/// the companies.
pub(crate) fn calendar_engines_daily(s: &Services) {
    hit(ENGINE_ENTRIES);
    companies(s, |c| {
        c.set_avail_railtypes(add_date_introduced_rail_types(
            c.avail_railtypes(),
            calendar_date(),
        ));
        c.set_avail_roadtypes(add_date_introduced_road_types(
            c.avail_roadtypes(),
            calendar_date(),
        ));
    });

    if calendar_year() >= year_engine_aging_stops() {
        hit(ENGINE_CUTOFF);
        return;
    }

    for e in iterate(s.capabilities) {
        let i = e.index();
        if e.flags().test(EngineFlag::ExclusivePreview) {
            if e.preview_company() != CompanyID::Invalid {
                e.set_preview_wait(e.preview_wait().wrapping_sub(1));
                if e.preview_wait() == 0 {
                    close_window_by_id(WindowClass::WC_ENGINE_PREVIEW, engine_window(i), true, 0);
                    e.set_preview_company(CompanyID::Invalid);
                }
            } else if e.preview_asked().count() < u32::from(MAX_COMPANIES) {
                e.set_preview_company(get_preview_company(s, e));

                if e.preview_company() == CompanyID::Invalid {
                    e.set_preview_asked(*e.preview_asked().set_all());
                    continue;
                }

                e.set_preview_asked(*e.preview_asked().set(e.preview_company()));
                e.set_preview_wait(20);
                hit(ENGINE_OFFER);
                /* AIs are intentionally not skipped for preview even if they cannot build a certain
                 * vehicle type. This is done to not give poor performing human companies an "unfair"
                 * boost that they wouldn't have gotten against other human companies. The check on
                 * the line below is just to make AIs not notice that they have a preview if they
                 * cannot build the vehicle. */
                if !is_vehicle_type_disabled(e.r#type(), true) {
                    crate::ai::new_event(e.preview_company(), &ScriptEvent::engine_preview(i));
                }
                if is_interactive_company(s, e.preview_company()) {
                    (s.show_engine_preview_window)(i);
                }
            }
        }
    }
}

/// `ClearEnginesHiddenFlagOfCompany`: clear the 'hidden' flag for all engines of a new
/// company; `cid` is the company being created.
pub(crate) fn clear_engines_hidden_flag_of_company(s: &Services, cid: CompanyID) {
    for e in iterate(s.capabilities) {
        e.set_company_hidden(*e.company_hidden().reset(cid));
    }
}

/// `CmdSetVehicleVisibility`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetVehicleVisibility {
    /// Engine id..
    pub(crate) engine_id: EngineID,
    /// Set for hidden, unset for visible.
    pub(crate) hide: bool,
}

command_args!(CMD_SET_VEHICLE_VISIBILITY: CmdSetVehicleVisibility { engine_id, hide });

impl PostedCommand for CmdSetVehicleVisibility {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        hit(ENGINE_ENTRIES);
        cmd_set_vehicle_visibility(crate::command_post::engines(), out, flags, *self);
    }
}

/// `CmdSetVehicleVisibility`: set the visibility of an engine.
fn cmd_set_vehicle_visibility(
    s: &Services,
    out: Cost<'_>,
    flags: DoCommandFlags,
    cmd: CmdSetVehicleVisibility,
) {
    let CmdSetVehicleVisibility { engine_id, hide } = cmd;
    let current_company = current_company();
    let Some(e) = get_if_valid(s.capabilities, engine_id) else {
        return crate::command_func::cmd_error(out);
    };
    if current_company >= MAX_COMPANIES {
        return crate::command_func::cmd_error(out);
    }
    if !is_engine_buildable(s, e.index(), e.r#type(), current_company) {
        return crate::command_func::cmd_error(out);
    }

    if flags.test(DoCommandFlag::Execute) {
        hit(ENGINE_VISIBILITY);
        e.set_company_hidden(*e.company_hidden().set_to(current_company, hide));
        (s.add_remove_engine_from_autoreplace_and_build_windows)(e.r#type());
    }
}

/// `CmdWantEnginePreview`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdWantEnginePreview {
    /// Engine-prototype offered.
    pub(crate) engine_id: EngineID,
}

command_args!(CMD_WANT_ENGINE_PREVIEW: CmdWantEnginePreview { engine_id });

impl PostedCommand for CmdWantEnginePreview {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        hit(ENGINE_ENTRIES);
        cmd_want_engine_preview(crate::command_post::engines(), out, flags, *self);
    }
}

/// `CmdWantEnginePreview`: accept an engine prototype. XXX - it is possible that the
/// top-company changes while you are waiting to accept the offer? Then it becomes invalid
fn cmd_want_engine_preview(
    s: &Services,
    out: Cost<'_>,
    flags: DoCommandFlags,
    cmd: CmdWantEnginePreview,
) {
    let CmdWantEnginePreview { engine_id } = cmd;
    let current_company = current_company();
    let Some(e) = get_if_valid(s.capabilities, engine_id) else {
        return crate::command_func::cmd_error(out);
    };
    if !e.flags().test(EngineFlag::ExclusivePreview) || e.preview_company() != current_company {
        return crate::command_func::cmd_error(out);
    }

    if flags.test(DoCommandFlag::Execute) {
        accept_engine_preview(s, engine_id, current_company, 0);
    }
}

/// `CmdEngineCtrl`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdEngineCtrl {
    /// Engine id.
    pub(crate) engine_id: EngineID,
    /// Company to allow/forbid the use of an engine.
    pub(crate) company_id: CompanyID,
    /// false to forbid, true to allow.
    pub(crate) allow: bool,
}

command_args!(CMD_ENGINE_CTRL: CmdEngineCtrl { engine_id, company_id, allow });

impl PostedCommand for CmdEngineCtrl {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        hit(ENGINE_ENTRIES);
        cmd_engine_ctrl(crate::command_post::engines(), out, flags, *self);
    }
}

/// `CmdEngineCtrl`: allow or forbid a specific company to use an engine.
fn cmd_engine_ctrl(s: &Services, out: Cost<'_>, flags: DoCommandFlags, cmd: CmdEngineCtrl) {
    let CmdEngineCtrl {
        engine_id,
        company_id,
        allow,
    } = cmd;
    if current_company() != CompanyID::OWNER_DEITY {
        return crate::command_func::cmd_error(out);
    }

    if !is_valid_id(s.capabilities, engine_id)
        || !crate::company_base::is_valid_id(s.shared(), company_id)
    {
        return crate::command_func::cmd_error(out);
    }

    if flags.test(DoCommandFlag::Execute) {
        hit(ENGINE_CONTROL);
        if allow {
            enable_engine_for_company(s, engine_id, company_id);
        } else {
            disable_engine_for_company(s, engine_id, company_id);
        }
    }
}

/// `NewVehicleAvailable`: an engine has become available for general use. Also handle the
/// exclusive engine preview contract.
#[allow(
    unsafe_code,
    reason = "a field-sized store to the visited company's finance record"
)]
fn new_vehicle_available(s: &Services, e: EngineRef) {
    let index = e.index();

    /* In case the company didn't build the vehicle during the intro period,
     * prevent that company from getting future intro periods for a while. */
    if e.flags().test(EngineFlag::ExclusivePreview) {
        companies(s, |c| {
            if !e.company_avail().test(c.index()) {
                return;
            }

            /* Check the company's 'ALL_GROUP' group statistics. This only includes countable vehicles, which is fine
             * as those are the only engines that can be given exclusive previews. */
            if crate::fleet::get_group_num_engines(
                s.identity().groups,
                c.index(),
                GroupID::ALL_GROUP,
                e.index(),
            ) == 0
            {
                /* The company did not build this engine during preview. */
                hit(ENGINE_PENALTY);
                write_field!(c.finances(), block_preview, 20);
            }
        });
    }

    e.set_flags(
        (e.flags() & !EngineFlags::from_element(EngineFlag::ExclusivePreview))
            | EngineFlags::from_element(EngineFlag::Available),
    );
    (s.add_remove_engine_from_autoreplace_and_build_windows)(e.r#type());

    /* Now available for all companies */
    e.set_company_avail(*e.company_avail().set_all());

    /* Do not introduce new rail wagons */
    if is_wagon(s, index) {
        return;
    }

    if e.r#type() == VehicleType::VEH_TRAIN {
        /* maybe make another rail type available */
        native_assert!(e.rail_veh_info().railtypes() != RailTypes::EMPTY);
        let introduced = get_all_introduces_rail_types(e.rail_veh_info().railtypes());
        companies(s, |c| {
            c.set_avail_railtypes(add_date_introduced_rail_types(
                c.avail_railtypes() | introduced,
                calendar_date(),
            ));
        });
    } else if e.r#type() == VehicleType::VEH_ROAD {
        /* maybe make another road type available */
        native_assert!(e.road_veh_info().roadtype() < RoadType::ROADTYPE_END);
        companies(s, |c| {
            c.set_avail_roadtypes(add_date_introduced_road_types(
                c.avail_roadtypes()
                    | get_road_type_info(e.road_veh_info().roadtype()).introduces_roadtypes(),
                calendar_date(),
            ));
        });
    }

    /* Only broadcast event if AIs are able to build this vehicle type. */
    if !is_vehicle_type_disabled(e.r#type(), true) {
        crate::ai::broadcast_new_event(&ScriptEvent::engine_available(index), CompanyID::Invalid);
    }

    /* Only provide the "New Vehicle available" news paper entry, if engine can be built. */
    if !is_vehicle_type_disabled(e.r#type(), false)
        && !e.info().extra_flags().test(ExtraEngineFlag::NoNews)
    {
        let headline = get_encoded_string(
            STR_NEWS_NEW_VEHICLE_NOW_AVAILABLE_WITH_TYPE,
            &[
                Integer(u64::from((s.get_engine_category_name)(index).base())),
                Integer(pack_engine_name_d_param(
                    index,
                    EngineNameContext::PreviewNews,
                    0,
                )),
            ],
        );
        add_news_item(&AddNewsItemArgs {
            ref1: NewsReference::Engine(index).record(),
            ..AddNewsItemArgs::new(
                &headline,
                NewsType::NewVehicles,
                NewsStyle::Vehicle,
                NewsFlags::default(),
            )
        });
    }

    /* Update the toolbar. */
    invalidate_build_toolbar(e.r#type());

    /* Close pending preview windows */
    close_window_by_id(
        WindowClass::WC_ENGINE_PREVIEW,
        engine_window(index),
        true,
        0,
    );
}

/// `CalendarEnginesMonthlyLoop`: monthly update of the availability, reliability, and preview
/// offers of the engines.
pub(crate) fn calendar_engines_monthly_loop(s: &Services) {
    hit(ENGINE_ENTRIES);
    if calendar_year() < year_engine_aging_stops() {
        let mut refresh = false;
        for e in iterate(s.capabilities) {
            /* Age the vehicle */
            if e.flags().test(EngineFlag::Available) && e.age() != i32::MAX {
                e.set_age(e.age() + 1);
                calc_engine_reliability(s, e, true);
                refresh = true;
            }

            /* Do not introduce invalid engines */
            if !is_enabled(e) {
                continue;
            }

            if !e.flags().test(EngineFlag::Available)
                && calendar_date() >= e.intro_date() + CalendarTime::DAYS_IN_YEAR
            {
                /* Introduce it to all companies */
                new_vehicle_available(s, e);
            } else if (e.flags()
                & (EngineFlags::from_element(EngineFlag::Available)
                    | EngineFlags::from_element(EngineFlag::ExclusivePreview)))
                == EngineFlags::EMPTY
                && calendar_date() >= e.intro_date()
            {
                /* Introduction date has passed...
                 * Check if it is allowed to build this vehicle type at all
                 * based on the current game settings. If not, it does not
                 * make sense to show the preview dialog to any company. */
                if is_vehicle_type_disabled(e.r#type(), false) {
                    continue;
                }

                /* Do not introduce new rail wagons */
                if is_wagon(s, e.index()) {
                    continue;
                }

                /* Engine has no preview */
                if e.info().extra_flags().test(ExtraEngineFlag::NoPreview) {
                    continue;
                }

                /* Show preview dialog to one of the companies. */
                e.set_flags(e.flags() | EngineFlags::from_element(EngineFlag::ExclusivePreview));
                e.set_preview_company(CompanyID::Invalid);
                e.set_preview_asked(CompanyMask::default());
            }
        }

        invalidate_window_classes_data(WindowClass::WC_BUILD_VEHICLE, 0, false); // rebuild the purchase list (esp. when sorted by reliability)

        if refresh {
            set_window_classes_dirty(WindowClass::WC_BUILD_VEHICLE);
            set_window_classes_dirty(WindowClass::WC_REPLACE_VEHICLE);
        }
    } else {
        hit(ENGINE_CUTOFF);
    }
}

/// `IsUniqueEngineName`: is `name` still free as name for an engine?
fn is_unique_engine_name(s: &Services, name: &[u8]) -> bool {
    for e in iterate(s.capabilities) {
        if !e.has_name(&[]) && e.has_name(name) {
            return false;
        }
    }

    true
}

/// `CmdRenameEngine`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdRenameEngine<'a> {
    /// Engine ID to rename.
    pub(crate) engine_id: EngineID,
    /// The new name or an empty string when resetting to the default.
    pub(crate) text: &'a [u8],
}

command_args!(CMD_RENAME_ENGINE: for<'a> CmdRenameEngine<'a> { engine_id, text });

impl PostedCommand for CmdRenameEngine<'_> {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        hit(ENGINE_ENTRIES);
        cmd_rename_engine(crate::command_post::engines(), out, flags, *self);
    }
}

/// `CmdRenameEngine`: rename an engine.
fn cmd_rename_engine(s: &Services, out: Cost<'_>, flags: DoCommandFlags, cmd: CmdRenameEngine<'_>) {
    let CmdRenameEngine { engine_id, text } = cmd;
    let Some(e) = get_if_valid(s.capabilities, engine_id) else {
        return crate::command_func::cmd_error(out);
    };

    let reset = text.is_empty();

    if !reset {
        if (s.shared().utf8_length)(text.as_ptr(), text.len())
            >= MAX_LENGTH_ENGINE_NAME_CHARS as usize
        {
            return crate::command_func::cmd_error(out);
        }
        if !is_unique_engine_name(s, text) {
            return out.error(STR_ERROR_NAME_MUST_BE_UNIQUE);
        }
    }

    if flags.test(DoCommandFlag::Execute) {
        hit(ENGINE_RENAME);
        if reset {
            e.set_name(Vec::new());
        } else {
            e.set_name(text.to_vec());
        }

        mark_whole_screen_dirty();
    }
}

/// `IsEngineBuildable`: check if an engine is buildable: true if an engine is valid, of the
/// specified type, and buildable by the given company.
pub(crate) fn is_engine_buildable(
    s: &Services,
    engine: EngineID,
    r#type: VehicleType,
    company: CompanyID,
) -> bool {
    let e = get_if_valid(s.capabilities, engine);

    /* check if it's an engine that is in the engine array */
    let Some(e) = e else {
        return false;
    };

    /* check if it's an engine of specified type */
    if e.r#type() != r#type {
        return false;
    }

    /* check if it's available ... */
    if company == CompanyID::OWNER_DEITY {
        /* ... for any company (preview does not count) */
        if !e.flags().test(EngineFlag::Available) || e.company_avail().none() {
            return false;
        }
    } else {
        /* ... for this company */
        if !e.company_avail().test(company) {
            return false;
        }
    }

    if !is_enabled(e) {
        return false;
    }

    if r#type == VehicleType::VEH_TRAIN && company != CompanyID::OWNER_DEITY {
        /* Check if the rail type is available to this company */
        let c = company_get(s, company);
        if !get_all_compatible_rail_types(e.rail_veh_info().railtypes()).any_of(c.avail_railtypes())
        {
            return false;
        }
    }
    if r#type == VehicleType::VEH_ROAD && company != CompanyID::OWNER_DEITY {
        /* Check if the road type is available to this company */
        let c = company_get(s, company);
        if !get_road_type_info(e.road_veh_info().roadtype())
            .powered_roadtypes()
            .any(c.avail_roadtypes())
        {
            return false;
        }
    }

    true
}

/// `CheckEngines`: check for engines that have an appropriate availability.
pub(crate) fn check_engines(s: &Services) {
    let mut min_date = CalendarDate::from_base(i32::MAX);

    for e in iterate(s.capabilities) {
        if !is_enabled(e) {
            continue;
        }

        /* Don't consider train wagons, we need a powered engine available. */
        if e.r#type() == VehicleType::VEH_TRAIN
            && e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_WAGON
        {
            continue;
        }

        /* We have an available engine... yay! */
        if e.flags().test(EngineFlag::Available) && e.company_avail().any() {
            return;
        }

        /* Okay, try to find the earliest date. */
        min_date = min_date.min(e.info().base_intro());
    }

    if min_date < CalendarDate::from_base(i32::MAX) {
        show_error_message(
            &get_encoded_string(STR_ERROR_NO_VEHICLES_AVAILABLE_YET, &[]),
            &get_encoded_string(
                STR_ERROR_NO_VEHICLES_AVAILABLE_YET_EXPLANATION,
                &[Integer(i64::from(min_date.base()).cast_unsigned())],
            ),
            WarningLevel::WL_WARNING,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    } else {
        show_error_message(
            &get_encoded_string(STR_ERROR_NO_VEHICLES_AVAILABLE_AT_ALL, &[]),
            &get_encoded_string(STR_ERROR_NO_VEHICLES_AVAILABLE_AT_ALL_EXPLANATION, &[]),
            WarningLevel::WL_WARNING,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }
}

/* Shims for `src/engine.cpp`'s members and functions, over base integers. */

/// `Engine::IsEnabled`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_enabled_abi(e: *const Lifecycle) -> u8 {
    u8::from(is_enabled(EngineRef::of(e)))
}

/// `Engine::IsVariantHidden`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_variant_hidden_abi(
    s: &Services,
    e: *const Lifecycle,
    c: u8,
) -> u8 {
    hit(ENGINE_ENTRIES);
    u8::from(is_variant_hidden(
        s,
        EngineRef::of(e),
        CompanyID::from_base(c),
    ))
}

/// `CalcEngineReliability`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_reliability(
    s: &Services,
    e: *const Lifecycle,
    new_month: bool,
) {
    hit(ENGINE_ENTRIES);
    calc_engine_reliability(s, EngineRef::of(e), new_month);
}

/// `SetYearEngineAgingStops`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_aging_stops(s: &Services) {
    hit(ENGINE_ENTRIES);
    set_year_engine_aging_stops(s);
}

/// `StartupOneEngine`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_start_one(
    s: &Services,
    e: *const Lifecycle,
    aging_ymd: CalendarYmd,
    seed: u32,
) {
    hit(ENGINE_ENTRIES);
    let aging_ymd = YearMonthDay {
        year: CalendarYear::from_base(aging_ymd.year),
        month: aging_ymd.month,
        day: aging_ymd.day,
    };
    startup_one_engine(s, EngineRef::of(e), aging_ymd, seed);
}

/// `StartupEngines`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_start_all(s: &Services) {
    hit(ENGINE_ENTRIES);
    startup_engines(s);
}

/// `CalendarEnginesMonthlyLoop`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_monthly(s: &Services) {
    calendar_engines_monthly_loop(s);
}

/// `ClearEnginesHiddenFlagOfCompany`, for the engines scenario console, which calls the
/// original's function directly.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_clear_hidden(s: &Services, cid: u8) {
    hit(ENGINE_ENTRIES);
    clear_engines_hidden_flag_of_company(s, CompanyID::from_base(cid));
}

/// `CmdSetVehicleVisibility`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_visibility(
    s: &Services,
    out: *mut CommandCost,
    flags: u16,
    engine_id: u16,
    hide: bool,
) {
    hit(ENGINE_ENTRIES);
    let cmd = CmdSetVehicleVisibility {
        engine_id: EngineID::from_base(engine_id),
        hide,
    };
    cmd_set_vehicle_visibility(
        s,
        Cost(out, s.company.cost),
        DoCommandFlags::from_base(flags),
        cmd,
    );
}

/// `CmdWantEnginePreview`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_want_preview(
    s: &Services,
    out: *mut CommandCost,
    flags: u16,
    engine_id: u16,
) {
    hit(ENGINE_ENTRIES);
    let cmd = CmdWantEnginePreview {
        engine_id: EngineID::from_base(engine_id),
    };
    cmd_want_engine_preview(
        s,
        Cost(out, s.company.cost),
        DoCommandFlags::from_base(flags),
        cmd,
    );
}

/// `CmdEngineCtrl`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_control(
    s: &Services,
    out: *mut CommandCost,
    flags: u16,
    engine_id: u16,
    company_id: u8,
    allow: bool,
) {
    hit(ENGINE_ENTRIES);
    let cmd = CmdEngineCtrl {
        engine_id: EngineID::from_base(engine_id),
        company_id: CompanyID::from_base(company_id),
        allow,
    };
    cmd_engine_ctrl(
        s,
        Cost(out, s.company.cost),
        DoCommandFlags::from_base(flags),
        cmd,
    );
}

/// `CmdRenameEngine`.
///
/// # Safety
/// `text` is readable for its length, and may be null only when empty.
#[allow(unsafe_code, reason = "the exported symbol and its borrowed text")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_engine_rename(
    s: &Services,
    out: *mut CommandCost,
    flags: u16,
    engine_id: u16,
    text: ByteSpan,
) {
    hit(ENGINE_ENTRIES);
    let text: &[u8] = if text.size == 0 {
        &[]
    } else {
        // SAFETY: The caller's contract: the command's string, live for the call.
        unsafe { std::slice::from_raw_parts(text.data, text.size) }
    };
    let cmd = CmdRenameEngine {
        engine_id: EngineID::from_base(engine_id),
        text,
    };
    cmd_rename_engine(
        s,
        Cost(out, s.company.cost),
        DoCommandFlags::from_base(flags),
        cmd,
    );
}

/// `IsEngineBuildable`.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_buildable_abi(
    s: &Services,
    engine: u16,
    r#type: VehicleType,
    company: u8,
) -> u8 {
    hit(ENGINE_ENTRIES);
    u8::from(is_engine_buildable(
        s,
        EngineID::from_base(engine),
        r#type,
        CompanyID::from_base(company),
    ))
}
