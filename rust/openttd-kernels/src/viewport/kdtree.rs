/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The k-d tree of the viewport signs (`viewport_kdtree.h`), which finds those near an area.
//!
//! Contract: as [`super`]'s. An access to the tree reads nothing but the tree.

use crate::base_station_base::{self, BaseStation, Station, Waypoint};
use crate::game_state::GameState;
use crate::geometry_type::Rect;
use crate::kdtree::Kdtree;
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::signs_base::{SIGN_POOL, iterate_signs};
use crate::signs_type::SignID;
use crate::station_type::StationID;
use crate::town::{self, TOWN_POOL};
use crate::town_type::TownID;
use crate::viewport_type::TrackedViewportSign;

/// `ViewportSignKdtreeItem::type` and its `id`: whose sign an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ItemID {
    /// `VKI_STATION`.
    Station(StationID),
    /// `VKI_WAYPOINT`.
    Waypoint(StationID),
    /// `VKI_TOWN`.
    Town(TownID),
    /// `VKI_SIGN`.
    Sign(SignID),
}

/// `ViewportSignKdtreeItem`: a sign with the position it had when it was made an item.
#[derive(Clone, Copy, Debug)]
struct ViewportSignKdtreeItem {
    /// Whose sign it is.
    id: ItemID,
    /// `TrackedViewportSign::center`.
    center: i32,
    /// `TrackedViewportSign::top`.
    top: i32,
}
/// The position does not count.
impl PartialEq for ViewportSignKdtreeItem {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// `Kdtree_ViewportSignXYFunc`.
const fn coordinate(item: ViewportSignKdtreeItem, dim: usize) -> i32 {
    if dim == 0 { item.center } else { item.top }
}

/// The tree and the size of the signs in it.
struct ViewportSignKdtree {
    /// `_viewport_sign_kdtree`.
    tree: Kdtree<ViewportSignKdtreeItem, i32>,
    /// `_viewport_sign_maxwidth`: the width of the widest sign that was made an item since the
    /// tree was rebuilt, also for its removal.
    maxwidth: i32,
}
static VIEWPORT_SIGN_KDTREE: GameState<ViewportSignKdtree> = GameState::new(ViewportSignKdtree {
    tree: Kdtree::new(),
    maxwidth: 0,
});

/// Use the tree. `access` reads nothing else that is shared.
#[expect(unsafe_code, reason = "the one borrow of the module's static")]
fn with_tree<R>(access: impl FnOnce(&mut ViewportSignKdtree) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends before anything else runs.
    access(unsafe { &mut *VIEWPORT_SIGN_KDTREE.get() })
}

impl ViewportSignKdtree {
    /// `ViewportSignKdtreeItem::MakeStation`, `MakeWaypoint`, `MakeTown` or `MakeSign`.
    fn make(&mut self, id: ItemID, sign: &TrackedViewportSign) -> ViewportSignKdtreeItem {
        native_assert!(sign.kdtree_valid);

        // Assume the sign can be a candidate for drawing, so measure its width
        let width = sign.base.width_normal.max(sign.base.width_small);
        self.maxwidth = self.maxwidth.max(width.into());

        ViewportSignKdtreeItem {
            id,
            center: sign.base.center,
            top: sign.base.top,
        }
    }
}

/// `_viewport_sign_kdtree.Insert(ViewportSignKdtreeItem::Make...(id))` of a live sign.
pub(crate) fn insert(id: ItemID, sign: &TrackedViewportSign) {
    with_tree(|signs| {
        let item = signs.make(id, sign);
        signs.tree.insert(item, &coordinate);
    });
}

/// `_viewport_sign_kdtree.Remove(ViewportSignKdtreeItem::Make...(id))` of a live sign, if it
/// is in the tree.
pub(crate) fn remove(id: ItemID, sign: &TrackedViewportSign) {
    if sign.kdtree_valid {
        with_tree(|signs| {
            let item = signs.make(id, sign);
            signs.tree.remove(item, &coordinate);
        });
    }
}

/// `_viewport_sign_kdtree.FindContained`: visit the items whose position is in `area`, without
/// its right and bottom edge. The original draws them in this order.
pub(super) fn find_contained(area: Rect, visit: impl FnMut(ItemID)) {
    let mut visit = visit;
    with_tree(|signs| {
        signs.tree.contained(
            [area.left, area.top],
            [area.right, area.bottom],
            &coordinate,
            |item| visit(item.id),
        );
    });
}

/// `_viewport_sign_maxwidth`.
pub(super) fn sign_maxwidth() -> i32 {
    with_tree(|signs| signs.maxwidth)
}

/// `RebuildViewportKdtree`.
pub(crate) fn rebuild_viewport_kdtree(s: &Shared) {
    let mut signs = Vec::with_capacity(
        BaseStation::get_num_items(s) + TOWN_POOL.num_items() + SIGN_POOL.num_items(),
    );
    signs.extend(Station::iterate(s).map(|st| {
        let id = ItemID::Station(base_station_base::index(st));
        (id, base_station_base::sign(st))
    }));
    signs.extend(Waypoint::iterate(s).map(|wp| {
        let id = ItemID::Waypoint(base_station_base::index(wp));
        (id, base_station_base::sign(wp))
    }));
    signs.extend(
        TOWN_POOL
            .iter()
            .map(|t| (ItemID::Town(town::index(t)), town::sign(t))),
    );
    signs.extend(iterate_signs().map(|si| (ItemID::Sign(si.index()), si.sign())));
    signs.retain(|(_, sign)| sign.kdtree_valid);

    with_tree(|tree| {
        // Reset biggest size sign seen
        tree.maxwidth = 0;
        let items: Vec<_> = signs
            .iter()
            .map(|(id, sign)| tree.make(*id, sign))
            .collect();
        tree.tree.build(items, &coordinate);
    });
}

/// `RebuildViewportKdtree`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_rebuild_viewport_kdtree() {
    rebuild_viewport_kdtree(crate::services_assert::shared());
}

