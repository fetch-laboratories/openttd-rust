/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Unit tests for the vehicle scheduler: the post-`Tick` body, pool traversal against the
//! unchanged `PoolIterator` oracle, and day/tick dispatch.

/// The body after `Tick` over two live records, a part and its front, with recording sound,
/// cargo-list and packet leaves. Each test asserts the stores and calls the original makes.
mod post_tick {
    use super::super::*;
    use crate::newgrf_sound::VehicleSoundEvent;
    use crate::vehicle_base::VehicleRecord;
    use std::cell::RefCell;
    use std::ptr::{null, null_mut};

    const TRAIN: VehicleType = VehicleType::VEH_TRAIN;
    const ROAD: VehicleType = VehicleType::VEH_ROAD;
    const SHIP: VehicleType = VehicleType::VEH_SHIP;
    const AIRCRAFT: VehicleType = VehicleType::VEH_AIRCRAFT;
    /// `GVSF_FRONT` and `GVSF_ENGINE` as subtype bits.
    const FRONT: u8 = crate::base_bitset_type::set_u8(
        0,
        crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_FRONT.to_underlying(),
    );
    const ENGINE: u8 = crate::base_bitset_type::set_u8(
        0,
        crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_ENGINE.to_underlying(),
    );
    const CRASHED: VehStates = VehStates::from_element(VehState::Crashed);
    const HIDDEN: VehStates = VehStates::from_element(VehState::Hidden);
    const STOPPED: VehStates = VehStates::from_element(VehState::Stopped);

    /// What the recording leaves saw, and how the running sound changes the records.
    struct Observed {
        events: Vec<&'static str>,
        running: Option<bool>,
        sound_changes: u8,
        packet_reloads: bool,
        cargo: *mut cargo_storage::VehicleCargoList,
        packet: cargo_storage::CargoPacket,
        part: *mut VehicleRecord,
        front: *mut VehicleRecord,
    }
    #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
    thread_local! {
        static OBSERVED: RefCell<Observed> = const {
            RefCell::new(Observed {
                events: Vec::new(),
                running: None,
                sound_changes: 0,
                packet_reloads: false,
                cargo: null_mut(),
                packet: cargo_storage::CargoPacket {
                    feeder_share: 0,
                    source_xy: 0,
                    count: 1,
                    periods_in_transit: 0,
                    first_station: 0,
                    next_hop: 0,
                    source_id: 0,
                    travelled_x: 0,
                    travelled_y: 0,
                    source_type: 0,
                    in_vehicle: 1,
                },
                part: null_mut(),
                front: null_mut(),
            })
        };
    }
    fn observed<T>(f: impl FnOnce(&mut Observed) -> T) -> T {
        OBSERVED.with(|o| f(&mut o.borrow_mut()))
    }

