/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Service tables C++ fills for Rust and the carriers they pass.
//!
//! Covers `shared_services_table.h`, `services_ffi.h`, `command_services_ffi.h` and
//! `command_cost_table.h`. C++ wrappers are noexcept: environmental failures terminate
//! there. No world reference or borrow crosses a leaf call.
//!
//! Safety contract: a table and the statics it points at outlive every entry; the
//! game-state mutex is held for the entry; and a pointer a slot takes or returns names a
//! live native object for the call. Each `SAFETY` line below cites this contract.
use crate::company_type::{CompanyID, Owner};
use crate::strings_type::{EncodedString, StringID};
use crate::tile_type::TileIndex;

/// Shared scalar result of `TimerGameCalendar::ConvertDateToYMD`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CalendarYmd {
    /// Calendar year.
    pub year: i32,
    /// Zero-based month.
    pub month: u8,
    /// One-based day.
    pub day: u8,
}

/// Native stack-owned command result, including encoded error parameters.
/// Rust only borrows its address and invokes the native operations below.
#[repr(C)]
pub struct CommandCost {
    _private: [u8; 0],
}
/// Opaque native stack capacity; no native field is read, copied or represented.
/// Native compilation pins sufficient size/alignment on every supported platform.
#[repr(C, align(16))]
pub struct CommandCostStorage {
    /// Uninterpreted, uninitialized capacity lent to native lifetime operations.
    pub storage: [std::mem::MaybeUninit<u8>; 128],
}

impl CommandServices {
    /// `CheckOwnership(owner, tile)`, written through the company table's cost table.
    ///
    /// # Safety
    /// `out` is a live native command result borrowed for the call.
    #[allow(
        unsafe_code,
        reason = "dereferences the company table the command table returns"
    )]
    pub(crate) unsafe fn ownership(&self, out: *mut CommandCost, owner: Owner, tile: TileIndex) {
        // SAFETY: The module's contract: `company` returns the process-lifetime company table.
        let company = unsafe { &*(self.company)() };
        crate::company::check_ownership(company, Cost(out, company.cost), owner, tile);
    }
}

/// Synchronous borrowed bytes, including embedded NULs. The producing entry
/// specifies lifetime; no native callback may retain this view after mutation.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ByteSpan {
    /// Readable bytes for the producing entry's specified lifetime.
    pub data: *const u8,
    /// Full byte count; embedded NULs do not terminate the span.
    pub size: usize,
}
impl ByteSpan {
    /// An empty byte span; safe to pass across FFI without allocating.
    pub(crate) const EMPTY: Self = Self {
        data: std::ptr::null(),
        size: 0,
    };
    /// A span over `bytes`, live while they are.
    pub(crate) const fn of(bytes: &[u8]) -> Self {
        Self {
            data: bytes.as_ptr(),
            size: bytes.len(),
        }
    }
    /// The viewed bytes; an empty span may carry a null pointer.
    ///
    /// # Safety
    /// The span denotes live readable bytes for the returned lifetime.
    #[allow(
        unsafe_code,
        reason = "a slice over native bytes whose lifetime the producing entry states"
    )]
    #[must_use]
    pub unsafe fn bytes<'a>(self) -> &'a [u8] {
        // SAFETY: The caller's obligation: the span denotes live readable bytes for
        // the returned lifetime.
        unsafe { ffi_slice(self.data, self.size) }
    }
    /// Byte equality of two live spans, as `std::string` or `std::string_view` `==`.
    #[allow(
        unsafe_code,
        reason = "slices over native bytes, live for the producing entry"
    )]
    pub(crate) fn same_bytes(self, other: Self) -> bool {
        self.size == other.size
            // SAFETY: The module's contract: both spans name live readable bytes for
            // the producing entry.
            && unsafe { ffi_slice(self.data, self.size) == ffi_slice(other.data, other.size) }
    }
    /// `Utf8StringLength` of a live span.
    #[expect(
        unsafe_code,
        reason = "a slice over native bytes, live for the producing entry"
    )]
    pub(crate) fn utf8_string_length(self) -> usize {
        // SAFETY: The module's contract: the span names live readable bytes for the
        // producing entry.
        crate::string_func::utf8_string_length(unsafe { self.bytes() })
    }
}

