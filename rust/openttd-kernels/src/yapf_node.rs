/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Node in the pathfinder's graph (`yapf_node.hpp`'s `CYapfNodeT`), with the
//! fields its users observe. Intrusive hash links belong to the native hash
//! table, and choice flags are unobserved by no-cache river search.
use crate::dbg_helpers::DumpTarget;
use crate::direction_type::DiagDirection;
use crate::nodelist::Scratch;
use crate::tile_type::TileIndex;
use crate::track_func::trackdir_to_exitdir;
use crate::track_type::Trackdir;
use std::hash::{Hash, Hasher};

/// What `NodeList` and `CYapfBaseT` read of a node: the members of
/// `CYapfNodeT` that every node type derived from it has.
pub(crate) trait YapfNode: Copy + 'static {
    /// `Node::Key`.
    type Key: Copy + Eq + Hash + 'static;
    /// `GetKey`.
    fn key(&self) -> Self::Key;
    /// `parent`, as the parent's item.
    fn parent(&self) -> Option<usize>;
    /// `GetCost`.
    fn cost(&self) -> i32;
    /// `GetCostEstimate`.
    fn estimate(&self) -> i32;
    /// `operator<`.
    #[inline]
    fn less(&self, other: &Self) -> bool {
        self.estimate() < other.estimate()
    }
    /// The retained scratch of this node type's `NodeList`, if it keeps one.
    #[inline]
    fn scratch() -> Option<&'static Scratch<Self>> {
        None
    }
}

/// A node that `AddMultipleNodes` creates from a track follower's trackdirs.
pub(crate) trait TrackNode: YapfNode {
    /// `Set(parent, tile, td, is_choice)`, with the parent's item and value.
    fn set(parent: Option<(usize, &Self)>, tile: TileIndex, td: Trackdir, is_choice: bool) -> Self;
    /// `cost = value`.
    fn set_cost(&mut self, value: i32);
}

/// A key whose `Dump` writes it.
pub(crate) trait DumpKey {
    /// `Dump`.
    fn dump(&self, dmp: &mut DumpTarget);
}

/// A node whose `Dump` writes it, inside its `NodeList`'s, with `C`, which
/// resolves the node's references beyond the node list.
pub(crate) trait DumpNode<C: ?Sized>: YapfNode<Key: DumpKey> {
    /// `Dump`, of the node at `item` of `items`.
    fn dump(&self, item: usize, dmp: &mut DumpTarget, items: &[Self], ctx: &C);
}

/// `CYapfNodeT::Dump`, of the node at `item` of `items`. The key is a member
/// of the node and the parent one of its items, so their indices stand for
/// their addresses.
pub(crate) fn dump_node_base<C: ?Sized, N: DumpNode<C>>(
    n: &N,
    item: usize,
    dmp: &mut DumpTarget,
    items: &[N],
    ctx: &C,
) {
    dmp.write_struct_t::<N::Key>("key", Some(item), |dmp| n.key().dump(dmp));
    let parent = n.parent();
    dmp.write_struct_t::<N>("parent", parent, |dmp| {
        if let Some(parent) = parent {
            items[parent].dump(parent, dmp, items, ctx);
        }
    });
    dmp.write_value("cost", n.cost());
    dmp.write_value("estimate", n.estimate());
}

/// `CYapfNodeT::Dump` of a node with no members beyond `CYapfNodeT`'s.
impl<C: ?Sized, K: NodeKey + DumpKey> DumpNode<C> for Node<K> {
    fn dump(&self, item: usize, dmp: &mut DumpTarget, items: &[Self], ctx: &C) {
        dump_node_base(self, item, dmp, items, ctx);
    }
}

/// A key of [`Node`], with the retained scratch of its node list.
pub(crate) trait NodeKey: Copy + Eq + Hash + 'static {
    /// The retained scratch of `Node<Self>`'s `NodeList`, if it keeps one.
    #[inline]
    fn scratch() -> Option<&'static Scratch<Node<Self>>> {
        None
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Node<K> {
    pub(crate) key: K,
    pub(crate) parent: Option<usize>,
    pub(crate) cost: i32,
    pub(crate) estimate: i32,
}
impl<K> Node<K> {
    /// `CYapfNodeT::Set`, for the fields this node keeps.
    pub(crate) fn set(parent: Option<usize>, key: K) -> Self {
        Self {
            key,
            parent,
            cost: 0,
            estimate: 0,
        }
    }
}
impl<K: NodeKey> YapfNode for Node<K> {
    type Key = K;
    #[inline]
    fn key(&self) -> K {
        self.key
    }
    #[inline]
    fn parent(&self) -> Option<usize> {
        self.parent
    }
    #[inline]
    fn cost(&self) -> i32 {
        self.cost
    }
    #[inline]
    fn estimate(&self) -> i32 {
        self.estimate
    }
    #[inline]
    fn scratch() -> Option<&'static Scratch<Self>> {
        K::scratch()
    }
}
impl Node<CYapfNodeKeyTrackDir> {
    /// `CYapfNodeT::GetTile`.
    pub(crate) fn get_tile(self) -> TileIndex {
        self.key.0.tile
    }
}

