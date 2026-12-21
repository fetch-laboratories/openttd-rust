/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Unit tests and shared cargo-list fixtures for [`super`], covering packet
//! operations, list actions, assertions, payments, rerouting, capacity checks,
//! and autoreplace transfers.

use super::*;
use std::cell::{Cell, RefCell};
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static CAPACITY_CALLS: RefCell<Vec<(&'static str, u8)>> = const { RefCell::new(Vec::new()) };
    static ALLOCATE: Cell<bool> = const { Cell::new(true) };
    static POOL: RefCell<Vec<*mut NativeCargoPacket>> = const { RefCell::new(Vec::new()) };
    /// The raw draws `random_range` scales, in order; zero once they run out.
    static DRAWS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}
extern "C" fn can_allocate() -> u8 {
    ALLOCATE.with(|flag| u8::from(flag.get()))
}
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
extern "C" fn create(fields: *const CargoPacket) -> *mut NativeCargoPacket {
    // SAFETY: `fields` is a valid pointer to an initialized `CargoPacket` for this call.
    let shell = Box::into_raw(Box::new(unsafe { *fields })).cast();
    POOL.with(|pool| pool.borrow_mut().push(shell));
    shell
}
extern "C" fn owner(shell: *mut NativeCargoPacket) -> *mut CargoPacket {
    shell.cast()
}
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
extern "C" fn destroy(shell: *mut NativeCargoPacket) {
    POOL.with(|pool| pool.borrow_mut().retain(|&entry| entry != shell));
    // SAFETY: `shell` was allocated by `create` as a `Box<CargoPacket>` and is destroyed once.
    unsafe {
        drop(Box::from_raw(shell.cast::<CargoPacket>()));
    }
}
/// A goods entry is its flows in these fixtures; null has no data.
extern "C" fn flow_map(ge: *const GoodsEntry) -> *mut FlowStatMap {
    ge.cast_mut().cast()
}
fn flow_fixture(via: u16) -> *mut FlowStatMap {
    let mut map = FlowStatMap::default();
    for origin in [10, 11] {
        map.emplace(
            StationID::from_base(origin),
            crate::cargo_flow::FlowStat::new(StationID::from_base(via), 1, false),
        );
    }
    Box::into_raw(Box::new(map))
}
extern "C" fn draw(_: *mut c_void) -> u32 {
    DRAWS.with(|draws| {
        let mut draws = draws.borrow_mut();
        if draws.is_empty() { 0 } else { draws.remove(0) }
    })
}
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static SHARED: crate::services::Services = crate::services::fixture(std::ptr::null_mut(), draw);
}
extern "C" fn next_packet(shell: *mut NativeCargoPacket) -> *mut NativeCargoPacket {
    POOL.with(|pool| {
        let pool = pool.borrow();
        let index = if shell.is_null() {
            0
        } else {
            pool.iter().position(|&entry| entry == shell).unwrap() + 1
        };
        pool.get(index).copied().unwrap_or(std::ptr::null_mut())
    })
}
fn install_map() {
    crate::map_func::fixture::set(
        crate::map_func::TileTypeAllocation {
            base: std::ptr::null(),
            extended: std::ptr::null(),
            count: 256 * 256,
            assertions: true,
        },
        8,
    );
}
pub(crate) fn services() -> Services {
    install_map();
    Services {
        can_allocate,
        create,
        destroy,
        flow_map,
        packet: owner,
        packet_next: next_packet,
        shared: SHARED.with(std::ptr::from_ref),
        ..crate::test_tables::CARGO_STORAGE
    }
}
fn cargo(count: u16, first: u16, feeder: i64) -> *mut NativeCargoPacket {
    let fields = CargoPacket {
        feeder_share: feeder,
        source_xy: 5,
        count,
        periods_in_transit: 2,
        first_station: first,
        next_hop: StationID::Invalid.base(),
        source_id: 9,
        travelled_x: 5,
        travelled_y: 0,
        source_type: 0,
        in_vehicle: 1,
    };
    create(&raw const fields)
}
/// A packet waiting at a station: not yet in a vehicle (`UpdateLoadingTile`'s precondition).
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
pub(crate) fn station_cargo(count: u16, first: u16, feeder: i64) -> *mut NativeCargoPacket {
    let shell = cargo(count, first, feeder);
    // SAFETY: the fixture shell was just created and owns its live packet.
    unsafe { (*owner(shell)).in_vehicle = 0 };
    shell
}
pub(crate) fn list(vehicle: bool) -> *mut CargoList {
    Box::into_raw(Box::new(CargoList::new(vehicle)))
}
fn vehicle(l: *mut CargoList) -> *mut VehicleCargoList {
    VehicleCargoList::of(l)
}
fn station(l: *mut CargoList) -> *mut StationCargoList {
    StationCargoList::of(l)
}
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
pub(crate) unsafe fn clean(list: *mut CargoList) {
    let service = services();
    // SAFETY: `list` is a live `CargoList` owned by the caller and not used after `clean`.
    unsafe {
        openttd_rust_cargo_list_destroy(list, &raw const service);
    }
}
/// `StationCargoList::Append` with this module's table, for another module's fixture.
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
pub(crate) unsafe fn append_to(list: *mut CargoList, shell: *mut NativeCargoPacket, key: u16) {
    // SAFETY: `list` is a live station `CargoList` and `shell` is a live fixture packet transferred to it.
    unsafe {
        StationCargoList::append(station(list), &services(), shell, StationID::from_base(key));
    }
}
/// `VehicleCargoList::Append` of `shell` to keep.
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
unsafe fn keep(list: *mut CargoList, s: &Services, shell: *mut NativeCargoPacket) {
    // SAFETY: `list` is a live vehicle `CargoList` and `shell` is a live fixture packet transferred to it.
    unsafe { VehicleCargoList::append(vehicle(list), s, shell, MoveToAction::MTA_KEEP) }
}
/// The list's nodes, in list order.
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
unsafe fn nodes(list: *const CargoList) -> Vec<Node> {
    // SAFETY: `list` is a live `CargoList` with no concurrent mutable alias during iteration.
    let l = unsafe { &*list };
    let mut out = Vec::new();
    let mut it = l.front();
    while let Some(current) = it {
        it = l.after(current.token);
        out.push(current);
    }
    out
}
/// The record of the fixture shell `shell`.
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
unsafe fn packet(shell: *mut NativeCargoPacket) -> CargoPacket {
    // SAFETY: `shell` is a live fixture packet owning an initialized `CargoPacket`.
    unsafe { *owner(shell) }
}
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
unsafe fn fields(list: *const CargoList) -> Fields {
    // SAFETY: `list` is a live `CargoList` with no concurrent mutable alias during this copy.
    unsafe { (*list).fields }
}
/// Each packet's count and key, in list order.
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
pub(crate) unsafe fn counts_and_keys(list: *const CargoList) -> Vec<(u16, u16)> {
    // SAFETY: `list` is a live `CargoList` with no concurrent mutable alias during iteration.
    unsafe { nodes(list) }
        .iter()
        .map(|node| {
            // SAFETY: each node in `list` holds a live fixture packet shell.
            (unsafe { packet(node.shell) }.count, node.key.base())
        })
        .collect()
}

