/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The record of the window's pixels.
//!
//! A record is a sequence of little-endian 32-bit words: for each update that changes a
//! pixel `FRAME`, the round, the step, the width, the height and the number of words that
//! follow: for each run of changed pixels its first pixel, its length and its pixels. A window of another size is
//! recorded whole. `STEP` with the round and the step marks the start of a step.

/// The first word of an update.
const FRAME: u32 = u32::from_le_bytes(*b"FRAM");
/// The first word of a step.
const STEP: u32 = u32::from_le_bytes(*b"STEP");

/// The record of a step's start.
pub fn step_start(round: u32, step: u32) -> [u32; 3] {
    [STEP, round, step]
}

/// The colours of a pixel; its fourth byte is not shown and differs without a reason.
const COLOURS: u32 = 0x00FF_FFFF;

/// A rectangle as SDL passes it.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A window's pixels, `pitch` to a row.
pub struct Pixels<'a> {
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
    pub words: &'a [u32],
}

/// The rows of a frame in the other order: OpenGL's first row is the lowest.
pub fn turned_over(words: &[u32], width: usize) -> Vec<u32> {
    words.rchunks(width.max(1)).flatten().copied().collect()
}

/// What a player sees: the pixels of the updated rectangles, from all updates so far.
#[derive(Default)]
pub struct Screen {
    width: usize,
    height: usize,
    shown: Vec<u32>,
}

/// A count of pixels as the record writes it.
fn word(count: usize) -> u32 {
    u32::try_from(count).expect("a window has fewer than 2^32 pixels")
}

impl Screen {
    /// Take the updated rectangles over from the window. Returns the update's record, which
    /// is empty when no pixel changed.
    pub fn update(
        &mut self,
        round: u32,
        step: u32,
        pixels: &Pixels<'_>,
        rects: &[Rect],
    ) -> Vec<u32> {
        let whole = [Rect {
            x: 0,
            y: 0,
            w: i32::MAX,
            h: i32::MAX,
        }];
        let resized = (self.width, self.height) != (pixels.width, pixels.height);
        if resized {
            (self.width, self.height) = (pixels.width, pixels.height);
            // No colour, so every pixel counts as changed.
            self.shown = vec![u32::MAX; pixels.width * pixels.height];
        }
        let mut record = vec![FRAME, round, step, word(self.width), word(self.height), 0];
        for rect in if resized { &whole } else { rects } {
            let columns = Self::clip(rect.x, rect.w, self.width);
            for row in Self::clip(rect.y, rect.h, self.height) {
                self.update_row(row, columns.clone(), pixels, &mut record);
            }
        }
        record[5] = word(record.len() - 6);
        if record[5] == 0 { Vec::new() } else { record }
    }

    /// The part of `start..start + length` inside `0..limit`.
    fn clip(start: i32, length: i32, limit: usize) -> std::ops::Range<usize> {
        let end = usize::try_from(start.saturating_add(length))
            .unwrap_or(0)
            .min(limit);
        usize::try_from(start).unwrap_or(0).min(end)..end
    }

    /// Record the runs of changed pixels in a part of one row.
    fn update_row(
        &mut self,
        row: usize,
        columns: std::ops::Range<usize>,
        pixels: &Pixels<'_>,
        record: &mut Vec<u32>,
    ) {
        let mut run = None;
        for column in columns {
            let colour = pixels.words[row * pixels.pitch + column] & COLOURS;
            let at = row * self.width + column;
            if self.shown[at] == colour {
                run = None;
                continue;
            }
            self.shown[at] = colour;
            let length = *run.get_or_insert_with(|| {
                record.extend([word(at), 0]);
                record.len() - 1
            });
            record[length] += 1;
            record.push(colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(words: &[u32]) -> Pixels<'_> {
        Pixels {
            width: 3,
            height: 2,
            pitch: 4,
            words,
        }
    }

    #[test]
    fn the_lowest_row_comes_last() {
        assert_eq!(turned_over(&[5, 6, 3, 4, 1, 2], 2), [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn only_changed_pixels_of_updated_rectangles_are_recorded() {
        let mut screen = Screen::default();
        let mut words = [0; 8];
        assert_eq!(
            &step_start(1, 0).map(u32::to_le_bytes).concat()[..5],
            b"STEP\x01"
        );
        let first = screen.update(1, 0, &pixels(&words), &[]);
        assert_eq!(first, [FRAME, 1, 0, 3, 2, 10, 0, 3, 0, 0, 0, 3, 3, 0, 0, 0]);

        words = [0xFF00_0000, 5, 6, 9, 7, 0, 8, 9];
        // The fourth byte and the padding do not count, and the rectangle leaves out row 1.
        let row = Rect {
            x: 0,
            y: -1,
            w: 9,
            h: 2,
        };
        assert_eq!(
            screen.update(2, 1, &pixels(&words), &[row]),
            [FRAME, 2, 1, 3, 2, 4, 1, 2, 5, 6]
        );
        assert_eq!(screen.update(3, 1, &pixels(&words), &[row]), [0_u32; 0]);
        let rest = Rect {
            x: 0,
            y: 1,
            w: 3,
            h: 1,
        };
        assert_eq!(
            screen.update(4, 1, &pixels(&words), &[rest]),
            [FRAME, 4, 1, 3, 2, 6, 3, 1, 7, 5, 1, 8]
        );
    }
}