    /// A part of type `kind` and its front of type `front_kind`, with the original
    /// constructor defaults; the part's own members start as the old fixture's cells did.
    struct Pair {
        part: *mut VehicleRecord,
        front: *mut VehicleRecord,
    }
    impl Pair {
        #[expect(
            unsafe_code,
            reason = "initializes fields on the fresh part VehicleRecord"
        )]
        fn new(kind: VehicleType, front_kind: VehicleType) -> Self {
            let part = VehicleRecord::new(null_mut(), kind);
            let front = VehicleRecord::new(null_mut(), front_kind);
            // SAFETY: Both fresh records; the part's chain starts at the front.
            unsafe {
                (*part).first = front;
                (*part).cargo_age_counter = 9;
                (*part).tick_counter = 1;
            }
            VehicleRef::of(part).set_subtype(FRONT);
            observed(|o| {
                o.events.clear();
                o.running = None;
                o.sound_changes = 0;
                o.packet_reloads = false;
                o.cargo = null_mut();
                o.packet.periods_in_transit = 0;
                o.part = part;
                o.front = front;
            });
            Self { part, front }
        }
        #[expect(
            unsafe_code,
            reason = "borrows the pair's live part VehicleRecord mutably"
        )]
        fn part(&mut self) -> &mut VehicleRecord {
            // SAFETY: The pair's live record; no other reference to it is live.
            unsafe { &mut *self.part }
        }
        fn part_ref(&self) -> VehicleRef {
            VehicleRef::of(self.part)
        }
        #[expect(
            unsafe_code,
            reason = "borrows the pair's live front VehicleRecord mutably"
        )]
        fn front(&mut self) -> &mut VehicleRecord {
            // SAFETY: As `part`.
            unsafe { &mut *self.front }
        }
        /// Run the body after `Tick` over the part.
        fn run(&self) {
            let cargo_services = cargo_services();
            let tables = Tables {
                cargo: &raw const cargo_services,
                ..null_tables()
            };
            let vs = VehicleServices {
                play_vehicle_sound: sound,
                ..crate::test_tables::VEHICLE
            };
            let newgrf = newgrf_vehicle::TEST_TABLE.with_cargo(cargo_owner);
            after_tick::<false>(&tables, &vs, &newgrf, VehicleRef::of(self.part));
        }
    }
    impl Drop for Pair {
        #[expect(
            unsafe_code,
            reason = "deletes the pair's part and front VehicleRecord allocations"
        )]
        fn drop(&mut self) {
            // SAFETY: The pair's records, released once.
            unsafe {
                VehicleRecord::delete(self.part);
                VehicleRecord::delete(self.front);
            }
        }
    }
    pub(super) fn null_tables() -> Tables {
        Tables {
            cargo: null(),
            group: null(),
            loading: null(),
            refit_cost: null_mut(),
            refit_temporary: null_mut(),
            road_slot: null_mut(),
            scheduler: null(),
            station: null(),
            transaction: null(),
            visits: null(),
        }
    }

    #[expect(
        unsafe_code,
        reason = "implements the unsafe extern C cargo-owner test callback"
    )]
    unsafe extern "C" fn cargo_owner(
        v: *mut VehicleRecord,
    ) -> *const cargo_storage::VehicleCargoList {
        observed(|o| {
            assert_eq!(v, o.part);
            o.events.push("age-owner");
            o.cargo
        })
    }
    /// `PlayVehicleSound`. The running sound applies the test's change to the records.
    #[expect(
        unsafe_code,
        reason = "mutates the pair's live part and front VehicleRecord fields"
    )]
    extern "C" fn sound(v: VehicleRef, event: VehicleSoundEvent) -> bool {
        observed(|o| {
            assert_eq!(v.0.as_ptr(), o.part);
            if event != SoundEvent::VSE_RUNNING {
                assert!(event == SoundEvent::VSE_RUNNING_16 || event == SoundEvent::VSE_STOPPED_16);
                o.events.push("periodic-sound");
                o.running = Some(event == SoundEvent::VSE_RUNNING_16);
                return;
            }
            o.events.push("running-sound");
            // SAFETY: The pair's live records; no reference to them is live.
            let (part, front) = unsafe { (&mut *o.part, &mut *o.front) };
            match o.sound_changes {
                1 => {
                    front.cur_speed = 0;
                    part.tick_counter = 0;
                    front.vehstatus = STOPPED;
                }
                2 => {
                    front.cur_speed = 3;
                    part.tick_counter = 0;
                    front.vehstatus = STOPPED;
                }
                3 => part.tick_counter = 1,
                _ => {}
            }
        });
        false
    }
    /// The cargo list's packet lookup; a reloading packet changes the part's period.
    #[expect(
        unsafe_code,
        reason = "updates cached_cargo_age_period on the live part VehicleRecord"
    )]
    extern "C" fn packet(
        _: *mut cargo_storage::NativeCargoPacket,
    ) -> *mut cargo_storage::CargoPacket {
        observed(|o| {
            if o.packet_reloads {
                // SAFETY: The pair's live part; no reference to it is live.
                unsafe { (*o.part).cached_cargo_age_period = 17 };
                o.events.push("age-packet");
            }
            &raw mut o.packet
        })
    }
    extern "C" fn can_allocate() -> u8 {
        1
    }
    extern "C" fn create(
        _: *const cargo_storage::CargoPacket,
    ) -> *mut cargo_storage::NativeCargoPacket {
        null_mut()
    }
    extern "C" fn flow_map(
        _: *const crate::station_base::GoodsEntry,
    ) -> *mut crate::cargo_flow::FlowStatMap {
        null_mut()
    }
    extern "C" fn packet_next(
        _: *mut cargo_storage::NativeCargoPacket,
    ) -> *mut cargo_storage::NativeCargoPacket {
        null_mut()
    }
    pub(super) fn cargo_services() -> cargo_storage::Services {
        cargo_storage::Services {
            can_allocate,
            create,
            destroy: crate::test_tables::noop1,
            flow_map,
            packet,
            packet_next,
            ..crate::test_tables::CARGO_STORAGE
        }
    }
    fn events() -> Vec<&'static str> {
        observed(|o| o.events.clone())
    }

    #[test]
    #[expect(
        unsafe_code,
        reason = "appends to and destroys the test VehicleCargoList"
    )]
    fn cargo_short_circuit_wrap_clamp_and_period_reload() {
        let mut pair = Pair::new(ROAD, ROAD);
        pair.front().vehstatus = CRASHED;
        pair.run();
        assert_eq!(pair.part().cargo_age_counter, 9);
        assert_eq!(events(), [] as [&str; 0]);
        for (counter, expected) in [(0, u16::MAX), (9, 3)] {
            let mut pair = Pair::new(ROAD, ROAD);
            pair.part().cached_cargo_age_period = 4;
            pair.part().cargo_age_counter = counter;
            pair.front().vehstatus = CRASHED;
            pair.run();
            assert_eq!(pair.part().cargo_age_counter, expected);
            assert_eq!(events(), [] as [&str; 0]);
        }
        let mut pair = Pair::new(ROAD, ROAD);
        pair.part().cached_cargo_age_period = 4;
        pair.part().cargo_age_counter = 1;
        pair.front().vehstatus = CRASHED;
        let cargo_services = cargo_services();
        let list = Box::into_raw(Box::new(cargo_storage::CargoList::new(true)));
        // SAFETY: The fresh list; its one packet's shell is never dereferenced.
        unsafe {
            cargo_storage::VehicleCargoList::append(
                cargo_storage::VehicleCargoList::of(list),
                &cargo_services,
                pair.part.cast(),
                crate::cargopacket::MoveToAction::MTA_KEEP,
            );
        };
        observed(|o| {
            o.cargo = cargo_storage::VehicleCargoList::of(list);
            o.packet_reloads = true;
        });
        pair.run();
        assert_eq!(pair.part().cargo_age_counter, 17); // The packet changes the later read.
        assert_eq!(observed(|o| o.packet.periods_in_transit), 1);
        assert_eq!(events(), ["age-owner", "age-packet"]);
        // SAFETY: The test's list, destroyed once.
        unsafe {
            cargo_storage::openttd_rust_cargo_list_destroy(list, &raw const cargo_services);
        }
    }

    #[test]
    fn non_transport_type_bytes_skip_all_transport_state() {
        for byte in 4..=u8::MAX {
            let mut pair = Pair::new(VehicleType::from_underlying(byte), ROAD);
            pair.part().cached_cargo_age_period = 7;
            pair.part().cargo_age_counter = 3;
            pair.part().motion_counter = u32::MAX;
            pair.front().cur_speed = 10;
            pair.run();
            assert_eq!(pair.part().cargo_age_counter, 3);
            assert_eq!(pair.part().motion_counter, u32::MAX);
            assert_eq!(events(), [] as [&str; 0]);
        }
    }

    #[test]
    fn hidden_stopped_and_type_gates() {
        let mut pair = Pair::new(ROAD, ROAD);
        pair.part().vehstatus = HIDDEN;
        pair.run();
        assert_eq!(pair.part().motion_counter, 0);
        assert_eq!(events(), [] as [&str; 0]);
        for (kind, speed) in [(ROAD, 23), (TRAIN, 0)] {
            let mut pair = Pair::new(kind, kind);
            pair.front().cur_speed = speed;
            pair.front().vehstatus = STOPPED;
            pair.run();
            assert_eq!(pair.part().motion_counter, 0);
            assert_eq!(events(), [] as [&str; 0]);
        }
        for (kind, subtype) in [(ROAD, 0), (TRAIN, 0), (AIRCRAFT, 3)] {
            let mut pair = Pair::new(kind, kind);
            pair.front().cur_speed = 5;
            pair.part().motion_counter = u32::MAX;
            pair.part_ref().set_subtype(subtype);
            pair.run();
            assert_eq!(pair.part().motion_counter, 4); // Original unsigned motion wraps.
            assert_eq!(events(), [] as [&str; 0]);
        }
    }

    #[test]
    fn fresh_sound_observations_and_ship_subtype_short_circuit() {
        let mut pair = Pair::new(ROAD, ROAD);
        pair.front().cur_speed = 8;
        pair.part().motion_counter = 252;
        observed(|o| o.sound_changes = 1);
        pair.run();
        assert_eq!(pair.part().motion_counter, 260);
        assert_eq!(observed(|o| o.running), Some(false));
        assert_eq!(events(), ["running-sound", "periodic-sound"]);
        for change in [2, 3] {
            let mut pair = Pair::new(ROAD, ROAD);
            pair.front().cur_speed = 8;
            pair.part().motion_counter = 252;
            pair.part().tick_counter = 0;
            observed(|o| o.sound_changes = change);
            pair.run();
            // The changed tick counter of change 3 skips the periodic sound.
            let expected = (change == 2).then_some(false);
            assert_eq!(observed(|o| o.running), expected);
        }
        let mut pair = Pair::new(SHIP, SHIP);
        pair.front().cur_speed = 5;
        pair.part().motion_counter = 17;
        pair.part().tick_counter = 0;
        pair.part_ref().set_subtype(0); // A ship has no subtype gate.
        pair.run();
        assert_eq!(observed(|o| o.running), Some(true));
        let mut pair = Pair::new(TRAIN, TRAIN);
        pair.front().vehstatus = STOPPED;
        pair.front().cur_speed = 5;
        pair.part_ref().set_subtype(ENGINE);
        pair.part().tick_counter = 0;
        pair.part().motion_counter = 17;
        pair.run(); // A coasting stopped train still increments its motion.
        assert_eq!(pair.part().motion_counter, 22);
        assert_eq!(observed(|o| o.running), Some(false));
    }

    /// `Train::From`, `RoadVehicle::From` and `Aircraft::From` assert the vehicle's type; inside
    /// their `case` it holds, so the native policy records no failure on each type's own path.
    #[test]
    fn subtype_casts_assert_their_own_type() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static FAILURES: AtomicU32 = AtomicU32::new(0);
        extern "C" fn record(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            FAILURES.fetch_add(1, Ordering::Relaxed);
        }
        if crate::services_assert::isolate_test_check(
            "vehicle::scheduler::tests::post_tick::subtype_casts_assert_their_own_type",
            record,
        ) {
            return;
        }
        for (kind, subtype) in [
            (TRAIN, ENGINE),
            (ROAD, FRONT),
            (
                AIRCRAFT,
                crate::aircraft::AircraftSubType::AIR_AIRCRAFT.to_underlying(),
            ),
        ] {
            let mut pair = Pair::new(kind, kind);
            pair.front().cur_speed = 5;
            pair.part().motion_counter = 254; // 259 passes 256: GB(259, 0, 8) < 5.
            pair.part_ref().set_subtype(subtype);
            pair.run();
            assert_eq!(events(), ["running-sound"], "{kind:?} reaches its sounds");
        }
        assert_eq!(FAILURES.load(Ordering::Relaxed), 0);
    }
}

/// Traversal on the real Rust pool owner: deletion, reuse and growth order; the live walk;
/// and Tick growth with a fresh type. Traces are checked against `scheduler/pool-oracle.txt`,
/// captured from the unchanged original `PoolIterator`.
mod pool {
    use super::super::*;
    use crate::framerate_type::testing::{self as framerate, Effect};
    use crate::oracle;
    use crate::pool::{NativeOps, PoolConfig, PoolCore};
    use crate::test_tables::{FLEET_GROUPS, FLEET_TRANSACTIONS, VEHICLE};
    use crate::vehicle_base::VehicleRecord;
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    const ORACLE: &str = include_str!("pool-oracle.txt");

    /// A test vehicle shell: its pool index and its chain successor.
    #[repr(C)]
    struct Shell {
        index: usize,
        next: *mut Shell,
    }
    const SIZE: usize = size_of::<Shell>();