extern "C" fn deny_allocation() -> u8 {
    CAPACITY_CALLS.with(|calls| calls.borrow_mut().push(("packet", 0)));
    0
}

extern "C" fn unexpected_allocation(_: *const CargoPacket) -> *mut NativeCargoPacket {
    panic!("denied Split must return before allocating a packet")
}

#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn split_denied_preserves_packet_before_share_arithmetic() {
    // Captured from the unchanged 15.3 CargoPacket::Split body at
    // 14ec60f248547d4d062a1160f0fc26d742319888 using the retiring
    // cargo-split-reference.cpp reference branch, before its deletion.
    let service = Services {
        can_allocate: deny_allocation,
        create: unexpected_allocation,
        ..services()
    };
    let mut cases = 0;
    for row in include_str!("split-denied-oracle.txt").lines() {
        let row: Vec<i64> = row.split_whitespace().map(|v| v.parse().unwrap()).collect();
        let [count, feeder, amount, calls] = row[..] else {
            panic!("invalid original split observation")
        };
        let mut packet = CargoPacket {
            count: u16::try_from(count).unwrap(),
            feeder_share: feeder,
            ..CargoPacket::default()
        };
        CAPACITY_CALLS.with(|log| log.borrow_mut().clear());
        // SAFETY: The stack packet and synchronous fixture table remain live.
        let part = unsafe {
            CargoPacket::split(&raw mut packet, &service, u32::try_from(amount).unwrap())
        };
        assert!(part.is_null());
        assert_eq!(i64::from(packet.count), count);
        assert_eq!(packet.feeder_share, feeder);
        CAPACITY_CALLS.with(|log| assert_eq!(i64::try_from(log.borrow().len()).unwrap(), calls));
        cases += 1;
    }
    assert_eq!(cases, 48);
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static FAILED_CHECKS: Cell<u32> = const { Cell::new(0) };
}
extern "C" fn record_failed_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    FAILED_CHECKS.with(|failed| failed.set(failed.get() + 1));
}
/// Failed native checks while running `operation`. None may fail between two
/// operations: the count is zero on entry, and taking it resets it.
fn failed_checks(operation: impl FnOnce()) -> u32 {
    assert_eq!(
        FAILED_CHECKS.get(),
        0,
        "a native check failed outside an operation"
    );
    operation();
    FAILED_CHECKS.replace(0)
}

/// Runs in an isolated child, the only process whose policy counts failed checks.
#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn cargo_packet_preconditions_call_the_native_check_once() {
    if crate::services_assert::isolate_test_check(
        "cargo_storage::tests::cargo_packet_preconditions_call_the_native_check_once",
        record_failed_check,
    ) {
        return;
    }
    let service = services();
    let shared = service.shared();
    let mut packet = CargoPacket {
        count: 4,
        feeder_share: 8,
        ..CargoPacket::default()
    };
    let p = &raw mut packet;
    // SAFETY: the stack packet and the fixture map outlive each synchronous call.
    unsafe {
        // `Reduce`: count < this->count.
        assert_eq!(failed_checks(|| (*p).reduce(3)), 0);
        assert_eq!(((*p).count, (*p).feeder_share), (1, 2));
        assert_eq!(failed_checks(|| (*p).reduce(1)), 1);
        (*p).count = 4;
        // `GetDistance`: a valid source, then in a vehicle.
        let at = 3 + 4 * 256;
        let both = failed_checks(|| {
            openttd_rust_cargo_packet_distance(p, &raw const service, at);
        });
        assert_eq!(both, 2);
        // `UpdateUnloadingTile`: in a vehicle.
        assert_eq!(
            failed_checks(|| (*p).update_unloading_tile(shared, TileIndex::from_base(at))),
            1
        );
        // `UpdateLoadingTile`: not yet in a vehicle; it sets the missing source.
        assert_eq!(
            failed_checks(|| (*p).update_loading_tile(shared, TileIndex::from_base(at))),
            0
        );
        assert_eq!(((*p).source_xy, (*p).in_vehicle), (at, 1));
        let distance = Cell::new(u32::MAX);
        assert_eq!(
            failed_checks(|| {
                distance.set(openttd_rust_cargo_packet_distance(
                    p,
                    &raw const service,
                    at,
                ));
            }),
            0
        );
        assert_eq!(
            failed_checks(|| (*p).update_loading_tile(shared, TileIndex::from_base(at))),
            1
        );
        assert_eq!(distance.get(), 0);
        // The split constructor: count != 0.
        (*p).count = 0;
        let copy = Cell::new(std::ptr::null_mut());
        assert_eq!(
            failed_checks(|| copy.set(openttd_rust_cargo_packet_new(p))),
            1
        );
        openttd_rust_cargo_packet_destroy(copy.get());
    }
    assert_eq!(FAILED_CHECKS.get(), 0);
}

