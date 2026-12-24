/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `town.h`: base of the town class. The town pool's items are the [`Town`] records themselves;
//! no C++ shell exists, and the generated declaration is C++'s `Town`, which C++ reads in place
//! through a view of the pool. C++'s drawing (phase 5) alone writes `cache.sign`, and its windows
//! alone write `show_zone`.
//!
//! Contract: every access runs with the game-state mutex held. A town is live from the lookup or
//! allocation that returns it until its deletion. Services, resolvers and commands can revisit
//! it, so no reference to a record or to its vectors spans one.
#![deny(unsafe_code)]

use super::commands::CommandServices;
use super::{NUM_TAE, TownFlags};
use crate::cargo_type::CargoType;
use crate::company_type::{CompanyID, CompanyMask, MAX_COMPANIES};
use crate::history_type::{HISTORY_RECORDS, HistoryData, ValidHistoryMask};
use crate::house::NUM_HOUSE_ZONES;
use crate::industrytype::NativeVec;
use crate::map_func::World;
use crate::newgrf_storage::PersistentStorage;
use crate::pool::{PoolCore, PoolId, PoolRecord, RecordPool};
use crate::services::ByteSpan;
use crate::station::StationList;
use crate::subsidy_type::PartsOfSubsidy;
use crate::tile_type::TileIndex;
use crate::town_type::{TownID, TownLayout, TransportedCargoStat};
use crate::viewport_type::TrackedViewportSign;
use std::ptr;

crate::abi::shared_records! {
    fn abi_record;
    /// `Town::SuppliedHistory`.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    "TownSuppliedHistory" ["town_history"] => pub struct SuppliedHistory {
        /// Total produced
        pub production: u32,
        /// Total transported
        pub transported: u32,
    }
    /// `Town::SuppliedCargo`.
    #[derive(Clone)]
    "TownSuppliedCargo" ["town"] => pub struct SuppliedCargo {
        /// Cargo type
        pub cargo: CargoType,
        /// History of cargo produced and transported for this month and the months before
        pub history: HistoryData<SuppliedHistory> => "HistoryData<TownSuppliedHistory>",
    }
    /// `BuildingCounts<uint16_t>`: the number of each type of building.
    "BuildingCounts" ["town"] => pub struct BuildingCounts {
        /// By house ID.
        pub id_count: NativeVec<u16> => "RustVector<uint16_t>",
        /// By house class.
        pub class_count: NativeVec<u16> => "RustVector<uint16_t>",
    }
    /// `TownCache`: data structure with cached data of towns.
    "TownCache" ["town"] => pub struct TownCache {
        /// Amount of houses
        pub num_houses: u32,
        /// Current population of people
        pub population: u32,
        /// Location of name sign, `UpdateVirtCoord` updates this. Only C++ writes it.
        pub sign: TrackedViewportSign => "TrackedViewportSign",
        /// Is this town a source/destination of a subsidy?
        pub part_of_subsidy: PartsOfSubsidy => "PartsOfSubsidy",
        /// `UpdateTownRadius` updates this given the house count.
        pub squared_town_zone_radius: [u32; NUM_HOUSE_ZONES as usize] => "std::array<uint32_t, NUM_HOUSE_ZONES>",
        /// The number of each type of building in the town
        pub building_counts: BuildingCounts,
    }
    /// `Town`: town data structure.
    #[expect(clippy::struct_field_names, reason = "`larger_town`, the original's member (town.h)")]
    "Town" ["town"] => pub struct Town {
        /// `PoolItem::index`: the town's slot.
        pub index: TownID => "TownID",
        /// town center tile
        pub xy: TileIndex => "TileIndex",
        /// Container for all cacheable data.
        pub cache: TownCache,
        /// Town name
        pub townnamegrfid: u32,
        pub townnametype: u16,
        pub townnameparts: u32,
        /// Custom town name. If empty, the town was not renamed and uses the generated name.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// NOSAVE: Cache of the resolved name of the town, if not using a custom town name
        pub cached_name: NativeVec<u8> => "RustVector<uint8_t>",
        /// See `TownFlags`; every loaded bit is kept.
        pub flags: TownFlags => "TownFlags",
        /// level of noise that all the airports are generating
        pub noise_reached: u16,
        /// which companies have a statue?
        pub statues: CompanyMask => "CompanyMask",
        /// which companies have a rating
        pub have_ratings: CompanyMask => "CompanyMask",
        /// how many months companies aren't wanted by towns (bribe)
        pub unwanted: [u8; MAX_COMPANIES as usize] => "TypedIndexContainer<std::array<uint8_t, MAX_COMPANIES>, CompanyID>",
        /// which company has exclusivity
        pub exclusivity: CompanyID => "CompanyID",
        /// months till the exclusivity expires
        pub exclusive_counter: u8,
        /// ratings of each company for this town
        pub ratings: [i16; MAX_COMPANIES as usize] => "TypedIndexContainer<std::array<int16_t, MAX_COMPANIES>, CompanyID>",
        /// Cargo statistics about supplied cargo, sorted by cargo.
        pub supplied: NativeVec<SuppliedCargo> => "RustVector<TownSuppliedCargo>",
        /// Cargo statistics about received cargotypes.
        pub received: [TransportedCargoStat; NUM_TAE] => "std::array<TransportedCargoStat<uint16_t>, NUM_TAE>",
        /// Amount of cargo required for the town to grow.
        pub goal: [u32; NUM_TAE] => "std::array<uint32_t, NUM_TAE>",
        /// Mask of valid history records.
        pub valid_history: ValidHistoryMask,
        /// General text with additional information.
        pub text: NativeVec<u8> => "RustEncodedText",
        /// NOSAVE: List of nearby stations.
        pub stations_near: StationList => "OpenTTDStationList",
        /// time until we rebuild a house
        pub time_until_rebuild: u16,
        /// counter to count when to grow, value is smaller than or equal to `growth_rate`
        pub grow_counter: u16,
        /// town growth rate
        pub growth_rate: u16,
        /// fund buildings program in action?
        pub fund_buildings_months: u8,
        /// fund road reconstruction in action?
        pub road_build_months: u8,
        /// if this is a larger town and should grow more quickly
        pub larger_town: bool,
        /// town specific road layout
        pub layout: TownLayout => "TownLayout",
        /// NOSAVE: mark town to show the local authority zone in the viewports. Only the windows
        /// write it.
        pub show_zone: bool,
        /// The town's persistent storages: C++ pool items, or their reference numbers while a
        /// save loads, until pointer fixing.
        pub psa_list: NativeVec<*mut PersistentStorage> => "RustVector<PersistentStorage *>",
    }
}

