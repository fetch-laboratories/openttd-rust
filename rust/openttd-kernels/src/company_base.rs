/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The company record of `company_base.h` and the process-wide company [`RecordPool`].
//!
//! `Company` is every member of the original's `CompanyProperties` and `Company` but the AI
//! ones, stored directly in [`COMPANY_POOL`] with no C++ shell. A company of a savegame preview
//! is a detached `Box<Company>` with `CompanyID::Invalid` (`saveload/company_sl.rs`) that never
//! enters the pool and never invokes [`on_clean_company`]. Native code reads the members inline
//! through the zero-data derived view `struct Company : OpenTTDCompanyRecord`.
//!
//! A record pointer is a live record, serialized by the game-state mutex for the synchronous
//! call. Each field access is one field-sized load or store at the original's observation
//! point; no Rust reference to a record or a copy of one is kept across a call that can
//! rename, delete or reenter.

use crate::bitmath_func::{clr_bit_size, find_first_bit, set_bit_size};
use crate::company::Finances;
use crate::company_type::{CompanyID, CompanyManagerFace};
use crate::fleet::EngineRenewList;
use crate::gfx_type::Colours;
use crate::group::GroupStatistics;
use crate::industrytype::NativeVec;
use crate::livery::{Livery, LiveryScheme};
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::rail_type::{RailType, RailTypes};
use crate::raw_field::read_field;
use crate::road_type::{RoadTramType, RoadType, RoadTypes};
use crate::services_assert::native_assert;
use crate::settings_type::CompanySettings;
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::CalendarYear;
use crate::timer_game_economy::EconomyYear;
use crate::vehicle_type::VehicleType;
use crate::window_func::{close_company_windows, invalidate_window_data};
use crate::window_type::{WindowClass, WindowNumber};

/// `COMPANY_MAX_LOAN_DEFAULT`: the max loan of a company that follows the economy's.
pub const COMPANY_MAX_LOAN_DEFAULT: i64 = i64::MIN;

crate::abi::shared_records! {
    fn abi_record;
    /// `FreeUnitIDGenerator`: the numbers in use of the units of a vehicle type or of the
    /// groups of a company.
    #[derive(Debug, Default)]
    "FreeUnitIDGenerator" ["company_record"] => pub struct FreeUnitIDGenerator {
        /// Bit `n` is set while the number `n + 1` is in use.
        pub used_bitmap: NativeVec<usize> => "RustVector<size_t>",
    }
    /// The members of `CompanyProperties` and `Company`, stored directly in [`COMPANY_POOL`];
    /// see the module's contract.
    "OpenTTDCompanyRecord" ["company_record"] => pub struct Company {
        /// `Company::index`: pool slot, or `CompanyID::Invalid` for a load-check record.
        pub index: CompanyID => "CompanyID",
        /// The finance members.
        pub finances: Finances => "CompanyFinances",
        /// Parameter of `name_1`.
        pub name_2: u32,
        /// Name of the company if the user did not change it.
        pub name_1: StringID => "StringID",
        /// Name of the company if the user changed it.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Name of the president if the user did not change it.
        pub president_name_1: StringID => "StringID",
        /// Parameter of `president_name_1`.
        pub president_name_2: u32,
        /// Name of the president if the user changed it.
        pub president_name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Public keys of clients that are allowed to join this company.
        pub allow_list: NativeVec<NativeVec<u8>> => "RustVector<RustVector<uint8_t>>",
        /// Face description of the president.
        pub face: CompanyManagerFace => "CompanyManagerFace",
        /// Company colour.
        pub colour: Colours => "Colours",
        /// `location_of_HQ`: northern tile of HQ; `INVALID_TILE` when there is none.
        pub location_of_hq: TileIndex => "TileIndex",
        /// Coordinate of the last build thing by this company.
        pub last_build_coordinate: TileIndex => "TileIndex",
        /// Economy year of starting the company.
        pub inaugurated_year: EconomyYear => "TimerGameEconomy::Year",
        /// Calendar year of starting the company. Used to display proper Inauguration year
        /// while in wallclock mode.
        pub inaugurated_year_calendar: CalendarYear => "TimerGameCalendar::Year",
        /// If `true`, the company is (also) controlled by the computer (a `NoAI` program). It
        /// is possible that the user is also participating in such a company.
        pub is_ai: bool,
        /// The company's liveries, one per scheme.
        pub livery: [Livery; LiveryScheme::LS_END.to_underlying() as usize] => "std::array<Livery, LS_END>",
        /// The head of the company's engine renewal list.
        pub renewal_head: EngineRenewList => "EngineRenewList",
        /// Settings specific for each company.
        pub settings: CompanySettings => "CompanySettings",
        /// Rail types available to this company.
        pub avail_railtypes: RailTypes => "RailTypes",
        /// Road types available to this company.
        pub avail_roadtypes: RoadTypes => "RoadTypes",
        /// NOSAVE: Counts of company owned infrastructure.
        pub infrastructure: CompanyInfrastructure => "CompanyInfrastructure",
        /// NOSAVE: Statistics for the `ALL_GROUP` group.
        pub group_all: [GroupStatistics; VehicleType::VEH_COMPANY_END.to_underlying() as usize] => "std::array<GroupStatistics, VEH_COMPANY_END>",
        /// NOSAVE: Statistics for the `DEFAULT_GROUP` group.
        pub group_default: [GroupStatistics; VehicleType::VEH_COMPANY_END.to_underlying() as usize] => "std::array<GroupStatistics, VEH_COMPANY_END>",
        /// NOSAVE: The unit numbers of the company's vehicles, one generator per type.
        pub freeunits: [FreeUnitIDGenerator; VehicleType::VEH_COMPANY_END.to_underlying() as usize] => "std::array<FreeUnitIDGenerator, VEH_COMPANY_END>",
        /// NOSAVE: The numbers of the company's groups.
        pub freegroups: FreeUnitIDGenerator,
    }
}