#[cfg(test)]
mod tests {
    use super::{ItemID, insert, rebuild_viewport_kdtree, remove, sign_maxwidth};
    use crate::signs_base::fixture::TestSigns;
    use crate::signs_type::SignID;
    use crate::viewport::testing::signs_in_tree;
    use crate::viewport_type::{TrackedViewportSign, ViewportSign};

    /// A sign whose wider font is one of the two.
    const fn sign(center: i32, width_normal: u16, width_small: u16) -> TrackedViewportSign {
        TrackedViewportSign {
            base: ViewportSign {
                center,
                top: 0,
                width_normal,
                width_small,
            },
            kdtree_valid: true,
        }
    }

    /// `_viewport_sign_maxwidth` grows with each sign that enters the tree and with one that
    /// leaves it, whose width may have grown since, and shrinks only when the tree is rebuilt
    /// from the signs that are left.
    #[test]
    fn the_widest_sign_counts_until_the_tree_is_rebuilt() {
        let id = |index| ItemID::Sign(SignID::from_base(index));
        let signs = TestSigns::new();
        signs.add_at(0, |si| si.sign = sign(5, 20, 30));
        insert(id(0), &sign(5, 20, 30));
        assert_eq!(sign_maxwidth(), 30);
        insert(id(1), &sign(9, 50, 40));
        assert_eq!(sign_maxwidth(), 50);
        insert(id(2), &sign(7, 10, 10));
        assert_eq!(sign_maxwidth(), 50);
        remove(id(2), &sign(7, 10, 10));
        remove(id(1), &sign(9, 60, 40));
        assert_eq!((sign_maxwidth(), signs_in_tree()), (60, vec![id(0)]));
        // A sign that never entered the tree does not count.
        let mut outside = sign(5, 90, 90);
        outside.kdtree_valid = false;
        remove(id(3), &outside);
        assert_eq!(sign_maxwidth(), 60);
        rebuild_viewport_kdtree(&crate::test_tables::SHARED);
        assert_eq!((sign_maxwidth(), signs_in_tree()), (30, vec![id(0)]));
    }
}
