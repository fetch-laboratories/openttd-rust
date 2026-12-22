/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `FlowStat` and `FlowStatMap` (`station_base.h`, `station_cmd.cpp`), and the application of
//! a finished link graph job's flows to the stations (`LinkGraphJob::~LinkGraphJob` and
//! `LinkGraphJob::EraseFlows`, `linkgraph/linkgraphjob.cpp`). The original's unsigned
//! arithmetic wraps explicitly.
//!
//! A [`FlowStatMap`] owns each of its flows in its own allocation, which no later insertion or
//! erasure of another origin moves, as `std::map` never moves its nodes: C++ holds a node's
//! address across later calls on the map. A reference to a node lasts only for the method or
//! the borrow that made it. Callers serialise access: the game-state mutex for a station's
//! flows, and the worker that owns a job's maps until the join.
use crate::linkgraph_type::{DistributionType, NodeID};
use crate::services_assert::native_assert;
use crate::station_type::StationID;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::ops::Bound::{Excluded, Unbounded};

/// `FlowStat::SharesMap`.
pub(crate) type SharesMap = BTreeMap<u32, StationID>;

/// `FlowStat`: flow statistics telling how much flow should be sent along a link. This is done
/// by creating "flow shares" and using `upper_bound` to look them up with a random number. A
/// flow share is the difference between a key in a map and the previous key. So one key in the
/// map doesn't actually mean anything by itself.
#[derive(Clone)]
pub struct FlowStat {
    /// Shares of flow to be sent via specified station (or consumed locally).
    shares: SharesMap,
    /// Limit for unrestricted shares.
    unrestricted: u32,
}

impl FlowStat {
    /// Create a `FlowStat` with an initial entry.
    pub(crate) fn new(st: StationID, flow: u32, restricted: bool) -> Self {
        native_assert!(flow > 0);
        let mut shares = SharesMap::new();
        shares.insert(flow, st);
        Self {
            shares,
            unrestricted: if restricted { 0 } else { flow },
        }
    }

    /// `FlowStat::AppendShare`: add some flow to the end of the shares map. Only do that if you
    /// know that the station isn't in the map yet. Anything else may lead to inconsistencies.
    pub(crate) fn append_share(&mut self, st: StationID, flow: u32, restricted: bool) {
        native_assert!(flow > 0);
        let last = *self
            .shares
            .last_key_value()
            .expect("FlowStat always has at least one share")
            .0;
        self.shares.insert(last.wrapping_add(flow), st);
        if !restricted {
            self.unrestricted = self.unrestricted.wrapping_add(flow);
        }
    }

    /// `FlowStat::GetShare`: get flow for a station.
    pub(crate) fn get_share(&self, st: StationID) -> u32 {
        let mut prev = 0_u32;
        for (&key, &station) in &self.shares {
            if station == st {
                return key.wrapping_sub(prev);
            }
            prev = key;
        }
        0
    }

    /// `FlowStat::GetShares`: the actual shares, to be iterated over.
    pub(crate) fn get_shares(&self) -> &SharesMap {
        &self.shares
    }

    /// `FlowStat::GetUnrestricted`: the total amount of unrestricted shares.
    pub(crate) fn get_unrestricted(&self) -> u32 {
        self.unrestricted
    }

    /// `FlowStat::SwapShares`: swap the shares maps, and thus the content of this `FlowStat`
    /// with the other one.
    pub(crate) fn swap_shares(&mut self, other: &mut Self) {
        std::mem::swap(&mut self.shares, &mut other.shares);
        std::mem::swap(&mut self.unrestricted, &mut other.unrestricted);
    }