impl Default for Company {
    /// The original's member initialisers, with the invalid index.
    fn default() -> Self {
        Self {
            index: CompanyID::Invalid,
            finances: Finances::default(),
            name_2: 0,
            name_1: StringID::INVALID_STRING_ID,
            name: NativeVec::new(),
            president_name_1: StringID::INVALID_STRING_ID,
            president_name_2: 0,
            president_name: NativeVec::new(),
            allow_list: NativeVec::new(),
            face: CompanyManagerFace::default(),
            colour: Colours::COLOUR_BEGIN,
            location_of_hq: TileIndex::INVALID_TILE,
            last_build_coordinate: TileIndex::from_base(0),
            inaugurated_year: EconomyYear::from_base(0),
            inaugurated_year_calendar: CalendarYear::from_base(0),
            is_ai: false,
            livery: [Livery::default(); LiveryScheme::LS_END.to_underlying() as usize],
            renewal_head: std::ptr::null_mut(),
            settings: CompanySettings::default(),
            avail_railtypes: RailTypes::EMPTY,
            avail_roadtypes: RoadTypes::EMPTY,
            infrastructure: CompanyInfrastructure::default(),
            group_all: std::array::from_fn(|_| GroupStatistics::default()),
            group_default: std::array::from_fn(|_| GroupStatistics::default()),
            freeunits: std::array::from_fn(|_| FreeUnitIDGenerator::default()),
            freegroups: FreeUnitIDGenerator::default(),
        }
    }
}

impl FreeUnitIDGenerator {
    /// `BITMAP_SIZE`: the numbers one element of the bitmap holds.
    const BITMAP_SIZE: usize = usize::BITS as usize;

