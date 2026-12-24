/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List all the stations (you own) (`script_stationlist.cpp`): the list constructors, and
//! `CargoCollector`, which sums the cargo at a station by its origins or its next hops. A native
//! constructor passes the list it is building, which no other reference reaches during the
//! call. Stations follow the contract of `script_station.rs`.
//!
//! `ScriptStationList_Cargo` and its two selecting subclasses build a temporary list of the
//! selected kind and swap it in. A new list shows no difference from one filled directly.

use crate::base_station_base::{self, BaseStation, Station};
use crate::cargo_storage::CargoPacket;
use crate::cargo_type::CargoType;
use crate::order_type::OrderType;
use crate::script_cargo::is_valid_cargo;
use crate::script_companymode;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host::{self, Services};
use crate::script_list::List;
use crate::script_station::{StationType, get_valid_station};
use crate::script_vehicle::get_primary_vehicle;
use crate::services_assert::not_reached;
use crate::station_base::GoodsEntry;
use crate::station_type::StationID;
use crate::vehicle_type::VehicleID;

/// `ScriptStationList_Cargo::CargoSelector`: criteria of selecting and
/// grouping cargo at a station, over the `unsigned int` GCC and Clang give the enum.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CargoSelector(u32);
impl CargoSelector {
    /// Group by origin station.
    pub const CS_BY_FROM: Self = Self(0);
    /// Select by next hop and group by origin station.
    pub const CS_VIA_BY_FROM: Self = Self(1);
    /// Group by next hop.
    pub const CS_BY_VIA: Self = Self(2);
    /// Select by origin station and group by next hop.
    pub const CS_FROM_BY_VIA: Self = Self(3);
}

/// `ScriptStationList_Cargo::CargoMode`: ways of associating cargo to stations.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CargoMode(u32);
impl CargoMode {
    /// Waiting cargo.
    pub const CM_WAITING: Self = Self(0);
    /// Planned cargo.
    pub const CM_PLANNED: Self = Self(1);
}

/// `ScriptStationList::ScriptStationList`: create a list of stations of which you are the owner.
pub(crate) fn script_station_list(s: &Services, station_type: StationType, list: &mut List) {
    let shared = s.command.shared;
    if !enforce_deity_or_company_mode_valid(shared) {
        return;
    }
    let is_deity = script_companymode::is_deity();
    let owner = script_host::get_company();
    for st in Station::iterate(shared) {
        if (is_deity || base_station_base::owner(st) == owner)
            && base_station_base::facilities(st).any(station_type.facilities())
        {
            list.add_item(i64::from(base_station_base::index(st).base()), 0);
        }
    }
}

/// The station of each of the vehicle's orders of the type, as
/// `ScriptStationList_Vehicle::ScriptStationList_Vehicle` and `ScriptWaypointList_Vehicle`'s
/// constructor add them.
pub(crate) fn add_ordered_stations(
    s: &Services,
    vehicle_id: VehicleID,
    r#type: OrderType,
    list: &mut List,
) {
    let Some(v) = get_primary_vehicle(s, vehicle_id) else {
        return;
    };

    let Some(orders) = crate::orders::order_list(v) else {
        return;
    };
    for index in 0..orders.len() {
        let o = orders.order(index).view();
        if o.is_type(r#type) {
            list.add_item(i64::from(o.get_destination().to_station_id().base()), 0);
        }
    }
}

/// `ScriptStationList_Vehicle::ScriptStationList_Vehicle`: create a list of stations which the
/// vehicle has in its orders.
pub(crate) fn script_station_list_vehicle(s: &Services, vehicle_id: VehicleID, list: &mut List) {
    add_ordered_stations(s, vehicle_id, OrderType::OT_GOTO_STATION, list);
}

/// `CargoCollector`: sums runs of one key's cargo into the list's values. Dropping it adds the
/// last run, as `~CargoCollector` does.
struct CargoCollector<'a> {
    list: &'a mut List,
    selector: CargoSelector,
    other_station: StationID,
    last_key: StationID,
    amount: u32,
}

