/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The behavioural checks of the retired `tools/simulation/cargo-list-scaling.cpp` (#736 F):
//! lists of 1000 to 64000 packets, far larger than the play corpus, keep packet identity,
//! order and counts through `NoUnload` staging, first-hit appends, reverse removal, keyed
//! loads and next-hop queries, reading each appended or loaded packet a bounded number of
//! times. Expected values are the probe's own checks; its timings were not observations.

use super::*;
use crate::test_tables::{CARGO_STORAGE, SHARED};
use std::cell::Cell;

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static READS: Cell<u32> = const { Cell::new(0) };
}
extern "C" fn packet_of(shell: *mut NativeCargoPacket) -> *mut CargoPacket {
    READS.set(READS.get() + 1);
    shell.cast()
}
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
extern "C" fn destroy_packet(shell: *mut NativeCargoPacket) {
    // SAFETY: Every shell in these lists is a packet from `openttd_rust_cargo_packet_new`.
    unsafe { openttd_rust_cargo_packet_destroy(shell.cast()) };
}
extern "C" fn no_flows(_: *const GoodsEntry) -> *mut FlowStatMap {
    std::ptr::null_mut()
}
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
extern "C" fn collect(context: *mut c_void, _: u16, shell: *mut NativeCargoPacket) {
    if !shell.is_null() {
        // SAFETY: `snapshot`'s own vector.
        unsafe { (*context.cast::<Vec<*mut NativeCargoPacket>>()).push(shell) };
    }
}
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn snapshot(list: *const CargoList) -> Vec<*mut NativeCargoPacket> {
    let mut shells = Vec::new();
    // SAFETY: A live list; the callback writes only the local vector.
    unsafe { openttd_rust_cargo_list_snapshot(list, (&raw mut shells).cast(), collect) };
    shells
}
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn packet_aged(periods: u32) -> *mut NativeCargoPacket {
    // SAFETY: A null input allocates a default packet.
    let packet = unsafe { openttd_rust_cargo_packet_new(std::ptr::null()) };
    // SAFETY: Allocated above; the list takes it.
    unsafe {
        (*packet).count = 1;
        (*packet).periods_in_transit = u16::try_from(periods).unwrap();
    }
    packet.cast()
}
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn exported(list: *const CargoList) -> Fields {
    let mut fields = Fields::default();
    // SAFETY: A live list and a local output.
    unsafe { openttd_rust_cargo_list_export(list, &raw mut fields) };
    fields
}
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn imported(list: *mut CargoList, count: u32, periods: u64, keep: u32) {
    let mut fields = Fields {
        count,
        cargo_periods_in_transit: periods,
        ..Fields::default()
    };
    fields.action_counts[usize::from(MoveToAction::MTA_KEEP.to_underlying())] = keep;
    // SAFETY: A live list and a local input.
    unsafe { openttd_rust_cargo_list_import(list, &raw const fields) };
}

/// The vehicle list: 7 `NoUnload` stages keep the order; 1024 first-hit appends merge
/// into the newest packet with 2 reads each; a reverse removal empties the list.
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn check_vehicle(s: &Services, size: u32) {
    let list = Box::into_raw(Box::new(CargoList::new(true)));
    let vehicle = VehicleCargoList::of(list);
    let args = StageArgs {
        accepted: false,
        current_station: StationID::from_base(0),
        next_station: &[],
        unload_type: OrderUnloadType::NoUnload,
        ge: std::ptr::null(),
        cargo: CargoType::from_base(0),
        payment: std::ptr::null_mut(),
        current_tile: TileIndex::from_base(0),
    };
    // SAFETY: The list is live until destroyed at the end; every shell is a fresh packet.
    unsafe {
        for i in 0..size {
            openttd_rust_cargo_list_insert(list, 0, packet_aged(i));
        }
        imported(list, size, u64::from(size) * u64::from(size - 1) / 2, size);
        let expected = snapshot(list);
        for round in 0..7 {
            VehicleCargoList::stage(vehicle, s, &args);
            assert!(snapshot(list) == expected, "{size}: stage {round} order");
        }
        READS.set(0);
        for _ in 0..1024 {
            VehicleCargoList::append(vehicle, s, packet_aged(size - 1), MoveToAction::MTA_KEEP);
        }
        // `Append` resolves the new packet once and the list's newest packet once, and
        // merges into it.
        assert_eq!(READS.get(), 2048, "{size}: first-hit append reads");
        assert!(snapshot(list) == expected, "{size}: append order");
        let fields = exported(list);
        assert_eq!(
            (
                fields.count,
                fields.action_counts[usize::from(MoveToAction::MTA_KEEP.to_underlying())]
            ),
            (size + 1024, size + 1024)
        );
        VehicleCargoList::truncate(vehicle, s, size + 1024);
        assert!(
            snapshot(list).is_empty(),
            "{size}: removal empties the list"
        );
        let fields = exported(list);
        assert_eq!(
            (
                fields.count,
                fields.action_counts[usize::from(MoveToAction::MTA_KEEP.to_underlying())],
                fields.cargo_periods_in_transit
            ),
            (0, 0, 0),
            "{size}: removed counts"
        );
        openttd_rust_cargo_list_destroy(list, s);
    }
}

