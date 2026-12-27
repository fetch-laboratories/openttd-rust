/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What the drawn scenes do not tell apart: the links of the hash after a redraw, a dedicated
//! server, bounding boxes in the directions and lengths no save has, and clicks between vehicles.
use super::testing::{bind_dedicated, bind_with_screen, blank_sprite};
use super::*;
use crate::direction_type::Direction;
use crate::sprite::SpriteBounds;
use crate::test_tables::VEHICLE;
use crate::zoom_type::ZoomLevel;

/// A sprite of 40 by 24 pixels whose place is its middle.
const SPRITE: u32 = 700;

/// A vehicle of a kind with the test's sprite at a place, before its first update.
fn vehicle(kind: VehicleType, x: i32, y: i32) -> VehicleRef {
    let v = VehicleRef::of(VehicleRecord::new(ptr::null_mut(), kind));
    v.set_xy(x, y);
    v.set_sprite_seq(SPRITE);
    v
}

fn bind_sprites() {
    bind_with_screen();
    blank_sprite(SPRITE, (40, 24), (-20, -12));
}

/// The vehicles of a bucket, front first. Each names the pointer that names it.
#[expect(unsafe_code, reason = "reads the links of the test's live records")]
fn linked(hash: *mut *mut VehicleRecord) -> Vec<VehicleRef> {
    let mut found = Vec::new();
    let mut link = hash;
    // SAFETY: A bucket, or a link of a live record.
    while let Some(v) = VehicleRef::of_nullable(unsafe { link.read() }) {
        assert_eq!(v.hash_viewport_prev(), link);
        found.push(v);
        link = v.hash_viewport_next_address();
    }
    found
}

/// The bucket of a vehicle's place.
fn bucket_at(v: VehicleRef) -> *mut *mut VehicleRecord {
    bucket_of(v.coord().left, v.coord().top)
}

/// A redraw changes `coord` and leaves the vehicle in its bucket (`ViewportAddVehicles`), so the
/// next update takes it for one that is already where it goes, and a deletion unlinks it from a
/// bucket that its last place does not give.
#[test]
fn a_redraw_leaves_a_vehicle_in_a_bucket_that_its_place_does_not_give() {
    bind_sprites();
    let [behind, v, before] = [0, 1, 2].map(|_| vehicle(VehicleType::VEH_SHIP, 100, 900));
    for v in [behind, v, before] {
        update_place_on_viewport(v, true);
    }
    let first = bucket_at(v);
    assert_eq!(linked(first), [before, v, behind]);

    // The new image reaches far to the left, over the edge of the bucket.
    blank_sprite(SPRITE + 1, (900, 24), (-880, -12));
    v.set_sprite_seq(SPRITE + 1);
    update_bounding_box_coordinates(v, false);
    let second = bucket_at(v);
    assert_ne!(first, second);
    assert_eq!(linked(first), [before, v, behind]);

    // The update finds the old and the new place in one bucket, which is not the vehicle's.
    update_place_on_viewport(v, true);
    assert_eq!(bucket_at(v), second);
    assert_eq!(linked(first), [before, v, behind]);
    assert_eq!(linked(second), []);

    remove_from_viewport_hash(v);
    assert_eq!(linked(first), [before, behind]);
    remove_from_viewport_hash(before);
    assert_eq!(linked(first), [behind]);
    remove_from_viewport_hash(behind);
    assert_eq!(linked(first), []);
}

/// On a dedicated server `SpecializedVehicle::UpdateViewport` does nothing, before its
/// `UpdateDeltaXY`, and `Vehicle::UpdateViewport`, which rotors and effects take, does all.
#[test]
fn a_dedicated_server_updates_only_the_place() {
    bind_dedicated();
    let v = vehicle(VehicleType::VEH_EFFECT, 64, 64);
    update_viewport(&VEHICLE, v, true, true);
    assert_eq!(v.bounds(), SpriteBounds::default());
    assert_eq!(v.coord().left, INVALID_COORD);
    assert!(!v.revalidate_before_draw());

    update_place_on_viewport(v, true);
    let place = remap_coords(64, 64, 0);
    assert_eq!((v.coord().left, v.coord().top), (place.x, place.y));
    assert_eq!(v.old_coord(), v.coord());
    assert_eq!(linked(bucket_at(v)), [v]);
}

/// The members of a box: its origin, extent and offset.
fn members(v: VehicleRef) -> [[i32; 3]; 3] {
    let SpriteBounds {
        origin,
        extent,
        offset,
    } = v.bounds();
    [
        [origin.x, origin.y, origin.z].map(i32::from),
        [extent.x, extent.y, extent.z].map(i32::from),
        [offset.x, offset.y, offset.z].map(i32::from),
    ]
}

const DIRECTIONS: [Direction; 8] = [
    Direction::DIR_N,
    Direction::DIR_NE,
    Direction::DIR_E,
    Direction::DIR_SE,
    Direction::DIR_S,
    Direction::DIR_SW,
    Direction::DIR_W,
    Direction::DIR_NW,
];

