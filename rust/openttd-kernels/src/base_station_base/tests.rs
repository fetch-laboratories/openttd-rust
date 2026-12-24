/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the filtered pool statics over a pool that grows and frees, and of road stop tile data.
use super::*;
use crate::pool::{NativeOps, PoolConfig, PoolCore};
use std::ffi::c_void;

/// A shell of the test's pool: its index alone.
struct Shell(usize);

extern "C" fn allocate(_: *mut c_void, _: usize) -> *mut c_void {
    Box::into_raw(Box::new(Shell(usize::MAX))).cast()
}
#[expect(unsafe_code, reason = "frees the shell `allocate` made")]
unsafe extern "C" fn deallocate(_: *mut c_void, shell: *mut c_void, _: usize) {
    // SAFETY: The pool returns each allocation once, after its last use.
    unsafe { drop(Box::from_raw(shell.cast::<Shell>())) };
}
#[expect(unsafe_code, reason = "writes the live shell")]
unsafe extern "C" fn set_index(_: *mut c_void, shell: *mut c_void, index: usize) {
    // SAFETY: The shell `allocate` just made.
    unsafe { (*shell.cast::<Shell>()).0 = index };
}
extern "C" fn no_destroy(_: *mut c_void, _: *mut c_void) {
    unreachable!("the test deletes its stations itself");
}
extern "C" fn no_post(_: *mut c_void, _: usize) {}

/// A station pool that the test makes stations in and deletes them from.
struct LivePool(*mut PoolCore);

impl LivePool {
    fn new() -> Self {
        Self(Box::into_raw(PoolCore::new(
            PoolConfig {
                max_size: usize::from(StationID::End.base()),
                growth_step: 32,
                cache: false,
                item_size: size_of::<Shell>(),
                assertions: false,
            },
            NativeOps {
                context: std::ptr::null_mut(),
                allocate,
                deallocate,
                set_index,
                destroy: no_destroy,
                post_destructor: no_post,
            },
        )))
    }
    #[expect(unsafe_code, reason = "drives the test's own pool")]
    fn view(&self) -> Pool {
        // SAFETY: The live pool's descriptor.
        unsafe { Pool::from_descriptor(PoolCore::descriptor(self.0)) }
    }
    /// The number of slots, which the pool raises when it grows.
    #[expect(unsafe_code, reason = "reads the test's own pool")]
    fn slot_count(&self) -> usize {
        // SAFETY: As `view`.
        unsafe { (*PoolCore::descriptor(self.0)).slots.as_slice().len() }
    }
    #[expect(unsafe_code, reason = "drives the test's own pool")]
    fn create(&self, id: u16, facility: StationFacility) {
        let index = usize::from(id);
        // SAFETY: The live pool; the shell and the record are its own.
        unsafe {
            let shell = PoolCore::allocate_at(self.0, size_of::<Shell>(), index)
                .unwrap_or_else(|_| panic!("station {id}"));
            let record = Box::into_raw(Box::new(BaseStation::fixture(
                shell.cast(),
                StationID::from_base(id),
            )));
            add_facilities(record, StationFacilities::from_element(facility));
            PoolCore::bind_record(self.0, index, record.cast());
        }
    }
    #[expect(unsafe_code, reason = "drives the test's own pool")]
    fn delete(&self, id: u16) {
        let record = BaseStation::get(&self.view(), StationID::from_base(id));
        // SAFETY: The live station, which nothing reads after this.
        unsafe {
            PoolCore::retire_record(self.0, usize::from(id));
            openttd_rust_base_station_delete(record);
            PoolCore::free_item(self.0, size_of::<Shell>(), usize::from(id));
        }
    }
}
impl Drop for LivePool {
    #[expect(unsafe_code, reason = "frees the test's own pool")]
    fn drop(&mut self) {
        let left: Vec<_> = BaseStation::iterate(&self.view())
            .map(|st| index(st))
            .collect();
        for id in left {
            self.delete(id.base());
        }
        // SAFETY: Made by `new`, freed once, empty.
        unsafe { drop(Box::from_raw(self.0)) };
    }
}

