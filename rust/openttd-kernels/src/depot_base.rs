/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `depot_base.h`: base for all depots (except hangars), with `Depot::~Depot` of `depot.cpp`.
//! The depot pool's items are the [`Depot`] records themselves; no C++ shell exists, and the
//! generated declaration is C++'s `Depot`, which C++ reads in place through a view of the pool.
//!
//! Contract: every access runs with the game-state mutex held. A [`DepotRef`] is live from the
//! lookup or allocation that returns it until its deletion, and each access is one field-sized
//! load or store, or the name's assignment, that leaves no reference. A name's span expires
//! when the name is assigned or the depot deleted.
#![deny(unsafe_code)]

use crate::depot_type::DepotID;
use crate::industrytype::NativeVec;
use crate::map_func::World;
use crate::order_type::{DestinationID, OrderType};
use crate::owned_bytes;
use crate::pool::{PoolCore, PoolId, PoolRecord, RecordPool};
use crate::raw_field::{read_field, write_field};
use crate::services::{ByteSpan, Services};
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::CalendarDate;
use crate::town::DefaultName;
use crate::town_type::TownHandle;
use crate::vehicle_gui::get_window_class_for_vehicle_type;
use crate::vehiclelist::{VehicleListIdentifier, VehicleListType};
use crate::window_func::close_window_by_id;
use crate::window_type::{WindowClass, WindowNumber};
use std::ptr;

crate::abi::shared_records! {
    fn abi_record;
    /// `Depot`: a rail, road or ship depot.
    "Depot" ["depot_base"] => pub struct Depot {
        /// `PoolItem::index`: the depot's slot.
        pub index: DepotID => "DepotID",
        /// The N-1th depot for this town (consecutive number)
        pub town_cn: u16,
        /// Tile of the depot; the northern one of a ship depot.
        pub xy: TileIndex => "TileIndex",
        /// Town the depot is named after: its native shell. While a save loads it holds the
        /// reference number until pointer fixing.
        pub town: *mut TownHandle => "Town *",
        /// Custom name; empty for the default one.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Date of construction
        pub build_date: CalendarDate => "TimerGameCalendar::Date",
    }
}

impl Depot {
    /// `Depot()`: the members' defaults, in slot `index`.
    pub(crate) const fn new(index: DepotID) -> Self {
        Self {
            index,
            town_cn: 0,
            xy: TileIndex::INVALID_TILE,
            town: ptr::null_mut(),
            name: NativeVec::new(),
            build_date: CalendarDate::from_base(0),
        }
    }
}

impl PoolRecord for Depot {
    type Index = DepotID;
    const NAME: &'static str = "Depot";
    const MAX_SIZE: usize = DepotID::End.base() as usize;
    const GROWTH_STEP: usize = 64;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> DepotID {
        DepotID::from_base(index as u16)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut DepotID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

impl PoolId for DepotID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// `_depot_pool`: all our depots tucked away in a pool.
pub(crate) static DEPOT_POOL: RecordPool<Depot> = RecordPool::new();

/// `_depot_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_depot_pool() -> *mut PoolCore {
    DEPOT_POOL.core()
}

/// `new (index) Depot()`, for the old savegame loader, whose indices are below the pool's
/// limit and used once in a cleaned pool.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_depot_new(index: DepotID) -> *mut Depot {
    DEPOT_POOL
        .allocate_at(index, Depot::new)
        .expect("the old loader's index is a free slot below the pool's limit")
}

/// `delete d`, for the old savegame loader.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_depot_delete(d: *mut Depot, orders: &crate::orders::Leaves) {
    DepotRef(d).delete(orders);
}

/// `Depot::Iterate()`: every depot in ascending index order. A body may delete the depot it
/// visits.
pub(crate) fn iterate_depots() -> impl Iterator<Item = DepotRef> {
    DEPOT_POOL.iter().map(DepotRef)
}

/// A live [`Depot`], read and written in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct DepotRef(pub(crate) *mut Depot);

