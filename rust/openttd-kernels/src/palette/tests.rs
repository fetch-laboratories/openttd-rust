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
use std::collections::HashMap;
use std::sync::OnceLock;

/// Bind the original's `_palette`, which the oracle holds, and return it.
#[expect(unsafe_code, reason = "binds a palette that lives for the process")]
pub(crate) fn bind(oracle: &HashMap<&str, Section<'_>>) -> &'static Palette {
    static ONCE: OnceLock<Palette> = OnceLock::new();
    let palette = ONCE.get_or_init(|| {
        let mut fields = oracle["palette"].case(0).unwrap().split(' ');
        let mut number = || fields.next().unwrap().parse().unwrap();
        let (first_dirty, count_dirty) = (number(), number());
        let colours: Vec<_> = fields
            .map(|data| Colour::from_data(u32::from_str_radix(data, 16).unwrap()))
            .collect();
        Palette {
            palette: colours.try_into().unwrap(),
            first_dirty,
            count_dirty,
        }
    });
    // SAFETY: The palette is in a static and never changes.
    unsafe { openttd_rust_palette_bind(palette) };
    palette
}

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

/// The game thread searches the palette that the main thread bound, and the main thread then
/// finds every colour in the tables: a search of the black palette would not give it.
#[test]
#[expect(unsafe_code, reason = "binds a palette that lives for the process")]
fn every_nearest_colour_is_the_originals() {
    static BLACK: Palette = Palette {
        palette: [Colour::new(0, 0, 0, 0); 256],
        first_dirty: 0,
        count_dirty: 0,
    };
    let oracle = oracle::parse(ORACLE);
    bind(&oracle);
    std::thread::scope(|scope| scope.spawn(|| check_nearest(&oracle)).join().unwrap());
    // SAFETY: The palette is a static and never changes.
    unsafe { openttd_rust_palette_bind(&raw const BLACK) };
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