impl SuppliedCargo {
    /// `SuppliedCargo(cargo)`.
    pub(crate) const fn new(cargo: CargoType) -> Self {
        Self {
            cargo,
            history: [SuppliedHistory {
                production: 0,
                transported: 0,
            }; HISTORY_RECORDS],
        }
    }
}

impl Town {
    /// `Town(tile)`: the members' defaults, in slot `index`, at `tile`.
    pub(crate) const fn new(index: TownID, tile: TileIndex) -> Self {
        Self {
            index,
            xy: tile,
            cache: TownCache {
                num_houses: 0,
                population: 0,
                sign: TrackedViewportSign::new(),
                part_of_subsidy: PartsOfSubsidy::EMPTY,
                squared_town_zone_radius: [0; NUM_HOUSE_ZONES as usize],
                building_counts: BuildingCounts {
                    id_count: NativeVec::new(),
                    class_count: NativeVec::new(),
                },
            },
            townnamegrfid: 0,
            townnametype: 0,
            townnameparts: 0,
            name: NativeVec::new(),
            cached_name: NativeVec::new(),
            flags: TownFlags::EMPTY,
            noise_reached: 0,
            statues: CompanyMask::EMPTY,
            have_ratings: CompanyMask::EMPTY,
            unwanted: [0; MAX_COMPANIES as usize],
            exclusivity: CompanyID::Invalid,
            exclusive_counter: 0,
            ratings: [0; MAX_COMPANIES as usize],
            supplied: NativeVec::new(),
            received: [TransportedCargoStat {
                old_max: 0,
                new_max: 0,
                old_act: 0,
                new_act: 0,
            }; NUM_TAE],
            goal: [0; NUM_TAE],
            valid_history: 0,
            text: NativeVec::new(),
            stations_near: StationList::new(),
            time_until_rebuild: 0,
            grow_counter: 0,
            growth_rate: 0,
            fund_buildings_months: 0,
            road_build_months: 0,
            larger_town: false,
            layout: TownLayout::TL_BEGIN,
            show_zone: false,
            psa_list: NativeVec::new(),
        }
    }
}

