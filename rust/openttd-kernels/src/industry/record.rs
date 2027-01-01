/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `industry.h`: base of all industries. The industry pool's items are the [`Industry`] records
//! themselves; no C++ shell exists, and the generated declaration is C++'s `Industry`, which C++
//! reads in place through a view of the pool. The registry of each type's industries is the
//! builder's (`industry.rs`).
//!
//! Contract: every access runs with the game-state mutex held. An industry is live from the
//! lookup or allocation that returns it until its deletion. Services, resolvers and commands can
//! revisit it, so no reference to a record or to its vectors spans one.
#![deny(unsafe_code)]

use super::{IndustryControlFlags, IndustryDirectoryInvalidateWindowData, Services};
use crate::base_station_base::BaseStation;
use crate::cargo_type::CargoType;
use crate::company_type::Owner;
use crate::gfx_type::Colours;
use crate::history::fill_from_history;
use crate::history_type::{
    HISTORY_RECORDS, HistoryData, HistoryRange, LAST_MONTH, ValidHistoryMask,
};
use crate::industry_type::{IndustryID, IndustryType};
use crate::industrytype::NativeVec;
use crate::map_func::{TileTypeAccess, World};
use crate::newgrf_storage::PersistentStorage;
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::raw_field::{read_field, record_accessors};
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, shared};
use crate::station::StationList;
use crate::string_func::str_natural_compare;
use crate::stringfilter_type::StringFilter;
use crate::strings_type::EncodedStr;
use crate::strings_type::StringParameterData::Integer;
use crate::subsidy_type::PartsOfSubsidy;
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::timer_game_calendar::CalendarDate;
use crate::timer_game_economy::{EconomyDate, EconomyYear};
use crate::town::Town;
use crate::window_func::{invalidate_window_data, set_window_dirty};
use crate::window_type::{WindowClass, WindowNumber};
use std::ptr;

crate::abi::shared_records! {
    fn abi_record;
    /// `Industry::ProducedHistory`.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    "IndustryProducedHistory" ["industry_history"] => pub struct ProducedHistory {
        /// Total produced
        pub production: u16,
        /// Total transported
        pub transported: u16,
    }
    /// `Industry::AcceptedHistory`.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    "IndustryAcceptedHistory" ["industry_history"] => pub struct AcceptedHistory {
        /// Total accepted.
        pub accepted: u16,
        /// Average waiting.
        pub waiting: u16,
    }
    /// `Industry::ProducedCargo`.
    #[derive(Clone)]
    "IndustryProducedCargo" ["industry"] => pub struct ProducedCargo {
        /// Cargo type
        pub cargo: CargoType,
        /// Amount of cargo produced
        pub waiting: u16,
        /// Production rate
        pub rate: u8,
        /// History of cargo produced and transported for this month and 24 previous months
        pub history: HistoryData<ProducedHistory> => "HistoryData<IndustryProducedHistory>",
    }
    /// `Industry::AcceptedCargo`.
    "IndustryAcceptedCargo" ["industry"] => pub struct AcceptedCargo {
        /// Cargo type
        pub cargo: CargoType,
        /// Amount of cargo waiting to processed
        pub waiting: u16,
        /// Accumulated waiting total over the last month, used to calculate average.
        pub accumulated_waiting: u32,
        /// Last day cargo was accepted by this industry
        pub last_accepted: EconomyDate => "TimerGameEconomy::Date",
        /// History of accepted and waiting cargo: null until its first use, then the slot's own
        /// allocation, which keeps its address while the slots move.
        pub history: *mut HistoryData<AcceptedHistory> => "HistoryData<IndustryAcceptedHistory> *",
    }
    /// `Industry`: defines the internal data of a functional industry.
    "Industry" ["industry"] => pub struct Industry {
        /// `PoolItem::index`: the industry's slot, or `IndustryID::Invalid` of the unpooled
        /// industry a construction check resolves.
        pub index: IndustryID => "IndustryID",
        /// Location of the industry
        pub location: TileArea => "TileArea",
        /// Nearest town. While a save loads it holds the reference number
        /// until pointer fixing.
        pub town: *mut Town => "Town *",
        /// Associated neutral station, or the reference number as `town`.
        pub neutral_station: *mut BaseStation => "OpenTTDBaseStation *",
        /// Mask of valid history records.
        pub valid_history: ValidHistoryMask,
        /// produced cargo slots
        pub produced: NativeVec<ProducedCargo> => "RustVector<IndustryProducedCargo>",
        /// accepted cargo slots
        pub accepted: NativeVec<AcceptedCargo> => "RustVector<IndustryAcceptedCargo>",
        /// general production level
        pub prod_level: u8,
        /// used for animation and/or production (if available cargo)
        pub counter: u16,
        /// type of industry.
        pub r#type: IndustryType,
        /// owner of the industry.  Which SHOULD always be (imho) `OWNER_NONE`
        pub owner: Owner => "Owner",
        /// randomized colour of the industry, for display purpose
        pub random_colour: Colours => "Colours",
        /// last economy year of production
        pub last_prod_year: EconomyYear => "TimerGameEconomy::Year",
        /// flag that indicate this has been the closest industry chosen for cargo delivery by a
        /// station. see `DeliverGoodsToIndustry`
        pub was_cargo_delivered: u8,
        /// flags overriding standard behaviours
        pub ctlflags: IndustryControlFlags => "IndustryControlFlags",
        /// NOSAVE: is this industry a source/destination of a subsidy?
        pub part_of_subsidy: PartsOfSubsidy => "PartsOfSubsidy",
        /// NOSAVE: List of nearby stations.
        pub stations_near: StationList => "OpenTTDStationList",
        /// NOSAVE: Cache of the resolved name of the industry
        pub cached_name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Founder of the industry
        pub founder: Owner => "Owner",
        /// Date of the construction of the industry
        pub construction_date: CalendarDate => "TimerGameCalendar::Date",
        /// Way the industry was constructed (@see `IndustryConstructionType`)
        pub construction_type: u8,
        /// Which tile layout was used when creating the industry
        pub selected_layout: u8,
        /// Which company has exclusive rights to deliver cargo (`INVALID_OWNER` = anyone)
        pub exclusive_supplier: Owner => "Owner",
        /// Which company has exclusive rights to take cargo (`INVALID_OWNER` = anyone)
        pub exclusive_consumer: Owner => "Owner",
        /// General text with additional information.
        pub text: NativeVec<u8> => "RustEncodedText",
        /// Random value used for randomisation of all kinds of things
        pub random: u16,
        /// Persistent storage for `NewGRF` industries: its record, or the reference
        /// number as `town`.
        pub psa: *mut PersistentStorage => "PersistentStorage *",
    }
}

