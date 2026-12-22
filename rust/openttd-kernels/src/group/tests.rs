/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The containers and the member initialisers of the group records, over the production pool.
//! Expectations follow `group.h`: `std::map<EngineID, uint16_t>` and `FlatSet<GroupID>`.
use super::fixture::TestGroups;
use super::*;
use crate::gfx_type::Colours;
use crate::livery::{LiveryFlag, LiveryFlags};

/// The counts wrap at `uint16_t` and stay apart whatever the order they were inserted in, an
/// absent engine has none and clearing leaves none; the children walk in ascending order, once
/// each, also when the body erases the child it visits.
#[test]
fn engine_counts_and_children_are_ordered_sets() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let groups = TestGroups::new();
    let g = groups.add(|_| {});
    let stats = g.statistics();
    let engine = EngineID::from_base;
    stats.add_num_engines(engine(3), -1);
    assert_eq!(stats.get_num_engines(engine(3)), u16::MAX);
    stats.add_num_engines(engine(3), 1);
    assert_eq!(stats.get_num_engines(engine(3)), 0);
    for (id, delta) in [(9, 2), (4, 3), (6, 1), (4, 1)] {
        stats.add_num_engines(engine(id), delta);
    }
    let counts = [2, 3, 4, 5, 6, 9].map(|id| stats.get_num_engines(engine(id)));
    assert_eq!(counts, [0, 0, 4, 0, 1, 2]);
    stats.clear();
    assert_eq!(stats.get_num_engines(engine(4)), 0);

    let walk = || g.children().map(GroupID::base).collect::<Vec<_>>();
    for id in [7, 2, 7, 5] {
        g.insert_child(GroupID::from_base(id));
    }
    assert_eq!(walk(), [2, 5, 7]);
    let mut visited = Vec::new();
    for child in g.children() {
        visited.push(child.base());
        g.erase_child(child);
    }
    assert_eq!((visited, walk()), (vec![2, 5, 7], vec![]));
    g.erase_child(GroupID::from_base(2));
}

/// A new group has the member initialisers of `Group` and `GroupStatistics`, also in a slot
/// whose last group changed each member. A name keeps its UTF-8 bytes.
#[test]
#[expect(unsafe_code, reason = "reads the live group of the test")]
fn a_new_group_has_the_member_initialisers() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let groups = TestGroups::new();
    let old = groups.add(|g| {
        g.owner = Owner::from_base(1);
        g.vehicle_type = VehicleType::VEH_ROAD;
        g.flags = GroupFlags::from_element(GroupFlag::ReplaceProtection);
        g.livery = Livery {
            in_use: LiveryFlags::from_element(LiveryFlag::Primary),
            colour1: Colours::COLOUR_RED,
            colour2: Colours::COLOUR_RED,
        };
        g.folded = true;
        g.parent = GroupID::from_base(3);
        g.number = 4;
    });
    let name = "Group \u{2603}".as_bytes();
    old.set_name(name);
    // SAFETY: The live group, borrowed for the comparison only.
    assert_eq!(unsafe { &(*old.0).name }.as_slice(), name);
    old.insert_child(GroupID::from_base(9));
    old.statistics().add_num_engines(EngineID::from_base(5), 2);
    old.statistics().set_num_vehicle(2);
    old.statistics().set_profit_last_year(1);
    old.statistics().set_autoreplace_defined(true);
    let slot = old.index();
    old.delete();
    assert!(!GroupRef::is_valid_id(slot));

    let new = groups.add(|_| {});
    assert_eq!(new.index(), slot);
    // SAFETY: The live group, which nothing changes while it is borrowed.
    let g = unsafe { &*new.0 };
    assert!(g.name.is_empty() && g.children.is_empty() && !g.folded);
    assert_eq!(
        (g.owner, g.vehicle_type, g.flags, g.livery),
        (
            Owner::INVALID_OWNER,
            VehicleType::VEH_INVALID,
            GroupFlags::EMPTY,
            Livery::default()
        )
    );
    assert_eq!((g.parent, g.number), (GroupID::Invalid, 0));
    let s = &g.statistics;
    assert!(s.num_engines.is_empty() && !s.autoreplace_defined && !s.autoreplace_finished);
    assert_eq!((s.profit_last_year, s.profit_last_year_min_age), (0, 0));
    assert_eq!((s.num_vehicle, s.num_vehicle_min_age), (0, 0));
}
