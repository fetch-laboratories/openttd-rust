/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `CFollowTrackT` over named map cases. Each row is the original's, recorded by the follower
//! probe over the same tiles (#656).
use super::*;
use crate::map_func::fixture::{TestMap, statics};
use crate::rail_type::RailType;
use crate::road_type::RoadType;
use crate::station_type::{StationID, StationType};
use crate::test_kit::{TestStations, leak};
use crate::track_type::{TrackBits, Trackdir as Td};
use crate::vehicle_type::VehicleType;
use std::cell::Cell;
use std::ptr;

const OWNER: Owner = Owner::from_base(0);
const OTHER: Owner = Owner::from_base(1);
/// The tile a case starts on, and the one beside it to the north-east.
const OLD: TileIndex = TileIndex::from_base(5161);
const TILE: TileIndex = TileIndex::from_base(5160);
const STATION: StationID = StationID::from_base(4);
const NE: u8 = DiagDirection::DIAGDIR_NE.to_underlying();
const SW: u8 = DiagDirection::DIAGDIR_SW.to_underlying();
const UNLIMITED: i32 = i32::MAX;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static PBS: Cell<*const crate::pbs::PbsServices> = const { Cell::new(ptr::null()) };
}
extern "C" fn pbs_services(_: *const Services) -> *const crate::pbs::PbsServices {
    PBS.get()
}
extern "C" fn rail90(_: u8, _: u8, disallowed: bool) -> bool {
    disallowed
}
/// A rail type's record is its number, and each type is compatible with itself.
extern "C" fn rail_type_info(rail_type: RailType) -> *const crate::rail::RailTypeInfo {
    ptr::without_provenance(usize::from(rail_type.to_underlying()))
}
extern "C" fn compatible(info: *const crate::rail::RailTypeInfo) -> u64 {
    1 << info.addr()
}
/// `GetRailReservationTrackBits`: the track, from 1, in `m2`; only track X is reserved here.
#[expect(unsafe_code, reason = "reads the test's live PBS table")]
extern "C" fn rail_reservation(tile: u32) -> TrackBits {
    // SAFETY: The fixture's leaked tables.
    let w = World::new(unsafe { &*(*PBS.get()).shared });
    match w.types.m2(TileIndex::from_base(tile)).expect("a map tile") >> 8 {
        0 => TrackBits::TRACK_BIT_NONE,
        track => {
            assert_eq!(track, 1);
            TrackBits::TRACK_BIT_X
        }
    }
}
extern "C" fn no_limit(_: RoadType) -> u16 {
    0
}
extern "C" fn no_rail_limit(_: *const crate::rail::RailTypeInfo) -> u16 {
    0
}

/// A tile as `MakeRailNormal` and its siblings leave it; the other members are zero.
#[derive(Clone, Copy)]
struct Tile {
    kind: TileType,
    owner: Owner,
    m2: u16,
    m3: u8,
    m4: u8,
    m5: u8,
    m6: u8,
    m8: u16,
}
const NO_ROAD_TYPE: u8 = 63;
const NO_TRAM_TYPE: u16 = 63 << 6;
const TRAM_TYPE: u16 = (RoadType::ROADTYPE_TRAM.to_underlying() as u16) << 6;

const CLEAR: Tile = Tile {
    kind: TileType::MP_CLEAR,
    owner: OWNER,
    m2: 0,
    m3: 0,
    m4: 0,
    m5: 0,
    m6: 0,
    m8: 0,
};
const fn rail(bits: TrackBits) -> Tile {
    Tile {
        kind: TileType::MP_RAILWAY,
        m5: bits.to_underlying(),
        ..CLEAR
    }
}
const fn rail_depot(dir: u8) -> Tile {
    Tile {
        kind: TileType::MP_RAILWAY,
        m5: 3 << 6 | dir,
        ..CLEAR
    }
}
const fn tunnel(dir: u8) -> Tile {
    Tile {
        kind: TileType::MP_TUNNELBRIDGE,
        m5: dir,
        ..CLEAR
    }
}
const fn bridge(dir: u8) -> Tile {
    Tile {
        m5: 1 << 7 | dir,
        ..tunnel(dir)
    }
}
const fn platform(reserved: bool) -> Tile {
    Tile {
        kind: TileType::MP_STATION,
        m2: STATION.base(),
        m6: StationType::Rail.to_underlying() << 3 | (reserved as u8) << 2,
        ..CLEAR
    }
}
const fn road(bits: u8) -> Tile {
    Tile {
        kind: TileType::MP_ROAD,
        m5: bits,
        m8: NO_TRAM_TYPE,
        ..CLEAR
    }
}
const fn tram(bits: u8) -> Tile {
    Tile {
        kind: TileType::MP_ROAD,
        m3: bits,
        m4: NO_ROAD_TYPE,
        m8: TRAM_TYPE,
        ..CLEAR
    }
}
const fn road_depot(owner: Owner, dir: u8) -> Tile {
    Tile {
        kind: TileType::MP_ROAD,
        owner,
        m5: 2 << 6 | dir,
        m8: NO_TRAM_TYPE,
        ..CLEAR
    }
}
const fn bus_stop(dir: u8) -> Tile {
    Tile {
        kind: TileType::MP_STATION,
        m2: STATION.base(),
        m5: dir,
        m6: StationType::Bus.to_underlying() << 3,
        m8: NO_TRAM_TYPE,
        ..CLEAR
    }
}
const SEA: Tile = Tile {
    kind: TileType::MP_WATER,
    owner: Owner::OWNER_WATER,
    ..CLEAR
};