#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn check_stage_and_append_list_assertions(s: &Services) {
    let no_unload = |list: *mut CargoList| {
        let args = StageArgs {
            accepted: false,
            current_station: StationID::from_base(200),
            next_station: &[],
            unload_type: OrderUnloadType::NoUnload,
            ge: std::ptr::null(),
            cargo: CargoType::from_base(0),
            payment: std::ptr::null_mut(),
            current_tile: TileIndex::from_base(5),
        };
        // SAFETY: The caller's live list.
        unsafe { VehicleCargoList::stage(vehicle(list), s, &args) };
    };
    // SAFETY: Each list and packet is the test's, live until cleaned.
    unsafe {
        // The kept paths: an append to keep, a stage and a truncation, no failure.
        let valid = list(true);
        assert_eq!(
            failed_checks(|| {
                keep(valid, s, cargo(8, 10, 0));
                no_unload(valid);
                VehicleCargoList::truncate(vehicle(valid), s, 3);
            }),
            0
        );
        assert_eq!(fields(valid).count, 5);
        clean(valid);

        // `Append`: a packet to keep while the list holds a reserved one; the merge with
        // the reserved packet then needs no other check.
        let reserved = list(true);
        VehicleCargoList::append(
            vehicle(reserved),
            s,
            cargo(8, 10, 0),
            MoveToAction::MTA_LOAD,
        );
        assert_eq!(failed_checks(|| keep(reserved, s, cargo(8, 10, 0))), 1);
        clean(reserved);

        // `Stage` on a consistent list with a reserved packet: `action_counts[MTA_LOAD] ==
        // 0` at entry, and the closing `AssertCountConsistency` once the packet is kept
        // beside its uncleared reservation.
        let reserved = list(true);
        VehicleCargoList::append(
            vehicle(reserved),
            s,
            cargo(8, 10, 0),
            MoveToAction::MTA_LOAD,
        );
        assert_eq!(failed_checks(|| no_unload(reserved)), 2);
        clean(reserved);
    }
}

#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn check_return_and_reroute_list_assertions(s: &Services) {
    // SAFETY: Each list and packet is the test's, live until cleaned.
    unsafe {
        // `CargoReturn`: a returned packet larger than the station's reserved count.
        let from = list(true);
        let to = list(false);
        VehicleCargoList::append(vehicle(from), s, cargo(8, 10, 0), MoveToAction::MTA_LOAD);
        (*to).fields.reserved_count = 3;
        assert_eq!(
            failed_checks(|| {
                VehicleCargoList::return_(
                    vehicle(from),
                    s,
                    8,
                    station(to),
                    StationID::from_base(100),
                    TileIndex::from_base(5),
                );
            }),
            1
        );
        assert_eq!((fields(from).count, fields(to).count), (0, 8));
        clean(from);
        clean(to);

        // `VehicleCargoReroute`'s constructor, which `Reroute` clamps before: more than the
        // transfer count.
        let rerouted = list(true);
        keep(rerouted, s, cargo(8, 10, 0));
        assert_eq!(
            failed_checks(|| {
                VehicleCargoReroute::new(
                    s,
                    vehicle(rerouted),
                    vehicle(rerouted),
                    5,
                    StationID::from_base(70),
                    StationID::Invalid,
                    std::ptr::null_mut(),
                );
            }),
            1
        );

        // `RemoveFromMeta`: 5 from keep, which holds 3 of the packet's 8 after 5 were
        // designated for delivery. The count is within the packet, so `RemoveFromCache`
        // passes; keep wraps to `UINT_MAX - 1` and the sum wraps to the 3 left, so both
        // `AssertCountConsistency` pass: one failure, `count <= action_counts[action]`.
        VehicleCargoList::reassign(
            vehicle(rerouted),
            s,
            MoveToAction::MTA_KEEP,
            MoveToAction::MTA_DELIVER,
            5,
        );
        let cp = owner(nodes(rerouted)[0].shell);
        assert_eq!(
            failed_checks(|| (*vehicle(rerouted)).remove_from_meta(
                &*cp,
                MoveToAction::MTA_KEEP,
                5
            )),
            1
        );
        assert_eq!(fields(rerouted).count, 3);
        assert_eq!(
            fields(rerouted).action_counts[usize::from(MoveToAction::MTA_KEEP.to_underlying())],
            u32::MAX - 1
        );
        clean(rerouted);
    }
}

/// The list assertions the port restored, each reaching the native check at the
/// original's point, with the failures each original body gives. Runs in an isolated
/// child, the only process whose policy counts failed checks.
#[test]
fn list_assertions_reach_the_native_policy() {
    if crate::services_assert::isolate_test_check(
        "cargo_storage::tests::list_assertions_reach_the_native_policy",
        record_failed_check,
    ) {
        return;
    }
    let s = services();
    check_stage_and_append_list_assertions(&s);
    check_return_and_reroute_list_assertions(&s);
    assert_eq!(FAILED_CHECKS.get(), 0);
}

#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn canonical_packet_defaults_and_rectangular_map_coordinates() {
    let service = services();
    crate::map_func::fixture::set(
        crate::map_func::TileTypeAllocation {
            base: std::ptr::null(),
            extended: std::ptr::null(),
            count: 512 * 256,
            assertions: true,
        },
        9,
    );
    let shared = service.shared();
    // SAFETY: null selects default construction without reading an input packet.
    let packet = unsafe { openttd_rust_cargo_packet_new(std::ptr::null()) };
    // SAFETY: this test owns the live packet until its final destruction.
    let observed = unsafe { *packet };
    assert_eq!(observed.source_xy, u32::MAX);
    assert_eq!(observed.first_station, StationID::Invalid.base());
    assert_eq!(observed.next_hop, StationID::Invalid.base());
    assert_eq!(observed.source_id, Source::Invalid.base());
    assert_eq!(observed.count, 0);
    assert_eq!(observed.periods_in_transit, 0);
    assert_eq!(observed.feeder_share, 0);
    assert_eq!(observed.source_type, 0);
    assert_eq!(observed.in_vehicle, 0);
    assert_eq!((observed.travelled_x, observed.travelled_y), (0, 0));
    // A station transfer covers (20, 20) without travel in a vehicle.
    // SAFETY: the test owns the live packet and the installed rectangular map.
    unsafe {
        (*packet).update_loading_tile(shared, TileIndex::from_base(5 + 10 * 512));
        (*packet).update_unloading_tile(shared, TileIndex::from_base(20 + 30 * 512));
        (*packet).update_loading_tile(shared, TileIndex::from_base(40 + 50 * 512));
    }
    // SAFETY: the owned packet remains live; this read retains no borrow.
    let observed = unsafe { *packet };
    assert_eq!(observed.source_xy, 5 + 10 * 512);
    assert_eq!((observed.travelled_x, observed.travelled_y), (25, 30));
    // SAFETY: packet, service table and map remain live for the synchronous read.
    let distance =
        unsafe { openttd_rust_cargo_packet_distance(packet, &raw const service, 100 + 100 * 512) };
    assert_eq!(distance, 145);
    // Paid distance cannot exceed the direct source-to-destination distance.
    // SAFETY: the same packet, service table and map remain live.
    let distance =
        unsafe { openttd_rust_cargo_packet_distance(packet, &raw const service, 5 + 10 * 512) };
    assert_eq!(distance, 0);
    // SAFETY: this test destroys its owned packet exactly once, after all reads.
    unsafe { openttd_rust_cargo_packet_destroy(packet) };
}