    /// `FlowStat::ChangeShare`: change share for specified station. By specifying `INT_MIN` as
    /// parameter you can erase a share. Newly added flows will be unrestricted.
    #[expect(
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "the original's `(uint)(-flow)`, `(uint)flow` and `flow += share`"
    )]
    pub(crate) fn change_share(&mut self, st: StationID, mut flow: i32) {
        // We assert only before changing as afterwards the shares can actually be empty. In
        // that case the whole flow stat must be deleted then.
        native_assert!(!self.shares.is_empty());

        let mut removed_shares = 0_u32;
        let mut added_shares = 0_u32;
        let mut last_share = 0_u32;
        let mut new_shares = SharesMap::new();
        for (&key, &station) in &self.shares {
            if station == st {
                if flow < 0 {
                    let share = key.wrapping_sub(last_share);
                    if flow == i32::MIN || flow.wrapping_neg() as u32 >= share {
                        removed_shares = removed_shares.wrapping_add(share);
                        if key <= self.unrestricted {
                            self.unrestricted = self.unrestricted.wrapping_sub(share);
                        }
                        if flow != i32::MIN {
                            flow = flow.wrapping_add(share as i32);
                        }
                        last_share = key;
                        continue; // remove the whole share
                    }
                    removed_shares = removed_shares.wrapping_add(flow.wrapping_neg() as u32);
                } else {
                    added_shares = added_shares.wrapping_add(flow as u32);
                }
                if key <= self.unrestricted {
                    self.unrestricted = self.unrestricted.wrapping_add(flow as u32);
                }

                // If we don't continue above the whole flow has been added or removed.
                flow = 0;
            }
            new_shares.insert(
                key.wrapping_add(added_shares).wrapping_sub(removed_shares),
                station,
            );
            last_share = key;
        }
        if flow > 0 {
            new_shares.insert(last_share.wrapping_add(flow as u32), st);
            if self.unrestricted < last_share {
                // This releases the share in the old map, which the swap below replaces; only
                // its change to `unrestricted` remains.
                self.release_share(st);
            } else {
                self.unrestricted = self.unrestricted.wrapping_add(flow as u32);
            }
        }
        self.shares = new_shares;
    }

    /// `FlowStat::RestrictShare`: restrict a flow by moving it to the end of the map and
    /// decreasing the amount of unrestricted flow.
    pub(crate) fn restrict_share(&mut self, st: StationID) {
        native_assert!(!self.shares.is_empty());
        let mut flow = 0_u32;
        let mut last_share = 0_u32;
        let mut new_shares = SharesMap::new();
        for (&key, &station) in &self.shares {
            if flow == 0 {
                if key > self.unrestricted {
                    return; // Not present or already restricted.
                }
                if station == st {
                    flow = key.wrapping_sub(last_share);
                    self.unrestricted = self.unrestricted.wrapping_sub(flow);
                } else {
                    new_shares.insert(key, station);
                }
            } else {
                new_shares.insert(key.wrapping_sub(flow), station);
            }
            last_share = key;
        }
        if flow == 0 {
            return;
        }
        new_shares.insert(last_share.wrapping_add(flow), st);
        self.shares = new_shares;
        native_assert!(!self.shares.is_empty());
    }

    /// `FlowStat::ReleaseShare`: release ("unrestrict") a flow by moving it to the begin of the
    /// map and increasing the amount of unrestricted flow.
    #[expect(clippy::if_not_else, reason = "the original's branch order")]
    pub(crate) fn release_share(&mut self, st: StationID) {
        native_assert!(!self.shares.is_empty());
        let mut flow = 0_u32;
        let mut next_share = 0_u32;
        let mut found = false;
        for (&key, &station) in self.shares.iter().rev() {
            if key < self.unrestricted {
                return; // Note: not <= as the share may hit the limit.
            }
            if found {
                flow = next_share.wrapping_sub(key);
                self.unrestricted = self.unrestricted.wrapping_add(flow);
                break;
            }
            if key == self.unrestricted {
                return; // !found -> Limit not hit.
            }
            if station == st {
                found = true;
            }
            next_share = key;
        }
        if flow == 0 {
            return;
        }
        let mut new_shares = SharesMap::new();
        new_shares.insert(flow, st);
        for (&key, &station) in &self.shares {
            if station != st {
                new_shares.insert(flow.wrapping_add(key), station);
            } else {
                flow = 0;
            }
        }
        self.shares = new_shares;
        native_assert!(!self.shares.is_empty());
    }

    /// `FlowStat::ScaleToMonthly`: scale all shares from link graph's runtime to monthly
    /// values. `runtime` must be greater than 0 as we don't want infinite flow values.
    pub(crate) fn scale_to_monthly(&mut self, runtime: u32) {
        native_assert!(runtime > 0);
        let mut new_shares = SharesMap::new();
        let mut share = 0_u32;
        for (&key, &station) in &self.shares {
            share = share.wrapping_add(1).max(key.wrapping_mul(30) / runtime);
            new_shares.insert(share, station);
            if self.unrestricted == key {
                self.unrestricted = share;
            }
        }
        self.shares = new_shares;
    }

    /// `shares.upper_bound(key)`: the first share whose key is above `key`, or `None` at
    /// `end()`.
    fn upper_bound(&self, key: u32) -> Option<(u32, StationID)> {
        self.shares
            .range((Excluded(key), Unbounded))
            .next()
            .map(|(&key, &station)| (key, station))
    }

    /// The key before the share ending at `end`, as `it == begin() ? 0 : (--it)->first`.
    fn begin_of(&self, end: u32) -> u32 {
        self.shares
            .range(..end)
            .next_back()
            .map_or(0, |(&key, _)| key)
    }

    /// `FlowStat::GetViaWithRestricted`: get a station a package can be routed to. This done by
    /// drawing a random number between 0 and `sum_shares` and then looking that up in the map
    /// with `upper_bound`. So each share gets selected with a probability dependent on its
    /// flow. Do include restricted flows here. `random_range` is `RandomRange`.
    pub(crate) fn get_via_with_restricted(
        &self,
        is_restricted: &mut bool,
        mut random_range: impl FnMut(u32) -> u32,
    ) -> StationID {
        native_assert!(!self.shares.is_empty());
        let rand = random_range(*self.shares.last_key_value().expect("shares is non-empty").0);
        *is_restricted = rand >= self.unrestricted;
        self.upper_bound(rand)
            .expect("random draw is below total shares")
            .1
    }

    /// `FlowStat::GetVia()`: get a station a package can be routed to, as
    /// [`get_via_with_restricted`](Self::get_via_with_restricted) does. Don't include
    /// restricted flows.
    pub(crate) fn get_via(&self, mut random_range: impl FnMut(u32) -> u32) -> StationID {
        native_assert!(!self.shares.is_empty());
        if self.unrestricted > 0 {
            self.upper_bound(random_range(self.unrestricted))
                .expect("random draw is below unrestricted total")
                .1
        } else {
            StationID::Invalid
        }
    }

    /// `FlowStat::GetVia(excluded, excluded2)`: get a station a package can be routed to, but
    /// exclude the given ones.
    pub(crate) fn get_via_excluded(
        &self,
        excluded: StationID,
        excluded2: StationID,
        mut random_range: impl FnMut(u32) -> u32,
    ) -> StationID {
        if self.unrestricted == 0 {
            return StationID::Invalid;
        }
        native_assert!(!self.shares.is_empty());
        let it = self.upper_bound(random_range(self.unrestricted));
        native_assert!(it.is_some_and(|(key, _)| key <= self.unrestricted));
        let (mut end, station) = it.expect("random draw is below unrestricted total");
        if station != excluded && station != excluded2 {
            return station;
        }

        // We've hit one of the excluded stations.
        // Draw another share, from outside its range.

        let mut begin = self.begin_of(end);
        let mut interval = end.wrapping_sub(begin);
        if interval >= self.unrestricted {
            return StationID::Invalid; // Only one station in the map.
        }
        let mut new_max = self.unrestricted.wrapping_sub(interval);
        let rand = random_range(new_max);
        let it2 = if rand < begin {
            self.upper_bound(rand)
        } else {
            self.upper_bound(rand.wrapping_add(interval))
        };
        native_assert!(it2.is_some_and(|(key, _)| key <= self.unrestricted));
        let (mut end2, station2) =
            it2.expect("adjusted random draw falls within unrestricted shares");
        if station2 != excluded && station2 != excluded2 {
            return station2;
        }

        // We've hit the second excluded station.
        // Same as before, only a bit more complicated.

        let mut begin2 = self.begin_of(end2);
        let mut interval2 = end2.wrapping_sub(begin2);
        if interval2 >= new_max {
            return StationID::Invalid; // Only the two excluded stations in the map.
        }
        new_max = new_max.wrapping_sub(interval2);
        if begin > begin2 {
            std::mem::swap(&mut begin, &mut begin2);
            std::mem::swap(&mut end, &mut end2);
            std::mem::swap(&mut interval, &mut interval2);
        }
        let rand = random_range(new_max);
        // The original first sets it3 to `upper_bound(unrestricted)`, a lookup each branch
        // below replaces.
        let it3 = if rand < begin {
            self.upper_bound(rand)
        } else if rand < begin2.wrapping_sub(interval) {
            self.upper_bound(rand.wrapping_add(interval))
        } else {
            self.upper_bound(rand.wrapping_add(interval).wrapping_add(interval2))
        };
        native_assert!(it3.is_some_and(|(key, _)| key <= self.unrestricted));
        it3.expect("remaining random draw falls within unrestricted shares")
            .1
    }

    /// `FlowStat::Invalidate`: reduce all flows to minimum capacity so that they don't get in
    /// the way of link usage statistics too much. Keep them around, though, to continue routing
    /// any remaining cargo.
    pub(crate) fn invalidate(&mut self) {
        native_assert!(!self.shares.is_empty());
        let mut new_shares = SharesMap::new();
        let mut i = 0_u32;
        for (&key, &station) in &self.shares {
            i = i.wrapping_add(1);
            new_shares.insert(i, station);
            if key == self.unrestricted {
                self.unrestricted = i;
            }
        }
        self.shares = new_shares;
        native_assert!(
            self.shares
                .last_key_value()
                .is_some_and(|(&last, _)| self.unrestricted <= last)
        );
    }
}

/// `FlowStatMap`: flow descriptions by origin stations. Each value is a [`FlowStat`] the map
/// owns in its own allocation (see the module's contract).
#[derive(Default)]
pub struct FlowStatMap {
    entries: BTreeMap<StationID, *mut FlowStat>,
}

impl Drop for FlowStatMap {
    #[expect(unsafe_code, reason = "frees the nodes the map owns")]
    fn drop(&mut self) {
        for &node in self.entries.values() {
            // SAFETY: Each stored pointer is a live allocation the map owns.
            drop(unsafe { Box::from_raw(node) });
        }
    }
}

impl FlowStatMap {
    /// `find(origin)`: the entry at `origin` and its node, or `None` at `end()`.
    fn find_node(&self, origin: StationID) -> Option<(StationID, *mut FlowStat)> {
        self.entries
            .get_key_value(&origin)
            .map(|(&origin, &node)| (origin, node))
    }

    /// `begin()`: the first entry and its node, or `None` at `end()`.
    fn begin_node(&self) -> Option<(StationID, *mut FlowStat)> {
        self.entries
            .first_key_value()
            .map(|(&origin, &node)| (origin, node))
    }

    /// `++it` from the entry at `origin`: the next entry and its node, or `None` at `end()`.
    fn next_node(&self, origin: StationID) -> Option<(StationID, *mut FlowStat)> {
        self.entries
            .range((Excluded(origin), Unbounded))
            .next()
            .map(|(&origin, &node)| (origin, node))
    }

    /// `find(origin)`: the flow from `origin`, or `None` at `end()`.
    #[expect(unsafe_code, reason = "borrows a node the map owns")]
    pub(crate) fn find(&self, origin: StationID) -> Option<&FlowStat> {
        // SAFETY: Each stored pointer is a live allocation the map owns; the borrow is the
        // map's.
        self.find_node(origin).map(|(_, node)| unsafe { &*node })
    }

    /// `find(origin)`, for a flow the caller changes.
    #[expect(unsafe_code, reason = "borrows a node the map owns")]
    pub(crate) fn find_mut(&mut self, origin: StationID) -> Option<&mut FlowStat> {
        // SAFETY: As for `find`; the borrow is the map's, and unique.
        self.find_node(origin)
            .map(|(_, node)| unsafe { &mut *node })
    }

    /// The flows in origin order, as the map's iterators walk them.
    #[expect(unsafe_code, reason = "borrows the nodes the map owns")]
    pub(crate) fn iter(&self) -> impl Iterator<Item = (StationID, &FlowStat)> {
        // SAFETY: As for `find`.
        self.entries
            .iter()
            .map(|(&origin, &node)| (origin, unsafe { &*node }))
    }