/// The follower's fields after a case, and the speed limit of the old tile.
#[derive(Debug, PartialEq, Eq)]
struct Row {
    followed: bool,
    new_tile: u32,
    new_td_bits: u16,
    exitdir: u8,
    /// `is_tunnel`, `is_bridge` and `is_station`.
    passed: [bool; 3],
    tiles_skipped: i32,
    err: ErrorCode,
    speed: i32,
}
const NOTHING: [bool; 3] = [false; 3];
fn row(followed: bool, new_tile: u32, new_td_bits: u16, exitdir: u8, err: ErrorCode) -> Row {
    Row {
        followed,
        new_tile,
        new_td_bits,
        exitdir,
        passed: NOTHING,
        tiles_skipped: 0,
        err,
        speed: UNLIMITED,
    }
}

/// The map of every case, its tables, the type masks and the locks they need.
struct Fixture {
    s: &'static Services,
    station: *mut crate::base_station_base::BaseStation,
    saved: (RoadTypes, RoadTypes),
    map: TestMap,
    _global: std::sync::MutexGuard<'static, ()>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // The lock is still held.
        crate::type_registry::exchange_roadtypes_road(self.saved.0);
        crate::type_registry::exchange_roadtypes_tram(self.saved.1);
    }
}

impl Fixture {
    fn new() -> Self {
        let global = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let saved = (
            crate::type_registry::exchange_roadtypes_road(RoadTypes::from_element(
                RoadType::ROADTYPE_ROAD,
            )),
            crate::type_registry::exchange_roadtypes_tram(RoadTypes::from_element(
                RoadType::ROADTYPE_TRAM,
            )),
        );
        crate::bridge::reset_bridges();
        let map = TestMap::new(7, 7);
        let (station_pool, station) = TestStations::one(STATION, |_| {});
        let movement = leak(crate::movement::MovementServices {
            road_type_speed: no_limit,
            ..crate::test_tables::MOVEMENT
        });
        let s = leak(Services {
            map: statics(),
            movement: ptr::from_ref(movement),
            pbs_services,
            rail_type_compatible_railtypes: compatible,
            rail_type_info,
            rail_type_max_speed: no_rail_limit,
            station_pool,
            ..crate::test_tables::SHARED
        });
        PBS.set(leak(crate::pbs::PbsServices {
            shared: s,
            rail: leak(crate::services::RailMapServices {
                rail_reservation,
                ..crate::test_tables::RAIL_MAP
            }),
            rail90,
            ..crate::test_tables::PBS
        }));
        Self {
            s,
            station,
            saved,
            map,
            _global: global,
        }
    }

    fn put(&mut self, tile: TileIndex, t: Tile) {
        self.map.set_tile_type(tile, t.kind);
        self.map.with_world(|w| w.set_tile_owner(tile, t.owner));
        self.map.set_m2(tile, t.m2);
        self.map.set_m3(tile, t.m3);
        self.map.set_m4(tile, t.m4);
        self.map.set_m5(tile, t.m5);
        self.map.set_m6(tile, t.m6);
        self.map.set_m8(tile, t.m8);
    }

    /// Only `old` and the tiles north-east of it, in their order.
    fn land(&mut self, old: Tile, beside: &[Tile]) {
        for x in 0..8 {
            self.put(OLD - x, CLEAR);
        }
        self.put(OLD, old);
        for (tile, &t) in (1..).zip(beside) {
            self.put(OLD - tile, t);
        }
    }