#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn partial_reserve_load_return_and_feeder_rounding() {
    let s = services();
    let st = list(false);
    let veh = list(true);
    let next = [StationID::from_base(100)];
    // SAFETY: `st` and `veh` are live lists owned by this test until cleaned at the end.
    unsafe {
        append_to(st, station_cargo(17, 10, 23), 100);
        assert_eq!(
            StationCargoList::reserve(
                station(st),
                &s,
                7,
                vehicle(veh),
                &next,
                TileIndex::from_base(5)
            ),
            7
        );
        assert_eq!(fields(st).reserved_count, 7);
        assert_eq!(fields(st).count, 10);
        assert_eq!(fields(veh).action_counts, [0, 0, 0, 7]);
        assert_eq!(fields(veh).feeder_share, 9);
        assert_eq!(
            StationCargoList::load(
                station(st),
                &s,
                3,
                vehicle(veh),
                &next,
                TileIndex::from_base(5)
            ),
            3
        );
        assert_eq!(fields(veh).action_counts, [0, 0, 3, 4]);
        assert_eq!(
            VehicleCargoList::return_(
                vehicle(veh),
                &s,
                4,
                station(st),
                StationID::from_base(100),
                TileIndex::from_base(5)
            ),
            4
        );
        assert_eq!(fields(veh).count, 3);
        assert_eq!(fields(st).count, 14);
        assert_eq!(fields(st).reserved_count, 0);
        clean(veh);
        clean(st);
    }
}