pub use crate::game_state::ffi_slice;
pub(crate) use crate::game_state::ffi_slice_mut;
pub(crate) use crate::services_assert::shared;

crate::abi::service_table! {
    fn abi_service_table;
    /// Copied immutable command-result operations.
    ///
    /// Every input/output denotes a live native object for this call; C++ owns construction,
    /// storage and destruction. Moves and additions use the original native implementation
    /// without snapshots.
    #[derive(Clone, Copy)]
    "OpenTTDCommandCostServices" ["command_cost"] => pub struct CommandCostServices {
        /// `AddCost(CommandCost &&)`: add the moved result, keeping the first error.
        pub add: extern "C" fn(*mut CommandCost, *mut CommandCost),
        /// `AddCost(Money)`, with `Money`'s saturation.
        pub amount: extern "C" fn(*mut CommandCost, i64),
        /// `std::construct_at` of a `CommandCost` in pinned opaque stack storage.
        pub construct: unsafe extern "C" fn(*mut CommandCostStorage) -> *mut CommandCost,
        /// `std::destroy_at` of the `CommandCost` `construct` began.
        pub destroy: unsafe extern "C" fn(*mut CommandCost),
        /// The bytes of `GetEncodedMessage()`, until the result changes.
        pub encoded_message: extern "C" fn(*const CommandCost) -> ByteSpan,
        /// `CommandCost(msg)`, including `INVALID_STRING_ID`.
        pub error: extern "C" fn(*mut CommandCost, u32),
        /// `CommandCost(msg, extra_msg)`.
        pub error_extra: extern "C" fn(*mut CommandCost, u32, u32),
        /// `GetErrorMessage()`.
        pub error_message: extern "C" fn(*const CommandCost) -> u32,
        /// `SetErrorOwner(owner)`.
        pub error_owner: extern "C" fn(*mut CommandCost, crate::company_type::Owner),
        /// `CommandCostWithParam(str, value)`.
        pub error_param: extern "C" fn(*mut CommandCost, u32, u64),
        /// `GetExpensesType()`; read only for a nonzero successful execution.
        pub expense: extern "C" fn(*const CommandCost) -> crate::economy_type::ExpensesType,
        /// `CommandCost(ex_t, cst)`, with `Money`'s saturation.
        pub expense_money: extern "C" fn(*mut CommandCost, u8, i64),
        /// `GetExtraErrorMessage()`.
        pub extra_error_message: extern "C" fn(*const CommandCost) -> u32,
        /// `GetErrorOwner()`.
        pub get_error_owner: extern "C" fn(*const CommandCost) -> CompanyID,
        /// `MakeError(message)`.
        pub make_error: extern "C" fn(*mut CommandCost, u32),
        /// `GetCost()`.
        pub money: extern "C" fn(*const CommandCost) -> i64,
        /// `CommandCost &operator=(CommandCost &&)`: move every field, including encoded
        /// parameters.
        pub move_cost: extern "C" fn(*mut CommandCost, *mut CommandCost),
        /// `SetEncodedMessage(message)` of the encoded bytes.
        pub set_encoded_message: extern "C" fn(*mut CommandCost, ByteSpan),
        /// `Succeeded()`.
        pub success: extern "C" fn(*const CommandCost) -> bool,
        /// `CommandCost()`: a successful result of no cost.
        pub zero: extern "C" fn(*mut CommandCost),
    }
    /// Ordinary direct commands.
    ///
    /// Native result storage retains complete errors and parameters; owner accesses must end
    /// before a command can reenter Rust. Pointer callbacks require live caller-owned costs
    /// and, when nonnull, a live native train. They neither retain nor free those pointers.
    #[derive(Clone, Copy)]
    "OpenTTDCommandServices" ["command_services"] => pub struct CommandServices {
        /// `GetCommandFlags(cmd)`, as its base integer.
        pub command_flags: extern "C" fn(u8) -> u16,
        /// `GetCommandName`: the command's name in the native traits table.
        pub command_name: extern "C" fn(u8) -> ByteSpan = crate::test_tables::command_name,
        /// `GetCommandType(cmd)`.
        pub command_type: extern "C" fn(u8) -> u8,
        /// `IsValidCommand(cmd)`.
        pub command_valid: extern "C" fn(u8) -> bool,
        /// `GetRustCompanyServices`: the company table.
        pub company: extern "C" fn() -> *const crate::company::Services,
        /// `GetRustCommandCostServices()`: the `CommandCost` table.
        pub cost: &'static CommandCostServices = &crate::test_tables::COMMAND_COSTS,
        /// `GetRustCompanyFinanceServices()`: the company finance table.
        pub finance: &'static crate::company::FinanceServices = &crate::test_tables::FINANCE,
        /// `DirtyCompanyInfrastructureWindows(company)`.
        pub infrastructure_dirty: extern "C" fn(u8),
        /// `GetRustLandscapeCommandServices`: the landscape command table.
        pub landscape_commands: extern "C" fn() -> *const crate::landscape_cmd::LandscapeServices,
        /// `GetRustSharedServices()`: the shared table.
        pub shared: &'static Services = &crate::test_tables::SHARED,
    }
    /// Immutable call table supplied by the game (or isolated test world).
    ///
    /// No global registration or game symbol imports are needed by standalone Cargo binaries.
    /// The function addresses outlive the component invocation; callbacks do not
    /// throw; world operations may reenter after owner accesses end. Output pointers are
    /// borrowed for that call only. Map predicates take a `TileIndex` value and return the
    /// accessor's underlying type.
    #[derive(Clone, Copy)]
    "OpenTTDSharedServices" ["shared"] => pub struct Services {
        /// Native `std::bad_variant_access` of `std::get`; it does not return.
        pub bad_variant_access: extern "C" fn(),
        /// `GetRustCompanyIdentityServices`: the company identity table, resolved lazily to avoid
        /// native static-init cycles.
        pub company_identity: extern "C" fn() -> *const crate::company_identity::Services,
        /// `_local_company`, read at the original's observation point.
        pub local_company: extern "C" fn() -> u8,
        /// `_rust_map`: the map's storage, loaded at each observation.
        pub map: *mut crate::map::MapStorage,
        /// `_rust_movement_services`: the movement owner table.
        pub movement: *const crate::movement::MovementServices,
        /// Native `NOT_REACHED`.
        pub not_reached: extern "C" fn(*const u8, usize, u32),
        /// `GetPbsServices`: the path reservation table.
        pub pbs_services: extern "C" fn(*const Services) -> *const crate::pbs::PbsServices,
        /// The variables of `rev.h`: a record constant for the process, read through
        /// [`crate::rev::revision`]. It retires with the generated `rev.cpp`.
        pub revision: extern "C" fn() -> *const crate::rev::RevisionVariables,
        /// `GetRustRoadCommandServices`: the road command table.
        pub road_commands: extern "C" fn() -> *const crate::road_cmd::RoadCommandServices,
        /// `_local_company = company`.
        pub set_local_company_id: extern "C" fn(u8),
        /// The snow line table: `DestroySnowLine`.
        pub snow_line_support: crate::snow_line::Support = crate::snow_line::Support {
            create: crate::test_tables::unreachable0,
            destroy: crate::test_tables::unreachable1,
        },
        /// The sprite-group table, `GetRustSpriteGroupServices()`.
        pub sprite_groups: extern "C" fn() -> *const crate::newgrf_spritegroup::Services,
        /// `GetRustStationCatchmentServices`: the station catchment table.
        pub station_catchment: extern "C" fn() -> *const crate::station::CatchmentServices,
        /// `GetRustStationCommandServices`: the station command table.
        pub station_commands: extern "C" fn() -> *const crate::station_cmd::CommandServicesTable,
        /// `&_station_pool.descriptor`: the station pool's descriptor, Rust's own record.
        pub station_pool: *const *const crate::pool::PoolDescriptor,
        /// `GetRustTypeAvailabilityServices`: the type availability table.
        pub type_availability: extern "C" fn() -> *const crate::type_availability::Services,
        /// `&_vehicle_pool.descriptor`: the vehicle pool's descriptor, Rust's own record.
        pub vehicle_pool: *const *const crate::pool::PoolDescriptor,
        /// `GetRustVehicleServices`: the vehicle table, resolved lazily to avoid native static-init
        /// cycles.
        pub vehicles: extern "C" fn() -> *const crate::vehicle::VehicleServices,
        /// `GetRustWaterGroundServices`: the water table, resolved lazily to avoid native
        /// static-init cycles.
        pub water_services: extern "C" fn() -> *const crate::water::WaterServices,
    }
}
/// `GetFoundationSlope` result: height and slope after the tile's foundation.
#[repr(C)]
pub struct FoundationSlope {
    /// Height of the foundation.
    pub z: i32,
    /// Slope after applying the foundation.
    pub slope: crate::slope_type::Slope,
}
impl Services {
    /// `Map::LogY()`, including before the first allocation.
    #[allow(unsafe_code, reason = "a field-sized load of the map's static")]
    pub(crate) fn map_log_y(&self) -> u32 {
        // SAFETY: The module's contract: `map` names the process-lifetime map record.
        unsafe { (*self.map).log_y }
    }
    /// `Map::Size()`, loaded at the observation point.
    #[allow(unsafe_code, reason = "a field-sized load of the map's static")]
    pub(crate) fn map_size(&self) -> u32 {
        // SAFETY: The module's contract: `map` names the process-lifetime map record.
        unsafe { (*self.map).size }
    }
    /// The vehicle table.
    #[expect(
        unsafe_code,
        reason = "a reference to the process-lifetime vehicle table"
    )]
    pub(crate) fn vehicles(&self) -> &'static crate::vehicle::VehicleServices {
        // SAFETY: The module's contract: C++ returns the process-lifetime table.
        unsafe { &*(self.vehicles)() }
    }

    /// The sprite-group table.
    #[allow(
        unsafe_code,
        reason = "a reference to the process-lifetime sprite-group table"
    )]
    pub(crate) fn sprite_groups(&self) -> &crate::newgrf_spritegroup::Services {
        // SAFETY: C++ returns the process-lifetime sprite-group table; a test's stand-in
        // lives for the test process.
        unsafe { &*(self.sprite_groups)() }
    }

    /// Capture `Map::LogX()` and native `TileAdd` policy for a synchronous entry.
    #[must_use]
    #[allow(unsafe_code, reason = "field-sized loads of the map's static")]
    pub fn map(&self) -> crate::map_func::Map {
        // SAFETY: The module's contract: `map` names the process-lifetime map record;
        // no map reset, load or mutex yield runs while the entry uses its dimensions.
        unsafe { crate::map::MapStorage::dimensions(self.map) }
    }
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDCommandCostStorage" ["probe"] => crate::services::CommandCostStorage {
        storage,
    };
    "OpenTTDFoundationSlope" ["landscape"] => FoundationSlope {
        z,
        slope,
    };
    "OpenTTDByteSpan" ["industry"] => ByteSpan {
        data,
        size,
    };
    "LandscapeType" ["maintenance"] => crate::landscape_type::LandscapeType {
    };
}