impl PoolRecord for Town {
    type Index = TownID;
    const NAME: &'static str = "Town";
    const MAX_SIZE: usize = TownID::End.base() as usize;
    const GROWTH_STEP: usize = 64;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> TownID {
        TownID::from_base(index as u16)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut TownID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

impl PoolId for TownID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// `_town_pool`: the pool of towns.
pub(crate) static TOWN_POOL: RecordPool<Town> = RecordPool::new();

/// `_town_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_pool() -> *mut PoolCore {
    TOWN_POOL.core()
}

/// `Town::IsValidID(index)`, over the whole `size_t` a caller holds: no index beyond `TownID` is
/// narrowed to a live one.
pub(crate) fn is_valid_id(index: u32) -> bool {
    u16::try_from(index)
        .is_ok_and(|index| TOWN_POOL.get_if_valid(TownID::from_base(index)).is_some())
}

/// `Town::GetByTile`: get the town of the given tile, a house or a road.
pub(crate) fn get_by_tile(world: &World<'_>, tile: TileIndex) -> *mut Town {
    TOWN_POOL.get(TownID::from_base((world.shared.town_index)(tile.base())))
}

/// `t->index` of the live town `t`.
#[expect(unsafe_code, reason = "one field-sized load of the live town")]
pub(crate) fn index(t: *const Town) -> TownID {
    // SAFETY: The module's contract.
    unsafe { (*t).index }
}

/// `delete t`: `~Town`, then the slot is freed, then `Town::PostDestructor`. The slot stays
/// published through the destructor's body.
///
/// # Safety
/// `t` is a live item of the pool, not read after, and no reference to it is held; the command
/// tables are live.
#[expect(unsafe_code, reason = "destroys a pool item")]
pub(crate) unsafe fn delete_town(t: *mut Town, s: &CommandServices) {
    // SAFETY: The caller's contract.
    unsafe {
        super::commands::town_destruct(s, t);
        TOWN_POOL.delete(t);
        super::commands::town_post_destructor(s);
    }
}

/// `delete town`, for the old savegame loader.
///
/// # Safety
/// As [`delete_town`].
#[expect(unsafe_code, reason = "an export that destroys a pool item")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_delete(t: *mut Town, s: &CommandServices) {
    // SAFETY: The caller's contract.
    unsafe { delete_town(t, s) };
}

/// `new (TownID(index)) Town()`, for `CITY` and the old savegame loader, or null where the pool
/// refuses the index, whose corrupt-save error the caller raises.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_new_at(index: u16) -> *mut Town {
    TOWN_POOL
        .allocate_at(TownID::from_base(index), |index| {
            Town::new(index, TileIndex::INVALID_TILE)
        })
        .unwrap_or(ptr::null_mut())
}

/// `t->supplied.emplace_back(cargo)`, for `CITY`.
///
/// # Safety
/// `t` is live, with no view of its supplied cargo.
#[expect(unsafe_code, reason = "an export that grows the live record's vector")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_supplied_emplace_back(
    t: *mut Town,
    cargo: u8,
) -> *mut SuppliedCargo {
    // SAFETY: The caller's contract; the borrow ends with the call.
    let supplied = unsafe { &mut (*t).supplied };
    supplied.push(SuppliedCargo::new(CargoType::from_base(cargo)));
    supplied.as_mut_ptr().wrapping_add(supplied.len() - 1)
}

/// `t->psa_list = list`, for `CITY`.
///
/// # Safety
/// `t` is live, with no view of its list, and `list` is readable for `count` elements.
#[expect(
    unsafe_code,
    reason = "an export that copies the caller's list into the live record"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_psa_list_assign(
    t: *mut Town,
    list: *const *mut PersistentStorage,
    count: usize,
) {
    // SAFETY: The caller's contract.
    unsafe { NativeVec::assign(&raw mut (*t).psa_list, list, count) };
}

/// `Town::GetCachedName`: the custom name when the town has one, else its generated name, which
/// is resolved and cached while the cache is empty. The view lasts until the town's name or its
/// cache changes.
///
/// # Safety
/// `t` is a live item of the pool.
#[expect(unsafe_code, reason = "reads and fills the live record's cache")]
pub(crate) unsafe fn get_cached_name(t: *mut Town) -> ByteSpan {
    // SAFETY: The caller's contract; each view is of the record's own bytes, and every borrow
    // ends before the fill.
    unsafe {
        if !(*t).name.is_empty() {
            return ByteSpan::of(&(*t).name);
        }
        if (*t).cached_name.is_empty() {
            fill_cached_name(t);
        }
        ByteSpan::of(&(*t).cached_name)
    }
}

