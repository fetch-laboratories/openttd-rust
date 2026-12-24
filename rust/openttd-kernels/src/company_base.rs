/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The company record of `company_base.h` and the company pool's statics.
//!
//! `Company` is every member of the original's `CompanyProperties` and `Company` but the AI
//! ones, in one Rust allocation beside the native shell. The shell's constructor creates it
//! and its destructor frees it; the shell binds it at its pool index from the first statement
//! of its constructor to the last of its destructor, so a company ID resolves to its record
//! with loads alone. A company of a savegame preview is a record of its own, with a null
//! `shell`, that no ID resolves to (`saveload/company_sl.rs`). Native code reads the members
//! inline through `Record()`.
//!
//! A record pointer is a live record, serialized by the game-state mutex for the synchronous
//! call. Each field access is one field-sized load or store at the original's observation
//! point; no Rust reference to a record or a copy of one is kept across a call that can
//! rename, delete or reenter. `shell` stays the native identity the remaining native
//! operations (allocation, deletion and the admin messages) take.

use crate::bitmath_func::{clr_bit_size, find_first_bit, set_bit_size};
use crate::company::Finances;
use crate::company_identity::Services as Identity;
use crate::company_type::{CompanyID, CompanyManagerFace, OpenTTDCompany};
use crate::fleet::EngineRenewList;
use crate::gfx_type::Colours;
use crate::group::GroupStatistics;
use crate::industrytype::NativeVec;
use crate::livery::{Livery, LiveryScheme};
use crate::pool::{PoolId, TypedPool};
use crate::rail_type::{RailType, RailTypes};
use crate::raw_field::read_field;
use crate::road_type::{RoadTramType, RoadType, RoadTypes};
use crate::services_assert::native_assert;
use crate::settings_table::CompanySettings;
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::CalendarYear;
use crate::timer_game_economy::EconomyYear;
use crate::vehicle_type::VehicleType;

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
    /// The members of `CompanyProperties` and `Company`, beside the native shell; see the
    /// module's contract.
    "OpenTTDCompanyRecord" ["company_record"] => pub struct Company {
        /// The native shell, which binds this record; null for a load-check record.
        pub shell: *mut OpenTTDCompany => "Company *",
        /// `Company::index`, written once by the shell's constructor; `CompanyID::Invalid()`
        /// for a load-check record.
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
    /// The original's member initialisers, with no shell and the invalid index.
    fn default() -> Self {
        Self {
            shell: std::ptr::null_mut(),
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

/// `UseID(index)` for the vehicle loader.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_free_unit_use(units: *mut FreeUnitIDGenerator, index: u16) {
    FreeUnitIDGeneratorRef(units).use_id(index);
}

/// `ReleaseID(index)` for the vehicle's destructor.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_free_unit_release(units: *mut FreeUnitIDGenerator, index: u16) {
    FreeUnitIDGeneratorRef(units).release_id(index);
}

/// A company shell's record, at the original's member initialisers. The pooled shell's
/// constructor writes `shell` and `index` and binds it.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_company_record_new() -> *mut Company {
    Box::into_raw(Box::default())
}

/// Delete a company shell's record and its strings, after the shell retired it.
///
/// # Safety
/// `record` is a live result of `openttd_rust_company_record_new`, deleted once, after its
/// last access.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and frees a Rust owner"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_company_record_delete(record: *mut Company) {
    // SAFETY: The caller deletes each record exactly once, after its last access.
    unsafe { drop(Box::from_raw(record)) };
}

impl PoolId for CompanyID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// Typed view of the company pool: its slots hold each company's shell and record.
pub(crate) type Pool = TypedPool<CompanyID, Company, OpenTTDCompany>;

/// A table that reaches the company pool's descriptor.
pub(crate) trait CompanyPoolSource {
    /// `_company_pool`, read in place.
    fn company_pool(&self) -> Pool;
}

impl CompanyPoolSource for Pool {
    fn company_pool(&self) -> Pool {
        *self
    }
}

impl CompanyPoolSource for Identity {
    #[expect(unsafe_code, reason = "the table's stable native descriptor member")]
    fn company_pool(&self) -> Pool {
        // SAFETY: The table binds the address of the pool's process-lifetime descriptor.
        unsafe { Pool::from_descriptor(*self.pool) }
    }
}

impl CompanyPoolSource for crate::company::FinanceServices {
    #[expect(unsafe_code, reason = "the table's stable native descriptor member")]
    fn company_pool(&self) -> Pool {
        // SAFETY: As the identity table's.
        unsafe { Pool::from_descriptor(*self.pool) }
    }
}

impl CompanyPoolSource for crate::company::Services {
    fn company_pool(&self) -> Pool {
        self.identity.company_pool()
    }
}