    /// The flows in origin order, for flows the caller changes.
    #[expect(unsafe_code, reason = "borrows the nodes the map owns")]
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (StationID, &mut FlowStat)> {
        // SAFETY: As for `find_mut`; each node is a distinct allocation.
        self.entries
            .iter()
            .map(|(&origin, &node)| (origin, unsafe { &mut *node }))
    }

    /// `begin()->first`: the first origin, or `None` at `end()`.
    pub(crate) fn begin(&self) -> Option<StationID> {
        self.begin_node().map(|(origin, _)| origin)
    }

    /// `++it` from the entry at `origin`: the next origin, or `None` at `end()`.
    pub(crate) fn next(&self, origin: StationID) -> Option<StationID> {
        self.next_node(origin).map(|(origin, _)| origin)
    }

    /// `emplace(origin, flow)`: move `flow` into a new entry if `origin` has none, and report
    /// whether it did.
    pub(crate) fn emplace(&mut self, origin: StationID, flow: FlowStat) -> bool {
        if let Entry::Vacant(entry) = self.entries.entry(origin) {
            entry.insert(Box::into_raw(Box::new(flow)));
            true
        } else {
            false
        }
    }

    /// `insert(other.begin(), other.end())`: copy each of `other`'s flows whose origin has no
    /// entry here.
    #[expect(unsafe_code, reason = "reads the nodes the other map owns")]
    pub(crate) fn insert(&mut self, other: &Self) {
        for (&origin, &node) in &other.entries {
            if let Entry::Vacant(entry) = self.entries.entry(origin) {
                // SAFETY: Each stored pointer is a live allocation `other` owns.
                entry.insert(Box::into_raw(Box::new(unsafe { (*node).clone() })));
            }
        }
    }

    /// `erase(origin)`.
    #[expect(unsafe_code, reason = "frees a node the map owned")]
    pub(crate) fn erase(&mut self, origin: StationID) {
        if let Some(node) = self.entries.remove(&origin) {
            // SAFETY: The removed pointer was a live allocation the map owned.
            drop(unsafe { Box::from_raw(node) });
        }
    }

    /// `FlowStatMap::GetFlow`: get the sum of all flows from this `FlowStatMap`.
    pub(crate) fn get_flow(&self) -> u32 {
        let mut ret = 0_u32;
        for (_, flow) in self.iter() {
            ret = ret.wrapping_add(
                *flow
                    .get_shares()
                    .last_key_value()
                    .expect("FlowStat has at least one share")
                    .0,
            );
        }
        ret
    }

    /// `FlowStatMap::GetFlowVia`: get the sum of flows via a specific station from this
    /// `FlowStatMap`.
    pub(crate) fn get_flow_via(&self, via: StationID) -> u32 {
        let mut ret = 0_u32;
        for (_, flow) in self.iter() {
            ret = ret.wrapping_add(flow.get_share(via));
        }
        ret
    }

    /// `FlowStatMap::GetFlowFrom`: get the sum of flows from a specific station from this
    /// `FlowStatMap`.
    pub(crate) fn get_flow_from(&self, from: StationID) -> u32 {
        let Some(flow) = self.find(from) else {
            return 0;
        };
        *flow
            .get_shares()
            .last_key_value()
            .expect("FlowStat has at least one share")
            .0
    }

    /// `FlowStatMap::GetFlowFromVia`: get the flow from a specific station via a specific other
    /// station.
    pub(crate) fn get_flow_from_via(&self, from: StationID, via: StationID) -> u32 {
        let Some(flow) = self.find(from) else {
            return 0;
        };
        flow.get_share(via)
    }

    /// `FlowStatMap::AddFlow`: add some flow from `origin`, going via `via`.
    pub(crate) fn add_flow(&mut self, origin: StationID, via: StationID, flow: u32) {
        if let Some(origin_flow) = self.find_mut(origin) {
            origin_flow.change_share(via, flow.cast_signed());
            native_assert!(!origin_flow.get_shares().is_empty());
        } else {
            self.emplace(origin, FlowStat::new(via, flow, false));
        }
    }

    /// `FlowStatMap::PassOnFlow`: pass on some flow, remembering it as invalid, for later
    /// subtraction from locally consumed flow. This is necessary because we can't have negative
    /// flows and we don't want to sort the flows before adding them up.
    pub(crate) fn pass_on_flow(&mut self, origin: StationID, via: StationID, flow: u32) {
        if let Some(prev) = self.find_mut(origin) {
            prev.change_share(via, flow.cast_signed());
            prev.change_share(StationID::Invalid, flow.cast_signed());
            native_assert!(!prev.get_shares().is_empty());
        } else {
            let mut fs = FlowStat::new(via, flow, false);
            fs.append_share(StationID::Invalid, flow, false);
            self.emplace(origin, fs);
        }
    }

    /// `FlowStatMap::FinalizeLocalConsumption`: subtract invalid flows from locally consumed
    /// flow.
    #[expect(
        clippy::cast_possible_wrap,
        reason = "the original's `-(int)local` of a value at most `INT_MAX`"
    )]
    pub(crate) fn finalize_local_consumption(&mut self, self_station: StationID) {
        for (_, fs) in self.iter_mut() {
            let mut local = fs.get_share(StationID::Invalid);
            if local > i32::MAX.cast_unsigned() {
                // make sure it fits in an int
                fs.change_share(self_station, -i32::MAX);
                fs.change_share(StationID::Invalid, -i32::MAX);
                local = local.wrapping_sub(i32::MAX.cast_unsigned());
            }
            fs.change_share(self_station, (local as i32).wrapping_neg());
            fs.change_share(StationID::Invalid, (local as i32).wrapping_neg());

            // If the local share is used up there must be a share for some remote station.
            native_assert!(!fs.get_shares().is_empty());
        }
    }

    /// `FlowStatMap::DeleteFlows`: delete all flows at a station for specific cargo and
    /// destination. Returns the IDs of source stations for which the complete `FlowStat`, not
    /// only a share, has been erased.
    pub(crate) fn delete_flows(&mut self, via: StationID) -> Vec<StationID> {
        let mut ret = Vec::new();
        let mut f_it = self.begin();
        while let Some(origin) = f_it {
            let s_flows = self
                .find_mut(origin)
                .expect("iterated origin exists in flow map");
            s_flows.change_share(via, i32::MIN);
            let empty = s_flows.get_shares().is_empty();
            f_it = self.next(origin);
            if empty {
                ret.push(origin);
                self.erase(origin);
            }
        }
        ret
    }

    /// `FlowStatMap::RestrictFlows`: restrict all flows at a station for specific cargo and
    /// destination.
    pub(crate) fn restrict_flows(&mut self, via: StationID) {
        for (_, flow) in self.iter_mut() {
            flow.restrict_share(via);
        }
    }

    /// `FlowStatMap::ReleaseFlows`: release all flows at a station for specific cargo and
    /// destination. The original has no caller either.
    #[expect(
        dead_code,
        reason = "the original's `FlowStatMap::ReleaseFlows`, which has no caller"
    )]
    pub(crate) fn release_flows(&mut self, via: StationID) {
        for (_, flow) in self.iter_mut() {
            flow.release_share(via);
        }
    }
}

/// `std::pair<const uint32_t, StationID>`, a share the shares iterators return (`found` is 0 at
/// `end()`).
#[repr(C)]
#[derive(Default)]
pub struct Share {
    pub cumulative: u32,
    pub station: u16,
    pub found: u8,
}

impl Share {
    fn of(share: Option<(u32, StationID)>) -> Self {
        share.map_or_else(Self::default, |(cumulative, station)| Self {
            cumulative,
            station: station.base(),
            found: 1,
        })
    }
}

/// `std::pair<const StationID, FlowStat>`, an entry the map iterators return (`found` is 0 at
/// `end()`).
#[repr(C)]
#[expect(
    clippy::struct_field_names,
    reason = "the facade's `OpenTTDCargoOrigin` members"
)]
pub struct Origin {
    pub flow: *mut FlowStat,
    pub origin: u16,
    pub found: u8,
}

impl Origin {
    fn of(entry: Option<(StationID, *mut FlowStat)>) -> Self {
        entry.map_or(
            Self {
                flow: std::ptr::null_mut(),
                origin: 0,
                found: 0,
            },
            |(origin, flow)| Self {
                flow,
                origin: origin.base(),
                found: 1,
            },
        )
    }
}