    /// `Follow` from the old tile, then `MaskReservedTracks` where `mask` asks for it.
    fn follow(&self, ft: &mut CFollowTrackT, td: Td, mask: bool) -> Row {
        let mut followed = ft.follow(self.s, OLD, td);
        if mask && followed {
            followed = ft.mask_reserved_tracks(Pbs::acquire(self.s));
        }
        let mut minimum = -1;
        let speed = get_speed_limit(
            &World::new(self.s),
            ft.mode,
            ft.veh,
            ft.old_tile,
            Some(&mut minimum),
        );
        assert_eq!((minimum, ft.old_tile, ft.old_td), (0, OLD, td));
        Row {
            followed,
            new_tile: ft.new_tile.base(),
            new_td_bits: ft.new_td_bits.to_underlying(),
            exitdir: ft.exitdir.to_underlying(),
            passed: [ft.is_tunnel, ft.is_bridge, ft.is_station],
            tiles_skipped: ft.tiles_skipped,
            err: ft.err,
            speed,
        }
    }
}

fn rail_follower(allow90: bool) -> CFollowTrackT {
    CFollowTrackT::new(RAIL, None, OWNER, RailTypes::from_base(1), allow90)
}

/// Rails: another owner, another type, no track, a forbidden turn, a reservation, a depot's
/// reversal and the wrong sides of a tunnel and a bridge.
#[test]
fn rails_end_at_owners_types_turns_and_reservations() {
    const X: Tile = rail(TrackBits::TRACK_BIT_X);
    let mut f = Fixture::new();
    let ne = Td::TRACKDIR_X_NE;
    let refused = |bits, err| row(false, 5160, bits, NE, err);
    for (old, beside, expected) in [
        (X, X, row(true, 5160, 1, NE, ErrorCode::EC_NONE)),
        (
            X,
            Tile { owner: OTHER, ..X },
            refused(1, ErrorCode::EC_NO_WAY),
        ),
        (
            X,
            Tile {
                m8: RailType::RAILTYPE_MONO.to_underlying().into(),
                ..X
            },
            refused(1, ErrorCode::EC_RAIL_ROAD_TYPE),
        ),
        (X, CLEAR, refused(0, ErrorCode::EC_NO_WAY)),
        (
            rail_depot(SW),
            X,
            row(true, 5161, 256, SW, ErrorCode::EC_NONE),
        ),
        (X, tunnel(SW), refused(1, ErrorCode::EC_NO_WAY)),
        (X, bridge(SW), refused(1, ErrorCode::EC_NO_WAY)),
    ] {
        f.land(old, &[beside]);
        assert_eq!(f.follow(&mut rail_follower(true), ne, false), expected);
    }

    f.land(
        rail(TrackBits::TRACK_BIT_UPPER),
        &[rail(TrackBits::TRACK_BIT_LEFT)],
    );
    let upper = Td::TRACKDIR_UPPER_E;
    assert_eq!(
        f.follow(&mut rail_follower(false), upper, false),
        refused(0, ErrorCode::EC_90DEG)
    );
    assert_eq!(
        f.follow(&mut rail_follower(true), upper, false),
        row(true, 5160, 4096, NE, ErrorCode::EC_NONE)
    );

    f.land(X, &[X]);
    f.map
        .with_world(|w| w.set_track_reservation(TILE, TrackBits::TRACK_BIT_X));
    assert_eq!(
        f.follow(&mut rail_follower(true), ne, true),
        refused(0, ErrorCode::EC_RESERVED)
    );
}

/// Rails pass a tunnel, a bridge and its speed limit, and a platform, whose reserved middle tile
/// blocks it, in one step.
#[test]
fn rails_skip_tunnels_bridges_and_platforms() {
    const X: Tile = rail(TrackBits::TRACK_BIT_X);
    let mut f = Fixture::new();
    let ne = Td::TRACKDIR_X_NE;
    let skipped = |passed, speed| Row {
        passed,
        speed,
        tiles_skipped: 2,
        ..row(true, 5158, 1, NE, ErrorCode::EC_NONE)
    };
    f.land(tunnel(NE), &[CLEAR, CLEAR, tunnel(SW)]);
    assert_eq!(
        f.follow(&mut rail_follower(true), ne, false),
        skipped([true, false, false], UNLIMITED)
    );
    f.land(bridge(NE), &[CLEAR, CLEAR, bridge(SW)]);
    for tile in [TILE, TILE - 1] {
        // `SetBridgeMiddle(tile, AXIS_X)`.
        f.map.set_kind(tile, 1 << 2);
    }
    assert_eq!(
        f.follow(&mut rail_follower(true), ne, false),
        skipped([false, true, false], 32)
    );
    let station = [false, false, true];
    f.land(X, &[platform(false); 3]);
    assert_eq!(
        f.follow(&mut rail_follower(true), ne, false),
        skipped(station, UNLIMITED)
    );
    let w = World::new(f.s);
    let dir = DiagDirection::DIAGDIR_NE;
    assert_eq!(
        (
            crate::station::get_platform_length(&w, f.station, TILE - 1),
            crate::station::get_platform_length_in_direction(&w, TILE - 1, dir),
        ),
        (3, 2)
    );
    f.land(X, &[platform(false), platform(true), platform(false)]);
    assert_eq!(
        f.follow(&mut rail_follower(true), ne, true),
        Row {
            passed: station,
            tiles_skipped: 2,
            ..row(false, 5158, 0, NE, ErrorCode::EC_RESERVED)
        }
    );
}