    /// `index / BITMAP_SIZE` and `index % BITMAP_SIZE`: the element and the bit of `index`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the remainder is below `BITMAP_SIZE`, at most 64"
    )]
    fn position(index: u16) -> (usize, u8) {
        let index = usize::from(index);
        (index / Self::BITMAP_SIZE, (index % Self::BITMAP_SIZE) as u8)
    }

    /// `NextID`: find first unused unit number. This does not mark the unit number as used.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`static_cast<UnitID>` of the `size_t` number"
    )]
    pub(crate) fn next_id(&self) -> u16 {
        for (slot, &used) in self.used_bitmap.iter().enumerate() {
            let available = !used;
            if available == 0 {
                continue;
            }
            return (slot * Self::BITMAP_SIZE + usize::from(find_first_bit(available as u64)) + 1)
                as u16;
        }
        (self.used_bitmap.len() * Self::BITMAP_SIZE + 1) as u16
    }

    /// `UseID`: use a unit number. If the unit number is not valid it is ignored. Returns the
    /// unit number used.
    pub(crate) fn use_id(&mut self, index: u16) -> u16 {
        if index == 0 || index == u16::MAX {
            return index;
        }

        let (slot, bit) = Self::position(index - 1);
        if slot >= self.used_bitmap.len() {
            self.used_bitmap.resize(slot + 1, 0);
        }
        set_bit_size(&mut self.used_bitmap[slot], bit);

        index
    }

    /// `ReleaseID`: release a unit number. If the unit number is not valid it is ignored.
    pub(crate) fn release_id(&mut self, index: u16) {
        if index == 0 || index == u16::MAX {
            return;
        }

        let (slot, bit) = Self::position(index - 1);

        native_assert!(slot < self.used_bitmap.len());
        clr_bit_size(&mut self.used_bitmap[slot], bit);
    }
}

/// A live [`FreeUnitIDGenerator`], a member of its company's record.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FreeUnitIDGeneratorRef(pub(crate) *mut FreeUnitIDGenerator);

#[expect(
    unsafe_code,
    reason = "borrows a live record's bitmap for one operation"
)]
impl FreeUnitIDGeneratorRef {
    /// `NextID()`.
    pub(crate) fn next_id(self) -> u16 {
        // SAFETY: The module's contract; the borrow ends with the call.
        unsafe { &*self.0 }.next_id()
    }
    /// `UseID(index)`.
    pub(crate) fn use_id(self, index: u16) -> u16 {
        // SAFETY: As `next_id`.
        unsafe { &mut *self.0 }.use_id(index)
    }
    /// `ReleaseID(index)`.
    pub(crate) fn release_id(self, index: u16) {
        // SAFETY: As `next_id`.
        unsafe { &mut *self.0 }.release_id(index);
    }
}

impl Company {
    /// `Company(name_1, is_ai)` at pool slot `index`, with construction limits from
    /// `_settings_game.construction.limits`.
    pub(crate) fn with_limits(index: CompanyID, name_1: StringID, is_ai: bool) -> Self {
        let limits = &crate::settings_type::settings_game().construction.limits;
        let mut c = Self {
            index,
            name_1,
            is_ai,
            ..Self::default()
        };
        c.finances.terraform_limit = u32::from(limits.terraform_frame_burst.get()) << 16;
        c.finances.clear_limit = u32::from(limits.clear_frame_burst.get()) << 16;
        c.finances.tree_limit = u32::from(limits.tree_frame_burst.get()) << 16;
        c.finances.build_object_limit = u32::from(limits.build_object_frame_burst.get()) << 16;
        c
    }
}

/// `Company::~Company` during `CleanPool`: release the company's running AI while the company
/// is still live and bound at its slot; skips `CloseCompanyWindows` and `PostDestructor`.
///
/// # Safety
/// `item` is a live, bound item of [`COMPANY_POOL`] during `PoolCore::clean`.
#[expect(
    unsafe_code,
    reason = "reads the live pool record's index during CleanPool"
)]
unsafe fn on_clean_company(item: *mut Company) {
    let index = read_field!(item, index);
    crate::ai::release(index);
}

pool_record!(Company, CompanyID(u8), "Company", 1, on_clean: on_clean_company);

/// `_company_pool`: the process-wide pool of companies.
pub(crate) static COMPANY_POOL: RecordPool<Company> = RecordPool::new();

/// `_company_pool`, for `RustPoolView<Company, CompanyID>`, `Company::CanAllocateItem` and
/// `PoolBase::Clean` (`RustRecordPoolBase`).
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_company_pool() -> *mut PoolCore {
    COMPANY_POOL.core()
}

/// `new Company(name_1, is_ai)` in [`COMPANY_POOL`], followed by `WC_PERFORMANCE_DETAIL`
/// invalidation once the slot is bound.
pub(crate) fn new_company(name_1: StringID, is_ai: bool) -> *mut Company {
    let c = COMPANY_POOL.allocate(|id| Company::with_limits(id, name_1, is_ai));
    invalidate_window_data(
        WindowClass::WC_PERFORMANCE_DETAIL,
        WindowNumber::from_base(0),
        i32::from(CompanyID::Invalid.base()),
        false,
    );
    c
}

