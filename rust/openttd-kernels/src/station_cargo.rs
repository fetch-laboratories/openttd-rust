/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Stack-owned cargo collector. Typed world iteration stays outside Rust.
//!
//! The collector contract of the exports: `state` is a live, aligned [`Collector`] that
//! `openttd_rust_cargo_init` wrote and that has not finished, and `list` a live script list
//! that outlives it; for the call each is exclusive, and the two are disjoint.

use crate::script_list::List;
use crate::script_stationlist::CargoSelector;
use crate::station_type::StationID;

/// `CargoCollector` scalar state pinned by `station_cargo_ffi.h` on 32/64-bit
/// targets; the record keeps base integers.
#[repr(C)]
pub struct Collector {
    pub amount: u32,
    pub previous: u32,
    pub last_key: u16,
    pub other: u16,
    pub origin: u16,
    pub selector: u8,
    pub finalized: u8,
}

impl Collector {
    /// `CargoCollector::CargoCollector`, with the template selector as state.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "The collector record keeps the selector in the `uint8_t` its native facade passes for `CargoSelector`; every selector is below 4."
    )]
    pub(crate) fn new(selector: CargoSelector, other: StationID) -> Self {
        Self {
            amount: 0,
            previous: 0,
            last_key: StationID::INVALID.base(),
            other: other.base(),
            origin: StationID::INVALID.base(),
            selector: selector.to_underlying() as u8,
            finalized: 0,
        }
    }

    /// `CargoCollector::SetValue`.
    fn flush(&self, list: &mut List) {
        if self.amount > 0 {
            if list.has_item(i64::from(self.last_key)) {
                // A fresh public collector sums fewer than 2^24 u16 packets or at most 2^16
                // u32 origin totals, which fit an SQInteger.
                list.set_value(
                    i64::from(self.last_key),
                    list.get_value(i64::from(self.last_key)) + i64::from(self.amount),
                );
            } else {
                list.add_item(i64::from(self.last_key), i64::from(self.amount));
            }
        }
    }

    /// `CargoCollector::Update<Tselector>`.
    pub(crate) fn packet(&mut self, list: &mut List, from: StationID, via: StationID, amount: u32) {
        let other = StationID::from_base(self.other);
        // Filtering precedes even observing/changing the pending run key.
        let key = match CargoSelector::from_underlying(u32::from(self.selector)) {
            CargoSelector::CS_VIA_BY_FROM if via != other => return,
            CargoSelector::CS_BY_FROM | CargoSelector::CS_VIA_BY_FROM => from,
            CargoSelector::CS_FROM_BY_VIA if from != other => return,
            CargoSelector::CS_BY_VIA | CargoSelector::CS_FROM_BY_VIA => via,
            // `StationID key = StationID::Invalid()`, which no case of the switch replaces.
            _ => StationID::INVALID,
        };
        if key.base() == self.last_key {
            self.amount = self.amount.wrapping_add(amount);
        } else {
            self.flush(list);
            self.amount = amount;
            self.last_key = key.base();
        }
    }

    /// Begin one `FlowStatMap` entry of `ScriptStationList_CargoPlanned::Add`:
    /// `uint prev = 0`.
    pub(crate) fn origin(&mut self, origin: StationID) {
        self.origin = origin.base();
        self.previous = 0;
    }

    /// One share of `ScriptStationList_CargoPlanned::Add`:
    /// `Update(iter->first, flow_iter->second, flow_iter->first - prev)`.
    pub(crate) fn share(&mut self, list: &mut List, via: StationID, cumulative: u32) {
        let amount = cumulative.wrapping_sub(self.previous);
        self.packet(list, StationID::from_base(self.origin), via, amount);
        // Every visited share advances this, including filtered/restricted shares.
        self.previous = cumulative;
    }

    /// `CargoCollector::~CargoCollector`, once.
    pub(crate) fn finish(&mut self, list: &mut List) {
        if self.finalized == 0 {
            self.flush(list);
            self.finalized = 1;
        }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDCargoCollector" ["probe"] => Collector {
        amount,
        previous,
        last_key,
        other,
        origin,
        selector,
        finalized,
    };
}

/// `CargoCollector::CargoCollector` for C++. `selector` is below 4.
///
/// # Safety
/// `state` is writable aligned storage for a [`Collector`], with no other access.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that writes its collector")]
pub unsafe extern "C" fn openttd_rust_cargo_init(state: *mut Collector, selector: u8, other: u16) {
    // SAFETY: The storage contract of this function.
    unsafe {
        state.write(Collector::new(
            CargoSelector::from_underlying(u32::from(selector)),
            StationID::from_base(other),
        ));
    }
}

/// `CargoCollector::Update<Tselector>` for C++, for one packet.
///
/// # Safety
/// `state` and `list` meet the module's collector contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its collector and list")]
pub unsafe extern "C" fn openttd_rust_cargo_packet(
    state: *mut Collector,
    list: *mut std::ffi::c_void,
    from: u16,
    via: u16,
    amount: u32,
) {
    // SAFETY: The collector contract of this function.
    unsafe {
        (&mut *state).packet(
            &mut *list.cast::<List>(),
            StationID::from_base(from),
            StationID::from_base(via),
            amount,
        );
    }
}

/// The start of one `FlowStatMap` entry of `ScriptStationList_CargoPlanned::Add`, for C++.
///
/// # Safety
/// `state` meets the module's collector contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its collector")]
pub unsafe extern "C" fn openttd_rust_cargo_origin(state: *mut Collector, origin: u16) {
    // SAFETY: The collector contract of this function.
    unsafe {
        (&mut *state).origin(StationID::from_base(origin));
    }
}

/// One share of `ScriptStationList_CargoPlanned::Add`, for C++, by its cumulative value.
///
/// # Safety
/// `state` and `list` meet the module's collector contract, and an origin has begun.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its collector and list")]
pub unsafe extern "C" fn openttd_rust_cargo_share(
    state: *mut Collector,
    list: *mut std::ffi::c_void,
    via: u16,
    cumulative: u32,
) {
    // SAFETY: The collector contract of this function.
    unsafe {
        (&mut *state).share(
            &mut *list.cast::<List>(),
            StationID::from_base(via),
            cumulative,
        );
    }
}

/// `CargoCollector::~CargoCollector` for C++, which runs it on unwinding too.
///
/// # Safety
/// `state` and `list` meet the module's collector contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its collector and list")]
pub unsafe extern "C" fn openttd_rust_cargo_finish(
    state: *mut Collector,
    list: *mut std::ffi::c_void,
) {
    // SAFETY: The collector contract of this function.
    unsafe {
        (&mut *state).finish(&mut *list.cast::<List>());
    }
}