/// The live payment `stage` and `CargoDelivery` pay through, its tables, and what its
/// leaves saw.
mod payment {
    use super::*;
    use crate::cargo_payment::CargoPayment;
    #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
    thread_local! {
        /// The list whose total the income callback reads.
        pub(super) static LIST: Cell<*mut CargoList> = const { Cell::new(std::ptr::null_mut()) };
        /// Each income callback: final delivery, pieces, the list's total at the call.
        pub(super) static INCOME: RefCell<Vec<(bool, u32, u32)>> = const { RefCell::new(Vec::new()) };
        /// Whether the final delivery's `Station::Get` was called.
        pub(super) static DELIVERY: Cell<bool> = const { Cell::new(false) };
        static STATION: Cell<*mut crate::station_service::Service> = const { Cell::new(std::ptr::null_mut()) };
        static FINANCES: Cell<*mut crate::company::Finances> = const { Cell::new(std::ptr::null_mut()) };
        static TOWN: Cell<*mut crate::town::State> = const { Cell::new(std::ptr::null_mut()) };
        static SUBSIDIES: Cell<*const crate::subsidy::Services> = const { Cell::new(std::ptr::null()) };
        static CATCHMENT: Cell<*const crate::station::CatchmentServices> = const { Cell::new(std::ptr::null()) };
        /// `_settings_game.economy.feeder_payment_share`.
        static FEEDER_PAYMENT_SHARE: Cell<u8> = const { Cell::new(100) };
        /// The spec's `transit_periods`.
        static TRANSIT_PERIODS: Cell<[u8; 2]> = const { Cell::new([0, 0]) };
    }
    extern "C" fn registry_spec(_: u8) -> *const crate::cargotype::CargoSpec {
        std::ptr::null()
    }
    /// A valid spec.
    extern "C" fn bitnum(_: *const crate::cargotype::CargoSpec) -> u8 {
        0
    }
    /// The profit callback is enabled.
    extern "C" fn callback_mask(_: *const crate::cargotype::CargoSpec) -> u8 {
        crate::newgrf_callbacks::CargoCallbackMasks::from_element(
            crate::newgrf_callbacks::CargoCallbackMask::ProfitCalc,
        )
        .base()
    }
    /// Payment 1024 and the profit callback answering 7: `1024 * 7 * pieces / 8192`.
    extern "C" fn current_payment(_: *const crate::cargotype::CargoSpec) -> i64 {
        1024
    }
    extern "C" fn transit_periods(_: *const crate::cargotype::CargoSpec) -> *const [u8; 2] {
        TRANSIT_PERIODS.with(Cell::as_ptr)
    }
    #[expect(
        unsafe_code,
        reason = "the fixture builds, reads or frees raw lists, packets and records"
    )]
    /// The profit callback's group, answering 7.
    extern "C" fn callback(
        _: *const crate::newgrf_spritegroup::SpriteGroup,
        ro: *mut crate::newgrf_spritegroup::ResolverObject,
    ) -> crate::newgrf_spritegroup::ResultValue {
        // SAFETY: the sprite-group resolver passes a live `ResolverObject` for this callback.
        let var18 = unsafe { (*ro).callback_param2 };
        // Reentry observes the list before Stage's action count commit, and after final
        // delivery's metadata removal, as the native payment getters did.
        // SAFETY: `LIST` points to the test's live vehicle `CargoList` for the duration of the call.
        let total = unsafe { (*LIST.get()).fields.count };
        INCOME.with(|calls| {
            calls
                .borrow_mut()
                .push((DELIVERY.get(), (var18 >> 16) & 0xFF, total));
        });
        crate::newgrf_spritegroup::ResolverResult::CallbackResult(7).into()
    }
    const CALLBACK_TABLE: crate::newgrf_spritegroup::Services =
        crate::newgrf_spritegroup::native_table(callback);
    extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
        &CALLBACK_TABLE
    }
    extern "C" fn grffile(_: *const crate::cargotype::CargoSpec) -> *const crate::newgrf::GRFFile {
        std::ptr::null()
    }
    extern "C" fn group(
        _: *const crate::cargotype::CargoSpec,
    ) -> *const crate::newgrf_spritegroup::SpriteGroup {
        crate::newgrf_spritegroup::native_group()
    }
    extern "C" fn town_acceptance_effect(_: *const crate::cargotype::CargoSpec) -> u8 {
        0
    }
    extern "C" fn payment_state(payment: *mut NativePayment) -> *mut CargoPayment {
        payment.cast()
    }
    extern "C" fn subsidies() -> *const crate::subsidy::Services {
        SUBSIDIES.get()
    }
    /// `Station::Get(200)`: the fixture's station.
    extern "C" fn station(id: u16) -> crate::station_service::LoadingStation {
        assert_eq!(id, 200);
        DELIVERY.set(true);
        crate::station_service::LoadingStation {
            native: std::ptr::dangling_mut(),
            base: std::ptr::dangling_mut(),
            state: STATION.get(),
        }
    }
    extern "C" fn no_source_flag(_: Source, _: crate::subsidy_type::PartOfSubsidy) -> bool {
        false
    }
    extern "C" fn station_catchment() -> *const crate::station::CatchmentServices {
        CATCHMENT.get()
    }
    extern "C" fn station_town(
        _: *const crate::station::Station,
    ) -> *const crate::town_type::TownHandle {
        std::ptr::dangling()
    }
    extern "C" fn town_owner(_: *const crate::town_type::TownHandle) -> *mut crate::town::State {
        TOWN.get()
    }
    extern "C" fn town_id(_: *const crate::town_type::TownHandle) -> u16 {
        0
    }

    /// The storage table `s` with the payment's tables and the shared table the transfer
    /// reads the feeder share through, and a payment by a fresh front
    /// record that last visited station 200. Station 200 always accepts cargo 0 and has no
    /// industry near.
    #[expect(
        unsafe_code,
        reason = "the fixture builds, reads or frees raw lists, packets and records"
    )]
    pub(super) fn fixture(
        s: &Services,
    ) -> (
        Services,
        *mut CargoPayment,
        *mut crate::vehicle_base::VehicleRecord,
    ) {
        INCOME.with(|calls| calls.borrow_mut().clear());
        DELIVERY.set(false);
        let settings: &'static _ = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            feeder_payment_share: FEEDER_PAYMENT_SHARE.with(Cell::as_ptr),
            ..crate::settings_type::SettingAddresses::NULL
        }));
        let mut shared = crate::services::fixture(std::ptr::null_mut(), draw);
        shared.settings = settings;
        shared.station_catchment = station_catchment;
        shared.town_owner = town_owner;
        shared.sprite_groups = sprite_groups;
        let shared: &'static crate::services::Services = Box::leak(Box::new(shared));
        CATCHMENT.set(Box::leak(Box::new(crate::station::CatchmentServices {
            shared,
            ..crate::test_tables::CATCHMENT
        })));
        SUBSIDIES.set(Box::leak(Box::new(crate::subsidy::Services {
            shared,
            has_source_flag: no_source_flag,
            ..crate::test_tables::SUBSIDY
        })));
        let owner = crate::station_service::create();
        // SAFETY: `owner` is the live station service created directly above.
        unsafe {
            (*crate::station_service::openttd_rust_station_service_fields(owner)).always_accepted =
                1;
        }
        STATION.set(owner);
        // Company 0, whose finances the delivery counts.
        let companies = crate::test_kit::TestCompanies::new().leak();
        FINANCES.set(
            companies
                .add(crate::company_type::CompanyID::from_base(0), |_| {})
                .finances(),
        );
        TOWN.set(crate::town::openttd_rust_town_new());
        let mut registry = crate::cargo_registry::TEST_TABLE;
        registry.spec = registry_spec;
        registry.bitnum = bitnum;
        registry.callback_mask = callback_mask;
        registry.current_payment = current_payment;
        registry.transit_periods = transit_periods;
        registry.shared = shared;
        registry.grffile = grffile;
        registry.group = group;
        registry.town_acceptance_effect = town_acceptance_effect;
        let registry: &'static _ = Box::leak(Box::new(registry));
        let finance: &'static _ = Box::leak(Box::new(crate::company::FinanceServices {
            pool: companies.slot(),
            ..crate::test_tables::FINANCE
        }));
        let resolver: &'static _ =
            Box::leak(Box::new(crate::industry::resolver::ResolverServices {
                shared,
                town_id,
                ..crate::test_tables::INDUSTRY_RESOLVER
            }));
        let stations: &'static _ = Box::leak(Box::new(crate::station_service::World {
            station,
            ..crate::test_tables::STATION_WORLD
        }));
        let payment: &'static _ = Box::leak(Box::new(crate::cargo_payment::Services {
            finance,
            registry,
            resolver,
            shared,
            station_town,
            stations,
            subsidies,
            ..crate::test_tables::CARGO
        }));
        let front = crate::vehicle_base::VehicleRecord::new(
            std::ptr::dangling_mut(),
            crate::vehicle_type::VehicleType::VEH_TRAIN,
        );
        // Company 0's vehicle at station 200.
        // SAFETY: `front` is the live vehicle record created directly above.
        unsafe {
            (*front).owner = crate::company_type::CompanyID::from_base(0);
            (*front).last_station_visited = StationID::from_base(200);
        }
        let state = crate::cargo_payment::openttd_rust_cargo_payment_new(front.cast());
        (
            Services {
                payment,
                payment_state,
                shared,
                ..*s
            },
            state,
            front,
        )
    }
    /// The finances' delivered count of cargo 0.
    #[expect(unsafe_code, reason = "reads the fixture's live finances")]
    pub(super) fn delivered() -> u32 {
        crate::raw_field::read_field!(FINANCES.get(), cur_economy.delivered_cargo[0])
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn stage_order_and_payment_getter_reentry() {
    let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
    let (service, state, front) = payment::fixture(&services());
    let veh = list(true);
    let st = list(false);
    payment::LIST.set(veh);
    let mut map = FlowStatMap::default();
    for (origin, via) in [(10, 100), (11, 200), (12, 300)] {
        map.emplace(
            StationID::from_base(origin),
            crate::cargo_flow::FlowStat::new(StationID::from_base(via), 1, false),
        );
    }
    let flows = Box::into_raw(Box::new(map));
    let native: *mut crate::cargo_payment::NativePayment = state.cast();
    // SAFETY: `veh`, `st`, `flows`, `state`, and `front` are live allocations owned by this test until freed below.
    unsafe {
        for first in [10, 11, 12] {
            keep(veh, &service, cargo(8, first, 0));
        }
        let next = [StationID::from_base(100)];
        let args = StageArgs {
            accepted: true,
            current_station: StationID::from_base(200),
            next_station: &next,
            unload_type: OrderUnloadType::UnloadIfPossible,
            ge: flows.cast(),
            cargo: CargoType::from_base(0),
            payment: native,
            current_tile: TileIndex::from_base(5),
        };
        assert!(VehicleCargoList::stage(vehicle(veh), &service, &args));
        assert_eq!(fields(veh).action_counts, [8, 8, 8, 0]);
        let order: Vec<u16> = nodes(veh)
            .iter()
            .map(|node| packet(node.shell).first_station)
            .collect();
        assert_eq!(order, [12, 11, 10]);
        // The transfer of 8 at distance 0 earns `1024 * 7 * 8 / 8192`, all of it shared.
        assert_eq!(fields(veh).feeder_share, 7);
        assert_eq!((*state).fields.visual_transfer, 7);
        // A transfer delivers nothing.
        assert!(!payment::DELIVERY.get());
        assert!(crate::cargo_payment::cargo_delivery_destinations_is_empty());
        assert_eq!(
            VehicleCargoList::unload(
                vehicle(veh),
                &service,
                12,
                station(st),
                CargoType::from_base(0),
                native,
                TileIndex::from_base(5)
            ),
            12
        );
        assert_eq!(fields(veh).action_counts, [0, 4, 8, 0]);
        assert_eq!(fields(st).count, 8);
        payment::INCOME.with(|calls| {
            assert_eq!(*calls.borrow(), [(false, 8, 24), (true, 4, 12)]);
        });
        // The station always accepts: all 4 delivered, earning `1024 * 7 * 4 / 8192`, and
        // no industry is near to receive any.
        assert_eq!(payment::delivered(), 4);
        assert!(crate::cargo_payment::cargo_delivery_destinations_is_empty());
        assert_eq!(
            ((*state).fields.route_profit, (*state).fields.visual_profit),
            (3, 3)
        );
        clean(veh);
        clean(st);
        drop(Box::from_raw(flows));
        crate::cargo_payment::openttd_rust_cargo_payment_destroy(state, std::ptr::null(), 1);
        crate::vehicle_base::openttd_rust_vehicle_record_delete(front);
    }
}
#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn same_list_reroute_and_partial_packet_identity() {
    let s = services();
    // SAFETY: each list, flow map, and packet is owned by this test and remains live until cleaned or freed.
    unsafe {
        for via in [10_u16, 90] {
            let flows = flow_fixture(via);
            let st = list(false);
            append_to(st, station_cargo(8, 10, 0), 70);
            append_to(st, station_cargo(8, 11, 0), 70);
            assert_eq!(
                StationCargoList::reroute(
                    station(st),
                    &s,
                    10,
                    station(st),
                    StationID::from_base(70),
                    StationID::Invalid,
                    flows.cast()
                ),
                10
            );
            let selected: u32 = nodes(st)
                .iter()
                .filter(|node| node.key == StationID::from_base(via))
                .map(|node| u32::from(packet(node.shell).count))
                .sum();
            assert_eq!(selected, 10);
            assert_eq!(fields(st).count, 16);
            clean(st);
            drop(Box::from_raw(flows));
        }
        let veh = list(true);
        let original = cargo(8, 10, 0);
        (*owner(original)).next_hop = 70;
        keep(veh, &s, original);
        (*veh).fields.action_counts = [8, 0, 0, 0];
        let via = 90_u16;
        let flows = flow_fixture(via);
        assert_eq!(
            VehicleCargoList::reroute(
                vehicle(veh),
                &s,
                3,
                vehicle(veh),
                StationID::from_base(70),
                StationID::Invalid,
                flows.cast()
            ),
            3
        );
        assert_eq!((*owner(original)).next_hop, 90);
        assert_eq!(packet(nodes(veh)[0].shell).next_hop, 70);
        assert_eq!(fields(veh).action_counts, [8, 0, 0, 0]);
        clean(veh);
        drop(Box::from_raw(flows));
    }
}
#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn merge_age_invalidation_and_pool_failure_fallback() {
    let s = services();
    // SAFETY: `st`, `veh`, and `destination` are live lists owned by this test until cleaned at the end.
    unsafe {
        let st = list(false);
        let veh = list(true);
        append_to(st, station_cargo(8, 10, 3), 100);
        append_to(st, station_cargo(9, 10, 4), 100);
        assert_eq!(nodes(st).len(), 1);
        let next = [StationID::from_base(100)];
        StationCargoList::load(
            station(st),
            &s,
            17,
            vehicle(veh),
            &next,
            TileIndex::from_base(5),
        );
        VehicleCargoList::age_cargo::<false>(vehicle(veh), &s);
        assert_eq!(fields(veh).cargo_periods_in_transit, 51);
        CargoPacket::invalidate_all_from_source(
            &s,
            Source::industry(crate::industry_type::IndustryID::from_base(9)),
        );
        assert_eq!(
            packet(nodes(veh)[0].shell).source_id,
            Source::Invalid.base()
        );
        ALLOCATE.with(|flag| flag.set(false));
        let destination = list(true);
        assert_eq!(
            VehicleCargoList::shift(vehicle(veh), &s, 3, vehicle(destination)),
            3
        );
        assert_eq!(fields(veh).count, 0);
        assert_eq!(fields(destination).count, 17); // original whole-packet fallback
        ALLOCATE.with(|flag| flag.set(true));
        clean(destination);
        clean(veh);
        clean(st);
    }
}
#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn all_forced_unloading_selectors() {
    let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
    let (s, state, front) = payment::fixture(&services());
    for (unload_type, action) in [
        (OrderUnloadType::NoUnload, MoveToAction::MTA_KEEP),
        (OrderUnloadType::Unload, MoveToAction::MTA_DELIVER),
        (OrderUnloadType::Transfer, MoveToAction::MTA_TRANSFER),
    ] {
        let veh = list(true);
        payment::LIST.set(veh);
        // SAFETY: `veh`, `state`, and `front` are live allocations owned by this test until cleaned or freed.
        unsafe {
            keep(veh, &s, cargo(8, 10, 0));
            let args = StageArgs {
                accepted: true,
                current_station: StationID::from_base(200),
                next_station: &[],
                unload_type,
                ge: std::ptr::null(),
                cargo: CargoType::from_base(0),
                payment: state.cast(),
                current_tile: TileIndex::from_base(5),
            };
            VehicleCargoList::stage(vehicle(veh), &s, &args);
            let meta = fields(veh);
            assert_eq!(meta.action_counts[usize::from(action.to_underlying())], 8);
            assert_eq!(meta.action_counts.iter().sum::<u32>(), 8);
            clean(veh);
        }
    }
    // SAFETY: `state` and `front` were allocated by `payment::fixture` and are freed once here.
    unsafe {
        crate::cargo_payment::openttd_rust_cargo_payment_destroy(state, std::ptr::null(), 1);
        crate::vehicle_base::openttd_rust_vehicle_record_delete(front);
    }
}