impl<'a> CargoCollector<'a> {
    /// `CargoCollector::CargoCollector`'s member initialisers, with the template selector of
    /// `Update` as a member.
    fn new(list: &'a mut List, selector: CargoSelector, other_station: StationID) -> Self {
        Self {
            list,
            selector,
            other_station,
            last_key: StationID::Invalid,
            amount: 0,
        }
    }

    /// `CargoCollector::SetValue`.
    fn set_value(&mut self) {
        if self.amount > 0 {
            let key = i64::from(self.last_key.base());
            if self.list.has_item(key) {
                self.list
                    .set_value(key, self.list.get_value(key) + i64::from(self.amount));
            } else {
                self.list.add_item(key, i64::from(self.amount));
            }
        }
    }

    /// `CargoCollector::Update<Tselector>`.
    fn update(&mut self, from: StationID, via: StationID, amount: u32) {
        let key = match self.selector {
            CargoSelector::CS_VIA_BY_FROM if via != self.other_station => return,
            CargoSelector::CS_VIA_BY_FROM | CargoSelector::CS_BY_FROM => from,
            CargoSelector::CS_FROM_BY_VIA if from != self.other_station => return,
            // `CS_FROM_BY_VIA` or `CS_BY_VIA`: the constructors pass no other selector.
            _ => via,
        };
        if key == self.last_key {
            self.amount = self.amount.wrapping_add(amount);
        } else {
            self.set_value();
            self.amount = amount;
            self.last_key = key;
        }
    }

    /// The loop over one `FlowStatMap` entry's shares: each cumulative share less the one before
    /// it, which a filtered or restricted share moves too.
    fn update_shares(&mut self, from: StationID, shares: &crate::cargo_flow::SharesMap) {
        let mut prev = 0_u32;
        for (&cumulative, &via) in shares {
            self.update(from, via, cumulative.wrapping_sub(prev));
            prev = cumulative;
        }
    }
}

impl Drop for CargoCollector<'_> {
    /// `CargoCollector::~CargoCollector`.
    fn drop(&mut self) {
        self.set_value();
    }
}

/// `CargoCollector::CargoCollector`'s checks and `GE()`: the goods entry of a valid station and
/// cargo.
fn get_goods_entry(
    s: &Services,
    station_id: StationID,
    cargo: CargoType,
) -> Option<*const GoodsEntry> {
    let st: *mut BaseStation = get_valid_station(s.command.shared, station_id)?;
    if !is_valid_cargo(cargo) {
        return None;
    }
    Some(base_station_base::goods(st, cargo))
}

/// `ScriptStationList_CargoWaiting::ScriptStationList_CargoWaiting` and its four subclasses':
/// create a list of stations associated with cargo waiting at a station.
#[expect(unsafe_code, reason = "borrows the live entry's packets")]
pub(crate) fn script_station_list_cargo_waiting(
    s: &Services,
    selector: CargoSelector,
    station_id: StationID,
    cargo: CargoType,
    other_station: StationID,
    list: &mut List,
) {
    enforce_selector(selector);
    let Some(ge) = get_goods_entry(s, station_id, cargo) else {
        return;
    };
    // SAFETY: Null, or the live entry's list, which nothing changes during the call.
    let Some(packets) = (unsafe { GoodsEntry::cargo(ge).as_ref() }) else {
        return;
    };

    let mut collector = CargoCollector::new(list, selector, other_station);
    let mut add_packets = |next: StationID| {
        for cp in packets.packets_for(next) {
            // SAFETY: A live packet of the live list.
            let cp: &CargoPacket = unsafe { &*cp };
            collector.update(cp.get_first_station(), next, u32::from(cp.count()));
        }
    };
    if selector == CargoSelector::CS_VIA_BY_FROM {
        add_packets(other_station);
    } else {
        for next in packets.keys() {
            add_packets(next);
        }
    }
}

/// `ScriptStationList_CargoPlanned::ScriptStationList_CargoPlanned` and its four subclasses':
/// create a list of stations associated with cargo planned to pass a station.
#[expect(unsafe_code, reason = "borrows the live entry's flows")]
pub(crate) fn script_station_list_cargo_planned(
    s: &Services,
    selector: CargoSelector,
    station_id: StationID,
    cargo: CargoType,
    other_station: StationID,
    list: &mut List,
) {
    enforce_selector(selector);
    let Some(ge) = get_goods_entry(s, station_id, cargo) else {
        return;
    };
    // SAFETY: Null, or the live entry's flows, which nothing changes during the call.
    let Some(flows) = (unsafe { GoodsEntry::flows(ge).as_ref() }) else {
        return;
    };
    collect_flows(flows, selector, other_station, list);
}

