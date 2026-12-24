/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The behavioural checks of the retired `tools/simulation/cargo-list-scaling.cpp` (#736 F):
//! lists of 1000 to 64000 packets, far larger than the play corpus, keep packet identity,
//! order and counts through `NoUnload` staging, first-hit appends, reverse removal, keyed
//! loads and next-hop queries. Expected values are the probe's own checks; its timings were not
//! observations, and its count of packet lookups went with the lookup.

use super::*;
use crate::test_tables::{CARGO_STORAGE, SHARED};

extern "C" fn no_flows(_: *const GoodsEntryShell) -> *mut FlowStatMap {
    std::ptr::null_mut()
}
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
extern "C" fn collect(context: *mut c_void, _: u16, cp: *mut CargoPacket) {
    if !cp.is_null() {
        // SAFETY: `snapshot`'s own vector.
        unsafe { (*context.cast::<Vec<*mut CargoPacket>>()).push(cp) };
    }
}
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn snapshot(list: *const CargoList) -> Vec<*mut CargoPacket> {
    let mut packets = Vec::new();
    // SAFETY: A live list; the callback writes only the local vector.
    unsafe { openttd_rust_cargo_list_snapshot(list, (&raw mut packets).cast(), collect) };
    packets
}
/// A new packet of one piece of the pool.
fn packet_aged(periods: u32) -> *mut CargoPacket {
    assert!(CARGOPACKET_POOL.can_allocate(1));
    CARGOPACKET_POOL.allocate(&SHARED, |index| CargoPacket {
        count: 1,
        periods_in_transit: u16::try_from(periods).unwrap(),
        ..CargoPacket::new(index)
    })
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
/// into the newest packet; a reverse removal empties the list.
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
    // SAFETY: The list is live until destroyed at the end; every packet is fresh.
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
        for _ in 0..1024 {
            VehicleCargoList::append(vehicle, packet_aged(size - 1), MoveToAction::MTA_KEEP);
        }
        assert!(snapshot(list) == expected, "{size}: append order");
        let fields = exported(list);
        assert_eq!(
            (
                fields.count,
                fields.action_counts[usize::from(MoveToAction::MTA_KEEP.to_underlying())]
            ),
            (size + 1024, size + 1024)
        );
        VehicleCargoList::truncate(vehicle, size + 1024);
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
        openttd_rust_cargo_list_destroy(list);
    }
}

/// The station list: keyed next-hop queries, 1024 first-hit appends and a 1025-piece keyed
/// load of only the front packet.
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn check_station(s: &Services, size: u32) {
    let list = Box::into_raw(Box::new(CargoList::new(false)));
    let station = StationCargoList::of(list);
    // SAFETY: Both lists are live until destroyed at the end; every packet is fresh.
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
        for _ in 0..1024 {
            StationCargoList::append(station, packet_aged(size), StationID::from_base(0));
        }
        assert!(snapshot(list) == expected, "{size}: station append order");
        let vehicle_list = Box::into_raw(Box::new(CargoList::new(true)));
        let moved = StationCargoList::load(
            station,
            s,
            1025,
            VehicleCargoList::of(vehicle_list),
            &[StationID::from_base(0)],
            TileIndex::from_base(0),
        );
        assert_eq!(moved, 1025, "{size}: keyed load");
        assert!(
            snapshot(vehicle_list) == [expected[0]],
            "{size}: loaded packet"
        );
        expected.remove(0);
        assert!(snapshot(list) == expected, "{size}: station remainder");
        assert_eq!(exported(list).count, size, "{size}: station count");
        openttd_rust_cargo_list_destroy(vehicle_list);
        openttd_rust_cargo_list_destroy(list);
    }
}

#[test]
fn large_lists_keep_identity_order_and_bounded_reads() {
    let _pool = super::tests::packets();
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
    s.flow_map = no_flows;
    s.shared = &raw const shared;
    for size in [1000, 4000, 16000, 64000] {
        check_vehicle(&s, size);
        check_station(&s, size);
    }
}
