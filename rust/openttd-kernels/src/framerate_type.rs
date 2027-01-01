/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types and storage for recording game performance data (`framerate_type.h`, `framerate_gui.cpp`).
//!
//! `_pf_data` (`PF_DATA`) holds circular timing buffers for all elements except `PFE_VIDEO`,
//! serialised by the game-state mutex as in the original. `PFE_VIDEO` is measured on the main
//! thread during painting outside the game-state lock when the game thread is active, so its
//! [`PerformanceData`] lives in `VIDEO_PF_DATA` behind its own mutex and publishes immediately
//! on guard drop. `PFE_SOUND` is measured on the mixing thread and queued into `SOUND_PERF_LOCK`
//! until [`process_pending_performance_measurements`] drains it during `UpdateWindows`. Expected
//! rates live in `EXPECTED_RATE` (`AtomicU64`) so the mixer thread can update `PFE_SOUND`'s rate
//! without aliasing game-thread borrows.
//!
//! A guard ends on the thread that began it, so neither guard is `Send` or `Sync`.

use crate::company_type::CompanyID;
use crate::console_func::iconsole_print;
use crate::console_type::CC_ERROR;
use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::gfx_type::{MILLISECONDS_PER_TICK, TextColour};
use crate::services_assert::native_assert;
use crate::strings_func::get_string;
use crate::strings_type::{StringID, StringParameterData};
use std::io::Write;
use std::marker::PhantomData;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Type used to hold a performance timing measurement (`TimingMeasurement`).
pub type TimingMeasurement = u64;

/// Number of data points to keep in buffer for each performance measurement.
pub const NUM_FRAMERATE_POINTS: usize = 512;

/// Units a second is divided into in performance measurements.
pub const TIMESTAMP_PRECISION: TimingMeasurement = 1_000_000;

/// Duration value indicating the value is not valid and should be considered a gap in measurements.
pub const INVALID_DURATION: TimingMeasurement = u64::MAX;

/// `(double)value` of a [`TimingMeasurement`], preserving exact `framerate_gui.cpp` arithmetic.
#[expect(
    clippy::cast_precision_loss,
    reason = "matches implicit uint64_t-to-double conversion in PerformanceData (framerate_gui.cpp)"
)]
const fn timing_to_f64(value: TimingMeasurement) -> f64 {
    value as f64
}

/// Units a second is divided into, as `f64`.
const TIMESTAMP_PRECISION_F64: f64 = timing_to_f64(TIMESTAMP_PRECISION);

/// Number of [`PerformanceElement`] entries (`PFE_MAX`).
pub const PFE_MAX_COUNT: usize = PerformanceElement::PFE_MAX.index();

/// Elements of game performance that can be measured (`PerformanceElement`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PerformanceElement(u8);
crate::enum_type::impl_underlying!(PerformanceElement, u8; to_underlying);
impl PerformanceElement {
    /// First element.
    pub const PFE_FIRST: Self = Self(0);
    /// Speed of gameloop processing.
    pub const PFE_GAMELOOP: Self = Self(0);
    /// Time spent processing cargo movement.
    pub const PFE_GL_ECONOMY: Self = Self(1);
    /// Time spent processing trains.
    pub const PFE_GL_TRAINS: Self = Self(2);
    /// Time spent processing road vehicles.
    pub const PFE_GL_ROADVEHS: Self = Self(3);
    /// Time spent processing ships.
    pub const PFE_GL_SHIPS: Self = Self(4);
    /// Time spent processing aircraft.
    pub const PFE_GL_AIRCRAFT: Self = Self(5);
    /// Time spent processing other world features.
    pub const PFE_GL_LANDSCAPE: Self = Self(6);
    /// Time spent waiting for link graph background jobs.
    pub const PFE_GL_LINKGRAPH: Self = Self(7);
    /// Speed of drawing world and GUI.
    pub const PFE_DRAWING: Self = Self(8);
    /// Time spent drawing world viewports in GUI.
    pub const PFE_DRAWWORLD: Self = Self(9);
    /// Speed of painting drawn video buffer.
    pub const PFE_VIDEO: Self = Self(10);
    /// Speed of mixing audio samples.
    pub const PFE_SOUND: Self = Self(11);
    /// Sum of all GS/AI scripts.
    pub const PFE_ALLSCRIPTS: Self = Self(12);
    /// Game script execution.
    pub const PFE_GAMESCRIPT: Self = Self(13);
    /// AI execution for player slot 1.
    pub const PFE_AI0: Self = Self(14);
    /// AI execution for player slot 2.
    pub const PFE_AI1: Self = Self(15);
    /// AI execution for player slot 3.
    pub const PFE_AI2: Self = Self(16);
    /// AI execution for player slot 4.
    pub const PFE_AI3: Self = Self(17);
    /// AI execution for player slot 5.
    pub const PFE_AI4: Self = Self(18);
    /// AI execution for player slot 6.
    pub const PFE_AI5: Self = Self(19);
    /// AI execution for player slot 7.
    pub const PFE_AI6: Self = Self(20);
    /// AI execution for player slot 8.
    pub const PFE_AI7: Self = Self(21);
    /// AI execution for player slot 9.
    pub const PFE_AI8: Self = Self(22);
    /// AI execution for player slot 10.
    pub const PFE_AI9: Self = Self(23);
    /// AI execution for player slot 11.
    pub const PFE_AI10: Self = Self(24);
    /// AI execution for player slot 12.
    pub const PFE_AI11: Self = Self(25);
    /// AI execution for player slot 13.
    pub const PFE_AI12: Self = Self(26);
    /// AI execution for player slot 14.
    pub const PFE_AI13: Self = Self(27);
    /// AI execution for player slot 15.
    pub const PFE_AI14: Self = Self(28);
    /// End of enum, must be last.
    pub const PFE_MAX: Self = Self(29);

    /// Construct a [`PerformanceElement`] from its underlying `u8`.
    #[must_use]
    pub const fn from_underlying(value: u8) -> Self {
        Self(value)
    }

    /// `(PerformanceElement)(PFE_AI0 + company)`: the element of a company's AI.
    #[must_use]
    pub(crate) const fn ai(company: CompanyID) -> Self {
        Self(Self::PFE_AI0.0.wrapping_add(company.base()))
    }

