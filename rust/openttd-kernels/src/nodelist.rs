/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List of nodes used for the A-star pathfinder (`pathfinder/yapf/nodelist.hpp`).
//!
//! The items are a vector indexed by node, standing in for the original's
//! `std::deque` and its pointers: both only grow while a search lives, so an
//! index stays valid as the original's pointer does. The open and closed
//! `HashTable`s (`misc/hashtable.hpp`) are lookup-only maps that are never
//! iterated, and the open queue is `CBinaryHeapT` over node indices.
//!
//! A retained list's scratch is a process-wide slot that only searches under
//! the game-state mutex take and return; no borrow of the slot outlives the
//! take or the return.
use crate::binaryheap::BinaryHeap;
use crate::dbg_helpers::DumpTarget;
use crate::game_state::GameState;
use crate::node_hash::NodeMap;
use crate::services_assert::{native_assert, native_check, not_reached};
use crate::yapf_node::{DumpNode, YapfNode};

/// `NodeList`: hash table based node list multi-container class. Implements
/// open list, closed list and priority queue for A-star pathfinder.
pub(crate) struct NodeList<N: YapfNode> {
    /// Storage of the nodes.
    pub(crate) items: Vec<N>,
    /// Hash table of pointers to open nodes.
    open_nodes: NodeMap<N::Key, usize>,
    /// Hash table of pointers to closed nodes.
    closed_nodes: NodeMap<N::Key, usize>,
    /// Priority queue of pointers to open nodes.
    pub(crate) open_queue: BinaryHeap,
    /// New node under construction.
    new_node: Option<usize>,
    /// Whether dropping the list returns its storage to `N::scratch()`.
    retained: bool,
}

impl<N: YapfNode> NodeList<N> {
    /// `NodeList()`: the open queue starts with room for 2,048 nodes.
    pub(crate) fn new() -> Self {
        Self {
            items: Vec::new(),
            open_nodes: NodeMap::default(),
            closed_nodes: NodeMap::default(),
            open_queue: BinaryHeap::new(2048),
            new_node: None,
            retained: false,
        }
    }

