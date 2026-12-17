/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The service tables C++ fills for Rust (`shared_services_table.h`, `services_ffi.h`,
//! `command_services_ffi.h` and `command_cost_ffi.h`) and the carriers they pass. C++
//! wrappers are noexcept: environmental failures terminate there. No world reference or
//! borrow crosses a leaf call.
//!
//! Safety contract: a table and the statics it points at outlive every entry; the
//! game-state mutex is held for the entry; and a pointer a slot takes or returns names a
//! live native object for the call. Each `SAFETY` line below cites this contract.
use crate::company_type::Owner;
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use std::ffi::c_void;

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
/// Copied immutable command-result operations. Every input/output denotes a live
/// native object for this call; C++ owns construction, storage and destruction.
/// Moves and additions use the original native implementation without snapshots.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CommandCostServices {
    /// `AddCost(CommandCost &&)`: add the moved result, keeping the first error.
    pub add: extern "C" fn(*mut CommandCost, *mut CommandCost),
    /// `AddCost(Money)`, with `Money`'s saturation.
    pub amount: extern "C" fn(*mut CommandCost, i64),
    /// `std::construct_at` of a `CommandCost` in pinned opaque stack storage.
    pub construct: unsafe extern "C" fn(*mut CommandCostStorage) -> *mut CommandCost,
    /// `std::destroy_at` of the `CommandCost` `construct` began.
    pub destroy: unsafe extern "C" fn(*mut CommandCost),
    /// `RustEncodeOwnedBy`: `CheckOwnership`'s owned-by error parameters, after its
    /// local-company decision.
    pub encode_owned_by:
        extern "C" fn(*mut CommandCost, crate::company_type::Owner, crate::tile_type::TileIndex),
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

/// Ordinary direct commands. Native result storage retains complete errors and
/// parameters; owner accesses must end before a command can reenter Rust.
/// Pointer callbacks require live caller-owned costs and, when nonnull, a live
/// native train. They neither retain nor free those pointers.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CommandServices {
    /// `GetCommandFlags(cmd)`, as its base integer.
    pub command_flags: extern "C" fn(u8) -> u16,
    /// `GetCommandName`: the command's name in the native traits table.
    pub command_name: extern "C" fn(u8) -> ByteSpan,
    /// `GetCommandType(cmd)`.
    pub command_type: extern "C" fn(u8) -> u8,
    /// `IsValidCommand(cmd)`.
    pub command_valid: extern "C" fn(u8) -> bool,
    /// `GetRustCompanyServices`: the company table.
    pub company: extern "C" fn() -> *const crate::company::Services,
    /// `GetRustCommandCostServices()`: the `CommandCost` table.
    pub cost: &'static CommandCostServices,
    /// `ShowErrorMessage(summary_msg, x, y, cc)` for a failed result at pixel coordinates,
    /// with the encoded summary.
    pub error_message: extern "C" fn(ByteSpan, i32, i32, *const CommandCost),
    /// `ShowEstimatedCostOrIncome`.
    pub estimate: extern "C" fn(i64, i32, i32),
    /// `GetRustCompanyFinanceServices()`: the company finance table.
    pub finance: &'static crate::company::FinanceServices,
    /// `DirtyCompanyInfrastructureWindows(company)`.
    pub infrastructure_dirty: extern "C" fn(u8),
    /// `GetRustLandscapeCommandServices`: the landscape command table.
    pub landscape_commands: extern "C" fn() -> *const crate::landscape_cmd::LandscapeServices,
    /// `GetRustRailMapServices()`: the rail map table, for `UpdateSignalsInBuffer`.
    pub rail_map: &'static RailMapServices,
    /// `GetRustSharedServices()`: the shared table.
    pub shared: &'static Services,
    /// `_shift_pressed`.
    pub shift_pressed: extern "C" fn() -> bool,
    /// `GetRustSignalServices()`: the signal table.
    pub signals: &'static crate::signal::SignalServices,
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
#[derive(Clone, Copy)]
pub struct ByteSpan {
    /// Readable bytes for the producing entry's specified lifetime.
    pub data: *const u8,
    /// Full byte count; embedded NULs do not terminate the span.
    pub size: usize,
}
impl ByteSpan {
    /// The viewed bytes; an empty span may carry a null pointer.
    ///
    /// # Safety
    /// The span denotes live readable bytes for the returned lifetime.
    #[allow(
        unsafe_code,
        reason = "a slice over native bytes whose lifetime the producing entry states"
    )]
    pub(crate) unsafe fn bytes<'a>(self) -> &'a [u8] {
        if self.size == 0 {
            &[]
        } else {
            // SAFETY: The caller's obligation: the span denotes live readable bytes for
            // the returned lifetime.
            unsafe { std::slice::from_raw_parts(self.data, self.size) }
        }
    }
    /// Byte equality of two live spans, as `std::string` or `std::string_view` `==`.
    #[allow(
        unsafe_code,
        reason = "slices over native bytes, live for the producing entry"
    )]
    pub(crate) fn same_bytes(self, other: Self) -> bool {
        self.size == other.size
            && (self.size == 0
                // SAFETY: The module's contract: both spans name live readable bytes for
                // the producing entry.
                || unsafe {
                    std::slice::from_raw_parts(self.data, self.size)
                        == std::slice::from_raw_parts(other.data, other.size)
                })
    }
}

/// Opaque native `Train` shell; never dereferenced in Rust.
#[repr(C)]
pub struct Train {
    _private: [u8; 0],
}

/// Canonical immutable world settings shared by owner tables.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EnvironmentServices {
    /// Scenario editor mode.
    pub editor: extern "C" fn() -> bool,
    /// Construction freeform edges.
    pub freeform_edges: extern "C" fn() -> bool,
}