/// Road vehicles turn round where the way ends, and trams only on a tile with one track bit.
#[test]
#[expect(unsafe_code, reason = "fills the test's own road state")]
fn road_vehicles_turn_round_and_trams_do_not() {
    const ROAD_X: u8 = RoadBits::ROAD_X.to_underlying();
    const ROAD_NE: u8 = RoadBits::ROAD_NE.to_underlying();
    let mut f = Fixture::new();
    let v = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
        ptr::null_mut(),
        VehicleType::VEH_ROAD,
    ));
    v.set_owner(OWNER);
    let ne = Td::TRACKDIR_X_NE;
    let mut check = |kind: RoadType, runs: bool, td, old, beside, expected| {
        let types = if runs {
            RoadTypes::from_element(kind)
        } else {
            RoadTypes::EMPTY
        };
        // SAFETY: The test's own live road state.
        unsafe {
            crate::road::set_roadtype(v.road(), kind);
            crate::road::set_compatible_roadtypes(v.road(), types);
        }
        f.land(old, &[beside]);
        let mut ft = CFollowTrackT::vehicle(ROAD, Some(v), RailTypes::INVALID_RAILTYPES, true);
        assert_eq!(f.follow(&mut ft, td, false), expected);
    };
    let turned = |err| row(true, 5161, 256, SW, err);
    let bus = RoadType::ROADTYPE_ROAD;
    let x = road(ROAD_X);
    check(
        bus,
        true,
        ne,
        x,
        x,
        row(true, 5160, 1, NE, ErrorCode::EC_NONE),
    );
    check(bus, true, ne, x, CLEAR, turned(ErrorCode::EC_NONE));
    check(
        bus,
        true,
        ne,
        x,
        road_depot(OTHER, SW),
        turned(ErrorCode::EC_OWNER),
    );
    check(bus, false, ne, x, x, turned(ErrorCode::EC_RAIL_ROAD_TYPE));
    check(
        bus,
        true,
        ne,
        x,
        bus_stop(NE),
        Row {
            passed: [false, false, true],
            ..turned(ErrorCode::EC_NO_WAY)
        },
    );
    check(
        bus,
        true,
        ne,
        bus_stop(SW),
        bus_stop(NE),
        turned(ErrorCode::EC_NONE),
    );

    let tram_type = RoadType::ROADTYPE_TRAM;
    let end = tram(ROAD_NE);
    check(
        tram_type,
        true,
        Td::TRACKDIR_X_SW,
        end,
        end,
        row(true, 5161, 1, NE, ErrorCode::EC_NONE),
    );
    let refused = |err| row(false, 5160, 1, NE, err);
    let x = tram(ROAD_X);
    check(tram_type, true, ne, x, end, refused(ErrorCode::EC_NO_WAY));
    check(
        tram_type,
        false,
        ne,
        x,
        x,
        refused(ErrorCode::EC_RAIL_ROAD_TYPE),
    );
}

/// A tram leaves a tile with one track bit only by that bit. The original keeps the tile and bits
/// of its last case, which a new follower has not.
#[test]
#[expect(unsafe_code, reason = "fills the test's own road state")]
fn a_tram_does_not_leave_a_single_bit_sideways() {
    let mut f = Fixture::new();
    let v = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
        ptr::null_mut(),
        VehicleType::VEH_ROAD,
    ));
    // SAFETY: The test's own live road state.
    unsafe { crate::road::set_roadtype(v.road(), RoadType::ROADTYPE_TRAM) };
    f.land(tram(8), &[tram(8)]);
    let mut ft = CFollowTrackT::vehicle(ROAD, Some(v), RailTypes::INVALID_RAILTYPES, true);
    assert!(!ft.follow(f.s, OLD, Td::TRACKDIR_Y_SE));
    assert_eq!(
        (ft.new_tile, ft.exitdir.to_underlying(), ft.err),
        (TileIndex::INVALID_TILE, 1, ErrorCode::EC_NO_WAY)
    );
}

/// Ships leave a sea tile by every track that starts at its side.
#[test]
fn ships_reach_every_track_of_the_sea() {
    let mut f = Fixture::new();
    f.land(SEA, &[SEA]);
    let mut ft = CFollowTrackT::vehicle(WATER, None, RailTypes::INVALID_RAILTYPES, true);
    assert_eq!(
        f.follow(&mut ft, Td::TRACKDIR_X_NE, false),
        row(true, 5160, 4105, NE, ErrorCode::EC_NONE)
    );
}