impl ProducedCargo {
    /// `ProducedCargo{cargo, 0, 0, {}}`.
    pub(crate) const fn new(cargo: CargoType) -> Self {
        Self {
            cargo,
            waiting: 0,
            rate: 0,
            history: [ProducedHistory {
                production: 0,
                transported: 0,
            }; HISTORY_RECORDS],
        }
    }
}

impl AcceptedCargo {
    /// `AcceptedCargo{cargo, 0, 0, {}, {}}`.
    pub(crate) const fn new(cargo: CargoType) -> Self {
        Self {
            cargo,
            waiting: 0,
            accumulated_waiting: 0,
            last_accepted: EconomyDate::from_base(0),
            history: ptr::null_mut(),
        }
    }

    /// `AcceptedCargo::GetOrCreateHistory`: get history data, creating it if necessary.
    pub(crate) fn get_or_create_history(&mut self) -> *mut HistoryData<AcceptedHistory> {
        if self.history.is_null() {
            self.history = Box::into_raw(Box::new([AcceptedHistory::default(); HISTORY_RECORDS]));
        }
        self.history
    }
}

impl Drop for AcceptedCargo {
    #[expect(unsafe_code, reason = "frees the slot's own history")]
    fn drop(&mut self) {
        if !self.history.is_null() {
            // SAFETY: `get_or_create_history` made the slot's one allocation, and C++ copies no
            // slot.
            drop(unsafe { Box::from_raw(self.history) });
        }
    }
}

impl Industry {
    /// `Industry(tile)`: the members' defaults, in slot `index`, at `tile`.
    pub(crate) const fn new(index: IndustryID, tile: TileIndex) -> Self {
        Self {
            index,
            location: TileArea { tile, w: 0, h: 0 },
            town: ptr::null_mut(),
            neutral_station: ptr::null_mut(),
            valid_history: 0,
            produced: NativeVec::new(),
            accepted: NativeVec::new(),
            prod_level: 0,
            counter: 0,
            r#type: IndustryType::from_base(0),
            owner: Owner::INVALID_OWNER,
            random_colour: Colours::COLOUR_BEGIN,
            last_prod_year: EconomyYear::from_base(0),
            was_cargo_delivered: 0,
            ctlflags: IndustryControlFlags::EMPTY,
            part_of_subsidy: PartsOfSubsidy::EMPTY,
            stations_near: StationList::new(),
            cached_name: NativeVec::new(),
            founder: Owner::INVALID_OWNER,
            construction_date: CalendarDate::from_base(0),
            construction_type: 0,
            selected_layout: 0,
            exclusive_supplier: Owner::INVALID_OWNER,
            exclusive_consumer: Owner::INVALID_OWNER,
            text: NativeVec::new(),
            random: 0,
            psa: ptr::null_mut(),
        }
    }
}