    /// The list of a search whose node type keeps scratch, `N::scratch()`'s,
    /// emptied: the original builds its `NodeList` on every search, and an
    /// emptied list holds nothing from the previous one. Without scratch, a
    /// new list. The caller holds the game-state mutex; ownership moves out of
    /// the slot, so a search started meanwhile gets its own storage.
    ///
    /// The capacity is kept between searches of one node type because each
    /// search allocating its own costs, as measured: the road node 0.35 billion
    /// instructions under `play-opus-55-167-002-manual` (#278), and the two
    /// ship nodes together 65.0 million, 0.47%, under
    /// `play-padhattan-ridge-2016-manual` (#977).
    #[expect(
        unsafe_code,
        reason = "takes the search scratch under the game-state mutex"
    )]
    pub(crate) fn retained() -> Self {
        let Some(slot) = N::scratch() else {
            return Self::new();
        };
        // SAFETY: Native production entries serialize access; the slot borrow
        // ends here, before any query.
        let mut nodes = unsafe { (*slot.get()).take() }.unwrap_or_else(Self::new);
        nodes.items.clear();
        nodes.open_nodes.clear();
        nodes.closed_nodes.clear();
        nodes.open_queue = BinaryHeap::reuse(std::mem::take(&mut nodes.open_queue));
        nodes.new_node = None;
        nodes.retained = true;
        nodes
    }

    /// `OpenCount`: return number of open nodes.
    #[inline]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "HashTable::Count returns the original's int item count"
    )]
    pub(crate) fn open_count(&self) -> i32 {
        self.open_nodes.len() as i32
    }

    /// `ClosedCount`: return number of closed nodes.
    #[inline]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "HashTable::Count returns the original's int item count"
    )]
    pub(crate) fn closed_count(&self) -> i32 {
        self.closed_nodes.len() as i32
    }

    /// `CreateNewNode`: allocate new data item from items, here filled with
    /// `n`. The item stays the new node, reused by the next call, until
    /// `InsertOpenNode` takes it.
    #[inline]
    pub(crate) fn create_new_node(&mut self, n: N) -> usize {
        if let Some(item) = self.new_node {
            self.items[item] = n;
            return item;
        }
        let item = self.items.len();
        self.items.push(n);
        self.new_node = Some(item);
        item
    }

    /// `InsertOpenNode`: insert given item as open node (into `open_nodes` and
    /// `open_queue`).
    #[inline]
    pub(crate) fn insert_open_node(&mut self, item: usize) {
        let key = self.items[item].key();
        native_assert!(!self.closed_nodes.contains_key(&key));
        // `HashTable::Push`'s `assert(slot.Find(new_item.GetKey()) == nullptr)`
        // reads the slot before the push; the entry `insert` replaces is what
        // it finds, and nothing observes the push before a failure is reported.
        let found = self.open_nodes.insert(key, item);
        native_assert!(found.is_none());
        let items = &self.items;
        self.open_queue
            .include(item, |a, b| items[a].less(&items[b]));
        if self.new_node == Some(item) {
            self.new_node = None;
        }
    }

    /// `GetBestOpenNode`: return the best open node.
    #[inline]
    pub(crate) fn get_best_open_node(&self) -> Option<usize> {
        self.open_queue.first()
    }

    /// `FindOpenNode`: return the open node specified by a key or `None` if not
    /// found.
    #[inline]
    pub(crate) fn find_open_node(&self, key: &N::Key) -> Option<usize> {
        self.open_nodes.get(key).copied()
    }

    /// `PopOpenNode`: remove and return the open node specified by a key.
    #[inline]
    pub(crate) fn pop_open_node(&mut self, key: &N::Key) -> usize {
        let item = self.open_nodes.remove(key);
        // `HashTable::Pop`'s `assert(item != nullptr)`, before the item is used.
        native_check!(item.is_some());
        let Some(item) = item else { not_reached() };
        let items = &self.items;
        self.open_queue
            .remove(item, |a, b| items[a].less(&items[b]));
        item
    }

    /// `InsertClosedNode`: close node.
    #[inline]
    pub(crate) fn insert_closed_node(&mut self, item: usize) {
        let key = self.items[item].key();
        native_assert!(!self.open_nodes.contains_key(&key));
        // `HashTable::Push`'s `assert(slot.Find(new_item.GetKey()) == nullptr)`,
        // read from the entry `insert` replaces, as in `insert_open_node`.
        let found = self.closed_nodes.insert(key, item);
        native_assert!(found.is_none());
    }

    /// `FindClosedNode`: return the closed node specified by a key or `None` if
    /// not found.
    #[inline]
    pub(crate) fn find_closed_node(&self, key: &N::Key) -> Option<usize> {
        self.closed_nodes.get(key).copied()
    }

    /// The scratch capacities of the items, both maps and the open queue.
    #[cfg(test)]
    pub(crate) fn capacities(&self) -> (usize, usize, usize, usize) {
        (
            self.items.capacity(),
            self.open_nodes.capacity(),
            self.closed_nodes.capacity(),
            self.open_queue.capacity(),
        )
    }
}

impl<N: YapfNode> NodeList<N> {
    /// `Dump`: helper for creating output of this array. The list holds one
    /// `items`, so its identity is constant.
    pub(crate) fn dump<C: ?Sized>(&self, dmp: &mut DumpTarget, ctx: &C)
    where
        N: DumpNode<C>,
    {
        dmp.write_struct_t_deque::<N>("data", Some(0), self.items.len(), |dmp, name, i| {
            dmp.write_struct_t::<N>(name, Some(i), |dmp| {
                self.items[i].dump(i, dmp, &self.items, ctx);
            });
        });
    }
}