/// `Train::UpdateDeltaXY` (`train_cmd.cpp`) of a flipped wagon of length 5: it takes the box of the
/// opposite direction, half a pixel along, and rounds half of what it is short by up.
#[test]
fn a_flipped_train_of_odd_length_has_the_box_of_the_other_direction() {
    use crate::train::{Handle, VehicleRailFlag};
    let engine = crate::engine_type::EngineID::from_base(0);
    let mut lifecycle = Box::new(crate::engine::Lifecycle::default());
    lifecycle.r#type = VehicleType::VEH_TRAIN;
    lifecycle.vehicle_info_type = VehicleType::VEH_TRAIN;
    let vs = VehicleServices {
        engine_pool: crate::test_kit::TestEngines::one(engine, Box::into_raw(lifecycle)),
        ..VEHICLE
    };
    let v = vehicle(VehicleType::VEH_TRAIN, 0, 0);
    v.set_engine_type(engine);
    v.gcache().set_cached_veh_length(5);
    let train = Handle::from_vehicle(v);
    train.set_flags(train.flags().flip(VehicleRailFlag::Flipped));

    let expected = [
        [[-1, -1, 0], [3, 3, 6], [-2, -2, 0]], // S
        [[-3, -1, 0], [5, 3, 6], [-2, 0, 0]],  // SW
        [[-1, -1, 0], [3, 3, 6], [-2, 2, 0]],  // W
        [[-1, -2, 0], [3, 5, 6], [0, 1, 0]],   // NW
        [[-1, -1, 0], [3, 3, 6], [2, 2, 0]],   // N
        [[-2, -1, 0], [5, 3, 6], [1, 0, 0]],   // NE
        [[-1, -1, 0], [3, 3, 6], [2, -2, 0]],  // E
        [[-1, -3, 0], [3, 5, 6], [0, -2, 0]],  // SE
    ];
    for (direction, expected) in DIRECTIONS.into_iter().zip(expected) {
        v.set_direction(direction);
        update_delta_xy(&vs, v);
        assert_eq!(members(v), expected, "{direction:?}");
    }
}

/// `RoadVehicle::UpdateDeltaXY` (`roadveh_cmd.cpp`) of a part of length 4.
#[test]
fn a_short_road_vehicle_has_a_box_for_each_direction() {
    let v = vehicle(VehicleType::VEH_ROAD, 0, 0);
    v.gcache().set_cached_veh_length(4);
    let expected = [
        [[-1, -1, 0], [3, 3, 6], [2, 2, 0]],   // N
        [[-3, -1, 0], [4, 3, 6], [1, 0, 0]],   // NE
        [[-1, -1, 0], [3, 3, 6], [2, -2, 0]],  // E
        [[-1, 1, 0], [3, 4, 6], [0, -3, 0]],   // SE
        [[-1, -1, 0], [3, 3, 6], [-2, -2, 0]], // S
        [[1, -1, 0], [4, 3, 6], [-3, 0, 0]],   // SW
        [[-1, -1, 0], [3, 3, 6], [-2, 2, 0]],  // W
        [[-1, -3, 0], [3, 4, 6], [0, 1, 0]],   // NW
    ];
    for (direction, expected) in DIRECTIONS.into_iter().zip(expected) {
        v.set_direction(direction);
        update_delta_xy(&VEHICLE, v);
        assert_eq!(members(v), expected, "{direction:?}");
    }
}

/// `Ship::UpdateDeltaXY` (`ship_cmd.cpp`): a ship that turns keeps the box of its old rotation at
/// the place where it began to turn.
#[test]
fn a_turning_ship_keeps_the_box_at_its_old_place() {
    let v = vehicle(VehicleType::VEH_SHIP, 98, 203);
    let ship = crate::ship_control::Ship::of(v);
    ship.set_rotation(Direction::DIR_NE);
    ship.set_rotation_x_pos(100);
    ship.set_rotation_y_pos(200);
    for (direction, origin) in [
        (Direction::DIR_NE, [-16, -3, 0]),
        (Direction::DIR_E, [-14, -6, 0]),
    ] {
        v.set_direction(direction);
        update_delta_xy(&VEHICLE, v);
        assert_eq!(members(v), [origin, [32, 6, 6], [0, 0, 0]], "{direction:?}");
    }
}

/// `CheckClickOnVehicle`: the vehicle whose middle is nearer, and between two that are equally near
/// the first in the hash, which moved there last. Hidden and unclickable ones are none, nor is
/// anything outside the viewport.
#[test]
fn a_click_takes_the_nearer_vehicle_and_then_the_first_in_the_hash() {
    bind_sprites();
    // The middles of their images are 16 apart, at (3, 803) and (19, 803).
    let [first, last] = [(100, 100), (99, 101)].map(|(x, y)| vehicle(VehicleType::VEH_SHIP, x, y));
    update_place_on_viewport(first, true);
    update_place_on_viewport(last, true);
    let vp = Viewport {
        virtual_left: -100,
        virtual_top: 700,
        zoom: ZoomLevel::Min,
        ..crate::viewport::testing::view(Rect {
            left: 10,
            top: 20,
            right: 410,
            bottom: 320,
        })
    };
    let click = |x: i32, y: i32| check_click_on_vehicle(&vp, x + 100 + 10, y - 700 + 20);

    assert_eq!(click(10, 803), Some(first));
    assert_eq!(click(11, 803), Some(last));
    assert_eq!(click(11, 820), None);
    assert_eq!(click(-101, 803), None);

    last.set_vehstatus(last.vehstatus().set(VehState::Unclickable));
    assert_eq!(click(11, 803), Some(first));
    first.set_vehstatus(first.vehstatus().set(VehState::Hidden));
    assert_eq!(click(11, 803), None);
}
