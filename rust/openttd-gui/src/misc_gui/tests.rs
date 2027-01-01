/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Pure scrolling math for the credits window, whose screen shows the build's revision. Expected
//! values are worked out from the original's `misc_gui.cpp`.

use super::{CREDITS, scrolled_credits, visible_credits};
use openttd_kernels::gui_api::Rect;

/// A line of the credits, with its place.
type Line = (i32, &'static str);

/// The first and the last line of the credits that are drawn, and how many.
fn seen(position: i32) -> Option<(Line, Line, usize)> {
    // 19 lines of 10 pixels.
    let r = Rect {
        left: 0,
        top: 50,
        right: 300,
        bottom: 239,
    };
    let lines: Vec<_> = visible_credits(position, 10, r).collect();
    Some((*lines.first()?, *lines.last()?, lines.len()))
}

/// The credits rise from below their widget, a line is drawn while it is well inside, and they start
/// again when the last has left.
#[test]
fn the_credits_rise_and_start_again() {
    let start = 50 + 190;
    let scroll = |position, count| scrolled_credits(position, count, 10, 50, start);
    assert_eq!(CREDITS.len(), 65);

    assert_eq!(seen(start), None);
    assert_eq!(seen(scroll(start, 11)), None);
    let first = (228, "Original design by Chris Sawyer");
    assert_eq!(seen(scroll(start, 12)), Some((first, first, 1)));
    // The first line is gone below 57, and the last drawn is above 229.
    let second = (66, "Original graphics by Simon Foster");
    let (from, to, count) = seen(scroll(start, 184)).expect("lines");
    assert_eq!((from, to.0, count), (second, 226, 17));

    // The last line, 64 lines below the first, is drawn until 57.
    let last = (57, "  Chris Sawyer - For an amazing game!");
    assert_eq!(seen(57 - 640), Some((last, last, 1)));
    assert_eq!(seen(56 - 640), None);
    assert_eq!(scroll(50 - 649, 1), 50 - 650);
    assert_eq!(scroll(50 - 650, 1), start);
}
