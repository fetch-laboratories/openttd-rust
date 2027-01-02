/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Service tables C++ fills for Rust and the carriers they pass.
//!
//! Covers `shared_services_table.h`, `services_ffi.h`, and `command_services_ffi.h`.
//! C++ wrappers are noexcept: environmental failures terminate there. No world
//! reference or borrow crosses a leaf call.
//!
//! Safety contract: a table and the statics it points at outlive every entry; the
//! game-state mutex is held for the entry; and a pointer a slot takes or returns names a
//! live native object for the call. Each `SAFETY` line below cites this contract.
use crate::command_type::CommandCost;
use crate::company_type::Owner;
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

impl CommandServices {
    /// `CheckOwnership(owner, tile)`.
    #[expect(
        unsafe_code,
        reason = "dereferences the company table the command table returns"
    )]
    pub(crate) fn ownership(&self, out: &mut CommandCost, owner: Owner, tile: TileIndex) {
        // SAFETY: The module's contract: `company` returns the process-lifetime company table.
        let company = unsafe { &*(self.company)() };
        crate::company::check_ownership(company, out, owner, tile);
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
    /// Ordinary direct commands.
    ///
    /// Owner accesses must end before a command can reenter Rust. Pointer callbacks
    /// neither retain nor free caller-owned pointers.
    #[derive(Clone, Copy)]
    "OpenTTDCommandServices" ["command_services"] => pub struct CommandServices {
        /// `GetRustCompanyServices`: the company table.
        pub company: extern "C" fn() -> *const crate::company::Services,
        /// `GetRustCompanyFinanceServices()`: the company finance table.
        pub finance: &'static crate::company::FinanceServices = &crate::test_tables::FINANCE,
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
impl Services {
    /// `Map::LogY()`, including before the first allocation.
    #[allow(unsafe_code, reason = "a field-sized load of the map's static")]
    pub(crate) fn map_log_y(&self) -> u32 {
        // SAFETY: The module's contract: `map` names the process-lifetime map record.
        unsafe { (*self.map).log_y }
    }
    /// `Map::Size()`, loaded at the observation point.
    #[allow(unsafe_code, reason = "a field-sized load of the map's static")]
    #[must_use]
    pub fn map_size(&self) -> u32 {
        // SAFETY: The module's contract: `map` names the process-lifetime map record.
        unsafe { (*self.map).size }
    }
    /// The vehicle table.
    #[expect(
        unsafe_code,
        reason = "a reference to the process-lifetime vehicle table"
    )]
    #[must_use]
    pub fn vehicles(&self) -> &'static crate::vehicle::VehicleServices {
        // SAFETY: The module's contract: C++ returns the process-lifetime table.
        unsafe { &*(self.vehicles)() }
    }

    /// The command table, via the process-lifetime station command table.
    #[expect(
        unsafe_code,
        reason = "a reference to the process-lifetime command table"
    )]
    #[must_use]
    pub(crate) fn command_services(&self) -> &'static CommandServices {
        // SAFETY: The module's contract: C++ returns the process-lifetime station command table,
        // whose `command` pointer names the process-lifetime command table.
        unsafe { &*(&*(self.station_commands)()).command }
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