pool_record!(Industry, IndustryID(u16), "Industry", 64);

/// `_industry_pool`: the pool of industries.
pub(crate) static INDUSTRY_POOL: RecordPool<Industry> = RecordPool::new();

/// `_industry_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_pool() -> *mut PoolCore {
    INDUSTRY_POOL.core()
}

/// `Industry::IsValidID(index)`, over the whole `size_t` a caller holds: no index beyond
/// `IndustryID` is narrowed to a live one.
pub(crate) fn is_valid_id(index: u32) -> bool {
    IndustryRef::get_if_valid(index).is_some()
}

/// `Industry::GetByTile`: get the industry of the given tile, which is an industry tile.
/// `GetIndustryIndex` holds the one tile-type assertion, which a reporting reader reports.
pub(crate) fn get_by_tile(m: &TileTypeAccess, tile: TileIndex) -> *mut Industry {
    INDUSTRY_POOL.get(
        m.with_native_assert(|m| crate::industry_map::get_industry_index(m, tile))
            .expect("live map scalar"),
    )
}

/// `delete i`: `~Industry`, then the slot is freed, then `Industry::PostDestructor`. The slot
/// stays published through the destructor's body.
///
/// # Safety
/// `i` is a live item of the pool, not read after, and no reference to it or to the registry
/// is held.
#[expect(unsafe_code, reason = "destroys a pool item")]
pub(crate) unsafe fn delete_industry(i: *mut Industry, s: &Services) {
    // SAFETY: The caller's contract.
    unsafe {
        super::lifecycle::industry_destruct(i, s);
        INDUSTRY_POOL.delete(i);
    }
    post_destructor();
}

/// `Industry::PostDestructor`: invalidating some stuff after removing item from the pool.
fn post_destructor() {
    invalidate_window_data(
        WindowClass::WC_INDUSTRY_DIRECTORY,
        WindowNumber::from_base(0),
        i32::from(IndustryDirectoryInvalidateWindowData::IDIWD_FORCE_REBUILD.to_underlying()),
        false,
    );
    set_window_dirty(WindowClass::WC_BUILD_INDUSTRY, WindowNumber::from_base(0));
}

/// The industry table the animated-tile table holds for the process.
#[expect(unsafe_code, reason = "a reference to a process-lifetime table")]
pub(crate) fn industry_services() -> &'static Services {
    // SAFETY: The installed animated-tile table points at the process-lifetime industry table.
    unsafe { &*crate::animated_tile::services().industries }
}

/// `delete industry`, for `tools/simulation/industry-pool-fixture.hpp`.
///
/// # Safety
/// As [`delete_industry`].
#[expect(unsafe_code, reason = "an export that destroys a pool item")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_delete(industry: *mut Industry) {
    // SAFETY: The caller's contract.
    unsafe { delete_industry(industry, industry_services()) };
}

/// `Industry::GetCachedName`: the industry's name, which is resolved and cached while the
/// cache is empty. The view lasts until the industry's name is cleared or filled again.
///
/// # Safety
/// `industry` is a live item of the pool.
#[expect(unsafe_code, reason = "reads and fills the live record's cache")]
pub(crate) unsafe fn get_cached_name(industry: *mut Industry) -> ByteSpan {
    // SAFETY: The caller's contract; the view is of the record's own bytes, and the borrow ends
    // before the fill.
    unsafe {
        if (*industry).cached_name.is_empty() {
            fill_cached_name(industry);
        }
        ByteSpan::of(&(*industry).cached_name)
    }
}

