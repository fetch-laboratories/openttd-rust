/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `town.h`: base of the town class. The town pool's items are the [`Town`] records themselves;
//! no C++ shell exists, and the generated declaration is C++'s `Town`, which C++ reads in place
//! through a view of the pool. Windows alone write `show_zone`.
//!
//! Contract: every access runs with the game-state mutex held. A town is live from the lookup or
//! allocation that returns it until its deletion. Services, resolvers and commands can revisit
//! it, so no reference to a record or to its vectors spans one.
#![deny(unsafe_code)]

use super::commands::CommandServices;
use super::{NUM_TAE, TownFlags};
use crate::cargo_type::CargoType;
use crate::cargotype::TownAcceptanceEffect;
use crate::company_type::{CompanyID, CompanyMask, MAX_COMPANIES};
use crate::history::fill_from_history;
use crate::history_type::{
    HISTORY_RECORDS, HistoryData, HistoryRange, LAST_MONTH, ValidHistoryMask,
};
use crate::house::NUM_HOUSE_ZONES;
use crate::industrytype::NativeVec;
use crate::map_func::World;
use crate::newgrf_storage::PersistentStorage;
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::raw_field::{read_field, record_accessors};
use crate::services::ByteSpan;
use crate::station::StationList;
use crate::string_func::str_natural_compare;
use crate::stringfilter_type::StringFilter;
use crate::strings_type::EncodedStr;
use crate::subsidy_type::PartsOfSubsidy;
use crate::tile_type::TileIndex;
use crate::town_type::{TownID, TownLayout, TransportedCargoStat};
use crate::viewport_type::TrackedViewportSign;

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
        /// Location of name sign, `update_virt_coord` updates this.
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
        /// The town's persistent storages, or their reference numbers while a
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

pool_record!(Town, TownID(u16), "Town", 64);

/// `_town_pool`: the pool of towns.
pub(crate) static TOWN_POOL: RecordPool<Town> = RecordPool::new();

/// A live town, for the windows.
#[derive(Clone, Copy, Debug)]
pub struct TownRef(pub(crate) *mut Town);

impl TownRef {
    /// `Town::Get(index)`.
    #[must_use]
    pub fn get(index: TownID) -> Self {
        Self(TOWN_POOL.get(index))
    }

    /// `Town::IsValidID(index)`, then `Town::Get(index)`, over the whole index a caller holds.
    #[must_use]
    pub fn get_if_valid(index: u32) -> Option<Self> {
        let index = TownID::from_base(u16::try_from(index).ok()?);
        TOWN_POOL.get_if_valid(index).map(Self)
    }

    /// `Town::Iterate()`, for the windows.
    pub fn iterate_all() -> impl Iterator<Item = Self> {
        TOWN_POOL.iter().map(Self)
    }

    /// `xy`: the town center tile.
    #[must_use]
    pub fn xy(self) -> TileIndex {
        xy(self.0)
    }

    /// `PoolItem::index`: the town's slot.
    #[must_use]
    pub fn index(self) -> TownID {
        index(self.0)
    }

    /// `cache.num_houses`: amount of houses.
    #[must_use]
    pub fn num_houses(self) -> u32 {
        num_houses(self.0)
    }

    /// `cache.population`: current population of people.
    #[must_use]
    pub fn population(self) -> u32 {
        population(self.0)
    }

    /// `larger_town`: if this is a larger town and should grow more quickly.
    #[must_use]
    pub fn larger_town(self) -> bool {
        larger_town(self.0)
    }

    /// `show_zone`: mark town to show the local authority zone in the viewports.
    #[must_use]
    pub fn show_zone(self) -> bool {
        show_zone(self.0)
    }

    /// Set `show_zone` on the town.
    pub fn set_show_zone(self, value: bool) {
        set_show_zone(self.0, value);
    }

    record_accessors! {
        self => self.0, cache.sign.base;
        /// `cache.sign.base.width_small`: the width of the town's sign when zoomed out (small font).
        @public get width_small: u16;
    }