    /// Array index of this element.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Order in which performance elements are displayed in `FramerateWindow`.
pub const DISPLAY_ORDER_PFE: [PerformanceElement; PFE_MAX_COUNT] = [
    PerformanceElement::PFE_GAMELOOP,
    PerformanceElement::PFE_GL_ECONOMY,
    PerformanceElement::PFE_GL_TRAINS,
    PerformanceElement::PFE_GL_ROADVEHS,
    PerformanceElement::PFE_GL_SHIPS,
    PerformanceElement::PFE_GL_AIRCRAFT,
    PerformanceElement::PFE_GL_LANDSCAPE,
    PerformanceElement::PFE_ALLSCRIPTS,
    PerformanceElement::PFE_GAMESCRIPT,
    PerformanceElement::PFE_AI0,
    PerformanceElement::PFE_AI1,
    PerformanceElement::PFE_AI2,
    PerformanceElement::PFE_AI3,
    PerformanceElement::PFE_AI4,
    PerformanceElement::PFE_AI5,
    PerformanceElement::PFE_AI6,
    PerformanceElement::PFE_AI7,
    PerformanceElement::PFE_AI8,
    PerformanceElement::PFE_AI9,
    PerformanceElement::PFE_AI10,
    PerformanceElement::PFE_AI11,
    PerformanceElement::PFE_AI12,
    PerformanceElement::PFE_AI13,
    PerformanceElement::PFE_AI14,
    PerformanceElement::PFE_GL_LINKGRAPH,
    PerformanceElement::PFE_DRAWING,
    PerformanceElement::PFE_DRAWWORLD,
    PerformanceElement::PFE_VIDEO,
    PerformanceElement::PFE_SOUND,
];

/// Circular buffer of recorded timings for one [`PerformanceElement`] (`PerformanceData`).
#[derive(Clone, Debug)]
struct PerformanceData {
    /// Time spent processing each cycle of the performance element, circular buffer.
    durations: [TimingMeasurement; NUM_FRAMERATE_POINTS],
    /// Start time of each cycle of the performance element, circular buffer.
    timestamps: [TimingMeasurement; NUM_FRAMERATE_POINTS],
    /// Next index to write to in `durations` and `timestamps`.
    next_index: i32,
    /// Last index written to in `durations` and `timestamps`.
    prev_index: i32,
    /// Number of data points recorded, clamped to `NUM_FRAMERATE_POINTS` on `Add`/`BeginAccumulate`.
    num_valid: i32,
    /// Current accumulated duration.
    acc_duration: TimingMeasurement,
    /// Start time for current accumulation cycle.
    acc_timestamp: TimingMeasurement,
}

impl PerformanceData {
    /// Create a zero-initialized [`PerformanceData`].
    const fn new() -> Self {
        Self {
            durations: [0; NUM_FRAMERATE_POINTS],
            timestamps: [0; NUM_FRAMERATE_POINTS],
            next_index: 0,
            prev_index: 0,
            num_valid: 0,
            acc_duration: 0,
            acc_timestamp: 0,
        }
    }

    /// Number of data points recorded.
    #[must_use]
    const fn num_valid(&self) -> i32 {
        self.num_valid
    }

    /// Collect a complete measurement, given start and ending times for a processing block.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "next_index is in 0..NUM_FRAMERATE_POINTS (512)"
    )]
    fn add(&mut self, start_time: TimingMeasurement, end_time: TimingMeasurement) {
        let idx = self.next_index as usize;
        self.durations[idx] = end_time.wrapping_sub(start_time);
        self.timestamps[idx] = start_time;
        self.prev_index = self.next_index;
        self.next_index += 1;
        if self.next_index >= NUM_FRAMERATE_POINTS as i32 {
            self.next_index = 0;
        }
        self.num_valid = (NUM_FRAMERATE_POINTS as i32).min(self.num_valid + 1);
    }

    /// Begin an accumulation of multiple measurements into a single value, from a given start time.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "next_index is in 0..NUM_FRAMERATE_POINTS (512)"
    )]
    fn begin_accumulate(&mut self, start_time: TimingMeasurement) {
        let idx = self.next_index as usize;
        self.timestamps[idx] = self.acc_timestamp;
        self.durations[idx] = self.acc_duration;
        self.prev_index = self.next_index;
        self.next_index += 1;
        if self.next_index >= NUM_FRAMERATE_POINTS as i32 {
            self.next_index = 0;
        }
        self.num_valid = (NUM_FRAMERATE_POINTS as i32).min(self.num_valid + 1);

        self.acc_duration = 0;
        self.acc_timestamp = start_time;
    }

    /// Accumulate a period onto the current measurement.
    fn add_accumulate(&mut self, duration: TimingMeasurement) {
        self.acc_duration = self.acc_duration.wrapping_add(duration);
    }

    /// Indicate a pause/expected discontinuity in processing the element.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "prev_index and next_index are in 0..NUM_FRAMERATE_POINTS (512)"
    )]
    fn add_pause(&mut self, start_time: TimingMeasurement) {
        if self.durations[self.prev_index as usize] != INVALID_DURATION {
            let idx = self.next_index as usize;
            self.timestamps[idx] = start_time;
            self.durations[idx] = INVALID_DURATION;
            self.prev_index = self.next_index;
            self.next_index += 1;
            if self.next_index >= NUM_FRAMERATE_POINTS as i32 {
                self.next_index = 0;
            }
            self.num_valid += 1;
        }
    }

    /// Reset element as inactive.
    fn set_inactive(&mut self) {
        self.num_valid = 0;
        self.next_index = 0;
        self.prev_index = 0;
    }

    /// Get average cycle processing time over a number of data points (`GetAverageDurationMilliseconds`).
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "matches int circular indexing in framerate_gui.cpp"
    )]
    #[must_use]
    pub fn get_average_duration_milliseconds(&self, mut count: i32) -> f64 {
        count = count.min(self.num_valid);

        let mut first_point = self.prev_index - count;
        if first_point < 0 {
            first_point += NUM_FRAMERATE_POINTS as i32;
        }

        // Sum durations, skipping invalid points
        let mut sumtime = 0.0_f64;
        let mut i = first_point;
        while i < first_point + count {
            let d = self.durations[(i % NUM_FRAMERATE_POINTS as i32) as usize];
            if d == INVALID_DURATION {
                // Don't count the invalid durations
                count -= 1;
            } else {
                sumtime += timing_to_f64(d);
            }
            i += 1;
        }

        if count == 0 {
            return 0.0; // avoid div by zero
        }
        sumtime * 1000.0 / f64::from(count) / TIMESTAMP_PRECISION_F64
    }

    /// Get current rate of a performance element, based on approximately the past one second of data (`GetRate`).
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "matches int circular indexing in framerate_gui.cpp"
    )]
    #[must_use]
    pub fn get_rate(&self) -> f64 {
        // Start at last recorded point, end at latest when reaching the earliest recorded point
        let mut point = self.prev_index;
        let mut last_point = self.next_index - self.num_valid;
        if last_point < 0 {
            last_point += NUM_FRAMERATE_POINTS as i32;
        }

        // Number of data points collected
        let mut count = 0_i32;
        // Time of previous data point
        let mut last = self.timestamps[point as usize];
        // Total duration covered by collected points
        let mut total: TimingMeasurement = 0;

        // We have nothing to compare the first point against
        point -= 1;
        if point < 0 {
            point = NUM_FRAMERATE_POINTS as i32 - 1;
        }

        while point != last_point {
            // Only record valid data points, but pretend the gaps in measurements aren't there
            if self.durations[point as usize] != INVALID_DURATION {
                total = total.wrapping_add(last.wrapping_sub(self.timestamps[point as usize]));
                count += 1;
            }
            last = self.timestamps[point as usize];
            if total >= TIMESTAMP_PRECISION {
                break; // end after 1 second has been collected
            }
            point -= 1;
            if point < 0 {
                point = NUM_FRAMERATE_POINTS as i32 - 1;
            }
        }

        if total == 0 || count == 0 {
            return 0.0;
        }
        f64::from(count) * TIMESTAMP_PRECISION_F64 / timing_to_f64(total)
    }
}

/// Game loop rate, cycles per second (`GL_RATE`).
const GL_RATE: f64 = 1000.0 / MILLISECONDS_PER_TICK as f64;