/// `FlowStat(st, flow, restricted)`, owned by the caller until `openttd_rust_flow_destroy`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_flow_new(st: u16, flow: u32, restricted: u8) -> *mut FlowStat {
    Box::into_raw(Box::new(FlowStat::new(
        StationID::from_base(st),
        flow,
        restricted != 0,
    )))
}

/// `~FlowStat` of a flow `openttd_rust_flow_new` made.
/// # Safety
/// `flow` came from `openttd_rust_flow_new` and is destroyed once.
#[unsafe(no_mangle)]
#[expect(
    unsafe_code,
    reason = "the exported symbol and the caller's allocation"
)]
pub unsafe extern "C" fn openttd_rust_flow_destroy(flow: *mut FlowStat) {
    // SAFETY: The caller passes its own allocation once.
    drop(unsafe { Box::from_raw(flow) });
}

/// `FlowStat::AppendShare`.
/// # Safety
/// `flow` is a live flow no other borrow covers.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's flow")]
pub unsafe extern "C" fn openttd_rust_flow_append_share(
    flow: *mut FlowStat,
    st: u16,
    amount: u32,
    restricted: u8,
) {
    // SAFETY: The caller's live flow.
    unsafe { &mut *flow }.append_share(StationID::from_base(st), amount, restricted != 0);
}

/// `FlowStat::GetUnrestricted`.
/// # Safety
/// `flow` is a live flow.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's flow")]
pub unsafe extern "C" fn openttd_rust_flow_get_unrestricted(flow: *const FlowStat) -> u32 {
    // SAFETY: The caller's live flow.
    unsafe { &*flow }.get_unrestricted()
}

/// `GetShares()->begin()`.
/// # Safety
/// `flow` is a live flow.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's flow")]
pub unsafe extern "C" fn openttd_rust_flow_shares_begin(flow: *const FlowStat) -> Share {
    // SAFETY: The caller's live flow.
    Share::of(
        unsafe { &*flow }
            .get_shares()
            .first_key_value()
            .map(|(&key, &station)| (key, station)),
    )
}

/// `++it` from the share at `key` of `GetShares()`.
/// # Safety
/// `flow` is a live flow.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's flow")]
pub unsafe extern "C" fn openttd_rust_flow_shares_next(flow: *const FlowStat, key: u32) -> Share {
    // SAFETY: The caller's live flow.
    Share::of(unsafe { &*flow }.upper_bound(key))
}

/// `FlowStatMap()`, owned by the caller until `openttd_rust_flow_map_destroy`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_flow_map_new() -> *mut FlowStatMap {
    Box::into_raw(Box::default())
}

/// `~FlowStatMap` of a map `openttd_rust_flow_map_new` made.
/// # Safety
/// `map` came from `openttd_rust_flow_map_new` and is destroyed once.
#[unsafe(no_mangle)]
#[expect(
    unsafe_code,
    reason = "the exported symbol and the caller's allocation"
)]
pub unsafe extern "C" fn openttd_rust_flow_map_destroy(map: *mut FlowStatMap) {
    // SAFETY: The caller passes its own allocation once.
    drop(unsafe { Box::from_raw(map) });
}

/// `begin()`.
/// # Safety
/// `map` is a live map.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's map")]
pub unsafe extern "C" fn openttd_rust_flow_map_begin(map: *const FlowStatMap) -> Origin {
    // SAFETY: The caller's live map.
    Origin::of(unsafe { &*map }.begin_node())
}

/// `find(origin)`.
/// # Safety
/// `map` is a live map.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's map")]
pub unsafe extern "C" fn openttd_rust_flow_map_find(
    map: *const FlowStatMap,
    origin: u16,
) -> Origin {
    // SAFETY: The caller's live map.
    Origin::of(unsafe { &*map }.find_node(StationID::from_base(origin)))
}

/// `++it` from the entry at `origin`.
/// # Safety
/// `map` is a live map.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's map")]
pub unsafe extern "C" fn openttd_rust_flow_map_next(
    map: *const FlowStatMap,
    origin: u16,
) -> Origin {
    // SAFETY: The caller's live map.
    Origin::of(unsafe { &*map }.next_node(StationID::from_base(origin)))
}

/// `emplace(origin, flow)`: copy `flow`, which the caller keeps, into a new entry if `origin`
/// has none, and report whether it did.
/// # Safety
/// `map` is a live map no other borrow covers, and `flow` a live flow outside it.
#[unsafe(no_mangle)]
#[expect(
    unsafe_code,
    reason = "the exported symbol and the caller's map and flow"
)]
pub unsafe extern "C" fn openttd_rust_flow_map_insert(
    map: *mut FlowStatMap,
    origin: u16,
    flow: *const FlowStat,
) -> u8 {
    // SAFETY: The caller's live map and flow.
    let (map, flow) = unsafe { (&mut *map, &*flow) };
    u8::from(map.emplace(StationID::from_base(origin), flow.clone()))
}

/// `FlowStatMap::GetFlow`.
/// # Safety
/// `map` is a live map.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's map")]
pub unsafe extern "C" fn openttd_rust_flow_map_get_flow(map: *const FlowStatMap) -> u32 {
    // SAFETY: The caller's live map.
    unsafe { &*map }.get_flow()
}

/// `FlowStatMap::GetFlowVia`.
/// # Safety
/// `map` is a live map.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's map")]
pub unsafe extern "C" fn openttd_rust_flow_map_get_flow_via(
    map: *const FlowStatMap,
    via: u16,
) -> u32 {
    // SAFETY: The caller's live map.
    unsafe { &*map }.get_flow_via(StationID::from_base(via))
}

/// `FlowStatMap::GetFlowFrom`.
/// # Safety
/// `map` is a live map.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's map")]
pub unsafe extern "C" fn openttd_rust_flow_map_get_flow_from(
    map: *const FlowStatMap,
    from: u16,
) -> u32 {
    // SAFETY: The caller's live map.
    unsafe { &*map }.get_flow_from(StationID::from_base(from))
}

/// `FlowStatMap::GetFlowFromVia`.
/// # Safety
/// `map` is a live map.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's map")]
pub unsafe extern "C" fn openttd_rust_flow_map_get_flow_from_via(
    map: *const FlowStatMap,
    from: u16,
    via: u16,
) -> u32 {
    // SAFETY: The caller's live map.
    unsafe { &*map }.get_flow_from_via(StationID::from_base(from), StationID::from_base(via))
}

/// The station tables, the job pool and the three `GoodsEntry` members the station pool stores
/// in C++ (#634), each taking the goods entry. One static table serves every publication.
#[repr(C)]
pub struct Services {
    /// `GoodsEntry::ClearData`.
    pub clear_data: extern "C" fn(*mut crate::station_base::GoodsEntry),
    /// `GoodsEntry::GetData().IsEmpty()`.
    pub data_is_empty: extern "C" fn(*const crate::station_base::GoodsEntry) -> bool,
    /// `&GoodsEntry::GetOrCreateData().flows`.
    pub get_or_create_data_flows:
        extern "C" fn(*mut crate::station_base::GoodsEntry) -> *mut FlowStatMap,
    /// The job pool's descriptor, for `CleaningPool()`.
    pub job_pool: *const *const crate::pool::PoolDescriptor,
    pub links: *const crate::station_service::Links,
    pub stations: *const crate::station_service::World,
}

impl Services {
    /// The live job pool.
    #[expect(unsafe_code, reason = "the binding's stable native descriptor member")]
    fn job_pool(&self) -> crate::linkgraph::job::Pool {
        // SAFETY: The binding points at the pool's stable descriptor member.
        unsafe { crate::linkgraph::job::Pool::from_descriptor(*self.job_pool) }
    }
}

/// `LinkGraphJob::EraseFlows`: erase all flows originating at a specific station.
#[expect(
    unsafe_code,
    reason = "the job's node maps, private to the game thread after the join"
)]
fn erase_flows(job: &crate::linkgraph::job::LinkGraphJob, size: u16, from: StationID) {
    for node_id in (0..size).map(NodeID::from_base) {
        let flows = job.nodes[usize::from(node_id.base())].flows;
        // SAFETY: Each job node owns its map, which no other borrow covers after the join.
        unsafe { &mut *flows }.erase(from);
    }
}

