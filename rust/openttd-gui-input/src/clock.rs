/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! One clock for every clock the game reads. Plain reads do not move it; opt-in stepped
//! `CLOCK_REALTIME` reads (`OPENTTD_GUI_PERF_CLOCK=1`) add a deterministic per-read offset.

use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering::Relaxed};

/// Nanoseconds in a second.
pub const SECOND: i64 = 1_000_000_000;

/// The time a game starts at: 1 January 2026, 00:00 UTC.
const START: i64 = 1_767_225_600 * SECOND;

/// Reads without a sleep after which the game must be waiting for a clock that stands still.
const READ_LIMIT: u32 = 1_000_000;

/// Deterministic varying microsecond steps for `OPENTTD_GUI_PERF_CLOCK=1`, in nanoseconds.
const REALTIME_STEPS_NS: [i64; 8] = [
    80_000, 220_000, 140_000, 310_000, 170_000, 420_000, 110_000, 260_000,
];
/// Period (in `CLOCK_REALTIME` reads) at which a synthetic >10 ms spike is injected so
/// `FrametimeGraphWindow` exercises peak highlighting (`peak > 10 ms && 2 * peak > 3 * avg`).
const REALTIME_SPIKE_PERIOD: u64 = 127;
const REALTIME_SPIKE_PHASE: u64 = 63;
const REALTIME_SPIKE_NS: i64 = 12_000_000;

/// The clock and the reads since it last moved.
pub struct Clock {
    now: AtomicI64,
    reads: AtomicU32,
    realtime_steps: AtomicU64,
    realtime_offset: AtomicI64,
}

impl Clock {
    /// A clock at its fixed start.
    pub const fn new() -> Self {
        Self {
            now: AtomicI64::new(START),
            reads: AtomicU32::new(0),
            realtime_steps: AtomicU64::new(0),
            realtime_offset: AtomicI64::new(0),
        }
    }

    /// The time in nanoseconds, or `None` once the game reads it without ever sleeping.
    pub fn read(&self) -> Option<i64> {
        (self.reads.fetch_add(1, Relaxed) < READ_LIMIT).then(|| self.now.load(Relaxed))
    }

    /// A monotonically increasing `CLOCK_REALTIME` reading with deterministic varying deltas
    /// between consecutive reads (used only when `OPENTTD_GUI_PERF_CLOCK=1`).
    pub fn read_realtime_stepped(&self) -> Option<i64> {
        let base = self.read()?;
        let step_index = self.realtime_steps.fetch_add(1, Relaxed);
        let base_step =
            REALTIME_STEPS_NS[usize::try_from(step_index).unwrap_or(0) % REALTIME_STEPS_NS.len()];
        let spike = if step_index % REALTIME_SPIKE_PERIOD == REALTIME_SPIKE_PHASE {
            REALTIME_SPIKE_NS
        } else {
            0
        };
        let offset = self.realtime_offset.fetch_add(base_step + spike, Relaxed) + base_step + spike;
        Some(base + offset)
    }

    /// Sleep for a time.
    pub fn sleep(&self, nanoseconds: i64) {
        self.reads.store(0, Relaxed);
        self.now.fetch_add(nanoseconds.max(0), Relaxed);
    }

    /// Sleep to a moment; one that has passed does not move the clock.
    pub fn sleep_until(&self, moment: i64) {
        self.reads.store(0, Relaxed);
        self.now.fetch_max(moment, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sleeping_moves_the_clock() {
        let clock = Clock::new();
        assert_eq!(clock.read(), clock.read());
        clock.sleep(5);
        assert_eq!(clock.read(), Some(START + 5));
        clock.sleep_until(START + 3);
        assert_eq!(clock.read(), Some(START + 5));
        clock.sleep_until(START + 9);
        assert_eq!(clock.read(), Some(START + 9));
    }

    #[test]
    fn a_game_that_never_sleeps_is_noticed_until_it_sleeps() {
        let clock = Clock::new();
        for _ in 0..READ_LIMIT {
            assert!(clock.read().is_some());
        }
        assert_eq!(clock.read(), None);
        clock.sleep(1);
        assert_eq!(clock.read(), Some(START + 1));
    }

    #[test]
    fn stepped_realtime_advances_deterministically_with_varying_deltas_and_spikes() {
        let clock = Clock::new();
        let mut prev = clock.read_realtime_stepped().unwrap();
        let mut deltas = Vec::new();
        for _ in 1..=REALTIME_SPIKE_PERIOD {
            let next = clock.read_realtime_stepped().unwrap();
            assert!(next > prev);
            deltas.push(next - prev);
            prev = next;
        }
        assert!(deltas.iter().any(|&d| d >= REALTIME_SPIKE_NS));
        assert!(deltas.iter().any(|&d| d != deltas[0]));
        // Plain `read()` remains sleep-driven and unaffected by the realtime offset.
        assert_eq!(clock.read(), Some(START));
        clock.sleep(5_000);
        let after_sleep = clock.read_realtime_stepped().unwrap();
        assert!(after_sleep > prev);
    }
}