/// `Station::Iterate()` while its body changes the pool: the visited station deletes itself; at
/// station 2 a nested walk sees the live stations, a station made behind the cursor waits, and
/// one made ahead, one that reuses a deleted index and one that makes the pool grow are visited.
/// The deleted station 5 and the waypoint at 1 never are.
#[test]
fn filtered_iteration_reads_the_live_pool_at_each_step() {
    const GROWN: u16 = 200;
    let pool = LivePool::new();
    for id in [0, 2, 4, 5] {
        pool.create(id, StationFacility::Train);
    }
    pool.create(1, StationFacility::Waypoint);
    let view = pool.view();
    let mut visits = Vec::new();
    for st in Station::iterate(&view) {
        let id = index(st).base();
        visits.push(id);
        if id == 0 {
            pool.delete(0);
        }
        if id != 2 {
            continue;
        }
        let nested: Vec<_> = Station::iterate(&view).map(|st| index(st).base()).collect();
        assert_eq!(nested, [2, 4, 5]);
        pool.create(0, StationFacility::Train);
        pool.create(3, StationFacility::Train);
        pool.delete(4);
        pool.create(4, StationFacility::Train);
        pool.delete(5);
        assert!(pool.slot_count() <= usize::from(GROWN));
        pool.create(GROWN, StationFacility::Train);
        assert!(
            pool.slot_count() > usize::from(GROWN),
            "the pool grew during the walk"
        );
    }
    assert_eq!(visits, [0, 2, 3, 4, GROWN]);
}

/// `BaseStation::SetRoadStopTileData` and `RemoveRoadStopTileData` (`station.cpp`) over one
/// station: a setter reports whether the value changed, a tile's first data does so unless it is
/// zero, both values of a tile share its element, and removal moves the last element into the
/// removed one's place.
#[test]
fn road_stop_tile_data_reports_changes_and_swaps_the_last_into_a_removed_place() {
    let mut stations = crate::test_kit::TestStations::new();
    let st = stations.add(StationID::from_base(3), |_| ());
    let tile = TileIndex::from_base;
    let data = || {
        let list = custom_roadstop_tile_data(st);
        (0..list.size())
            .map(|i| list.get(i))
            .map(|d| (d.tile.base(), d.random_bits, d.animation_frame))
            .collect::<Vec<_>>()
    };

    // A first zero is stored and is no change.
    assert!(!set_road_stop_animation_frame(st, tile(10), 0));
    assert!(set_road_stop_animation_frame(st, tile(11), 7));
    assert!(!set_road_stop_animation_frame(st, tile(11), 7));
    assert!(set_road_stop_animation_frame(st, tile(10), 9));
    set_road_stop_random_bits(st, tile(10), 0xA5);
    set_road_stop_random_bits(st, tile(12), 0x5A);
    assert!(set_road_stop_animation_frame(st, tile(13), 1));
    assert_eq!(
        data(),
        [(10, 0xA5, 9), (11, 0, 7), (12, 0x5A, 0), (13, 0, 1)]
    );
    assert_eq!(get_road_stop_random_bits(st, tile(12)), 0x5A);
    assert_eq!(get_road_stop_animation_frame(st, tile(12)), 0);
    assert_eq!(get_road_stop_animation_frame(st, tile(11)), 7);
    assert_eq!(get_road_stop_random_bits(st, tile(99)), 0);

    // A middle one, an absent one, then the last.
    remove_road_stop_tile_data(st, tile(11));
    assert_eq!(data(), [(10, 0xA5, 9), (13, 0, 1), (12, 0x5A, 0)]);
    remove_road_stop_tile_data(st, tile(11));
    remove_road_stop_tile_data(st, tile(12));
    assert_eq!(data(), [(10, 0xA5, 9), (13, 0, 1)]);
}
