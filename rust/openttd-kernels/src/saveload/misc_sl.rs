/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `misc_sl.cpp` and `compat/misc_sl_compat.h`: saving and loading of things that didn't fit
//! anywhere else, the `DATE` and `VIEW` chunks.
//!
//! The tables address each global in place: the saved scroll position and the cargo age
//! counter are statics of this module, and the savegame ID is the session's; the clock, the
//! tile loop cursor, the disaster delay, the company tick index, the tree counter and the
//! pause mode are reached through their owners' storage. The globals C++ still stores (the
//! tick counter, `_random`, the competitor timeout and the previewed date) are reached through
//! the address record `OpenTTDDateAddresses`, which the handler reads once per entry. Every
//! access is serialized by the game-state mutex; the codec loads and stores each field in
//! place and forms no reference.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    SaveLoad, SaveLoadCompat, slc_null, slc_var, sleg_condsstr, sleg_condvar, sleg_var,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index, version_before,
};
use crate::game_state::GameState;
use crate::random_func::Randomizer;
use crate::timer_game_calendar::CalendarTime;
use crate::timer_game_common::ClockState;
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;
use std::mem::offset_of;

crate::abi::shared_records! {
    fn abi_record;
    /// `_saved_scrollpos_x`, `_saved_scrollpos_y` and `_saved_scrollpos_zoom`: keep track of
    /// current game position.
    "OpenTTDSavedScrollPosition" ["misc_sl"] => pub struct SavedScrollPosition {
        /// `_saved_scrollpos_x`.
        pub x: i32,
        /// `_saved_scrollpos_y`.
        pub y: i32,
        /// `_saved_scrollpos_zoom`.
        pub zoom: ZoomLevel => "ZoomLevel",
    }
}

/// The addresses of the `DATE` chunk's globals that C++ still stores, filled by
/// `saveload.cpp`; each lives for the process.
#[repr(C)]
pub struct DateAddresses {
    /// `&_new_competitor_timeout.storage.elapsed`.
    pub competitor_elapsed: *mut u32,
    /// `&_new_competitor_timeout.fired`.
    pub competitor_fired: *mut bool,
    /// `&_new_competitor_timeout.period.value`.
    pub competitor_period: *mut u32,
    /// `&_load_check_data.current_date`.
    pub load_check_current_date: *mut i32,
    /// `&_random`.
    pub random: *mut Randomizer,
    /// `&TimerGameTick::counter`.
    pub tick_counter: *mut u64,
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDDateAddresses" ["probe"] => DateAddresses {
        competitor_elapsed,
        competitor_fired,
        competitor_period,
        load_check_current_date,
        random,
        tick_counter,
    };
}

/// Keep track of current game position.
static SAVED_SCROLLPOS: GameState<SavedScrollPosition> = GameState::new(SavedScrollPosition {
    x: 0,
    y: 0,
    zoom: ZoomLevel::BEGIN,
});

/// `_age_cargo_skip_counter`: skip aging of cargo? Used before savegame version 162.
static AGE_CARGO_SKIP_COUNTER: GameState<u8> = GameState::new(0);

/// `_saved_scrollpos_x`, `_saved_scrollpos_y` and `_saved_scrollpos_zoom`, which C++ aliases
/// in place.
#[expect(unsafe_code, reason = "exports the storage under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_saved_scrollpos() -> *mut SavedScrollPosition {
    SAVED_SCROLLPOS.get()
}

/// `_age_cargo_skip_counter`, which C++ aliases in place.
#[expect(unsafe_code, reason = "exports the storage under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_age_cargo_skip_counter() -> *mut u8 {
    AGE_CARGO_SKIP_COUNTER.get()
}

/// The address record, copied once per entry.
#[expect(
    unsafe_code,
    reason = "the process-lifetime address record the services table holds"
)]
fn date_addresses(services: &OpenTTDSaveLoadServices) -> DateAddresses {
    // SAFETY: `saveload.cpp` fills the services table with a record that lives for the
    // process.
    unsafe { services.date_addresses.read() }
}

/// The address of the clock's member at `offset`.
fn clock(offset: usize) -> *mut c_void {
    crate::timer_game_common::clock_storage()
        .wrapping_byte_add(offset)
        .cast()
}

