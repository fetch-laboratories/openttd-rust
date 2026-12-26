/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `core/kdtree.hpp`: a tree over two-dimensional coordinates of one type. Queries allocate
//! nothing. Coordinate readers must not mutate the tree or the records they read. Rectangle
//! visitors follow node/left/right order, which depends on how [`std_sort`] leaves elements with
//! equal coordinates.

use crate::services_assert::{native_assert, not_reached};
use crate::std_sort;

/// Index value indicating no-such-node
const INVALID_NODE: usize = usize::MAX;
/// Arbitrary value for "not worth rebalancing"
const MIN_REBALANCE_THRESHOLD: usize = 8;
/// Type of a node in the tree
#[derive(Clone, Copy)]
struct Node<T> {
    element: T,
    /// Index of node to the left and to the right, `INVALID_NODE` if none
    children: [usize; 2],
}
impl<T> Node<T> {
    fn new(element: T) -> Self {
        Self {
            element,
            children: [INVALID_NODE; 2],
        }
    }
}
/// One element and its coordinate on the dimension being split.
#[derive(Clone, Copy)]
struct SplitKey<T, C> {
    coordinate: C,
    element: T,
}
/// `SelectSplitCoord` and the `std::partition` that follows it: orders the keys so that those
/// below the median coordinate come first, and returns where the others begin.
fn split<T: Copy, C: Copy + Ord>(keys: &mut [SplitKey<T, C>]) -> usize {
    let mid = keys.len() / 2;
    std_sort::nth_element(keys, mid, |a, b| a.coordinate < b.coordinate);
    let split_coord = keys[mid].coordinate;
    std_sort::partition(keys, |key| key.coordinate < split_coord)
}
/// `Kdtree`: K-dimensional tree, specialised for 2-dimensional space. This is not intended
/// as a primary storage of data, but as an index into existing data. Usually the type
/// stored by this tree should be an index into an existing array. This implementation
/// assumes Manhattan distances are used.
///
/// Be careful when using this in game code, depending on usage pattern, the tree shape may
/// end up different for different clients in multiplayer, causing iteration order to differ
/// and possibly having elements returned in different order. The using code should be
/// designed to produce the same result regardless of iteration order.
///
/// The element type T must be less-than comparable for `FindNearest` to work.
pub(crate) struct Kdtree<T, C = u16> {
    nodes: Vec<Node<T>>,
    free: Vec<usize>,
    /// Split buffer, reused by every build so rebuilds allocate nothing once grown.
    keys: Vec<SplitKey<T, C>>,
    root: usize,
    unbalanced: usize,
}
/// `SelectNearestNodeDistance`: ordering function for a distance and its element; elements
/// with equal distance are ordered by less-than comparison.
fn select_nearest_node_distance<T: Ord>(a: (i32, T), b: (i32, T)) -> (i32, T) {
    if a.0 < b.0 {
        return a;
    }
    if b.0 < a.0 {
        return b;
    }
    if a.1 < b.1 {
        return a;
    }
    if b.1 < a.1 {
        return b;
    }
    // a.first == b.first: same element must not be inserted twice
    not_reached()
}
impl<T: Copy + PartialEq, C: Copy + Default + Ord> Kdtree<T, C> {
    /// Construct a new Kdtree.
    pub(crate) const fn new() -> Self {
        Self {
            nodes: Vec::new(),
            free: Vec::new(),
            keys: Vec::new(),
            root: INVALID_NODE,
            unbalanced: 0,
        }
    }
    /// A key whose coordinate the next split reads.
    fn key(element: T) -> SplitKey<T, C> {
        SplitKey {
            coordinate: C::default(),
            element,
        }
    }
    /// Get number of elements stored in tree
    pub(crate) fn count(&self) -> usize {
        native_assert!(self.free.len() <= self.nodes.len());
        self.nodes.len() - self.free.len()
    }
    /// `AddNode`: create one new node in the tree, return its index in the pool
    fn add(&mut self, element: T) -> usize {
        let node = Node::new(element);
        if let Some(index) = self.free.pop() {
            self.nodes[index] = node;
            index
        } else {
            self.nodes.push(node);
            self.nodes.len() - 1
        }
    }
    /// `BuildSubtree`: construct a subtree from elements between begin and end iterators,
    /// return index of root
    fn subtree(
        &mut self,
        keys: &mut [SplitKey<T, C>],
        level: usize,
        xy: &impl Fn(T, usize) -> C,
    ) -> usize {
        if keys.is_empty() {
            return INVALID_NODE;
        }
        if keys.len() == 1 {
            return self.add(keys[0].element);
        }
        let dim = level % 2;
        for key in keys.iter_mut() {
            key.coordinate = xy(key.element, dim);
        }
        let first = split(keys);
        let index = self.add(keys[first].element);
        self.nodes[index].children[0] = self.subtree(&mut keys[..first], level + 1, xy);
        self.nodes[index].children[1] = self.subtree(&mut keys[first + 1..], level + 1, xy);
        index
    }
    /// Clear the tree.
    pub(crate) fn clear(&mut self) {
        self.nodes.clear();
        self.free.clear();
        self.unbalanced = 0;
    }
    /// Clear and rebuild the tree from a new sequence of elements, eliminating any existing
    /// contents.
    pub(crate) fn build(
        &mut self,
        elements: impl IntoIterator<Item = T>,
        xy: &impl Fn(T, usize) -> C,
    ) {
        let mut keys = std::mem::take(&mut self.keys);
        keys.clear();
        keys.extend(elements.into_iter().map(Self::key));
        self.build_keys(&mut keys, xy);
        self.keys = keys;
    }
    fn build_keys(&mut self, keys: &mut [SplitKey<T, C>], xy: &impl Fn(T, usize) -> C) {
        self.clear();
        if keys.is_empty() {
            return;
        }
        self.nodes.reserve(keys.len());
        self.root = self.subtree(keys, 0, xy);
    }
    /// `FreeSubtree`: free all children of the given node
    fn free_subtree(&mut self, node: usize, keys: &mut Vec<SplitKey<T, C>>) {
        // We'll be appending items to the free_list, get index of our first item
        let mut cursor = self.free.len();
        // Prepare the descent with our children
        for child in self.nodes[node].children {
            if child != INVALID_NODE {
                self.free.push(child);
            }
        }
        self.nodes[node].children = [INVALID_NODE; 2];
        // Recursively free the nodes being collected
        while cursor < self.free.len() {
            let index = self.free[cursor];
            let node = self.nodes[index];
            keys.push(Self::key(node.element));
            for child in node.children {
                if child != INVALID_NODE {
                    self.free.push(child);
                }
            }
            self.nodes[index].children = [INVALID_NODE; 2];
            cursor += 1;
        }
    }
    /// Check if the entire tree is in need of rebuilding
    fn is_unbalanced(&self) -> bool {
        self.count() >= MIN_REBALANCE_THRESHOLD && self.unbalanced > self.count() / 4
    }
    /// Rebuild the tree with all existing elements, optionally adding or removing one more
    fn rebuild(
        &mut self,
        include: Option<T>,
        exclude: Option<T>,
        xy: &impl Fn(T, usize) -> C,
    ) -> bool {
        let mut initial_count = self.count();
        if initial_count < MIN_REBALANCE_THRESHOLD {
            return false;
        }
        let root = self.nodes[self.root].element;
        let mut keys = std::mem::take(&mut self.keys);
        keys.clear();
        self.free_subtree(self.root, &mut keys);
        keys.push(Self::key(root));
        if let Some(element) = include {
            keys.push(Self::key(element));
            initial_count += 1;
        }
        if let Some(element) = exclude {
            keys.retain(|k| k.element != element);
            initial_count -= 1;
        }
        self.build_keys(&mut keys, xy);
        self.keys = keys;
        native_assert!(initial_count == self.count());
        true
    }
    /// Insert one element in the tree somewhere below `node_idx`
    fn insert_recursive(
        &mut self,
        element: T,
        node: usize,
        level: usize,
        xy: &impl Fn(T, usize) -> C,
    ) {
        // Dimension index of current level
        let dim = level % 2;
        // Which side to insert on: the coordinate of the new element against the coordinate
        // of the element splitting at this node
        let side = usize::from(xy(element, dim) >= xy(self.nodes[node].element, dim));
        let next = self.nodes[node].children[side];
        if next == INVALID_NODE {
            // New leaf. The node vector may have been reallocated at this point, so the
            // parent is addressed again by index.
            let index = self.add(element);
            self.nodes[node].children[side] = index;
        } else {
            self.insert_recursive(element, next, level + 1, xy);
        }
    }
    /// Insert a single element in the tree. Repeatedly inserting single elements may cause
    /// the tree to become unbalanced. Undefined behaviour if the element already exists in
    /// the tree.
    pub(crate) fn insert(&mut self, element: T, xy: &impl Fn(T, usize) -> C) {
        if self.count() == 0 {
            self.root = self.add(element);
        } else if !self.is_unbalanced() || !self.rebuild(Some(element), None, xy) {
            self.insert_recursive(element, self.root, 0, xy);
            self.unbalanced = self.unbalanced.wrapping_add(1);
        }
    }
    /// Find and remove one element from the tree.
    fn remove_recursive(
        &mut self,
        element: T,
        node: usize,
        level: usize,
        xy: &impl Fn(T, usize) -> C,
    ) -> usize {
        if self.nodes[node].element == element {
            // Remove this one
            self.free.push(node);
            if self.nodes[node].children == [INVALID_NODE; 2] {
                // Simple case, leaf, new child node for parent is "none"
                return INVALID_NODE;
            }
            // Complex case, rebuild the sub-tree
            let mut keys = std::mem::take(&mut self.keys);
            keys.clear();
            self.free_subtree(node, &mut keys);
            let branch = self.subtree(&mut keys, level, xy);
            self.keys = keys;
            branch
        } else {
            // Search in a sub-tree
            // Dimension index of current level
            let dim = level % 2;
            // Which side to remove from: the coordinate of the element being removed against
            // the coordinate of the element splitting at this node
            let side = usize::from(xy(element, dim) >= xy(self.nodes[node].element, dim));
            let next = self.nodes[node].children[side];
            // Node must exist somewhere and must be found before a leaf is reached.
            native_assert!(next != INVALID_NODE);
            // Descend
            let branch = self.remove_recursive(element, next, level + 1, xy);
            if branch != next {
                // The node vector may have been reallocated at this point, so the parent is
                // addressed again by index.
                self.nodes[node].children[side] = branch;
            }
            node
        }
    }
    /// Remove a single element from the tree, if it exists. Since elements are stored in
    /// interior nodes as well as leaf nodes, removing one may require a larger subtree to be
    /// re-built. Because of this, worst case run time is as bad as a full tree rebuild.
    pub(crate) fn remove(&mut self, element: T, xy: &impl Fn(T, usize) -> C) {
        if self.count() == 0 {
            return;
        }
        if !self.is_unbalanced() || !self.rebuild(None, Some(element), xy) {
            // If the removed element is the root node, this modifies the root
            self.root = self.remove_recursive(element, self.root, 0, xy);
            self.unbalanced = self.unbalanced.wrapping_add(1);
        }
    }
    /// `FindContainedRecursive`: visit the elements of a sub-tree inside the rectangle
    fn contained_recursive(
        &self,
        p1: [C; 2],
        p2: [C; 2],
        node: usize,
        level: usize,
        xy: &impl Fn(T, usize) -> C,
        visit: &mut impl FnMut(T),
    ) {
        // Node reference
        let n = self.nodes[node];
        // Dimension index of current level
        let dim = level % 2;
        // Coordinate of element splitting at this node
        let ec = xy(n.element, dim);
        // Opposite coordinate of element
        let oc = xy(n.element, 1 - dim);
        // Test if this element is within rectangle
        if ec >= p1[dim] && ec < p2[dim] && oc >= p1[1 - dim] && oc < p2[1 - dim] {
            visit(n.element);
        }
        // Recurse left if part of rectangle is left of split
        if p1[dim] < ec && n.children[0] != INVALID_NODE {
            self.contained_recursive(p1, p2, n.children[0], level + 1, xy, visit);
        }
        // Recurse right if part of rectangle is right of split
        if p2[dim] > ec && n.children[1] != INVALID_NODE {
            self.contained_recursive(p1, p2, n.children[1], level + 1, xy, visit);
        }
    }
    /// `FindContained`: find all items contained within the given rectangle. Start
    /// coordinates are inclusive, end coordinates are exclusive; x1<x2 && y1<y2 is a
    /// precondition.
    pub(crate) fn contained(
        &self,
        p1: [C; 2],
        p2: [C; 2],
        xy: &impl Fn(T, usize) -> C,
        mut visit: impl FnMut(T),
    ) {
        native_assert!(p1[0] < p2[0]);
        native_assert!(p1[1] < p2[1]);
        if self.count() != 0 {
            self.contained_recursive(p1, p2, self.root, 0, xy, &mut visit);
        }
    }
}
/// Searches by distance, which the original's trees over `uint16_t` take as `int`.
impl<T: Copy + Ord> Kdtree<T> {
    /// Search a sub-tree for the element nearest to a given point
    fn nearest_recursive(
        &self,
        target: [u16; 2],
        node: usize,
        level: usize,
        mut limit: i32,
        xy: &impl Fn(T, usize) -> u16,
    ) -> (i32, T) {
        // Node reference
        let n = self.nodes[node];
        // Dimension index of current level
        let dim = level % 2;
        // Coordinate of element splitting at this node
        let coordinate = xy(n.element, dim);
        // This node's distance to target
        let distance = (i32::from(xy(n.element, 0)) - i32::from(target[0])).abs()
            + (i32::from(xy(n.element, 1)) - i32::from(target[1])).abs();
        // Assume this node is the best choice for now
        let mut best = (distance, n.element);
        // Next node to visit
        let side = usize::from(target[dim] >= coordinate);
        let next = n.children[side];
        if next != INVALID_NODE {
            // Check if there is a better node down the tree
            // Native near-side recursion resets the limit to int's maximum.
            best = select_nearest_node_distance(
                best,
                self.nearest_recursive(target, next, level + 1, i32::MAX, xy),
            );
        }
        limit = limit.min(best.0);
        // Check if the distance from current best is worse than distance from target to
        // splitting line, if it is we also need to check the other side of the split.
        let opposite = n.children[1 - side];
        if opposite != INVALID_NODE
            && limit >= (i32::from(target[dim]) - i32::from(coordinate)).abs()
        {
            best = select_nearest_node_distance(
                best,
                self.nearest_recursive(target, opposite, level + 1, limit, xy),
            );
        }
        best
    }
    /// `FindNearest`: find the element closest to given coordinate, in Manhattan distance.
    /// For multiple elements with the same distance, the one comparing smaller with a
    /// less-than comparison is chosen.
    pub(crate) fn nearest(&self, target: [u16; 2], xy: &impl Fn(T, usize) -> u16) -> T {
        native_assert!(self.count() > 0);
        self.nearest_recursive(target, self.root, 0, i32::MAX, xy).1
    }
}