/// `Industry::FillCachedName`. Formatting `STR_INDUSTRY_NAME` reads the cached name again while
/// it is still empty, which fills it with the full name first; this result replaces that one.
///
/// # Safety
/// `industry` is a live item of the pool, to which no reference is held.
#[expect(unsafe_code, reason = "reads and writes the live record")]
unsafe fn fill_cached_name(industry: *mut Industry) {
    // SAFETY: The caller's contract; no borrow of the record spans the formatting.
    unsafe {
        let index = (*industry).index;
        let name = crate::strings_func::get_string(
            crate::table::strings::STR_INDUSTRY_NAME,
            [Integer(u64::from(index.base()))],
        );
        (*industry).cached_name = NativeVec::from_vec(name);
    }
}

/// What the windows show of a slot of `Industry::produced`.
#[derive(Clone, Copy, Debug)]
pub struct ProducedSlot {
    /// Cargo type
    pub cargo: CargoType,
    /// Production rate
    pub rate: u8,
    /// `history[LAST_MONTH]`
    pub last_month: ProducedHistory,
}

record_accessors! {
    p: ProducedCargo => p;
    /// Store `IndustryProducedCargo::rate`.
    @private set rate, set_rate: u8;
}

record_accessors! {
    history: ProducedHistory => history;
    /// Store `IndustryProducedHistory::production`.
    @private set production, set_production: u16;
}

/// `&p.history[LAST_MONTH]` of a live slot.
#[expect(unsafe_code, reason = "the place of an element in a live slot")]
fn last_month(p: *mut ProducedCargo) -> *mut ProducedHistory {
    // SAFETY: A live slot, whose array has the element; no reference is made.
    unsafe { &raw mut (*p).history[usize::from(LAST_MONTH)] }
}

/// What the windows show of a slot of `Industry::accepted`.
#[derive(Clone, Copy, Debug)]
pub struct AcceptedSlot {
    /// Cargo type
    pub cargo: CargoType,
    /// Amount of cargo waiting to processed
    pub waiting: u16,
}

/// A live industry, for the windows.
#[derive(Clone, Copy, Debug)]
pub struct IndustryRef(*mut Industry);

impl IndustryRef {
    /// `Industry::Get(index)`.
    #[must_use]
    pub fn get(index: IndustryID) -> Self {
        Self(INDUSTRY_POOL.get(index))
    }

    /// `Industry::IsValidID(index)`, then `Industry::Get(index)`, over the whole index a caller
    /// holds.
    #[must_use]
    pub fn get_if_valid(index: u32) -> Option<Self> {
        let index = IndustryID::from_base(u16::try_from(index).ok()?);
        INDUSTRY_POOL.get_if_valid(index).map(Self)
    }

    /// `Industry::GetByTile(tile)`.
    #[must_use]
    pub fn get_by_tile(world: &World<'_>, tile: TileIndex) -> Self {
        Self(get_by_tile(&world.types, tile))
    }