/// `StationCargoList::Truncate` with a per-source map. Four packets from origins 10 and
/// 11, of 1, 5, 3 and 2 units, 8 of 11 to move, so a draw below 3 skips a packet. The
/// first loop skips the packets of 10 (1), 10 (3) and 11 (2), counting them, and removes
/// 11 (5); the second removes 10 (1), subtracting all of it, and reduces 10 (3) by the 2
/// left, subtracting those, and returns. The map holds what is left by origin.
#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn truncate_fills_the_per_source_map() {
    let s = services();
    // SAFETY: `st` is a live station list owned by this test until cleaned at the end.
    unsafe {
        let st = list(false);
        for (count, first, via) in [(1, 10, 100), (5, 11, 200), (3, 10, 300), (2, 11, 400)] {
            append_to(st, station_cargo(count, first, 0), via);
        }
        // `RandomRange(11)` scales a draw: 0 gives 0, `UINT32_MAX` gives 10.
        DRAWS.with(|draws| {
            *draws.borrow_mut() = vec![0, u32::MAX, 0, 0, u32::MAX, u32::MAX];
        });
        let mut map = StationCargoAmountMap::new();
        assert_eq!(
            StationCargoList::truncate(station(st), &s, 8, Some(&mut map)),
            8
        );
        DRAWS.with(|draws| assert!(draws.borrow().is_empty()));
        assert_eq!(
            map.into_iter().collect::<Vec<_>>(),
            [(StationID::from_base(10), 1), (StationID::from_base(11), 2)]
        );
        assert_eq!(counts_and_keys(st), [(1, 300), (2, 400)]);
        assert_eq!(fields(st).count, 3);
        clean(st);
    }
}