/// Immutable call table supplied by the game (or isolated test world). No global
/// registration or game symbol imports are needed by standalone Cargo binaries.
/// The context and function addresses outlive the component invocation; callbacks
/// do not throw; world operations may reenter after owner accesses end. Output
/// pointers are borrowed for that call only.
/// Map predicates take a `TileIndex` value and return the accessor's underlying type.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Services {
    // The entry's context and random draw.
    /// Opaque context for test fixtures; production leaves ignore it.
    pub context: *mut c_void,
    /// `Random()`, including its debug logging; the context is the fixtures'.
    pub random: extern "C" fn(*mut c_void) -> u32,
    // Tables of other owners.
    /// `GetRustCommandPostServices`: the command post table.
    pub command_post: extern "C" fn() -> &'static crate::command_post::Services,
    /// `GetRustCompanyIdentityServices`: the company identity table, resolved lazily to avoid
    /// native static-init cycles.
    pub company_identity: extern "C" fn() -> *const crate::company_identity::Services,
    /// `_rust_map_statics`: the `Tile` and `Map` statics, loaded at each observation.
    pub map: *const crate::map_func::MapStatics,
    /// `_rust_movement_services`: the movement owner table.
    pub movement: *const crate::movement::MovementServices,
    /// `_rust_newgrf_specs`: the `NewGRF` specification tables, read through `specs`.
    pub newgrf_specs: *const crate::newgrf_specs::Specs,
    /// `GetPbsServices`: the path reservation table.
    pub pbs_services: extern "C" fn(*const Services) -> *const crate::pbs::PbsServices,
    /// `GetRustRoadCommandServices`: the road command table.
    pub road_commands: extern "C" fn() -> *const crate::road_cmd::RoadCommandServices,
    /// `GetRustRoadStopServices`: the road stop table.
    pub road_stops: extern "C" fn() -> *const crate::road_stop::RoadStopServices,
    /// `_rust_setting_addresses`: the settings' addresses; values are loaded at their
    /// observation points.
    pub settings: *const crate::settings_type::SettingAddresses,
    /// The snow line table: `DestroySnowLine`.
    pub snow_line_support: crate::snow_line::Support,
    /// `GetRustStationCatchmentServices`: the station catchment table.
    pub station_catchment: extern "C" fn() -> *const crate::station::CatchmentServices,
    /// `GetRustStationCommandServices`: the station command table.
    pub station_commands: extern "C" fn() -> *const crate::station_cmd::CommandServicesTable,
    /// `_rust_translation_tables`: the leaves of the four `NewGRF` translation tables.
    pub translation_tables: *const crate::newgrf_translation::Tables,
    /// `GetRustTypeAvailabilityServices`: the type availability table.
    pub type_availability: extern "C" fn() -> *const crate::type_availability::Services,
    /// `GetRustWaterGroundServices`: the water table, resolved lazily to avoid native
    /// static-init cycles.
    pub water_services: extern "C" fn() -> *const crate::water::WaterServices,
    // Companies.
    /// `Company::IsValidHumanID(company)`.
    pub company_human: extern "C" fn(u8) -> bool,
    /// `Company::IsValidID(company)`.
    pub company_valid: extern "C" fn(u8) -> bool,
    /// `_current_company`, read at the original's observation point.
    pub current_company: extern "C" fn() -> u8,
    /// `_local_company`, read at the original's observation point.
    pub local_company: extern "C" fn() -> u8,
    /// The ID of the first company of `Company::Iterate(from)`, or 255 past the end.
    pub next_company: extern "C" fn(u8) -> u8,
    /// `_local_company = company`.
    pub set_local_company_id: extern "C" fn(u8),
    // Game state and settings, read as values.
    /// `AutoslopeEnabled()`.
    pub autoslope: extern "C" fn() -> bool,
    /// `_settings_game.construction.build_on_slopes`.
    pub build_on_slopes: extern "C" fn() -> bool,
    /// `CargoSpec::Get(cargo)->name`.
    pub cargo_name: extern "C" fn(u8) -> u32,
    /// `_settings_client.sound.disaster`.
    pub disaster_sound: extern "C" fn() -> bool,
    /// `_settings_game.pf.forbid_90_deg`.
    pub forbid_90_deg: extern "C" fn() -> bool,
    /// `_cheats.no_jetcrash.value`.
    pub no_jetcrash: extern "C" fn() -> bool,
    /// `_settings_game.vehicle.plane_crashes`.
    pub plane_crashes: extern "C" fn() -> u8,
    /// `_settings_game.vehicle.plane_speed`.
    pub plane_speed: extern "C" fn() -> u8,
    /// `EconomyIsInRecession()`.
    pub recession: extern "C" fn() -> bool,
    /// `_settings_game.order.serviceathelipad`.
    pub service_at_helipad: extern "C" fn() -> bool,
    /// `_settings_game.station.serve_neutral_industries`.
    pub station_serve_neutral: extern "C" fn() -> bool,
    /// `TimerGameTick::counter`.
    pub tick_counter: extern "C" fn() -> u64,
    // Map reads and writes.
    /// `ApplyFoundationToSlope`, returning the height added and the modified slope.
    pub apply_foundation:
        extern "C" fn(crate::slope_type::Foundation, crate::slope_type::Slope) -> FoundationSlope,
    /// `GetBridgeSpec(GetBridgeType(tile))->speed`.
    pub bridge_speed: extern "C" fn(u32) -> u16,
    /// `ClearBridgeMiddle`.
    pub clear_bridge_middle: extern "C" fn(u32),
    /// `GetDepotIndex`.
    pub depot_index: extern "C" fn(u32) -> u16,
    /// `GetIndustryGfx`, with its tile-type assertion and its translation through the
    /// industry tile overrides, which have no Rust port (#565).
    pub industry_gfx: extern "C" fn(u32) -> u16,
    /// `MakeShore`.
    pub make_shore: extern "C" fn(u32),
    /// `MakeSnow(tile, density)`.
    pub make_snow: extern "C" fn(u32, u32),
    /// `Map::MaxX()`.
    pub map_max_x: extern "C" fn() -> u32,
    /// `Map::MaxY()`.
    pub map_max_y: extern "C" fn() -> u32,
    /// `SetFence(t, side, h)`.
    pub set_fence: extern "C" fn(u32, crate::direction_type::DiagDirection, u32),
    /// `SetTileOwner(tile, owner)`.
    pub set_tile_owner: extern "C" fn(u32, u8),
    /// `SetTropicZone`.
    pub set_tropic_zone: extern "C" fn(u32, u8),
    /// `GetTileMaxZ(tile)`.
    pub tile_max_z: extern "C" fn(u32) -> i32,
    /// `GetTileSlope`.
    pub tile_slope: extern "C" fn(u32) -> u8,
    /// `IsValidTile(tile)`.
    pub tile_valid: extern "C" fn(u32) -> bool,
    /// `GetTileZ`.
    pub tile_z: extern "C" fn(u32) -> i32,
    /// `GetTownIndex(tile)`.
    pub town_index: extern "C" fn(u32) -> u16,
    // Rail types.
    /// `RailTypeInfo::acceleration_type`.
    pub rail_type_acceleration_type: extern "C" fn(*const crate::rail::RailTypeInfo) -> u8,
    /// `RailTypeInfo::badges`.
    pub rail_type_badges:
        extern "C" fn(*const crate::rail::RailTypeInfo) -> crate::newgrf_specs::BadgeSpan,
    /// `RailTypeInfo::compatible_railtypes`.
    pub rail_type_compatible_railtypes: extern "C" fn(*const crate::rail::RailTypeInfo) -> u64,
    /// `RailTypeInfo::cost_multiplier`.
    pub rail_type_cost_multiplier: extern "C" fn(*const crate::rail::RailTypeInfo) -> u16,
    /// `RailTypeInfo::curve_speed`.
    pub rail_type_curve_speed: extern "C" fn(*const crate::rail::RailTypeInfo) -> u8,
    /// `RailTypeInfo::flags`.
    pub rail_type_flags: extern "C" fn(*const crate::rail::RailTypeInfo) -> u8,
    /// `GetRailTypeInfo`, retaining its assertion.
    pub rail_type_info:
        extern "C" fn(crate::rail_type::RailType) -> *const crate::rail::RailTypeInfo,
    /// `RailTypeInfo::introduces_railtypes`.
    pub rail_type_introduces_railtypes: extern "C" fn(*const crate::rail::RailTypeInfo) -> u64,
    /// `RailTypeInfo::introduction_date`.
    pub rail_type_introduction_date: extern "C" fn(*const crate::rail::RailTypeInfo) -> i32,
    /// `RailTypeInfo::introduction_required_railtypes`.
    pub rail_type_introduction_required_railtypes:
        extern "C" fn(*const crate::rail::RailTypeInfo) -> u64,
    /// `RailTypeInfo::label`.
    pub rail_type_label: extern "C" fn(*const crate::rail::RailTypeInfo) -> u32,
    /// `RailTypeInfo::maintenance_multiplier`.
    pub rail_type_maintenance_multiplier: extern "C" fn(*const crate::rail::RailTypeInfo) -> u16,
    /// `RailTypeInfo::max_speed`.
    pub rail_type_max_speed: extern "C" fn(*const crate::rail::RailTypeInfo) -> u16,
    /// `RailTypeInfo::powered_railtypes`.
    pub rail_type_powered_railtypes: extern "C" fn(*const crate::rail::RailTypeInfo) -> u64,
    // Road.
    /// `GetAnyRoadBits(tile, rtt, straight_tunnel_bridge_entrance)`.
    pub road_bits: extern "C" fn(u32, u8, bool) -> u8,
    /// `HasPowerOnRoad(enginetype, tiletype)`.
    pub road_powered: extern "C" fn(u8, u8) -> bool,
    /// `SetCrossingReservation(tile, b)`.
    pub set_crossing_reserved: extern "C" fn(u32, bool),
    /// `SetRoadBits(tile, r, rtt)`.
    pub set_road_bits: extern "C" fn(u32, u8, u8),
    /// `SetDisallowedRoadDirections(tile, drd)`.
    pub set_road_directions: extern "C" fn(u32, u8),
    /// `SetRoadOwner(tile, rtt, o)`.
    pub set_road_owner: extern "C" fn(u32, u8, u8),
    /// `SetRoadType(tile, rtt, rt)`.
    pub set_road_type: extern "C" fn(u32, u8, u8),
    // Stations and waypoints.
    /// `BaseStation::Get(station)`.
    pub base_station: extern "C" fn(u16) -> *mut crate::station::BaseStation,
    /// `for (Station *st : Station::Iterate())`, visiting each station with its
    /// canonical service owner and index. Visits may reenter but never add or
    /// delete a station.
    pub for_each_station: extern "C" fn(*mut c_void, StationVisitor),
    /// `&st->had_vehicle_of_type` of a resolved `Station *`, as its base byte's address.
    pub station_had_vehicle_of_type_field: extern "C" fn(*mut crate::station::Station) -> *mut u8,
    /// `Waypoint::Get(waypoint)->IsSingleTile()`.
    pub waypoint_is_single_tile: extern "C" fn(u16) -> bool,
    // Towns.
    /// `HouseSpec::Get`.
    pub house_spec_get: extern "C" fn(u16) -> *const crate::house::HouseSpec,
    /// `Town::Get(id)`, as its shell.
    pub town_by_id: extern "C" fn(u32) -> *mut crate::town_type::TownHandle,
    /// `Town::GetNumItems()`.
    pub town_count: extern "C" fn() -> usize,
    /// The ID of the first town of `Town::Iterate(from)`, or `u32::MAX` past the end.
    pub town_next_id: extern "C" fn(u32) -> u32,
    /// The Rust owner of a live town shell.
    pub town_owner: extern "C" fn(*const crate::town_type::TownHandle) -> *mut crate::town::State,
    /// `Town::Get(id)`'s Rust owner.
    pub town_owner_by_id: extern "C" fn(u32) -> *mut crate::town::State,
    // Vehicles.
    /// The first vehicle of `Vehicle::Iterate(from)`, or none past the end.
    pub vehicle_next: extern "C" fn(u32) -> Option<crate::vehicle::VehicleRef>,
    // NewGRF files and callbacks.
    /// `AllocateSound(num)` (`newgrf_sound.cpp`): the first of `num` new entries.
    pub allocate_sound: extern "C" fn(u32) -> *mut crate::sound_type::SoundEntry,
    /// `badges = std::vector<BadgeID>(ids, ids + count)`: a spec's native badge list assigned the list `ReadBadgeList` returned.
    pub badge_list_assign: extern "C" fn(*mut crate::newgrf_specs::BadgeList, *const u32, usize),
    /// `badge->flags = static_cast<BadgeFlags>(flags)` of a badge `GetBadge` returned.
    pub badge_set_flags: extern "C" fn(*mut crate::newgrf_badge::Badge, u32),
    /// `badge->grf_prop.SetGRFFile(grffile)` of a badge `GetBadge` returned.
    pub badge_set_grf_file:
        extern "C" fn(*mut crate::newgrf_badge::Badge, *const crate::newgrf::GRFFile),
    /// `badge->grf_prop.local_id = local_id` of a badge `GetBadge` returned.
    pub badge_set_local_id: extern "C" fn(*mut crate::newgrf_badge::Badge, u16),
    /// `badge->name = name` of a badge `GetBadge` returned.
    pub badge_set_name: extern "C" fn(*mut crate::newgrf_badge::Badge, u32),
    /// `badge->grf_prop.SetSpriteGroup(feature, group)` of a badge `GetBadge` returned.
    pub badge_set_sprite_group: extern "C" fn(
        *mut crate::newgrf_badge::Badge,
        u8,
        *const crate::newgrf_spritegroup::SpriteGroup,
    ),
    /// `BridgeSpec::ctrl_flags`.
    pub bridge_spec_ctrl_flags: extern "C" fn(*const crate::bridge::BridgeSpec) -> u8,
    /// `&_bridge[id]`, unchecked.
    pub bridge_spec_get: extern "C" fn(u32) -> *mut crate::bridge::BridgeSpec,
    /// `&BridgeSpec::material`, which a string mapping stores to.
    pub bridge_spec_material:
        extern "C" fn(*mut crate::bridge::BridgeSpec) -> *mut crate::strings_type::StringID,
    /// Store `BridgeSpec::avail_year`.
    pub bridge_spec_set_avail_year: extern "C" fn(*mut crate::bridge::BridgeSpec, i32),
    /// Store `BridgeSpec::ctrl_flags`.
    pub bridge_spec_set_ctrl_flags: extern "C" fn(*mut crate::bridge::BridgeSpec, u8),
    /// Store `BridgeSpec::flags`.
    pub bridge_spec_set_flags: extern "C" fn(*mut crate::bridge::BridgeSpec, u8),
    /// Store `BridgeSpec::max_length`.
    pub bridge_spec_set_max_length: extern "C" fn(*mut crate::bridge::BridgeSpec, u16),
    /// Store `BridgeSpec::min_length`.
    pub bridge_spec_set_min_length: extern "C" fn(*mut crate::bridge::BridgeSpec, u8),
    /// Store `BridgeSpec::pillar_flags[piece][axis]`.
    pub bridge_spec_set_pillar_flags:
        extern "C" fn(*mut crate::bridge::BridgeSpec, usize, crate::direction_type::Axis, u8),
    /// Store `BridgeSpec::price`.
    pub bridge_spec_set_price: extern "C" fn(*mut crate::bridge::BridgeSpec, u16),
    /// Store `BridgeSpec::speed`.
    pub bridge_spec_set_speed: extern "C" fn(*mut crate::bridge::BridgeSpec, u16),
    /// `BridgeSpec::sprite_table[piece].empty()`.
    pub bridge_spec_sprite_table_empty:
        extern "C" fn(*const crate::bridge::BridgeSpec, usize) -> bool,
    /// `&BridgeSpec::sprite_table[piece][sprite]`, live until the table is resized.
    pub bridge_spec_sprite_table_entry: extern "C" fn(
        *mut crate::bridge::BridgeSpec,
        usize,
        usize,
    )
        -> *mut crate::newgrf_layout::PalSpriteID,
    /// `BridgeSpec::sprite_table[piece].resize(size)`.
    pub bridge_spec_sprite_table_piece_resize:
        extern "C" fn(*mut crate::bridge::BridgeSpec, usize, usize),
    /// `BridgeSpec::sprite_table.resize(size)`.
    pub bridge_spec_sprite_table_resize: extern "C" fn(*mut crate::bridge::BridgeSpec, usize),
    /// `BridgeSpec::sprite_table.size()`.
    pub bridge_spec_sprite_table_size: extern "C" fn(*const crate::bridge::BridgeSpec) -> usize,
    /// `&BridgeSpec::transport_name[index]`, which a string mapping stores to.
    pub bridge_spec_transport_name:
        extern "C" fn(*mut crate::bridge::BridgeSpec, usize) -> *mut crate::strings_type::StringID,
    /// `AppendCopyableBadgeList` over readable spans; output holds their combined capacity.
    pub copyable_badges: extern "C" fn(
        crate::newgrf_specs::BadgeSpan,
        crate::newgrf_specs::BadgeSpan,
        u8,
        *mut u32,
    ) -> usize,
    /// `_currency_specs[index].code.clear()`.
    pub currency_spec_code_clear: extern "C" fn(usize),
    /// Store `_currency_specs[index].name`.
    pub currency_spec_set_name: extern "C" fn(usize, u32),
    /// Store `_currency_specs[index].prefix` from validated bytes.
    pub currency_spec_set_prefix: extern "C" fn(usize, *const u8, usize),
    /// Store `_currency_specs[index].rate`.
    pub currency_spec_set_rate: extern "C" fn(usize, u16),
    /// Store `_currency_specs[index].separator` from validated bytes.
    pub currency_spec_set_separator: extern "C" fn(usize, *const u8, usize),
    /// Store `_currency_specs[index].suffix` from validated bytes.
    pub currency_spec_set_suffix: extern "C" fn(usize, *const u8, usize),
    /// Store `_currency_specs[index].symbol_pos`.
    pub currency_spec_set_symbol_pos: extern "C" fn(usize, u8),
    /// Store `_currency_specs[index].to_euro`.
    pub currency_spec_set_to_euro: extern "C" fn(usize, i32),
    /// `ErrorUnknownCallbackResult(grfid, cbid, cb_res)`: record that a `NewGRF` returned an
    /// unknown/invalid callback result.
    pub error_unknown_callback_result: extern "C" fn(u32, crate::newgrf_callbacks::CallbackID, u16),
    /// `GetBadge(index)`: the badge of a global ID, or null.
    pub get_badge: extern "C" fn(u32) -> *mut crate::newgrf_badge::Badge,
    /// `GetBadgeVariableResult` for a non-null file and a badge list.
    pub get_badge_variable_result: extern "C" fn(*const c_void, *const u32, usize, u32) -> u32,
    /// `GetCompanyInfo(owner, l)`: company information like in vehicle var 43 or station var
    /// 43, for `owner` and its livery `l`, or its default livery where `l` is null.
    pub get_company_info: extern "C" fn(u8, *const crate::livery::Livery) -> u32,
    /// `GetErrorMessageFromLocationCallbackResult(cb_res, textstack, grffile,
    /// default_error)`: the error message of a shape, location or slope check callback
    /// result, written to `out`, with the text parameter stack as an address and length.
    pub get_error_message_from_location_callback_result: extern "C" fn(
        *mut CommandCost,
        u16,
        *const i32,
        usize,
        *const crate::newgrf::GRFFile,
        crate::strings_type::StringID,
    ),
    /// `GetLanguage(newgrflangid)` (`strings.cpp`): the metadata, or null.
    pub get_language: extern "C" fn(u8) -> *const crate::language::LanguageMetadata,
    /// `GetNumSounds()` (`newgrf_sound.cpp`).
    pub get_num_sounds: extern "C" fn() -> u32,
    /// `GetOrCreateBadge(label).index` (`newgrf_badge.cpp`).
    pub get_or_create_badge: extern "C" fn(*const u8, usize) -> u32,
    /// `GetSound(sound_id)` (`newgrf_sound.cpp`): the entry, or null past the end.
    pub get_sound: extern "C" fn(u16) -> *mut crate::sound_type::SoundEntry,
    /// `ConvertBooleanCallback` for a non-null file.
    pub grf_boolean_callback: extern "C" fn(*const c_void, u16, u16) -> bool,
    /// `GRFFile::cargo_map` entry of a non-null file.
    pub grf_cargo_map: extern "C" fn(*const c_void, u8) -> u8,
    /// `GRFFile::airportspec.clear()` of a non-null file.
    pub grf_file_airportspec_clear: extern "C" fn(*mut crate::newgrf::GRFFile),
    /// `GRFFile::airportspec[id].get()` of a non-null file, unchecked.
    pub grf_file_airportspec_get:
        extern "C" fn(*const crate::newgrf::GRFFile, usize) -> *mut crate::station_cmd::AirportSpec,
    /// `GRFFile::airportspec[id] = std::make_unique<AirportSpec>(*source)` of a non-null file, returning the
    /// new spec.
    pub grf_file_airportspec_make_unique: extern "C" fn(
        *mut crate::newgrf::GRFFile,
        usize,
        *const crate::station_cmd::AirportSpec,
    )
        -> *mut crate::station_cmd::AirportSpec,
    /// `GRFFile::airportspec.resize(size)` of a non-null file.
    pub grf_file_airportspec_resize: extern "C" fn(*mut crate::newgrf::GRFFile, usize),
    /// `GRFFile::airportspec.shrink_to_fit()` of a non-null file.
    pub grf_file_airportspec_shrink_to_fit: extern "C" fn(*mut crate::newgrf::GRFFile),
    /// `GRFFile::airportspec.size()` of a non-null file.
    pub grf_file_airportspec_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
    /// `GRFFile::airtspec.clear()` of a non-null file.
    pub grf_file_airtspec_clear: extern "C" fn(*mut crate::newgrf::GRFFile),
    /// `GRFFile::airtspec[id].get()` of a non-null file, unchecked.
    pub grf_file_airtspec_get: extern "C" fn(
        *const crate::newgrf::GRFFile,
        usize,
    ) -> *mut crate::newgrf_airport::AirportTileSpec,
    /// `GRFFile::airtspec[id] = std::make_unique<AirportTileSpec>(*source)` of a non-null file, returning the
    /// new spec.
    pub grf_file_airtspec_make_unique: extern "C" fn(
        *mut crate::newgrf::GRFFile,
        usize,
        *const crate::newgrf_airport::AirportTileSpec,
    )
        -> *mut crate::newgrf_airport::AirportTileSpec,
    /// `GRFFile::airtspec.resize(size)` of a non-null file.
    pub grf_file_airtspec_resize: extern "C" fn(*mut crate::newgrf::GRFFile, usize),
    /// `GRFFile::airtspec.shrink_to_fit()` of a non-null file.
    pub grf_file_airtspec_shrink_to_fit: extern "C" fn(*mut crate::newgrf::GRFFile),
    /// `GRFFile::airtspec.size()` of a non-null file.
    pub grf_file_airtspec_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
    /// `_grf_files[index]`, or null past the end.
    pub grf_file_at_or_null: extern "C" fn(usize) -> *mut c_void,
    /// `GRFFile::badge_list[index]` of a non-null file, as its base integer.
    pub grf_file_badge_list: extern "C" fn(*const crate::newgrf::GRFFile, usize) -> u32,
    /// `GRFFile::badge_list.clear()` of a non-null file.
    pub grf_file_badge_list_clear: extern "C" fn(*mut crate::newgrf::GRFFile),
    /// `GRFFile::badge_list.push_back(index)` of a non-null file.
    pub grf_file_badge_list_push_back: extern "C" fn(*mut crate::newgrf::GRFFile, u32),
    /// `GRFFile::badge_list.reserve(size)` of a non-null file.
    pub grf_file_badge_list_reserve: extern "C" fn(*mut crate::newgrf::GRFFile, usize),
    /// `std::size(GRFFile::badge_list)` of a non-null file.
    pub grf_file_badge_list_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
    /// `GRFFile::badge_map.find(id)` of a non-null file: whether it is found, and its badge's
    /// base integer in the output.
    pub grf_file_badge_map_find:
        extern "C" fn(*const crate::newgrf::GRFFile, u16, *mut u32) -> bool,
    /// `GRFFile::cargo_list` of a non-null file, live until the next write to it.
    pub grf_file_cargo_list: extern "C" fn(*const c_void) -> crate::cargo_registry::Labels,
    /// `GRFFile::cargo_list.assign(...)` of a non-null file, from a span.
    pub grf_file_cargo_list_assign: extern "C" fn(*mut c_void, crate::cargo_registry::Labels),
    /// `GRFFile::cargo_list_is_fallback` of a non-null file.
    pub grf_file_cargo_list_is_fallback: extern "C" fn(*const c_void) -> bool,
    /// `GRFFile::cargo_list.resize(size, label)` of a non-null file.
    pub grf_file_cargo_list_resize: extern "C" fn(*mut c_void, usize, u32),
    /// `GRFFile::cargo_map.fill(value)` of a non-null file.
    pub grf_file_cargo_map_fill: extern "C" fn(*mut c_void, u8),
    /// `GRFFile::grf_features.Set(feature)` of a non-null file.
    pub grf_file_grf_features_set: extern "C" fn(*mut crate::newgrf::GRFFile, u8),
    /// `GRFFile::housespec.clear()` of a non-null file.
    pub grf_file_housespec_clear: extern "C" fn(*mut crate::newgrf::GRFFile),
    /// `GRFFile::housespec[id].get()` of a non-null file, unchecked.
    pub grf_file_housespec_get:
        extern "C" fn(*const crate::newgrf::GRFFile, usize) -> *mut crate::house::HouseSpec,
    /// `GRFFile::housespec[id] = std::make_unique<HouseSpec>(*source)` of a non-null file,
    /// returning the new spec.
    pub grf_file_housespec_make_unique: extern "C" fn(
        *mut crate::newgrf::GRFFile,
        usize,
        *const crate::house::HouseSpec,
    ) -> *mut crate::house::HouseSpec,
    /// `GRFFile::housespec.resize(size)` of a non-null file.
    pub grf_file_housespec_resize: extern "C" fn(*mut crate::newgrf::GRFFile, usize),
    /// `GRFFile::housespec.shrink_to_fit()` of a non-null file.
    pub grf_file_housespec_shrink_to_fit: extern "C" fn(*mut crate::newgrf::GRFFile),
    /// `GRFFile::housespec.size()` of a non-null file.
    pub grf_file_housespec_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
    /// `GRFFile::grfid` of a non-null file.
    pub grf_file_id: extern "C" fn(*const c_void) -> u32,
    /// `GRFFile::language_map[langid].case_map.push_back({newgrf_id, openttd_id})` of a non-null file.
    pub grf_file_language_map_case_map_push_back:
        extern "C" fn(*mut crate::newgrf::GRFFile, u8, u8, u8),
    /// `GRFFile::language_map[langid].gender_map.push_back({newgrf_id, openttd_id})` of a non-null file.
    pub grf_file_language_map_gender_map_push_back:
        extern "C" fn(*mut crate::newgrf::GRFFile, u8, u8, u8),
    /// Store `GRFFile::language_map[langid].plural_form` of a non-null file.
    pub grf_file_language_map_set_plural_form: extern "C" fn(*mut crate::newgrf::GRFFile, u8, i32),
    /// `GRFFile::filename` of a non-null file, live while the file is.
    pub grf_file_name: extern "C" fn(*const c_void) -> ByteSpan,
    /// `GRFFile::num_sounds` of a non-null file.
    pub grf_file_num_sounds: extern "C" fn(*const crate::newgrf::GRFFile) -> u16,
    /// `GRFFile::objectspec[id].get()` of a non-null file, unchecked.
    pub grf_file_objectspec_get:
        extern "C" fn(*const crate::newgrf::GRFFile, usize) -> *mut crate::objects::ObjectSpec,
    /// `GRFFile::objectspec[id] = std::make_unique<ObjectSpec>()` of a non-null file, returning the new spec.
    pub grf_file_objectspec_make_unique:
        extern "C" fn(*mut crate::newgrf::GRFFile, usize) -> *mut crate::objects::ObjectSpec,
    /// `GRFFile::objectspec.resize(size)` of a non-null file.
    pub grf_file_objectspec_resize: extern "C" fn(*mut crate::newgrf::GRFFile, usize),
    /// `GRFFile::objectspec.size()` of a non-null file.
    pub grf_file_objectspec_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
    /// `GRFFile::param.resize(size)` of a non-null file.
    pub grf_file_param_resize: extern "C" fn(*mut crate::newgrf::GRFFile, usize),
    /// `GRFFile::param.size()` of a non-null file.
    pub grf_file_param_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
    /// `GRFFile::railtype_list` of a non-null file, live until the next write to it.
    pub grf_file_railtype_list:
        extern "C" fn(*const c_void) -> crate::type_registry::RailTypeLabels,
    /// `GRFFile::railtype_map` of a non-null file, read and written in place.
    pub grf_file_railtype_map: extern "C" fn(*mut c_void) -> crate::type_registry::RailTypeMap,
    /// `GRFFile::roadstops[id].get()` of a non-null file, unchecked.
    pub grf_file_roadstops_get:
        extern "C" fn(*const crate::newgrf::GRFFile, usize) -> *mut crate::station_cmd::RoadSpec,
    /// `GRFFile::roadstops[id] = std::make_unique<RoadStopSpec>()` of a non-null file, returning the new spec.
    pub grf_file_roadstops_make_unique:
        extern "C" fn(*mut crate::newgrf::GRFFile, usize) -> *mut crate::station_cmd::RoadSpec,
    /// `GRFFile::roadstops.resize(size)` of a non-null file.
    pub grf_file_roadstops_resize: extern "C" fn(*mut crate::newgrf::GRFFile, usize),
    /// `GRFFile::roadstops.size()` of a non-null file.
    pub grf_file_roadstops_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
    /// `GRFFile::roadtype_list` of a non-null file, live until the next write to it.
    pub grf_file_roadtype_list:
        extern "C" fn(*const c_void) -> crate::type_registry::RoadTypeLabels,
    /// `GRFFile::roadtype_map` of a non-null file, read and written in place.
    pub grf_file_roadtype_map: extern "C" fn(*mut c_void) -> crate::type_registry::RoadTypeMap,
    /// `GRFFile::badge_map[id] = index` of a non-null file.
    pub grf_file_set_badge_map: extern "C" fn(*mut crate::newgrf::GRFFile, u16, u32),
    /// Store `GRFFile::canal_local_properties[id].callback_mask` of a non-null file.
    pub grf_file_set_canal_local_properties_callback_mask:
        extern "C" fn(*mut crate::newgrf::GRFFile, usize, u8),
    /// Store `GRFFile::canal_local_properties[id].flags` of a non-null file.
    pub grf_file_set_canal_local_properties_flags:
        extern "C" fn(*mut crate::newgrf::GRFFile, usize, u8),
    /// Store `GRFFile::cargo_list[id]` of a non-null file.
    pub grf_file_set_cargo_list: extern "C" fn(*mut c_void, u32, u32),
    /// Store `GRFFile::cargo_list_is_fallback` of a non-null file.
    pub grf_file_set_cargo_list_is_fallback: extern "C" fn(*mut c_void, bool),
    /// Store `GRFFile::cargo_map[cargo]` of a non-null file.
    pub grf_file_set_cargo_map: extern "C" fn(*mut c_void, u8, u8),
    /// Store `GRFFile::grf_version` of a non-null file.
    pub grf_file_set_grf_version: extern "C" fn(*mut crate::newgrf::GRFFile, u8),
    /// Store `GRFFile::grfid` of a non-null file.
    pub grf_file_set_grfid: extern "C" fn(*mut crate::newgrf::GRFFile, u32),
    /// Store `GRFFile::num_sounds` of a non-null file.
    pub grf_file_set_num_sounds: extern "C" fn(*mut crate::newgrf::GRFFile, u16),
    /// Store `GRFFile::param[index]` of a non-null file.
    pub grf_file_set_param: extern "C" fn(*mut crate::newgrf::GRFFile, usize, u32),
    /// Store `GRFFile::price_base_multipliers[id]` of a non-null file.
    pub grf_file_set_price_base_multipliers: extern "C" fn(*mut crate::newgrf::GRFFile, usize, i8),
    /// Store `GRFFile::sound_offset` of a non-null file.
    pub grf_file_set_sound_offset: extern "C" fn(*mut crate::newgrf::GRFFile, u32),
    /// Store `GRFFile::traininfo_vehicle_pitch` of a non-null file.
    pub grf_file_set_traininfo_vehicle_pitch: extern "C" fn(*mut crate::newgrf::GRFFile, i32),
    /// Store `GRFFile::traininfo_vehicle_width` of a non-null file.
    pub grf_file_set_traininfo_vehicle_width: extern "C" fn(*mut crate::newgrf::GRFFile, u32),
    /// `GRFFile::sound_offset` of a non-null file.
    pub grf_file_sound_offset: extern "C" fn(*const crate::newgrf::GRFFile) -> u32,
    /// `GRFFile::stations[id].get()` of a non-null file, unchecked.
    pub grf_file_stations_get:
        extern "C" fn(*const crate::newgrf::GRFFile, usize) -> *mut crate::station_cmd::RailSpec,
    /// `GRFFile::stations[id] = std::make_unique<StationSpec>()` of a non-null file, returning the new spec.
    pub grf_file_stations_make_unique:
        extern "C" fn(*mut crate::newgrf::GRFFile, usize) -> *mut crate::station_cmd::RailSpec,
    /// `GRFFile::stations.resize(size)` of a non-null file.
    pub grf_file_stations_resize: extern "C" fn(*mut crate::newgrf::GRFFile, usize),
    /// `GRFFile::stations.size()` of a non-null file.
    pub grf_file_stations_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
    /// `GRFFile::traininfo_vehicle_pitch` of a non-null file.
    pub grf_file_traininfo_vehicle_pitch: extern "C" fn(*const c_void) -> i32,
    /// `GRFFile::traininfo_vehicle_width` of a non-null file.
    pub grf_file_traininfo_vehicle_width: extern "C" fn(*const c_void) -> u32,
    /// `GRFFile::tramtype_list` of a non-null file, live until the next write to it.
    pub grf_file_tramtype_list:
        extern "C" fn(*const c_void) -> crate::type_registry::RoadTypeLabels,
    /// `GRFFile::tramtype_map` of a non-null file, read and written in place.
    pub grf_file_tramtype_map: extern "C" fn(*mut c_void) -> crate::type_registry::RoadTypeMap,
    /// `GRFFile::grf_version` of a non-null file.
    pub grf_file_version: extern "C" fn(*const c_void) -> u8,
    /// `GRFFile::GetParam(number)` of a non-null file.
    pub grf_parameter: extern "C" fn(*const c_void, u32) -> u32,
    /// `GRFFile::price_base_multipliers[price]`, or zero for a null file.
    pub grf_price_shift: extern "C" fn(*const c_void, u32) -> i32,
    /// `&HouseSpec::building_name`, which a string mapping stores to.
    pub house_spec_building_name:
        extern "C" fn(*mut crate::house::HouseSpec) -> *mut crate::strings_type::StringID,
    /// `LanguageMetadata::GetCaseIndex(case_str)` of a non-null language.
    pub language_metadata_get_case_index:
        extern "C" fn(*const crate::language::LanguageMetadata, *const u8, usize) -> u8,
    /// `LanguageMetadata::GetGenderIndex(gender_str)` of a non-null language.
    pub language_metadata_get_gender_index:
        extern "C" fn(*const crate::language::LanguageMetadata, *const u8, usize) -> u8,
    /// `MarkBadgeSeen(index, feature)` (`newgrf_badge.cpp`).
    pub mark_badge_seen: extern "C" fn(u32, u8),
    /// `GetNearbyTileInformation`.
    pub nearby_tile_information: extern "C" fn(u32, bool) -> u32,
    /// `spec->callback_mask = static_cast<ObjectCallbackMasks>(callback_mask)` of a live spec.
    pub object_spec_set_callback_mask: extern "C" fn(*mut crate::objects::ObjectSpec, u16),
    /// Store `ObjectSpec::class_index` of a live spec.
    pub object_spec_set_class_index: extern "C" fn(*mut crate::objects::ObjectSpec, u16),
    /// `base[index] = *source`: the native assignment of a whole `SoundEntry`.
    pub sound_entry_assign: extern "C" fn(
        *mut crate::sound_type::SoundEntry,
        usize,
        *const crate::sound_type::SoundEntry,
    ),
    /// Store `base[index].file`.
    pub sound_entry_set_file: extern "C" fn(
        *mut crate::sound_type::SoundEntry,
        usize,
        *mut crate::sprite_file_type::SpriteFile,
    ),
    /// Store `base[index].file_offset`.
    pub sound_entry_set_file_offset:
        extern "C" fn(*mut crate::sound_type::SoundEntry, usize, usize),
    /// Store `base[index].grf_container_ver`.
    pub sound_entry_set_grf_container_ver:
        extern "C" fn(*mut crate::sound_type::SoundEntry, usize, u8),
    /// Store `base[index].priority`.
    pub sound_entry_set_priority: extern "C" fn(*mut crate::sound_type::SoundEntry, usize, u8),
    /// Store `base[index].source`.
    pub sound_entry_set_source:
        extern "C" fn(*mut crate::sound_type::SoundEntry, usize, crate::sound_type::SoundSource),
    /// Store `base[index].volume`.
    pub sound_entry_set_volume: extern "C" fn(*mut crate::sound_type::SoundEntry, usize, u8),
    /// The sprite-group table, `GetRustSpriteGroupServices()`.
    pub sprite_groups: extern "C" fn() -> *const crate::newgrf_spritegroup::Services,
    /// `GetTerrainType`.
    pub terrain_type: extern "C" fn(u32) -> u32,
    /// `&_water_feature[feature]`.
    pub water_feature: extern "C" fn(u8) -> *mut crate::newgrf_canal::WaterFeature,
    /// Store `WaterFeature::grffile`.
    pub water_feature_set_grffile:
        extern "C" fn(*mut crate::newgrf_canal::WaterFeature, *const crate::newgrf::GRFFile),
    /// Store `WaterFeature::group`.
    pub water_feature_set_group: extern "C" fn(
        *mut crate::newgrf_canal::WaterFeature,
        *const crate::newgrf_spritegroup::SpriteGroup,
    ),
    // Native library operations.
    /// `std::nth_element` and `std::partition` of the k-d tree's split keys about their median.
    pub kdtree_partition: extern "C" fn(*mut crate::kdtree::SplitKey<u16>, usize) -> usize,
    /// `NetworkClientInfo::GetByClientID(client_id)`; null when the ID is unknown.
    pub network_client_info: extern "C" fn(u32) -> *mut c_void,
    /// `std::string` at `ptr`: `data()`, with `size()` in `length`.
    pub string_data: extern "C" fn(ptr: *const c_void, length: *mut usize) -> *const u8,
    /// `Utf8StringLength`.
    pub utf8_length: extern "C" fn(*const u8, usize) -> usize,
    // Presentation: sound, dirty marks and cost animation.
    /// `ShowCostOrIncomeAnimation(x, y, z, cost)`.
    pub cost_animation: extern "C" fn(i32, i32, i32, i64),
    /// `MarkTileDirtyByTile` with the default bridge offset.
    pub mark_dirty: extern "C" fn(u32),
    /// `MarkTileDirtyByTile(tile, bridge_level_offset)`.
    pub mark_dirty_height: extern "C" fn(u32, i32),
    /// `SndPlayTileFx(sound, tile)`.
    pub play_sound: extern "C" fn(u32, u16),
    /// `PlayTileSound(file, sound_id, tile)`.
    pub play_tile_sound: extern "C" fn(*const crate::newgrf::GRFFile, u16, u32),
    /// `MarkWholeScreenDirty`.
    pub screen_dirty: extern "C" fn(),
    // Fatal and diagnostic paths.
    /// Native `std::bad_variant_access` of `std::get`; it does not return.
    pub bad_variant_access: extern "C" fn(),
    /// Native `FatalErrorI` of a formatted message; it does not return.
    pub fatal_error: extern "C" fn(*const u8, usize),
    /// Native `NOT_REACHED`.
    pub not_reached: crate::services_assert::NotReached,
    /// The rail search's `DumpState`, from the words `rail_yapf.rs` encodes:
    /// the native `DumpTarget` and node and segment `Dump` templates, which
    /// #725 retires.
    pub yapf_rail_dump_state: unsafe extern "C" fn(*const u32, u32),
}
/// Station visitor: context, station, its service owner and its index.
pub type StationVisitor = unsafe extern "C" fn(
    *mut c_void,
    *const crate::station::Station,
    *mut crate::station_service::Service,
    u16,
);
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
    #[allow(unsafe_code, reason = "a field-sized load of the native map statics")]
    pub(crate) fn map_log_y(&self) -> u32 {
        // SAFETY: The module's contract: `map` points at the process-lifetime map statics.
        unsafe { (*self.map).log_y.read() }
    }
    /// `Map::Size()`, loaded at the observation point.
    #[allow(unsafe_code, reason = "a field-sized load of the native map statics")]
    pub(crate) fn map_size(&self) -> u32 {
        // SAFETY: The module's contract: `map` points at the process-lifetime map statics.
        unsafe { (*self.map).size.read() }
    }
    /// The settings' address catalog; its targets are read with field-sized raw loads.
    #[allow(
        unsafe_code,
        reason = "a reference to the process-lifetime settings catalog"
    )]
    pub(crate) fn settings(&self) -> &crate::settings_type::SettingAddresses {
        // SAFETY: The module's contract: `settings` points at the process-lifetime catalog.
        unsafe { &*self.settings }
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

    /// The leaves of the four `NewGRF` translation tables.
    #[allow(
        unsafe_code,
        reason = "a reference to the process-lifetime translation tables"
    )]
    pub(crate) fn translation_tables(&self) -> &crate::newgrf_translation::Tables {
        // SAFETY: The module's contract: `translation_tables` points at the process-lifetime
        // `_rust_translation_tables`.
        unsafe { &*self.translation_tables }
    }

    /// Typed `NewGRF` specification leaves.
    #[must_use]
    #[allow(
        unsafe_code,
        reason = "a reference to the process-lifetime specification tables"
    )]
    pub fn specs(&self) -> &crate::newgrf_specs::Specs {
        // SAFETY: The module's contract: `newgrf_specs` points at the process-lifetime
        // `_rust_newgrf_specs`.
        unsafe { &*self.newgrf_specs }
    }
    /// Capture `Map::LogX()` and native `TileAdd` policy for a synchronous entry.
    #[must_use]
    #[allow(unsafe_code, reason = "field-sized loads of the native map statics")]
    pub fn map(&self) -> crate::map_func::Map {
        // SAFETY: The module's contract: `map` points at the process-lifetime map statics;
        // no map reset, load or mutex yield runs while the entry uses its dimensions.
        unsafe { (*self.map).dimensions() }
    }
    /// Draw one shared random word.
    #[must_use]
    pub fn random(&self) -> u32 {
        (self.random)(self.context)
    }
    /// Scale one word with the original 64-bit multiply and shift.
    #[must_use]
    pub fn random_range(&self, limit: u32) -> u32 {
        crate::random_func::scale_to_limit(self.random(), limit)
    }
    /// Visit every station in pool order. No owner reference spans a visit.
    pub(crate) fn for_each_station<
        F: FnMut(*const crate::station::Station, *mut crate::station_service::Service, u16),
    >(
        &self,
        mut visit: F,
    ) {
        #[allow(
            unsafe_code,
            reason = "the native visit's trampoline calls the closure through its context"
        )]
        unsafe extern "C" fn invoke<
            F: FnMut(*const crate::station::Station, *mut crate::station_service::Service, u16),
        >(
            context: *mut c_void,
            station: *const crate::station::Station,
            service: *mut crate::station_service::Service,
            id: u16,
        ) {
            // SAFETY: The context is `visit`, whose only borrow this trampoline holds for
            // the call.
            unsafe { (&mut *context.cast::<F>())(station, service, id) }
        }
        (self.for_each_station)(std::ptr::from_mut(&mut visit).cast(), invoke::<F>);
    }
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDNativeTileTypeAccess::ExtendedTile" ["landscape"] => crate::map_func::ExtendedTileLayout {
        m6,
        m7,
        m8,
    };
    "OpenTTDCommandCostStorage" ["probe"] => crate::services::CommandCostStorage {
        storage,
    };
    "OpenTTDEnvironmentServices" ["common"] => EnvironmentServices {
        editor,
        freeform_edges,
    };
    "OpenTTDFoundationSlope" ["landscape"] => FoundationSlope {
        z,
        slope,
    };
    "OpenTTDMapStatics" ["landscape"] => crate::map_func::MapStatics {
        base,
        extended,
        size,
        log_x,
        log_y,
        assertions,
    };
    "OpenTTDNativeTileTypeAccess::BaseTile" ["landscape"] => crate::map_func::BaseTileLayout {
        kind => type,
        height,
        m2,
        m1,
        m3,
        m4,
        m5,
    };
    "OpenTTDRandomSeeds" ["engine"] => RandomSeeds {
        random,
        interactive,
    };
    "OpenTTDRandomServices" ["engine"] => RandomServices {
        restore,
        save,
        set_seed,
    };
    "OpenTTDRailMapServices" ["probe"] => RailMapServices {
        cycle_signal_side,
        depot_reserved,
        ground,
        make_rail_depot,
        make_rail_normal,
        rail_reservation,
        set_depot_exit,
        set_has_signals,
        set_present_signals,
        set_rail_type,
        set_signal_state,
        set_signal_states,
        set_signal_type,
        set_signal_variant,
        set_track_bits,
        set_track_reservation,
        signal_variant,
    };
    "OpenTTDCommandServices" ["probe"] => crate::services::CommandServices {
        command_flags,
        command_name,
        command_type,
        command_valid,
        company,
        cost,
        error_message,
        estimate,
        finance,
        infrastructure_dirty,
        landscape_commands,
        rail_map,
        shared,
        shift_pressed,
        signals,
    };
    "OpenTTDCommandCostServices" ["probe"] => crate::services::CommandCostServices {
        add,
        amount,
        construct,
        destroy,
        encode_owned_by,
        error,
        error_extra,
        error_message,
        error_owner,
        error_param,
        expense,
        expense_money,
        make_error,
        money,
        move_cost => move,
        set_encoded_message,
        success,
        zero,
    };
    "OpenTTDSharedServices" ["probe"] => crate::services::Services {
        // The entry's context and random draw.
        context,
        random,
        // Tables of other owners.
        command_post,
        company_identity,
        map,
        movement,
        newgrf_specs,
        pbs_services,
        road_commands,
        road_stops,
        settings,
        snow_line_support,
        station_catchment,
        station_commands,
        translation_tables,
        type_availability,
        water_services,
        // Companies.
        company_human,
        company_valid,
        current_company,
        local_company,
        next_company,
        set_local_company_id,
        // Game state and settings, read as values.
        autoslope,
        build_on_slopes,
        cargo_name,
        disaster_sound,
        forbid_90_deg,
        no_jetcrash,
        plane_crashes,
        plane_speed,
        recession,
        service_at_helipad,
        station_serve_neutral,
        tick_counter,
        // Map reads and writes.
        apply_foundation,
        bridge_speed,
        clear_bridge_middle,
        depot_index,
        industry_gfx,
        make_shore,
        make_snow,
        map_max_x,
        map_max_y,
        set_fence,
        set_tile_owner,
        set_tropic_zone,
        tile_max_z,
        tile_slope,
        tile_valid,
        tile_z,
        town_index,
        // Rail types.
        rail_type_acceleration_type,
        rail_type_badges,
        rail_type_compatible_railtypes,
        rail_type_cost_multiplier,
        rail_type_curve_speed,
        rail_type_flags,
        rail_type_info,
        rail_type_introduces_railtypes,
        rail_type_introduction_date,
        rail_type_introduction_required_railtypes,
        rail_type_label,
        rail_type_maintenance_multiplier,
        rail_type_max_speed,
        rail_type_powered_railtypes,
        // Road.
        road_bits,
        road_powered,
        set_crossing_reserved,
        set_road_bits,
        set_road_directions,
        set_road_owner,
        set_road_type,
        // Stations and waypoints.
        base_station,
        for_each_station,
        station_had_vehicle_of_type_field,
        waypoint_is_single_tile,
        // Towns.
        house_spec_get,
        town_by_id,
        town_count,
        town_next_id,
        town_owner,
        town_owner_by_id,
        // Vehicles.
        vehicle_next,
        // NewGRF files and callbacks.
        allocate_sound,
        badge_list_assign,
        badge_set_flags,
        badge_set_grf_file,
        badge_set_local_id,
        badge_set_name,
        badge_set_sprite_group,
        bridge_spec_ctrl_flags,
        bridge_spec_get,
        bridge_spec_material,
        bridge_spec_set_avail_year,
        bridge_spec_set_ctrl_flags,
        bridge_spec_set_flags,
        bridge_spec_set_max_length,
        bridge_spec_set_min_length,
        bridge_spec_set_pillar_flags,
        bridge_spec_set_price,
        bridge_spec_set_speed,
        bridge_spec_sprite_table_empty,
        bridge_spec_sprite_table_entry,
        bridge_spec_sprite_table_piece_resize,
        bridge_spec_sprite_table_resize,
        bridge_spec_sprite_table_size,
        bridge_spec_transport_name,
        copyable_badges,
        currency_spec_code_clear,
        currency_spec_set_name,
        currency_spec_set_prefix,
        currency_spec_set_rate,
        currency_spec_set_separator,
        currency_spec_set_suffix,
        currency_spec_set_symbol_pos,
        currency_spec_set_to_euro,
        error_unknown_callback_result,
        get_badge,
        get_badge_variable_result,
        get_company_info,
        get_error_message_from_location_callback_result,
        get_language,
        get_num_sounds,
        get_or_create_badge,
        get_sound,
        grf_boolean_callback,
        grf_cargo_map,
        grf_file_airportspec_clear,
        grf_file_airportspec_get,
        grf_file_airportspec_make_unique,
        grf_file_airportspec_resize,
        grf_file_airportspec_shrink_to_fit,
        grf_file_airportspec_size,
        grf_file_airtspec_clear,
        grf_file_airtspec_get,
        grf_file_airtspec_make_unique,
        grf_file_airtspec_resize,
        grf_file_airtspec_shrink_to_fit,
        grf_file_airtspec_size,
        grf_file_at_or_null,
        grf_file_badge_list,
        grf_file_badge_list_clear,
        grf_file_badge_list_push_back,
        grf_file_badge_list_reserve,
        grf_file_badge_list_size,
        grf_file_badge_map_find,
        grf_file_cargo_list,
        grf_file_cargo_list_assign,
        grf_file_cargo_list_is_fallback,
        grf_file_cargo_list_resize,
        grf_file_cargo_map_fill,
        grf_file_grf_features_set,
        grf_file_housespec_clear,
        grf_file_housespec_get,
        grf_file_housespec_make_unique,
        grf_file_housespec_resize,
        grf_file_housespec_shrink_to_fit,
        grf_file_housespec_size,
        grf_file_id,
        grf_file_language_map_case_map_push_back,
        grf_file_language_map_gender_map_push_back,
        grf_file_language_map_set_plural_form,
        grf_file_name,
        grf_file_num_sounds,
        grf_file_objectspec_get,
        grf_file_objectspec_make_unique,
        grf_file_objectspec_resize,
        grf_file_objectspec_size,
        grf_file_param_resize,
        grf_file_param_size,
        grf_file_railtype_list,
        grf_file_railtype_map,
        grf_file_roadstops_get,
        grf_file_roadstops_make_unique,
        grf_file_roadstops_resize,
        grf_file_roadstops_size,
        grf_file_roadtype_list,
        grf_file_roadtype_map,
        grf_file_set_badge_map,
        grf_file_set_canal_local_properties_callback_mask,
        grf_file_set_canal_local_properties_flags,
        grf_file_set_cargo_list,
        grf_file_set_cargo_list_is_fallback,
        grf_file_set_cargo_map,
        grf_file_set_grf_version,
        grf_file_set_grfid,
        grf_file_set_num_sounds,
        grf_file_set_param,
        grf_file_set_price_base_multipliers,
        grf_file_set_sound_offset,
        grf_file_set_traininfo_vehicle_pitch,
        grf_file_set_traininfo_vehicle_width,
        grf_file_sound_offset,
        grf_file_stations_get,
        grf_file_stations_make_unique,
        grf_file_stations_resize,
        grf_file_stations_size,
        grf_file_traininfo_vehicle_pitch,
        grf_file_traininfo_vehicle_width,
        grf_file_tramtype_list,
        grf_file_tramtype_map,
        grf_file_version,
        grf_parameter,
        grf_price_shift,
        house_spec_building_name,
        language_metadata_get_case_index,
        language_metadata_get_gender_index,
        mark_badge_seen,
        nearby_tile_information,
        object_spec_set_callback_mask,
        object_spec_set_class_index,
        sound_entry_assign,
        sound_entry_set_file,
        sound_entry_set_file_offset,
        sound_entry_set_grf_container_ver,
        sound_entry_set_priority,
        sound_entry_set_source,
        sound_entry_set_volume,
        sprite_groups,
        terrain_type,
        water_feature,
        water_feature_set_grffile,
        water_feature_set_group,
        // Native library operations.
        kdtree_partition,
        network_client_info,
        string_data,
        utf8_length,
        // Presentation: sound, dirty marks and cost animation.
        cost_animation,
        mark_dirty,
        mark_dirty_height,
        play_sound,
        play_tile_sound,
        screen_dirty,
        // Fatal and diagnostic paths.
        bad_variant_access,
        fatal_error,
        not_reached,
        yapf_rail_dump_state,
    };
    "OpenTTDByteSpan" ["industry"] => ByteSpan {
        data,
        size,
    };
    "LandscapeType" ["maintenance"] => crate::landscape_type::LandscapeType {
    };
}

