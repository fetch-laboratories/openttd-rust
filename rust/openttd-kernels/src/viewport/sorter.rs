/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The sprite sorter of the viewport (`ViewportSortParentSprites`, `viewport.cpp`, and
//! `ViewportSortParentSpritesSSE41`, `viewport_sprite_sorter_sse4.cpp`, which decide alike).

#[cfg(target_arch = "x86")]
use std::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64 as arch;
use std::cmp::Reverse;

/// The bounding box of a sprite, in world coordinates. The fourth lane of each half is zero, so
/// that a comparison of whole halves is one of the three coordinates.
#[derive(Clone, Copy, Debug)]
#[repr(C, align(16))]
pub(super) struct SortedBox {
    /// Minimal X, Y and Z coordinate.
    min: [i32; 4],
    /// Maximal X, Y and Z coordinate.
    max: [i32; 4],
}

impl SortedBox {
    /// The box between two corners, both included.
    pub(super) const fn new(min: [i32; 3], max: [i32; 3]) -> Self {
        Self {
            min: [min[0], min[1], min[2], 0],
            max: [max[0], max[1], max[2], 0],
        }
    }

    /// The minimal X, Y and Z coordinate.
    pub(super) const fn min(&self) -> [i32; 3] {
        [self.min[0], self.min[1], self.min[2]]
    }

    /// The maximal X, Y and Z coordinate.
    pub(super) const fn max(&self) -> [i32; 3] {
        [self.max[0], self.max[1], self.max[2]]
    }

    /// Twice X+Y+Z of the "center of mass" of the sprite, i.e. X=(left+right)/2, etc.
    /// Since we only care about order, don't actually divide / 2.
    const fn centre(&self) -> i32 {
        self.min[0]
            .wrapping_add(self.max[0])
            .wrapping_add(self.min[1])
            .wrapping_add(self.max[1])
            .wrapping_add(self.min[2])
            .wrapping_add(self.max[2])
    }
}

/// Whether a coordinate of `a` is less than that of `b`.
#[cfg(target_feature = "sse2")]
#[expect(unsafe_code, reason = "loads two whole arrays into vector registers")]
#[inline]
fn any_less(a: &[i32; 4], b: &[i32; 4]) -> bool {
    use arch::{_mm_castsi128_ps, _mm_cmplt_epi32, _mm_loadu_si128, _mm_movemask_ps};
    // SAFETY: The target has SSE2, and each load reads the 16 bytes of its array.
    unsafe {
        let less = _mm_cmplt_epi32(
            _mm_loadu_si128(a.as_ptr().cast()),
            _mm_loadu_si128(b.as_ptr().cast()),
        );
        _mm_movemask_ps(_mm_castsi128_ps(less)) != 0
    }
}
/// Whether a coordinate of `a` is less than that of `b`.
#[cfg(not(target_feature = "sse2"))]
#[inline]
fn any_less(a: &[i32; 4], b: &[i32; 4]) -> bool {
    a[0] < b[0] || a[1] < b[1] || a[2] < b[2]
}

/// Sprite was compared but we still need to compare the ones preceding it
const ORDER_COMPARED: u32 = u32::MAX;
/// Mark sorted sprite in case there are other occurrences of it in the stack
const ORDER_RETURNED: u32 = u32::MAX - 1;

/// The end of the list, which no node has as its index.
const END: u32 = u32::MAX;

/// A sprite in the list sorted by `xmin + ymin`.
#[derive(Clone, Copy, Debug)]
struct Node {
    /// Its box.
    bounds: SortedBox,
    /// `xmin + ymin`.
    sum: i32,
    /// The next sprite in the list, or [`END`].
    next: u32,
    /// Used during sprite sorting.
    order: u32,
}

/// The sorter's lists. The original allocates them for each sort; here they are kept, and
/// cleared where a sort begins.
#[derive(Debug)]
pub(super) struct Sorter {
    /// `sprite_list`: the node of each sprite, by its index, and one more before the first.
    nodes: Vec<Node>,
    /// The sprites by `xmin + ymin`, then by index, both in one number.
    keys: Vec<i64>,
    /// `sprite_order`: the stack.
    stack: Vec<u32>,
    /// `preceding`: temporarily stores sprites that precede current, each after its order.
    preceding: Vec<(u32, u32)>,
}

/// The index of a sprite's node.
const fn at(sprite: u32) -> usize {
    sprite as usize
}

impl Sorter {
    /// A sorter that has sorted nothing.
    pub(super) const fn new() -> Self {
        Self {
            nodes: Vec::new(),
            keys: Vec::new(),
            stack: Vec::new(),
            preceding: Vec::new(),
        }
    }

    /// Initialize sprite list and order, and return the number of sprites, which is also the
    /// node before the first.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a key's low half is the index it was made from"
    )]
    fn start(&mut self, boxes: &[SortedBox]) -> u32 {
        let count = u32::try_from(boxes.len()).expect("the sprites of one view");
        self.nodes.clear();
        self.keys.clear();
        self.stack.clear();
        for (bounds, sprite) in boxes.iter().zip(0..count) {
            // The original adds two `int` and widens the sum.
            let sum = bounds.min[0].wrapping_add(bounds.min[1]);
            self.nodes.push(Node {
                bounds: *bounds,
                sum,
                next: END,
                order: count - 1 - sprite,
            });
            self.keys.push(i64::from(sum) << 32 | i64::from(sprite));
        }
        self.stack.extend((0..count).rev());

        // The original sorts by the sum, then by the sprite's address, which rises with its
        // index. No two keys are equal.
        self.keys.sort_unstable();
        let mut last = Node {
            bounds: SortedBox::new([0; 3], [0; 3]),
            sum: 0,
            next: END,
            order: 0,
        };
        for &key in self.keys.iter().rev() {
            let sprite = key as u32;
            self.nodes[at(sprite)].next = last.next;
            last.next = sprite;
        }
        self.nodes.push(last);
        count
    }

    /// Take the sprite after `prev` out of the list, and return the one after it.
    fn erase_after(&mut self, prev: u32) -> u32 {
        let erased = self.nodes[at(prev)].next;
        let next = self.nodes[at(erased)].next;
        self.nodes[at(prev)].next = next;
        next
    }

    /// Collect the sprites that precede `s` in [`Self::preceding`], and take `s` out of the
    /// list. Returns the sprite before the last one that was collected.
    fn collect_preceding(&mut self, s: u32, before_begin: u32) -> u32 {
        self.preceding.clear();
        let bounds = self.nodes[at(s)].bounds;
        let centre = bounds.centre();

        /* We only need sprites with xmin <= s->xmax && ymin <= s->ymax && zmin <= s->zmax
         * So by iterating sprites with xmin + ymin <= s->xmax + s->ymax
         * we get all we need and some more that we filter out later.
         * We don't include zmin into the sum as there are usually more neighbours on x and y than z
         * so including it will actually increase the amount of false positives.
         * Also min coordinates can be > max so using max(xmin, xmax) + max(ymin, ymax)
         * to ensure that we iterate the current sprite as we need to remove it from the list.
         */
        let ssum = bounds.max[0]
            .max(bounds.min[0])
            .wrapping_add(bounds.max[1].max(bounds.min[1]));
        // Store the previous one in case we need to delete a single preceding sprite
        let mut preceding_prev = before_begin;
        let mut prev = before_begin;
        let mut x = self.nodes[at(prev)].next;
        // The end of the list is outside the nodes.
        while let Some(p) = self.nodes.get(at(x)) {
            if p.sum > ssum {
                break;
            }
            if x == s {
                // We found the current sprite, remove it and move on.
                x = self.erase_after(prev);
                continue;
            }

            let p_prev = prev;
            prev = x;
            x = p.next;

            // Check that p->xmin <= s->xmax && p->ymin <= s->ymax && p->zmin <= s->zmax
            if any_less(&bounds.max, &p.bounds.min) {
                continue;
            }
            /* Check if sprites overlap, i.e.
             * s->xmin <= p->xmax && s->ymin <= p->ymax && s->zmin <= p->zmax
             */
            if !any_less(&p.bounds.max, &bounds.min) {
                /* Use X+Y+Z as the sorting order, so sprites closer to the bottom of
                 * the screen and with higher Z elevation, are drawn in front. */
                if centre <= p.bounds.centre() {
                    continue;
                }
            }
            self.preceding.push((p.order, prev));
            preceding_prev = p_prev;
        }
        preceding_prev
    }

    /// Append the indices of the boxes to `out`, in the order the original sorter gives them.
    pub(super) fn sort(&mut self, boxes: &[SortedBox], out: &mut Vec<u32>) {
        /* We rely on sprites being, for the most part, already ordered.
         * So we don't need to move many of them and can keep track of their
         * order efficiently by using stack. We always move sprites to the front
         * of the current position, i.e. to the top of the stack.
         * Also use special constants to indicate sorting state without
         * adding extra fields to ParentSpriteToDraw structure.
         */
        let before_begin = self.start(boxes);
        let mut next_order = before_begin;

        while let Some(s) = self.stack.pop() {
            match self.nodes[at(s)].order {
                // Sprite is already sorted, ignore it.
                ORDER_RETURNED => continue,
                // Sprite was already compared, just need to output it.
                ORDER_COMPARED => {
                    out.push(s);
                    self.nodes[at(s)].order = ORDER_RETURNED;
                    continue;
                }
                _ => {}
            }

            let preceding_prev = self.collect_preceding(s, before_begin);

            match *self.preceding.as_slice() {
                [] => {
                    // No preceding sprites, add current one to the output
                    out.push(s);
                    self.nodes[at(s)].order = ORDER_RETURNED;
                    continue;
                }
                // Optimization for the case when we only have 1 sprite to move.
                [(_, p)] => {
                    // We can only output the preceding sprite if there can't be any other
                    // sprites preceding it.
                    let (first, second) = (&self.nodes[at(p)].bounds, &self.nodes[at(s)].bounds);
                    if !any_less(&second.max, &first.max) {
                        self.nodes[at(p)].order = ORDER_RETURNED;
                        self.nodes[at(s)].order = ORDER_RETURNED;
                        self.erase_after(preceding_prev);
                        out.push(p);
                        out.push(s);
                        continue;
                    }
                }
                _ => {}
            }

            // Sort all preceding sprites by order and assign new orders in reverse (as original
            // sorter did). No two orders are equal.
            self.preceding
                .sort_unstable_by_key(|&(order, _)| Reverse(order));

            self.nodes[at(s)].order = ORDER_COMPARED;
            self.stack.push(s); // Still need to output so push it back for now

            for &(_, p) in &self.preceding {
                self.nodes[at(p)].order = next_order;
                next_order = next_order.wrapping_add(1);
                self.stack.push(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SortedBox, Sorter};
    use crate::oracle;

    /// The generator of `tools/oracle-recipes/viewport_sorter.patch`.
    struct Generator(u32);
    impl Generator {
        fn draw(&mut self, range: u32) -> i32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            i32::try_from((self.0 >> 16) % range).expect("a small range")
        }
    }

    /// The numbers of boxes of each kind's sets.
    const SIZES: [usize; 14] = [0, 1, 2, 2, 2, 2, 3, 3, 3, 3, 20, 20, 20, 300];

    /// The order of sets with equal sums, equal centres, and touching, overlapping, flat and
    /// cyclic boxes is the one that both original sorters give. The sorter is used again for
    /// each set, as it is for each frame.
    #[test]
    fn order_matches_both_original_sorters() {
        let oracle = oracle::parse(include_str!("sorter-oracle.txt"));
        let mut sorter = Sorter::new();
        for (name, spread, height, extent, least) in [
            ("touching", 3, 2, 2, 0),
            ("overlapping", 6, 4, 8, 0),
            ("flat", 4, 3, 3, -1),
            ("spread", 64, 8, 16, -1),
        ] {
            let mut generator = Generator(1);
            let mut rows = Vec::new();
            for (set, count) in SIZES.into_iter().enumerate() {
                let boxes: Vec<_> = (0..count)
                    .map(|_| {
                        let min = [spread, spread, height].map(|range| generator.draw(range));
                        generator.draw(1000);
                        let max = min.map(|from| from + generator.draw(extent) + least);
                        generator.draw(1000);
                        SortedBox::new(min, max)
                    })
                    .collect();
                let mut order = Vec::new();
                sorter.sort(&boxes, &mut order);
                rows.push((format!("set {set}"), count.to_string()));
                for (row, sprites) in order.chunks(20).enumerate() {
                    let sprites: Vec<String> = sprites.iter().map(u32::to_string).collect();
                    rows.push((format!("set {set}, row {row}"), sprites.join(" ")));
                }
            }
            assert_eq!(oracle::check(&oracle, name, rows), 41, "{name}");
        }
    }
}