    #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
    thread_local! {
        static POOL: Cell<*mut PoolCore> = const { Cell::new(null_mut()) };
        static VISITS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
        static GROWN_VISITS: Cell<u32> = const { Cell::new(0) };
        static SURVIVORS: Cell<u32> = const { Cell::new(0) };
        static MUTATE: Cell<bool> = const { Cell::new(false) };
        static GROWTH: Cell<usize> = const { Cell::new(usize::MAX) };
        static STEPS: RefCell<Vec<Step>> = const { RefCell::new(Vec::new()) };
        /// What an effect's sprite read does: the visit's script.
        static SPRITE: Cell<fn(VehicleRef)> = const { Cell::new(lifetime_visit) };
        /// What an effect's viewport update, its procedure's last service call, does.
        static VIEWPORT: Cell<fn(VehicleRef)> = const { Cell::new(|_| {}) };
        /// Whether `delete v` of an expired effect deletes it.
        static DELETES: Cell<bool> = const { Cell::new(true) };
        /// Whether deleting a vehicle keeps its record and owner allocated.
        static KEEPS_RECORDS: Cell<bool> = const { Cell::new(false) };
    }
    /// `CallVehicleTicks`'s observable steps before its vehicle loop ends.
    #[derive(Debug, PartialEq, Eq)]
    enum Step {
        Framerate(Effect),
        Stations,
        /// An effect's procedure read its sprite.
        Tick(usize),
        /// `delete v` of an expired effect, with its owner's `animation_state` and its
        /// `progress` then.
        Destroy {
            id: usize,
            animation_state: u16,
            progress: u8,
        },
        /// The post-`Tick` body's `v->cargo.AgeCargo()`.
        AgeCargo(usize),
        /// The `tick_counter` of the vehicle at ID 1 when a timing scope ended.
        EndedAtTickCounter(u8),
    }
    fn record_framerate(effect: Effect) {
        STEPS.with(|s| s.borrow_mut().push(Step::Framerate(effect)));
    }
    /// `record_framerate`, and at a scope's end the tick count of the vehicle at ID 1.
    #[expect(
        unsafe_code,
        reason = "reads tick_counter from the live VehicleRecord at ID 1"
    )]
    fn record_framerate_and_count(effect: Effect) {
        record_framerate(effect);
        if let Effect::AccumulatorEnd(_) = effect {
            // SAFETY: The test's live record at ID 1.
            let counter = unsafe { (*record(1)).tick_counter };
            STEPS.with(|s| s.borrow_mut().push(Step::EndedAtTickCounter(counter)));
        }
    }
    fn pool() -> *mut PoolCore {
        POOL.get()
    }
    #[expect(unsafe_code, reason = "reads the test PoolCore descriptor pointer")]
    fn view() -> *mut crate::pool::PoolDescriptor {
        // SAFETY: The test's live pool owner.
        unsafe { PoolCore::descriptor(pool()) }
    }
    #[expect(unsafe_code, reason = "reads a PoolSlot from the live pool descriptor")]
    fn slot(index: usize) -> crate::pool::PoolSlot {
        // SAFETY: A slot index below the live slot length.
        unsafe { (*view()).slots.as_slice()[index] }
    }
    #[expect(
        unsafe_code,
        reason = "reads slots length from the live pool descriptor"
    )]
    fn valid(index: usize) -> bool {
        // SAFETY: The test's live pool owner.
        let len = unsafe { (*view()).slots.len() };
        index < len && !slot(index).shell.is_null()
    }

    #[expect(
        unsafe_code,
        reason = "implements the unsafe extern C pool allocate callback"
    )]
    unsafe extern "C" fn allocate(_: *mut c_void, size: usize) -> *mut c_void {
        assert_eq!(size, SIZE);
        Box::into_raw(Box::new(Shell {
            index: usize::MAX,
            next: null_mut(),
        }))
        .cast()
    }
    #[expect(
        unsafe_code,
        reason = "implements pool deallocate callback and reclaims the boxed Shell"
    )]
    unsafe extern "C" fn deallocate(_: *mut c_void, shell: *mut c_void, size: usize) {
        assert_eq!(size, SIZE);
        // SAFETY: Allocated by `allocate`.
        drop(unsafe { Box::from_raw(shell.cast::<Shell>()) });
    }
    #[expect(
        unsafe_code,
        reason = "implements pool set_index callback and writes Shell::index"
    )]
    unsafe extern "C" fn set_index(_: *mut c_void, shell: *mut c_void, index: usize) {
        // SAFETY: The shell being allocated.
        unsafe { (&raw mut (*shell.cast::<Shell>()).index).write(index) };
    }
    /// `delete Vehicle *`: `~Vehicle` deletes the chain successor, then the record owner
    /// retires and the sized delete frees the slot.
    #[expect(
        unsafe_code,
        reason = "implements pool destroy callback, retiring record, owner, and slot"
    )]
    unsafe extern "C" fn destroy(_: *mut c_void, shell: *mut c_void) {
        let shell = shell.cast::<Shell>();
        // SAFETY: A live shell of this pool; its record is the slot's.
        unsafe {
            let next = std::mem::replace(&mut (*shell).next, null_mut());
            if !next.is_null() {
                destroy(null_mut(), next.cast());
            }
            let index = (*shell).index;
            let record = slot(index)
                .record
                .cast::<crate::vehicle_base::VehicleRecord>();
            PoolCore::retire_record(pool(), index);
            if !KEEPS_RECORDS.get() {
                let owner = (*record).effect;
                if !owner.is_null() {
                    crate::effect::openttd_rust_effect_destroy(owner);
                }
                VehicleRecord::delete(record);
            }
            PoolCore::free_item(pool(), SIZE, index);
        }
    }
    /// The test's pool owner, kept in raw-pointer ownership at the address `POOL` records
    /// until `Drop` restores the previous `POOL` pointer and reclaims it.
    struct TestPool {
        core: *mut PoolCore,
        previous: *mut PoolCore,
    }
    impl Drop for TestPool {
        #[expect(
            unsafe_code,
            reason = "reclaims the Box::into_raw PoolCore allocation after restoring POOL"
        )]
        fn drop(&mut self) {
            POOL.set(self.previous);
            // SAFETY: `POOL` no longer references `self.core`; it came from `Box::into_raw`
            // in `new_pool` and is reclaimed once here.
            unsafe {
                drop(Box::from_raw(self.core));
            }
        }
    }
    /// The vehicle pool's parameters: `Pool<Vehicle, VehicleID, 512>`.
    fn new_pool() -> TestPool {
        let core = Box::into_raw(PoolCore::new(
            PoolConfig {
                max_size: 0xFF000,
                growth_step: 512,
                cache: false,
                item_size: SIZE,
                assertions: true,
            },
            NativeOps {
                context: null_mut(),
                allocate,
                deallocate,
                set_index,
                destroy,
                post_destructor: crate::test_tables::noop2,
            },
        ));
        let previous = POOL.replace(core);
        TestPool { core, previous }
    }
    /// `new (VehicleID(index)) EffectVehicle()` of type `EV_BREAKDOWN_SMOKE`: shell, then its
    /// fresh canonical record and its owner, with a `progress` whose next tick reads the
    /// sprite. Its `animation_state` 0 survives `BreakdownSmokeTick`.
    #[expect(
        unsafe_code,
        reason = "allocates the effect owner and initializes the fresh VehicleRecord"
    )]
    fn new_vehicle(index: usize) -> *mut Shell {
        let shell = new_vehicle_of(index, VehicleType::VEH_EFFECT);
        let fresh = record(index);
        // SAFETY: The fresh record.
        unsafe {
            (*fresh).effect = crate::effect::openttd_rust_effect_new();
            (*fresh).progress = 7;
        }
        VehicleRef::of(fresh).set_subtype(
            crate::effectvehicle_func::EffectVehicleType::EV_BREAKDOWN_SMOKE.to_underlying(),
        );
        shell
    }
    /// Give the effect at `index` the `animation_state` 1 with which its next tick expires it.
    #[expect(unsafe_code, reason = "sets animation_state on the live effect owner")]
    fn expire(index: usize) {
        // SAFETY: The live effect's owner.
        unsafe { crate::effect::openttd_rust_effect_set_animation((*record(index)).effect, 1) };
    }
    /// `new (VehicleID(index)) Vehicle(kind)`.
    #[expect(
        unsafe_code,
        reason = "allocates a pool slot and binds a fresh VehicleRecord"
    )]
    fn new_vehicle_of(index: usize, kind: VehicleType) -> *mut Shell {
        // SAFETY: The test's live pool owner; the index is free.
        unsafe {
            let shell = PoolCore::allocate_at(pool(), SIZE, index).unwrap();
            let record = VehicleRecord::new(shell.cast(), kind);
            PoolCore::bind_record(pool(), index, record.cast());
            shell.cast()
        }
    }
    #[expect(
        unsafe_code,
        reason = "invokes the pool destroy callback on a live shell"
    )]
    fn delete_vehicle(index: usize) {
        // SAFETY: A live shell of this pool.
        unsafe { destroy(null_mut(), slot(index).shell) };
    }
    fn record(index: usize) -> *mut crate::vehicle_base::VehicleRecord {
        slot(index).record.cast()
    }
    #[expect(unsafe_code, reason = "cleans the test PoolCore")]
    fn clean() {
        // SAFETY: The test's live pool owner; nothing traverses it during cleanup.
        unsafe { PoolCore::clean(pool()) };
    }
    #[expect(
        unsafe_code,
        reason = "reads slots length from the live pool descriptor"
    )]
    fn slots_len() -> usize {
        // SAFETY: The test's live pool owner.
        unsafe { (*view()).slots.len() }
    }

    /// The vehicle pool over the test's live owner, read in place.
    #[expect(
        unsafe_code,
        reason = "constructs a Pool view over the live test descriptor"
    )]
    fn typed_pool() -> Pool {
        // SAFETY: The test's live pool owner outlives each walk.
        unsafe { Pool::from_descriptor(view()) }
    }
    /// The test's resolver table, which no vehicle of these tests reaches.
    extern "C" fn resolver() -> *const newgrf_vehicle::Services {
        &newgrf_vehicle::TEST_TABLE
    }
    /// `BreakdownSmokeTick`'s sprite read: the test's script for the visit. It returns a
    /// sprite other than the animation's last.
    extern "C" fn first_sprite(vehicle: VehicleRef) -> u32 {
        SPRITE.get()(vehicle);
        0
    }
    extern "C" fn viewport(vehicle: VehicleRef) {
        VIEWPORT.get()(vehicle);
    }
    /// `delete v` of an expired effect.
    #[expect(
        unsafe_code,
        reason = "reads progress and effect animation state from the live record"
    )]
    extern "C" fn destroy_effect(vehicle: VehicleRef) {
        let id = index_of(vehicle);
        // SAFETY: The expired effect's live owner and record.
        let (animation_state, progress) = unsafe {
            (
                crate::effect::openttd_rust_effect_get_animation((*vehicle.0.as_ptr()).effect),
                (*vehicle.0.as_ptr()).progress,
            )
        };
        STEPS.with(|s| {
            s.borrow_mut().push(Step::Destroy {
                id,
                animation_state,
                progress,
            });
        });
        if DELETES.get() {
            delete_vehicle(id);
        }
    }
    /// `VEHICLE` with the resolver table the tick entry resolves before its loop and the
    /// services `BreakdownSmokeTick` calls.
    const VEHICLES: VehicleServices = VehicleServices {
        base_viewport: viewport,
        destroy: destroy_effect,
        first_sprite,
        newgrf: resolver,
        write_first_sprite: crate::test_tables::noop2,
        ..VEHICLE
    };
    #[expect(
        unsafe_code,
        reason = "reads Shell::index through the live VehicleRecord's shell pointer"
    )]
    fn index_of(vehicle: VehicleRef) -> usize {
        // SAFETY: The live record's shell is this test's.
        unsafe { (*(*vehicle.0.as_ptr()).shell.cast::<Shell>()).index }
    }
    fn trace(visits: &[usize]) -> String {
        let growth = GROWTH.get();
        visits
            .iter()
            .map(|&id| match id {
                id if growth != usize::MAX && id == growth => "g".to_owned(),
                id if growth != usize::MAX && id == growth + 1 => "g+1".to_owned(),
                id => id.to_string(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The fixture's `SchedulerLifetimeVehicle::Tick` script on the second visit to ID 2:
    /// reuse behind and ahead, a fresh record for a reused slot, a hole ahead, and growth that
    /// keeps the visiting vehicle's record and scalar addresses.
    #[expect(
        unsafe_code,
        reason = "reads, writes, and checks field addresses on live VehicleRecords"
    )]
    fn mutate_at_two(id: usize) {
        new_vehicle(0); // Behind: waits one tick.
        // SAFETY: Record 4 is live until deleted below.
        unsafe {
            (*record(4)).cargo_age_counter = u16::MAX;
            (*record(4)).motion_counter = u32::MAX;
        }
        delete_vehicle(4);
        new_vehicle(4); // Ahead: visited this tick.
        // SAFETY: The reused slot's fresh record.
        let fresh = unsafe { ((*record(4)).cargo_age_counter, (*record(4)).motion_counter) };
        assert_eq!(fresh, (1, 0), "a reused slot gets a fresh record");
        new_vehicle(3); // Inside initialized storage.
        delete_vehicle(5); // Hole ahead must be skipped.
        let growth = slots_len();
        GROWTH.set(growth);
        let own = record(id);
        // SAFETY: The visiting vehicle's live record.
        let (counter, motion) = unsafe {
            (*own).cargo_age_counter = u16::MAX;
            (*own).motion_counter = u32::MAX;
            (
                &raw mut (*own).cargo_age_counter,
                &raw mut (*own).motion_counter,
            )
        };
        new_vehicle(growth);
        new_vehicle(growth + 1);
        assert!(slots_len() > growth);
        assert_eq!(record(id), own, "growth keeps the record");
        // SAFETY: The unchanged live record.
        unsafe {
            assert_eq!(
                (
                    &raw mut (*own).cargo_age_counter,
                    &raw mut (*own).motion_counter
                ),
                (counter, motion)
            );
            assert_eq!(
                ((*own).cargo_age_counter, (*own).motion_counter),
                (u16::MAX, u32::MAX)
            );
        }
    }
    /// The fixture's visit script inside an effect's tick: record the visit, keep the sprite
    /// read for the next tick and, on the mutating tick, run ID 2's script. ID 0 and the
    /// grown ID expire on the mutating tick: deleting ID 0 also deletes the unvisited chain
    /// member at ID 1, and the newly discovered vehicle dies before the next slot is read.
    #[expect(unsafe_code, reason = "writes progress on the visiting VehicleRecord")]
    fn lifetime_visit(vehicle: VehicleRef) {
        let id = index_of(vehicle);
        VISITS.with(|v| v.borrow_mut().push(id));
        // SAFETY: The visiting vehicle's live record.
        unsafe { (*vehicle.0.as_ptr()).progress = 7 };
        if MUTATE.get() && id == 2 {
            assert!(!valid(1), "deleting ID 0 deleted its chain member");
            mutate_at_two(id);
            expire(GROWTH.get());
        }
    }
    /// `Station::Iterate()` over no stations, marking the iteration.
    extern "C" fn mark_stations(_: *mut c_void, _: crate::services::StationVisitor) {
        STEPS.with(|s| s.borrow_mut().push(Step::Stations));
    }

    /// Run `CallVehicleTicks` (outside normal play: no day work) over the effects' tables. It
    /// clears and drains the process-wide pending map, so it holds that map's test lock.
    fn run_ticks() {
        run_ticks_with(&VEHICLES, null(), null());
    }
    /// `run_ticks` with the base vehicle table `vehicle`, the road controller's table `road`
    /// and the cargo table `cargo`.
    #[expect(
        unsafe_code,
        reason = "calls the unsafe ticks entry with synchronous test tables"
    )]
    fn run_ticks_with(
        vehicle: &VehicleServices,
        road: *const road::Leaves,
        cargo: *const cargo_storage::Services,
    ) {
        const FINANCE: crate::company::FinanceServices = crate::company::FinanceServices {
            set_current_company: crate::test_tables::noop1,
            ..crate::test_tables::FINANCE
        };
        let _guard = crate::fleet::pending::TEST_LOCK.lock().unwrap();
        let mut shared = crate::services::fixture(null_mut(), crate::test_tables::const_default1);
        shared.for_each_station = mark_stations;
        let descriptor = view().cast_const();
        let mut scheduler = SchedulerServices::TEST_TABLE;
        scheduler.pool = &raw const descriptor;
        scheduler.road = road;
        scheduler.vehicle = vehicle;
        scheduler.shared = &raw const shared;
        let mut commands = crate::test_tables::COMMANDS;
        commands.finance = &FINANCE;
        let mut transaction = FLEET_TRANSACTIONS;
        transaction.commands = &raw const commands;
        let mut group = FLEET_GROUPS;
        group.shared = &raw const shared;
        let tables = Tables {
            cargo,
            group: &raw const group,
            scheduler: &raw const scheduler,
            transaction: &raw const transaction,
            ..super::post_tick::null_tables()
        };
        // SAFETY: The tables and the pool outlive the synchronous pass.
        unsafe { ticks(&raw const tables) };
    }

    /// "Base vehicle scheduler - production deletion, reuse and growth order".
    #[expect(
        unsafe_code,
        reason = "links Shell::next and reads items from the live pool descriptor"
    )]
    fn lifetime() -> (String, String) {
        let _pool = new_pool();
        VISITS.with(|v| v.borrow_mut().clear());
        GROWTH.set(usize::MAX);
        let head = new_vehicle(0);
        // SAFETY: Both live shells; the chain models `head->SetNext(...)`.
        unsafe { (*head).next = new_vehicle(1) };
        for id in [2, 4, 5] {
            new_vehicle(id);
        }
        expire(0);
        for mutate in [true, false] {
            MUTATE.set(mutate);
            run_ticks();
        }
        // SAFETY: The live pool owner.
        let items = unsafe { (*view()).items };
        let visits = VISITS.with(|v| trace(&v.borrow()));
        clean();
        ("lifetime".to_owned(), format!("{items} | {visits}"))
    }

    /// "Base vehicle scheduler - live cursor equals unchanged PoolIterator": mutate the pool
    /// after each visit of the walk.
    #[expect(
        unsafe_code,
        reason = "walks the live pool via next_vehicle and reads first_unused"
    )]
    fn live_cursor(indexing_growth: bool) -> (String, String) {
        let _pool = new_pool();
        GROWTH.set(usize::MAX);
        for id in [0, 2, 4] {
            new_vehicle(id);
        }
        let walk = typed_pool();
        let mut visits = Vec::new();
        let mut first_unused = 0;
        let mut from = 0;
        // SAFETY: The test's live pool, reread at each step.
        while let Some((next, _, vehicle)) = unsafe { vehicle_base::next_vehicle(&walk, from) } {
            from = next.index() + 1;
            let id = index_of(vehicle);
            visits.push(id);
            if id == 0 {
                delete_vehicle(0); // Deleted-current and reuse behind the advancing cursor.
                new_vehicle(0);
                delete_vehicle(2);
                new_vehicle(2); // Reuse ahead must still be visited.
                new_vehicle(3);
                new_vehicle(6); // Raise extent without indexing growth.
                // SAFETY: The test's live pool owner.
                first_unused = unsafe { (*view()).first_unused };
            } else if id == 2 {
                delete_vehicle(4); // Hole ahead.
                if indexing_growth {
                    let growth = slots_len();
                    GROWTH.set(growth);
                    new_vehicle(growth); // Growth reallocates the slots.
                    new_vehicle(growth + 1);
                }
            }
        }
        clean();
        // SAFETY: The cleaned live pool; an empty pool ends the walk.
        let empty = unsafe { vehicle_base::next_vehicle(&walk, 0) }.is_none();
        let inputs = format!("indexing growth {indexing_growth}");
        (
            inputs,
            format!("{first_unused} | {} | {}", trace(&visits), u8::from(empty)),
        )
    }

    fn ordered_visit(vehicle: VehicleRef) {
        STEPS.with(|s| s.borrow_mut().push(Step::Tick(index_of(vehicle))));
    }

    /// `CallVehicleTicks` (`vehicle.cpp:961-969`): the economy measurer spans the station
    /// iteration, then the four vehicle accumulators reset, all before the first `Tick`.
    #[test]
    fn station_loading_is_timed_and_accumulators_reset_before_ticks() {
        use PerformanceElement as E;
        let _pool = new_pool();
        GROWTH.set(usize::MAX);
        MUTATE.set(false);
        new_vehicle(0);
        STEPS.with(|s| s.borrow_mut().clear());
        SPRITE.set(ordered_visit);
        framerate::take();
        framerate::observe(Some(record_framerate));
        run_ticks();
        framerate::observe(None);
        clean();
        let steps = STEPS.with(|s| std::mem::take(&mut *s.borrow_mut()));
        assert_eq!(
            steps,
            [
                Step::Framerate(Effect::MeasurerBegin(E::PFE_GL_ECONOMY)),
                Step::Stations,
                Step::Framerate(Effect::MeasurerEnd(E::PFE_GL_ECONOMY)),
                Step::Framerate(Effect::AccumulatorReset(E::PFE_GL_TRAINS)),
                Step::Framerate(Effect::AccumulatorReset(E::PFE_GL_ROADVEHS)),
                Step::Framerate(Effect::AccumulatorReset(E::PFE_GL_SHIPS)),
                Step::Framerate(Effect::AccumulatorReset(E::PFE_GL_AIRCRAFT)),
                Step::Tick(0),
            ]
        );
    }

    #[test]
    fn traversal_matches_original_pool_iterator() {
        let sections = oracle::parse(ORACLE);
        assert_eq!(oracle::check(&sections, "lifetime", [lifetime()]), 1);
        assert_eq!(
            oracle::check(&sections, "cursor", [live_cursor(true), live_cursor(false)]),
            2
        );
    }

    /// "Base vehicle scheduler - Tick growth, timing return and fresh type": ID 0's tick
    /// grows the pool past its old extent with an expiring effect; the newly discovered
    /// vehicle expires on its visit.
    fn growing_visit(vehicle: VehicleRef) {
        if index_of(vehicle) == 0 {
            GROWTH.set(slots_len());
            new_vehicle(slots_len());
            expire(GROWTH.get());
            return;
        }
        if index_of(vehicle) == GROWTH.get() {
            GROWN_VISITS.set(GROWN_VISITS.get() + 1);
        }
    }
    /// ID 0's last service call in its tick makes it a crashed road vehicle whose cargo
    /// ages every 4 ticks.
    #[expect(
        unsafe_code,
        reason = "rewrites type, status, and cargo ageing fields on the live record"
    )]
    fn retyping_viewport(vehicle: VehicleRef) {
        if index_of(vehicle) != 0 {
            return;
        }
        // SAFETY: The visiting vehicle's live record.
        unsafe {
            let record = vehicle.0.as_ptr();
            (*record).r#type = VehicleType::VEH_ROAD;
            (*record).vehstatus = crate::vehicle_base::VehStates::from_element(
                crate::vehicle_base::VehState::Crashed,
            );
            (*record).cached_cargo_age_period = 4;
            (*record).cargo_age_counter = 9;
        }
        SURVIVORS.set(SURVIVORS.get() + 1);
    }
    #[test]
    #[expect(
        unsafe_code,
        reason = "reads cargo_age_counter and pool descriptor items count"
    )]
    fn tick_growth_rereads_the_pool_and_the_fresh_type() {
        let _pool = new_pool();
        new_vehicle(0);
        GROWTH.set(usize::MAX);
        GROWN_VISITS.set(0);
        SURVIVORS.set(0);
        SPRITE.set(growing_visit);
        VIEWPORT.set(retyping_viewport);
        run_ticks();
        assert_eq!(
            GROWN_VISITS.get(),
            1,
            "the walk visits the vehicle above the old extent"
        );
        assert_eq!(
            SURVIVORS.get(),
            1,
            "only the survivor reaches its post-Tick reads"
        );
        // The body after Tick read the fresh road type: it clamped the counter to the period,
        // then decremented it, and the crashed front ended the body before any sound.
        // SAFETY: The surviving record.
        assert_eq!(unsafe { (*record(0)).cargo_age_counter }, 3);
        // SAFETY: The live pool owner.
        assert_eq!(unsafe { (*view()).items }, 1);
        clean();
    }

    /// The cargo list of a road part whose post-`Tick` body ages its cargo.
    #[expect(
        unsafe_code,
        reason = "implements the unsafe extern C ageing cargo-owner callback"
    )]
    unsafe extern "C" fn ageing_cargo(
        v: *mut VehicleRecord,
    ) -> *const cargo_storage::VehicleCargoList {
        #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
        thread_local! {
            static LIST: *mut cargo_storage::VehicleCargoList =
                cargo_storage::VehicleCargoList::of(Box::into_raw(Box::new(cargo_storage::CargoList::new(true))));
        }
        let id = index_of(VehicleRef::of(v));
        STEPS.with(|s| s.borrow_mut().push(Step::AgeCargo(id)));
        LIST.with(|l| *l)
    }
    extern "C" fn ageing_resolver() -> *const newgrf_vehicle::Services {
        #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
        thread_local! {
            static RESOLVER: &'static newgrf_vehicle::Services =
                Box::leak(Box::new(newgrf_vehicle::TEST_TABLE.with_cargo(ageing_cargo)));
        }
        RESOLVER.with(|r| *r)
    }

    /// `CallVehicleTicks` dispatches `Tick` on the type and runs the post-`Tick` body only for
    /// a survivor, after the body's timing scope ended: an expiring effect's procedure
    /// stores its `progress` and `animation_state`, then deletes it (`effectvehicle.cpp`,
    /// `BreakdownSmokeTick`), and the walk skips its post-`Tick` body; a road part's
    /// `RoadVehicle::Tick` begins and ends `PFE_GL_ROADVEHS` (`roadveh_cmd.cpp`) before the
    /// post-`Tick` body ages its cargo (`vehicle.cpp`).
    #[test]
    #[expect(
        unsafe_code,
        reason = "initializes and reads fields on the road part VehicleRecord"
    )]
    fn tick_dispatches_each_body_and_its_timing_scope_ends_before_the_post_tick_body() {
        use PerformanceElement as E;
        // The walk reads the process-wide game mode, which other tests write.
        if crate::services_assert::isolate_test_check(
            "vehicle::scheduler::tests::pool::tick_dispatches_each_body_and_its_timing_scope_ends_before_the_post_tick_body",
            record_failure,
        ) {
            return;
        }
        let _pool = new_pool();
        new_vehicle(0);
        expire(0);
        let part = road_part(1, EngineID::from_base(0), 0);
        // SAFETY: The fresh record.
        unsafe {
            (*part).cached_cargo_age_period = 1;
            (*part).vehstatus = VehStates::from_element(VehState::Crashed);
        }
        let vehicles = VehicleServices {
            newgrf: ageing_resolver,
            ..VEHICLES
        };
        let cargo = super::post_tick::cargo_services();
        STEPS.with(|s| s.borrow_mut().clear());
        SPRITE.set(ordered_visit);
        framerate::take();
        FAILURES.store(0, Ordering::Relaxed);
        framerate::observe(Some(record_framerate_and_count));
        run_ticks_with(&vehicles, day_scheduler(VEHICLES).road, &raw const cargo);
        framerate::observe(None);
        assert_eq!(
            FAILURES.load(Ordering::Relaxed),
            0,
            "no failed native assertion"
        );
        let steps = STEPS.with(|s| std::mem::take(&mut *s.borrow_mut()));
        assert_eq!(
            steps[7..],
            [
                Step::Tick(0),
                Step::Destroy {
                    id: 0,
                    animation_state: 0,
                    progress: 8
                },
                Step::Framerate(Effect::AccumulatorBegin(E::PFE_GL_ROADVEHS)),
                Step::Framerate(Effect::AccumulatorEnd(E::PFE_GL_ROADVEHS)),
                // The part's tick count lies inside the scope.
                Step::EndedAtTickCounter(1),
                Step::AgeCargo(1),
            ]
        );
        // SAFETY: The surviving part's record.
        assert_eq!(unsafe { (*part).tick_counter }, 1);
        clean();
    }

    use crate::engine_type::EngineID;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// The failed native assertions an isolated child records.
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    extern "C" fn record_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILURES.fetch_add(1, Ordering::Relaxed);
    }

    /// An effect's tick that deletes its own vehicle from the pool, keeping its record and
    /// owner allocated for the rest of its procedure, which then reports survival.
    fn deleting_survivor_visit(vehicle: VehicleRef) {
        KEEPS_RECORDS.set(true);
        delete_vehicle(index_of(vehicle));
    }
    /// `assert(Vehicle::Get(vehicle_index) == v)` after a `Tick` that deleted its vehicle and
    /// reported survival. The body after `Tick` would read the freed record, so the native
    /// policy must end the process at the failed assertion rather than return into it.
    #[test]
    fn a_deleting_tick_that_reports_survival_fails_the_native_assertion() {
        if crate::services_assert::isolate_test_exit(
            "vehicle::scheduler::tests::pool::a_deleting_tick_that_reports_survival_fails_the_native_assertion",
        ) {
            return;
        }
        let _pool = new_pool();
        new_vehicle(0);
        SPRITE.set(deleting_survivor_visit);
        run_ticks();
    }

    /// `assert(Vehicle::Get(vehicle_index) == nullptr)` after a false `Tick` and `== v` after a
    /// true one run through the native policy: the two honest results record no failure, and
    /// a `Tick` that reports a deletion it did not make records one.
    #[test]
    fn survival_assertions_run_through_the_native_policy() {
        if crate::services_assert::isolate_test_check(
            "vehicle::scheduler::tests::pool::survival_assertions_run_through_the_native_policy",
            record_failure,
        ) {
            return;
        }
        // Whether the effect expires, whether its `delete v` deletes it, and the failures.
        let ticks = [(false, true, 0), (true, true, 0), (true, false, 1)];
        SPRITE.set(|_| {});
        for (expires, deletes, failures) in ticks {
            let _pool = new_pool();
            new_vehicle(0);
            if expires {
                expire(0);
            }
            DELETES.set(deletes);
            FAILURES.store(0, Ordering::Relaxed);
            run_ticks();
            assert_eq!(FAILURES.load(Ordering::Relaxed), failures);
            clean();
        }
    }

    /// What the day procedures' recording leaves saw, in order.
    #[derive(Debug, PartialEq, Eq)]
    enum Day {
        /// The 32-day callback, asked for that engine.
        Callback(crate::engine_type::EngineID),
        /// The waiting triggers `TriggerVehicleRandomisation` stored on the part at index 0,
        /// read at the next dirty marking.
        Trigger(u8),
        Dirty(*mut VehicleRecord),
        /// `ErrorUnknownCallbackResult(grfid, callback, result)`.
        Unknown(u16, u16),
    }
    #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
    thread_local! {
        static DAY: RefCell<Vec<Day>> = const { RefCell::new(Vec::new()) };
        static ANSWER: Cell<u16> = const { Cell::new(CALLBACK_FAILED) };
        /// The engine pool, whose engines answer the callbacks.
        static ENGINES: RefCell<crate::test_kit::TestEngines> =
            RefCell::new(crate::test_kit::TestEngines::new());
    }
    fn day(event: Day) {
        DAY.with(|d| d.borrow_mut().push(event));
    }
    fn take_days() -> Vec<Day> {
        DAY.with(|d| std::mem::take(&mut *d.borrow_mut()))
    }
    /// The engine's sprite group: the 32-day callback answers `ANSWER`, and the
    /// rerandomisation of its trigger resolves nothing.
    #[expect(unsafe_code, reason = "the evaluating record")]
    extern "C" fn answer(
        _: *const crate::newgrf_spritegroup::SpriteGroup,
        ro: *mut crate::newgrf_spritegroup::ResolverObject,
    ) -> crate::newgrf_spritegroup::ResultValue {
        use crate::newgrf_spritegroup::ResolverResult;
        // SAFETY: The evaluator passes its live vehicle record.
        let (callback, param1, param2, scope) = unsafe {
            (
                (*ro).callback,
                (*ro).callback_param1,
                (*ro).callback_param2,
                newgrf_vehicle::test_self_scope(ro),
            )
        };
        if callback == CallbackID::CBID_RANDOM_TRIGGER {
            return ResolverResult::Monostate.into();
        }
        assert_eq!(
            (callback, param1, param2),
            (CallbackID::CBID_VEHICLE_32DAY_CALLBACK, 0, 0)
        );
        day(Day::Callback(scope.self_type));
        match ANSWER.get() {
            CALLBACK_FAILED => ResolverResult::Monostate.into(),
            answer => ResolverResult::CallbackResult(answer).into(),
        }
    }
    extern "C" fn common() -> *const crate::newgrf_spritegroup::Services {
        #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
        thread_local! {
            static TABLE: &'static crate::newgrf_spritegroup::Services =
                Box::leak(Box::new(crate::newgrf_spritegroup::native_table(answer)));
        }
        TABLE.with(|t| std::ptr::from_ref(*t))
    }
    extern "C" fn engine_loading() -> *const crate::engine_loading::Services {
        &crate::engine_loading::TEST_TABLE
    }
    /// `ErrorUnknownCallbackResult`'s report as a day, recorded when its debug output's
    /// `GetString` of `STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT` runs: the callback and
    /// result.
    fn unknown_day(effect: &crate::news_func::testing::Effect) {
        use crate::news_func::testing::{Effect, Parameter};
        if let Effect::GetStringParameters(string, params) = effect
            && *string == crate::table::strings::STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT.base()
        {
            match params.as_slice() {
                [
                    Parameter::Empty,
                    Parameter::Integer(callback),
                    Parameter::Integer(result),
                ] => day(Day::Unknown(
                    u16::try_from(*callback).unwrap(),
                    u16::try_from(*result).unwrap(),
                )),
                _ => panic!("unexpected parameters {params:?}"),
            }
        }
    }
    extern "C" fn mark_dirty(v: VehicleRef) {
        // The randomisation's store precedes the marking; take it, so the next result starts
        // from none.
        let part = VehicleRef::of(record(0));
        let waiting = part.waiting_random_triggers();
        if waiting != crate::vehicle_type::VehicleRandomTriggers::EMPTY {
            day(Day::Trigger(waiting.base()));
            part.set_waiting_random_triggers(crate::vehicle_type::VehicleRandomTriggers::EMPTY);
        }
        day(Day::Dirty(v.0.as_ptr()));
    }
    extern "C" fn day_resolver() -> *const newgrf_vehicle::Services {
        #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
        thread_local! {
            static RESOLVER: &'static newgrf_vehicle::Services =
                Box::leak(Box::new(
                    newgrf_vehicle::TEST_TABLE
                        .with_capabilities(Box::leak(Box::new(
                            (crate::engine_capabilities::test_table_with_loading_and_shared(
                                engine_loading,
                                &crate::test_tables::SHARED,
                            ))
                            .with_pool(ENGINES.with_borrow(crate::test_kit::TestEngines::slot)),
                        )))
                        .with_shared(day_shared())
                        .with_inert_randomisation()
                        .with_sprite_groups(common),
                ));
        }
        RESOLVER.with(|r| *r)
    }
    /// A shared table over this thread's empty fixture map.
    fn day_shared() -> &'static crate::services::Services {
        #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
        thread_local! {
            static SHARED: &'static crate::services::Services = {
                crate::map_func::fixture::set(
                    crate::map_func::TileTypeAllocation {
                        base: null(),
                        extended: null(),
                        count: 0,
                        assertions: true,
                    },
                    6,
                );
                let mut shared =
                    crate::services::fixture(null_mut(), crate::test_tables::const_default1);
                shared.map = crate::map_func::fixture::statics();
                Box::leak(Box::new(shared))
            };
        }
        SHARED.with(|s| *s)
    }
    /// The day procedures' table over the test pool: the base vehicle table `vehicle`, and
    /// controller tables over it and the shared table whose own leaves trap.
    fn day_scheduler(vehicle: VehicleServices) -> SchedulerServices {
        let shared = day_shared();
        let vehicle: &'static VehicleServices = Box::leak(Box::new(vehicle));
        SchedulerServices {
            aircraft: Box::leak(Box::new(aircraft::Leaves {
                shared,
                vehicle,
                ..crate::test_tables::AIRCRAFT_LEAVES
            })),
            disaster: null(),
            pool: Box::leak(Box::new(view().cast_const())),
            road: Box::leak(Box::new(road::Leaves {
                ground: &crate::test_tables::ROAD_GROUND,
                shared,
                vehicle,
                ..crate::test_tables::ROAD_LEAVES
            })),
            shared,
            ship: Box::leak(Box::new(ship_control::Leaves {
                vehicle,
                ..crate::test_tables::SHIP_LEAVES
            })),
            train: Box::leak(Box::new(train::Leaves {
                vehicle,
                ..crate::test_tables::TRAIN_LEAVES
            })),
            vehicle,
        }
    }
    /// The base vehicle table of the 32-day callback tests.
    fn callback_vehicles() -> VehicleServices {
        const MAINTENANCE: crate::vehicle::maintenance::Services =
            crate::vehicle::maintenance::Services {
                mark_dirty,
                ..crate::test_tables::MAINTENANCE
            };
        VehicleServices {
            engine_pool: ENGINES.with_borrow(crate::test_kit::TestEngines::slot),
            maintenance: &MAINTENANCE,
            newgrf: day_resolver,
            ..VEHICLE
        }
    }
    /// A road vehicle part at `index` that is not a front engine, with engine number `engine`,
    /// its road and ground owners and the day counter `day_counter`.
    #[expect(
        unsafe_code,
        reason = "allocates road and ground owners and initializes the fresh record"
    )]
    fn road_part(
        index: usize,
        engine: crate::engine_type::EngineID,
        day_counter: u8,
    ) -> *mut VehicleRecord {
        new_vehicle_of(index, VehicleType::VEH_ROAD);
        let part = record(index);
        // SAFETY: The fresh record; the owners and the cache live for the isolated child.
        unsafe {
            (*part).grf_cache = Box::leak(Box::default());
            (*part).road = road::openttd_rust_road_new().cast();
            (*part).ground = ground_vehicle::openttd_rust_ground_new();
            (*part).engine_type = engine;
            (*part).day_counter = day_counter;
        }
        part
    }
    /// Run the day procedures in normal play, starting at day fraction `fraction`.
    fn in_normal_play(fraction: u16) {
        session::set_game_mode(GameMode::GM_NORMAL);
        timer_game_common::set_economy_date_fract(fraction);
        timer_game_common::set_calendar_date_fract(fraction);
        let engine = crate::engine::openttd_rust_engine_new();
        newgrf_vehicle::give_test_group(engine);
        // One record at the ID of each vehicle the day procedures ask a callback of.
        ENGINES.with_borrow_mut(|e| {
            for id in [0, 7, 30, 40, 77, 151, 225] {
                e.put(EngineID::from_base(id), engine);
            }
        });
    }

    /// `RunEconomyVehicleDayProc` over a pool with a hole: from the day fraction it visits every
    /// `DAY_TICKS`-th slot and skips the free one, and it asks the 32-day callback of a vehicle
    /// that has an engine type when its day counter is a multiple of 32. The calendar
    /// procedure asks no callback, and neither runs outside normal play.
    #[test]
    fn economy_day_visits_every_day_ticks_vehicle_from_the_fraction() {
        if crate::services_assert::isolate_test_check(
            "vehicle::scheduler::tests::pool::economy_day_visits_every_day_ticks_vehicle_from_the_fraction",
            record_failure,
        ) {
            return;
        }
        let _pool = new_pool();
        in_normal_play(3);
        let stride = DAY_TICKS as usize;
        road_part(3, EngineID::from_base(30), 0);
        road_part(4, EngineID::from_base(40), 0); // Not a slot of this fraction.
        road_part(3 + stride, EngineID::from_base(77), 0);
        delete_vehicle(3 + stride); // The hole.
        road_part(3 + 2 * stride, EngineID::from_base(151), 64);
        road_part(3 + 3 * stride, EngineID::from_base(225), 33); // Its day counter is no multiple of 32.
        let scheduler = day_scheduler(callback_vehicles());
        ANSWER.set(0);
        run_economy_vehicle_day_proc::<false>(&scheduler);
        assert_eq!(
            take_days(),
            [
                Day::Callback(EngineID::from_base(30)),
                Day::Callback(EngineID::from_base(151))
            ]
        );
        run_vehicle_calendar_day_proc::<false>(&scheduler);
        assert_eq!(take_days(), Vec::<Day>::new());
        session::set_game_mode(GameMode::GM_EDITOR);
        run_economy_vehicle_day_proc::<false>(&scheduler);
        run_vehicle_calendar_day_proc::<false>(&scheduler);
        assert_eq!(take_days(), Vec::<Day>::new());
        assert_eq!(FAILURES.load(Ordering::Relaxed), 0);
    }

    /// The 32-day callback's result: bit 0 triggers the randomisation (trigger 10, waiting
    /// bit `Callback32`), any nonzero result marks the front dirty, bits above 1 report an
    /// unknown result for the engine's GRF, and a zero or failed result does none of them.
    #[test]
    #[expect(
        unsafe_code,
        reason = "links the road part VehicleRecord to its front record"
    )]
    fn economy_day_callback_results() {
        if crate::services_assert::isolate_test_check(
            "vehicle::scheduler::tests::pool::economy_day_callback_results",
            record_failure,
        ) {
            return;
        }
        let _pool = new_pool();
        in_normal_play(0);
        let part = road_part(0, EngineID::from_base(7), 32);
        // `v->First()` is a distinct live front, which the dirty marking must reach.
        let front = VehicleRecord::new(null_mut(), VehicleType::VEH_ROAD);
        // SAFETY: The fresh records; the front lives for the isolated child.
        unsafe { (*part).first = front };
        let scheduler = day_scheduler(callback_vehicles());
        // `ErrorUnknownCallbackResult` finds the config of the engine's GRF ID, 0, since
        // the test's engine has no GRF file.
        crate::newgrf_config::append_to_grf_config_list(
            crate::newgrf_config::grfconfig(),
            crate::newgrf_config::new_config(crate::newgrf_config::GRFConfig::new(
                crate::industrytype::NativeVec::from_vec(b"engine.grf".to_vec()),
            )),
        );
        crate::news_func::testing::take();
        crate::news_func::testing::observe(Some(unknown_day));
        let trigger = crate::base_bitset_type::set_u8(
            0,
            crate::vehicle_type::VehicleRandomTrigger::Callback32.to_underlying(),
        );
        for (answer, expected) in [
            (
                1,
                vec![
                    Day::Callback(EngineID::from_base(7)),
                    Day::Trigger(trigger),
                    Day::Dirty(front),
                ],
            ),
            (
                2,
                vec![Day::Callback(EngineID::from_base(7)), Day::Dirty(front)],
            ),
            (
                4,
                vec![
                    Day::Callback(EngineID::from_base(7)),
                    Day::Dirty(front),
                    Day::Unknown(CallbackID::CBID_VEHICLE_32DAY_CALLBACK.to_underlying(), 4),
                ],
            ),
            (0, vec![Day::Callback(EngineID::from_base(7))]),
            (CALLBACK_FAILED, vec![Day::Callback(EngineID::from_base(7))]),
        ] {
            ANSWER.set(answer);
            run_economy_vehicle_day_proc::<false>(&scheduler);
            assert_eq!(take_days(), expected, "callback result {answer}");
        }
        assert_eq!(FAILURES.load(Ordering::Relaxed), 0);
    }

    /// The day virtuals' dispatch: effect and disaster vehicles keep the base class's empty
    /// handlers, and a road vehicle that is not a front engine and an aircraft that is not a
    /// normal aircraft (a shadow) return at their handlers' first tests, before any leaf.
    /// Every controller leaf traps.
    #[test]
    fn day_dispatch_skips_vehicles_without_a_handler_or_past_its_guard() {
        if crate::services_assert::isolate_test_check(
            "vehicle::scheduler::tests::pool::day_dispatch_skips_vehicles_without_a_handler_or_past_its_guard",
            record_failure,
        ) {
            return;
        }
        let _pool = new_pool();
        in_normal_play(0);
        let stride = DAY_TICKS as usize;
        new_vehicle_of(0, VehicleType::VEH_EFFECT);
        new_vehicle_of(stride, VehicleType::VEH_DISASTER);
        road_part(2 * stride, EngineID::from_base(7), 1);
        new_vehicle_of(3 * stride, VehicleType::VEH_AIRCRAFT);
        VehicleRef::of(record(3 * stride))
            .set_subtype(crate::aircraft::AircraftSubType::AIR_SHADOW.to_underlying());
        let scheduler = day_scheduler(VEHICLE);
        run_vehicle_calendar_day_proc::<false>(&scheduler);
        run_economy_vehicle_day_proc::<false>(&scheduler);
        assert_eq!(FAILURES.load(Ordering::Relaxed), 0);
    }

    /// One day arm for a vehicle no scenario shows: the production day procedure over a live
    /// vehicle of `kind` with `subtype` at index 0 reaches its handler's first leaf, which
    /// `vehicle` names. That leaf ends the child through the native assertion policy, so the
    /// handler goes no further than it.
    #[expect(unsafe_code, reason = "allocates the ground owner on record 0")]
    fn day_arm(kind: VehicleType, subtype: u8, calendar: bool, vehicle: VehicleServices) {
        let _pool = new_pool();
        in_normal_play(0);
        new_vehicle_of(0, kind);
        let v = record(0);
        VehicleRef::of(v).set_subtype(subtype);
        // SAFETY: The fresh record; its ground owner, which the 32-day callback's resolver
        // reads, lives for the isolated child. No handler reaches a controller owner before
        // the leaf that ends the child.
        unsafe {
            (*v).ground = ground_vehicle::openttd_rust_ground_new();
        }
        if !calendar {
            // `EconomyAgeVehicle` takes the economy age to `VEHICLE_PROFIT_MIN_AGE + 1`.
            VehicleRef::of(v).set_economy_age(crate::vehicle_func::VEHICLE_PROFIT_MIN_AGE);
        }
        ARM_RECORD.set(record(0));
        let scheduler = day_scheduler(vehicle);
        if calendar {
            run_vehicle_calendar_day_proc::<false>(&scheduler);
        } else {
            run_economy_vehicle_day_proc::<false>(&scheduler);
        }
    }
    #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
    thread_local! {
        static ARM_RECORD: Cell<*mut VehicleRecord> = const { Cell::new(null_mut()) };
    }
    /// The first leaf an arm reaches, with the vehicle it was given.
    fn reached(v: *mut VehicleRecord) -> ! {
        crate::services_assert::native_check!(v != ARM_RECORD.get());
        std::process::exit(1)
    }
    /// `AgeVehicle`'s first vehicle leaf, `v->index` for its details window, through the
    /// calendar handlers' resolver; the ages it reads and stores before are the record's.
    extern "C" fn age_resolver() -> *const newgrf_vehicle::Services {
        #[expect(unsafe_code, reason = "implements the unsafe extern C index callback")]
        unsafe extern "C" fn index(v: *mut VehicleRecord) -> u32 {
            reached(v)
        }
        const RESOLVER: newgrf_vehicle::Services = newgrf_vehicle::TEST_TABLE.with_index(index);
        &RESOLVER
    }
    /// `EconomyAgeVehicle`'s first leaf, `GroupStatistics::VehicleReachedMinAge`'s
    /// `GetAllGroup`, for a primary vehicle whose economy age reaches
    /// `VEHICLE_PROFIT_MIN_AGE + 1`; the economy age it reads and stores before is the
    /// record's.
    fn economy_age_vehicles() -> VehicleServices {
        extern "C" fn group_statistics_get(
            _: crate::company_type::CompanyID,
            group: crate::group_type::GroupID,
            _: VehicleType,
        ) -> *mut crate::fleet::StatsFields {
            assert_eq!(group, crate::group_type::GroupID::ALL_GROUP);
            reached(ARM_RECORD.get())
        }
        let group: &'static crate::fleet::GroupServices =
            Box::leak(Box::new(crate::fleet::GroupServices {
                group_statistics_get,
                ..crate::test_tables::FLEET_GROUPS
            }));
        let maintenance: &'static crate::vehicle::maintenance::Services =
            Box::leak(Box::new(crate::vehicle::maintenance::Services {
                group,
                ..crate::test_tables::MAINTENANCE
            }));
        VehicleServices {
            maintenance,
            ..VEHICLE
        }
    }
    const ENGINE_SUBTYPE: u8 = crate::base_bitset_type::set_u8(
        0,
        crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_ENGINE.to_underlying(),
    );
    const NORMAL_AIRCRAFT: u8 = crate::aircraft::AircraftSubType::AIR_AIRCRAFT.to_underlying();

    #[test]
    fn calendar_day_dispatches_a_train() {
        if crate::services_assert::isolate_test_exit(
            "vehicle::scheduler::tests::pool::calendar_day_dispatches_a_train",
        ) {
            return;
        }
        let vehicle = VehicleServices {
            maintenance: &crate::test_tables::MAINTENANCE,
            newgrf: age_resolver,
            ..VEHICLE
        };
        day_arm(VehicleType::VEH_TRAIN, ENGINE_SUBTYPE, true, vehicle);
    }
    #[test]
    fn economy_day_dispatches_a_train() {
        if crate::services_assert::isolate_test_exit(
            "vehicle::scheduler::tests::pool::economy_day_dispatches_a_train",
        ) {
            return;
        }
        // Day counter 0 and an engine type: the 32-day callback runs first and fails. A front
        // engine is primary, so `EconomyAgeVehicle` counts it at its minimum age.
        let vehicle = VehicleServices {
            newgrf: failing_callback_resolver,
            ..economy_age_vehicles()
        };
        day_arm(
            VehicleType::VEH_TRAIN,
            ground_vehicle::set_front_engine(ENGINE_SUBTYPE),
            false,
            vehicle,
        );
    }
    #[test]
    fn calendar_day_dispatches_an_aircraft() {
        if crate::services_assert::isolate_test_exit(
            "vehicle::scheduler::tests::pool::calendar_day_dispatches_an_aircraft",
        ) {
            return;
        }
        let vehicle = VehicleServices {
            maintenance: &crate::test_tables::MAINTENANCE,
            newgrf: age_resolver,
            ..VEHICLE
        };
        day_arm(VehicleType::VEH_AIRCRAFT, NORMAL_AIRCRAFT, true, vehicle);
    }
    #[test]
    fn economy_day_dispatches_an_aircraft() {
        if crate::services_assert::isolate_test_exit(
            "vehicle::scheduler::tests::pool::economy_day_dispatches_an_aircraft",
        ) {
            return;
        }
        let vehicle = VehicleServices {
            newgrf: failing_callback_resolver,
            ..economy_age_vehicles()
        };
        day_arm(VehicleType::VEH_AIRCRAFT, NORMAL_AIRCRAFT, false, vehicle);
    }
    /// `Ship::OnNewCalendarDay` is `AgeVehicle(this)`: its first vehicle leaf is `v->index`.
    #[test]
    fn calendar_day_dispatches_a_ship() {
        if crate::services_assert::isolate_test_exit(
            "vehicle::scheduler::tests::pool::calendar_day_dispatches_a_ship",
        ) {
            return;
        }
        let vehicle = VehicleServices {
            maintenance: &crate::test_tables::MAINTENANCE,
            newgrf: age_resolver,
            ..VEHICLE
        };
        day_arm(VehicleType::VEH_SHIP, 0, true, vehicle);
    }
    /// The economy arms' resolver: the 32-day callback, which a fresh train or aircraft asks
    /// first, fails.
    extern "C" fn failing_callback_resolver() -> *const newgrf_vehicle::Services {
        ANSWER.set(CALLBACK_FAILED);
        day_resolver()
    }
}