/// `crate::test_tables::SHARED` over this thread's map, without companies or a local company.
#[cfg(test)]
#[must_use]
pub fn fixture() -> Services {
    extern "C" fn local_company() -> u8 {
        u8::MAX
    }
    Services {
        company_identity: crate::test_kit::no_companies,
        local_company,
        map: crate::map_func::fixture::statics(),
        ..crate::test_tables::SHARED
    }
}

/// A live native `CommandCost` borrowed for the synchronous entry.
#[derive(Clone, Copy)]
pub struct Cost<'a>(
    pub(crate) *mut CommandCost,
    pub(crate) &'a CommandCostServices,
);
impl Cost<'_> {
    /// `CommandCost()`: a successful result of no cost.
    pub(crate) fn zero(self) {
        (self.1.zero)(self.0);
    }
    /// `success ? CommandCost() : CMD_ERROR`.
    pub(crate) fn succeed_if(self, success: bool) {
        if success {
            self.zero();
        } else {
            crate::command_func::cmd_error(self);
        }
    }
    /// `CommandCost(msg)`: an error with a message.
    pub(crate) fn error(self, msg: StringID) {
        (self.1.error)(self.0, msg.base());
    }
    /// `CommandCost(msg, extra_msg)`: an error with an extra message.
    pub(crate) fn error_extra(self, msg: StringID, extra_msg: StringID) {
        (self.1.error_extra)(self.0, msg.base(), extra_msg.base());
    }
    /// `std::move(GetEncodedMessage())`: the encoded message, which the result no longer has.
    #[expect(unsafe_code, reason = "borrows the bytes of the live result")]
    pub(crate) fn take_encoded_message(self) -> EncodedString {
        // SAFETY: The result lives, and the borrow ends with the copy.
        let message = unsafe { (self.1.encoded_message)(self.0).bytes() };
        let message = EncodedString::from_native(message);
        self.set_encoded_message(&EncodedString::default());
        message
    }
    /// `SetEncodedMessage(message)`.
    pub(crate) fn set_encoded_message(self, message: &EncodedString) {
        (self.1.set_encoded_message)(self.0, message.span());
    }
    /// `CommandCost(EXPENSES_CONSTRUCTION, cost)`.
    pub(crate) fn set(self, money: i64) {
        (self.1.expense_money)(
            self.0,
            crate::economy_type::ExpensesType::EXPENSES_CONSTRUCTION.to_underlying(),
            money,
        );
    }
    /// `CommandCost(expense, money)`.
    pub(crate) fn expense_money(self, expense: crate::economy_type::ExpensesType, money: i64) {
        (self.1.expense_money)(self.0, expense.to_underlying(), money);
    }
    /// `AddCost(Money)`.
    pub(crate) fn add_cost(self, money: i64) {
        (self.1.amount)(self.0, money);
    }
    /// `AddCost(CommandCost &&)`.
    pub(crate) fn add_cost_from(self, other: Self) {
        (self.1.add)(self.0, other.0);
    }
    /// `CommandCost &operator=(CommandCost &&)`: move every field of `other` into this result.
    pub(crate) fn take(self, other: Self) {
        (self.1.move_cost)(self.0, other.0);
    }
    /// `MakeError(message)`.
    pub(crate) fn make_error(self, message: StringID) {
        (self.1.make_error)(self.0, message.base());
    }
    /// `Succeeded()`.
    #[must_use]
    pub fn succeeded(self) -> bool {
        (self.1.success)(self.0)
    }
    /// `Failed()`.
    pub(crate) fn failed(self) -> bool {
        !(self.1.success)(self.0)
    }
    /// `GetErrorMessage()`.
    pub(crate) fn get_error_message(self) -> StringID {
        StringID::from_base((self.1.error_message)(self.0))
    }
    /// `GetExtraErrorMessage()`.
    pub(crate) fn get_extra_error_message(self) -> StringID {
        StringID::from_base((self.1.extra_error_message)(self.0))
    }
    /// `GetErrorOwner()`.
    pub(crate) fn get_error_owner(self) -> CompanyID {
        (self.1.get_error_owner)(self.0)
    }
    /// `GetCost()`.
    #[must_use]
    pub fn get_cost(self) -> i64 {
        (self.1.money)(self.0)
    }
}
/// Command checks that write their result into a `Cost`, whose native slot is live for
/// the synchronous entry. Each resolves `command.company` once for callers that hold
/// only the command table.
impl Cost<'_> {
    /// `CheckTileOwnership(tile)`.
    #[allow(
        unsafe_code,
        reason = "dereferences the company table the command table returns"
    )]
    pub(crate) fn tile_ownership(self, command: &CommandServices, tile: TileIndex) {
        // SAFETY: The module's contract: `command.company` returns the process-lifetime
        // company table.
        let company = unsafe { &*(command.company)() };
        crate::company::check_tile_ownership(company, self, tile);
    }
    /// `CheckOwnership(owner, tile)`.
    #[allow(
        unsafe_code,
        reason = "dereferences the company table the command table returns"
    )]
    pub(crate) fn ownership(self, command: &CommandServices, owner: Owner, tile: TileIndex) {
        // SAFETY: The module's contract: `command.company` returns the process-lifetime
        // company table.
        let company = unsafe { &*(command.company)() };
        crate::company::check_ownership(company, self, owner, tile);
    }
    /// `EnsureNoVehicleOnGround(tile)`.
    pub(crate) fn no_vehicle(self, command: &CommandServices, tile: TileIndex) {
        command.no_vehicle(self.0, tile);
    }
}
