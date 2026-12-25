/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `ResetObjects` and `ObjectOverrideManager::SetEntitySpec` over the Rust specs, with
//! expectations from `table/object_land.h` and `newgrf_commons.cpp` of the pinned original.
use super::*;
use crate::override_manager::{self, EntityIDMapping};
use crate::table::strings::{
    STR_LAI_OBJECT_DESCRIPTION_COMPANY_HEADQUARTERS, STR_LAI_OBJECT_DESCRIPTION_COMPANY_OWNED_LAND,
    STR_LAI_OBJECT_DESCRIPTION_LIGHTHOUSE, STR_LAI_OBJECT_DESCRIPTION_TRANSMITTER,
    STR_TOWN_BUILDING_NAME_STATUE_1,
};

extern "C" fn record_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    panic!("no assertion fails");
}

/// The specs, as `(local_id, class_index, name, size, build, clear, height, climate,
/// generate_amount, flags, views, end_of_life_date)`, after checking each has animation speed 2.
type Row = (u16, u16, StringID, u8, u8, u8, u8, u8, u8, u16, u8, i32);
#[expect(unsafe_code, reason = "a read of the specs between entries")]
fn rows() -> Vec<Row> {
    // SAFETY: The module's contract; no entry runs during the read.
    unsafe { (*ObjectSpec::storage()).specs.as_slice() }
        .iter()
        .map(|s| {
            assert_eq!(s.animation.speed, 2);
            (
                s.grf_prop.local_id,
                s.class_index.to_underlying(),
                s.name,
                s.size,
                s.build_cost_multiplier,
                s.clear_cost_multiplier,
                s.height,
                s.climate.base(),
                s.generate_amount,
                s.flags.base(),
                s.views,
                s.end_of_life_date.base(),
            )
        })
        .collect()
}

/// `ResetObjects` replaces the specs with the five originals of `object_land.h`'s `M` rows,
/// each with its index as `local_id`, then gives the lighthouse the class `LTHS` and the
/// transmitter `TRNS` (the default classes `InsertDefaults` allocated, 0 and 1); the others
/// keep the invalid class.
#[test]
#[expect(unsafe_code, reason = "a write of the specs between entries")]
fn reset_objects_yields_the_originals_and_their_classes() {
    if crate::services_assert::isolate_test_check(
        "newgrf_object::tests::reset_objects_yields_the_originals_and_their_classes",
        record_assertion,
    ) {
        return;
    }
    ObjectClass::reset();
    // A stale spec, which the reset clears.
    // SAFETY: The module's contract; no entry runs during the write.
    unsafe {
        (*ObjectSpec::storage()).specs.push(ObjectSpec::DEFAULT);
    }
    reset_objects();
    let eol = crate::timer_game_calendar::CalendarTime::MAX_DATE.base() + 1;
    assert_eq!(
        rows(),
        [
            (
                0,
                1,
                STR_LAI_OBJECT_DESCRIPTION_TRANSMITTER,
                0x11,
                0,
                0,
                10,
                0b0111,
                15,
                0b11,
                1,
                eol
            ),
            (
                1,
                0,
                STR_LAI_OBJECT_DESCRIPTION_LIGHTHOUSE,
                0x11,
                0,
                0,
                8,
                0b0011,
                8,
                0x2003,
                1,
                eol
            ),
            (
                2,
                u16::MAX,
                STR_TOWN_BUILDING_NAME_STATUE_1,
                0x11,
                0,
                0,
                5,
                0b1111,
                0,
                0x83,
                1,
                eol
            ),
            (
                3,
                u16::MAX,
                STR_LAI_OBJECT_DESCRIPTION_COMPANY_OWNED_LAND,
                0x11,
                10,
                10,
                0,
                0b1111,
                0,
                0xB4,
                1,
                eol
            ),
            (
                4,
                u16::MAX,
                STR_LAI_OBJECT_DESCRIPTION_COMPANY_HEADQUARTERS,
                0x22,
                0,
                0,
                7,
                0b1111,
                0,
                0x82,
                1,
                eol
            ),
        ]
    );
}