    /// `i->neutral_station`.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "reads the neutral station pointer of a live industry"
    )]
    pub fn neutral_station(self) -> Option<crate::station_ref::StationRef> {
        let st = read_field!(self.0, neutral_station);
        (!st.is_null()).then_some(crate::station_ref::StationRef(st))
    }

    /// `location.tile`: the industry's northern tile.
    #[must_use]
    pub fn location_tile(self) -> TileIndex {
        super::tile(self.0)
    }

    /// The record, for the callbacks of a `NewGRF`.
    pub(crate) const fn as_ptr(self) -> *mut Industry {
        self.0
    }

    /// `location.GetCenterTile()`: the center tile of the industry, using an existing `Map`.
    #[must_use]
    pub fn location_center_tile_in(self, map: crate::map_func::Map) -> TileIndex {
        self.location().get_center_tile(map)
    }

    /// `location.GetCenterTile()`: the center tile of the industry.
    #[must_use]
    pub fn location_center_tile(self) -> TileIndex {
        self.location_center_tile_in(World::new(shared()).dimensions)
    }

    /// `StrNaturalCompare(a->GetCachedName(), b->GetCachedName())`.
    #[must_use]
    #[expect(unsafe_code, reason = "borrows the caches of two live records")]
    pub fn compare_cached_names(self, other: Self) -> i32 {
        // SAFETY: Live items of the pool. Both caches are filled before either is borrowed, and
        // the comparison changes neither.
        unsafe {
            let (a, b) = (get_cached_name(self.0), get_cached_name(other.0));
            str_natural_compare(a.bytes(), b.bytes(), false)
        }
    }

    /// Whether a filter passes the industry's cached name.
    #[expect(unsafe_code, reason = "borrows the cache of a live record")]
    pub fn passes_filter(self, string_filter: &mut StringFilter) -> bool {
        string_filter.reset_state();
        // SAFETY: A live item of the pool; the borrow ends with the call, which changes no name.
        string_filter.add_line(unsafe { get_cached_name(self.0).bytes() });
        string_filter.get_state()
    }

    /// `IsCargoAccepted(cargo)`: whether the industry accepts a specific cargo.
    #[must_use]
    #[expect(unsafe_code, reason = "reads the slots of a live industry")]
    pub fn accepts_cargo(self, cargo: CargoType) -> bool {
        // SAFETY: A live item of the pool.
        unsafe { super::get_cargo_accepted(self.0, cargo) }.is_some()
    }

    /// `IsCargoProduced(cargo)`: whether the industry produces a specific cargo.
    #[must_use]
    #[expect(unsafe_code, reason = "reads the slots of a live industry")]
    pub fn produces_cargo(self, cargo: CargoType) -> bool {
        // SAFETY: A live item of the pool.
        unsafe { super::get_cargo_produced(self.0, cargo) }.is_some()
    }

    /// `GetCargoProduced(cargo)`: the first slot of `produced` with a cargo, which no invalid one
    /// has.
    #[must_use]
    #[expect(unsafe_code, reason = "reads the slots of a live industry")]
    pub fn get_cargo_produced(self, cargo: CargoType) -> Option<ProducedSlot> {
        // SAFETY: A live item of the pool.
        let slot = unsafe { super::get_cargo_produced(self.0, cargo) };
        slot.map(|slot| self.produced_slot(slot))
    }

    /// `text.GetDecodedString()`: general text with additional information, if there is any.
    #[must_use]
    #[expect(unsafe_code, reason = "borrows the live record's text")]
    pub fn decoded_text(self) -> Option<Vec<u8>> {
        // SAFETY: A live item of the pool. The borrow ends with the formatting, which may fill the
        // cached names of industries but changes no text.
        let text: &[u8] = unsafe { &(*self.0).text };
        (!text.is_empty()).then(|| EncodedStr(text).get_decoded_string())
    }

    /// What the windows show of each slot of `produced`, in order.
    pub fn produced_slots(self) -> impl Iterator<Item = ProducedSlot> {
        (0..super::produced_count(self.0)).map(move |slot| self.produced_slot(slot))
    }

    /// What the windows show of `produced[slot]`.
    #[must_use]
    #[expect(unsafe_code, reason = "field-sized loads of a live slot")]
    pub fn produced_slot(self, slot: usize) -> ProducedSlot {
        let p = super::produced(self.0, slot);
        ProducedSlot {
            cargo: read_field!(p, cargo),
            rate: read_field!(p, rate),
            last_month: read_field!(p, history[usize::from(LAST_MONTH)]),
        }
    }

    /// What the windows show of each slot of `accepted`, in order.
    #[expect(unsafe_code, reason = "field-sized accesses of a live slot")]
    pub fn accepted_slots(self) -> impl Iterator<Item = AcceptedSlot> {
        (0..super::accepted_count(self.0)).map(move |slot| {
            let a = super::accepted(self.0, slot);
            AcceptedSlot {
                cargo: read_field!(a, cargo),
                waiting: read_field!(a, waiting),
            }
        })
    }

    /// Store `produced[slot].rate`.
    pub fn set_produced_rate(self, slot: usize, rate: u8) {
        set_rate(super::produced(self.0, slot), rate);
    }

    /// Store `produced[slot].history[LAST_MONTH].production`.
    pub(crate) fn set_last_month_production(self, slot: usize, production: u16) {
        set_production(last_month(super::produced(self.0, slot)), production);
    }

    /// `IndustryTemporarilyRefusesCargo(ind, cargo_type)`: check whether an industry temporarily
    /// refuses to accept a certain cargo, which it accepts otherwise.
    #[must_use]
    #[expect(unsafe_code, reason = "the refusal callback of a live industry")]
    pub fn temporarily_refuses_cargo(self, cargo_type: CargoType) -> bool {
        // SAFETY: A live industry, to which no reference is held.
        unsafe {
            native_assert!(super::get_cargo_accepted(self.0, cargo_type).is_some());
            let resolver = industry_services().resolver();
            super::resolver::industry_temporarily_refuses_cargo(self.0, cargo_type, resolver)
        }
    }

    /// `IsCargoAccepted()`: whether the industry accepts any cargo.
    #[must_use]
    pub fn is_cargo_accepted(self) -> bool {
        super::is_cargo_accepted(self.0)
    }

    /// `IsCargoProduced()`: whether the industry produces any cargo.
    #[must_use]
    pub fn is_cargo_produced(self) -> bool {
        super::is_cargo_produced(self.0)
    }

    /// The cargo of each slot of `accepted`, in order.
    pub fn for_each_cargo_accepted(self, visit: impl FnMut(CargoType)) {
        super::for_each_cargo_accepted(self.0, visit);
    }

    /// The cargo of each slot of `produced`, in order.
    pub fn for_each_cargo_produced(self, visit: impl FnMut(CargoType)) {
        super::for_each_cargo_produced(self.0, visit);
    }

    /// `FillFromHistory` over the history of a slot of `accepted`, which may have none.
    #[must_use]
    #[expect(unsafe_code, reason = "borrows the history of a live slot")]
    pub fn accepted_history<const N: usize>(
        self,
        slot: usize,
        hr: &HistoryRange,
    ) -> [Option<AcceptedHistory>; N] {
        // SAFETY: A live slot of a live industry, and its own allocation or null. The filling
        // calls nothing that could change them.
        let history = unsafe { (*super::accepted(self.0, slot)).history.as_ref() };
        fill_from_history(history, self.valid_history(), hr)
    }

    /// `FillFromHistory` over the history of a slot of `produced`.
    #[must_use]
    #[expect(unsafe_code, reason = "borrows the history of a live slot")]
    pub fn produced_history<const N: usize>(
        self,
        slot: usize,
        hr: &HistoryRange,
    ) -> [Option<ProducedHistory>; N] {
        // SAFETY: As `accepted_history`.
        let history = unsafe { &(*super::produced(self.0, slot)).history };
        fill_from_history(Some(history), self.valid_history(), hr)
    }

    record_accessors! {
        self => self.0;
        /// Mask of valid history records.
        @private get valid_history: ValidHistoryMask;
        /// Location of the industry
        @private get location: TileArea;
        /// `PoolItem::index`: the industry's slot.
        @public get index: IndustryID;
        /// general production level
        @public both prod_level, set_prod_level: u8;
        /// type of industry.
        @public get r#type: IndustryType;
    }
}