/// `_date_desc`, over the globals the record `a` addresses and those Rust stores.
#[expect(
    clippy::too_many_lines,
    reason = "the original's table of 24 entries, one constructor each"
)]
fn date_desc(a: &DateAddresses) -> [SaveLoad; 24] {
    let random_state = |i: usize| {
        a.random
            .wrapping_byte_add(offset_of!(Randomizer, state) + i * size_of::<u32>())
            .cast()
    };
    [
        sleg_condvar(
            b"date",
            clock(offset_of!(ClockState, calendar_date)),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_31,
        ),
        sleg_condvar(
            b"date",
            clock(offset_of!(ClockState, calendar_date)),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_31,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_var(
            b"date_fract",
            clock(offset_of!(ClockState, calendar_date_fract)),
            VarTypes::SLE_UINT16,
        ),
        sleg_condvar(
            b"tick_counter",
            a.tick_counter.cast(),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U64),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_U64_TICK_COUNTER,
        ),
        sleg_condvar(
            b"tick_counter",
            a.tick_counter.cast(),
            VarTypes::SLE_UINT64,
            SaveLoadVersion::SLV_U64_TICK_COUNTER,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"economy_date",
            clock(offset_of!(ClockState, economy_date)),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_ECONOMY_DATE,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"economy_date_fract",
            clock(offset_of!(ClockState, economy_date_fract)),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_ECONOMY_DATE,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"days_since_last_month",
            clock(offset_of!(ClockState, days_since_last_month)),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_INDUSTRY_ACCEPTED_HISTORY,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"calendar_sub_date_fract",
            clock(offset_of!(ClockState, calendar_sub_date_fract)),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_CALENDAR_SUB_DATE_FRACT,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"age_cargo_skip_counter",
            AGE_CARGO_SKIP_COUNTER.get().cast(),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_162,
        ),
        sleg_condvar(
            b"cur_tileloop_tile",
            crate::tile_loop::cur_tileloop_tile_storage().cast(),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_6,
        ),
        sleg_condvar(
            b"cur_tileloop_tile",
            crate::tile_loop::cur_tileloop_tile_storage().cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_6,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_var(
            b"next_disaster_start",
            crate::disaster::disaster_delay_storage().cast(),
            VarTypes::SLE_UINT16,
        ),
        sleg_var(b"random_state[0]", random_state(0), VarTypes::SLE_UINT32),
        sleg_var(b"random_state[1]", random_state(1), VarTypes::SLE_UINT32),
        sleg_var(
            b"company_tick_counter",
            crate::company::cur_company_tick_index_storage().cast(),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U32),
        ),
        sleg_var(
            b"trees_tick_counter",
            crate::trees::trees_tick_ctr_storage().cast(),
            VarTypes::SLE_UINT8,
        ),
        sleg_condvar(
            b"pause_mode",
            crate::session::pause_mode_storage().cast(),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_4,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condsstr(
            b"id",
            crate::session::savegame_id(),
            VarTypes::SLE_STR,
            SaveLoadVersion::SLV_SAVEGAME_ID,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        /* For older savegames, we load the current value as the "period"; afterload will set
         * the "fired" and "elapsed". */
        sleg_condvar(
            b"next_competitor_start",
            a.competitor_period.cast(),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_109,
        ),
        sleg_condvar(
            b"next_competitor_start",
            a.competitor_period.cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_109,
            SaveLoadVersion::SLV_AI_START_DATE,
        ),
        sleg_condvar(
            b"competitors_interval",
            a.competitor_period.cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_AI_START_DATE,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"competitors_interval_elapsed",
            a.competitor_elapsed.cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_AI_START_DATE,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"competitors_interval_fired",
            a.competitor_fired.cast(),
            VarTypes::SLE_BOOL,
            SaveLoadVersion::SLV_AI_START_DATE,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// `_date_check_desc`, over the previewed date the record `a` addresses.
fn date_check_desc(a: &DateAddresses) -> [SaveLoad; 2] {
    [
        sleg_condvar(
            b"date",
            a.load_check_current_date.cast(),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_31,
        ),
        sleg_condvar(
            b"date",
            a.load_check_current_date.cast(),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_31,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// Original field order for `_date_desc`.
static DATE_SL_COMPAT: [SaveLoadCompat; 18] = [
    slc_var(b"date"),
    slc_var(b"date_fract"),
    slc_var(b"tick_counter"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_157),
    slc_var(b"age_cargo_skip_counter"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_46),
    slc_var(b"cur_tileloop_tile"),
    slc_var(b"next_disaster_start"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_120),
    slc_var(b"random_state[0]"),
    slc_var(b"random_state[1]"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_10),
    slc_null(4, SaveLoadVersion::SLV_10, SaveLoadVersion::SLV_120),
    slc_var(b"company_tick_counter"),
    slc_var(b"next_competitor_start"),
    slc_var(b"trees_tick_counter"),
    slc_var(b"pause_mode"),
    slc_null(4, SaveLoadVersion::SLV_11, SaveLoadVersion::SLV_120),
];

/// Original field order for `_date_check_desc`.
static DATE_CHECK_SL_COMPAT: [SaveLoadCompat; 20] = [
    slc_var(b"date"),
    slc_null(
        2,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    ), // date_fract
    slc_null(
        2,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    ), // tick_counter
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_157),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_162), // age_cargo_skip_counter
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_46),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_6), // cur_tileloop_tile
    slc_null(4, SaveLoadVersion::SLV_6, SaveLoadVersion::SL_MAX_VERSION), // cur_tileloop_tile
    slc_null(
        2,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    ), // disaster_delay
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_120),
    slc_null(
        4,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    ), // random.state[0]
    slc_null(
        4,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    ), // random.state[1]
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_10),
    slc_null(4, SaveLoadVersion::SLV_10, SaveLoadVersion::SLV_120),
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    ), // cur_company_tick_index
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_109), // next_competitor_start
    slc_null(4, SaveLoadVersion::SLV_109, SaveLoadVersion::SL_MAX_VERSION), // next_competitor_start
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    ), // trees_tick_ctr
    slc_null(1, SaveLoadVersion::SLV_4, SaveLoadVersion::SL_MAX_VERSION),   // pause_mode
    slc_null(4, SaveLoadVersion::SLV_11, SaveLoadVersion::SLV_120),
];

