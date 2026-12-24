/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Rail definition association policy (`newgrf_station.cpp`) over a station's `speclist`.
//!
//! A station pointer is a live record and a slot's non-null spec is live, under
//! `base_station_base.rs`'s contract, which every unsafe item here relies on.
use crate::base_station_base::{self, BaseStation, SpecMapping, roadstop_speclist, speclist};
use crate::cargo_type::CargoTypes;
use crate::newgrf_station::{NUM_STATIONSSPECS_PER_STATION, StationSpec};
use crate::raw_field::read_field;
use crate::services::Services;
use crate::station_cmd::SpecIndex;
use crate::station_type::StationAnimationTriggers;

/// `AllocateSpecToStation`: allocate a `StationSpec` to a station. `valid ==
/// false` is `std::nullopt`, no free slot; the index is in `value` otherwise.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`return i` converts the original's `uint` to the `std::optional<uint8_t>`"
)]
pub(crate) fn allocate(spec: *const StationSpec, st: *mut BaseStation) -> SpecIndex {
    if spec.is_null() {
        return SpecIndex {
            value: 0,
            valid: true,
        };
    }
    // If the station does not exist yet, its first custom slot is available.
    if st.is_null() {
        return SpecIndex {
            value: 1,
            valid: true,
        };
    }
    let list = speclist(st);
    let count = list.size();
    // `i` is the original `uint i` reused by both loops.
    let mut i = 1;
    while i < count && i < NUM_STATIONSSPECS_PER_STATION {
        let slot = list.get(i);
        if slot.spec.is_null() && slot.grfid == 0 {
            break;
        }
        i += 1;
    }
    if i == NUM_STATIONSSPECS_PER_STATION {
        // As final effort when the spec list is already full...
        // try to find the same spec and return that one. This might
        // result in slightly "wrong" (as per specs) looking stations,
        // but it's fairly unlikely that one reaches the limit anyways.
        for i in 1..count.min(NUM_STATIONSSPECS_PER_STATION) {
            if list.get(i).spec == spec {
                return SpecIndex {
                    value: i as u8,
                    valid: true,
                };
            }
        }
        return SpecIndex {
            value: 0,
            valid: false,
        };
    }
    SpecIndex {
        value: i as u8,
        valid: true,
    }
}

/// `StationUpdateCachedTriggers`: update the cached animation trigger bitmask
/// for a station.
#[expect(unsafe_code, reason = "field-sized loads of a live spec")]
pub(crate) fn cache(st: *mut BaseStation) {
    base_station_base::set_cached_anim_triggers(st, StationAnimationTriggers::EMPTY);
    base_station_base::set_cached_cargo_triggers(st, CargoTypes::from_base(0));
    /* Combine animation trigger bitmask for all station specs
     * of this station. */
    let list = speclist(st);
    for i in 0..list.size() {
        let spec = list.get(i).spec;
        if spec.is_null() {
            continue;
        }
        base_station_base::set_cached_anim_triggers(
            st,
            base_station_base::cached_anim_triggers(st).with(read_field!(spec, animation.triggers)),
        );
        base_station_base::set_cached_cargo_triggers(
            st,
            base_station_base::cached_cargo_triggers(st) | read_field!(spec, cargo_triggers),
        );
    }
}

/// `AssignSpecToStation`: assign a previously allocated `StationSpec` spec
/// index to a station.
#[expect(unsafe_code, reason = "field-sized loads of a live spec")]
pub(crate) fn assign(spec: *const StationSpec, st: *mut BaseStation, index: u8) {
    if index == 0 {
        return;
    }
    let index = usize::from(index);
    let list = speclist(st);
    if index >= list.size() {
        list.resize(index + 1, SpecMapping::NONE);
    }
    list.set(
        index,
        SpecMapping {
            spec,
            grfid: read_field!(spec, grf_prop.grfid),
            localidx: read_field!(spec, grf_prop.local_id),
        },
    );
    cache(st);
}

/// `DeallocateSpecFromStation`: deallocate a `StationSpec` from a station.
/// Called when removing a single station tile.
pub(crate) fn deallocate(shared: &Services, st: *mut BaseStation, index: u8) {
    // specindex of 0 (default) is never freeable
    if index == 0 {
        return;
    }
    let area = crate::newgrf_station::get_rail_tile_area(
        shared,
        st,
        crate::tile_type::TileIndex::INVALID_TILE,
        crate::newgrf_station::TriggerArea::TA_WHOLE,
    );
    let command = crate::newgrf_station::commands(shared);
    let map = shared.map();
    let world = crate::map_func::World::new(shared);
    let belongs = crate::newgrf_station::RailStationTiles::of(&world, st);
    // Check all tiles over the station to check if the specindex is still in use
    for tile in area.tiles(map) {
        if belongs.tile_belongs_to_rail_station(tile)
            && crate::station_map::get_custom_station_spec_index(command, tile) == index
        {
            return;
        }
    }
    // This specindex is no longer in use, so deallocate it
    let index = usize::from(index);
    let list = speclist(st);
    list.set(index, SpecMapping::NONE);
    let count = list.size();
    // If this was the highest spec index, reallocate
    if index == count - 1 {
        let mut num = count - 1;
        while num > 0 {
            if list.get(num).grfid != 0 {
                break;
            }
            num -= 1;
        }
        if num > 0 {
            list.resize(num + 1, SpecMapping::NONE);
        } else {
            list.clear();
            base_station_base::set_cached_anim_triggers(st, StationAnimationTriggers::EMPTY);
            base_station_base::set_cached_cargo_triggers(st, CargoTypes::from_base(0));
            return;
        }
    }
    cache(st);
}

/// The speclist part of `AfterLoadStations`, for one station: update the speclists to point to
/// the currently loaded custom stations.
pub(crate) fn rebind(st: *mut BaseStation) {
    let list = speclist(st);
    for i in 0..list.size() {
        let slot = list.get(i);
        if slot.grfid == 0 {
            continue;
        }
        list.set_spec(
            i,
            crate::newgrf_station::StationClass::get_by_grf(slot.grfid, slot.localidx),
        );
    }
    let list = roadstop_speclist(st);
    for i in 0..list.size() {
        let slot = list.get(i);
        if slot.grfid == 0 {
            continue;
        }
        list.set_spec(
            i,
            crate::newgrf_roadstop::RoadStopClass::get_by_grf(slot.grfid, slot.localidx),
        );
    }
}

/// [`allocate`], for the C++ save code (#634).
///
/// # Safety
/// `spec` and `st` are null or live.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_spec_allocate(
    spec: *const StationSpec,
    st: *mut BaseStation,
) -> SpecIndex {
    allocate(spec, st)
}

/// [`assign`], for the C++ save code (#634).
///
/// # Safety
/// `spec` and `st` are live.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_spec_assign(
    spec: *const StationSpec,
    st: *mut BaseStation,
    index: u8,
) {
    assign(spec, st, index);
}

/// [`cache`], for the C++ save code (#634).
///
/// # Safety
/// `st` is live.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_spec_cache(st: *mut BaseStation) {
    cache(st);
}

/// [`rebind`], for the C++ save code (#634).
///
/// # Safety
/// `st` is live.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_spec_rebind(st: *mut BaseStation) {
    rebind(st);
}