impl DepotRef {
    /// `new Depot(tile)`.
    pub(crate) fn allocate(shared: &Services, tile: TileIndex) -> Self {
        Self(DEPOT_POOL.allocate(shared, |index| Depot {
            xy: tile,
            build_date: crate::timer_game_common::calendar_date(),
            ..Depot::new(index)
        }))
    }

    /// `Depot::Get(index)`.
    pub(crate) fn get(index: DepotID) -> Self {
        Self(DEPOT_POOL.get(index))
    }

    /// `Depot::GetIfValid(index)`.
    pub(crate) fn get_if_valid(index: DepotID) -> Option<Self> {
        DEPOT_POOL.get_if_valid(index).map(Self)
    }

    /// `Depot::GetByTile(tile)`.
    pub(crate) fn get_by_tile(shared: &Services, tile: TileIndex) -> Self {
        Self::get(DepotID::from_base((shared.depot_index)(tile.base())))
    }

    /// `delete this`: clean up a depot, which is dead afterwards. Cleaning the pool runs none
    /// of this body.
    pub(crate) fn delete(self, orders: &crate::orders::Leaves) {
        self.destruct(orders);
        self.free();
    }

    /// `Depot::~Depot`.
    fn destruct(self, orders: &crate::orders::Leaves) {
        let shared = orders.shared();
        let world = World::new(shared);
        let xy = self.xy();
        if !world.is_depot_tile(xy)
            || DepotID::from_base((shared.depot_index)(xy.base())) != self.index()
        {
            /* It can happen there is no depot here anymore (TTO/TTD savegames) */
            return;
        }

        /* Clear the order backup. */
        crate::orders::order_backup_reset(xy, false, orders);

        /* Clear the depot from all order-lists */
        crate::orders::remove_order_from_all_vehicles(
            OrderType::OT_GOTO_DEPOT,
            DestinationID::from_base(self.index().base()),
            false,
            orders,
        );

        /* Delete the depot-window */
        close_window_by_id(
            WindowClass::WC_VEHICLE_DEPOT,
            WindowNumber::from(xy),
            true,
            0,
        );

        /* Delete the depot list */
        let vt = world.get_depot_vehicle_type(xy);
        close_window_by_id(
            get_window_class_for_vehicle_type(vt),
            VehicleListIdentifier {
                r#type: VehicleListType::VL_DEPOT_LIST,
                vtype: vt,
                company: world.owner(xy),
                index: u32::from(self.index().base()),
            }
            .to_window_number(),
            true,
            0,
        );
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live depot")]
impl DepotRef {
    /// `index`.
    pub(crate) fn index(self) -> DepotID {
        read_field!(self.0, index)
    }
    /// `town_cn`.
    pub(crate) fn town_cn(self) -> u16 {
        read_field!(self.0, town_cn)
    }
    /// `town_cn = value`.
    pub(crate) fn set_town_cn(self, value: u16) {
        write_field!(self.0, town_cn, value);
    }
    /// `xy`.
    pub(crate) fn xy(self) -> TileIndex {
        read_field!(self.0, xy)
    }
    /// `town`.
    pub(crate) fn town(self) -> *mut TownHandle {
        read_field!(self.0, town)
    }
    /// `town = value`.
    pub(crate) fn set_town(self, value: *mut TownHandle) {
        write_field!(self.0, town, value);
    }
    /// `name`, until it is assigned or the depot deleted.
    pub(crate) fn name(self) -> ByteSpan {
        // SAFETY: The live record's name; the borrow ends with the call.
        ByteSpan::of(unsafe { (*self.0).name.as_slice() })
    }
    /// `name = value`, whose bytes may be the name's own.
    pub(crate) fn set_name(self, value: ByteSpan) {
        // SAFETY: The live record's name; the command's span is readable for the call.
        unsafe { owned_bytes::assign(&raw mut (*self.0).name, value) };
    }
    /// `build_date = value`.
    pub(crate) fn set_build_date(self, value: CalendarDate) {
        write_field!(self.0, build_date, value);
    }
    /// `PoolItem::operator delete`, after the destructor's body.
    fn free(self) {
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { DEPOT_POOL.delete(self.0) };
    }
}

impl DefaultName for DepotRef {
    fn pool_size(_: &World<'_>) -> usize {
        DEPOT_POOL.pool_size()
    }
    fn get_if_valid(_: &World<'_>, index: usize) -> Option<Self> {
        Self::get_if_valid(Depot::id(index))
    }
    fn xy(self) -> TileIndex {
        self.xy()
    }
    fn town(self) -> *mut TownHandle {
        self.town()
    }
    fn set_town(self, town: *mut TownHandle) {
        self.set_town(town);
    }
    fn town_cn(self) -> u16 {
        self.town_cn()
    }
    fn set_town_cn(self, town_cn: u16) {
        self.set_town_cn(town_cn);
    }
    fn is_name_empty(self, _: &World<'_>) -> bool {
        self.name().size == 0
    }
    /// `Depot::IsOfType`: is the "type" of depot the same as the given depot, i.e. are both a
    /// rail, road or ship depots?
    fn is_of_type(self, world: &World<'_>, obj: Self) -> bool {
        world.kind(obj.xy()) == world.kind(self.xy())
    }
}

/// The production pool in a test, which holds the lock of the process-wide state.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{DEPOT_POOL, Depot, DepotRef};
    use crate::depot_type::DepotID;
    use crate::map_func::World;
    use crate::map_func::fixture::TestMap;
    use crate::pool::RecordPool;
    use crate::test_kit::leak;
    use crate::tile_type::TileIndex;
    use crate::vehicle::VehicleRef;

    /// The tested pool's depots, which are deleted when this is dropped.
    pub(crate) struct TestDepots(&'static RecordPool<Depot>);

    impl TestDepots {
        /// The production pool, which holds no depot.
        pub(crate) fn new() -> Self {
            assert_eq!(DEPOT_POOL.num_items(), 0);
            Self(&DEPOT_POOL)
        }

        /// A new depot in slot `index`, changed by `edit`.
        pub(crate) fn add_at(&self, index: u16, edit: impl FnOnce(&mut Depot)) -> DepotRef {
            DepotRef(
                self.0
                    .allocate_at(DepotID::from_base(index), |index| {
                        let mut d = Depot::new(index);
                        edit(&mut d);
                        d
                    })
                    .expect("a free slot"),
            )
        }
    }

    impl Drop for TestDepots {
        fn drop(&mut self) {
            self.0.clean();
        }
    }

    /// `GetDepotIndex`: the tile's `m2`.
    extern "C" fn depot_index(tile: u32) -> u16 {
        let shared = crate::services::Services {
            map: crate::map_func::fixture::statics(),
            ..crate::test_tables::SHARED
        };
        World::word(World::new(&shared).types.m2(TileIndex::from_base(tile)))
    }

    /// The orders table of `fixture` over the tiles of `map`, whose vehicle walk is
    /// `vehicle_next`.
    pub(crate) fn orders_over(
        map: &TestMap,
        fixture: &crate::orders::tests::Fixture,
        vehicle_next: extern "C" fn(u32) -> Option<VehicleRef>,
    ) -> &'static crate::orders::Leaves {
        let shared = leak(crate::services::Services {
            map: map.shared().map,
            movement: leak(crate::test_tables::MOVEMENT),
            depot_index,
            vehicle_next,
            ..*fixture.leaves.shared()
        });
        leak(crate::orders::Leaves {
            base: leak(crate::vehicle::VehicleServices {
                maintenance: leak(crate::vehicle::maintenance::Services {
                    shared,
                    ..crate::test_tables::MAINTENANCE
                }),
                ..*fixture.leaves.base
            }),
            ..*fixture.leaves
        })
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{TestDepots, orders_over};
    use super::{DEPOT_POOL, DepotRef};
    use crate::depot_type::DepotID;
    use crate::map_func::fixture::TestMap;
    use crate::orders::iterate_order_backups;
    use crate::tile_type::{TileIndex, TileType};
    use crate::vehicle::VehicleRef;
    use crate::vehicle_type::VehicleType;
    use crate::window_func::testing::{Effect, observe, take};
    use crate::window_type::{WindowClass, WindowNumber};
    use std::cell::RefCell;

    /// What the deletion of a depot did, in order.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Call {
        /// `RemoveOrderFromAllVehicles`' walk, with the number of order backups left.
        Vehicles(usize),
        /// A window call, with whether the depot was live.
        Window(Effect, bool),
    }

    /// The depot's slot and tile, and a second backup's tile.
    const ID: DepotID = DepotID::from_base(5);
    const TILE: TileIndex = TileIndex::from_base(1);
    const OTHER_TILE: TileIndex = TileIndex::from_base(2);

    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    }
    fn call(call: Call) {
        CALLS.with_borrow_mut(|calls| calls.push(call));
    }
    extern "C" fn vehicle_next(_: u32) -> Option<VehicleRef> {
        call(Call::Vehicles(iterate_order_backups().count()));
        None
    }

