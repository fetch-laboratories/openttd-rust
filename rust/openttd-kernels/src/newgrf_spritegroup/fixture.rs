/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The evaluator's table for the tests of the features whose groups the production resolver
//! evaluates; `test_groups` builds the groups.
#![deny(unsafe_code)]
use super::Services;
use crate::test_kit::leak;
use std::cell::Cell;
use std::ptr;

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// The airport table of [`use_airports`].
    static AIRPORTS: Cell<*const crate::newgrf_airport::Services> = const { Cell::new(ptr::null()) };
}

/// The evaluator's table, for a shared table's `sprite_groups`.
pub(crate) extern "C" fn sprite_groups() -> *const Services {
    leak(Services {
        airport: AIRPORTS.get(),
        house: leak(crate::town::resolver::ResolverServices::TEST_TABLE),
        shared: &crate::test_tables::SHARED,
        ..super::TEST_TABLE
    })
}

/// Evaluate airport groups of this thread over `airports`.
pub(crate) fn use_airports(airports: *const crate::newgrf_airport::Services) {
    AIRPORTS.set(airports);
}