/// The station list: keyed next-hop queries, 1024 first-hit appends with 2 reads each,
/// and a 1025-piece keyed load of only the front packet with 2 reads.
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn check_station(s: &Services, size: u32) {
    let list = Box::into_raw(Box::new(CargoList::new(false)));
    let station = StationCargoList::of(list);
    // SAFETY: Both lists are live until destroyed at the end; every shell is a fresh packet.
    unsafe {
        openttd_rust_cargo_list_insert(list, 0, packet_aged(size));
        for i in 0..size {
            openttd_rust_cargo_list_insert(list, u16::try_from(i + 2).unwrap(), packet_aged(i));
        }
        let periods = u64::from(size) * u64::from(size - 1) / 2 + u64::from(size);
        imported(list, size + 1, periods, 0);
        let mut expected = snapshot(list);
        let (last_key, missing_key) = (
            StationID::from_base(u16::try_from(size + 1).unwrap()),
            StationID::from_base(1),
        );
        for _ in 0..1024 {
            assert!((*station).has_cargo_for(&[last_key]));
            assert!(!(*station).has_cargo_for(&[missing_key]));
        }
        openttd_rust_cargo_list_insert(list, u16::MAX, std::ptr::null_mut());
        assert!((*station).has_cargo_for(&[]));
        READS.set(0);
        for _ in 0..1024 {
            StationCargoList::append(station, s, packet_aged(size), StationID::from_base(0));
        }
        // `Append` resolves the new packet once and the key's last packet once, and merges
        // into it.
        assert_eq!(READS.get(), 2048, "{size}: station first-hit append reads");
        assert!(snapshot(list) == expected, "{size}: station append order");
        let vehicle_list = Box::into_raw(Box::new(CargoList::new(true)));
        READS.set(0);
        let moved = StationCargoList::load(
            station,
            s,
            1025,
            VehicleCargoList::of(vehicle_list),
            &[StationID::from_base(0)],
            TileIndex::from_base(0),
        );
        // `CargoLoad` resolves the packet once, and the vehicle's `Append` once more.
        assert_eq!((moved, READS.get()), (1025, 2), "{size}: keyed load, reads");
        assert!(
            snapshot(vehicle_list) == [expected[0]],
            "{size}: loaded packet"
        );
        expected.remove(0);
        assert!(snapshot(list) == expected, "{size}: station remainder");
        assert_eq!(exported(list).count, size, "{size}: station count");
        openttd_rust_cargo_list_destroy(vehicle_list, s);
        openttd_rust_cargo_list_destroy(list, s);
    }
}

#[test]
fn large_lists_keep_identity_order_and_bounded_reads() {
    crate::map_func::fixture::set(
        crate::map_func::TileTypeAllocation {
            base: std::ptr::null(),
            extended: std::ptr::null(),
            count: 65536,
            assertions: false,
        },
        8,
    );
    let mut shared = SHARED;
    shared.map = crate::map_func::fixture::statics();
    let mut s = CARGO_STORAGE;
    s.packet = packet_of;
    s.destroy = destroy_packet;
    s.flow_map = no_flows;
    s.shared = &raw const shared;
    for size in [1000, 4000, 16000, 64000] {
        check_vehicle(&s, size);
        check_station(&s, size);
    }
}