    /// `ratings[company]`: rating of `company` for this town.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "field-sized load of a live town's ratings array"
    )]
    pub fn rating(self, company: CompanyID) -> i16 {
        read_field!(self.0, ratings[usize::from(company.base())])
    }

    /// `goal[effect]`: amount of cargo required for the town to grow.
    #[must_use]
    #[expect(unsafe_code, reason = "field-sized load of a live town's goal array")]
    pub fn goal(self, effect: TownAcceptanceEffect) -> u32 {
        read_field!(self.0, goal[usize::from(effect.to_underlying())])
    }

    /// `received[effect].old_act`: cargo actually transported last month for this acceptance effect.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "field-sized load of a live town's received array"
    )]
    pub fn received_old_act(self, effect: TownAcceptanceEffect) -> u16 {
        read_field!(
            self.0,
            received[usize::from(effect.to_underlying())].old_act
        )
    }

    /// `GetCargoSupplied(town, cargo)->history[LAST_MONTH]`, or `None` when not supplied.
    #[must_use]
    #[expect(unsafe_code, reason = "reads the supplied cargo slot of a live town")]
    pub fn supplied_last_month(self, cargo: CargoType) -> Option<SuppliedHistory> {
        // SAFETY: The module's contract; `self.0` is a live town and no borrow escapes.
        unsafe { super::supplied_history(self.0, cargo, LAST_MONTH) }
    }

    /// `MaxTownNoise(town)`: maximum noise level the town will tolerate.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "computes max noise from a live town's population"
    )]
    pub fn max_town_noise(self) -> u16 {
        // SAFETY: The module's contract; `self.0` is a live town.
        unsafe { super::max_town_noise(self.0) }
    }

    /// `text.GetDecodedString()`: general text with additional information, if there is any.
    #[must_use]
    #[expect(unsafe_code, reason = "borrows the live town's text")]
    pub fn decoded_text(self) -> Option<Vec<u8>> {
        // SAFETY: The module's contract; the borrow ends with formatting, which changes no text.
        let text: &[u8] = unsafe { &(*self.0).text };
        (!text.is_empty()).then(|| EncodedStr(text).get_decoded_string())
    }

    /// `StrNaturalCompare(GetTownCachedName(a), GetTownCachedName(b))`.
    #[must_use]
    #[expect(unsafe_code, reason = "borrows the caches of two live towns")]
    pub fn compare_cached_names(self, other: Self) -> i32 {
        // SAFETY: Live items of the pool. Both caches are filled before either is borrowed, and
        // the comparison changes neither.
        unsafe {
            let (a, b) = (get_cached_name(self.0), get_cached_name(other.0));
            str_natural_compare(a.bytes(), b.bytes(), false)
        }
    }

    /// Whether `string_filter` passes the town's cached name.
    #[expect(unsafe_code, reason = "borrows the cache of a live town")]
    pub fn passes_filter(self, string_filter: &mut StringFilter) -> bool {
        string_filter.reset_state();
        // SAFETY: A live item of the pool; the borrow ends with the call, which changes no name.
        string_filter.add_line(unsafe { get_cached_name(self.0).bytes() });
        string_filter.get_state()
    }

    /// The cargo of each row of `supplied`, in order. Each is copied before the visit.
    #[expect(unsafe_code, reason = "field-sized loads of the live town's rows")]
    pub fn for_each_cargo_supplied(self, mut visit: impl FnMut(CargoType)) {
        // SAFETY: A live town, whose rows are live below the length; no borrow lasts over a visit.
        for row in 0..unsafe { (*self.0).supplied.len() } {
            // SAFETY: As above.
            visit(unsafe { (&(*self.0).supplied)[row].cargo });
        }
    }

    /// `FillFromHistory` over the history of a row of `supplied`.
    #[must_use]
    #[expect(unsafe_code, reason = "borrows the history of a live row")]
    pub fn supplied_history<const N: usize>(
        self,
        row: usize,
        hr: &HistoryRange,
    ) -> [Option<SuppliedHistory>; N] {
        // SAFETY: A live row of a live town. The filling calls nothing that could change it.
        let history = unsafe { &(&(*self.0).supplied)[row].history };
        fill_from_history(Some(history), self.valid_history(), hr)
    }

    record_accessors! {
        self => self.0;
        /// `flags`: town flags.
        @public get flags: TownFlags;
        /// `noise_reached`: level of noise that all the airports are generating.
        @public get noise_reached: u16;
        /// `have_ratings`: which companies have a rating.
        @public get have_ratings: CompanyMask;
        /// Mask of valid history records.
        @private get valid_history: ValidHistoryMask;
        /// `exclusivity`: which company has exclusivity.
        @public get exclusivity: CompanyID;
        /// `exclusive_counter`: months till the exclusivity expires.
        @public get exclusive_counter: u8;
        /// `growth_rate`: town growth rate.
        @public get growth_rate: u16;
        /// `fund_buildings_months`: fund buildings program in action?
        @public get fund_buildings_months: u8;
    }
}

/// `_town_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_pool() -> *mut PoolCore {
    TOWN_POOL.core()
}

/// `Town::IsValidID(index)`, over the whole `size_t` a caller holds: no index beyond `TownID` is
/// narrowed to a live one.
pub(crate) fn is_valid_id(index: u32) -> bool {
    TownRef::get_if_valid(index).is_some()
}

/// `Town::GetByTile`: get the town of the given tile, a house or a road.
pub(crate) fn get_by_tile(world: &World<'_>, tile: TileIndex) -> *mut Town {
    TOWN_POOL.get(world.get_town_index(tile))
}