/// The planned lists' walk of the flows: the origin's own entry for `CS_FROM_BY_VIA`, and every
/// entry for the other selectors.
fn collect_flows(
    flows: &crate::cargo_flow::FlowStatMap,
    selector: CargoSelector,
    other_station: StationID,
    list: &mut List,
) {
    let mut collector = CargoCollector::new(list, selector, other_station);
    if selector == CargoSelector::CS_FROM_BY_VIA {
        if let Some(flow) = flows.find(other_station) {
            collector.update_shares(other_station, flow.get_shares());
        }
    } else {
        for (from, flow) in flows.iter() {
            collector.update_shares(from, flow.get_shares());
        }
    }
}

/// The `default: NOT_REACHED()` of the selecting constructors' `switch (selector)`.
fn enforce_selector(selector: CargoSelector) {
    match selector {
        CargoSelector::CS_BY_FROM
        | CargoSelector::CS_VIA_BY_FROM
        | CargoSelector::CS_BY_VIA
        | CargoSelector::CS_FROM_BY_VIA => {}
        _ => not_reached(),
    }
}

/// `ScriptStationList_Cargo::ScriptStationList_Cargo`: create a list of stations associated with
/// cargo in the specified way, selected and grouped by the chosen criteria.
pub(crate) fn script_station_list_cargo(
    s: &Services,
    mode: CargoMode,
    selector: CargoSelector,
    station_id: StationID,
    cargo: CargoType,
    other_station: StationID,
    list: &mut List,
) {
    match mode {
        CargoMode::CM_WAITING => {
            script_station_list_cargo_waiting(s, selector, station_id, cargo, other_station, list);
        }
        CargoMode::CM_PLANNED => {
            script_station_list_cargo_planned(s, selector, station_id, cargo, other_station, list);
        }
        _ => not_reached(),
    }
}

/// [`script_station_list`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_station_list(
    s: &Services,
    list: *mut List,
    station_type: StationType,
) {
    // SAFETY: The caller's contract.
    script_station_list(s, station_type, unsafe { &mut *list });
}

/// [`script_station_list_vehicle`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_station_list_vehicle(
    s: &Services,
    list: *mut List,
    vehicle_id: u32,
) {
    // SAFETY: The caller's contract.
    script_station_list_vehicle(s, VehicleID::from_base(vehicle_id), unsafe { &mut *list });
}

/// [`script_station_list_cargo`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_station_list_cargo(
    s: &Services,
    list: *mut List,
    mode: CargoMode,
    selector: CargoSelector,
    station_id: u16,
    cargo: u8,
    other_station: u16,
) {
    script_station_list_cargo(
        s,
        mode,
        selector,
        StationID::from_base(station_id),
        CargoType::from_base(cargo),
        StationID::from_base(other_station),
        // SAFETY: The caller's contract.
        unsafe { &mut *list },
    );
}

/// [`script_station_list_cargo_waiting`] for the native constructors.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_station_list_cargo_waiting(
    s: &Services,
    list: *mut List,
    selector: CargoSelector,
    station_id: u16,
    cargo: u8,
    other_station: u16,
) {
    script_station_list_cargo_waiting(
        s,
        selector,
        StationID::from_base(station_id),
        CargoType::from_base(cargo),
        StationID::from_base(other_station),
        // SAFETY: The caller's contract.
        unsafe { &mut *list },
    );
}

/// [`script_station_list_cargo_planned`] for the native constructors.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_station_list_cargo_planned(
    s: &Services,
    list: *mut List,
    selector: CargoSelector,
    station_id: u16,
    cargo: u8,
    other_station: u16,
) {
    script_station_list_cargo_planned(
        s,
        selector,
        StationID::from_base(station_id),
        CargoType::from_base(cargo),
        StationID::from_base(other_station),
        // SAFETY: The caller's contract.
        unsafe { &mut *list },
    );
}

#[cfg(test)]
mod tests;