/// Initial expected rates (cycles per second) per [`PerformanceElement`].
const INITIAL_EXPECTED_RATES: [f64; PFE_MAX_COUNT] = [
    GL_RATE,                   // PFE_GAMELOOP
    1.0,                       // PFE_GL_ECONOMY
    1.0,                       // PFE_GL_TRAINS
    1.0,                       // PFE_GL_ROADVEHS
    1.0,                       // PFE_GL_SHIPS
    1.0,                       // PFE_GL_AIRCRAFT
    1.0,                       // PFE_GL_LANDSCAPE
    1.0,                       // PFE_GL_LINKGRAPH
    1000.0 / 30.0,             // PFE_DRAWING
    1.0,                       // PFE_DRAWWORLD
    60.0,                      // PFE_VIDEO
    1000.0 * 8192.0 / 44100.0, // PFE_SOUND
    1.0,                       // PFE_ALLSCRIPTS
    1.0,                       // PFE_GAMESCRIPT
    1.0,                       // PFE_AI0
    1.0,                       // PFE_AI1
    1.0,                       // PFE_AI2
    1.0,                       // PFE_AI3
    1.0,                       // PFE_AI4
    1.0,                       // PFE_AI5
    1.0,                       // PFE_AI6
    1.0,                       // PFE_AI7
    1.0,                       // PFE_AI8
    1.0,                       // PFE_AI9
    1.0,                       // PFE_AI10
    1.0,                       // PFE_AI11
    1.0,                       // PFE_AI12
    1.0,                       // PFE_AI13
    1.0,                       // PFE_AI14
];

/// Expected cycles per second for every element, stored atomically (`f64::to_bits`) so the mixer
/// thread can update `PFE_SOUND` without aliasing game-thread borrows.
static EXPECTED_RATE: [AtomicU64; PFE_MAX_COUNT] = {
    let mut rates = [const { AtomicU64::new(0) }; PFE_MAX_COUNT];
    let mut i = 0;
    while i < PFE_MAX_COUNT {
        rates[i] = AtomicU64::new(INITIAL_EXPECTED_RATES[i].to_bits());
        i += 1;
    }
    rates
};

/// Storage for all performance elements except `PFE_VIDEO`, serialised by the game-state mutex.
static PF_DATA: GameState<[PerformanceData; PFE_MAX_COUNT]> =
    GameState::new([const { PerformanceData::new() }; PFE_MAX_COUNT]);

/// Synchronized storage for `PFE_VIDEO`, measured on the main thread outside the game-state lock
/// and published immediately on guard drop.
static VIDEO_PF_DATA: Mutex<PerformanceData> = Mutex::new(PerformanceData::new());

/// Deferred queue for `PFE_SOUND` measurements from the mixer thread.
static SOUND_PERF_LOCK: Mutex<Vec<TimingMeasurement>> = Mutex::new(Vec::new());

/// Flag set when `SOUND_PERF_LOCK` holds measurements waiting for `UpdateWindows`.
static SOUND_PERF_PENDING: AtomicBool = AtomicBool::new(false);

/// Borrow the [`PerformanceData`] of `elem` for reading.
#[expect(
    unsafe_code,
    reason = "borrows the serialised PF_DATA slot for the duration of the closure"
)]
fn with_performance_data<R>(elem: PerformanceElement, f: impl FnOnce(&PerformanceData) -> R) -> R {
    if elem == PerformanceElement::PFE_VIDEO {
        let guard = VIDEO_PF_DATA
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&guard)
    } else {
        // SAFETY: The module's contract: game-state mutex serialises non-video slots, and the
        // borrow ends with `f`.
        f(unsafe { &(&*PF_DATA.get())[elem.index()] })
    }
}

/// Borrow the [`PerformanceData`] of `elem` for mutation.
#[expect(
    unsafe_code,
    reason = "mutably borrows the serialised PF_DATA slot for the duration of the closure"
)]
fn with_performance_data_mut<R>(
    elem: PerformanceElement,
    f: impl FnOnce(&mut PerformanceData) -> R,
) -> R {
    if elem == PerformanceElement::PFE_VIDEO {
        let mut guard = VIDEO_PF_DATA
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut guard)
    } else {
        // SAFETY: The module's contract: game-state mutex serialises non-video slots, and the
        // borrow ends with `f`.
        f(unsafe { &mut (&mut *PF_DATA.get())[elem.index()] })
    }
}

/// Expected number of cycles per second for `elem`.
#[must_use]
pub fn expected_rate(elem: PerformanceElement) -> f64 {
    f64::from_bits(EXPECTED_RATE[elem.index()].load(Ordering::Relaxed))
}

/// Current rate of `elem` in cycles per second.
#[must_use]
pub fn get_rate(elem: PerformanceElement) -> f64 {
    with_performance_data(elem, PerformanceData::get_rate)
}

/// Average processing duration of `elem` over `count` points, in milliseconds.
#[must_use]
pub fn get_average_duration_milliseconds(elem: PerformanceElement, count: i32) -> f64 {
    with_performance_data(elem, |pf| pf.get_average_duration_milliseconds(count))
}

/// Number of valid data points recorded for `elem`.
#[must_use]
pub fn num_valid(elem: PerformanceElement) -> i32 {
    with_performance_data(elem, PerformanceData::num_valid)
}

/// Scale and interpolate a value from a source range into a destination range (`Scinterlate`).
#[must_use]
pub const fn scinterlate(
    dst_min: i64,
    dst_max: i64,
    src_min: i64,
    src_max: i64,
    value: i64,
) -> i64 {
    let dst_diff = dst_max.wrapping_sub(dst_min);
    let src_diff = src_max.wrapping_sub(src_min);
    value
        .wrapping_sub(src_min)
        .wrapping_mul(dst_diff)
        .wrapping_div(src_diff)
        .wrapping_add(dst_min)
}

/// Select horizontal scale (half-second units) from the period covered by 60 points.
fn select_horizontal_scale(
    element: PerformanceElement,
    mut range: TimingMeasurement,
    current: i32,
) -> i32 {
    // Determine horizontal scale based on period covered by 60 points
    // (slightly less than 2 seconds at full game speed)
    const HSCALES: [(TimingMeasurement, i32); 5] = [
        (TIMESTAMP_PRECISION * 120, 60),
        (TIMESTAMP_PRECISION * 10, 20),
        (TIMESTAMP_PRECISION * 5, 10),
        (TIMESTAMP_PRECISION * 3, 4),
        (TIMESTAMP_PRECISION, 2),
    ];

    // 60 Hz graphical drawing results in a value of approximately TIMESTAMP_PRECISION,
    // this lands exactly on the scale = 2 vs scale = 4 boundary.
    // To avoid excessive switching of the horizontal scale, bias these performance
    // categories away from this scale boundary.
    if element == PerformanceElement::PFE_DRAWING || element == PerformanceElement::PFE_DRAWWORLD {
        range = range.wrapping_add(range / 2);
    }

    let mut scale = current;
    for &(threshold, candidate) in &HSCALES {
        if range < threshold {
            scale = candidate;
        }
    }
    scale
}

