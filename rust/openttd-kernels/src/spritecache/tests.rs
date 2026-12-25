/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The accounting of the cache where no run of the game shows it.

use super::testing::{is_loaded, set_sprite};
use super::*;
use crate::blitter::tests::select_animated;
use crate::landscape_type::LandscapeType;

/// Load a sprite of `size` bytes, last used at `lru`, and count its bytes.
fn load(sprite: SpriteID, size: usize, lru: u32) {
    set_sprite(sprite, SpriteType::Normal, 1, &vec![0; size]);
    with_entry(sprite, |sc| sc.lru = lru);
    with_cache(|cache| cache.bytes_used += size);
}

/// The loaded ones of the sprites 0 to 9.
fn loaded() -> Vec<SpriteID> {
    (0..10).filter(|&sprite| is_loaded(sprite)).collect()
}

fn bytes_used() -> usize {
    with_cache(|cache| cache.bytes_used)
}

/// The number, the bytes and the remaining sprites of a deletion.
fn delete(to_remove: usize) -> (usize, usize, Vec<SpriteID>) {
    let candidates = with_cache(|cache| cache.delete_entries(to_remove));
    (candidates.heap.len(), candidates.bytes, loaded())
}

#[test]
fn the_least_recently_used_sprites_go_until_enough_bytes_are_free() {
    for (sprite, lru) in [(1, 20), (2, 50), (3, 40), (5, 10), (8, 30)] {
        load(sprite, 100, lru);
    }
    // 1 and 2 have enough bytes. Then 3 replaces 2, and 5 replaces 3.
    assert_eq!(delete(150), (2, 200, vec![2, 3, 8]));
    assert_eq!(bytes_used(), 300);
}

#[test]
fn the_sprite_that_completes_the_bytes_counts_twice() {
    load(1, 100, 50);
    load(2, 100, 10);
    load(3, 100, 60);
    // 2 completes the 150 bytes, and the second loop takes it again. Both copies are older than 1,
    // so together they replace it.
    assert_eq!(delete(150), (2, 200, vec![1, 3]));
    assert_eq!(bytes_used(), 100);
}

#[test]
fn the_lru_counter_and_its_values_restart_together() {
    select_animated(LandscapeType::Temperate);
    for (sprite, lru) in [(1, 0), (2, 0x8000_0000), (3, 0x8000_0001), (4, 0xBFFF_FFFF)] {
        load(sprite, 1, lru);
    }
    load(5, 1, 0x9000_0000);
    with_entry(5, |sc| sc.ptr = SpriteData::NULL);
    let state = || {
        let lru = [1, 2, 3, 4, 5].map(|sprite| with_entry(sprite, |sc| sc.lru));
        (with_cache(|cache| cache.lru_counter), lru)
    };

    with_cache(|cache| cache.lru_counter = 0xBFFF_FFFF);
    let before = [0, 0x8000_0000, 0x8000_0001, 0xBFFF_FFFF, 0x9000_0000];
    increase_sprite_lru();
    assert_eq!(state(), (0xBFFF_FFFF, before));

    with_cache(|cache| cache.lru_counter = 0xC000_0000);
    increase_sprite_lru();
    // An entry without a sprite keeps its value.
    let after = [0, 0, 1, 0x3FFF_FFFF, 0x9000_0000];
    assert_eq!(state(), (0x4000_0000, after));
}

#[test]
fn a_copy_onto_an_unloaded_sprite_wraps_the_count_and_the_next_loop_clears_the_cache() {
    select_animated(LandscapeType::Temperate);
    load(1, 100, 10);
    load(2, 100, 20);
    load(3, 50, 30);

    // Over a loaded sprite, whose length the entry keeps.
    dup_sprite(1, 2);
    assert_eq!((loaded(), bytes_used()), (vec![1, 3], 150));
    increase_sprite_lru();
    assert_eq!(loaded(), [1, 3]);

    // Over the same entry, which has no sprite any more.
    dup_sprite(1, 2);
    dup_sprite(3, 2);
    assert_eq!(
        (loaded(), bytes_used()),
        (vec![1, 3], 50_usize.wrapping_neg())
    );
    increase_sprite_lru();
    assert_eq!(loaded(), []);
}
