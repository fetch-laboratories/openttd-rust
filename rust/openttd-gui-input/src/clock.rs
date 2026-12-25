/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! One clock for every clock the game reads. Reading it does not move it.

use std::sync::atomic::{AtomicI64, AtomicU32, Ordering::Relaxed};

/// Nanoseconds in a second.
pub const SECOND: i64 = 1_000_000_000;

/// The time a game starts at: 1 January 2026, 00:00 UTC.
const START: i64 = 1_767_225_600 * SECOND;

/// Reads without a sleep after which the game must be waiting for a clock that stands still.
const READ_LIMIT: u32 = 1_000_000;

/// The clock and the reads since it last moved.
pub struct Clock {
    now: AtomicI64,
    reads: AtomicU32,
}

impl Clock {
    /// A clock at its fixed start.
    pub const fn new() -> Self {
        Self {
            now: AtomicI64::new(START),
            reads: AtomicU32::new(0),
        }
    }

    /// The time in nanoseconds, or `None` once the game reads it without ever sleeping.
    pub fn read(&self) -> Option<i64> {
        (self.reads.fetch_add(1, Relaxed) < READ_LIMIT).then(|| self.now.load(Relaxed))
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
}