impl<N: YapfNode> Drop for NodeList<N> {
    /// A retained list returns its storage to `N::scratch()`, replacing what a
    /// search nested in this one returned.
    #[expect(
        unsafe_code,
        reason = "returns the search scratch under the game-state mutex"
    )]
    fn drop(&mut self) {
        if !self.retained {
            return;
        }
        let Some(slot) = N::scratch() else { return };
        let nodes = Self {
            items: std::mem::take(&mut self.items),
            open_nodes: std::mem::take(&mut self.open_nodes),
            closed_nodes: std::mem::take(&mut self.closed_nodes),
            open_queue: std::mem::take(&mut self.open_queue),
            new_node: None,
            retained: false,
        };
        // SAFETY: Production entries hold the game-state mutex; no borrow of
        // the slot spans a query.
        unsafe { *slot.get() = Some(nodes) };
    }
}

/// The retained scratch slot of a node type.
pub(crate) type Scratch<N> = GameState<Option<NodeList<N>>>;

#[cfg(test)]
mod tests {
    use super::{NodeList, Scratch};
    use crate::tile_type::TileIndex;
    use crate::track_type::Trackdir;
    use crate::yapf_node::{CYapfNodeKeyTrackDir, Node, YapfNode};

    /// A node type of its own, so that its scratch belongs to these tests.
    #[derive(Clone, Copy)]
    struct TestNode(Node<CYapfNodeKeyTrackDir>);
    static TEST_NODES: Scratch<TestNode> = Scratch::new(None);
    impl YapfNode for TestNode {
        type Key = CYapfNodeKeyTrackDir;
        fn key(&self) -> CYapfNodeKeyTrackDir {
            self.0.key
        }
        fn parent(&self) -> Option<usize> {
            self.0.parent
        }
        fn cost(&self) -> i32 {
            self.0.cost
        }
        fn estimate(&self) -> i32 {
            self.0.estimate
        }
        fn scratch() -> Option<&'static Scratch<Self>> {
            Some(&TEST_NODES)
        }
    }
    fn node(tile: TileIndex) -> TestNode {
        TestNode(Node::set(
            None,
            CYapfNodeKeyTrackDir::set(tile, Trackdir::TRACKDIR_X_NE),
        ))
    }
    fn fill(nodes: &mut NodeList<TestNode>) {
        for tile in 0..64 {
            let item = nodes.create_new_node(node(TileIndex::from_base(tile)));
            nodes.insert_open_node(item);
        }
        let first = nodes.items[0].key();
        nodes.pop_open_node(&first);
        nodes.insert_closed_node(0);
    }

    #[test]
    fn scratch_retains_capacity_across_nested_searches_and_threads() {
        let mut outer = NodeList::<TestNode>::retained();
        fill(&mut outer);
        let retained = outer.capacities();
        let items = outer.items.as_ptr() as usize;
        // A search started meanwhile gets its own storage.
        let nested = NodeList::<TestNode>::retained();
        assert!(nested.items.is_empty());
        assert_ne!(nested.items.as_ptr() as usize, items);
        drop(nested);
        assert_eq!(outer.items.len(), 64);
        drop(outer);
        // The next search, on another game thread, takes the outer search's
        // storage, emptied.
        std::thread::spawn(move || {
            let mut next = NodeList::<TestNode>::retained();
            // `fill` removes one key from the open map. A removal leaves a
            // tombstone where its slot's group is full, and the map's capacity
            // counts it until the map is cleared. A group is 8 slots wide on
            // arm64 and 16 on x86-64, so the emptied open map has the retained
            // capacity, or one more for that removal.
            let (item_capacity, open_capacity, closed_capacity, queue_capacity) = next.capacities();
            assert_eq!(
                (item_capacity, closed_capacity, queue_capacity),
                (retained.0, retained.2, retained.3)
            );
            assert!(
                open_capacity == retained.1 || open_capacity == retained.1 + 1,
                "open map capacity {open_capacity} after {}",
                retained.1
            );
            assert_eq!(next.items.as_ptr() as usize, items);
            assert!(
                next.items.is_empty() && next.open_nodes.is_empty() && next.closed_nodes.is_empty()
            );
            assert_eq!(next.get_best_open_node(), None);
            // Refilling a pre-sized map can leave a different tombstone count
            // than growing from empty, so the open map capacity may differ by one.
            fill(&mut next);
            let (item_capacity, open_capacity, closed_capacity, queue_capacity) = next.capacities();
            assert_eq!(
                (item_capacity, closed_capacity, queue_capacity),
                (retained.0, retained.2, retained.3)
            );
            assert!(
                open_capacity.abs_diff(retained.1) <= 1,
                "refilled open map capacity {open_capacity} after {}",
                retained.1
            );
        })
        .join()
        .unwrap();
        // A list that is not retained leaves the scratch alone.
        let mut fresh = NodeList::<TestNode>::new();
        fill(&mut fresh);
        drop(fresh);
        assert_eq!(
            NodeList::<TestNode>::retained().items.as_ptr() as usize,
            items
        );
    }

    #[test]
    fn the_new_node_is_reused_until_inserted_into_the_open_list() {
        let mut nodes = NodeList::<TestNode>::new();
        let first = nodes.create_new_node(node(TileIndex::from_base(1)));
        assert_eq!(nodes.create_new_node(node(TileIndex::from_base(2))), first);
        assert_eq!(nodes.items.len(), 1);
        assert!(nodes.items[first].key() == node(TileIndex::from_base(2)).key());
        nodes.insert_open_node(first);
        assert_eq!(
            nodes.create_new_node(node(TileIndex::from_base(3))),
            first + 1
        );
        assert_eq!(nodes.items.len(), 2);
    }

    /// `ShipYapfProbe::Run`'s 2,000 commands, which include, remove or
    /// re-estimate one of 64 nodes of the river search's node type, through
    /// the open list's insert and pop and the nodes' `operator<`, against
    /// `CBinaryHeapT`'s minimum after each: ties, middle removal and strict
    /// improvement, which no saved state records.
    #[test]
    fn heap_minima_follow_the_original_over_include_remove_and_update() {
        let oracle = crate::oracle::parse(include_str!("yapf_base/oracle.txt"));
        let mut nodes = NodeList::<Node<CYapfNodeKeyTrackDir>>::new();
        for tile in 0..64 {
            nodes.items.push(Node::set(
                None,
                CYapfNodeKeyTrackDir::set(TileIndex::from_base(tile), Trackdir::TRACKDIR_X_NE),
            ));
        }
        let mut included = [false; 64];
        let mut random = 17_u32;
        let mut minima = Vec::new();
        for step in 0..2000 {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let id = (random >> 16) as usize % included.len();
            let cost = ((random >> 8) % 7).cast_signed();
            let key = nodes.items[id].key();
            if !included[id] {
                nodes.insert_open_node(id);
                included[id] = true;
            } else if random & 1 != 0 {
                assert_eq!(nodes.pop_open_node(&key), id);
                included[id] = false;
            } else {
                assert_eq!(nodes.pop_open_node(&key), id);
                nodes.items[id].estimate = cost;
                nodes.insert_open_node(id);
            }
            let minimum = nodes
                .get_best_open_node()
                .map_or(-1, |i| i64::try_from(i).unwrap());
            minima.push((format!("step {step}"), minimum.to_string()));
        }
        assert_eq!(crate::oracle::check(&oracle, "heap", minima), 2000);
    }

    #[test]
    fn inserting_a_key_twice_into_one_list_records_hashtable_push_assertion() {
        if crate::services_assert::isolate_test_record(
            "nodelist::tests::inserting_a_key_twice_into_one_list_records_hashtable_push_assertion",
        ) {
            return;
        }
        let mut nodes = NodeList::<TestNode>::new();
        nodes.items.push(node(TileIndex::from_base(0)));
        nodes.items.push(node(TileIndex::from_base(0)));
        nodes.insert_open_node(0);
        assert_eq!(crate::services_assert::failure_count(), 0);
        nodes.insert_open_node(1);
        assert_eq!(crate::services_assert::failure_count(), 1);

        nodes.open_nodes.clear();
        nodes.insert_closed_node(0);
        assert_eq!(crate::services_assert::failure_count(), 1);
        nodes.insert_closed_node(1);
        assert_eq!(crate::services_assert::failure_count(), 2);
    }
}
