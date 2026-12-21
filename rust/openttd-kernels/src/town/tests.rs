/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Unit tests for shared town globals across GUI and game threads.
#![deny(unsafe_code)]

use super::*;

extern "C" fn fixture_random(_: *mut std::ffi::c_void) -> u32 {
    0
}
/// Shared services over the static fixture map, for the rating test mode.
fn fixture_shared() -> Services {
    crate::services::fixture(std::ptr::null_mut(), fixture_random)
}

/// Serializes the tests that touch process-wide game state: the town owners and index,
/// the road and tram masks, the price table and the rating-test flag.
pub(crate) static GLOBAL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
#[expect(
    unsafe_code,
    reason = "reads and mutates serialized town test globals, building counts, and rating test scratch through raw pointers"
)]
fn gui_and_game_threads_share_original_globals() {
    let _guard = GLOBAL_LOCK.lock().unwrap();
    // Spawn/join serializes each access like the native game-state mutex.
    // Size a NewGRF-range house ID on the command thread before ottd:game.
    // SAFETY: Serialized by the lock; no view of the counts is live.
    unsafe {
        let counts = &mut *BUILDING_COUNTS.get();
        counts.ids.resize(4096, 0);
        counts.classes.resize(16, 0);
    }
    let ids = openttd_rust_town_global_id_counts();
    // SAFETY: Serialized by the lock; sized above and not resized until the end.
    let classes = unsafe { (*BUILDING_COUNTS.get()).classes.as_mut_ptr() };
    let mut owner = State {
        id_counts: vec![0; 4096],
        class_counts: vec![0; 16],
        ..State::default()
    };
    owner.simulation.ratings[0] = 77;
    let address = (&raw mut owner) as usize;
    assert!(!generating_exchange(true));
    clear_house_candidates();
    add_house_candidate(110, 1);
    set_town_rating_test_mode(&fixture_shared(), true);
    let (id_pointer, class_pointer, rating) = std::thread::spawn(move || {
        let owner = address as *mut State;
        assert!(generating_exchange(false));
        assert_eq!(take_house_candidate(0), (110, 1));
        add_house_candidate(4095, 1);
        // SAFETY: Owner lives on the suspended parent stack; spawn/join prevents
        // concurrent reads and every index is valid in both sized owners.
        unsafe {
            increase_building(owner, 110, 15);
        }
        {
            // SAFETY: Serialized access; same process-wide test scratch.
            let test = unsafe { &mut *RATING_TEST.get() };
            assert_eq!(test.depth, 1);
            test.ratings.insert(42, -99);
        };
        // SAFETY: The parent does not touch its live owner until this join.
        let rating = unsafe {
            get_rating(
                owner,
                std::ptr::without_provenance(42),
                CompanyID::from_base(0),
            )
        };
        (
            openttd_rust_town_global_id_counts().data as usize,
            // SAFETY: The parent does not touch the counts until this join.
            unsafe { (*BUILDING_COUNTS.get()).classes.as_ptr() } as usize,
            rating,
        )
    })
    .join()
    .unwrap();
    assert_eq!(ids.data as usize, id_pointer);
    assert_eq!(classes as usize, class_pointer);
    assert_eq!(rating, -99);
    assert_eq!(take_house_candidate(0), (4095, 1));
    assert!(!generating_exchange(false));
    // SAFETY: Child has joined; original pointers remain valid without resize.
    unsafe {
        assert_eq!(*ids.data.cast::<u32>().add(110), 1);
        assert_eq!(*classes.add(15), 1);
        assert_eq!(
            get_rating(
                &raw const owner,
                std::ptr::without_provenance(42),
                CompanyID::from_base(0)
            ),
            -99
        );
        decrease_building(&raw mut owner, 110, 15);
        assert_eq!(*ids.data.cast::<u32>().add(110), 0);
        assert_eq!(*classes.add(15), 0);
    }
    assert_eq!(owner.id_counts[110], 0);
    set_town_rating_test_mode(&fixture_shared(), false);
    assert_eq!(
        // SAFETY: Test scratch is disabled; the live owner's rating is restored.
        unsafe {
            get_rating(
                &raw const owner,
                std::ptr::without_provenance(42),
                CompanyID::from_base(0),
            )
        },
        77
    );
    // SAFETY: Serialized by the lock; the views above are no longer used.
    unsafe {
        let counts = &mut *BUILDING_COUNTS.get();
        counts.ids.clear();
        counts.classes.clear();
    }
}
