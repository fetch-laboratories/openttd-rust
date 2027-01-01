/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! A live station for the windows (`station_base.h`).
//!
//! A [`StationRef`] is a live `base_station_base.rs` record, under that module's contract. It is not
//! kept: a window holds the station's ID and looks it up in each callback.

use crate::airport::AirportBlock;
use crate::base_station_base::{self, BaseStation, Station, goods};
use crate::cargo_flow::FlowStatMap;
use crate::cargo_type::{CargoType, CargoTypes};
use crate::company_type::CompanyID;
use crate::map_func::World;
use crate::services_assert::shared;
use crate::station_base::{Airport, GoodsEntry};
use crate::station_type::{StationFacilities, StationID};
use crate::string_func::str_natural_compare;
use crate::tile_type::TileIndex;
use crate::town::record::TownRef;

/// A live station's record, as the windows take a `const Station *`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationRef(pub(crate) *mut BaseStation);

impl StationRef {
    /// `Station::Get(index)`, of a station that lives.
    #[must_use]
    pub fn get(index: StationID) -> Self {
        Self(Station::get(shared(), index))
    }

    /// `Station::GetIfValid(index)`.
    #[must_use]
    pub fn get_if_valid(index: StationID) -> Option<Self> {
        let st = Station::get_if_valid(shared(), index);
        (!st.is_null()).then_some(Self(st))
    }

    /// `Station::GetByTile(tile)`.
    #[must_use]
    pub fn get_by_tile(world: &World<'_>, tile: TileIndex) -> Option<Self> {
        let st = Station::get_by_tile(world, tile);
        (!st.is_null()).then_some(Self(st))
    }

    /// `Station::Iterate()`.
    pub fn iterate() -> impl Iterator<Item = Self> {
        Station::iterate(shared()).map(Self)
    }

    /// `st->IsInUse()`: whether it still has some facilities left.
    #[must_use]
    pub fn is_in_use(self) -> bool {
        base_station_base::is_in_use(self.0)
    }

    /// `st->rect.BeforeAddRect(tile, w, h, StationRect::ADD_TEST).Succeeded()`.
    #[must_use]
    pub fn can_add_rect(self, world: &World<'_>, tile: TileIndex, w: i32, h: i32) -> bool {
        base_station_base::before_add_rect_test(self.0, world, tile, w, h)
    }

    /// `st->index`.
    #[must_use]
    pub fn index(self) -> StationID {
        base_station_base::index(self.0)
    }

    /// `st->owner`: the owner of this station.
    #[must_use]
    pub fn owner(self) -> CompanyID {
        base_station_base::owner(self.0)
    }

    /// `st->facilities`: the facilities that this station has.
    #[must_use]
    pub fn facilities(self) -> StationFacilities {
        base_station_base::facilities(self.0)
    }

    /// `st->xy`: base tile of the station.
    #[must_use]
    pub fn xy(self) -> TileIndex {
        base_station_base::xy(self.0)
    }

    /// `st->town`: the town this station is associated with.
    #[must_use]
    pub fn town(self) -> TownRef {
        TownRef(base_station_base::town(self.0).cast_mut())
    }

    /// `st->airport.blocks.Test(AirportBlock::AirportClosed)`.
    #[must_use]
    pub fn is_airport_closed(self) -> bool {
        Airport::blocks(self.0).test(AirportBlock::AirportClosed)
    }

    /// `StrNaturalCompare(st->GetCachedName(), other->GetCachedName())`: how the names of two
    /// stations compare, less than, equal to or greater than 0.
    #[must_use]
    #[expect(unsafe_code, reason = "borrows the names of live records")]
    pub fn compare_names(self, other: Self) -> i32 {
        let (name, other) = (
            base_station_base::get_cached_name(self.0),
            base_station_base::get_cached_name(other.0),
        );
        // SAFETY: Each view lasts until the name or its cache changes. Both caches are filled, and
        // the comparison changes neither.
        unsafe { str_natural_compare(name.bytes(), other.bytes(), false) }
    }