/// `CYapfNodeKeyExitDir`: yapf node key that evaluates hash from (and compares)
/// tile & exit dir.
#[derive(Clone, Copy)]
pub(crate) struct CYapfNodeKeyExitDir {
    pub(crate) tile: TileIndex,
    pub(crate) td: Trackdir,
    pub(crate) exitdir: DiagDirection,
}
impl CYapfNodeKeyExitDir {
    /// `CYapfNodeKeyExitDir::Set`.
    #[inline]
    pub(crate) fn set(tile: TileIndex, td: Trackdir) -> Self {
        Self {
            tile,
            td,
            exitdir: if td == Trackdir::INVALID_TRACKDIR {
                DiagDirection::INVALID_DIAGDIR
            } else {
                trackdir_to_exitdir(td)
            },
        }
    }
}
/// The ship node, whose `is_choice` no reader observes.
impl TrackNode for Node<CYapfNodeKeyExitDir> {
    #[inline]
    fn set(parent: Option<(usize, &Self)>, tile: TileIndex, td: Trackdir, _: bool) -> Self {
        Self::set(
            parent.map(|(item, _)| item),
            CYapfNodeKeyExitDir::set(tile, td),
        )
    }
    #[inline]
    fn set_cost(&mut self, value: i32) {
        self.cost = value;
    }
}
impl DumpKey for CYapfNodeKeyExitDir {
    fn dump(&self, dmp: &mut DumpTarget) {
        dmp.write_tile("tile", self.tile);
        dmp.write_enum_t("td", self.td);
        dmp.write_enum_t("exitdir", self.exitdir);
    }
}
/// `CYapfNodeKeyExitDir::operator==`: tile and exit direction.
impl PartialEq for CYapfNodeKeyExitDir {
    fn eq(&self, other: &Self) -> bool {
        self.tile == other.tile && self.exitdir == other.exitdir
    }
}
impl Eq for CYapfNodeKeyExitDir {}
/// `CYapfNodeKeyExitDir::CalcHash` hashes the fields `operator==` compares.
impl Hash for CYapfNodeKeyExitDir {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u32(self.tile.base());
        state.write_u8(self.exitdir.to_underlying());
    }
}

/// `CYapfNodeKeyTrackDir`: the exit-direction key, hashed from and compared by
/// tile & trackdir.
#[derive(Clone, Copy)]
pub(crate) struct CYapfNodeKeyTrackDir(pub(crate) CYapfNodeKeyExitDir);
impl CYapfNodeKeyTrackDir {
    /// `CYapfNodeKeyExitDir::Set`, which the track-dir key inherits.
    #[inline]
    pub(crate) fn set(tile: TileIndex, td: Trackdir) -> Self {
        Self(CYapfNodeKeyExitDir::set(tile, td))
    }
    /// `CYapfNodeKeyTrackDir::CalcHash`.
    #[inline]
    pub(crate) fn calc_hash(self) -> u32 {
        u32::from(self.0.td.to_underlying()) | (self.0.tile.base() << 4)
    }
}
/// `CYapfNodeKeyTrackDir::operator==`: tile and trackdir.
impl PartialEq for CYapfNodeKeyTrackDir {
    fn eq(&self, other: &Self) -> bool {
        self.0.tile == other.0.tile && self.0.td == other.0.td
    }
}
impl Eq for CYapfNodeKeyTrackDir {}
/// `CYapfNodeKeyExitDir::Dump`, which the track-dir key inherits.
impl DumpKey for CYapfNodeKeyTrackDir {
    fn dump(&self, dmp: &mut DumpTarget) {
        self.0.dump(dmp);
    }
}
/// The river search's key; it allocates its node list per search.
impl NodeKey for CYapfNodeKeyTrackDir {}
/// Hashes `CalcHash`, whose fields are the ones `operator==` compares.
impl Hash for CYapfNodeKeyTrackDir {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u32(self.calc_hash());
    }
}
