/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `misc_sl.cpp` and `compat/misc_sl_compat.h`: saving and loading of things that didn't fit
//! anywhere else, the `DATE` and `VIEW` chunks.
//!
//! The tables address each global in place: the saved scroll position and the cargo age
//! counter are statics of this module, and the savegame ID is the session's; the other globals
//! are reached through their owners' storage. C++ still stores the previewed date, which is
//! reached through the address record `OpenTTDDateAddresses`. Every access is serialized by the game-state mutex; the codec loads and stores each field in
//! place and forms no reference.
#![deny(unsafe_code)]

use super::chunks::{RustChunkHandler, chunk};
use super::descriptor::{
    SaveLoad, SaveLoadCompat, slc_null, slc_var, sleg_condsstr, sleg_condvar, sleg_var,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index, version_before,
};
use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::random_func::Randomizer;
use crate::settings_type::settings_client;
use crate::timer_game_calendar::{CalendarDate, CalendarTime};
use crate::timer_game_common::ClockState;
use crate::timer_game_tick::tick_counter_address;
use crate::viewport::movement::main_view;
use crate::viewport_func::do_zoom_in_out_window;
use crate::viewport_type::ZoomStateChange;
use crate::window_func::get_main_window;
use crate::zoom_func::scale_by_zoom;
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;
use std::mem::offset_of;

/// `_saved_scrollpos_x`, `_saved_scrollpos_y` and `_saved_scrollpos_zoom`: keep track of current
/// game position.
#[derive(Clone, Copy, Debug)]
pub struct SavedScrollPosition {
    /// `_saved_scrollpos_x`.
    pub x: i32,
    /// `_saved_scrollpos_y`.
    pub y: i32,
    /// `_saved_scrollpos_zoom`.
    pub zoom: ZoomLevel,
}

/// The addresses of the `DATE` and `PATS` chunks' globals that C++ still stores, filled by
/// `saveload.cpp`; each lives for the process.
#[repr(C)]
#[derive(Debug)]
pub struct DateAddresses {
    /// `&_load_check_data.current_date`.
    pub current_date: *mut i32,
    /// `&_load_check_data.landscape`, for the `PATS` chunk.
    pub landscape: *mut crate::landscape_type::LandscapeType,
    /// `&_load_check_data.starting_year`, for the `PATS` chunk.
    pub starting_year: *mut i32,
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDDateAddresses" ["probe"] => DateAddresses {
        current_date,
        landscape,
        starting_year,
    };
}

/// Keep track of current game position.
static SAVED_SCROLLPOS: GameState<SavedScrollPosition> = GameState::new(SavedScrollPosition {
    x: 0,
    y: 0,
    zoom: ZoomLevel::Begin,
});

/// `_age_cargo_skip_counter`: skip aging of cargo? Used before savegame version 162.
static AGE_CARGO_SKIP_COUNTER: GameState<u8> = GameState::new(0);

/// The address of `_saved_scrollpos_x`, `_saved_scrollpos_y` and `_saved_scrollpos_zoom`.
pub(crate) fn saved_scrollpos() -> *mut SavedScrollPosition {
    SAVED_SCROLLPOS.get()
}

/// `SaveViewportBeforeSaveGame`: keep the place that the main window shows.
#[expect(unsafe_code, reason = "stores the module's static")]
fn save_viewport_before_save_game() {
    // Ensure saved position is clearly invalid without a view.
    let nowhere = Point {
        x: i32::MAX,
        y: i32::MAX,
    };
    let (Point { x, y }, zoom) = main_view().unwrap_or((nowhere, ZoomLevel::End));
    // SAFETY: The module's contract; one store.
    unsafe { saved_scrollpos().write(SavedScrollPosition { x, y, zoom }) };
}

/// `SaveViewportBeforeSaveGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_save_viewport_before_save_game() {
    save_viewport_before_save_game();
}