    /// `GetAcceptanceMask(st)`: get a mask of the cargo types that the station accepts.
    #[must_use]
    #[expect(unsafe_code, reason = "a call that takes a live station")]
    pub fn acceptance_mask(self) -> CargoTypes {
        // SAFETY: The module's contract.
        unsafe { crate::station_service::acceptance_mask(self.0) }
    }

    /// `HasStationInUse(st->index, true, company)`: whether the company's vehicles have this station
    /// in their orders.
    #[must_use]
    pub fn is_in_use_by(self, company: CompanyID) -> bool {
        crate::station_cmd::has_station_in_use(self.index(), true, company)
    }
}

/// The members of `st->goods[cargo]`.
impl StationRef {
    /// `HasRating()`: does this cargo have a rating at this station?
    #[must_use]
    pub fn has_rating(self, cargo: CargoType) -> bool {
        GoodsEntry::has_rating(goods(self.0, cargo))
    }

    /// `rating`: station rating for this cargo.
    #[must_use]
    pub fn rating(self, cargo: CargoType) -> u8 {
        GoodsEntry::rating(goods(self.0, cargo))
    }

    /// `TotalCount()`: the cargo at the station, including cargo which is already reserved for
    /// loading.
    #[must_use]
    pub fn total_count(self, cargo: CargoType) -> u32 {
        GoodsEntry::total_count(goods(self.0, cargo))
    }

    /// `AvailableCount()`: the cargo still available for loading at the station.
    #[must_use]
    pub fn available_count(self, cargo: CargoType) -> u32 {
        GoodsEntry::available_count(goods(self.0, cargo))
    }

    /// `HasData()`: whether this goods entry has optional cargo packet/flow data.
    #[must_use]
    pub fn has_data(self, cargo: CargoType) -> bool {
        GoodsEntry::has_data(goods(self.0, cargo))
    }

    /// `GetData().cargo.ReservedCount()`, or 0 without data: the cargo reserved for loading.
    #[must_use]
    #[expect(unsafe_code, reason = "borrows the live list of the goods entry")]
    pub fn reserved_count(self, cargo: CargoType) -> u32 {
        // SAFETY: Null or the entry's live list; the borrow ends with the read.
        unsafe { GoodsEntry::cargo(goods(self.0, cargo)).as_ref() }
            .map_or(0, crate::cargo_storage::StationCargoList::reserved_count)
    }

    /// The supply of the cargo for each month, or 0 where the station is in no link graph.
    #[must_use]
    pub fn monthly_supply(self, cargo: CargoType) -> u32 {
        crate::station_cmd::monthly_supply(self.0, cargo)
    }

    /// Lend `GetData().flows` to `read`, or nothing without data.
    ///
    /// # Safety
    /// `read` changes no flow and no goods entry: it runs no command and enters no window, so it is
    /// arithmetic over the flows and reads of other records alone.
    #[expect(unsafe_code, reason = "borrows the live flows of the goods entry")]
    pub unsafe fn with_flows<R>(
        self,
        cargo: CargoType,
        read: impl FnOnce(Option<&FlowStatMap>) -> R,
    ) -> R {
        // SAFETY: Null or the entry's live map, which `read` does not change.
        read(unsafe { GoodsEntry::flows(goods(self.0, cargo)).as_ref() })
    }

    /// Visit each packet of `GetData().cargo.Packets()` in order: the next hop it waits for, its
    /// `GetFirstStation()` and its `Count()`.
    ///
    /// # Safety
    /// `visit` changes no packet and no goods entry, as for [`Self::with_flows`].
    #[expect(unsafe_code, reason = "borrows the live list and its packets")]
    pub unsafe fn for_each_packet(
        self,
        cargo: CargoType,
        mut visit: impl FnMut(StationID, StationID, u16),
    ) {
        // SAFETY: Null or the entry's live list, which `visit` does not change.
        let Some(list) = (unsafe { GoodsEntry::cargo(goods(self.0, cargo)).as_ref() }) else {
            return;
        };
        for next in list.keys() {
            for cp in list.packets_for(next) {
                // SAFETY: A live packet of the list.
                let cp = unsafe { &*cp };
                visit(next, cp.get_first_station(), cp.count());
            }
        }
    }
}