/// `Industry::Iterate()`: the live industries in the order of their indices.
pub fn iterate_industries() -> impl Iterator<Item = IndustryRef> {
    INDUSTRY_POOL.iter().map(IndustryRef)
}

/// `Industry::GetNumItems()`: the number of live industries.
#[must_use]
pub fn industry_count() -> usize {
    INDUSTRY_POOL.num_items()
}

/// `ClearAllIndustryCachedNames`.
#[expect(unsafe_code, reason = "writes the live records")]
pub(crate) fn clear_all_industry_cached_names() {
    for ind in INDUSTRY_POOL.iter() {
        // SAFETY: A live item, to which no reference is held.
        unsafe { (*ind).cached_name = NativeVec::new() };
    }
}

/// `ClearAllIndustryCachedNames`, for C++.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_clear_cached_names() {
    clear_all_industry_cached_names();
}

/// Industries for tests: an unpooled one, and those of the production pool, whose user holds the
/// lock of the process-wide state.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{INDUSTRY_POOL, Industry};
    use crate::industry_type::IndustryID;
    use crate::pool::RecordPool;
    use crate::tile_type::TileIndex;

    /// An unpooled default industry with this index.
    pub(crate) fn industry(index: IndustryID) -> Industry {
        Industry::new(index, TileIndex::INVALID_TILE)
    }

    /// The production pool's industries, which are cleaned when this is dropped, with the
    /// builder that registers them.
    pub(crate) struct TestIndustries(&'static RecordPool<Industry>);

    impl TestIndustries {
        /// The production pool, which holds no industry.
        pub(crate) fn new() -> Self {
            assert_eq!(INDUSTRY_POOL.num_items(), 0);
            Self(&INDUSTRY_POOL)
        }

        /// A new industry in slot `index`, changed by `edit`.
        pub(crate) fn add_at(&self, index: u16, edit: impl FnOnce(&mut Industry)) -> *mut Industry {
            self.0
                .allocate_at(IndustryID::from_base(index), |index| {
                    let mut i = industry(index);
                    edit(&mut i);
                    i
                })
                .unwrap()
        }
    }

    impl Drop for TestIndustries {
        fn drop(&mut self) {
            self.0.clean();
            crate::industry::initialize_industries();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::TestIndustries;
    use super::*;
    use crate::news_func::testing as news;
    use crate::window_func::testing as windows;
    use std::cell::RefCell;

    /// `~Industry` of an industry without a size returns before it reaches the world, and its
    /// slot is free when `PostDestructor`'s two window calls run. A walk goes on past the item
    /// it deletes, and the next industry takes the lowest free slot with the members' defaults.
    /// Cleaning the pool runs neither the destructor nor the window calls.
    #[test]
    #[expect(unsafe_code, reason = "reads and deletes the pool's industries")]
    fn deletion_frees_the_slot_before_the_window_calls_and_cleaning_makes_none() {
        thread_local! {
            /// The pool's items at each window call.
            static AT_WINDOWS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
        }
        let shared = crate::test_kit::leak(crate::test_tables::SHARED);
        let s = Services {
            shared,
            resolver: &crate::test_tables::INDUSTRY_RESOLVER,
        };
        let industries = TestIndustries::new();
        windows::take();
        for index in 0..4 {
            industries.add_at(index, |i| i.counter = index);
        }
        windows::observe(Some(|_| {
            AT_WINDOWS.with_borrow_mut(|w| w.push(INDUSTRY_POOL.num_items()));
        }));
        let mut walked = Vec::new();
        for i in INDUSTRY_POOL.iter() {
            // SAFETY: A live item, not read after its deletion.
            unsafe {
                walked.push((*i).index.base());
                if (*i).counter == 1 || (*i).counter == 2 {
                    delete_industry(i, &s);
                }
            }
        }
        windows::observe(None);
        assert_eq!(walked, [0, 1, 2, 3]);
        assert_eq!(AT_WINDOWS.take(), [3, 3, 2, 2]);
        let deletion = [
            windows::Effect::InvalidateWindowData(
                WindowClass::WC_INDUSTRY_DIRECTORY,
                WindowNumber::from_base(0),
                0,
                false,
            ),
            windows::Effect::SetWindowDirty(
                WindowClass::WC_BUILD_INDUSTRY,
                WindowNumber::from_base(0),
            ),
        ];
        assert_eq!(windows::take(), [deletion, deletion].concat());

        let tile = TileIndex::from_base(77);
        assert!(INDUSTRY_POOL.can_allocate(1));
        let i = INDUSTRY_POOL.allocate(|index| Industry::new(index, tile));
        // SAFETY: The new item, which nothing changes for the borrow.
        let i = unsafe { &*i };
        assert_eq!(
            (i.index.base(), i.location.tile, i.location.w, i.counter),
            (1, tile, 0, 0)
        );
        assert_eq!(
            [
                i.owner,
                i.founder,
                i.exclusive_supplier,
                i.exclusive_consumer
            ],
            [Owner::INVALID_OWNER; 4]
        );
        assert!(i.town.is_null() && i.neutral_station.is_null() && i.psa.is_null());
        assert_eq!(
            (i.produced.len(), i.accepted.len(), i.valid_history),
            (0, 0, 0)
        );

        // An industry with a size, whose destructor would read its tile, delete its news and
        // close its windows.
        industries.add_at(2, |i| {
            i.location = TileArea { tile, w: 1, h: 1 };
        });
        let animation = crate::test_kit::leak(crate::animated_tile::Services {
            industries: crate::test_kit::leak(s),
            ..crate::test_tables::ANIMATION
        });
        crate::animated_tile::exchange(animation);
        news::take();
        drop(industries);
        assert_eq!(INDUSTRY_POOL.num_items(), 0);
        assert_eq!((windows::take(), news::take()), (vec![], vec![]));
    }

    /// An accepted slot's history is made once, zeroed, and keeps its address while the slots
    /// move.
    #[test]
    #[expect(unsafe_code, reason = "reads and writes the slot's history")]
    fn accepted_history_keeps_its_address_while_the_slots_move() {
        let mut slots = NativeVec::new();
        slots.push(AcceptedCargo::new(CargoType::from_base(3)));
        assert!(slots[0].history.is_null());
        let history = slots[0].get_or_create_history();
        // SAFETY: The slot's own allocation, reached by nothing else.
        unsafe {
            assert_eq!(*history, [AcceptedHistory::default(); HISTORY_RECORDS]);
            (*history)[2].waiting = 9;
        }
        // Move the slot to an allocation made while its first is still live.
        let mut moved = NativeVec::new();
        moved.reserve(2);
        moved.push(AcceptedCargo::new(CargoType::from_base(4)));
        assert_ne!(moved.as_ptr(), slots.as_ptr());
        std::mem::swap(&mut moved[0], &mut slots[0]);
        assert_eq!(moved[0].get_or_create_history(), history);
        // SAFETY: As above.
        let waiting = unsafe { (*history)[2].waiting };
        assert_eq!(waiting, 9);
    }

    /// Trimming drops the slots after the last that has a cargo, and a kept slot's history
    /// stays where it was.
    #[test]
    #[expect(unsafe_code, reason = "trims and reads the test's own industry")]
    fn trimming_keeps_the_slots_up_to_the_last_cargo() {
        let invalid = CargoType::INVALID_CARGO;
        let cargo = CargoType::from_base(3);
        let mut industry = super::fixture::industry(IndustryID::from_base(0));
        for cargo in [invalid, cargo, invalid, invalid] {
            industry.accepted.push(AcceptedCargo::new(cargo));
        }
        for cargo in [cargo, invalid] {
            industry.produced.push(ProducedCargo::new(cargo));
        }
        let history = industry.accepted[1].get_or_create_history();
        // SAFETY: The test's own industry, to which no reference is held.
        unsafe { super::super::trim_industry_accepted_produced(&raw mut industry) };
        let accepted: Vec<_> = industry.accepted.iter().map(|a| a.cargo).collect();
        let produced: Vec<_> = industry.produced.iter().map(|p| p.cargo).collect();
        assert_eq!((accepted, produced), (vec![invalid, cargo], vec![cargo]));
        assert_eq!(industry.accepted[1].history, history);
    }

    /// `CmdIndustrySetText` stores every byte of the text, zero bytes included, and an empty
    /// text clears the one before.
    #[test]
    #[expect(unsafe_code, reason = "reads the test's live industry")]
    fn setting_the_text_keeps_every_byte_and_an_empty_text_clears_it() {
        crate::company_func::set_current_company(Owner::OWNER_DEITY);
        windows::take();
        let industries = TestIndustries::new();
        let i = industries.add_at(5, |_| ());
        for bytes in [&[0, 0xFF, 0x1E, b'a'][..], &[]] {
            let args = super::super::commands::CmdIndustrySetText {
                ind_id: IndustryID::from_base(5),
                text: ByteSpan {
                    data: bytes.as_ptr().cast_mut(),
                    size: bytes.len(),
                },
            };
            let execute = crate::command_type::DoCommandFlags::from_element(
                crate::command_type::DoCommandFlag::Execute,
            );
            assert!(super::super::commands::cmd_industry_set_text(execute, args));
            // SAFETY: The test's live industry; the borrow ends here.
            assert_eq!(unsafe { &(*i).text }[..], *bytes);
        }
        windows::take();
    }

    /// Formatting an industry's name asks for that name: the inner request fills the empty cache
    /// with the full name, and the outer result then replaces it. A filled cache formats nothing.
    #[test]
    fn a_name_formatted_while_it_is_filled_fills_the_cache_first() {
        use crate::control_codes::{SCC_INDUSTRY_NAME, SCC_NUM};
        use crate::language::testing::{code, install_strings};
        use crate::table::strings::{STR_FORMAT_INDUSTRY_NAME, STR_INDUSTRY_NAME};
        #[expect(unsafe_code, reason = "reads the cache of a live industry")]
        fn name(i: *mut Industry) -> Vec<u8> {
            // SAFETY: The test's live industry.
            news::bytes(unsafe { get_cached_name(i) })
        }
        /// `STR_INDUSTRY_NAME` is the industry's name in brackets, and `STR_FORMAT_INDUSTRY_NAME`
        /// is `prefix` with the town's number.
        fn install(prefix: &[u8]) {
            let name = [b"<", code(SCC_INDUSTRY_NAME).as_slice(), b">"].concat();
            let format = [prefix, code(SCC_NUM).as_slice()].concat();
            install_strings(&[
                (STR_INDUSTRY_NAME, name),
                (STR_FORMAT_INDUSTRY_NAME, format),
            ]);
        }
        install(b"town ");
        let towns = crate::town::record::fixture::TestTowns::new();
        let town = towns.add_at(17, |_| ());
        let industries = TestIndustries::new();
        let i = industries.add_at(6, |i| i.town = town);
        // The outer text holds the name that the inner fill cached.
        assert_eq!(name(i), b"<<town 17>>");
        install(b"other ");
        assert_eq!(name(i), b"<<town 17>>");
        clear_all_industry_cached_names();
        assert_eq!(name(i), b"<<other 17>>");
    }
}