/// `ResetViewportAfterLoadGame`: show the saved place in the main window.
#[expect(unsafe_code, reason = "copies the module's static")]
pub(crate) fn reset_viewport_after_load_game() {
    let w = get_main_window();
    let vp = w.viewport().expect("the main window has a viewport");
    // SAFETY: The module's contract; one copy.
    let saved = unsafe { saved_scrollpos().read() };

    vp.set_scrollpos_x(saved.x);
    vp.set_scrollpos_y(saved.y);
    vp.set_dest_scrollpos_x(saved.x);
    vp.set_dest_scrollpos_y(saved.y);

    let zoom = saved.zoom.min(ZoomLevel::Max);
    vp.set_zoom(zoom);
    vp.set_virtual_width(scale_by_zoom(vp.width(), zoom));
    vp.set_virtual_height(scale_by_zoom(vp.height(), zoom));

    // If zoom_max is ZoomLevel::Min then the setting has not been loaded yet, therefore all levels
    // are allowed.
    let gui = &settings_client().gui;
    if gui.zoom_max.get() != ZoomLevel::Min {
        // Ensure zoom level is allowed
        while vp.zoom() < gui.zoom_min.get() {
            do_zoom_in_out_window(ZoomStateChange::ZOOM_OUT, w);
        }
        while vp.zoom() > gui.zoom_max.get() {
            do_zoom_in_out_window(ZoomStateChange::ZOOM_IN, w);
        }
    }

    do_zoom_in_out_window(ZoomStateChange::ZOOM_NONE, w); // update button status
    mark_whole_screen_dirty();
}

/// `_age_cargo_skip_counter`, for the Rust conversions.
#[expect(unsafe_code, reason = "a field-sized read of the serialized counter")]
pub(super) fn age_cargo_skip_counter() -> u8 {
    // SAFETY: The process-wide counter, which only a load writes, on the loading thread.
    unsafe { AGE_CARGO_SKIP_COUNTER.get().read() }
}