/// Select vertical scale (`TIMESTAMP_PRECISION` units) from the peak value.
#[expect(
    clippy::cast_possible_truncation,
    reason = "all vscales entries (<= 100_000_000) fit in i32"
)]
fn select_vertical_scale(range: TimingMeasurement, current: i32) -> i32 {
    // Determine vertical scale based on peak value (within the horizontal scale + a bit)
    const VSCALES: [TimingMeasurement; 9] = [
        TIMESTAMP_PRECISION * 100,
        TIMESTAMP_PRECISION * 10,
        TIMESTAMP_PRECISION * 5,
        TIMESTAMP_PRECISION,
        TIMESTAMP_PRECISION / 2,
        TIMESTAMP_PRECISION / 5,
        TIMESTAMP_PRECISION / 10,
        TIMESTAMP_PRECISION / 50,
        TIMESTAMP_PRECISION / 200,
    ];
    let mut scale = current;
    for &sc in &VSCALES {
        if range < sc {
            scale = sc as i32;
        }
    }
    scale
}

/// Compute `(horizontal_scale, vertical_scale)` for `FrametimeGraphWindow::UpdateScale`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "NUM_FRAMERATE_POINTS (512) and horizontal_scale (> 0) fit cleanly"
)]
#[must_use]
pub fn compute_graph_scale(elem: PerformanceElement, current_vertical_scale: i32) -> (i32, i32) {
    with_performance_data(elem, |pf| {
        let mut point = pf.prev_index;
        let mut lastts = pf.timestamps[point as usize];
        let mut time_sum: TimingMeasurement = 0;
        let mut peak_value: TimingMeasurement = 0;
        let mut count = 0_i32;

        // Sensible default for when too few measurements are available
        let mut hscale = 4_i32;

        for _ in 1..pf.num_valid {
            point -= 1;
            if point < 0 {
                point = NUM_FRAMERATE_POINTS as i32 - 1;
            }

            let value = pf.durations[point as usize];
            if value == INVALID_DURATION {
                // Skip gaps in data by pretending time is continuous across them
                lastts = pf.timestamps[point as usize];
                continue;
            }
            if value > peak_value {
                peak_value = value;
            }
            count += 1;

            // Accumulate period of time covered by data
            time_sum = time_sum.wrapping_add(lastts.wrapping_sub(pf.timestamps[point as usize]));
            lastts = pf.timestamps[point as usize];

            // Enough data to select a range and get decent data density
            if count == 60 {
                hscale = select_horizontal_scale(elem, time_sum, hscale);
            }

            // End when enough points have been collected and the horizontal scale has been exceeded
            if count >= 60
                && time_sum >= (hscale + 2) as TimingMeasurement * TIMESTAMP_PRECISION / 2
            {
                break;
            }
        }

        let vscale = select_vertical_scale(peak_value, current_vertical_scale);
        (hscale, vscale)
    })
}

/// Axis endpoints and scales needed to sample a performance ring buffer into polyline vertices.
#[derive(Clone, Copy, Debug)]
pub struct GraphSampleParams {
    /// Left pixel of the graph plot area.
    pub x_zero: i32,
    /// Right pixel of the graph plot area.
    pub x_max: i32,
    /// Bottom pixel (zero duration) of the graph plot area.
    pub y_zero: i32,
    /// Top pixel (maximum duration) of the graph plot area.
    pub y_max: i32,
    /// Current vertical scale in `TIMESTAMP_PRECISION` units.
    pub vertical_scale: i32,
    /// Horizontal time span represented across `x_zero..=x_max`.
    pub draw_horz_scale: TimingMeasurement,
    /// Vertical duration span represented across `y_zero..=y_max`.
    pub draw_vert_scale: TimingMeasurement,
}

/// Polyline and peak statistics collected from `_pf_data` before drawing.
#[derive(Clone, Copy, Debug)]
pub struct GraphPoints {
    /// Number of valid vertices written to the caller's polyline buffer.
    pub num_points: usize,
    /// Number of graphed data points included in `value_sum`.
    pub points_drawn: i32,
    /// Maximum graphed duration.
    pub peak_value: TimingMeasurement,
    /// Screen position of `peak_value`.
    pub peak_point: Point,
    /// Sum of graphed durations.
    pub value_sum: TimingMeasurement,
}

/// Collect polyline vertices and peak statistics for `FrametimeGraphWindow::DrawWidget`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "matches integer circular indexing and Scinterlate<int64_t> casts in framerate_gui.cpp"
)]
pub fn collect_graph_points(
    elem: PerformanceElement,
    params: &GraphSampleParams,
    points: &mut [Point; NUM_FRAMERATE_POINTS],
) -> GraphPoints {
    with_performance_data(elem, |pf| {
        let mut point = pf.prev_index;

        // Position of last rendered data point
        let mut lastpoint = Point {
            x: params.x_max,
            y: scinterlate(
                i64::from(params.y_zero),
                i64::from(params.y_max),
                0,
                i64::from(params.vertical_scale),
                pf.durations[point as usize].cast_signed(),
            ) as i32,
        };
        points[0] = lastpoint;
        let mut num_points = 1_usize;

        // Timestamp of last rendered data point
        let mut lastts = pf.timestamps[point as usize];

        let mut peak_value: TimingMeasurement = 0;
        let mut peak_point = Point { x: 0, y: 0 };
        let mut value_sum: TimingMeasurement = 0;
        let mut time_sum: TimingMeasurement = 0;
        let mut points_drawn = 0_i32;

        for _ in 1..NUM_FRAMERATE_POINTS {
            point -= 1;
            if point < 0 {
                point = NUM_FRAMERATE_POINTS as i32 - 1;
            }

            let value = pf.durations[point as usize];
            if value == INVALID_DURATION {
                // Skip gaps in measurements, pretend the data points on each side are continuous
                lastts = pf.timestamps[point as usize];
                continue;
            }

            // Use total time period covered for value along horizontal axis
            time_sum = time_sum.wrapping_add(lastts.wrapping_sub(pf.timestamps[point as usize]));
            lastts = pf.timestamps[point as usize];
            // Stop if past the width of the graph
            if time_sum > params.draw_horz_scale {
                break;
            }

            // Draw line from previous point to new point
            let newpoint = Point {
                x: scinterlate(
                    i64::from(params.x_zero),
                    i64::from(params.x_max),
                    0,
                    params.draw_horz_scale.cast_signed(),
                    params.draw_horz_scale.wrapping_sub(time_sum).cast_signed(),
                ) as i32,
                y: scinterlate(
                    i64::from(params.y_zero),
                    i64::from(params.y_max),
                    0,
                    params.draw_vert_scale.cast_signed(),
                    value.cast_signed(),
                ) as i32,
            };
            if newpoint.x > lastpoint.x {
                continue; // don't draw backwards
            }
            points[num_points] = newpoint;
            num_points += 1;
            lastpoint = newpoint;

            // Record peak and average value across graphed data
            value_sum = value_sum.wrapping_add(value);
            points_drawn += 1;
            if value > peak_value {
                peak_value = value;
                peak_point = newpoint;
            }
        }

        GraphPoints {
            num_points,
            points_drawn,
            peak_value,
            peak_point,
            value_sum,
        }
    })
}

