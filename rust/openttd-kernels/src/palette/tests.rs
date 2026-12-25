/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The colour functions against the original's results (`blitter/oracle.txt`).

use super::*;
use crate::blitter::tests::{Digest, ORACLE};
use crate::oracle::{self, Section};
use crate::table::palette_convert::{PALMAP_D2W, PALMAP_W2D};
use std::collections::HashMap;
use std::fmt::Write as _;

/// Every key of both lookup tables.
fn check_nearest(oracle: &HashMap<&str, Section<'_>>) {
    oracle::check(
        oracle,
        "nearest",
        (0u8..64).map(|b| {
            let mut digest = Digest::new();
            for g in 0u8..64 {
                for r in 0u8..64 {
                    // The bits below the key differ.
                    let (r8, g8, b8) = (r << 2 | (g & 3), g << 2 | (b & 3), b << 2 | (r & 3));
                    digest.bytes(&[get_nearest_colour_index(r8, g8, b8)]);
                }
            }
            (format!("blue {b}"), format!("{b} {}", digest.text()))
        }),
    );
    let reshade: Vec<_> = (0..=255u8)
        .rev()
        .map(|b| get_nearest_colour_reshade_index(b).to_string())
        .collect();
    oracle::check(
        oracle,
        "reshade",
        [("brightness 255 to 0".to_owned(), reshade.join(" "))],
    );
}

/// The game thread fills the lookup tables, and the main thread then finds every colour there.
#[test]
#[expect(
    unsafe_code,
    reason = "reads the static table, which no search uses now"
)]
fn every_nearest_colour_is_the_originals() {
    let oracle = oracle::parse(ORACLE);
    std::thread::scope(|scope| scope.spawn(|| check_nearest(&oracle)).join().unwrap());
    // SAFETY: Only this test's thread is left.
    let is_filled = unsafe { &*PALETTE_LOOKUP.get() }.iter().all(|&i| i != 0);
    assert!(is_filled);
    check_nearest(&oracle);
}

#[test]
fn every_brightness_is_the_originals() {
    let oracle = oracle::parse(ORACLE);
    let grid = || (0..=255u8).step_by(17);
    oracle::check(
        &oracle,
        "brightness",
        (0..256).map(|brightness| {
            let mut digest = Digest::new();
            for r in grid() {
                for g in grid() {
                    for b in grid() {
                        let colour = Colour::new(r, g, b, r ^ b);
                        let c = really_adjust_brightness(colour, brightness);
                        digest.bytes(&[c.r, c.g, c.b, c.a]);
                    }
                }
            }
            (
                format!("brightness {brightness}"),
                format!("{brightness} {}", digest.text()),
            )
        }),
    );
}

/// The fixed palette in full, and digests of the two conversion tables, which were taken from
/// `table/palette_convert.h`.
#[test]
fn the_palette_tables_are_the_originals() {
    let oracle = oracle::parse(ORACLE);
    let mut text = format!("{} {}", PALETTE.first_dirty, PALETTE.count_dirty);
    for colour in PALETTE.palette {
        let _ = write!(text, " {:08x}", colour.data());
    }
    assert_eq!(oracle["palette"].case(0), Some(text.as_str()));

    let digest = |table: &[u8]| {
        let mut digest = Digest::new();
        digest.bytes(table);
        digest.text()
    };
    assert_eq!(digest(&PALMAP_W2D), "a2cf6ffff865d8f9");
    assert_eq!(digest(&PALMAP_D2W), "2e0f01ccc591be1e");
}

/// The current palette, which one test at a time uses.
#[expect(unsafe_code, reason = "each test has a process of its own")]
fn current() -> &'static mut Palette {
    // SAFETY: No reference outlives the statement that asks for it.
    unsafe { &mut *cur_palette() }
}

/// The dirty range of a palette.
fn dirty(palette: &Palette) -> (i32, i32) {
    (palette.first_dirty, palette.count_dirty)
}

#[test]
fn a_copy_takes_the_dirty_range_and_leaves_the_palette_clean() {
    current().clone_from(&PALETTE);
    let mut local = Palette {
        palette: [Colour::default(); 256],
        first_dirty: 0,
        count_dirty: 0,
    };

    (current().first_dirty, current().count_dirty) = (227, 28);
    assert!(copy_palette(&mut local, false));
    assert_eq!((dirty(&local), dirty(current())), ((227, 28), (227, 0)));
    assert_eq!(local.palette, PALETTE.palette);

    current().palette[3] = Colour::default();
    assert!(!copy_palette(&mut local, false));
    assert_eq!(local.palette, PALETTE.palette);
    assert_eq!(dirty(&local), (227, 28));

    assert!(copy_palette(&mut local, true));
    assert_eq!((dirty(&local), dirty(current())), ((0, 256), (227, 0)));
    assert_eq!(local.palette[3], Colour::default());
}

#[test]
fn the_animation_marks_a_clean_palette_that_it_changes() {
    crate::blitter::tests::select_animated(LandscapeType::Temperate);
    gfx_init_palettes();
    assert_eq!(dirty(current()), (0, 256));

    // What is dirty already stays that.
    do_palette_animations();
    assert_eq!(dirty(current()), (0, 256));

    // The colours change at the latest when the light of the radio tower does.
    current().count_dirty = 0;
    let before = current().palette;
    do_palette_animations();
    let is_changed = current().palette != before;
    assert_eq!(is_changed, current().count_dirty != 0);
    let mut changed = u32::from(is_changed);
    let mut unchanged = u32::from(!is_changed);
    for _ in 0..64 {
        let before = current().palette;
        (current().first_dirty, current().count_dirty) = (0, 0);
        do_palette_animations();
        if current().palette == before {
            assert_eq!(dirty(current()), (0, 0));
            unchanged += 1;
        } else {
            assert_eq!(dirty(current()), (227, 28));
            changed += 1;
        }
    }
    assert!(changed > 0 && unchanged > 0, "{changed} {unchanged}");
}