#[cfg(test)]
mod tests {
    use super::Kdtree;
    use crate::oracle;
    #[test]
    fn nearest_after_mutations_and_rebuild() {
        let points: [(u16, u16); 12] = [
            (0, 0),
            (10, 0),
            (0, 10),
            (10, 10),
            (5, 5),
            (5, 0),
            (5, 10),
            (0, 5),
            (10, 5),
            (5, 5),
            (65535, 65535),
            (65535, 0),
        ];
        let xy = |id: u16, dim: usize| {
            let p = points[usize::from(id)];
            if dim == 0 { p.0 } else { p.1 }
        };
        let mut tree = Kdtree::new();
        let mut active = Vec::new();
        let verify = |tree: &Kdtree<u16>, active: &[u16]| {
            assert_eq!(tree.count(), active.len());
            for x in [0, 1, 5, 9, 10, 32768, 65535] {
                for y in [0, 1, 5, 9, 10, 32768, 65535] {
                    let expected = active.iter().copied().min_by_key(|id| {
                        let (px, py) = points[usize::from(*id)];
                        (u32::from(px.abs_diff(x)) + u32::from(py.abs_diff(y)), *id)
                    });
                    if let Some(expected) = expected {
                        assert_eq!(tree.nearest([x, y], &xy), expected);
                    }
                }
            }
        };
        for id in 0..12 {
            tree.insert(id, &xy);
            active.push(id);
            verify(&tree, &active);
        }
        for id in [4, 0, 10, 8, 3, 6, 9, 1, 11, 2, 7, 5] {
            tree.remove(id, &xy);
            active.retain(|v| *v != id);
            verify(&tree, &active);
        }
        active = (0..12).collect();
        tree.build(active.iter().copied(), &xy);
        verify(&tree, &active);
        let mut contained = Vec::new();
        tree.contained([0, 0], [10, 10], &xy, |id| contained.push(id));
        contained.sort_unstable();
        assert_eq!(contained, [0, 4, 5, 7, 9]);
        tree.build([], &xy);
        assert_eq!(tree.count(), 0);
        tree.insert(9, &xy);
        assert_eq!(tree.nearest([0, 0], &xy), 9);
    }