/// `new (index) Company(name_1, is_ai)` in [`COMPANY_POOL`], followed by
/// `WC_PERFORMANCE_DETAIL` invalidation on success once the slot is bound.
pub(crate) fn new_company_at(
    index: CompanyID,
    name_1: StringID,
    is_ai: bool,
) -> Result<*mut Company, String> {
    let c = COMPANY_POOL.allocate_at(index, |id| Company::with_limits(id, name_1, is_ai))?;
    invalidate_window_data(
        WindowClass::WC_PERFORMANCE_DETAIL,
        WindowNumber::from_base(0),
        i32::from(CompanyID::Invalid.base()),
        false,
    );
    Ok(c)
}

/// `delete c` for an ordinary (non-cleaning) company deletion: closes the company's windows,
/// releases its running AI while still live and bound, frees its slot in [`COMPANY_POOL`], and
/// runs `Company::PostDestructor`.
///
/// # Safety
/// `c` is a live company record in [`COMPANY_POOL`], not read after deletion.
#[expect(
    unsafe_code,
    reason = "reads the live company index and deletes its pool item"
)]
pub(crate) unsafe fn delete_company(c: *mut Company) {
    let index = read_field!(c, index);
    close_company_windows(index);
    crate::ai::release(index);
    // SAFETY: Caller guarantees `c` is a live item of `COMPANY_POOL`, not read after.
    unsafe { COMPANY_POOL.delete(c) };
    let data = i32::from(index.base());
    let zero = WindowNumber::from_base(0);
    invalidate_window_data(WindowClass::WC_GRAPH_LEGEND, zero, data, false);
    invalidate_window_data(WindowClass::WC_PERFORMANCE_DETAIL, zero, data, false);
    invalidate_window_data(WindowClass::WC_COMPANY_LEAGUE, zero, 0, false);
    invalidate_window_data(WindowClass::WC_LINKGRAPH_LEGEND, zero, 0, false);
    /* If the currently shown error message has this company in it, then close it. */
    invalidate_window_data(WindowClass::WC_ERRMSG, zero, 0, false);
}

/// `Company::Get(index)`: the record at `index`, which the pool asserts is below its extent.
pub(crate) fn get(index: CompanyID) -> *mut Company {
    COMPANY_POOL.get(index)
}

/// `Company::GetIfValid(index)`: the record of a valid company, or `None`.
pub(crate) fn get_if_valid(index: CompanyID) -> Option<*mut Company> {
    COMPANY_POOL.get_if_valid(index)
}

/// `Company::IsValidID(index)`.
#[must_use]
pub fn is_valid_id(index: CompanyID) -> bool {
    COMPANY_POOL.get_if_valid(index).is_some()
}

/// `Company::IsValidAiID(index)`: is this company a valid company, controlled by the computer
/// (a `NoAI` program)?
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn is_valid_ai_id(index: CompanyID) -> bool {
    get_if_valid(index).is_some_and(|c| read_field!(c, is_ai))
}

/// `Company::IsValidHumanID(index)`: is this company a valid company, not controlled by a
/// `NoAI` program? If you know that `index` refers to a valid company, you can use
/// [`is_human_id`] instead.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn is_valid_human_id(index: CompanyID) -> bool {
    get_if_valid(index).is_some_and(|c| !read_field!(c, is_ai))
}

/// `Company::IsHumanID(index)`: is this company a company not controlled by a `NoAI` program?
/// `index` must be a valid company; `Company::Get` asserts that it is in the pool.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn is_human_id(index: CompanyID) -> bool {
    !read_field!(get(index), is_ai)
}

/// `Company::GetNumItems()`.
#[must_use]
pub fn get_num_items() -> usize {
    COMPANY_POOL.num_items()
}

/// `Company::GetPoolSize()`.
pub(crate) fn get_pool_size() -> usize {
    COMPANY_POOL.pool_size()
}

/// `Company::CanAllocateItem()`: whether one more company fits, recording the assertion credit
/// in the descriptor as `Pool::CanAllocate` does.
pub(crate) fn can_allocate_item() -> bool {
    COMPANY_POOL.can_allocate(1)
}