/// [`get_cached_name`], for C++.
///
/// # Safety
/// As [`get_cached_name`].
#[expect(unsafe_code, reason = "an export over the live record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_cached_name(t: *mut Town) -> ByteSpan {
    // SAFETY: The caller's contract.
    unsafe { get_cached_name(t) }
}

/// `Town::FillCachedName`.
///
/// # Safety
/// `t` is a live item of the pool, to which no reference is held.
#[expect(unsafe_code, reason = "reads and writes the live record")]
unsafe fn fill_cached_name(t: *mut Town) {
    // SAFETY: The caller's contract; no borrow of the record spans the generator.
    unsafe {
        let name = super::names::get_town_name_of(t);
        (*t).cached_name = NativeVec::from_vec(name);
    }
}

/// `ClearAllTownCachedNames`: clear the `cached_name` of all towns.
#[expect(unsafe_code, reason = "writes the live records")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_clear_cached_names() {
    for t in TOWN_POOL.iter() {
        // SAFETY: A live item, to which no reference is held.
        unsafe { (*t).cached_name.clear() };
    }
}

/// Towns for tests: an unpooled one, and those of the production pool, whose user holds the lock
/// of the process-wide state.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{TOWN_POOL, Town};
    use crate::pool::RecordPool;
    use crate::tile_type::TileIndex;
    use crate::town_type::TownID;

    /// An unpooled default town with this index.
    pub(crate) fn town(index: TownID) -> Town {
        Town::new(index, TileIndex::INVALID_TILE)
    }

    impl Default for Town {
        fn default() -> Self {
            town(TownID::from_base(0))
        }
    }

    /// The production pool's towns, which are cleaned when this is dropped.
    pub(crate) struct TestTowns(&'static RecordPool<Town>);

    impl TestTowns {
        /// The production pool, which holds no town.
        pub(crate) fn new() -> Self {
            assert_eq!(TOWN_POOL.num_items(), 0);
            Self(&TOWN_POOL)
        }

        /// A new town in slot `index`, changed by `edit`.
        pub(crate) fn add_at(&self, index: u16, edit: impl FnOnce(&mut Town)) -> *mut Town {
            self.0
                .allocate_at(TownID::from_base(index), |index| {
                    let mut t = town(index);
                    edit(&mut t);
                    t
                })
                .unwrap()
        }
    }

    impl Drop for TestTowns {
        fn drop(&mut self) {
            self.0.clean();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::TestTowns;
    use super::*;
    use crate::news_func::testing as news;
    use crate::strings_type::SPECSTR_TOWNNAME_START;
    use crate::window_func::testing as windows;
    use crate::window_type::{WindowClass, WindowNumber};
    use std::cell::RefCell;

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `GetOrCreateCargoSupplied` keeps the rows sorted by cargo and returns the row it finds,
    /// and `CITY`'s `emplace_back` appends.
    #[test]
    #[expect(unsafe_code, reason = "reads and writes the test's own town")]
    fn supplied_cargo_stays_sorted_and_is_found_or_absent() {
        let cargo = CargoType::from_base;
        let mut town = fixture::town(TownID::from_base(17));
        let t = &raw mut town;
        // SAFETY: The test's own town, to which no reference is held at any call.
        unsafe {
            (*crate::town::supplied_entry(t, cargo(5))).history[0].production = 123;
            (*crate::town::supplied_entry(t, cargo(2))).history[1].transported = 77;
            let rows: Vec<_> = (*t)
                .supplied
                .iter()
                .map(|s| (s.cargo, s.history[0].production, s.history[1].transported))
                .collect();
            assert_eq!(rows, [(cargo(2), 0, 77), (cargo(5), 123, 0)]);
            let found = crate::town::supplied_entry(t, cargo(5));
            assert_eq!((*found).history[0].production, 123);
            assert_eq!((*t).supplied.len(), 2);
            assert_eq!(crate::town::find_supplied(t, cargo(2)), 0);
            assert_eq!(crate::town::find_supplied(t, cargo(3)), 2);
            let last = openttd_rust_town_supplied_emplace_back(t, 0);
            assert_eq!((*last).cargo, cargo(0));
            assert_eq!((&(*t).supplied)[2].cargo, cargo(0));
        }
    }

    /// A custom name wins over the generated one and formats nothing. Without one, the first
    /// read generates the name, the second reads the cache, and clearing the caches makes the
    /// next read generate again.
    #[test]
    #[expect(unsafe_code, reason = "reads and renames the pool's town")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the uint16_t town name type (townname.cpp)"
    )]
    fn a_custom_name_wins_and_a_generated_name_is_cached_until_cleared() {
        let _lock = lock();
        news::take();
        let id = SPECSTR_TOWNNAME_START.base();
        // SAFETY: The pool's live town, to which no reference is held at any call.
        let name = |t| news::bytes(unsafe { openttd_rust_town_cached_name(t) });
        let towns = TestTowns::new();
        let t = towns.add_at(17, |t| {
            t.townnametype = id as u16;
            t.townnameparts = 0x8000_0001;
            t.name = NativeVec::from_vec(b"A\0B".to_vec());
        });
        assert_eq!((name(t), news::take()), (b"A\0B".to_vec(), vec![]));
        // SAFETY: As above.
        unsafe { (*t).name = NativeVec::new() };
        let generated = news::formatted(id, &[0x8000_0001]);
        let formatting = vec![news::Effect::GetString(id, vec![0x8000_0001])];
        assert_eq!(name(t), generated);
        assert_eq!(news::take(), formatting);
        assert_eq!((name(t), news::take()), (generated.clone(), vec![]));
        openttd_rust_town_clear_cached_names();
        assert_eq!(name(t), generated);
        assert_eq!(news::take(), formatting);
    }

    /// `~Town` runs while its slot is live and deletes the town's storages, and `PostDestructor` once it is free. The next town
    /// takes the lowest free slot with the members' defaults. Cleaning the pool runs neither.
    #[test]
    #[expect(unsafe_code, reason = "deletes and reads the pool's towns")]
    fn deletion_frees_the_slot_before_the_post_destructor_and_cleaning_runs_neither() {
        thread_local! {
            /// Each call, and whether town 1 is in the pool then.
            static LIVE: RefCell<Vec<(&'static str, bool)>> = const { RefCell::new(Vec::new()) };
        }
        fn record(call: &'static str) {
            LIVE.with_borrow_mut(|l| l.push((call, is_valid_id(1))));
        }
        extern "C" fn directory_rebuild() {
            record("PostDestructor");
        }
        extern "C" fn delete_storage(psa: *mut PersistentStorage) {
            record(if psa.addr() == 8 {
                "delete 8"
            } else {
                "delete 16"
            });
        }
        let _lock = lock();
        let map = crate::map_func::fixture::TestMap::new(6, 6);
        let commands = crate::town::commands::fixture::deletion_commands(
            map.shared(),
            directory_rebuild,
            delete_storage,
        );
        let towns = TestTowns::new();
        for index in 0..3 {
            towns.add_at(index, |t| {
                t.grow_counter = index;
                t.psa_list = NativeVec::from_vec([8, 16].map(ptr::without_provenance_mut).to_vec());
            });
        }
        windows::take();
        windows::observe(Some(|_| record("~Town")));
        // SAFETY: A live town, not read after.
        unsafe { delete_town(TOWN_POOL.get(TownID::from_base(1)), commands) };
        windows::observe(None);
        assert_eq!(
            LIVE.take(),
            [
                ("~Town", true),
                ("~Town", true),
                ("delete 8", true),
                ("delete 16", true),
                ("~Town", true),
                ("PostDestructor", false)
            ]
        );
        let town = WindowNumber::from_base(1);
        assert_eq!(
            windows::take(),
            [
                windows::Effect::CloseWindowById(WindowClass::WC_TOWN_VIEW, town, true, 0),
                windows::Effect::CloseWindowById(WindowClass::WC_TOWN_CARGO_GRAPH, town, true, 0),
                windows::Effect::DeleteNewGRFInspectWindow(
                    crate::newgrf::GrfSpecFeature::GSF_FAKE_TOWNS,
                    1
                ),
            ]
        );

        let tile = TileIndex::from_base(41);
        assert!(TOWN_POOL.can_allocate(1));
        let t = TOWN_POOL.allocate(map.shared(), |index| Town::new(index, tile));
        // SAFETY: The new town, which nothing changes for the borrow.
        let t = unsafe { &*t };
        assert_eq!((t.index.base(), t.xy, t.grow_counter), (1, tile, 0));
        assert_eq!(
            (t.exclusivity, t.flags),
            (CompanyID::Invalid, TownFlags::EMPTY)
        );
        assert_eq!(
            (t.supplied.len(), t.psa_list.len(), t.ratings),
            (0, 0, [0; 15])
        );

        drop(towns);
        assert_eq!(TOWN_POOL.num_items(), 0);
        assert_eq!((windows::take(), LIVE.take()), (vec![], vec![]));
    }
}