    /// The oracle's rows of a search's result: its count, then 16 IDs in each.
    fn found_rows(step: &str, ids: &[u32]) -> Vec<(String, String)> {
        let rows = ids.chunks(16).enumerate().map(|(row, ids)| {
            let ids: Vec<String> = ids.iter().map(u32::to_string).collect();
            (format!("{step}, row {row}"), ids.join(" "))
        });
        std::iter::once((step.to_owned(), ids.len().to_string()))
            .chain(rows)
            .collect()
    }

    /// The order in which the tree returns stations, whose coordinates come from their ID and
    /// are shared by many, is the original's.
    #[test]
    fn order_after_each_change_matches_original() {
        let xy = |id: u16, dim: usize| if dim == 0 { id % 3 } else { id % 5 };
        let mut rows = Vec::new();
        let mut observe = |tree: &Kdtree<u16>, step: &str| {
            let mut all = Vec::new();
            tree.contained([0, 0], [10, 10], &xy, |id| all.push(u32::from(id)));
            rows.extend(found_rows(step, &all));
            let mut inner = Vec::new();
            tree.contained([1, 1], [2, 4], &xy, |id| inner.push(u32::from(id)));
            if tree.count() != 0 {
                inner.push(u32::from(tree.nearest([1, 2], &xy)));
            }
            rows.extend(found_rows(&format!("{step}, inner"), &inner));
            all
        };
        let mut tree = Kdtree::new();
        tree.build(0..20, &xy);
        let found = observe(&tree, "build");
        for id in &found[..2] {
            tree.remove(u16::try_from(*id).expect("a station's ID"), &xy);
            observe(&tree, &format!("remove {id}"));
        }
        for id in 20..40 {
            tree.insert(id, &xy);
            observe(&tree, &format!("insert {id}"));
        }
        for id in [20, 30, 39] {
            tree.remove(id, &xy);
            observe(&tree, &format!("remove {id}"));
        }
        tree.build([], &xy);
        observe(&tree, "empty build");
        tree.insert(12, &xy);
        observe(&tree, "insert 12");
        let oracle = oracle::parse(include_str!("kdtree/order-oracle.txt"));
        oracle::check(&oracle, "station", rows);
    }