record_accessors! {
    t: Town => t;
    /// `t->show_zone`: whether the zone of the live town's local authority is shown.
    both show_zone, set_show_zone: bool;
    /// `t->index` of the live town `t`.
    get index: TownID;
    /// `t->larger_town` of the live town `t`.
    get larger_town: bool;
    /// `t->xy` of the live town `t`.
    get xy: TileIndex;
}
record_accessors! {
    t: Town => t, cache;
    /// `t->cache.num_houses` of the live town `t`.
    get num_houses: u32;
    /// `t->cache.population` of the live town `t`.
    get population: u32;
    /// `t->cache.sign` of the live town `t`.
    both sign, set_sign: TrackedViewportSign;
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
pub(crate) fn clear_all_town_cached_names() {
    for t in TOWN_POOL.iter() {
        // SAFETY: A live item, to which no reference is held.
        unsafe { (*t).cached_name.clear() };
    }
}

/// [`clear_all_town_cached_names`] for `ClearAllCachedNames`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_clear_cached_names() {
    clear_all_town_cached_names();
}

/// Towns for tests: an unpooled one, and those of the production pool.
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
    use crate::newgrf_storage::evidence_tests::fixture::TestStorages;
    use crate::news_func::testing as news;
    use crate::strings_type::SPECSTR_TOWNNAME_START;
    use crate::window_func::testing as windows;
    use crate::window_type::{WindowClass, WindowNumber};
    use std::cell::RefCell;

    /// `GetOrCreateCargoSupplied` keeps the rows sorted by cargo and returns the row it finds.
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
        // The first generator's names of two seeds (`townname::generator_tests`).
        const FIRST: &[u8] = b"Fort Wenfingburg Springs";
        const SECOND: &[u8] = b"Invenville";
        // SAFETY: The pool's live town, to which no reference is held at any call.
        let name = |t| news::bytes(unsafe { openttd_rust_town_cached_name(t) });
        let towns = TestTowns::new();
        let t = towns.add_at(17, |t| {
            t.townnametype = SPECSTR_TOWNNAME_START.base() as u16;
            t.townnameparts = u32::MAX;
            t.name = NativeVec::from_vec(b"A\0B".to_vec());
        });
        assert_eq!(name(t), b"A\0B");
        // SAFETY: As above.
        unsafe { (*t).name = NativeVec::new() };
        assert_eq!(name(t), FIRST);
        // SAFETY: As above. The cache still holds the name of the old parts.
        unsafe { (*t).townnameparts = 0 };
        assert_eq!(name(t), FIRST);
        clear_all_town_cached_names();
        assert_eq!(name(t), SECOND);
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
        let map = crate::map_func::fixture::TestMap::new(6, 6);
        let commands = crate::town::commands::fixture::deletion_commands(map.shared());
        let towns = TestTowns::new();
        let storages = TestStorages::new();
        for index in 0..3 {
            let feature = crate::newgrf::GrfSpecFeature::GSF_FAKE_TOWNS;
            let list = [8, 16].map(|grfid| storages.add(grfid, feature, u32::from(index)).as_ptr());
            towns.add_at(index, |t| {
                t.grow_counter = index;
                t.psa_list = NativeVec::from_vec(list.to_vec());
            });
        }
        windows::take();
        windows::observe(Some(|effect| {
            let directory = matches!(
                effect,
                windows::Effect::InvalidateWindowData(WindowClass::WC_TOWN_DIRECTORY, ..)
            );
            record(if directory { "PostDestructor" } else { "~Town" });
        }));
        // SAFETY: A live town, not read after.
        unsafe { delete_town(TOWN_POOL.get(TownID::from_base(1)), commands) };
        windows::observe(None);
        assert_eq!(
            LIVE.take(),
            [
                ("~Town", true),
                ("~Town", true),
                ("~Town", true),
                ("~Town", true),
                ("PostDestructor", false)
            ]
        );
        let left: Vec<_> = storages.members().iter().map(|m| (m.0, m.2)).collect();
        assert_eq!(left, [(8, 0), (16, 0), (8, 2), (16, 2)]);
        let town = WindowNumber::from_base(1);
        let inspect = WindowNumber::from_base(
            crate::newgrf_debug::get_inspect_window_number(
                crate::newgrf::GrfSpecFeature::GSF_FAKE_TOWNS,
                1,
            )
            .cast_signed(),
        );
        assert_eq!(
            windows::take(),
            [
                windows::Effect::CloseWindowById(WindowClass::WC_TOWN_VIEW, town, true, 0),
                windows::Effect::CloseWindowById(WindowClass::WC_TOWN_CARGO_GRAPH, town, true, 0),
                windows::Effect::CloseWindowById(WindowClass::WC_NEWGRF_INSPECT, inspect, true, 0),
                windows::Effect::InvalidateWindowData(
                    WindowClass::WC_LAND_INFO,
                    WindowNumber::from_base(0),
                    1,
                    false
                ),
                windows::Effect::InvalidateWindowData(
                    WindowClass::WC_TOWN_DIRECTORY,
                    WindowNumber::from_base(0),
                    0,
                    false
                ),
            ]
        );

        let tile = TileIndex::from_base(41);
        assert!(TOWN_POOL.can_allocate(1));
        let t = TOWN_POOL.allocate(|index| Town::new(index, tile));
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