/// One train part: its shell-side cargo fields and its canonical record.
struct Part {
    id: u8,
    list: *mut CargoList,
    cargo: u8,
    record: *mut crate::vehicle_base::VehicleRecord,
    train: *mut crate::train_state::TrainState,
}
/// The part whose record is `v`, borrowed only for the caller's synchronous scope.
///
/// The caller must ensure no write to the `Part` occurs while the returned reference is live.
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
unsafe fn part_of<'a>(v: *mut crate::vehicle_base::VehicleRecord) -> &'a Part {
    // SAFETY: `v` belongs to a live `OwnedPart` whose raw heap pointer is stored as its shell,
    // and the caller limits this borrow to a synchronous read with no concurrent writes.
    unsafe { &*VehicleRef::of(v).shell().cast::<Part>() }
}
/// `v->cargo`, the read the typed path makes once for each part it visits.
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
unsafe extern "C" fn capacity_owner(
    v: *mut crate::vehicle_base::VehicleRecord,
) -> *const VehicleCargoList {
    // SAFETY: the caller guarantees `v` is a live record created by `part`, and this borrow
    // ends before returning with no concurrent writes.
    let part = unsafe { part_of(v) };
    CAPACITY_CALLS.with(|calls| calls.borrow_mut().push(("read", part.id)));
    vehicle(part.list)
}
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
unsafe extern "C" fn capacity_cargo_type(v: *mut crate::vehicle_base::VehicleRecord) -> u8 {
    // SAFETY: the caller guarantees `v` is a live record created by `part`, and this borrow
    // ends before returning with no concurrent writes.
    unsafe { part_of(v) }.cargo
}
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static STORAGE: Cell<*const Services> = const { Cell::new(std::ptr::null()) };
}
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
unsafe extern "C" fn capacity_storage() -> *const Services {
    STORAGE.get()
}
/// The vehicle resolver the two autoreplace bodies read `v->cargo` and the storage through.
fn capacity_services(s: &Services) -> crate::newgrf_vehicle::Services {
    STORAGE.set(s);
    crate::newgrf_vehicle::test_table_with_members(
        crate::test_tables::unreachable1,
        capacity_cargo_type,
        crate::test_tables::unreachable1,
        capacity_owner,
    )
    .with_cargo_storage(capacity_storage)
}
/// Owns a heap-allocated [`Part`] and its linked `CargoList`, `VehicleRecord`, and `TrainState`
/// via raw pointers so moving the wrapper does not alias the shell pointer published in the record.
struct OwnedPart(*mut Part);

impl OwnedPart {
    #[expect(
        unsafe_code,
        reason = "the fixture builds, reads or frees raw lists, packets and records"
    )]
    fn list(&self) -> *mut CargoList {
        // SAFETY: `self.0` stays live until `Drop` with no concurrent writes.
        unsafe { (*self.0).list }
    }

    #[expect(
        unsafe_code,
        reason = "the fixture builds, reads or frees raw lists, packets and records"
    )]
    fn record(&self) -> *mut crate::vehicle_base::VehicleRecord {
        // SAFETY: `self.0` stays live until `Drop` with no concurrent writes.
        unsafe { (*self.0).record }
    }

    fn head(&self) -> VehicleRef {
        VehicleRef::of(self.record())
    }

    #[expect(
        unsafe_code,
        reason = "the fixture builds, reads or frees raw lists, packets and records"
    )]
    fn set_id(&self, id: u8) {
        // SAFETY: `self.0` stays live until `Drop`, with no active shared borrow.
        unsafe { (*self.0).id = id };
    }

    #[expect(
        unsafe_code,
        reason = "the fixture builds, reads or frees raw lists, packets and records"
    )]
    fn set_cargo(&self, cargo: u8) {
        // SAFETY: `self.0` stays live until `Drop`, with no active shared borrow.
        unsafe { (*self.0).cargo = cargo };
    }
}