    /// An element with coordinates of its own, as a viewport sign has, equal by its ID.
    #[derive(Clone, Copy)]
    struct Item(u32, [i32; 2]);
    impl PartialEq for Item {
        fn eq(&self, other: &Self) -> bool {
            self.0 == other.0
        }
    }
    /// The elements of `tools/oracle-recipes/kdtree.patch`.
    fn item(id: u32) -> Item {
        let of = |value: u32, step: i32| i32::try_from(value).expect("a small value") * step;
        Item(
            id,
            [
                of(id * id * 31 % 23, 256) - 2944,
                of(id * 17 % 29, 128) - 512,
            ],
        )
    }

    /// The order over signed coordinates, for trees of hundreds of elements that rebuild
    /// themselves between removals and insertions, is the original's.
    #[test]
    fn order_of_signed_coordinates_matches_original() {
        let xy = |item: Item, dim: usize| item.1[dim];
        let mut rows = Vec::new();
        let mut observe = |tree: &Kdtree<Item, i32>, step: &str| {
            for (p1, p2) in [([-1_000_000; 2], [1_000_000; 2]), ([-1024, 0], [1024; 2])] {
                let mut found = Vec::new();
                tree.contained(p1, p2, &xy, |item| found.push(item.0));
                rows.extend(found_rows(step, &found));
            }
        };
        let mut tree = Kdtree::new();
        tree.build((0..300).map(item), &xy);
        observe(&tree, "build");
        for id in 0..100 {
            tree.remove(item(id * 3), &xy);
        }
        observe(&tree, "removals");
        for id in 300..400 {
            tree.insert(item(id), &xy);
        }
        observe(&tree, "insertions");
        tree.clear();
        for id in 0..60 {
            tree.insert(item(id), &xy);
        }
        observe(&tree, "insertions into an empty tree");
        for id in (0..60).step_by(2) {
            tree.remove(item(id), &xy);
        }
        observe(&tree, "removals of what was inserted");
        let oracle = oracle::parse(include_str!("kdtree/order-oracle.txt"));
        oracle::check(&oracle, "sign", rows);
    }