/// Return a timestamp with [`TIMESTAMP_PRECISION`] ticks per second precision (`GetPerformanceTimer`).
///
/// On Unix this calls `clock_gettime(CLOCK_REALTIME)` to match libstdc++'s `high_resolution_clock`
/// alias for `system_clock` and to be intercepted identically by the controlled-clock harness.
#[cfg(unix)]
#[expect(
    unsafe_code,
    clippy::cast_sign_loss,
    reason = "reads the system realtime clock matching libstdc++ high_resolution_clock"
)]
fn get_performance_timer() -> TimingMeasurement {
    /// Widen `time_t` / `c_long` across 32-bit and 64-bit Unix targets.
    fn wide(count: impl Into<i64>) -> i64 {
        count.into()
    }
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: The call writes only to the live local `now`.
    unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &raw mut now) };
    (wide(now.tv_sec) as u64)
        .wrapping_mul(TIMESTAMP_PRECISION)
        .wrapping_add((wide(now.tv_nsec) / 1_000) as u64)
}

/// Return a timestamp with [`TIMESTAMP_PRECISION`] ticks per second precision (`GetPerformanceTimer`).
///
/// On Windows this reads `QueryPerformanceCounter`, matching MSVC's `high_resolution_clock`.
#[cfg(windows)]
#[expect(
    unsafe_code,
    clippy::cast_sign_loss,
    reason = "reads the system performance counter matching MSVC high_resolution_clock"
)]
fn get_performance_timer() -> TimingMeasurement {
    use windows_sys::Win32::System::Performance::{
        QueryPerformanceCounter, QueryPerformanceFrequency,
    };
    let (mut frequency, mut counter) = (0, 0);
    // SAFETY: Each call writes only to its live local.
    unsafe {
        QueryPerformanceFrequency(&raw mut frequency);
        QueryPerformanceCounter(&raw mut counter);
    }
    let whole = (counter / frequency) * 1_000_000;
    (whole + (counter % frequency) * 1_000_000 / frequency) as u64
}

/// Mark `elem` inactive without firing a separate test effect (for internal callers).
fn set_inactive_inner(elem: PerformanceElement) {
    with_performance_data_mut(elem, PerformanceData::set_inactive);
}

/// RAII class for measuring simple elements of performance (`PerformanceMeasurer`).
/// Construct an object with the appropriate element parameter when processing begins,
/// time is automatically taken when the object goes out of scope again.
///
/// Call [`PerformanceMeasurer::paused`] at the start of a frame if the processing of this element
/// is paused.
#[must_use]
pub(crate) struct PerformanceMeasurer {
    elem: PerformanceElement,
    start_time: TimingMeasurement,
    thread: PhantomData<*const ()>,
}

impl PerformanceMeasurer {
    /// Begin a cycle of a measured element.
    pub(crate) fn new(elem: PerformanceElement) -> Self {
        native_assert!(elem.index() < PFE_MAX_COUNT);
        #[cfg(test)]
        testing::record(testing::Effect::MeasurerBegin(elem));
        Self {
            elem,
            start_time: get_performance_timer(),
            thread: PhantomData,
        }
    }

    /// Set the rate of expected cycles per second of a performance element.
    pub(crate) fn set_expected_rate(&mut self, rate: f64) {
        #[cfg(test)]
        testing::record(testing::Effect::MeasurerSetExpectedRate(self.elem, rate));
        EXPECTED_RATE[self.elem.index()].store(rate.to_bits(), Ordering::Relaxed);
    }

    /// Mark a performance element as not currently in use.
    pub(crate) fn set_inactive(elem: PerformanceElement) {
        #[cfg(test)]
        testing::record(testing::Effect::MeasurerSetInactive(elem));
        set_inactive_inner(elem);
    }

    /// Indicate that a cycle of "pause" where no processing occurs.
    pub(crate) fn paused(elem: PerformanceElement) {
        #[cfg(test)]
        testing::record(testing::Effect::MeasurerPaused(elem));
        set_inactive_inner(elem);
        let now = get_performance_timer();
        with_performance_data_mut(elem, |pf| pf.add_pause(now));
    }
}

impl Drop for PerformanceMeasurer {
    /// Finish a cycle of a measured element and store the measurement taken.
    #[expect(
        unsafe_code,
        reason = "reads non-video script num_valid slots under the game-state mutex"
    )]
    fn drop(&mut self) {
        #[cfg(test)]
        testing::record(testing::Effect::MeasurerEnd(self.elem));
        if self.elem == PerformanceElement::PFE_ALLSCRIPTS {
            // Hack to not record scripts total when no scripts are active
            // SAFETY: The module's contract: game-state mutex serialises script slots, and the
            // borrow ends at this block.
            let any_active = unsafe {
                let all = &*PF_DATA.get();
                let mut active = all[PerformanceElement::PFE_GAMESCRIPT.index()].num_valid > 0;
                for pf in &all[PerformanceElement::PFE_AI0.index()..PFE_MAX_COUNT] {
                    active |= pf.num_valid > 0;
                }
                active
            };
            if !any_active {
                set_inactive_inner(PerformanceElement::PFE_ALLSCRIPTS);
                return;
            }
        }
        if self.elem == PerformanceElement::PFE_SOUND {
            // PFE_SOUND measurements are made from the mixer thread.
            // `_pf_data` cannot be concurrently accessed from the mixer thread
            // and the main thread, so store the measurement results in a
            // mutex-protected queue which is drained by the main thread.
            // See: `process_pending_performance_measurements()`
            let end = get_performance_timer();
            let mut queue = SOUND_PERF_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if queue.len() >= NUM_FRAMERATE_POINTS * 2 {
                return;
            }
            queue.push(self.start_time);
            queue.push(end);
            SOUND_PERF_PENDING.store(true, Ordering::Release);
            return;
        }
        let end = get_performance_timer();
        with_performance_data_mut(self.elem, |pf| pf.add(self.start_time, end));
    }
}

/// RAII class for measuring multi-step elements of performance (`PerformanceAccumulator`).
/// At the beginning of a frame, call [`PerformanceAccumulator::reset`] on the element, then
/// construct an object in the scope where each processing cycle happens. The measurements are
/// summed between resets.
#[must_use]
pub(crate) struct PerformanceAccumulator {
    elem: PerformanceElement,
    start_time: TimingMeasurement,
    thread: PhantomData<*const ()>,
}

impl PerformanceAccumulator {
    /// Begin measuring one block of the accumulating value.
    pub(crate) fn new(elem: PerformanceElement) -> Self {
        native_assert!(elem.index() < PFE_MAX_COUNT);
        #[cfg(test)]
        testing::record(testing::Effect::AccumulatorBegin(elem));
        Self {
            elem,
            start_time: get_performance_timer(),
            thread: PhantomData,
        }
    }

    /// Store the previous accumulator value and reset for a new cycle of accumulating
    /// measurements. This function must be called once per frame, otherwise measurements
    /// are not collected.
    pub(crate) fn reset(elem: PerformanceElement) {
        #[cfg(test)]
        testing::record(testing::Effect::AccumulatorReset(elem));
        let now = get_performance_timer();
        with_performance_data_mut(elem, |pf| pf.begin_accumulate(now));
    }
}

impl Drop for PerformanceAccumulator {
    /// Finish and add one block of the accumulating value.
    fn drop(&mut self) {
        #[cfg(test)]
        testing::record(testing::Effect::AccumulatorEnd(self.elem));
        let duration = get_performance_timer().wrapping_sub(self.start_time);
        with_performance_data_mut(self.elem, |pf| pf.add_accumulate(duration));
    }
}