impl CompanyPoolSource for crate::services::Services {
    #[expect(unsafe_code, reason = "borrows the process-lifetime identity table")]
    fn company_pool(&self) -> Pool {
        // SAFETY: `company_identity` returns the process-lifetime company identity table.
        unsafe { &*(self.company_identity)() }.company_pool()
    }
}

/// `Company::Get(index)`: the record at `index`, which the pool asserts is below its extent.
#[expect(unsafe_code, reason = "reads the live pool descriptor")]
pub(crate) fn get(s: &(impl CompanyPoolSource + ?Sized), index: CompanyID) -> *mut Company {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    unsafe { s.company_pool().get(index) }
}

/// `Company::GetIfValid(index)`: the record of a valid company, or `None`. One extent test and
/// one slot load, as the original's `index < first_unused ? data[index] : nullptr`; a company
/// binds its record from the first statement of its constructor to the last of its destructor.
#[expect(unsafe_code, reason = "reads the live pool descriptor slot")]
pub(crate) fn get_if_valid(
    s: &(impl CompanyPoolSource + ?Sized),
    index: CompanyID,
) -> Option<*mut Company> {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    let record = unsafe { s.company_pool().record(index) };
    (!record.is_null()).then_some(record)
}

/// `Company::IsValidID(index)`.
#[expect(unsafe_code, reason = "reads the live pool descriptor")]
pub(crate) fn is_valid_id(s: &(impl CompanyPoolSource + ?Sized), index: CompanyID) -> bool {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    unsafe { s.company_pool().is_valid_id(index) }
}

/// `Company::IsValidAiID(index)`: is this company a valid company, controlled by the computer
/// (a `NoAI` program)?
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn is_valid_ai_id(s: &(impl CompanyPoolSource + ?Sized), index: CompanyID) -> bool {
    get_if_valid(s, index).is_some_and(|c| read_field!(c, is_ai))
}

/// `Company::IsValidHumanID(index)`: is this company a valid company, not controlled by a
/// `NoAI` program? If you know that `index` refers to a valid company, you can use
/// [`is_human_id`] instead.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn is_valid_human_id(s: &(impl CompanyPoolSource + ?Sized), index: CompanyID) -> bool {
    get_if_valid(s, index).is_some_and(|c| !read_field!(c, is_ai))
}

/// `Company::IsHumanID(index)`: is this company a company not controlled by a `NoAI` program?
/// `index` must be a valid company; `Company::Get` asserts that it is in the pool.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn is_human_id(s: &(impl CompanyPoolSource + ?Sized), index: CompanyID) -> bool {
    !read_field!(get(s, index), is_ai)
}

/// `Company::GetNumItems()`.
#[expect(unsafe_code, reason = "reads the live pool descriptor")]
pub(crate) fn get_num_items(s: &(impl CompanyPoolSource + ?Sized)) -> usize {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    unsafe { s.company_pool().num_items() }
}

/// `Company::GetPoolSize()`.
#[expect(unsafe_code, reason = "reads the live pool descriptor")]
pub(crate) fn get_pool_size(s: &(impl CompanyPoolSource + ?Sized)) -> usize {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    unsafe { s.company_pool().pool_size() }
}

/// `Company::CanAllocateItem()`: whether one more company fits, recording the assertion credit
/// in the descriptor as `RustPool::CanAllocate` does.
#[expect(unsafe_code, reason = "updates the live pool descriptor's credit")]
pub(crate) fn can_allocate_item(s: &(impl CompanyPoolSource + ?Sized)) -> bool {
    // SAFETY: The process-lifetime descriptor, mutated only under the game-state mutex.
    unsafe { s.company_pool().can_allocate(1) }
}

/// `Company::Iterate(from)`: each company's record in ascending ID order from `from`. Each
/// step rereads the pool's extent and slots after the previous item's body returned, so a
/// company the body deletes is not visited again.
#[expect(unsafe_code, reason = "iterates the live pool descriptor")]
pub(crate) fn iterate(
    s: &(impl CompanyPoolSource + ?Sized),
    from: usize,
) -> impl Iterator<Item = *mut Company> {
    // SAFETY: The process-lifetime descriptor; each step's reads end before the body runs.
    unsafe { s.company_pool().iter_from(from) }.map(|(_, _, record)| record)
}

/// `Company::GetCompanyRecolourOffset(livery_scheme, use_secondary)`: the offset of the
/// recolour palette of the company's livery for `livery_scheme`.
#[expect(
    unsafe_code,
    reason = "byte-sized loads of the live record's livery colours"
)]
pub(crate) fn get_company_recolour_offset(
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
    #[allow(
        unsafe_code,
        reason = "dereferences the company identity table the shared table returns"
    )]
    pub(crate) fn get(shared: &crate::services::Services, id: CompanyID) -> *mut Self {
        // SAFETY: `company_identity` returns the process-lifetime company identity table.
        let identity = unsafe { &*(shared.company_identity)() };
        crate::company::CompanyRef::get(identity, id).infrastructure()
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

#[cfg(test)]
mod tests;