/// The catalog of a standalone fixture: only the snow line's fallback height, zero.
#[cfg(test)]
const FIXTURE_SETTINGS: crate::settings_type::SettingAddresses =
    crate::settings_type::SettingAddresses {
        snow_line_height: &0,
        ..crate::settings_type::SettingAddresses::NULL
    };
/// Standalone test table: map predicates return zero and writes do nothing.
#[cfg(test)]
#[must_use]
#[allow(clippy::too_many_lines)] // One field per shared service.
pub fn fixture(context: *mut c_void, random: extern "C" fn(*mut c_void) -> u32) -> Services {
    extern "C" fn zero_byte() -> u8 {
        0
    }
    extern "C" fn byte(_: u32) -> u8 {
        0
    }
    extern "C" fn flag(_: u32) -> bool {
        false
    }
    extern "C" fn short(_: u32) -> u16 {
        0
    }
    extern "C" fn height(_: u32) -> i32 {
        0
    }
    extern "C" fn tile(_: u32) {}
    extern "C" fn tile_offset(_: u32, _: i32) {}
    extern "C" fn zone(_: u32, _: u8) {}
    extern "C" fn word(_: u32) -> u32 {
        0
    }
    extern "C" fn index(_: u32) -> u16 {
        0
    }
    extern "C" fn bits(_: u32, _: u8, _: bool) -> u8 {
        0
    }
    extern "C" fn flag0() -> bool {
        false
    }
    extern "C" fn word0() -> u32 {
        0
    }
    extern "C" fn count0() -> usize {
        0
    }
    extern "C" fn tick0() -> u64 {
        0
    }
    extern "C" fn make_snow(_: u32, _: u32) {}
    extern "C" fn play_sound(_: u32, _: u16) {}
    extern "C" fn set_fence(_: u32, _: crate::direction_type::DiagDirection, _: u32) {}
    extern "C" fn apply_foundation(
        _: crate::slope_type::Foundation,
        slope: crate::slope_type::Slope,
    ) -> FoundationSlope {
        FoundationSlope { z: 0, slope }
    }
    extern "C" fn set_reserved(_: u32, _: bool) {}
    extern "C" fn set_three(_: u32, _: u8, _: u8) {}
    extern "C" fn two_types(_: u8, _: u8) -> bool {
        false
    }
    extern "C" fn company_valid(_: u8) -> bool {
        false
    }
    extern "C" fn next_company(_: u8) -> u8 {
        u8::MAX
    }
    extern "C" fn town_owner(_: *const crate::town_type::TownHandle) -> *mut crate::town::State {
        std::ptr::null_mut()
    }
    extern "C" fn cargo_name(_: u8) -> u32 {
        u32::MAX
    }
    extern "C" fn current_company() -> u8 {
        u8::MAX
    }
    extern "C" fn for_each_station(_: *mut c_void, _: StationVisitor) {}
    Services {
        // The entry's context and random draw.
        context,
        random,
        // Tables of other owners.
        command_post: crate::test_tables::unreachable0,
        company_identity: crate::test_tables::unreachable0,
        map: crate::map_func::fixture::statics(),
        movement: std::ptr::null(),
        newgrf_specs: std::ptr::null(),
        pbs_services: crate::test_tables::unreachable1,
        road_commands: crate::test_tables::unreachable0,
        road_stops: crate::test_tables::unreachable0,
        // Only the snow line's fallback height, zero as the support table's was.
        settings: &FIXTURE_SETTINGS,
        snow_line_support: crate::snow_line::Support {
            create: crate::test_tables::unreachable0,
            destroy: crate::test_tables::unreachable1,
        },
        station_catchment: crate::test_tables::unreachable0,
        station_commands: crate::test_tables::unreachable0,
        translation_tables: std::ptr::null(),
        type_availability: crate::test_tables::unreachable0,
        water_services: crate::test_tables::unreachable0,
        // Companies.
        company_human: company_valid,
        company_valid,
        current_company,
        local_company: current_company,
        next_company,
        set_local_company_id: crate::test_tables::unreachable1,
        // Game state and settings, read as values.
        autoslope: flag0,
        build_on_slopes: flag0,
        cargo_name,
        disaster_sound: flag0,
        forbid_90_deg: flag0,
        no_jetcrash: flag0,
        plane_crashes: zero_byte,
        plane_speed: zero_byte,
        recession: flag0,
        service_at_helipad: flag0,
        station_serve_neutral: flag0,
        tick_counter: tick0,
        // Map reads and writes.
        apply_foundation,
        bridge_speed: short,
        clear_bridge_middle: tile,
        depot_index: short,
        industry_gfx: crate::test_tables::unreachable1,
        make_shore: tile,
        make_snow,
        map_max_x: word0,
        map_max_y: word0,
        set_fence,
        set_tile_owner: zone,
        set_tropic_zone: zone,
        tile_max_z: height,
        tile_slope: byte,
        tile_valid: flag,
        tile_z: height,
        town_index: index,
        // Rail types.
        rail_type_acceleration_type: crate::test_tables::unreachable1,
        rail_type_badges: crate::test_tables::unreachable1,
        rail_type_compatible_railtypes: crate::test_tables::unreachable1,
        rail_type_cost_multiplier: crate::test_tables::unreachable1,
        rail_type_curve_speed: crate::test_tables::unreachable1,
        rail_type_flags: crate::test_tables::unreachable1,
        rail_type_info: crate::test_tables::unreachable1,
        rail_type_introduces_railtypes: crate::test_tables::unreachable1,
        rail_type_introduction_date: crate::test_tables::unreachable1,
        rail_type_introduction_required_railtypes: crate::test_tables::unreachable1,
        rail_type_label: crate::test_tables::unreachable1,
        rail_type_maintenance_multiplier: crate::test_tables::unreachable1,
        rail_type_max_speed: crate::test_tables::unreachable1,
        rail_type_powered_railtypes: crate::test_tables::unreachable1,
        // Road.
        road_bits: bits,
        road_powered: two_types,
        set_crossing_reserved: set_reserved,
        set_road_bits: set_three,
        set_road_directions: zone,
        set_road_owner: set_three,
        set_road_type: set_three,
        // Stations and waypoints.
        base_station: crate::test_tables::unreachable1,
        for_each_station,
        station_had_vehicle_of_type_field: crate::test_tables::unreachable1,
        waypoint_is_single_tile: crate::test_tables::unreachable1,
        // Towns.
        house_spec_get: crate::test_tables::unreachable1,
        town_by_id: crate::test_tables::unreachable1,
        town_count: count0,
        town_next_id: word,
        town_owner,
        town_owner_by_id: crate::test_tables::unreachable1,
        // Vehicles.
        vehicle_next: crate::test_tables::unreachable1,
        // NewGRF files and callbacks.
        allocate_sound: crate::test_tables::unreachable1,
        badge_list_assign: crate::test_tables::unreachable3,
        badge_set_flags: crate::test_tables::unreachable2,
        badge_set_grf_file: crate::test_tables::unreachable2,
        badge_set_local_id: crate::test_tables::unreachable2,
        badge_set_name: crate::test_tables::unreachable2,
        badge_set_sprite_group: crate::test_tables::unreachable3,
        bridge_spec_ctrl_flags: crate::test_tables::unreachable1,
        bridge_spec_get: crate::test_tables::unreachable1,
        bridge_spec_material: crate::test_tables::unreachable1,
        bridge_spec_set_avail_year: crate::test_tables::unreachable2,
        bridge_spec_set_ctrl_flags: crate::test_tables::unreachable2,
        bridge_spec_set_flags: crate::test_tables::unreachable2,
        bridge_spec_set_max_length: crate::test_tables::unreachable2,
        bridge_spec_set_min_length: crate::test_tables::unreachable2,
        bridge_spec_set_pillar_flags: crate::test_tables::unreachable4,
        bridge_spec_set_price: crate::test_tables::unreachable2,
        bridge_spec_set_speed: crate::test_tables::unreachable2,
        bridge_spec_sprite_table_empty: crate::test_tables::unreachable2,
        bridge_spec_sprite_table_entry: crate::test_tables::unreachable3,
        bridge_spec_sprite_table_piece_resize: crate::test_tables::unreachable3,
        bridge_spec_sprite_table_resize: crate::test_tables::unreachable2,
        bridge_spec_sprite_table_size: crate::test_tables::unreachable1,
        bridge_spec_transport_name: crate::test_tables::unreachable2,
        copyable_badges: crate::test_tables::unreachable4,
        currency_spec_code_clear: crate::test_tables::unreachable1,
        currency_spec_set_name: crate::test_tables::unreachable2,
        currency_spec_set_prefix: crate::test_tables::unreachable3,
        currency_spec_set_rate: crate::test_tables::unreachable2,
        currency_spec_set_separator: crate::test_tables::unreachable3,
        currency_spec_set_suffix: crate::test_tables::unreachable3,
        currency_spec_set_symbol_pos: crate::test_tables::unreachable2,
        currency_spec_set_to_euro: crate::test_tables::unreachable2,
        error_unknown_callback_result: crate::test_tables::unreachable3,
        get_badge: crate::test_tables::unreachable1,
        get_badge_variable_result: crate::test_tables::unreachable4,
        get_company_info: crate::test_tables::unreachable2,
        get_error_message_from_location_callback_result: crate::test_tables::unreachable6,
        get_language: crate::test_tables::unreachable1,
        get_num_sounds: crate::test_tables::unreachable0,
        get_or_create_badge: crate::test_tables::unreachable2,
        get_sound: crate::test_tables::unreachable1,
        grf_boolean_callback: crate::test_tables::unreachable3,
        grf_cargo_map: crate::test_tables::unreachable2,
        grf_file_airportspec_clear: crate::test_tables::unreachable1,
        grf_file_airportspec_get: crate::test_tables::unreachable2,
        grf_file_airportspec_make_unique: crate::test_tables::unreachable3,
        grf_file_airportspec_resize: crate::test_tables::unreachable2,
        grf_file_airportspec_shrink_to_fit: crate::test_tables::unreachable1,
        grf_file_airportspec_size: crate::test_tables::unreachable1,
        grf_file_airtspec_clear: crate::test_tables::unreachable1,
        grf_file_airtspec_get: crate::test_tables::unreachable2,
        grf_file_airtspec_make_unique: crate::test_tables::unreachable3,
        grf_file_airtspec_resize: crate::test_tables::unreachable2,
        grf_file_airtspec_shrink_to_fit: crate::test_tables::unreachable1,
        grf_file_airtspec_size: crate::test_tables::unreachable1,
        grf_file_at_or_null: crate::test_tables::unreachable1,
        grf_file_badge_list: crate::test_tables::unreachable2,
        grf_file_badge_list_clear: crate::test_tables::unreachable1,
        grf_file_badge_list_push_back: crate::test_tables::unreachable2,
        grf_file_badge_list_reserve: crate::test_tables::unreachable2,
        grf_file_badge_list_size: crate::test_tables::unreachable1,
        grf_file_badge_map_find: crate::test_tables::unreachable3,
        grf_file_cargo_list: crate::test_tables::unreachable1,
        grf_file_cargo_list_assign: crate::test_tables::unreachable2,
        grf_file_cargo_list_is_fallback: crate::test_tables::unreachable1,
        grf_file_cargo_list_resize: crate::test_tables::unreachable3,
        grf_file_cargo_map_fill: crate::test_tables::unreachable2,
        grf_file_grf_features_set: crate::test_tables::unreachable2,
        grf_file_housespec_clear: crate::test_tables::unreachable1,
        grf_file_housespec_get: crate::test_tables::unreachable2,
        grf_file_housespec_make_unique: crate::test_tables::unreachable3,
        grf_file_housespec_resize: crate::test_tables::unreachable2,
        grf_file_housespec_shrink_to_fit: crate::test_tables::unreachable1,
        grf_file_housespec_size: crate::test_tables::unreachable1,
        grf_file_id: crate::test_tables::unreachable1,
        grf_file_language_map_case_map_push_back: crate::test_tables::unreachable4,
        grf_file_language_map_gender_map_push_back: crate::test_tables::unreachable4,
        grf_file_language_map_set_plural_form: crate::test_tables::unreachable3,
        grf_file_name: crate::test_tables::unreachable1,
        grf_file_num_sounds: crate::test_tables::unreachable1,
        grf_file_objectspec_get: crate::test_tables::unreachable2,
        grf_file_objectspec_make_unique: crate::test_tables::unreachable2,
        grf_file_objectspec_resize: crate::test_tables::unreachable2,
        grf_file_objectspec_size: crate::test_tables::unreachable1,
        grf_file_param_resize: crate::test_tables::unreachable2,
        grf_file_param_size: crate::test_tables::unreachable1,
        grf_file_railtype_list: crate::test_tables::unreachable1,
        grf_file_railtype_map: crate::test_tables::unreachable1,
        grf_file_roadstops_get: crate::test_tables::unreachable2,
        grf_file_roadstops_make_unique: crate::test_tables::unreachable2,
        grf_file_roadstops_resize: crate::test_tables::unreachable2,
        grf_file_roadstops_size: crate::test_tables::unreachable1,
        grf_file_roadtype_list: crate::test_tables::unreachable1,
        grf_file_roadtype_map: crate::test_tables::unreachable1,
        grf_file_set_badge_map: crate::test_tables::unreachable3,
        grf_file_set_canal_local_properties_callback_mask: crate::test_tables::unreachable3,
        grf_file_set_canal_local_properties_flags: crate::test_tables::unreachable3,
        grf_file_set_cargo_list: crate::test_tables::unreachable3,
        grf_file_set_cargo_list_is_fallback: crate::test_tables::unreachable2,
        grf_file_set_cargo_map: crate::test_tables::unreachable3,
        grf_file_set_grf_version: crate::test_tables::unreachable2,
        grf_file_set_grfid: crate::test_tables::unreachable2,
        grf_file_set_num_sounds: crate::test_tables::unreachable2,
        grf_file_set_param: crate::test_tables::unreachable3,
        grf_file_set_price_base_multipliers: crate::test_tables::unreachable3,
        grf_file_set_sound_offset: crate::test_tables::unreachable2,
        grf_file_set_traininfo_vehicle_pitch: crate::test_tables::unreachable2,
        grf_file_set_traininfo_vehicle_width: crate::test_tables::unreachable2,
        grf_file_sound_offset: crate::test_tables::unreachable1,
        grf_file_stations_get: crate::test_tables::unreachable2,
        grf_file_stations_make_unique: crate::test_tables::unreachable2,
        grf_file_stations_resize: crate::test_tables::unreachable2,
        grf_file_stations_size: crate::test_tables::unreachable1,
        grf_file_traininfo_vehicle_pitch: crate::test_tables::unreachable1,
        grf_file_traininfo_vehicle_width: crate::test_tables::unreachable1,
        grf_file_tramtype_list: crate::test_tables::unreachable1,
        grf_file_tramtype_map: crate::test_tables::unreachable1,
        grf_file_version: crate::test_tables::unreachable1,
        grf_parameter: crate::test_tables::unreachable2,
        grf_price_shift: crate::test_tables::unreachable2,
        house_spec_building_name: crate::test_tables::unreachable1,
        language_metadata_get_case_index: crate::test_tables::unreachable3,
        language_metadata_get_gender_index: crate::test_tables::unreachable3,
        mark_badge_seen: crate::test_tables::unreachable2,
        nearby_tile_information: crate::test_tables::unreachable2,
        object_spec_set_callback_mask: crate::test_tables::unreachable2,
        object_spec_set_class_index: crate::test_tables::unreachable2,
        sound_entry_assign: crate::test_tables::unreachable3,
        sound_entry_set_file: crate::test_tables::unreachable3,
        sound_entry_set_file_offset: crate::test_tables::unreachable3,
        sound_entry_set_grf_container_ver: crate::test_tables::unreachable3,
        sound_entry_set_priority: crate::test_tables::unreachable3,
        sound_entry_set_source: crate::test_tables::unreachable3,
        sound_entry_set_volume: crate::test_tables::unreachable3,
        sprite_groups: crate::test_tables::unreachable0,
        terrain_type: crate::test_tables::unreachable1,
        water_feature: crate::test_tables::unreachable1,
        water_feature_set_grffile: crate::test_tables::unreachable2,
        water_feature_set_group: crate::test_tables::unreachable2,
        // Native library operations.
        kdtree_partition: crate::test_tables::unreachable2,
        network_client_info: crate::test_tables::unreachable1,
        string_data: crate::test_tables::unreachable2,
        utf8_length: crate::test_tables::unreachable2,
        // Presentation: sound, dirty marks and cost animation.
        cost_animation: crate::test_tables::unreachable4,
        mark_dirty: tile,
        mark_dirty_height: tile_offset,
        play_sound,
        play_tile_sound: crate::test_tables::unreachable3,
        screen_dirty: crate::test_tables::unreachable0,
        // Fatal and diagnostic paths.
        bad_variant_access: crate::test_tables::unreachable0,
        fatal_error: crate::test_tables::unreachable2,
        not_reached: crate::test_tables::unreachable3,
        yapf_rail_dump_state: crate::test_tables::unreachable2,
    }
}