/// `LinkGraphJob::~LinkGraphJob` after the join: apply the job's flows to the stations. The
/// join stays in the native destructor. This is the one entry through which a job's flows reach
/// the stations: the job hands over its immutable graph snapshot, its nodes' flow maps and its
/// edge flows, and the publication writes only the stations' goods entry flows, the reroute
/// and the station windows.
/// # Safety
/// `job` is the joined job, private to the game thread, and `s` holds the live tables; the call
/// runs under the game-state mutex.
#[expect(
    unsafe_code,
    reason = "the joined job, the live graph and each station's flows, borrowed between calls"
)]
unsafe fn link_graph_job_destruct(s: &Services, job: *mut crate::linkgraph::job::LinkGraphJob) {
    /* Don't update stuff from other pools, when everything is being removed.
     * Accessing other pools may be invalid. */
    // SAFETY: The binding's live job pool.
    if unsafe { s.job_pool().cleaning() } {
        return;
    }

    /* If the job has been aborted, the job state is invalid.
     * This should never be reached, as once the job has been marked as aborted
     * the only valid job operation is to clear the LinkGraphJob pool. */
    native_assert!(!crate::linkgraph::job::LinkGraphJob::is_job_aborted(job));

    let graph_index = crate::linkgraph::job::LinkGraphJob::link_graph_index(job);
    // SAFETY: The caller's live tables.
    let links = unsafe { &*s.links };

    // Link graph has been merged into another one.
    let lg = links.graphs.get(graph_index);
    if lg.is_null() {
        return;
    }

    // SAFETY: The caller's contract; `lg` is the job's live graph.
    unsafe { apply_flows(s, job, lg) };
}

/// The rest of `LinkGraphJob::~LinkGraphJob`: publish the joined, not aborted job's flows
/// against its live graph `lg`.
/// # Safety
/// As for [`link_graph_job_destruct`]; `lg` is the job's live graph.
#[expect(
    unsafe_code,
    reason = "the joined job, the live graph and each station's flows, borrowed between calls"
)]
unsafe fn apply_flows(
    s: &Services,
    job: *mut crate::linkgraph::job::LinkGraphJob,
    lg: *mut crate::linkgraph::live::LinkGraph,
) {
    // SAFETY: The caller's live tables and joined job.
    let (job, stations, links) = unsafe { (&*job, &*s.stations, &*s.links) };
    // SAFETY: The job's immutable snapshot, which the job owns.
    let snapshot = unsafe { &*job.graph };
    let graph_index = crate::linkgraph::job::LinkGraphJob::link_graph_index(job);
    let cargo = snapshot.cargo;
    let size = snapshot.size().base();
    let mut edge_begin = 0;
    for node_id in (0..size).map(NodeID::from_base) {
        let from = &snapshot.nodes[usize::from(node_id.base())];
        let station = from.station;
        let first_edge = edge_begin;
        edge_begin += from.edges.len();

        // The station can have been deleted. Remove all flows originating from it then.
        let st = stations.station_if_valid(station);
        if st.is_null() {
            erase_flows(job, size, station);
            continue;
        }

        // Link graph merging and station deletion may change around IDs. Make sure that
        // everything is still consistent or ignore it otherwise.
        if crate::linkgraph_type::LinkGraphID::from_base((links.graphs.graph_id)(st, cargo.base()))
            != graph_index
            || NodeID::from_base((links.graphs.node)(st, cargo.base())) != node_id
        {
            erase_flows(job, size, station);
            continue;
        }
        let ge = (links.goods_entry)(st, cargo.base()).cast_mut();

        let flows = job.nodes[usize::from(node_id.base())].flows;
        // SAFETY: The job node's map, which no other borrow covers after the join.
        let flows = unsafe { &mut *flows };
        let geflows = (s.get_or_create_data_flows)(ge);

        for (index, edge) in from.edges.iter().enumerate() {
            if job.edge_flows[first_edge + index] == 0 {
                continue;
            }
            let dest_id = edge.dest_node;
            let to = snapshot.nodes[usize::from(dest_id.base())].station;
            let st2 = stations.station_if_valid(to);
            // SAFETY: The live graph, which no station leaf changes.
            let live_edge = || unsafe { &*lg }.nodes[usize::from(node_id.base())].edge(dest_id);
            if st2.is_null()
                || crate::linkgraph_type::LinkGraphID::from_base((links.graphs.graph_id)(
                    st2,
                    cargo.base(),
                )) != graph_index
                || NodeID::from_base((links.graphs.node)(st2, cargo.base())) != dest_id
                || live_edge().is_none_or(|edge| {
                    edge.last_update() == crate::timer_game_economy::EconomyTime::INVALID_DATE
                })
            {
                // Edge has been removed. Delete flows.
                let erased = flows.delete_flows(to);
                // Delete old flows for source stations which have been deleted from the new
                // flows. This avoids flow cycles between old and new flows.
                for station in erased {
                    // SAFETY: The station's flows, borrowed for this call.
                    unsafe { &mut *geflows }.erase(station);
                }
            } else if live_edge().expect("edge checked").last_unrestricted_update
                == crate::timer_game_economy::EconomyTime::INVALID_DATE
            {
                // Edge is fully restricted.
                flows.restrict_flows(to);
            }
        }

        // Swap shares and invalidate ones that are completely deleted. Don't really delete them
        // as we could then end up with unroutable cargo somewhere. Do delete them and also
        // reroute relevant cargo if automatic distribution has been turned off for that cargo.
        // SAFETY: The station's flows, borrowed for this call.
        let mut it = unsafe { &*geflows }.begin();
        while let Some(origin) = it {
            if let Some(new) = flows.find_mut(origin) {
                // SAFETY: The station's flows, borrowed until the erase.
                let live = unsafe { &mut *geflows };
                let flow = live.find_mut(origin).expect("iterated origin");
                flow.swap_shares(new);
                flows.erase(origin);
                it = live.next(origin);
            } else if
            // SAFETY: The station table names the process-lifetime shared table.
            unsafe { &*stations.shared }
                .settings()
                .distribution_type(cargo)
                != DistributionType::DT_MANUAL
            {
                // SAFETY: The station's flows, borrowed for this call.
                let live = unsafe { &mut *geflows };
                live.find_mut(origin).expect("iterated origin").invalidate();
                it = live.next(origin);
            } else {
                let mut shares = FlowStat::new(StationID::Invalid, 1, false);
                {
                    // SAFETY: The station's flows, borrowed until the erase, which ends before
                    // rerouting reads them again.
                    let live = unsafe { &mut *geflows };
                    let flow = live.find_mut(origin).expect("iterated origin");
                    flow.swap_shares(&mut shares);
                    it = live.next(origin);
                    live.erase(origin);
                }
                for &via in shares.get_shares().values() {
                    // SAFETY: The live station, its tables and no borrow of its flows.
                    unsafe {
                        crate::station_service::reroute_cargo(
                            st, cargo, via, station, stations, links,
                        );
                    }
                }
            }
        }
        // SAFETY: The station's flows, borrowed for this call.
        unsafe { &mut *geflows }.insert(flows);
        if (s.data_is_empty)(ge) {
            (s.clear_data)(ge);
        }
        crate::window_func::invalidate_window_data(
            crate::window_type::WindowClass::WC_STATION_VIEW,
            station.into(),
            i32::from(cargo.base()),
            false,
        );
    }
}