/// `GetAIName`: pass the name of the AI running in company slot `ai_index` (or `&[]` if none) to `f`.
#[expect(
    unsafe_code,
    reason = "reads the live AI Info name under the game-state mutex"
)]
fn with_ai_name<R>(ai_index: u8, f: impl FnOnce(&[u8]) -> R) -> R {
    let company = CompanyID::from_base(ai_index);
    if !crate::company_base::is_valid_ai_id(crate::services_assert::shared(), company) {
        return f(&[]);
    }
    let info = crate::ai::get_info(company);
    // SAFETY: Valid AI companies hold a live `Info` in `ai::CORE`; the borrow ends with `f`.
    f(unsafe { (*info).get_name() })
}

/// Format `string` with `(ai_index + 1, GetAIName(ai_index))`, ending the borrow before returning.
#[must_use]
pub fn format_ai_element_string(string: StringID, ai_index: u8) -> Vec<u8> {
    with_ai_name(ai_index, |name| {
        get_string(
            string,
            [
                StringParameterData::Integer(u64::from(ai_index) + 1),
                StringParameterData::String(name),
            ],
        )
    })
}

/// Allocated memory of a script or sound performance element, for `FramerateWindow`.
#[must_use]
pub fn get_element_allocated_memory(elem: PerformanceElement) -> Option<usize> {
    if elem == PerformanceElement::PFE_GAMESCRIPT {
        let host = crate::game::instance();
        Some(crate::script_instance::get_allocated_memory(
            crate::script_instance::services(),
            host,
        ))
    } else if elem.to_underlying() >= PerformanceElement::PFE_AI0.to_underlying() {
        let company = CompanyID::from_base(
            elem.to_underlying() - PerformanceElement::PFE_AI0.to_underlying(),
        );
        let host = crate::ai::instance(company);
        Some(crate::script_instance::get_allocated_memory(
            crate::script_instance::services(),
            host,
        ))
    } else if elem == PerformanceElement::PFE_SOUND {
        Some(crate::newgrf_sound::get_sound_pool_allocated_memory())
    } else {
        None
    }
}

/// Console labels for `PFE_GAMELOOP..PFE_AI0` (`MEASUREMENT_NAMES`).
const MEASUREMENT_NAMES: [&str; 14] = [
    "Game loop",
    "  GL station ticks",
    "  GL train ticks",
    "  GL road vehicle ticks",
    "  GL ship ticks",
    "  GL aircraft ticks",
    "  GL landscape ticks",
    "  GL link graph delays",
    "Drawing",
    "  Viewport drawing",
    "Video output",
    "Sound mixing",
    "AI/GS scripts total",
    "Game script",
];

/// `ConPrintFramerate`: print performance statistics to game console.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "NUM_FRAMERATE_POINTS (512) fits in i32"
)]
pub(crate) fn con_print_framerate() {
    let count1 = (NUM_FRAMERATE_POINTS / 8) as i32;
    let count2 = (NUM_FRAMERATE_POINTS / 4) as i32;
    let count3 = NUM_FRAMERATE_POINTS as i32;

    let header = format!("Based on num. data points: {count1} {count2} {count3}");
    iconsole_print(TextColour::TC_SILVER, header.as_bytes());

    let mut printed_anything = false;

    for e in [
        PerformanceElement::PFE_GAMELOOP,
        PerformanceElement::PFE_DRAWING,
        PerformanceElement::PFE_VIDEO,
    ] {
        let sample = with_performance_data(e, |pf| {
            (pf.num_valid != 0).then(|| (pf.get_rate(), expected_rate(e)))
        });
        let Some((rate, expected)) = sample else {
            continue;
        };
        let line = format!(
            "{} rate: {rate:.2}fps  (expected: {expected:.2}fps)",
            MEASUREMENT_NAMES[e.index()]
        );
        iconsole_print(TextColour::TC_GREEN, line.as_bytes());
        printed_anything = true;
    }

    for raw in 0..PerformanceElement::PFE_MAX.to_underlying() {
        let e = PerformanceElement::from_underlying(raw);
        let sample = with_performance_data(e, |pf| {
            (pf.num_valid != 0).then(|| {
                (
                    pf.get_average_duration_milliseconds(count1),
                    pf.get_average_duration_milliseconds(count2),
                    pf.get_average_duration_milliseconds(count3),
                )
            })
        });
        let Some((t1, t2, t3)) = sample else {
            continue;
        };
        let mut line = Vec::new();
        if raw < PerformanceElement::PFE_AI0.to_underlying() {
            let _ = write!(
                line,
                "{} times: {t1:.2}ms  {t2:.2}ms  {t3:.2}ms",
                MEASUREMENT_NAMES[e.index()]
            );
        } else {
            let ai_idx = raw - PerformanceElement::PFE_AI0.to_underlying();
            let _ = write!(line, "AI {} ", u32::from(ai_idx) + 1);
            with_ai_name(ai_idx, |name| line.extend_from_slice(name));
            let _ = write!(line, " times: {t1:.2}ms  {t2:.2}ms  {t3:.2}ms");
        }
        iconsole_print(TextColour::TC_LIGHT_BLUE, &line);
        printed_anything = true;
    }

    if !printed_anything {
        iconsole_print(
            CC_ERROR,
            b"No performance measurements have been taken yet.",
        );
    }
}

/// `ProcessPendingPerformanceMeasurements`: drains the `PFE_SOUND` measurement data queue into
/// `_pf_data`.
///
/// `PFE_SOUND` measurements are made by the mixer thread and so cannot be stored into `_pf_data`
/// directly, because this would not be thread safe and would violate the invariants of the FPS
/// and frame graph windows.
pub(crate) fn process_pending_performance_measurements() {
    if SOUND_PERF_PENDING.load(Ordering::Acquire) {
        let mut queue = SOUND_PERF_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        with_performance_data_mut(PerformanceElement::PFE_SOUND, |pf| {
            for &[start, end] in queue.as_chunks::<2>().0 {
                pf.add(start, end);
            }
        });
        queue.clear();
        SOUND_PERF_PENDING.store(false, Ordering::Relaxed);
    }
}

/// A recording framerate hook shared by the tests of every caller.
#[cfg(test)]
pub(crate) mod testing {
    use super::PerformanceElement;
    use std::cell::{Cell, RefCell};