/// Shared complete RNG state; both streams survive scoped engine reseeding.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RandomSeeds {
    /// Simulation stream state.
    pub random: [u32; 2],
    /// Presentation stream state.
    pub interactive: [u32; 2],
}
#[repr(C)]
/// Borrowed synchronous shared RNG operations.
pub struct RandomServices {
    /// Restore both streams without a draw.
    pub restore: unsafe extern "C" fn(RandomSeeds),
    /// Save both streams without a draw.
    pub save: unsafe extern "C" fn() -> RandomSeeds,
    /// Original `SetRandomSeed` operation.
    pub set_seed: unsafe extern "C" fn(u32),
}

/// Canonical shared rail/signal map operations; pointers remain immutable for the call.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RailMapServices {
    /// `CycleSignalSide(t, track)`.
    pub cycle_signal_side: extern "C" fn(u32, u8),
    /// `HasDepotReservation(t)`.
    pub depot_reserved: extern "C" fn(u32) -> bool,
    /// `GetRustRailGroundServices()`: the rail ground table.
    pub ground: *const crate::ground::RailServices,
    /// `MakeRailDepot(tile, owner, depot_id, dir, rail_type)`.
    pub make_rail_depot: extern "C" fn(u32, u8, u16, u8, u8),
    /// `MakeRailNormal(t, o, b, r)`.
    pub make_rail_normal: extern "C" fn(u32, u8, u8, u8),
    /// `GetRailReservationTrackBits(t)`.
    pub rail_reservation: extern "C" fn(u32) -> crate::track_type::TrackBits,
    /// `SetRailDepotExitDirection(tile, dir)`.
    pub set_depot_exit: extern "C" fn(u32, u8),
    /// `SetHasSignals(tile, signals)`.
    pub set_has_signals: extern "C" fn(u32, bool),
    /// `SetPresentSignals(tile, signals)`.
    pub set_present_signals: extern "C" fn(u32, u8),
    /// `SetRailType(t, r)`.
    pub set_rail_type: extern "C" fn(u32, u8),
    /// `SetSignalStateByTrackdir(tile, trackdir, state)`.
    pub set_signal_state: extern "C" fn(u32, u8, u8) -> (),
    /// `SetSignalStates(tile, state)`.
    pub set_signal_states: extern "C" fn(u32, u8),
    /// `SetSignalType(t, track, s)`.
    pub set_signal_type: extern "C" fn(u32, u8, u8),
    /// `SetSignalVariant(t, track, v)`.
    pub set_signal_variant: extern "C" fn(u32, u8, u8),
    /// `SetTrackBits(t, b)`.
    pub set_track_bits: extern "C" fn(u32, u8),
    /// `SetTrackReservation(t, b)`.
    pub set_track_reservation: extern "C" fn(u32, u8),
    /// `GetSignalVariant(t, track)`.
    pub signal_variant: extern "C" fn(u32, u8) -> crate::signal_type::SignalVariant,
}

/// A live native `CommandCost` borrowed for the synchronous entry.
#[derive(Clone, Copy)]
pub(crate) struct Cost<'a>(
    pub(crate) *mut CommandCost,
    pub(crate) &'a CommandCostServices,
);
impl Cost<'_> {
    /// `CommandCost()`: a successful result of no cost.
    pub(crate) fn zero(self) {
        (self.1.zero)(self.0);
    }
    /// `CommandCost(msg)`: an error with a message.
    pub(crate) fn error(self, msg: StringID) {
        (self.1.error)(self.0, msg.base());
    }
    /// `CommandCost(msg, extra_msg)`: an error with an extra message.
    pub(crate) fn error_extra(self, msg: StringID, extra_msg: StringID) {
        (self.1.error_extra)(self.0, msg.base(), extra_msg.base());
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
    pub(crate) fn succeeded(self) -> bool {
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
    /// `GetCost()`.
    pub(crate) fn get_cost(self) -> i64 {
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