impl Drop for OwnedPart {
    #[expect(
        unsafe_code,
        reason = "the fixture builds, reads or frees raw lists, packets and records"
    )]
    fn drop(&mut self) {
        // SAFETY: `self.0` owns live `Part`, `CargoList`, `VehicleRecord`, and `TrainState`
        // allocations. Reclaim `train` and `self.0` only after `VehicleRecord::delete` destroys
        // the record referencing them.
        unsafe {
            let list = (*self.0).list;
            let record = (*self.0).record;
            let train = (*self.0).train;
            clean(list);
            crate::vehicle_base::VehicleRecord::delete(record);
            drop(Box::from_raw(train));
            drop(Box::from_raw(self.0));
        }
    }
}
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn part(cap: u16) -> OwnedPart {
    let train = Box::into_raw(Box::default());
    let ptr = Box::into_raw(Box::new(Part {
        id: 0,
        list: list(true),
        cargo: 0,
        record: std::ptr::null_mut(),
        train,
    }));
    let record = crate::vehicle_base::VehicleRecord::new(
        ptr.cast(),
        crate::vehicle_type::VehicleType::VEH_TRAIN,
    );
    VehicleRef::of(record).set_cargo_cap(cap);
    // SAFETY: `ptr`, `record`, and `train` were just allocated and remain exclusively owned by
    // the returned `OwnedPart`.
    unsafe {
        (*ptr).record = record;
        (*record).train = train;
    }
    OwnedPart(ptr)
}
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn link(parts: &[OwnedPart]) {
    for pair in parts.windows(2) {
        // SAFETY: every element in `parts` owns a live vehicle record.
        unsafe { crate::vehicle_base::set_next(pair[0].record(), pair[1].record()) };
    }
}
fn articulate(part: &OwnedPart) {
    let v = part.head();
    v.set_subtype(crate::base_bitset_type::set_u8(
        v.subtype(),
        crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_ARTICULATED_PART.to_underlying(),
    ));
}
fn front_engine(part: &OwnedPart) {
    let v = part.head();
    v.set_subtype(crate::base_bitset_type::set_u8(
        v.subtype(),
        crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_FRONT.to_underlying(),
    ));
}
#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn destination_count_keeps_empty_imported_keys() {
    // SAFETY: `st` is a live station list owned by this test until cleaned at the end.
    unsafe {
        let st = list(false);
        openttd_rust_cargo_list_insert(st, 100, std::ptr::null_mut());
        openttd_rust_cargo_list_insert(st, 200, std::ptr::null_mut());
        openttd_rust_cargo_list_insert(st, 100, std::ptr::null_mut());
        assert_eq!(openttd_rust_cargo_list_key_count(st), 2);
        assert_eq!(openttd_rust_cargo_list_count(st), 0);
        assert!(!(*station(st)).has_cargo_for(&[]));
        assert!(
            (*station(st)).has_cargo_for(&[StationID::from_base(200), StationID::from_base(100)])
        );
        openttd_rust_cargo_list_insert(st, StationID::Invalid.base(), std::ptr::null_mut());
        assert_eq!(openttd_rust_cargo_list_key_count(st), 3);
        assert!((*station(st)).has_cargo_for(&[]));
        openttd_rust_cargo_list_clear(st);
        assert_eq!(openttd_rust_cargo_list_key_count(st), 0);
        clean(st);
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn capacity_autoreplace_single_engine_skips_foreign_parts_in_order() {
    let service = services();
    let resolver = capacity_services(&service);
    let source: Vec<_> = (0..5).map(|_| part(1)).collect();
    let destination: Vec<_> = (0..5).map(|_| part(1)).collect();
    for parts in [&source, &destination] {
        link(parts);
        let (front, rear) = (parts[0].record(), parts[4].record());
        // SAFETY: `front` and `rear` are live records in `parts`, and `(*front).train` points to
        // its raw-owned `TrainState`.
        unsafe { (*(*front).train).other_multiheaded_part = rear };
        articulate(&parts[1]);
        articulate(&parts[3]);
    }
    for (index, entry) in source.iter().enumerate() {
        entry.set_id(u8::try_from(index).unwrap() + 1);
    }
    for (index, entry) in destination.iter().enumerate() {
        entry.set_id(u8::try_from(index).unwrap() + 11);
    }
    // SAFETY: every part in `source` and `destination` owns live records and lists until dropped.
    unsafe {
        for (index, entry) in source.iter().enumerate() {
            keep(
                entry.list(),
                &service,
                cargo(1, u16::try_from(index).unwrap() + 10, 0),
            );
        }
        CAPACITY_CALLS.with(|calls| calls.borrow_mut().clear());
        assert!(!transfer_cargo(
            source[0].head(),
            destination[0].head(),
            false,
            &resolver
        ));
        assert_eq!(
            source
                .iter()
                .map(|entry| fields(entry.list()).count)
                .collect::<Vec<_>>(),
            [0, 0, 1, 1, 0]
        );
        assert_eq!(
            destination
                .iter()
                .map(|entry| fields(entry.list()).count)
                .collect::<Vec<_>>(),
            [1, 1, 0, 0, 1]
        );
        // Foreign engines skip to after their last articulated part: 3 skips 4, 13 skips 14.
        CAPACITY_CALLS.with(|calls| {
            assert_eq!(
                calls.borrow().iter().map(|&(_, id)| id).collect::<Vec<_>>(),
                [1, 11, 2, 11, 12, 3, 5, 11, 12, 13, 15]
            );
        });
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "the fixture builds, reads or frees raw lists, packets and records"
)]
fn capacity_shrink_and_autoreplace_consist_transfer() {
    let service = services();
    let resolver = capacity_services(&service);
    let source = [part(3), part(6)];
    link(&source);
    // SAFETY: every part in `source` and `replacement` owns live records and lists until dropped.
    unsafe {
        keep(source[0].list(), &service, cargo(8, 10, 8));
        keep(source[1].list(), &service, cargo(1, 11, 1));
        check_cargo_capacity(Some(source[0].head()), &resolver);
        assert_eq!(fields(source[0].list()).count, 3);
        assert_eq!(fields(source[1].list()).count, 6);
        let replacement = [part(4), part(4)];
        link(&replacement);
        // `TransferCargo` of a chain asserts that the new head is a primary vehicle.
        front_engine(&replacement[0]);
        assert!(transfer_cargo(
            source[0].head(),
            replacement[0].head(),
            true,
            &resolver
        ));
        assert_eq!(fields(source[0].list()).count, 0);
        assert_eq!(fields(source[1].list()).count, 1);
        assert_eq!(fields(replacement[0].list()).count, 4);
        assert_eq!(fields(replacement[1].list()).count, 4);
        replacement[0].head().set_cargo_cap(2);
        replacement[1].set_cargo(1);
        check_cargo_capacity(Some(replacement[0].head()), &resolver);
        assert_eq!(fields(replacement[0].list()).count, 2);
        assert_eq!(fields(replacement[1].list()).count, 4);
    }
}