    /// One framerate call, in the order the code under test made it.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(crate) enum Effect {
        AccumulatorBegin(PerformanceElement),
        AccumulatorEnd(PerformanceElement),
        AccumulatorReset(PerformanceElement),
        MeasurerBegin(PerformanceElement),
        MeasurerEnd(PerformanceElement),
        MeasurerPaused(PerformanceElement),
        MeasurerSetExpectedRate(PerformanceElement, f64),
        MeasurerSetInactive(PerformanceElement),
    }

    thread_local! {
        static EFFECTS: RefCell<Vec<Effect>> = const { RefCell::new(Vec::new()) };
        static OBSERVER: Cell<Option<fn(Effect)>> = const { Cell::new(None) };
    }

    /// Record one call on the current thread.
    pub(super) fn record(effect: Effect) {
        if let Some(observe) = OBSERVER.get() {
            observe(effect);
        }
        EFFECTS.with(|e| e.borrow_mut().push(effect));
    }

    /// Call `observe` with each of this thread's framerate calls as it is made, so a test can
    /// place it among its own observations.
    pub(crate) fn observe(observe: Option<fn(Effect)>) {
        OBSERVER.set(observe);
    }

    thread_local! {
        static SAMPLER: Cell<Option<fn() -> i64>> = const { Cell::new(None) };
        static SAMPLES: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
    }

    fn sample_at_boundary(effect: Effect) {
        if let Effect::AccumulatorBegin(_) | Effect::AccumulatorEnd(_) = effect
            && let Some(sample) = SAMPLER.get()
        {
            SAMPLES.with(|s| s.borrow_mut().push(sample()));
        }
    }

    /// Run `run` calling `sample` at each accumulator begin and end, so a test sees which of the
    /// body's stores lie inside the scope. Returns the samples in order.
    pub(crate) fn sampling(sample: fn() -> i64, run: impl FnOnce()) -> Vec<i64> {
        take();
        SAMPLER.set(Some(sample));
        observe(Some(sample_at_boundary));
        run();
        observe(None);
        SAMPLER.set(None);
        SAMPLES.with(|s| std::mem::take(&mut *s.borrow_mut()))
    }

    /// Return and clear this thread's recorded calls. A test calls it before the calls it observes.
    pub(crate) fn take() -> Vec<Effect> {
        EFFECTS.with(|e| std::mem::take(&mut *e.borrow_mut()))
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Effect, take};
    use super::{
        INVALID_DURATION, NUM_FRAMERATE_POINTS, PerformanceAccumulator, PerformanceData,
        PerformanceElement as E, PerformanceMeasurer, SOUND_PERF_LOCK, SOUND_PERF_PENDING,
        TIMESTAMP_PRECISION, expected_rate, num_valid, process_pending_performance_measurements,
        scinterlate, select_horizontal_scale, select_vertical_scale, with_performance_data,
        with_performance_data_mut,
    };
    use std::sync::Mutex;
    use std::sync::atomic::Ordering;

    /// Serialises unit tests that exercise process-wide `PFE_SOUND` queue/rate statics.
    static SOUND_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn each_function_passes_its_element_to_its_entry_point() {
        take();
        PerformanceMeasurer::paused(E::PFE_GL_SHIPS);
        PerformanceMeasurer::set_inactive(E::PFE_GL_LINKGRAPH);
        PerformanceAccumulator::reset(E::PFE_GL_AIRCRAFT);
        assert_eq!(
            take(),
            [
                Effect::MeasurerPaused(E::PFE_GL_SHIPS),
                Effect::MeasurerSetInactive(E::PFE_GL_LINKGRAPH),
                Effect::AccumulatorReset(E::PFE_GL_AIRCRAFT),
            ]
        );
    }

    #[test]
    fn a_guard_begins_at_new_and_ends_at_drop() {
        take();
        let measurer = PerformanceMeasurer::new(E::PFE_ALLSCRIPTS);
        assert_eq!(take(), [Effect::MeasurerBegin(E::PFE_ALLSCRIPTS)]);
        drop(measurer);
        assert_eq!(take(), [Effect::MeasurerEnd(E::PFE_ALLSCRIPTS)]);
        let accumulator = PerformanceAccumulator::new(E::PFE_GL_LANDSCAPE);
        assert_eq!(take(), [Effect::AccumulatorBegin(E::PFE_GL_LANDSCAPE)]);
        drop(accumulator);
        assert_eq!(take(), [Effect::AccumulatorEnd(E::PFE_GL_LANDSCAPE)]);
    }

    #[test]
    fn nested_guards_end_in_reverse_order() {
        take();
        {
            let _outer = PerformanceMeasurer::new(E::PFE_GAMELOOP);
            let _inner = PerformanceAccumulator::new(E::PFE_GL_LANDSCAPE);
        }
        assert_eq!(
            take(),
            [
                Effect::MeasurerBegin(E::PFE_GAMELOOP),
                Effect::AccumulatorBegin(E::PFE_GL_LANDSCAPE),
                Effect::AccumulatorEnd(E::PFE_GL_LANDSCAPE),
                Effect::MeasurerEnd(E::PFE_GAMELOOP),
            ]
        );
    }

    #[test]
    fn a_guard_ends_when_its_function_returns_early() {
        fn measured(fail: bool) -> Result<(), ()> {
            let _framerate = PerformanceMeasurer::new(E::PFE_GL_ECONOMY);
            if fail { Err(()) } else { Ok(()) }?;
            PerformanceAccumulator::reset(E::PFE_GL_TRAINS);
            Ok(())
        }
        take();
        assert_eq!(measured(true), Err(()));
        assert_eq!(
            take(),
            [
                Effect::MeasurerBegin(E::PFE_GL_ECONOMY),
                Effect::MeasurerEnd(E::PFE_GL_ECONOMY),
            ]
        );
    }

    #[test]
    fn performance_data_circular_wraparound_past_512_points() {
        let mut pf = PerformanceData::new();
        for i in 0..(NUM_FRAMERATE_POINTS as u64 + 10) {
            pf.add(i * 10_000, i * 10_000 + 2_000);
        }
        assert_eq!(pf.num_valid, 512);
        assert_eq!(pf.next_index, 10);
        assert_eq!(pf.prev_index, 9);
        assert!((pf.get_average_duration_milliseconds(512) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn add_pause_deduplicates_consecutive_gaps_and_increments_num_valid() {
        let mut pf = PerformanceData::new();
        pf.add(1_000, 2_000);
        assert_eq!(pf.num_valid, 1);

        pf.add_pause(3_000);
        assert_eq!(pf.num_valid, 2);
        assert_eq!(pf.durations[1], INVALID_DURATION);

        // Consecutive pause is ignored because prev_index already holds INVALID_DURATION.
        pf.add_pause(4_000);
        assert_eq!(pf.num_valid, 2);
    }

    #[test]
    fn get_average_duration_shrinks_bound_on_invalid_duration() {
        // Matches original `for (int i = first_point; i < first_point + count; i++)` where
        // encountering `INVALID_DURATION` decrements `count`, shrinking both bound and divisor.
        let mut pf = PerformanceData::new();
        pf.add(100, 2_100); // idx 0: 2ms
        pf.add_pause(3_000); // idx 1: INVALID_DURATION
        pf.add(4_000, 10_000); // idx 2: 6ms
        pf.add(12_000, 20_000); // idx 3: 8ms
        // prev_index = 3, num_valid = 4. Request count = 4 -> first_point = 3 - 4 + 512 = 511.
        // i=511 -> idx 511 (0ms), i=512 -> idx 0 (2ms), i=513 -> idx 1 (INVALID -> count=3, loop ends at 511+3=514).
        // Sum = 0 + 2000 = 2000us over count=3 -> 2.0 / 3.0 ms.
        let avg = pf.get_average_duration_milliseconds(4);
        assert!((avg - (2.0 / 3.0)).abs() < 1e-9, "avg={avg}");

        // All invalid points -> avoids division by zero and returns 0.
        let mut only_pause = PerformanceData::new();
        only_pause.add_pause(5_000);
        assert!((only_pause.get_average_duration_milliseconds(1)).abs() < 1e-12);
    }

    #[test]
    fn get_rate_collects_one_second_and_skips_gaps() {
        let mut pf = PerformanceData::new();
        // Older points (> 1s back) run at 100 Hz (10_000us spacing) so removing the 1s cutoff
        // would pull them into the rate and fail the 40.0 fps check below.
        for i in 0..20_u64 {
            pf.add(500_000 + i * 10_000, 500_000 + i * 10_000 + 1_000);
        }
        // Recent 1 second runs at 40 Hz (25_000us spacing) with a long pause gap in the middle.
        for i in 0..20_u64 {
            pf.add(1_000_000 + i * 25_000, 1_000_000 + i * 25_000 + 1_000);
        }
        pf.add_pause(1_000_000 + 20 * 25_000);
        for i in 0..22_u64 {
            pf.add(10_000_000 + i * 25_000, 10_000_000 + i * 25_000 + 1_000);
        }
        // 40 valid intervals of 25_000us = 1_000_000us -> exactly 40.0 fps.
        assert!((pf.get_rate() - 40.0).abs() < 1e-9);
    }

    #[test]
    fn scinterlate_maps_forward_and_inverted_axes() {
        assert_eq!(scinterlate(100, 0, 0, 10, 0), 100);
        assert_eq!(scinterlate(100, 0, 0, 10, 5), 50);
        assert_eq!(scinterlate(100, 0, 0, 10, 10), 0);
        assert_eq!(scinterlate(10, 210, 0, 2_000_000, 1_000_000), 110);
    }

    #[test]
    fn select_horizontal_scale_biases_drawing_elements_by_half() {
        // Exactly 0.9s: for PFE_GAMELOOP (< 1s) selects scale 2; for PFE_DRAWING/PFE_DRAWWORLD,
        // range + range / 2 = 1.35s (< 3s) selects scale 4.
        let near_boundary = TIMESTAMP_PRECISION * 9 / 10;
        assert_eq!(
            select_horizontal_scale(E::PFE_GAMELOOP, near_boundary, 4),
            2
        );
        assert_eq!(select_horizontal_scale(E::PFE_DRAWING, near_boundary, 4), 4);
        assert_eq!(
            select_horizontal_scale(E::PFE_DRAWWORLD, near_boundary, 4),
            4
        );
        assert_eq!(
            select_horizontal_scale(E::PFE_GAMELOOP, TIMESTAMP_PRECISION * 8, 4),
            20
        );
        assert_eq!(
            select_horizontal_scale(E::PFE_GAMELOOP, TIMESTAMP_PRECISION * 120, 4),
            4
        );
    }

    #[test]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "TIMESTAMP_PRECISION (1_000_000) fits in i32"
    )]
    fn select_vertical_scale_picks_smallest_bounding_step() {
        assert_eq!(
            select_vertical_scale(1_000, (TIMESTAMP_PRECISION / 10) as i32),
            (TIMESTAMP_PRECISION / 200) as i32
        );
        assert_eq!(
            select_vertical_scale(TIMESTAMP_PRECISION / 20, (TIMESTAMP_PRECISION / 10) as i32),
            (TIMESTAMP_PRECISION / 10) as i32
        );
        assert_eq!(
            select_vertical_scale(TIMESTAMP_PRECISION * 200, 12345),
            12345
        );
    }

    #[test]
    fn begin_accumulate_and_add_accumulate_commit_previous_cycle() {
        let mut pf = PerformanceData::new();
        pf.begin_accumulate(10_000);
        pf.add_accumulate(1_500);
        pf.add_accumulate(2_500);
        pf.begin_accumulate(40_000);
        assert_eq!(pf.num_valid, 2);
        assert_eq!(pf.timestamps[1], 10_000);
        assert_eq!(pf.durations[1], 4_000);
        assert_eq!(pf.acc_duration, 0);
        assert_eq!(pf.acc_timestamp, 40_000);
    }

    #[test]
    fn pfe_allscripts_marks_inactive_when_no_scripts_are_active() {
        PerformanceMeasurer::set_inactive(E::PFE_GAMESCRIPT);
        for raw in E::PFE_AI0.to_underlying()..E::PFE_MAX.to_underlying() {
            PerformanceMeasurer::set_inactive(E::from_underlying(raw));
        }
        // Even if PFE_ALLSCRIPTS previously had data, dropping it with no active scripts resets it.
        with_performance_data_mut(E::PFE_ALLSCRIPTS, |pf| pf.add(100, 200));
        assert_eq!(num_valid(E::PFE_ALLSCRIPTS), 1);
        drop(PerformanceMeasurer::new(E::PFE_ALLSCRIPTS));
        assert_eq!(num_valid(E::PFE_ALLSCRIPTS), 0);

        // Once one script element has valid data, PFE_ALLSCRIPTS records normally.
        with_performance_data_mut(E::PFE_GAMESCRIPT, |pf| pf.add(100, 200));
        drop(PerformanceMeasurer::new(E::PFE_ALLSCRIPTS));
        assert_eq!(num_valid(E::PFE_ALLSCRIPTS), 1);
    }

    #[test]
    fn pfe_sound_queue_caps_at_1024_and_drains_on_process_pending() {
        let _lock = SOUND_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        PerformanceMeasurer::set_inactive(E::PFE_SOUND);
        {
            let mut q = SOUND_PERF_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            q.clear();
            SOUND_PERF_PENDING.store(false, Ordering::Relaxed);
        }

        std::thread::spawn(|| {
            for _ in 0..(NUM_FRAMERATE_POINTS + 20) {
                drop(PerformanceMeasurer::new(E::PFE_SOUND));
            }
        })
        .join()
        .expect("mixer thread finishes");

        {
            let q = SOUND_PERF_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(q.len(), NUM_FRAMERATE_POINTS * 2);
            assert!(SOUND_PERF_PENDING.load(Ordering::Acquire));
        }
        // Not drained yet -> num_valid is still 0.
        assert_eq!(num_valid(E::PFE_SOUND), 0);

        process_pending_performance_measurements();
        assert_eq!(num_valid(E::PFE_SOUND), 512);
        assert!(!SOUND_PERF_PENDING.load(Ordering::Acquire));
    }

    #[test]
    fn pfe_video_publishes_immediately_across_threads() {
        PerformanceMeasurer::set_inactive(E::PFE_VIDEO);
        assert_eq!(num_valid(E::PFE_VIDEO), 0);

        std::thread::spawn(|| {
            drop(PerformanceMeasurer::new(E::PFE_VIDEO));
        })
        .join()
        .expect("video thread finishes");

        // Immediately visible without any deferred drain call.
        assert_eq!(num_valid(E::PFE_VIDEO), 1);
        let ts = with_performance_data(E::PFE_VIDEO, |pf| pf.timestamps[0]);
        assert!(ts <= TIMESTAMP_PRECISION * 10_000_000_000);
    }

    #[test]
    fn expected_rate_atomic_round_trip() {
        let _lock = SOUND_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::thread::spawn(|| {
            let mut guard = PerformanceMeasurer::new(E::PFE_SOUND);
            guard.set_expected_rate(48_000.0 / 1_024.0);
        })
        .join()
        .expect("mixer thread finishes");

        assert!((expected_rate(E::PFE_SOUND) - (48_000.0 / 1_024.0)).abs() < 1e-12);
        process_pending_performance_measurements();
    }
}