/// `LinkGraphJob::~LinkGraphJob` after the join, through [`link_graph_job_destruct`].
/// # Safety
/// As for [`link_graph_job_destruct`].
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol and the caller's tables")]
pub unsafe extern "C" fn openttd_rust_flow_apply(
    services: *const Services,
    job: *mut crate::linkgraph::job::LinkGraphJob,
) {
    // SAFETY: The caller's tables and joined job.
    unsafe { link_graph_job_destruct(&*services, job) }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDCargoShare" ["probe"] => Share {
        cumulative,
        station,
        found,
    };
    "OpenTTDCargoOrigin" ["probe"] => Origin {
        flow,
        origin,
        found,
    };
    "OpenTTDCargoFlowServices" ["probe"] => Services {
        clear_data,
        data_is_empty,
        get_or_create_data_flows,
        job_pool,
        links,
        stations,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cargo_type::CargoType;
    use crate::linkgraph::job::{JobNode, LinkGraphJob};
    use crate::linkgraph::live::{self, LinkGraph};
    use crate::linkgraph_type::{EdgeUpdateMode, EdgeUpdateModes, LinkGraphID, LinkGraphJobID};
    use crate::settings_type::LinkGraphSettings;
    use crate::station::BaseStation;
    use crate::station_base::GoodsEntry;
    use crate::test_kit::TestPool;
    use crate::timer_game_economy::EconomyDate;
    use crate::window_func::testing::Effect;
    use crate::window_type::{WindowClass, WindowNumber};
    use std::cell::{Cell, RefCell};

    fn shares<const N: usize>(entries: [(u32, u16); N]) -> SharesMap {
        entries
            .into_iter()
            .map(|(key, station)| (key, StationID::from_base(station)))
            .collect()
    }

    #[test]
    fn source_restriction_tail_and_old_map_release_are_preserved() {
        let mut flow = FlowStat::new(StationID::from_base(1), 10, false);
        flow.append_share(StationID::from_base(2), 20, false);
        flow.restrict_share(StationID::from_base(1));
        assert_eq!(flow.shares, shares([(20, 2), (40, 1)]));
        assert_eq!(flow.unrestricted, 20);
        flow.change_share(StationID::from_base(3), 5);
        assert_eq!(flow.shares, shares([(20, 2), (40, 1), (45, 3)]));
        assert_eq!(flow.unrestricted, 20);
        flow.release_share(StationID::from_base(1));
        assert_eq!(flow.shares, shares([(20, 1), (40, 2), (45, 3)]));
        assert_eq!(flow.unrestricted, 40);
        flow.invalidate();
        assert_eq!(flow.shares, shares([(1, 1), (2, 2), (3, 3)]));
        assert_eq!(flow.unrestricted, 2);
    }

    #[test]
    fn shares_keep_unsigned_key_wrap_and_empty_origin_state() {
        let mut flow = FlowStat::new(StationID::from_base(1), u32::MAX, false);
        flow.change_share(StationID::from_base(2), 2);
        assert_eq!(flow.shares, shares([(1, 2), (u32::MAX, 1)]));
        assert_eq!(flow.unrestricted, 1);
        let mut flow = FlowStat::new(StationID::from_base(1), 1, false);
        flow.change_share(StationID::from_base(1), -1);
        assert!(flow.shares.is_empty());
        assert_eq!(flow.unrestricted, 0);
    }

    #[test]
    fn excluded_selection_draws_once_for_each_hit() {
        let mut draws = 0;
        let mut zero = |_: u32| {
            draws += 1;
            0
        };
        let mut flow = FlowStat::new(StationID::from_base(1), 10, false);
        flow.append_share(StationID::from_base(2), 20, false);
        flow.append_share(StationID::from_base(3), 30, false);
        assert_eq!(
            flow.get_via_excluded(StationID::from_base(1), StationID::from_base(2), &mut zero),
            StationID::from_base(3)
        );
        assert_eq!(draws, 3);
        flow.change_share(StationID::from_base(3), i32::MIN);
        draws = 0;
        let mut zero = |_: u32| {
            draws += 1;
            0
        };
        assert_eq!(
            flow.get_via_excluded(StationID::from_base(1), StationID::from_base(2), &mut zero),
            StationID::Invalid
        );
        assert_eq!(draws, 2);
        let restricted = FlowStat::new(StationID::from_base(1), 5, true);
        draws = 0;
        let mut zero = |_: u32| {
            draws += 1;
            0
        };
        assert_eq!(restricted.get_via(&mut zero), StationID::Invalid);
        assert_eq!(
            restricted.get_via_excluded(
                StationID::from_base(0),
                StationID::from_base(0),
                &mut zero
            ),
            StationID::Invalid
        );
        let mut is_restricted = false;
        assert_eq!(
            restricted.get_via_with_restricted(&mut is_restricted, &mut zero),
            StationID::from_base(1)
        );
        assert!(is_restricted);
        assert_eq!(draws, 1);
    }

    #[test]
    fn scaling_wraps_before_division_and_nodes_keep_identity() {
        let mut flow = FlowStat::new(StationID::from_base(1), u32::MAX, false);
        flow.scale_to_monthly(30);
        assert_eq!(flow.unrestricted, u32::MAX.wrapping_mul(30) / 30);
        let mut map = FlowStatMap::default();
        map.add_flow(StationID::from_base(10), StationID::from_base(1), 5);
        let first = map.entries[&StationID::from_base(10)];
        map.add_flow(StationID::from_base(5), StationID::from_base(2), 8);
        map.add_flow(StationID::from_base(20), StationID::from_base(3), 9);
        map.erase(StationID::from_base(5));
        assert_eq!(map.entries[&StationID::from_base(10)], first);
        let mut copy = FlowStatMap::default();
        copy.insert(&map);
        assert_ne!(copy.entries[&StationID::from_base(10)], first);
        assert_eq!(
            copy.get_flow_from_via(StationID::from_base(10), StationID::from_base(1)),
            5
        );
    }

    #[test]
    fn passed_flow_is_subtracted_from_local_consumption_in_two_steps() {
        // Values worked from the original's PassOnFlow, ChangeShare and
        // FinalizeLocalConsumption; station 2 consumes locally.
        let mut map = FlowStatMap::default();
        map.pass_on_flow(StationID::from_base(1), StationID::from_base(2), 5);
        let flow = map.find(StationID::from_base(1)).unwrap();
        assert_eq!(
            (&flow.shares, flow.unrestricted),
            (&shares([(5, 2), (10, u16::MAX)]), 10)
        );
        map.pass_on_flow(StationID::from_base(1), StationID::from_base(3), 4);
        let flow = map.find(StationID::from_base(1)).unwrap();
        assert_eq!(
            (&flow.shares, flow.unrestricted),
            (&shares([(5, 2), (14, u16::MAX), (18, 3)]), 18)
        );
        // A local share above INT_MAX is subtracted in two steps.
        let mut large = FlowStat::new(StationID::from_base(2), 0x7000_0000, false);
        large.append_share(StationID::Invalid, 0x8000_0001, false);
        large.append_share(StationID::from_base(6), 3, false);
        assert!(map.emplace(StationID::from_base(9), large));
        map.finalize_local_consumption(StationID::from_base(2));
        let flow = map.find(StationID::from_base(1)).unwrap();
        assert_eq!((&flow.shares, flow.unrestricted), (&shares([(4, 3)]), 4));
        let flow = map.find(StationID::from_base(9)).unwrap();
        assert_eq!((&flow.shares, flow.unrestricted), (&shares([(3, 6)]), 3));
    }

    /// What the application calls on the native side, in its order.
    #[derive(Debug, PartialEq)]
    enum Event {
        GetOrCreateDataFlows(StationID),
        /// A reroute's read of the station's flows: whether origin 7 still has a flow there,
        /// and the counts of the packets that already sit under the invalid next hop.
        FlowMap(StationID, bool, Vec<u16>),
        DataIsEmpty(StationID),
        ClearData(StationID),
        Window(WindowClass, WindowNumber, i32, bool),
    }
    const STATIONS: usize = 4;
    const NODES: u16 = 4;
    thread_local! {
        static LIVE: Cell<[*mut FlowStatMap; STATIONS]> = const { Cell::new([std::ptr::null_mut(); STATIONS]) };
        static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
        static CARGO_LIST: Cell<*mut crate::cargo_storage::CargoList> = const { Cell::new(std::ptr::null_mut()) };
        static OWNER: Cell<*mut crate::station_service::Service> = const { Cell::new(std::ptr::null_mut()) };
    }
    fn record(event: Event) {
        EVENTS.with(|events| events.borrow_mut().push(event));
    }
    fn live(station: StationID) -> *mut FlowStatMap {
        LIVE.get()[usize::from(station.base() - 100)]
    }
    /// A goods entry is its station's live map; this returns the station.
    fn station_of(ge: *const GoodsEntry) -> StationID {
        let index = LIVE
            .get()
            .iter()
            .position(|&map| map.cast_const().cast() == ge)
            .unwrap();
        StationID::from_base(100 + u16::try_from(index).unwrap())
    }
    extern "C" fn clear_data(ge: *mut GoodsEntry) {
        record(Event::ClearData(station_of(ge)));
    }
    #[expect(
        unsafe_code,
        reason = "reads the fixture's live map behind the goods entry"
    )]
    extern "C" fn data_is_empty(ge: *const GoodsEntry) -> bool {
        record(Event::DataIsEmpty(station_of(ge)));
        unsafe { &*ge.cast::<FlowStatMap>() }.begin().is_none()
    }
    extern "C" fn get_or_create_data_flows(ge: *mut GoodsEntry) -> *mut FlowStatMap {
        record(Event::GetOrCreateDataFlows(station_of(ge)));
        ge.cast()
    }
    #[expect(
        unsafe_code,
        reason = "reads the fixture's live map and cargo list at the call"
    )]
    extern "C" fn flow_map(ge: *const GoodsEntry) -> *mut FlowStatMap {
        let station = station_of(ge);
        let origin_7 = unsafe { &*ge.cast::<FlowStatMap>() }
            .find(StationID::from_base(7))
            .is_some();
        let moved = unsafe { crate::cargo_storage::tests::counts_and_keys(CARGO_LIST.get()) }
            .into_iter()
            .filter(|&(_, key)| key == StationID::Invalid.base())
            .map(|(count, _)| count)
            .collect();
        record(Event::FlowMap(station, origin_7, moved));
        ge.cast_mut().cast()
    }
    fn window(effect: &Effect) {
        if let &Effect::InvalidateWindowData(cls, number, data, gui_scope) = effect {
            record(Event::Window(cls, number, data, gui_scope));
        }
    }
    /// Station `id` is the address `id + 1`; station 102 was deleted.
    extern "C" fn station_get(id: u16) -> *mut BaseStation {
        if id == 102 {
            std::ptr::null_mut()
        } else {
            std::ptr::without_provenance_mut(usize::from(id) + 1)
        }
    }
    fn id(st: *mut BaseStation) -> StationID {
        StationID::from_base(u16::try_from(st.addr() - 1).unwrap())
    }
    extern "C" fn is_station(_: *mut BaseStation) -> bool {
        true
    }
    extern "C" fn graph_id(_: *mut BaseStation, _: u8) -> u16 {
        42
    }
    extern "C" fn node_id(st: *mut BaseStation, _: u8) -> u16 {
        id(st).base() - 100
    }
    extern "C" fn goods_entry(st: *mut BaseStation, _: u8) -> *const GoodsEntry {
        live(id(st)).cast_const().cast()
    }
    extern "C" fn cargo_owner(
        st: *mut BaseStation,
        _: u8,
    ) -> *const crate::cargo_storage::StationCargoList {
        if id(st) == StationID::from_base(100) {
            crate::cargo_storage::StationCargoList::of(CARGO_LIST.get())
        } else {
            std::ptr::null()
        }
    }
    extern "C" fn station_owner(_: *mut BaseStation) -> *mut crate::station_service::Service {
        OWNER.get()
    }

    /// A pool descriptor with 43 slots (`first_unused == 43`), holding `graph` at index 42
    /// (or a freed in-range slot at index 42 when `graph` is null, modelling a merged graph).
    fn graph_pool(graph: *mut LinkGraph) -> TestPool<LinkGraphID, LinkGraph, std::ffi::c_void> {
        let mut pool = TestPool::new(43);
        if graph.is_null() {
            pool.insert(
                42,
                std::ptr::without_provenance_mut(1),
                std::ptr::null_mut(),
            );
            pool.remove(42);
        } else {
            pool.insert(42, std::ptr::null_mut(), graph);
        }
        pool
    }
    /// An empty job pool, cleaning when `cleaning`.
    fn job_pool(cleaning: bool) -> TestPool<LinkGraphJobID, LinkGraphJob, std::ffi::c_void> {
        let mut pool = TestPool::new(1);
        pool.set_cleaning(cleaning);
        pool
    }
    fn graph_services(
        pool: &TestPool<LinkGraphID, LinkGraph, std::ffi::c_void>,
    ) -> &'static live::Services {
        Box::leak(Box::new(live::Services {
            pool: pool.descriptor_slot(),
            graph_id,
            node: node_id,
            ..crate::test_tables::LINK_GRAPHS
        }))
    }

    /// A job of graph 42 over stations 100 to 103, at nodes 0 to 3; node 0 has one
    /// annotated edge, to node 2, carrying 10. The snapshot is also the live graph.
    #[expect(unsafe_code, reason = "builds the raw snapshot graph and job record")]
    fn job_fixture(flows: [FlowStatMap; STATIONS]) -> (*mut LinkGraph, *mut LinkGraphJob) {
        let graph = Box::into_raw(Box::new(LinkGraph::new(CargoType::from_base(0))));
        let settings = LinkGraphSettings {
            recalc_time: 60,
            recalc_interval: 4,
            distribution_pax: DistributionType::DT_ASYMMETRIC,
            distribution_mail: DistributionType::DT_ASYMMETRIC,
            distribution_armoured: DistributionType::DT_ASYMMETRIC,
            distribution_default: DistributionType::DT_ASYMMETRIC,
            accuracy: 2,
            demand_size: 100,
            demand_distance: 100,
            short_path_saturation: 80,
        };
        unsafe {
            (*graph).last_compression = EconomyDate::from_base(0);
            (*graph).init(u32::from(NODES));
            for node in 0..NODES {
                (&mut (*graph).nodes)[usize::from(node)].station = StationID::from_base(100 + node);
            }
            (&mut (*graph).nodes)[0].add_edge(
                NodeID::from_base(2),
                20,
                0,
                0,
                EdgeUpdateModes::from_element(EdgeUpdateMode::Unrestricted),
            );
            (*graph).index = LinkGraphID::from_base(42);
        }
        let job = Box::into_raw(Box::new(LinkGraphJob::new(unsafe { &*graph }, settings)));
        unsafe {
            (*job).nodes = crate::industrytype::NativeVec::from_vec(
                flows
                    .map(|flows| JobNode {
                        flows: Box::into_raw(Box::new(flows)),
                    })
                    .into(),
            );
            (*job).edge_flows = crate::industrytype::NativeVec::from_vec(vec![10]);
        }
        (graph, job)
    }
    fn map<const N: usize>(flows: [(u16, u16, u32); N]) -> FlowStatMap {
        let mut map = FlowStatMap::default();
        for (origin, via, flow) in flows {
            map.add_flow(
                StationID::from_base(origin),
                StationID::from_base(via),
                flow,
            );
        }
        map
    }

    /// Station 100's cargo list: one packet from origin 7 for each of the next hops 106, 107
    /// and 108, of 1, 2 and 3 units.
    #[expect(unsafe_code, reason = "fills the raw cargo list")]
    fn station_list() -> *mut crate::cargo_storage::CargoList {
        let list = crate::cargo_storage::tests::list(false);
        for (count, via) in [(1, 106), (2, 107), (3, 108)] {
            unsafe {
                crate::cargo_storage::tests::append_to(
                    list,
                    crate::cargo_storage::tests::station_cargo(count, 7, 0),
                    via,
                );
            }
        }
        list
    }
    /// Link graph settings for cargo 0, which has no class, so `distribution_default` decides.
    fn distribution(manual: bool) -> crate::settings_type::LinkGraphSettings {
        crate::settings_type::LinkGraphSettings {
            recalc_time: 16,
            recalc_interval: 8,
            distribution_pax: DistributionType::DT_MANUAL,
            distribution_mail: DistributionType::DT_MANUAL,
            distribution_armoured: DistributionType::DT_MANUAL,
            distribution_default: if manual {
                DistributionType::DT_MANUAL
            } else {
                DistributionType::DT_ASYMMETRIC
            },
            accuracy: 16,
            demand_size: 100,
            demand_distance: 100,
            short_path_saturation: 80,
        }
    }

    /// The setting catalog naming `linkgraph` alone.
    fn settings(
        linkgraph: &crate::settings_type::LinkGraphSettings,
    ) -> crate::settings_type::SettingAddresses {
        crate::settings_type::SettingAddresses {
            linkgraph,
            ..crate::settings_type::SettingAddresses::NULL
        }
    }

    /// The native calls of the application, in order: under manual distribution, each of the
    /// two reroutes reads the station's flows once, for the packet it moves: first the packet
    /// for 106, then the one for 107, after origin 7's flow was erased.
    fn expected_events(manual: bool) -> Vec<Event> {
        let window = |station: StationID| {
            Event::Window(
                WindowClass::WC_STATION_VIEW,
                WindowNumber::from(station),
                0,
                false,
            )
        };
        let mut expected = vec![Event::GetOrCreateDataFlows(StationID::from_base(100))];
        if manual {
            expected.extend([
                Event::FlowMap(StationID::from_base(100), false, vec![]),
                Event::FlowMap(StationID::from_base(100), false, vec![1]),
            ]);
        }
        expected.extend([
            Event::DataIsEmpty(StationID::from_base(100)),
            window(StationID::from_base(100)),
            Event::GetOrCreateDataFlows(StationID::from_base(101)),
            Event::DataIsEmpty(StationID::from_base(101)),
            window(StationID::from_base(101)),
            Event::GetOrCreateDataFlows(StationID::from_base(103)),
            Event::DataIsEmpty(StationID::from_base(103)),
            Event::ClearData(StationID::from_base(103)),
            window(StationID::from_base(103)),
        ]);
        expected
    }

    #[test]
    #[expect(
        unsafe_code,
        reason = "calls the export and reads and frees the fixture's raw records"
    )]
    fn live_application_erases_before_rerouting_and_preserves_node_order() {
        // Its lock also covers the economy date other tests set, which the job's constructor
        // reads.
        let _pool = crate::cargo_storage::tests::packets();
        let _registry = crate::cargo_registry::TestCargoRegistry::new();
        for manual in [false, true] {
            let linkgraph = distribution(manual);
            let settings = settings(&linkgraph);
            let shared = crate::services::Services {
                settings: &raw const settings,
                ..crate::test_tables::SHARED
            };
            EVENTS.with(|events| events.borrow_mut().clear());
            crate::window_func::testing::take();
            crate::window_func::testing::observe(Some(window));
            LIVE.set([
                Box::into_raw(Box::new(map([(1, 105, 9), (7, 106, 4), (7, 107, 6)]))),
                Box::into_raw(Box::default()),
                Box::into_raw(Box::default()),
                Box::into_raw(Box::default()),
            ]);
            let list = station_list();
            CARGO_LIST.set(list);
            OWNER.set(crate::station_service::create());
            let storage = crate::cargo_storage::Services {
                flow_map,
                ..crate::cargo_storage::tests::services()
            };
            let resolver =
                crate::newgrf_station::Services::cargo_fixture(&raw const storage, cargo_owner);
            let (graph, job) = job_fixture([
                map([(1, 102, 10), (3, 100, 4)]),
                map([(102, 101, 8)]),
                FlowStatMap::default(),
                FlowStatMap::default(),
            ]);
            let pool = graph_pool(graph);
            let graphs = graph_services(&pool);
            let stations = crate::station_service::World {
                graphs,
                get: station_get,
                is_station,
                owner: station_owner,
                shared: &raw const shared,
                ..crate::test_tables::STATION_WORLD
            };
            let links = crate::station_service::Links {
                graphs,
                goods_entry,
                station_resolver: &raw const resolver,
                ..crate::test_tables::STATION_LINKS
            };
            let jobs = job_pool(false);
            let services = Services {
                clear_data,
                data_is_empty,
                get_or_create_data_flows,
                job_pool: jobs.descriptor_slot(),
                links: &raw const links,
                stations: &raw const stations,
            };
            unsafe {
                openttd_rust_flow_apply(&raw const services, job);
            }
            crate::window_func::testing::observe(None);

            let live0 = unsafe { &*live(StationID::from_base(100)) };
            // Origin 1's only share went to deleted station 102.
            assert!(live0.find(StationID::from_base(1)).is_none());
            assert!(live0.find(StationID::from_base(3)).is_some());
            // Node 1 already applied its flow when deleted node 2 removes origin 102.
            assert!(
                unsafe { &*(&(*job).nodes)[1].flows }
                    .find(StationID::from_base(102))
                    .is_none()
            );
            assert!(
                unsafe { &*live(StationID::from_base(101)) }
                    .find(StationID::from_base(102))
                    .is_some()
            );
            let mut packets = unsafe { crate::cargo_storage::tests::counts_and_keys(list) };
            packets.sort_unstable();
            if manual {
                // Both reroutes find no flow from origin 7, so both packets lose their hop.
                assert!(live0.find(StationID::from_base(7)).is_none());
                assert_eq!(packets, [(1, u16::MAX), (2, u16::MAX), (3, 108)]);
            } else {
                let flow = live0.find(StationID::from_base(7)).unwrap();
                assert_eq!(flow.shares, shares([(1, 106), (2, 107)]));
                assert_eq!(packets, [(1, 106), (2, 107), (3, 108)]);
            }
            EVENTS.with(|events| assert_eq!(*events.borrow(), expected_events(manual)));

            unsafe {
                drop(pool);
                drop(jobs);
                drop(Box::from_raw(job));
                drop(Box::from_raw(graph));
                crate::cargo_storage::tests::clean(list);
                crate::station_service::destroy(OWNER.get());
                for map in LIVE.get() {
                    drop(Box::from_raw(map));
                }
            }
        }
    }

    extern "C" fn trap_goods(_: *mut GoodsEntry) {
        unreachable!()
    }
    extern "C" fn trap_empty(_: *const GoodsEntry) -> bool {
        unreachable!()
    }
    extern "C" fn trap_flows(_: *mut GoodsEntry) -> *mut FlowStatMap {
        unreachable!()
    }

    /// Apply a job of graph 42, whose node 0 plans a flow from origin 1, with the live graph at
    /// index 42 when `live` (a merged graph's freed slot otherwise), the job pool cleaning when
    /// `cleaning` and the job aborted when `aborted`, through station leaves that trap; the
    /// job's flows are left untouched.
    #[expect(
        unsafe_code,
        reason = "calls the export and reads and frees the fixture's raw records"
    )]
    fn apply_without_reading_stations(live: bool, cleaning: bool, aborted: bool) {
        // The job's constructor reads the economy date other tests set.
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (graph, job) = job_fixture([
            map([(1, 102, 10)]),
            FlowStatMap::default(),
            FlowStatMap::default(),
            FlowStatMap::default(),
        ]);
        let pool = graph_pool(if live { graph } else { std::ptr::null_mut() });
        let graphs = graph_services(&pool);
        let stations = crate::station_service::World {
            graphs,
            ..crate::test_tables::STATION_WORLD
        };
        let links = crate::station_service::Links {
            graphs,
            ..crate::test_tables::STATION_LINKS
        };
        let jobs = job_pool(cleaning);
        let services = Services {
            clear_data: trap_goods,
            data_is_empty: trap_empty,
            get_or_create_data_flows: trap_flows,
            job_pool: jobs.descriptor_slot(),
            links: &raw const links,
            stations: &raw const stations,
        };
        // SAFETY: The fixture's own records, which nothing else borrows.
        unsafe {
            (*job)
                .aborted
                .store(aborted, std::sync::atomic::Ordering::Release);
            openttd_rust_flow_apply(&raw const services, job);
            // The job's flows are untouched.
            assert!(
                (*(&(*job).nodes)[0].flows)
                    .find(StationID::from_base(1))
                    .is_some()
            );
            drop(pool);
            drop(jobs);
            drop(Box::from_raw(job));
            drop(Box::from_raw(graph));
        }
    }

    #[test]
    fn merged_graph_returns_before_reading_any_station() {
        // The pool holds no graph at the job's index: it was merged into another one.
        apply_without_reading_stations(false, false, false);
    }

    /// `CleanPool` destroys jobs, aborted ones too, without publication: the cleaning return
    /// comes before the abort assertion and before any station or graph read.
    #[test]
    fn job_destroyed_while_its_pool_is_cleaning_reads_no_station() {
        apply_without_reading_stations(true, true, true);
    }

    /// Outside cleaning, an aborted job takes the native assertion.
    #[test]
    fn aborted_job_outside_cleaning_takes_the_native_assertion() {
        if crate::services_assert::isolate_test_exit(
            "cargo_flow::tests::aborted_job_outside_cleaning_takes_the_native_assertion",
        ) {
            return;
        }
        apply_without_reading_stations(true, false, true);
    }
}