/// `Company::Iterate(from)`: each company's record in ascending ID order from `from`. Each
/// step rereads the pool's extent and slots after the previous item's body returned, so a
/// company the body deletes is not visited again.
#[expect(unsafe_code, reason = "iterates the live company pool")]
pub(crate) fn iterate(from: usize) -> impl Iterator<Item = *mut Company> {
    // SAFETY: `COMPANY_POOL` is never freed; each step's reads end before the body runs.
    unsafe { COMPANY_POOL.view().iter_from(from) }.map(|(_, _, record)| record)
}

/// `Company::GetCompanyRecolourOffset(livery_scheme, use_secondary)`: the offset of the
/// recolour palette of the company's livery for `livery_scheme`.
#[expect(
    unsafe_code,
    reason = "byte-sized loads of the live record's livery colours"
)]
#[must_use]
pub fn get_company_recolour_offset(
    c: crate::company::CompanyRef,
    livery_scheme: LiveryScheme,
    use_secondary: bool,
) -> u8 {
    let l = c.livery(livery_scheme);
    if use_secondary {
        read_field!(l, colour1)
            .to_underlying()
            .wrapping_add(read_field!(l, colour2).to_underlying().wrapping_mul(16))
    } else {
        read_field!(l, colour1).to_underlying()
    }
}

/// Counts of company-owned infrastructure, a member of the company record.
#[repr(C)]
#[derive(Clone, PartialEq, Eq)]
pub struct CompanyInfrastructure {
    /// Count of company owned track bits for each rail type.
    pub rail: [u32; RailType::RAILTYPE_END.to_underlying() as usize],
    /// Count of company owned track bits for each road type.
    pub road: [u32; RoadType::ROADTYPE_END.to_underlying() as usize],
    /// Count of company owned signals.
    pub signal: u32,
    /// Count of company owned track bits for canals.
    pub water: u32,
    /// Count of company owned station tiles.
    pub station: u32,
    /// Count of company owned airports.
    pub airport: u32,
}

impl Default for CompanyInfrastructure {
    /// The header's member initialisers: every count zero.
    fn default() -> Self {
        Self {
            rail: [0; RailType::RAILTYPE_END.to_underlying() as usize],
            road: [0; RoadType::ROADTYPE_END.to_underlying() as usize],
            signal: 0,
            water: 0,
            station: 0,
            airport: 0,
        }
    }
}

