/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `AlternatingIterator` (`misc/alternating_iterator.hpp`): iterator that alternately takes from
//! the "middle" of a range. It gives positions in the range, not its elements.

use crate::services_assert::native_assert;

/// `AlternatingIterator` over the positions of a range: the middle, then the one before it, then
/// the one after it, and so on, until one side has no more.
#[derive(Clone, Copy, Debug, Default)]
pub struct AlternatingIterator {
    /// The number of elements of the range.
    size: usize,
    /// How many positions were given.
    position: usize,
    /// Current position after the middle.
    after: usize,
    /// Current position before the middle.
    before: usize,
    /// Next state for advancing iterator. If true take from after middle, otherwise take from
    /// before middle.
    next_state: bool,
    /// Current state for reading iterator. If true take from after middle, otherwise take from
    /// before middle.
    state: bool,
}

impl AlternatingIterator {
    /// `AlternatingView{range, middle}.begin()` of a range of `size` elements. `middle` is the
    /// position of the "middle" element, from where to start.
    #[must_use]
    pub fn new(size: usize, middle: usize) -> Self {
        // Starting from the end is not supported, unless the range is empty.
        native_assert!(size == 0 || middle != size);

        let next_state = middle == 0;
        Self {
            size,
            position: 0,
            after: middle,
            before: middle,
            next_state,
            state: next_state,
        }
    }

    /// `Next`: go to the next position, of which there is one.
    fn go_on(&mut self) {
        self.state = self.next_state;
        if self.next_state {
            self.after += 1;
            self.next_state = self.before == 0;
        } else {
            self.before -= 1;
            self.next_state = self.after + 1 != self.size;
        }
    }
}

impl Iterator for AlternatingIterator {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        if self.position == self.size {
            return None;
        }
        let current = if self.state { self.after } else { self.before };
        self.position += 1;
        if self.position < self.size {
            self.go_on();
        }
        Some(current)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.size - self.position;
        (left, Some(left))
    }
}

impl ExactSizeIterator for AlternatingIterator {}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sequences of the original's test (`src/tests/alternating_iterator.cpp`), by the place
    /// of the middle.
    #[test]
    fn takes_from_both_sides_of_the_middle() {
        let even = [
            [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
            [1, 0, 2, 3, 4, 5, 6, 7, 8, 9],
            [2, 1, 3, 0, 4, 5, 6, 7, 8, 9],
            [3, 2, 4, 1, 5, 0, 6, 7, 8, 9],
            [4, 3, 5, 2, 6, 1, 7, 0, 8, 9],
            [5, 4, 6, 3, 7, 2, 8, 1, 9, 0],
            [6, 5, 7, 4, 8, 3, 9, 2, 1, 0],
            [7, 6, 8, 5, 9, 4, 3, 2, 1, 0],
            [8, 7, 9, 6, 5, 4, 3, 2, 1, 0],
            [9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
        ];
        for (middle, expected) in even.iter().enumerate() {
            assert!(AlternatingIterator::new(10, middle).eq(expected.iter().copied()));
        }
        let odd = [
            [0, 1, 2, 3, 4],
            [1, 0, 2, 3, 4],
            [2, 1, 3, 0, 4],
            [3, 2, 4, 1, 0],
            [4, 3, 2, 1, 0],
        ];
        for (middle, expected) in odd.iter().enumerate() {
            assert!(AlternatingIterator::new(5, middle).eq(expected.iter().copied()));
        }
        assert_eq!(AlternatingIterator::new(0, 0).next(), None);
        assert!(AlternatingIterator::new(1, 0).eq([0]));
    }
}