    /// `~Depot` on the depot's own tile resets the order backups of the tile, removes the
    /// orders to the depot, then closes the depot's window and its depot list, all before the
    /// slot is free. The list's window number is the original's `OWNER << 28 | VEH_ROAD << 26 |
    /// VL_DEPOT_LIST << 23 | ID`. With another depot's index on the tile or no depot there, it
    /// does none of these, and neither does cleaning the pool.
    #[test]
    fn deleting_a_depot_clears_what_refers_to_it_in_order() {
        let mut backups = crate::orders::tests::TestBackups::new();
        let fixture = crate::orders::tests::leaves();
        let depots = TestDepots::new();
        let mut map = TestMap::new(2, 2);
        // A road depot (`RoadTileType::Depot` in m5 bits 6..7) of company 7.
        map.set_tile_type(TILE, TileType::MP_ROAD);
        map.set_m5(TILE, 0x80);
        map.with_world(|w| w.types.set_m1(TILE, 7)).expect("a tile");
        let airport = crate::newgrf_airport::Services::with_shared(map.shared());
        let saved = crate::newgrf_airport::exchange(&raw const airport);
        let orders = orders_over(&map, &fixture, vehicle_next);
        take();
        observe(Some(|effect| {
            call(Call::Window(*effect, DepotRef::get_if_valid(ID).is_some()));
        }));

        let close = |cls, number| {
            Call::Window(
                Effect::CloseWindowById(cls, WindowNumber::from_base(number), true, 0),
                true,
            )
        };
        let all = vec![
            Call::Vehicles(1),
            close(WindowClass::WC_VEHICLE_DEPOT, 1),
            close(
                WindowClass::WC_ROADVEH_LIST,
                7 << 28 | 1 << 26 | 3 << 23 | 5,
            ),
        ];
        for (tile, m2, expected) in [(TILE, 5, all), (TILE, 6, vec![]), (OTHER_TILE, 5, vec![])] {
            for (id, tile) in [(1, TILE), (2, OTHER_TILE)] {
                let v = crate::orders::tests::vehicle(id, VehicleType::VEH_ROAD);
                v.set_tile(tile);
                crate::orders::order_backup_backup(v, 9, fixture.leaves);
            }
            map.set_m2(TILE, m2);
            map.set_m2(OTHER_TILE, m2);
            let d = depots.add_at(ID.base(), |d| d.xy = tile);
            d.delete(orders);
            assert_eq!(CALLS.take(), expected, "tile {tile:?}, m2 {m2}");
            assert!(DepotRef::get_if_valid(ID).is_none());
            backups.clear();
        }

        map.set_m2(TILE, 5);
        depots.add_at(ID.base(), |d| d.xy = TILE);
        DEPOT_POOL.clean();
        assert_eq!(CALLS.take(), []);
        assert!(DepotRef::get_if_valid(ID).is_none());

        observe(None);
        take();
        crate::newgrf_airport::exchange(saved);
    }
}
