/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `ROAD` over the production road stop pool: the rows' indices, the pool's two refusals and
//! the references between stops.
#![deny(unsafe_code)]

use super::ROAD;
use crate::base_station_base::{
    BaseStation, SpecializedStation, Station, Waypoint, add_facilities, index,
};
use crate::raw_field::read_field;
use crate::roadstop_base::{ROADSTOP_POOL, RoadStop};
use crate::saveload::chunks::RustChunkHandler;
use crate::saveload::test_codec::{
    CH_SPARSE_TABLE, FILE_U8, FILE_U32, Loaded, TestCodec, array, field, gamma,
};
use crate::saveload::{
    SL_STATUS_CORRUPT, SLRefType, SaveLoadAction, SaveLoadVersion, int_to_reference,
};
use crate::station_type::{StationFacilities, StationFacility, StationID};
use crate::test_kit::TestStations;
use std::cell::Cell;
use std::ptr;

/// The lock of the process-wide state, with an empty road stop pool.
fn lock() -> std::sync::MutexGuard<'static, ()> {
    let lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(ROADSTOP_POOL.num_items(), 0);
    lock
}

/// Load a sparse table of stops, each an index, a tile and the reference to the next stop.
fn load(codec: &TestCodec, stops: &[(u32, u32, u32)]) -> Loaded {
    let header = [
        field(FILE_U32, b"xy"),
        field(FILE_U8, b"status"),
        field(FILE_U32, b"next"),
        vec![0],
    ]
    .concat();
    let rows: Vec<Vec<u8>> = stops
        .iter()
        .map(|&(index, xy, next)| {
            [
                gamma(index as usize),
                xy.to_be_bytes().to_vec(),
                vec![0x81],
                next.to_be_bytes().to_vec(),
            ]
            .concat()
        })
        .collect();
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    codec.load(&ROAD, &array(CH_SPARSE_TABLE, Some(&header), &rows))
}

/// `ROAD` narrows each index to `uint16_t` before the pool tests it, so 65536 is stop 0 and
/// collides with it. It refuses an index at `RoadStopID::End` with the pool's message, and keeps
/// the rows loaded before.
#[test]
#[expect(unsafe_code, reason = "reads the pool's live stops")]
fn road_narrows_indices_and_rejects_out_of_range_and_repeated_ones() {
    let _lock = lock();
    for (index, kept, error) in [
        (70, Some(70), None),
        (65536 + 9, Some(9), None),
        (
            64000,
            None,
            Some("RoadStop index 64000 out of range (64000)"),
        ),
        (65536, None, Some("RoadStop index 0 already in use")),
    ] {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let loaded = load(&codec, &[(0, 17, 0), (index, 18, 0)]);
        assert_eq!(loaded.error, error.unwrap_or("").as_bytes());
        assert_eq!(
            loaded.status,
            error.map_or(Ok(()), |_| Err(SL_STATUS_CORRUPT))
        );
        let stops: Vec<(u16, u32, u8)> = ROADSTOP_POOL
            .iter()
            .map(|rs| {
                (
                    read_field!(rs, index).base(),
                    read_field!(rs, xy).base(),
                    read_field!(rs, status).base(),
                )
            })
            .collect();
        let expected: Vec<_> = std::iter::once((0, 17, 0x81))
            .chain(kept.map(|index| (index, 18, 0x81)))
            .collect();
        assert_eq!(stops, expected, "index {index}");
        ROADSTOP_POOL.clean();
    }
}

/// `REF_ROADSTOPS`, which `ROAD`'s pointer fixing resolves through the pool: 0 is null,
/// `index + 1` the stop at `index`, and a free slot is refused.
#[test]
#[expect(unsafe_code, reason = "reads the pool's live stops")]
fn road_stop_references_resolve_through_the_pool() {
    let _lock = lock();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let fix = || {
        codec.read(SaveLoadAction::SLA_PTRS, &[], |services| {
            ROAD.fix_pointers(services)
        })
    };
    assert_eq!(
        load(&codec, &[(0, 17, 4), (3, 18, 1), (5, 19, 0)]).status,
        Ok(())
    );
    assert_eq!(fix().status, Ok(()));
    let stops: Vec<*mut RoadStop> = ROADSTOP_POOL.iter().collect();
    assert_eq!(
        stops
            .iter()
            .map(|&rs| read_field!(rs, next))
            .collect::<Vec<_>>(),
        [stops[1], stops[0], ptr::null_mut()]
    );
    ROADSTOP_POOL.clean();

    assert_eq!(load(&codec, &[(0, 17, 3), (3, 18, 0)]).status, Ok(()));
    let fixed = fix();
    assert_eq!(fixed.status, Err(SL_STATUS_CORRUPT));
    assert_eq!(fixed.error, b"Referencing invalid RoadStop");
    ROADSTOP_POOL.clean();
}

/// The indices `T::Iterate()` visits, and those of 0 to 4 for which `T::IsValidID` holds.
fn seen<const IS_WAYPOINT: bool>(s: &crate::services::Services) -> (Vec<u16>, Vec<u16>) {
    let valid =
        |&id: &u16| SpecializedStation::<IS_WAYPOINT>::is_valid_id(s, StationID::from_base(id));
    (
        SpecializedStation::<IS_WAYPOINT>::iterate(s)
            .map(|st| index(st).base())
            .collect(),
        (0..5).filter(valid).collect(),
    )
}

/// In a pool of a station, a hole, a waypoint and a station, `Station`'s and `Waypoint`'s statics
/// see their own kind and `BaseStation`'s see both. `REF_STATION` resolves a station; it refuses
/// the hole, the waypoint and an index whose low 16 bits name a station.
#[test]
fn station_references_and_statics_tell_stations_from_waypoints() {
    let mut stations = TestStations::new();
    let mut add = |id, facility| {
        stations.add(StationID::from_base(id), |st| {
            add_facilities(st, StationFacilities::from_element(facility));
        })
    };
    let first = add(0, StationFacility::Train);
    let waypoint = add(2, StationFacility::Waypoint);
    let last = add(3, StationFacility::Train);
    let shared = crate::services::Services {
        station_pool: stations.slot(),
        ..crate::test_tables::SHARED
    };
    assert_eq!(seen::<false>(&shared), (vec![0, 3], vec![0, 3]));
    assert_eq!(seen::<true>(&shared), (vec![2], vec![2]));
    assert_eq!(
        BaseStation::iterate(&shared).collect::<Vec<_>>(),
        [first, waypoint, last]
    );
    let two = StationID::from_base(2);
    assert_eq!(Waypoint::get_if_valid(&shared, two), waypoint);
    assert_eq!(Station::get_if_valid(&shared, two), ptr::null_mut());
    // `Get` asserts the extent, not the kind.
    assert_eq!(Station::get(&shared, two), waypoint);

    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let mut services = codec.services();
    services.shared = &raw const shared;
    for (reference, expected) in [
        (0, Some(ptr::null_mut())),
        (1, Some(first)),
        (2, None),
        (3, None),
        (4, Some(last)),
        (5, None),
        (65536 + 1, None),
    ] {
        let resolved = Cell::new(None);
        let fixed = TestCodec::read_with(&services, SaveLoadAction::SLA_PTRS, &[], |services| {
            let st = int_to_reference(services, reference, SLRefType::REF_STATION)?;
            resolved.set(Some(st.cast::<BaseStation>()));
            Ok(())
        });
        assert_eq!(resolved.get(), expected, "reference {reference}");
        if expected.is_none() {
            assert_eq!(fixed.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(fixed.error, b"Referencing invalid Station");
        }
    }
}