impl CompanyInfrastructure {
    /// `&Company::Get(id)->infrastructure`, resolved once at the original entry point.
    pub(crate) fn get(id: CompanyID) -> *mut Self {
        crate::company::CompanyRef::get(id).infrastructure()
    }
    /// Add a wrapping count to the original rail field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure and `rt` meets the original array subscript precondition.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `rail` counter with a field-sized raw load and store, as the original's `c->infrastructure.rail[rt] += n`."
    )]
    pub(crate) unsafe fn add_rail(this: *mut Self, rt: RailType, delta: u32) {
        // SAFETY: The caller preserves native lifetime, serialization and indexing contracts.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).rail)
                .cast::<u32>()
                .add(usize::from(rt.to_underlying()));
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Add a wrapping count to the original road field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure and `rt` meets the original array subscript precondition.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `road` counter with a field-sized raw load and store, as the original's `c->infrastructure.road[rt] += n`."
    )]
    pub(crate) unsafe fn add_road(this: *mut Self, rt: RoadType, delta: u32) {
        // SAFETY: The caller preserves native lifetime, serialization and indexing contracts.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).road)
                .cast::<u32>()
                .add(usize::from(rt.to_underlying()));
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Add a wrapping count to the original signal field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `signal` counter with a field-sized raw load and store, as the original's `c->infrastructure.signal += n`."
    )]
    pub(crate) unsafe fn add_signal(this: *mut Self, delta: u32) {
        // SAFETY: The caller preserves native lifetime, serialization and indexing contracts.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).signal);
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Add a wrapping count to the original station field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `station` counter with a field-sized raw load and store, as the original's `c->infrastructure.station += n`."
    )]
    pub(crate) unsafe fn add_station(this: *mut Self, delta: u32) {
        // SAFETY: The caller preserves native lifetime, serialization and indexing contracts.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).station);
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Add a wrapping count to the original airport field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `airport` counter with a field-sized raw load and store, as the original's `c->infrastructure.airport += n`."
    )]
    pub(crate) unsafe fn add_airport(this: *mut Self, delta: u32) {
        // SAFETY: The caller preserves native lifetime, serialization and indexing contracts.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).airport);
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Add a wrapping count to the original water field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `water` counter with a field-sized raw load and store, as the original's `c->infrastructure.water += n`."
    )]
    pub(crate) unsafe fn add_water(this: *mut Self, delta: u32) {
        // SAFETY: The caller keeps the native record live and serialized; no reference escapes.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).water);
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Get total sum of all owned track bits (`GetRailTotal`).
    ///
    /// # Safety
    /// The native record is live and serialized throughout this non-reentrant calculation.
    #[allow(
        unsafe_code,
        reason = "Reads each live native `rail` counter with a field-sized raw load, as the original's `std::accumulate` over `rail`."
    )]
    pub(crate) unsafe fn get_rail_total(this: *const Self) -> u32 {
        (RailType::RAILTYPE_BEGIN.to_underlying()..RailType::RAILTYPE_END.to_underlying())
            .fold(0_u32, |total, rt| {
                total.wrapping_add(read_field!(this, rail[usize::from(rt)]))
            })
    }
    /// `GetRoadTotal`.
    ///
    /// # Safety
    /// The native record is live and serialized throughout this non-reentrant calculation.
    #[allow(
        unsafe_code,
        reason = "Calls `get_road_tram_total`, whose contract this function's caller meets, as the original's `GetRoadTramTotal(RTT_ROAD)`."
    )]
    pub(crate) unsafe fn get_road_total(this: *const Self) -> u32 {
        // SAFETY: This function's caller meets `get_road_tram_total`'s contract, which is its own.
        unsafe { crate::company_cmd::get_road_tram_total(this, RoadTramType::RTT_ROAD) }
    }
    /// `GetTramTotal`.
    ///
    /// # Safety
    /// The native record is live and serialized throughout this non-reentrant calculation.
    #[allow(
        unsafe_code,
        reason = "Calls `get_road_tram_total`, whose contract this function's caller meets, as the original's `GetRoadTramTotal(RTT_TRAM)`."
    )]
    pub(crate) unsafe fn get_tram_total(this: *const Self) -> u32 {
        // SAFETY: This function's caller meets `get_road_tram_total`'s contract, which is its own.
        unsafe { crate::company_cmd::get_road_tram_total(this, RoadTramType::RTT_TRAM) }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "CompanyInfrastructure" ["company_economy"] => CompanyInfrastructure {
        rail, road, signal, water, station, airport,
    };
}

/// Test fixture guard over the production [`COMPANY_POOL`].
#[cfg(test)]
pub(crate) mod fixture {
    use super::{COMPANY_POOL, Company};
    use crate::company::CompanyRef;
    use crate::company_type::CompanyID;
    use crate::pool::{PoolCore, PoolDescriptor, RecordPool};

    /// RAII fixture guard over [`COMPANY_POOL`]: requires an empty pool on entry and cleans it
    /// (plus resets assertion credit and restores `assertions` if toggled) on drop.
    pub(crate) struct TestCompanies {
        pool: &'static RecordPool<Company>,
        saved_assertions: Option<bool>,
    }

    impl TestCompanies {
        /// Require an empty [`COMPANY_POOL`] and return a guard that cleans it on drop.
        pub(crate) fn new() -> Self {
            assert_eq!(
                COMPANY_POOL.num_items(),
                0,
                "TestCompanies expects an empty COMPANY_POOL on entry"
            );
            Self {
                pool: &COMPANY_POOL,
                saved_assertions: None,
            }
        }