/// The address of `_age_cargo_skip_counter`.
pub(super) fn age_cargo_skip_counter_storage() -> *mut u8 {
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

/// `_date_desc`, over the globals in place.
#[expect(
    clippy::too_many_lines,
    reason = "the original's table of 24 entries, one constructor each"
)]
fn date_desc() -> [SaveLoad; 24] {
    // Each owner is resolved once; its members' addresses are derived from it.
    let clock_storage = crate::timer_game_common::clock_storage();
    let clock = |offset: usize| -> *mut c_void { clock_storage.wrapping_byte_add(offset).cast() };
    let date = clock(offset_of!(ClockState, calendar_date));
    let competitors = &crate::company::NEW_COMPETITOR_TIMEOUT;
    let cursor = crate::tile_loop::cur_tileloop_tile_storage().cast();
    let random_state = |i: usize| {
        crate::random_func::random_stream()
            .wrapping_byte_add(offset_of!(Randomizer, state) + i * size_of::<u32>())
            .cast()
    };
    [
        sleg_condvar(
            b"date",
            date,
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_31,
        ),
        sleg_condvar(
            b"date",
            date,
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
            tick_counter_address().cast(),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U64),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_U64_TICK_COUNTER,
        ),
        sleg_condvar(
            b"tick_counter",
            tick_counter_address().cast(),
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
            cursor,
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_6,
        ),
        sleg_condvar(
            b"cur_tileloop_tile",
            cursor,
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
            competitors.period_value().cast(),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_109,
        ),
        sleg_condvar(
            b"next_competitor_start",
            competitors.period_value().cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_109,
            SaveLoadVersion::SLV_AI_START_DATE,
        ),
        sleg_condvar(
            b"competitors_interval",
            competitors.period_value().cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_AI_START_DATE,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"competitors_interval_elapsed",
            competitors.elapsed().cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_AI_START_DATE,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"competitors_interval_fired",
            competitors.fired().cast(),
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
            a.current_date.cast(),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_31,
        ),
        sleg_condvar(
            b"date",
            a.current_date.cast(),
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
    // The record is resolved once; its members' addresses are derived from it.
    let position = SAVED_SCROLLPOS.get();
    let member = |offset: usize| -> *mut c_void { position.wrapping_byte_add(offset).cast() };
    let x = member(offset_of!(SavedScrollPosition, x));
    let y = member(offset_of!(SavedScrollPosition, y));
    [
        sleg_condvar(
            b"x",
            x,
            VarTypes::SLE_FILE_I16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_6,
        ),
        sleg_condvar(
            b"x",
            x,
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_6,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"y",
            y,
            VarTypes::SLE_FILE_I16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_6,
        ),
        sleg_condvar(
            b"y",
            y,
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
/// header builds from `compat`.
fn load_common(
    services: &OpenTTDSaveLoadServices,
    slt: &[SaveLoad],
    compat: &[SaveLoadCompat],
) -> Status {
    let oslt = sl_compat_table_header(services, slt, compat)?;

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
    chunk!(b"DATE", CH_TABLE);

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let date_desc = date_desc();
        sl_table_header(services, &date_desc)?;

        set_array_index(0);
        sl_object(services, std::ptr::null_mut(), &date_desc)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        load_common(services, &date_desc(), &DATE_SL_COMPAT)
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, _len: usize) -> Status {
        let addresses = date_addresses(services);
        load_common(
            services,
            &date_check_desc(&addresses),
            &DATE_CHECK_SL_COMPAT,
        )?;

        if version_before(SaveLoadVersion::SLV_31) {
            add_days_till_original_base_year(addresses.current_date);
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
    let current_date = current_date.cast::<CalendarDate>();
    // SAFETY: The record's process-lifetime address of `_load_check_data.current_date`, a
    // `TimerGameCalendar::Date`, serialized by the game-state mutex; no reference is formed.
    let date = unsafe { current_date.read() };
    // SAFETY: As above.
    unsafe { current_date.write(date + CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR) };
}

/// The saved viewport position.
pub(super) struct ViewChunkHandler;

/// The chunk of the saved viewport position.
pub(super) static VIEW: ViewChunkHandler = ViewChunkHandler;

impl RustChunkHandler for ViewChunkHandler {
    chunk!(b"VIEW", CH_TABLE);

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

#[cfg(test)]
mod tests {
    use super::super::test_codec::{
        CH_TABLE, FILE_STRING, FILE_U8, FILE_U16, TestCodec, array, field, gamma, riff,
    };
    use super::super::{OpenTTDSaveLoadServices, SL_STATUS_CORRUPT, SaveLoadVersion};
    use super::{
        AGE_CARGO_SKIP_COUNTER, DATE, DateAddresses, SAVED_SCROLLPOS, SavedScrollPosition, VIEW,
    };
    use crate::random_func::{Randomizer, testing::GAME};
    use crate::timer_game_common::{ClockState, clock_storage};

    /// The globals C++ stores, as the test's own locals.
    #[derive(Default)]
    struct NativeGlobals {
        current_date: i32,
        landscape: u8,
        starting_year: i32,
    }

    impl NativeGlobals {
        fn addresses(&mut self) -> DateAddresses {
            DateAddresses {
                current_date: &raw mut self.current_date,
                landscape: (&raw mut self.landscape).cast(),
                starting_year: (&raw mut self.starting_year).cast(),
            }
        }
    }

    /// The elapsed time, `fired` and period of the competitor timeout.
    #[expect(unsafe_code, reason = "reads the timeout of one test's process")]
    fn competitors() -> (u32, bool, u32) {
        let timeout = &crate::company::NEW_COMPETITOR_TIMEOUT;
        // SAFETY: The process runs one test.
        unsafe {
            (
                timeout.elapsed().read().0,
                timeout.fired().read(),
                timeout.period_value().read(),
            )
        }
    }
    /// Store the members that [`competitors`] reads.
    #[expect(unsafe_code, reason = "writes the timeout of one test's process")]
    fn set_competitors(elapsed: u32, fired: bool, period: u32) {
        let timeout = &crate::company::NEW_COMPETITOR_TIMEOUT;
        // SAFETY: As `competitors`.
        unsafe {
            timeout.elapsed().write(std::num::Wrapping(elapsed));
            timeout.fired().write(fired);
            timeout.period_value().write(period);
        }
    }

    /// The Rust globals the two chunks address, copied and restored when the test ends.
    struct RustGlobals {
        clock: [u8; size_of::<ClockState>()],
        cursor: u32,
        disaster: u16,
        tick_index: u32,
        trees: u8,
        pause: u8,
        id: Vec<u8>,
        age: u8,
        view: (i32, i32, i8),
    }

    impl RustGlobals {
        #[expect(
            unsafe_code,
            reason = "the test reads and restores the globals of one test's process"
        )]
        fn take() -> Self {
            // SAFETY: The process runs one test; the reads copy the storage.
            unsafe {
                let view = SAVED_SCROLLPOS.get();
                Self {
                    clock: clock_storage()
                        .cast::<[u8; size_of::<ClockState>()]>()
                        .read(),
                    cursor: crate::tile_loop::cur_tileloop_tile_storage().read(),
                    disaster: crate::disaster::disaster_delay_storage().read(),
                    tick_index: crate::company::cur_company_tick_index_storage().read(),
                    trees: crate::trees::trees_tick_ctr_storage().read(),
                    pause: crate::session::pause_mode_storage().cast::<u8>().read(),
                    id: (*crate::session::savegame_id()).clone(),
                    age: AGE_CARGO_SKIP_COUNTER.get().read(),
                    view: ((*view).x, (*view).y, (*view).zoom.to_underlying()),
                }
            }
        }
    }

    /// Every value of [`RustGlobals`], for comparison.
    type State = (Vec<u8>, u32, u16, u32, u8, u8, Vec<u8>, u8, (i32, i32, i8));

    impl RustGlobals {
        /// The values, for comparison.
        fn state(&self) -> State {
            (
                self.clock.to_vec(),
                self.cursor,
                self.disaster,
                self.tick_index,
                self.trees,
                self.pause,
                self.id.clone(),
                self.age,
                self.view,
            )
        }

        /// Give every global but the clock a distinct nonzero value; the clock keeps its
        /// value.
        #[expect(
            unsafe_code,
            reason = "the test writes the globals of one test's process"
        )]
        fn fill() {
            // SAFETY: As `take`; each store writes one global.
            unsafe {
                crate::tile_loop::cur_tileloop_tile_storage().write(0x1111);
                crate::disaster::disaster_delay_storage().write(0x2222);
                crate::company::cur_company_tick_index_storage().write(3);
                crate::trees::trees_tick_ctr_storage().write(4);
                crate::session::pause_mode_storage().cast::<u8>().write(5);
                *crate::session::savegame_id() = b"id".to_vec();
                AGE_CARGO_SKIP_COUNTER.get().write(6);
                SAVED_SCROLLPOS.get().write(SavedScrollPosition {
                    x: 7,
                    y: 8,
                    zoom: crate::zoom_type::ZoomLevel::from_underlying(1),
                });
            }
        }
    }

    impl Drop for RustGlobals {
        #[expect(
            unsafe_code,
            reason = "the test reads and restores the globals of one test's process"
        )]
        fn drop(&mut self) {
            // SAFETY: As `take`.
            unsafe {
                clock_storage()
                    .cast::<[u8; size_of::<ClockState>()]>()
                    .write(self.clock);
                crate::tile_loop::cur_tileloop_tile_storage().write(self.cursor);
                crate::disaster::disaster_delay_storage().write(self.disaster);
                crate::company::cur_company_tick_index_storage().write(self.tick_index);
                crate::trees::trees_tick_ctr_storage().write(self.trees);
                crate::session::pause_mode_storage()
                    .cast::<u8>()
                    .write(self.pause);
                *crate::session::savegame_id() = std::mem::take(&mut self.id);
                AGE_CARGO_SKIP_COUNTER.get().write(self.age);
                SAVED_SCROLLPOS.get().write(SavedScrollPosition {
                    x: self.view.0,
                    y: self.view.1,
                    zoom: crate::zoom_type::ZoomLevel::from_underlying(self.view.2),
                });
            }
        }
    }

    fn services(codec: &TestCodec, addresses: &DateAddresses) -> OpenTTDSaveLoadServices {
        OpenTTDSaveLoadServices {
            date_addresses: addresses,
            ..codec.services()
        }
    }

    /// Before `SLV_4` the chunks are `CH_RIFF` blocks in the compat order: every field the
    /// order holds at that version lands in its owner, the cargo age counter and the
    /// competitor's period included, the nulls are skipped and the block is consumed.
    #[test]
    #[expect(
        unsafe_code,
        reason = "the test reads and restores the globals of one test's process"
    )]
    fn old_chunks_load_in_the_compat_order() {
        let _restore = RustGlobals::take();
        let mut native = NativeGlobals::default();
        let addresses = native.addresses();
        let codec = TestCodec::new(SaveLoadVersion(3));
        let services = services(&codec, &addresses);
        let date = [
            &[0x12, 0x34][..],         // date
            &[0x00, 0x56],             // date_fract
            &[0x00, 0x78],             // tick_counter
            &[0xEE, 0xEE],             // null before SLV_157
            &[0x09],                   // age_cargo_skip_counter
            &[0xEE],                   // null before SLV_46
            &[0x01, 0x23],             // cur_tileloop_tile
            &[0x00, 0x45],             // next_disaster_start
            &[0xEE, 0xEE],             // null before SLV_120
            &[0x01, 0x02, 0x03, 0x04], // random_state[0]
            &[0x05, 0x06, 0x07, 0x08], // random_state[1]
            &[0xEE],                   // null before SLV_10
            &[0x07],                   // company_tick_counter
            &[0x02, 0x00],             // next_competitor_start
            &[0x0B],                   // trees_tick_counter
        ]
        .concat();
        let loaded = TestCodec::load_with(&services, &DATE, &riff(&date));
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(loaded.unread, 1);
        assert_eq!(crate::timer_game_common::calendar_date().base(), 0x1234);
        assert_eq!(crate::timer_game_common::calendar_date_fract(), 0x56);
        assert_eq!(crate::timer_game_tick::tick_counter(), 0x78);
        // SAFETY: The process's one test reaches the globals; each read copies one.
        let loaded = unsafe {
            (
                AGE_CARGO_SKIP_COUNTER.get().read(),
                crate::tile_loop::cur_tileloop_tile_storage().read(),
                crate::disaster::disaster_delay_storage().read(),
                crate::company::cur_company_tick_index_storage().read(),
                crate::trees::trees_tick_ctr_storage().read(),
            )
        };
        assert_eq!(loaded, (9, 0x123, 0x45, 7, 0x0B));
        assert_eq!(GAME.copy().state, [0x0102_0304, 0x0506_0708]);
        assert_eq!(competitors().2, 0x200);

        let view = [&[0xFF, 0xFE][..], &[0x00, 0x10], &[0x02]].concat();
        let loaded = TestCodec::load_with(&services, &VIEW, &riff(&view));
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(loaded.unread, 1);
        // SAFETY: The process's one test reaches the global.
        let saved = unsafe { SAVED_SCROLLPOS.get().read() };
        assert_eq!((saved.x, saved.y), (-2, 0x10));
        assert_eq!(saved.zoom.to_underlying(), 2);
    }

    /// From `SLV_RIFF_TO_ARRAY` each chunk holds one row; a second row is corrupt with the
    /// same message for both chunks.
    #[test]
    fn second_row_is_too_many_date_entries() {
        let _restore = RustGlobals::take();
        let mut native = NativeGlobals::default();
        let addresses = native.addresses();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let services = services(&codec, &addresses);
        let header = [field(FILE_U16, b"date_fract"), vec![0]].concat();
        let loaded = TestCodec::load_with(
            &services,
            &DATE,
            &array(CH_TABLE, Some(&header), &[&[0, 1], &[0, 2]]),
        );
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Too many DATE entries");
        let header = [field(FILE_U8, b"zoom"), vec![0]].concat();
        let loaded = TestCodec::load_with(
            &services,
            &VIEW,
            &array(CH_TABLE, Some(&header), &[&[1], &[2]]),
        );
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Too many DATE entries");
    }

    /// `LoadCheck` reads only the previewed date: before `SLV_31` it is two bytes and gets
    /// the days before the original base year added, from `SLV_31` four bytes as they are.
    /// No other global changes.
    #[test]
    fn load_check_previews_the_date() {
        let _restore = RustGlobals::take();
        RustGlobals::fill();
        let mut native = NativeGlobals {
            current_date: 13,
            landscape: 17,
            starting_year: 18,
        };
        set_competitors(11, true, 12);
        GAME.store(Randomizer { state: [14, 15] });
        crate::timer_game_tick::set_tick_counter(16);
        let addresses = native.addresses();
        let mut codec = TestCodec::new(SaveLoadVersion(30));
        // The compat order's nulls at version 30, after the date.
        let rest = vec![0xEE; 37];
        for (version, date, expected) in [
            (30, vec![0x12, 0x34], 0x1234 + 701_265),
            (31, vec![0x00, 0x0B, 0x12, 0x34], 0x000B_1234),
        ] {
            codec.set_version(SaveLoadVersion(version));
            let before = RustGlobals::take();
            let services = services(&codec, &addresses);
            let loaded = TestCodec::load_check_with(
                &services,
                &DATE,
                &riff(&[date.as_slice(), &rest].concat()),
            );
            assert_eq!(loaded.status, Ok(()), "version {version}");
            assert_eq!(loaded.unread, 1, "version {version}");
            assert_eq!(native.current_date, expected, "version {version}");
            let after = RustGlobals::take();
            assert_eq!(before.state(), after.state(), "version {version}");
            // The values `fill` gave, from an independent list; the clock is unchanged.
            assert_eq!(
                after.state(),
                (
                    before.clock.to_vec(),
                    0x1111,
                    0x2222,
                    3,
                    4,
                    5,
                    b"id".to_vec(),
                    6,
                    (7, 8, 1),
                ),
                "version {version}"
            );
            assert_eq!(
                (
                    competitors(),
                    GAME.copy().state,
                    crate::timer_game_tick::tick_counter(),
                ),
                ((11, true, 12), [14, 15], 16),
                "version {version}"
            );
        }
    }

    /// At the current version the row's `id` is the session's savegame ID: a load leaves
    /// the file's bytes in the static, and a save writes the static's bytes in the row,
    /// before the three competitor fields.
    #[test]
    #[expect(
        unsafe_code,
        reason = "the test reads and restores the globals of one test's process"
    )]
    fn id_is_the_sessions_savegame_id() {
        let _restore = RustGlobals::take();
        let mut native = NativeGlobals::default();
        let addresses = native.addresses();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let services = services(&codec, &addresses);
        let header = [field(FILE_STRING, b"id"), vec![0]].concat();
        let row = [gamma(4), b"abcd".to_vec()].concat();
        let loaded =
            TestCodec::load_with(&services, &DATE, &array(CH_TABLE, Some(&header), &[&row]));
        assert_eq!(loaded.status, Ok(()));
        // SAFETY: The process's one test reaches the static.
        assert_eq!(unsafe { &*crate::session::savegame_id() }, b"abcd");

        // SAFETY: As above.
        unsafe { *crate::session::savegame_id() = b"0123456789".to_vec() };
        set_competitors(0x0506_0708, true, 0x0102_0304);
        let (status, bytes) = TestCodec::save_with(&services, &DATE);
        assert_eq!(status, Ok(()));
        let tail = [
            gamma(10),
            b"0123456789".to_vec(),
            vec![1, 2, 3, 4, 5, 6, 7, 8, 1],
            vec![0],
        ]
        .concat();
        assert_eq!(bytes[bytes.len() - tail.len()..], tail);
    }
}