/// A file's spec with `local_id`, the file's GRF ID and badges `badges`.
fn file_spec(local_id: u16, badges: &[u32]) -> ObjectSpec {
    let mut spec = ObjectSpec {
        views: 1,
        badges: NativeVec::from_vec(badges.iter().map(|&b| BadgeID::from_base(b)).collect()),
        ..ObjectSpec::DEFAULT
    };
    spec.grf_prop.local_id = local_id;
    spec.grf_prop.grfid = 0x4142_4344;
    spec
}

/// The local ID and badges of each spec.
#[expect(unsafe_code, reason = "a read of the specs between entries")]
fn slots() -> Vec<(u16, u8, Vec<u32>)> {
    // SAFETY: The module's contract; no entry runs during the read.
    unsafe { (*ObjectSpec::storage()).specs.as_slice() }
        .iter()
        .map(|s| {
            (
                s.grf_prop.local_id,
                s.views,
                s.badges.iter().map(|b| b.base()).collect(),
            )
        })
        .collect()
}

/// `SetEntitySpec` takes a mapping the savegame defined before it allocates a new ID, fills the
/// gap below a slot past the specs with default records, and its move drops the badges of the
/// slot it replaces. Out of IDs, it leaves both the specs and the file's spec as they are.
#[test]
#[expect(unsafe_code, reason = "the object manager in a process with one test")]
fn set_entity_spec_reuses_saved_mappings_and_fills_gaps() {
    if crate::services_assert::isolate_test_check(
        "newgrf_object::tests::set_entity_spec_reuses_saved_mappings_and_fills_gaps",
        record_assertion,
    ) {
        return;
    }
    ObjectClass::reset();
    let _managers = override_manager::fixture::Managers::install();
    // The savegame mapped local ID 3 of the file to type 7, and another file has every type
    // from 9.
    // SAFETY: The fixture's lock; no other reference reaches a mapping.
    unsafe {
        let manager = &mut *override_manager::object_mngr();
        for id in 9..manager.max_entities() {
            *manager.mappings(id) = EntityIDMapping {
                grfid: 1,
                entity_id: id,
                substitute_id: 0,
            };
        }
        let map = manager.mappings(7);
        (*map).grfid = 0x4142_4344;
        (*map).entity_id = 3;
    }
    reset_objects();
    let mut saved = file_spec(3, &[]);
    set_entity_spec(&raw mut saved);
    let mut slots_now = slots();
    assert_eq!(slots_now.len(), 8);
    assert_eq!(
        slots_now[5..],
        [(0, 0, vec![]), (0, 0, vec![]), (3, 1, vec![])]
    );
    // A new local ID takes the first free ID from the offset: 5, whose badges go.
    // SAFETY: As above; the specs are read between entries.
    unsafe {
        (&mut (*ObjectSpec::storage()).specs)[5]
            .badges
            .push(BadgeID::from_base(7));
    };
    let mut new = file_spec(4, &[8]);
    set_entity_spec(&raw mut new);
    slots_now = slots();
    assert_eq!(slots_now[5], (4, 1, vec![8]));
    // ID 6, then 8; every later one is taken, so the last spec stays in the file.
    let mut six = file_spec(5, &[]);
    set_entity_spec(&raw mut six);
    let mut eight = file_spec(6, &[]);
    set_entity_spec(&raw mut eight);
    assert_eq!(slots().len(), 9);
    let before = slots();
    let mut kept = file_spec(9, &[3]);
    set_entity_spec(&raw mut kept);
    assert_eq!(slots(), before);
    assert_eq!(
        (kept.grf_prop.local_id, kept.views, kept.badges.len()),
        (9, 1, 1)
    );
}