/// `_view_desc`, over the saved scroll position.
fn view_desc() -> [SaveLoad; 5] {
    let member = |offset: usize| SAVED_SCROLLPOS.get().wrapping_byte_add(offset).cast();
    [
        sleg_condvar(
            b"x",
            member(offset_of!(SavedScrollPosition, x)),
            VarTypes::SLE_FILE_I16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_6,
        ),
        sleg_condvar(
            b"x",
            member(offset_of!(SavedScrollPosition, x)),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_6,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"y",
            member(offset_of!(SavedScrollPosition, y)),
            VarTypes::SLE_FILE_I16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_6,
        ),
        sleg_condvar(
            b"y",
            member(offset_of!(SavedScrollPosition, y)),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_6,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_var(
            b"zoom",
            member(offset_of!(SavedScrollPosition, zoom)),
            VarTypes::SLE_UINT8,
        ),
    ]
}

/// Original field order for `_view_desc`.
static VIEW_SL_COMPAT: [SaveLoadCompat; 3] = [slc_var(b"x"), slc_var(b"y"), slc_var(b"zoom")];

/// `DATEChunkHandler::LoadCommon`, whose body `VIEWChunkHandler::Load` repeats, error message
/// included: the one row of globals of `slt`, read through the description the compat
/// header builds from `slct`.
fn load_common(
    services: &OpenTTDSaveLoadServices,
    slt: &[SaveLoad],
    slct: &[SaveLoadCompat],
) -> Status {
    let oslt = sl_compat_table_header(services, slt, slct)?;

    if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? == -1 {
        return Ok(());
    }
    sl_object(services, std::ptr::null_mut(), &oslt)?;
    if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? != -1 {
        return Err(corrupt("Too many DATE entries"));
    }
    Ok(())
}

/// Save load date related variables as well as persistent tick counters.
/// XXX: currently some unrelated stuff is just put here
pub(super) struct DateChunkHandler;

/// The chunk of the date.
pub(super) static DATE: DateChunkHandler = DateChunkHandler;

impl RustChunkHandler for DateChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"DATE")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let date_desc = date_desc(&date_addresses(services));
        sl_table_header(services, &date_desc)?;

        set_array_index(0);
        sl_object(services, std::ptr::null_mut(), &date_desc)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        load_common(
            services,
            &date_desc(&date_addresses(services)),
            &DATE_SL_COMPAT,
        )
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, _len: usize) -> Status {
        let addresses = date_addresses(services);
        load_common(
            services,
            &date_check_desc(&addresses),
            &DATE_CHECK_SL_COMPAT,
        )?;

        if version_before(SaveLoadVersion::SLV_31) {
            add_days_till_original_base_year(addresses.load_check_current_date);
        }
        Ok(())
    }
}

/// `_load_check_data.current_date += CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR`.
#[expect(
    unsafe_code,
    reason = "a field-sized update of the previewed date the address record names"
)]
fn add_days_till_original_base_year(current_date: *mut i32) {
    // SAFETY: The record's process-lifetime address of `_load_check_data.current_date`,
    // serialized by the game-state mutex; no reference is formed.
    unsafe {
        current_date.write(
            current_date
                .read()
                .wrapping_add(CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base()),
        );
    }
}

/// The saved viewport position.
pub(super) struct ViewChunkHandler;

/// The chunk of the saved viewport position.
pub(super) static VIEW: ViewChunkHandler = ViewChunkHandler;

impl RustChunkHandler for ViewChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"VIEW")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let view_desc = view_desc();
        sl_table_header(services, &view_desc)?;

        set_array_index(0);
        sl_object(services, std::ptr::null_mut(), &view_desc)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        load_common(services, &view_desc(), &VIEW_SL_COMPAT)
    }
}