        /// Require an empty [`COMPANY_POOL`] and enable pool assertions (`checked` credit
        /// tracking) for the guard's lifetime.
        #[expect(
            unsafe_code,
            reason = "toggles assertions on COMPANY_POOL descriptor for tests"
        )]
        pub(crate) fn with_assertions() -> Self {
            let mut guard = Self::new();
            // SAFETY: `COMPANY_POOL` is never freed; test thread owns its thread-local core.
            let desc = unsafe { PoolCore::descriptor(guard.pool.core()) };
            // SAFETY: Single-threaded test access to the descriptor.
            let prev = unsafe { (*desc).assertions };
            // SAFETY: As above.
            unsafe {
                (*desc).assertions = true;
                (*desc).checked = 0;
            }
            guard.saved_assertions = Some(prev);
            guard
        }

        /// Allocate company `id` in [`COMPANY_POOL`] (without `WC_PERFORMANCE_DETAIL`),
        /// apply `edit` to its default record, and return its handle.
        pub(crate) fn add(&mut self, id: CompanyID, edit: impl FnOnce(&mut Company)) -> CompanyRef {
            let record = self
                .pool
                .allocate_at(id, |index| {
                    let mut c = Company {
                        index,
                        ..Default::default()
                    };
                    edit(&mut c);
                    c
                })
                .expect("valid free company slot");
            CompanyRef(record)
        }

        /// Update company `id` in place in [`COMPANY_POOL`] if already live, or allocate it
        /// with defaults modified by `edit` if absent.
        #[expect(
            unsafe_code,
            reason = "updates a live company record in place in a test"
        )]
        pub(crate) fn set_live(id: CompanyID, edit: impl FnOnce(&mut Company)) -> CompanyRef {
            if let Some(existing) = COMPANY_POOL.get_if_valid(id) {
                // SAFETY: Single-threaded test fixture owns `COMPANY_POOL`.
                unsafe { edit(&mut *existing) };
                CompanyRef(existing)
            } else {
                let record = COMPANY_POOL
                    .allocate_at(id, |index| {
                        let mut c = Company {
                            index,
                            ..Default::default()
                        };
                        edit(&mut c);
                        c
                    })
                    .expect("valid free company slot");
                CompanyRef(record)
            }
        }

        /// Delete company `id` from [`COMPANY_POOL`] if live (raw pool deletion, without
        /// `CloseCompanyWindows`, `AI::Release` or `PostDestructor`).
        #[expect(unsafe_code, reason = "deletes a live test company from COMPANY_POOL")]
        pub(crate) fn remove_live(id: CompanyID) {
            if let Some(existing) = COMPANY_POOL.get_if_valid(id) {
                // SAFETY: `existing` is a live item in `COMPANY_POOL`, not read after.
                unsafe { COMPANY_POOL.delete(existing) };
            }
        }

        /// Delete company `id` from this guard's pool if live.
        #[expect(unsafe_code, reason = "deletes a live test company from COMPANY_POOL")]
        pub(crate) fn remove(&mut self, id: CompanyID) {
            if let Some(existing) = self.pool.get_if_valid(id) {
                // SAFETY: `existing` is a live item in `self.pool`, not read after.
                unsafe { self.pool.delete(existing) };
            }
        }

        /// The live record at `id`, or null if absent.
        pub(crate) fn record_live(id: CompanyID) -> *mut Company {
            COMPANY_POOL
                .get_if_valid(id)
                .unwrap_or(std::ptr::null_mut())
        }

        /// The live record at `id`, or null if absent.
        pub(crate) fn record(&self, id: CompanyID) -> *mut Company {
            self.pool.get_if_valid(id).unwrap_or(std::ptr::null_mut())
        }

        /// The pool's mutable descriptor, for a test of the allocation credit.
        #[expect(
            unsafe_code,
            reason = "returns COMPANY_POOL descriptor for allocation credit tests"
        )]
        pub(crate) fn descriptor(&self) -> *mut PoolDescriptor {
            // SAFETY: `COMPANY_POOL` is never freed.
            unsafe { PoolCore::descriptor(self.pool.core()) }
        }
    }

    impl Drop for TestCompanies {
        #[expect(
            unsafe_code,
            reason = "resets checked credit and restores assertions flag on COMPANY_POOL descriptor"
        )]
        fn drop(&mut self) {
            self.pool.clean();
            // SAFETY: `COMPANY_POOL` is never freed; clean up credit and assertions flag.
            let desc = unsafe { PoolCore::descriptor(self.pool.core()) };
            // SAFETY: Single-threaded test teardown of the thread-local core.
            unsafe {
                (*desc).checked = 0;
                if let Some(prev) = self.saved_assertions {
                    (*desc).assertions = prev;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