    /// Corners of a 10 by 10 square, by element.
    const CORNERS: [[u16; 2]; 4] = [[0, 0], [10, 0], [0, 10], [10, 10]];
    fn corner(id: u16, dim: usize) -> u16 {
        CORNERS[usize::from(id)][dim]
    }
    fn tree(elements: &[u16]) -> Kdtree<u16> {
        let mut tree = Kdtree::new();
        for &element in elements {
            tree.insert(element, &corner);
        }
        tree
    }
    extern "C" fn fails(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        panic!("an assertion was evaluated and failed");
    }

    /// `FindContained` asserts `x1 < x2` before `y1 < y2`: an empty x range ends the child.
    #[test]
    fn contained_asserts_x1_below_x2() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        tree(&[0]).contained([5, 0], [5, 10], &corner, |_| {});
        unreachable!("x1 == x2 fails the first assertion");
    }

    /// With the x range valid, an empty y range fails the second assertion.
    #[test]
    fn contained_asserts_y1_below_y2() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        tree(&[0]).contained([0, 6], [10, 5], &corner, |_| {});
        unreachable!("y1 > y2 fails the second assertion");
    }

    /// Where the native build does not assert, an empty rectangle reports nothing and
    /// visits nothing.
    #[test]
    fn contained_evaluates_no_assertion_with_the_policy_off() {
        crate::services_assert::isolate_test!(isolate_test_check, fails);
        crate::services_assert::bind_test_table(crate::test_tables::SHARED.not_reached, false);
        let mut visited = 0;
        tree(&[0, 3]).contained([5, 6], [5, 5], &corner, |_| visited += 1);
        assert_eq!(visited, 0);
    }

    /// `FindNearest` asserts `Count() > 0`.
    #[test]
    fn nearest_on_an_empty_tree_asserts() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        Kdtree::<u16>::new().nearest([0, 0], &corner);
        unreachable!("an empty tree fails the assertion");
    }

    /// `RemoveRecursive` asserts that the descent finds a node before a leaf ends it.
    #[test]
    fn removing_an_absent_element_asserts() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        tree(&[0]).remove(3, &corner);
        unreachable!("the root has no child on the absent element's side");
    }

    /// `SelectNearestNodeDistance` reaches `NOT_REACHED()` for one element inserted twice.
    #[test]
    fn nearest_over_an_element_inserted_twice_is_not_reached() {
        crate::services_assert::isolate_test!(isolate_test_not_reached, 0);
        tree(&[0, 0]).nearest([0, 0], &corner);
        unreachable!("two equal candidates reach the unreachable binding");
    }
}
