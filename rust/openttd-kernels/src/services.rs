/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Copied, synchronous shared-world leaves. C++ wrappers are noexcept: environmental
//! failures terminate there. No world reference or borrow crosses a leaf call.
#![allow(unsafe_code, clippy::cast_possible_truncation)]
pub use crate::clear_map::ClearGround as ClearGroundType;
pub use crate::direction_type::DiagDirection;
pub use crate::economy_type::ExpensesType as ExpenseType;
pub use crate::landscape_type::LandscapeType;
pub use crate::map_func::Map;
pub use crate::rail_map::RailGroundType;
pub use crate::rail_map::RailTileType;
pub use crate::rail_type::RailType;
pub use crate::road_map::Roadside;
pub use crate::road_type::RoadBits;
pub use crate::road_type::RoadTramType;
pub use crate::road_type::RoadType;
pub use crate::signal_type::SignalState;
pub use crate::signal_type::SignalType;
pub use crate::signal_type::SignalVariant;
pub use crate::slope_type::Foundation;
pub use crate::slope_type::Slope;
pub use crate::station_type::RoadStopType;
pub use crate::station_type::StationType;
pub use crate::timer_game_calendar::CalendarDate;
pub use crate::timer_game_economy::EconomyDate;
pub use crate::track_type::Track;
pub use crate::track_type::TrackBits;
pub use crate::track_type::Trackdir;
pub use crate::transport_type::TransportType;
pub use crate::tree_map::TreeGround;
pub use crate::water::FloodingBehaviour;
pub use crate::water_map::WaterClass;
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
    /// Start a native `CommandCost` lifetime in pinned opaque stack storage.
    pub construct: unsafe extern "C" fn(*mut CommandCostStorage) -> *mut CommandCost,
    /// End exactly the native lifetime begun by construct.
    pub destroy: unsafe extern "C" fn(*mut CommandCost),
    /// Assign native successful zero cost.
    pub zero: extern "C" fn(*mut CommandCost),
    /// Assign the native `StringID` error constructor, including `INVALID_STRING_ID`.
    pub error: extern "C" fn(*mut CommandCost, u32),
    /// Assign native `ExpensesType` and saturating `Money` value.
    pub expense_money: extern "C" fn(*mut CommandCost, u8, i64),
    /// Assign the native `CommandCost(StringID msg, StringID extra_msg)` error constructor.
    pub error_extra: extern "C" fn(*mut CommandCost, u32, u32),
    /// Use native `CommandCostWithParam(StringID, uint64_t)` encoding.
    pub error_param: extern "C" fn(*mut CommandCost, u32, u64),
    /// Add the moved native result, retaining first-error semantics.
    pub add: extern "C" fn(*mut CommandCost, *mut CommandCost),
    /// Move-assign every native field, including encoded parameters.
    pub move_cost: extern "C" fn(*mut CommandCost, *mut CommandCost),
    /// Add native Money with its original saturation.
    pub amount: extern "C" fn(*mut CommandCost, i64),
    /// Query native `Succeeded()`.
    pub success: extern "C" fn(*const CommandCost) -> bool,
    /// Query native `GetErrorMessage()`.
    pub error_message: extern "C" fn(*const CommandCost) -> u32,
    /// Query native `GetCost()`.
    pub money: extern "C" fn(*const CommandCost) -> i64,
    /// Original expense category; read only for a nonzero successful execution.
    pub expense: extern "C" fn(*const CommandCost) -> ExpenseType,
    /// Native `MakeError`, keeping owner and encoded message.
    pub make_error: unsafe extern "C" fn(*mut CommandCost, u32),
    /// Native owned-by parameter formatting after the local-company decision.
    pub encode_owned_by:
        extern "C" fn(*mut CommandCost, crate::company_type::Owner, crate::tile_type::TileIndex),
    /// Native error-owner metadata.
    pub error_owner: extern "C" fn(*mut CommandCost, crate::company_type::Owner),
    /// Native `SetEncodedMessage` of the encoded bytes.
    pub set_encoded_message: extern "C" fn(*mut CommandCost, ByteSpan),
}

/// Ordinary direct commands. Native result storage retains complete errors and
/// parameters; owner accesses must end before a command can reenter Rust.
/// Pointer callbacks require live caller-owned costs and, when nonnull, a live
/// native train. They neither retain nor free those pointers.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CommandServices {
    /// Shared command metadata from the native traits table.
    pub command_flags: extern "C" fn(u8) -> u16,
    /// `GetCommandName`: the command's name in the native traits table.
    pub command_name: extern "C" fn(u8) -> ByteSpan,
    /// Original command type for pause admission.
    pub command_type: extern "C" fn(u8) -> u8,
    /// Original command-range validation.
    pub command_valid: extern "C" fn(u8) -> bool,
    /// Canonical native finance owner resolution and presentation leaves.
    pub finance: &'static crate::company::FinanceServices,
    /// Canonical infrastructure window invalidation.
    pub infrastructure_dirty: extern "C" fn(u8),
    /// Original `CMD_LANDSCAPE_CLEAR`, with actual `DoCommandFlags` width.
    pub landscape_commands: extern "C" fn() -> *const crate::landscape_cmd::LandscapeServices,
    /// Company owner for direct ownership checks.
    pub company: extern "C" fn() -> *const crate::company::Services,
    /// Shared map, company and generation observations of the invocation lifecycle.
    pub shared: &'static Services,
    /// Native result storage of every invocation.
    pub cost: &'static CommandCostServices,
    /// Rail map table of the signal buffer owner for `UpdateSignalsInBuffer`.
    pub rail_map: &'static RailMapServices,
    /// Native signal leaves of the signal buffer owner.
    pub signals: &'static crate::signal::SignalServices,
    /// `_shift_pressed`.
    pub shift_pressed: extern "C" fn() -> bool,
    /// `ShowErrorMessage(summary_msg, x, y, cc)` for a failed result at pixel coordinates,
    /// with the encoded summary.
    pub error_message: extern "C" fn(ByteSpan, i32, i32, *const CommandCost),
    /// `ShowEstimatedCostOrIncome`.
    pub estimate: extern "C" fn(i64, i32, i32),
}

impl CommandServices {
    /// Ownership checks require a live borrowed native command result.
    pub(crate) unsafe fn ownership(&self, out: *mut CommandCost, owner: u8, tile: u32) {
        let company = unsafe { &*(self.company)() };
        crate::company::check_ownership(
            company,
            Cost(out, company.cost),
            crate::company_type::CompanyID(owner),
            crate::tile_type::TileIndex(tile),
        );
    }
}

/// Opaque native town shell. Its address identifies the shell, not the Rust owner.
pub use crate::town_type::TownHandle;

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
    pub(crate) unsafe fn bytes<'a>(self) -> &'a [u8] {
        if self.size == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(self.data, self.size) }
        }
    }
    /// Byte equality of two live spans, as `std::string` or `std::string_view` `==`.
    pub(crate) fn same_bytes(self, other: Self) -> bool {
        self.size == other.size
            && (self.size == 0
                // SAFETY: Both spans denote live readable bytes for the producing entry.
                || unsafe {
                    std::slice::from_raw_parts(self.data, self.size)
                        == std::slice::from_raw_parts(other.data, other.size)
                })
    }
}

pub use crate::map_func::TileTypeAllocation;
pub(crate) use crate::map_func::{BaseTileLayout, ExtendedTileLayout};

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

/// Typed native leaves used by the complete shared clear-square policy.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ClearSquareServices {
    /// Original tile procedure animation capability.

    /// Original animated-tile erasure, including immediate erasure mode.

    /// Original generation setting at map replacement.
    pub generating_world: extern "C" fn() -> bool,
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
    pub rail_type_info: extern "C" fn(RailType) -> *const crate::rail::RailTypeInfo,
    /// `RailTypeInfo::introduces_railtypes`.
    pub rail_type_introduces_railtypes: extern "C" fn(*const crate::rail::RailTypeInfo) -> u64,
    /// `RailTypeInfo::introduction_date`.
    pub rail_type_introduction_date: extern "C" fn(*const crate::rail::RailTypeInfo) -> i32,
    /// `RailTypeInfo::introduction_required_railtypes`.
    pub rail_type_introduction_required_railtypes:
        extern "C" fn(*const crate::rail::RailTypeInfo) -> u64,
    /// `RailTypeInfo::label`.
    pub rail_type_label: extern "C" fn(*const crate::rail::RailTypeInfo) -> u32,
    /// `RailTypeInfo::max_speed`.
    pub rail_type_max_speed: extern "C" fn(*const crate::rail::RailTypeInfo) -> u16,
    /// `RailTypeInfo::powered_railtypes`.
    pub rail_type_powered_railtypes: extern "C" fn(*const crate::rail::RailTypeInfo) -> u64,
    /// Typed Rust post lifecycles and native argument codecs.
    pub command_post: extern "C" fn() -> &'static crate::command_post::Services,
    /// Complete synchronous movement owner; immutable process-lifetime table.
    pub movement: *const crate::movement::MovementServices,
    /// Canonical native tile owner write.
    pub set_tile_owner: extern "C" fn(u32, u8),
    /// `AutoslopeEnabled()`.
    pub autoslope: extern "C" fn() -> bool,
    /// Original native `bay_stop_direction` map observation.
    pub bay_stop_direction: extern "C" fn(u32) -> u8,
    /// Bridge specification speed at this bridge tile.
    pub bridge_speed: extern "C" fn(u32) -> u16,
    /// `construction.build_on_slopes`.
    pub build_on_slopes: extern "C" fn() -> bool,
    /// `CargoSpec::Get(cargo)->name`.
    pub cargo_name: extern "C" fn(u8) -> u32,
    /// Native leaves for direct shared Rust clear-square control.
    pub clear_square_services: ClearSquareServices,
    /// Whether this company pool ID is a live human company.
    pub company_human: extern "C" fn(u8) -> bool,
    /// Canonical live infrastructure of a source-valid native company.
    pub company_infrastructure:
        extern "C" fn(u8) -> *mut crate::company_base::CompanyInfrastructure,
    /// Whether this company pool ID is live.
    pub company_valid: extern "C" fn(u8) -> bool,
    /// Opaque context for test fixtures; production leaves ignore it.
    pub context: *mut c_void,
    /// Canonical `ShowCostOrIncomeAnimation` presentation leaf.
    pub cost_animation: extern "C" fn(i32, i32, i32, i64),
    /// Current native command actor, read at the original short-circuit point.
    pub current_company: extern "C" fn() -> u8,
    /// `GetDepotIndex`.
    pub depot_index: extern "C" fn(u32) -> u16,
    /// Shared live disaster sound setting.
    pub disaster_sound: extern "C" fn() -> bool,
    /// Original native `drive_through_axis` map observation.
    pub drive_through_axis: extern "C" fn(u32) -> u8,
    /// Original pathfinding setting, observed at the calling branch.
    pub forbid_90_deg: extern "C" fn() -> bool,
    /// `HouseSpec::Get`.
    pub house_spec_get: extern "C" fn(u16) -> *const crate::house::HouseSpec,
    /// `GetIndustryGfx`, with its tile-type assertion and its translation through the
    /// industry tile overrides, which have no Rust port (#565).
    pub industry_gfx: extern "C" fn(u32) -> u16,
    /// Original native `is_bay_stop` map observation.
    pub is_bay_stop: extern "C" fn(u32) -> bool,
    /// Original native `is_drive_through_stop` map observation.
    pub is_drive_through_stop: extern "C" fn(u32) -> bool,
    /// `_local_company`, read at the original's observation point.
    pub local_company: extern "C" fn() -> u8,
    /// `_local_company = company`.
    pub set_local_company_id: extern "C" fn(u8),
    /// Canonical `Tile` and `Map` statics, loaded at each observation.
    pub map: *const crate::map_func::MapStatics,
    /// Shared addresses of canonical settings; field values are loaded at their source branches.
    pub settings: *const crate::settings_type::SettingAddresses,
    /// Shared live map max x observation.
    pub map_max_x: extern "C" fn() -> u32,
    /// Shared live map max y observation.
    pub map_max_y: extern "C" fn() -> u32,
    /// `MarkTileDirtyByTile` with the default bridge offset.
    pub mark_dirty: extern "C" fn(u32),
    /// `MarkTileDirtyByTile(tile, bridge_level_offset)`.
    pub mark_dirty_height: extern "C" fn(u32, i32),
    /// Next live company at or after this ID; 255 denotes end.
    pub next_company: extern "C" fn(u8) -> u8,
    /// Shared live no jetcrash observation.
    pub no_jetcrash: extern "C" fn() -> bool,
    /// Shared live plane crashes observation.
    pub plane_crashes: extern "C" fn() -> u8,
    /// Shared live plane speed observation.
    pub plane_speed: extern "C" fn() -> u8,
    /// One shared game Random draw, including debug logging.
    pub random: extern "C" fn(*mut c_void) -> u32,
    /// Original `GetAnyRoadBits`, parameterized by `RoadTramType`.
    pub road_bits: extern "C" fn(u32, u8, bool) -> u8,
    /// Canonical native `HasCrossingReservation`.
    pub crossing_reserved: extern "C" fn(u32) -> bool,
    /// Canonical native `SetCrossingReservation`.
    pub set_crossing_reserved: extern "C" fn(u32, bool),
    /// Original `MayHaveRoad`, including road-stop and transport guards.
    pub may_have_road: extern "C" fn(u32) -> bool,
    /// Canonical native `set_road_bits` service.
    pub set_road_bits: extern "C" fn(u32, u8, u8),
    /// Canonical native `set_road_type` service.
    pub set_road_type: extern "C" fn(u32, u8, u8),
    /// Canonical native `set_road_owner` service.
    pub set_road_owner: extern "C" fn(u32, u8, u8),
    /// Canonical native `set_road_directions` service.
    pub set_road_directions: extern "C" fn(u32, u8),
    /// Canonical native `road_powered` service.
    pub road_powered: extern "C" fn(u8, u8) -> bool,
    /// Leaves for direct Rust type introduction and admission.
    pub type_availability: extern "C" fn() -> *const crate::type_availability::Services,
    /// Native leaves for direct calls to the shared Rust PBS owner.
    pub pbs_services: extern "C" fn(*const Services) -> *const crate::pbs::PbsServices,
    /// Shared live service at helipad observation.
    pub service_at_helipad: extern "C" fn() -> bool,
    /// `ClearBridgeMiddle`.
    pub clear_bridge_middle: extern "C" fn(u32),
    /// `SetTropicZone`.
    pub set_tropic_zone: extern "C" fn(u32, u8),
    /// Native record deletion and canonical configured height address.
    pub snow_line_support: crate::snow_line::Support,
    /// `GetStationIndex`.
    pub station_index: extern "C" fn(u32) -> u16,
    /// `Station::Get(station)->had_vehicle_of_type`, as its base byte.
    pub station_had_vehicle_of_type: extern "C" fn(u16) -> u8,
    /// `Station::Get(station)->had_vehicle_of_type |= type`.
    pub station_add_vehicle_of_type: extern "C" fn(u16, u8),
    /// `&st->had_vehicle_of_type` of a resolved `Station *`, as its base byte's address.
    /// The ID-based readers above delegate to it after `Station::Get`.
    pub station_had_vehicle_of_type_field: extern "C" fn(*mut crate::station::Station) -> *mut u8,
    /// `Station::Get(station)->xy`.
    pub station_xy: extern "C" fn(u16) -> u32,
    /// `BaseStation::Get(station)`.
    pub base_station: extern "C" fn(u16) -> *mut crate::station::BaseStation,
    /// `BaseStation::Get(station)->xy`.
    pub base_station_xy: extern "C" fn(u16) -> u32,
    /// `Station::Get(station)->facilities`, as its base byte.
    pub station_facilities: extern "C" fn(u16) -> u8,
    /// `Waypoint::Get(waypoint)->IsSingleTile()`.
    pub waypoint_is_single_tile: extern "C" fn(u16) -> bool,
    /// Canonical shared `docking_tile` service.
    pub road_commands: extern "C" fn() -> *const crate::road_cmd::RoadCommandServices,
    /// Stateless native STL median selection and strict partition over split keys.
    pub kdtree_partition: extern "C" fn(*mut crate::kdtree::SplitKey<u16>, usize) -> usize,
    /// Canonical native station command table.
    pub station_commands: extern "C" fn() -> *const crate::station_cmd::CommandServicesTable,
    /// Canonical native station catchment table.
    pub station_catchment: extern "C" fn() -> *const crate::station::CatchmentServices,
    /// Canonical shared `station_serve_neutral` service.
    pub station_serve_neutral: extern "C" fn() -> bool,
    /// Canonical shared `station_type` service.
    pub station_type: extern "C" fn(u32) -> StationType,
    /// Canonical shared `town_next_id` service.
    pub town_next_id: extern "C" fn(u32) -> u32,
    /// Canonical native town shell resolver.
    pub town_by_id: extern "C" fn(u32) -> *mut TownHandle,
    /// Canonical shared `town_owner_by_id` service.
    pub town_owner_by_id: extern "C" fn(u32) -> *mut crate::town::State,
    /// Canonical shared `utf8_length` service.
    pub utf8_length: extern "C" fn(*const u8, usize) -> usize,
    /// Canonical shared `vehicle_next` service.
    pub vehicle_next: extern "C" fn(u32) -> Option<crate::vehicle::VehicleRef>,
    /// Original native `tile_max_z` map observation.
    pub tile_max_z: extern "C" fn(u32) -> i32,
    /// `GetTileOwner`.
    pub tile_owner: extern "C" fn(u32) -> u8,
    /// `GetTileSlope`.
    pub tile_slope: extern "C" fn(u32) -> u8,
    /// `GetTileType`.
    pub tile_type: extern "C" fn(u32) -> u8,
    /// Original native `tile_valid` map observation.
    pub tile_valid: extern "C" fn(u32) -> bool,
    /// `GetTileZ`.
    pub tile_z: extern "C" fn(u32) -> i32,
    /// Original native `town_index` map observation.
    pub town_index: extern "C" fn(u32) -> u16,
    /// Resolve the single Rust owner of a live native town shell.
    pub town_owner: extern "C" fn(*const TownHandle) -> *mut crate::town::State,
    /// Original train track direction, computed lazily at the consuming branch.
    pub train_trackdir: unsafe extern "C" fn(*const Train) -> Trackdir,
    /// `GetTropicZone`.
    pub tropic_zone: extern "C" fn(u32) -> u8,
    /// Original `UpdateLevelCrossing`; callers retain their original sound argument.
    pub update_level_crossing: extern "C" fn(u32, bool),
    /// Whether the economy is in recession.
    pub recession: extern "C" fn() -> bool,
    /// Global game tick counter.
    pub tick_counter: extern "C" fn() -> u64,
    /// Number of towns in the pool.
    pub town_count: extern "C" fn() -> usize,
    /// `ApplyFoundationToSlope`, returning the height added and the modified slope.
    pub apply_foundation: extern "C" fn(Foundation, Slope) -> FoundationSlope,
    /// `GetClearGround`.
    pub clear_ground: extern "C" fn(u32) -> ClearGroundType,
    /// `MakeShore`.
    pub make_shore: extern "C" fn(u32),
    /// `MakeSnow(tile, density)`.
    pub make_snow: extern "C" fn(u32, u32),
    /// `SndPlayTileFx(sound, tile)`.
    pub play_sound: extern "C" fn(u32, u16),
    /// `PlayTileSound(file, sound_id, tile)`.
    pub play_tile_sound: extern "C" fn(*const crate::newgrf::GRFFile, u16, u32),
    /// Canonical clear-field fence write, retaining native enum and integer widths.
    pub set_fence: extern "C" fn(u32, DiagDirection, u32),
    /// `GetTreeGround`.
    pub tree_ground: extern "C" fn(u32) -> TreeGround,
    /// Immutable water table, resolved lazily to avoid native static-init cycles.
    pub water_services: extern "C" fn() -> *const crate::water::WaterServices,
    /// `for (Station *st : Station::Iterate())`, visiting each station with its
    /// canonical service owner and index. Visits may reenter but never add or
    /// delete a station.
    pub for_each_station: extern "C" fn(*mut c_void, StationVisitor),
    /// Native road stop shells and their vehicle reads.
    pub road_stops: extern "C" fn() -> *const crate::road_stop::RoadStopServices,
    /// `GetNearbyTile` with signed offsets.
    pub nearby_tile: extern "C" fn(u8, u32) -> u32,
    /// `GetNearbyTileInformation`.
    pub nearby_tile_information: extern "C" fn(u32, bool) -> u32,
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
    /// Native client-info pool lookup; null when the ID is unknown.
    pub network_client_info: extern "C" fn(u32) -> *mut c_void,
    /// `MarkWholeScreenDirty`.
    pub screen_dirty: extern "C" fn(),
    /// `std::string` at `ptr`: `data()`, with `size()` in `length`.
    pub string_data: extern "C" fn(ptr: *const c_void, length: *mut usize) -> *const u8,
    /// `GetTerrainType`.
    pub terrain_type: extern "C" fn(u32) -> u32,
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
    /// `AppendCopyableBadgeList` over readable spans; output holds their combined capacity.
    pub copyable_badges: extern "C" fn(
        crate::newgrf_specs::BadgeSpan,
        crate::newgrf_specs::BadgeSpan,
        u8,
        *mut u32,
    ) -> usize,
    /// `GetBadge(index)`: the badge of a global ID, or null.
    pub get_badge: extern "C" fn(u32) -> *mut crate::newgrf_badge::Badge,
    /// `GRFFile::badge_list[index]` of a non-null file, as its base integer.
    pub grf_file_badge_list: extern "C" fn(*const crate::newgrf::GRFFile, usize) -> u32,
    /// `std::size(GRFFile::badge_list)` of a non-null file.
    pub grf_file_badge_list_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
    /// `GRFFile::badge_map.find(id)` of a non-null file: whether it is found, and its badge's
    /// base integer in the output.
    pub grf_file_badge_map_find:
        extern "C" fn(*const crate::newgrf::GRFFile, u16, *mut u32) -> bool,
    /// `GRFFile::grf_version` of a non-null file.
    pub grf_file_version: extern "C" fn(*const c_void) -> u8,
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
    /// Store `GRFFile::cargo_list[id]` of a non-null file.
    pub grf_file_set_cargo_list: extern "C" fn(*mut c_void, u32, u32),
    /// Store `GRFFile::cargo_list_is_fallback` of a non-null file.
    pub grf_file_set_cargo_list_is_fallback: extern "C" fn(*mut c_void, bool),
    /// Store `GRFFile::cargo_map[cargo]` of a non-null file.
    pub grf_file_set_cargo_map: extern "C" fn(*mut c_void, u8, u8),
    /// `AddStringForMapping(source, target)`: record a `NewGRF` string to map into the
    /// `StringID` at `target` once the strings are loaded.
    pub add_string_for_mapping:
        extern "C" fn(crate::newgrf_text_type::GRFStringID, *mut crate::strings_type::StringID),
    /// `GRFFile::railtype_list` of a non-null file, live until the next write to it.
    pub grf_file_railtype_list:
        extern "C" fn(*const c_void) -> crate::type_registry::RailTypeLabels,
    /// `GRFFile::railtype_map` of a non-null file, read and written in place.
    pub grf_file_railtype_map: extern "C" fn(*mut c_void) -> crate::type_registry::RailTypeMap,
    /// `GRFFile::roadtype_list` of a non-null file, live until the next write to it.
    pub grf_file_roadtype_list:
        extern "C" fn(*const c_void) -> crate::type_registry::RoadTypeLabels,
    /// `GRFFile::roadtype_map` of a non-null file, read and written in place.
    pub grf_file_roadtype_map: extern "C" fn(*mut c_void) -> crate::type_registry::RoadTypeMap,
    /// `GRFFile::tramtype_list` of a non-null file, live until the next write to it.
    pub grf_file_tramtype_list:
        extern "C" fn(*const c_void) -> crate::type_registry::RoadTypeLabels,
    /// `GRFFile::tramtype_map` of a non-null file, read and written in place.
    pub grf_file_tramtype_map: extern "C" fn(*mut c_void) -> crate::type_registry::RoadTypeMap,
    /// `RustGRFPriceShift`: the live file multiplier, including its null-file default.
    pub grf_price_shift: extern "C" fn(*const c_void, u32) -> i32,
    /// `GRFFile::cargo_map` entry of a non-null file.
    pub grf_cargo_map: extern "C" fn(*const c_void, u8) -> u8,
    /// `ConvertBooleanCallback` for a non-null file.
    pub grf_boolean_callback: extern "C" fn(*const c_void, u16, u16) -> bool,
    /// `ErrorUnknownCallbackResult(grfid, cbid, cb_res)`: record that a `NewGRF` returned an
    /// unknown/invalid callback result.
    pub error_unknown_callback_result: extern "C" fn(u32, crate::newgrf_callbacks::CallbackID, u16),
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
    /// Loaded GRF file at an index, or null past the end.
    pub grf_file_at_or_null: extern "C" fn(usize) -> *mut c_void,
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
    /// `GRFFile::filename` of a non-null file, live while the file is.
    pub grf_file_name: extern "C" fn(*const c_void) -> ByteSpan,
    /// `GRFFile::param.resize(size)` of a non-null file.
    pub grf_file_param_resize: extern "C" fn(*mut crate::newgrf::GRFFile, usize),
    /// `GRFFile::param.size()` of a non-null file.
    pub grf_file_param_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
    /// Store `GRFFile::grf_version` of a non-null file.
    pub grf_file_set_grf_version: extern "C" fn(*mut crate::newgrf::GRFFile, u8),
    /// Store `GRFFile::grfid` of a non-null file.
    pub grf_file_set_grfid: extern "C" fn(*mut crate::newgrf::GRFFile, u32),
    /// Store `GRFFile::param[index]` of a non-null file.
    pub grf_file_set_param: extern "C" fn(*mut crate::newgrf::GRFFile, usize, u32),
    /// Store `GRFFile::traininfo_vehicle_pitch` of a non-null file.
    pub grf_file_set_traininfo_vehicle_pitch: extern "C" fn(*mut crate::newgrf::GRFFile, i32),
    /// Store `GRFFile::traininfo_vehicle_width` of a non-null file.
    pub grf_file_set_traininfo_vehicle_width: extern "C" fn(*mut crate::newgrf::GRFFile, u32),
    /// `GRFFile::traininfo_vehicle_pitch` of a non-null file.
    pub grf_file_traininfo_vehicle_pitch: extern "C" fn(*const c_void) -> i32,
    /// `GRFFile::traininfo_vehicle_width` of a non-null file.
    pub grf_file_traininfo_vehicle_width: extern "C" fn(*const c_void) -> u32,
    /// `GRFFile::objectspec[id].get()` of a non-null file, unchecked.
    pub grf_file_objectspec_get:
        extern "C" fn(*const crate::newgrf::GRFFile, usize) -> *mut crate::objects::ObjectSpec,
    /// `GRFFile::objectspec.size()` of a non-null file.
    pub grf_file_objectspec_size: extern "C" fn(*const crate::newgrf::GRFFile) -> usize,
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
    /// Canonical native `GRFFile::GetParam` shared by loaders and resolvers.
    pub grf_parameter: extern "C" fn(*const c_void, u32) -> u32,
    /// `_rust_newgrf_specs`; read through `specs`.
    pub newgrf_specs: *const crate::newgrf_specs::Specs,
    /// `GetBadgeVariableResult` for a non-null file and a badge list.
    pub get_badge_variable_result: extern "C" fn(*const c_void, *const u32, usize, u32) -> u32,
    /// `GetCompanyInfo(owner, l)`: company information like in vehicle var 43 or station var
    /// 43, for `owner` and its livery `l`, or its default livery where `l` is null.
    pub get_company_info: extern "C" fn(u8, *const crate::livery::Livery) -> u32,
    /// The rail search's `DumpState`, from the words `rail_yapf.rs` encodes:
    /// the native `DumpTarget` and node and segment `Dump` templates, which
    /// #725 retires.
    pub yapf_rail_dump_state: unsafe extern "C" fn(*const u32, u32),
    /// Native `std::bad_variant_access` of `std::get`; it does not return.
    pub bad_variant_access: extern "C" fn(),
    /// Native `NOT_REACHED`.
    pub not_reached: extern "C" fn(),
    /// Native `FatalErrorI` of a formatted message; it does not return.
    pub fatal_error: extern "C" fn(*const u8, usize),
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
    pub slope: Slope,
}
impl Services {
    /// Canonical `Map::LogY`, including before the first allocation.
    pub(crate) fn map_log_y(&self) -> u32 {
        unsafe { (*self.map).log_y.read() }
    }
    /// Canonical `Map::Size()`, loaded at the observation point.
    pub(crate) fn map_size(&self) -> u32 {
        unsafe { (*self.map).size.read() }
    }
    /// Immutable address catalog; its targets are read with field-sized raw loads.
    pub(crate) fn settings(&self) -> &crate::settings_type::SettingAddresses {
        unsafe { &*self.settings }
    }

    /// Typed `NewGRF` specification leaves.
    #[must_use]
    pub fn specs(&self) -> &crate::newgrf_specs::Specs {
        // SAFETY: `GetRustSharedServices` points at the process-lifetime `_rust_newgrf_specs`.
        #[allow(unsafe_code)]
        unsafe {
            &*self.newgrf_specs
        }
    }
    /// Capture `Map::LogX()` and native `TileAdd` policy for a synchronous entry.
    #[must_use]
    pub fn map(&self) -> Map {
        // SAFETY: The immutable table and canonical statics outlive the entry;
        // map reset/load/mutex yield is excluded while its dimensions are used.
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
    #[allow(unsafe_code)]
    pub(crate) fn for_each_station<
        F: FnMut(*const crate::station::Station, *mut crate::station_service::Service, u16),
    >(
        &self,
        mut visit: F,
    ) {
        unsafe extern "C" fn invoke<
            F: FnMut(*const crate::station::Station, *mut crate::station_service::Service, u16),
        >(
            context: *mut c_void,
            station: *const crate::station::Station,
            service: *mut crate::station_service::Service,
            id: u16,
        ) {
            // SAFETY: The service borrows this unique closure only during the call.
            unsafe { (&mut *context.cast::<F>())(station, service, id) }
        }
        (self.for_each_station)(std::ptr::from_mut(&mut visit).cast(), invoke::<F>);
    }
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDNativeTileTypeAccess::ExtendedTile" ["landscape"] => crate::services::ExtendedTileLayout {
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
    "OpenTTDNativeTileTypeAccess::BaseTile" ["landscape"] => BaseTileLayout {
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
        save,
        restore,
        set_seed,
    };
    "OpenTTDRailMapServices" ["probe"] => RailMapServices {
        ground,
        set_signal_state,
        invalid_rail_type,
        set_rail_type,
        set_track_bits,
        set_present_signals,
        set_signal_states,
        set_has_signals,
        set_signal_type,
        signal_variant,
        set_signal_variant,
        cycle_signal_side,
        rail_reservation,
        set_track_reservation,
        depot_reserved,
        set_depot_exit,
        make_rail_normal,
        make_rail_depot,
    };
    "OpenTTDCommandServices" ["probe"] => crate::services::CommandServices {
        command_flags,
        command_name,
        command_type,
        command_valid,
        finance,
        infrastructure_dirty,
        landscape_commands,
        company,
        shared,
        cost,
        rail_map,
        signals,
        shift_pressed,
        error_message,
        estimate,
    };
    "OpenTTDCommandCostServices" ["probe"] => crate::services::CommandCostServices {
        construct,
        destroy,
        zero,
        error,
        expense_money,
        error_extra,
        error_param,
        add,
        move_cost => move,
        amount,
        success,
        error_message,
        money,
        expense,
        make_error,
        encode_owned_by,
        error_owner,
        set_encoded_message,
    };
    "OpenTTDClearSquareServices" ["probe"] => ClearSquareServices {


        generating_world,
    };
    "OpenTTDSharedServices" ["probe"] => crate::services::Services {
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
        rail_type_max_speed,
        rail_type_powered_railtypes,
        command_post,
        movement,
        set_tile_owner,
        autoslope,
        bay_stop_direction,
        bridge_speed,
        build_on_slopes,
        cargo_name,
        clear_square_services,
        company_human,
        company_infrastructure,
        company_valid,
        context,
        cost_animation,
        current_company,
        depot_index,
        disaster_sound,
        drive_through_axis,
        forbid_90_deg,
        house_spec_get,
        industry_gfx,
        is_bay_stop,
        is_drive_through_stop,
        local_company,
        set_local_company_id,
        map,
        settings,
        map_max_x,
        map_max_y,
        mark_dirty,
        mark_dirty_height,
        next_company,
        no_jetcrash,
        plane_crashes,
        plane_speed,
        random,
        road_bits,
        crossing_reserved,
        set_crossing_reserved,
        may_have_road,
        set_road_bits,
        set_road_type,
        set_road_owner,
        set_road_directions,
        road_powered,
        type_availability,
        pbs_services,
        service_at_helipad,
        clear_bridge_middle,
        set_tropic_zone,
        snow_line_support,
        station_index,
        station_had_vehicle_of_type,
        station_add_vehicle_of_type,
        station_had_vehicle_of_type_field,
        station_xy,
        base_station,
        base_station_xy,
        station_facilities,
        waypoint_is_single_tile,
        road_commands,
        kdtree_partition,
        station_commands,
        station_catchment,
        station_serve_neutral,
        station_type,

        town_next_id,
        town_by_id,
        town_owner_by_id,
        utf8_length,
        vehicle_next,
        tile_max_z,
        tile_owner,
        tile_slope,
        tile_type,
        tile_valid,
        tile_z,
        town_index,
        town_owner,
        train_trackdir,
        tropic_zone,
        update_level_crossing,
        recession,
        tick_counter,
        town_count,
        apply_foundation,
        clear_ground,
        make_shore,
        make_snow,
        play_sound,
        play_tile_sound,
        set_fence,
        tree_ground,
        water_services,
        for_each_station,
        road_stops,
        nearby_tile,
        nearby_tile_information,
        get_error_message_from_location_callback_result,
        network_client_info,
        screen_dirty,
        string_data,
        terrain_type,
        badge_set_grf_file,
        badge_set_local_id,
        badge_set_name,
        badge_set_sprite_group,
        copyable_badges,
        get_badge,
        grf_file_badge_list,
        grf_file_badge_list_size,
        grf_file_badge_map_find,
        grf_file_version,
        grf_file_cargo_list,
        grf_file_cargo_list_assign,
        grf_file_cargo_list_is_fallback,
        grf_file_cargo_list_resize,
        grf_file_cargo_map_fill,
        grf_file_set_cargo_list,
        grf_file_set_cargo_list_is_fallback,
        grf_file_set_cargo_map,
        add_string_for_mapping,
        grf_file_railtype_list,
        grf_file_railtype_map,
        grf_file_roadtype_list,
        grf_file_roadtype_map,
        grf_file_tramtype_list,
        grf_file_tramtype_map,
        grf_price_shift,
        grf_cargo_map,
        grf_boolean_callback,
        error_unknown_callback_result,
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
        grf_file_grf_features_set,
        grf_file_housespec_clear,
        grf_file_housespec_get,
        grf_file_housespec_make_unique,
        grf_file_housespec_resize,
        grf_file_housespec_shrink_to_fit,
        grf_file_housespec_size,
        grf_file_id,
        grf_file_name,
        grf_file_param_resize,
        grf_file_param_size,
        grf_file_set_grf_version,
        grf_file_set_grfid,
        grf_file_set_param,
        grf_file_set_traininfo_vehicle_pitch,
        grf_file_set_traininfo_vehicle_width,
        grf_file_traininfo_vehicle_pitch,
        grf_file_traininfo_vehicle_width,
        grf_file_objectspec_get,
        grf_file_objectspec_size,
        grf_file_roadstops_get,
        grf_file_roadstops_make_unique,
        grf_file_roadstops_resize,
        grf_file_roadstops_size,
        grf_file_stations_get,
        grf_file_stations_make_unique,
        grf_file_stations_resize,
        grf_file_stations_size,
        grf_parameter,
        newgrf_specs,
        get_badge_variable_result,
        get_company_info,
        yapf_rail_dump_state,
        bad_variant_access,
        not_reached,
        fatal_error,
        water_feature,
        water_feature_set_grffile,
        water_feature_set_group,
    };
    "OpenTTDByteSpan" ["industry"] => ByteSpan {
        data,
        size,
    };
    "LandscapeType" ["maintenance"] => LandscapeType {
    };
}

#[cfg(test)]
extern "C" fn unexpected_station_visits(_: u16) -> u8 {
    unreachable!()
}
#[cfg(test)]
extern "C" fn unexpected_station_field_address(_: *mut crate::station::Station) -> *mut u8 {
    unreachable!()
}
#[cfg(test)]
extern "C" fn unexpected_waypoint(_: u16) -> bool {
    unreachable!()
}
#[cfg(test)]
extern "C" fn unexpected_station_visit(_: u16, _: u8) {
    unreachable!()
}
#[cfg(test)]
extern "C" fn unexpected_station_field(_: u16) -> u32 {
    unreachable!()
}
#[cfg(test)]
extern "C" fn unexpected_base_station(_: u16) -> *mut crate::station::BaseStation {
    unreachable!()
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
    extern "C" fn unused_house_spec_get(_: u16) -> *const crate::house::HouseSpec {
        unreachable!("unexpected Services::house_spec_get")
    }
    extern "C" fn unused_industry_gfx(_: u32) -> u16 {
        unreachable!()
    }
    unsafe extern "C" fn unused_snow_line_destroy(_: *mut crate::snow_line::SnowLine) {
        unreachable!()
    }
    extern "C" fn unexpected_parameter(_: *const c_void, _: u32) -> u32 {
        unreachable!()
    }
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
    extern "C" fn train_safe(_: *const Services) -> *const crate::pbs::PbsServices {
        std::process::abort()
    }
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
    extern "C" fn clear_ground(_: u32) -> ClearGroundType {
        ClearGroundType(0)
    }
    extern "C" fn tree_ground(_: u32) -> TreeGround {
        TreeGround(0)
    }
    extern "C" fn make_snow(_: u32, _: u32) {}
    extern "C" fn play_sound(_: u32, _: u16) {}
    extern "C" fn set_fence(_: u32, _: DiagDirection, _: u32) {}
    extern "C" fn apply_foundation(_: Foundation, slope: Slope) -> FoundationSlope {
        FoundationSlope { z: 0, slope }
    }
    extern "C" fn set_reserved(_: u32, _: bool) {}
    extern "C" fn set_three(_: u32, _: u8, _: u8) {}
    extern "C" fn two_types(_: u8, _: u8) -> bool {
        false
    }
    extern "C" fn unexpected_path() {
        std::process::abort()
    }
    extern "C" fn unexpected_dump(_: *const u32, _: u32) {
        std::process::abort()
    }
    extern "C" fn unexpected_fatal(_: *const u8, _: usize) {
        std::process::abort()
    }
    extern "C" fn unexpected_string_data(_: *const c_void, _: *mut usize) -> *const u8 {
        std::process::abort()
    }
    extern "C" fn unexpected_client_info(_: u32) -> *mut c_void {
        std::process::abort()
    }
    extern "C" fn unexpected_nearby(_: u8, _: u32) -> u32 {
        std::process::abort()
    }
    extern "C" fn unexpected_information(_: u32, _: bool) -> u32 {
        std::process::abort()
    }
    extern "C" fn unexpected_terrain(_: u32) -> u32 {
        std::process::abort()
    }
    extern "C" fn unexpected_version(_: *const c_void) -> u8 {
        std::process::abort()
    }
    extern "C" fn unexpected_pitch(_: *const c_void) -> i32 {
        std::process::abort()
    }
    extern "C" fn unexpected_width(_: *const c_void) -> u32 {
        std::process::abort()
    }
    extern "C" fn unexpected_spec_get<T>(_: *const crate::newgrf::GRFFile, _: usize) -> *mut T {
        std::process::abort()
    }
    extern "C" fn unexpected_spec_make_unique<T>(
        _: *mut crate::newgrf::GRFFile,
        _: usize,
    ) -> *mut T {
        std::process::abort()
    }
    extern "C" fn unexpected_spec_copy<T>(
        _: *mut crate::newgrf::GRFFile,
        _: usize,
        _: *const T,
    ) -> *mut T {
        std::process::abort()
    }
    extern "C" fn unexpected_spec_clear(_: *mut crate::newgrf::GRFFile) {
        std::process::abort()
    }
    extern "C" fn unexpected_spec_resize(_: *mut crate::newgrf::GRFFile, _: usize) {
        std::process::abort()
    }
    extern "C" fn unexpected_spec_size(_: *const crate::newgrf::GRFFile) -> usize {
        std::process::abort()
    }
    extern "C" fn unexpected_location_error(
        _: *mut CommandCost,
        _: u16,
        _: *const i32,
        _: usize,
        _: *const crate::newgrf::GRFFile,
        _: crate::strings_type::StringID,
    ) {
        std::process::abort()
    }
    extern "C" fn unexpected_price_shift(_: *const c_void, _: u32) -> i32 {
        std::process::abort()
    }
    extern "C" fn unexpected_cargo_map(_: *const c_void, _: u8) -> u8 {
        std::process::abort()
    }
    extern "C" fn unexpected_cargo_list(_: *const c_void) -> crate::cargo_registry::Labels {
        std::process::abort()
    }
    extern "C" fn unexpected_cargo_list_assign(_: *mut c_void, _: crate::cargo_registry::Labels) {
        std::process::abort()
    }
    extern "C" fn unexpected_cargo_list_is_fallback(_: *const c_void) -> bool {
        std::process::abort()
    }
    extern "C" fn unexpected_cargo_list_resize(_: *mut c_void, _: usize, _: u32) {
        std::process::abort()
    }
    extern "C" fn unexpected_cargo_map_fill(_: *mut c_void, _: u8) {
        std::process::abort()
    }
    extern "C" fn unexpected_set_cargo_list(_: *mut c_void, _: u32, _: u32) {
        std::process::abort()
    }
    extern "C" fn unexpected_set_cargo_list_is_fallback(_: *mut c_void, _: bool) {
        std::process::abort()
    }
    extern "C" fn unexpected_set_cargo_map(_: *mut c_void, _: u8, _: u8) {
        std::process::abort()
    }
    extern "C" fn unexpected_railtype_list(
        _: *const c_void,
    ) -> crate::type_registry::RailTypeLabels {
        std::process::abort()
    }
    extern "C" fn unexpected_roadtype_list(
        _: *const c_void,
    ) -> crate::type_registry::RoadTypeLabels {
        std::process::abort()
    }
    extern "C" fn unexpected_railtype_map(_: *mut c_void) -> crate::type_registry::RailTypeMap {
        std::process::abort()
    }
    extern "C" fn unexpected_roadtype_map(_: *mut c_void) -> crate::type_registry::RoadTypeMap {
        std::process::abort()
    }
    extern "C" fn unexpected_add_string_for_mapping(
        _: crate::newgrf_text_type::GRFStringID,
        _: *mut crate::strings_type::StringID,
    ) {
        std::process::abort()
    }
    extern "C" fn unexpected_boolean(_: *const c_void, _: u16, _: u16) -> bool {
        std::process::abort()
    }
    extern "C" fn unexpected_unknown_callback_result(
        _: u32,
        _: crate::newgrf_callbacks::CallbackID,
        _: u16,
    ) {
        std::process::abort()
    }
    extern "C" fn unexpected_badges(_: *const c_void, _: *const u32, _: usize, _: u32) -> u32 {
        std::process::abort()
    }
    extern "C" fn unexpected_file_at(_: usize) -> *mut c_void {
        std::process::abort()
    }
    extern "C" fn unexpected_file_id(_: *const c_void) -> u32 {
        std::process::abort()
    }
    extern "C" fn unexpected_file_name(_: *const c_void) -> ByteSpan {
        std::process::abort()
    }
    extern "C" fn unexpected_company_info(_: u8, _: *const crate::livery::Livery) -> u32 {
        std::process::abort()
    }
    extern "C" fn unexpected_badge_list(_: *const crate::newgrf::GRFFile, _: usize) -> u32 {
        std::process::abort()
    }
    extern "C" fn unexpected_badge_list_size(_: *const crate::newgrf::GRFFile) -> usize {
        std::process::abort()
    }
    extern "C" fn unexpected_rail_type_info<R>(_: *const crate::rail::RailTypeInfo) -> R {
        std::process::abort()
    }
    extern "C" fn unexpected_rail_type(_: RailType) -> *const crate::rail::RailTypeInfo {
        std::process::abort()
    }
    extern "C" fn unexpected_post() -> &'static crate::command_post::Services {
        std::process::abort()
    }
    extern "C" fn unexpected_badge_set_name(_: *mut crate::newgrf_badge::Badge, _: u32) {
        std::process::abort()
    }
    extern "C" fn unexpected_get_badge(_: u32) -> *mut crate::newgrf_badge::Badge {
        std::process::abort()
    }
    extern "C" fn unexpected_badge_map_find(
        _: *const crate::newgrf::GRFFile,
        _: u16,
        _: *mut u32,
    ) -> bool {
        std::process::abort()
    }
    extern "C" fn unexpected_grf_features_set(_: *mut crate::newgrf::GRFFile, _: u8) {
        std::process::abort()
    }
    extern "C" fn unexpected_copyable(
        _: crate::newgrf_specs::BadgeSpan,
        _: crate::newgrf_specs::BadgeSpan,
        _: u8,
        _: *mut u32,
    ) -> usize {
        std::process::abort()
    }
    Services {
        badge_set_grf_file: crate::test_tables::unreachable2,
        badge_set_local_id: crate::test_tables::unreachable2,
        badge_set_name: unexpected_badge_set_name,
        badge_set_sprite_group: crate::test_tables::unreachable3,
        copyable_badges: unexpected_copyable,
        get_badge: unexpected_get_badge,
        grf_file_badge_map_find: unexpected_badge_map_find,
        grf_file_grf_features_set: unexpected_grf_features_set,
        rail_type_acceleration_type: unexpected_rail_type_info,
        rail_type_badges: unexpected_rail_type_info,
        rail_type_compatible_railtypes: unexpected_rail_type_info,
        rail_type_cost_multiplier: unexpected_rail_type_info,
        rail_type_curve_speed: unexpected_rail_type_info,
        rail_type_flags: unexpected_rail_type_info,
        rail_type_info: unexpected_rail_type,
        rail_type_introduces_railtypes: unexpected_rail_type_info,
        rail_type_introduction_date: unexpected_rail_type_info,
        rail_type_introduction_required_railtypes: unexpected_rail_type_info,
        rail_type_label: unexpected_rail_type_info,
        rail_type_max_speed: unexpected_rail_type_info,
        rail_type_powered_railtypes: unexpected_rail_type_info,
        command_post: unexpected_post,
        grf_file_badge_list: unexpected_badge_list,
        grf_file_badge_list_size: unexpected_badge_list_size,
        grf_file_version: unexpected_version,
        grf_file_cargo_list: unexpected_cargo_list,
        grf_file_cargo_list_assign: unexpected_cargo_list_assign,
        grf_file_cargo_list_is_fallback: unexpected_cargo_list_is_fallback,
        grf_file_cargo_list_resize: unexpected_cargo_list_resize,
        grf_file_cargo_map_fill: unexpected_cargo_map_fill,
        grf_file_set_cargo_list: unexpected_set_cargo_list,
        grf_file_set_cargo_list_is_fallback: unexpected_set_cargo_list_is_fallback,
        grf_file_set_cargo_map: unexpected_set_cargo_map,
        add_string_for_mapping: unexpected_add_string_for_mapping,
        grf_file_railtype_list: unexpected_railtype_list,
        grf_file_railtype_map: unexpected_railtype_map,
        grf_file_roadtype_list: unexpected_roadtype_list,
        grf_file_roadtype_map: unexpected_roadtype_map,
        grf_file_tramtype_list: unexpected_roadtype_list,
        grf_file_tramtype_map: unexpected_roadtype_map,
        grf_price_shift: unexpected_price_shift,
        grf_cargo_map: unexpected_cargo_map,
        grf_boolean_callback: unexpected_boolean,
        error_unknown_callback_result: unexpected_unknown_callback_result,
        grf_file_airportspec_clear: unexpected_spec_clear,
        grf_file_airportspec_get: unexpected_spec_get,
        grf_file_airportspec_make_unique: unexpected_spec_copy,
        grf_file_airportspec_resize: unexpected_spec_resize,
        grf_file_airportspec_shrink_to_fit: unexpected_spec_clear,
        grf_file_airportspec_size: unexpected_spec_size,
        grf_file_airtspec_clear: unexpected_spec_clear,
        grf_file_airtspec_get: unexpected_spec_get,
        grf_file_airtspec_make_unique: unexpected_spec_copy,
        grf_file_airtspec_resize: unexpected_spec_resize,
        grf_file_airtspec_shrink_to_fit: unexpected_spec_clear,
        grf_file_airtspec_size: unexpected_spec_size,
        grf_file_at_or_null: unexpected_file_at,
        grf_file_housespec_clear: unexpected_spec_clear,
        grf_file_housespec_get: unexpected_spec_get,
        grf_file_housespec_make_unique: unexpected_spec_copy,
        grf_file_housespec_resize: unexpected_spec_resize,
        grf_file_housespec_shrink_to_fit: unexpected_spec_clear,
        grf_file_housespec_size: unexpected_spec_size,
        grf_file_id: unexpected_file_id,
        grf_file_name: unexpected_file_name,
        grf_file_param_resize: crate::test_tables::unreachable2,
        grf_file_param_size: crate::test_tables::unreachable1,
        grf_file_set_grf_version: crate::test_tables::unreachable2,
        grf_file_set_grfid: crate::test_tables::unreachable2,
        grf_file_set_param: crate::test_tables::unreachable3,
        grf_file_set_traininfo_vehicle_pitch: crate::test_tables::unreachable2,
        grf_file_set_traininfo_vehicle_width: crate::test_tables::unreachable2,
        grf_file_traininfo_vehicle_pitch: unexpected_pitch,
        grf_file_traininfo_vehicle_width: unexpected_width,
        grf_file_objectspec_get: crate::test_tables::unreachable2,
        grf_file_objectspec_size: crate::test_tables::unreachable1,
        grf_file_roadstops_get: unexpected_spec_get,
        grf_file_roadstops_make_unique: unexpected_spec_make_unique,
        grf_file_roadstops_resize: unexpected_spec_resize,
        grf_file_roadstops_size: unexpected_spec_size,
        grf_file_stations_get: unexpected_spec_get,
        grf_file_stations_make_unique: unexpected_spec_make_unique,
        grf_file_stations_resize: unexpected_spec_resize,
        grf_file_stations_size: unexpected_spec_size,
        grf_parameter: unexpected_parameter,
        newgrf_specs: std::ptr::null(),
        get_badge_variable_result: unexpected_badges,
        get_company_info: unexpected_company_info,
        nearby_tile: unexpected_nearby,
        nearby_tile_information: unexpected_information,
        get_error_message_from_location_callback_result: unexpected_location_error,
        network_client_info: unexpected_client_info,
        screen_dirty: unexpected_path,
        string_data: unexpected_string_data,
        terrain_type: unexpected_terrain,
        yapf_rail_dump_state: unexpected_dump,
        bad_variant_access: unexpected_path,
        not_reached: unexpected_path,
        fatal_error: unexpected_fatal,
        water_feature: crate::test_tables::unreachable1,
        water_feature_set_grffile: crate::test_tables::unreachable2,
        water_feature_set_group: crate::test_tables::unreachable2,
        movement: std::ptr::null(),
        set_tile_owner: zone,
        autoslope: flag0,
        bay_stop_direction: byte,
        bridge_speed: short,
        build_on_slopes: flag0,
        cargo_name: unused_cargo_name,
        clear_square_services: ClearSquareServices {
            generating_world: flag0,
        },
        company_human: unused_company_valid,
        company_infrastructure: unused_company_infrastructure,
        company_valid: unused_company_valid,
        context,
        cost_animation: fixture_cost_animation,
        current_company: unused_current_company,
        depot_index: short,
        disaster_sound: flag0,
        drive_through_axis: byte,
        forbid_90_deg: flag0,
        house_spec_get: unused_house_spec_get,
        industry_gfx: unused_industry_gfx,
        is_bay_stop: flag,
        is_drive_through_stop: flag,
        local_company: unused_current_company,
        set_local_company_id: unused_set_local_company_id,
        map: crate::map_func::fixture::statics(),
        // Only the snow line's fallback height, zero as the support table's was.
        settings: &FIXTURE_SETTINGS,
        map_max_x: word0,
        map_max_y: word0,
        mark_dirty: tile,
        mark_dirty_height: tile_offset,
        next_company: unused_next_company,
        no_jetcrash: flag0,
        plane_crashes: zero_byte,
        plane_speed: zero_byte,
        random,
        road_bits: bits,
        crossing_reserved: flag,
        set_crossing_reserved: set_reserved,
        may_have_road: flag,
        set_road_bits: set_three,
        set_road_type: set_three,
        set_road_owner: set_three,
        set_road_directions: zone,
        road_powered: two_types,
        type_availability: fixture_type_availability,
        pbs_services: train_safe,
        service_at_helipad: flag0,
        clear_bridge_middle: tile,
        set_tropic_zone: zone,
        snow_line_support: crate::snow_line::Support {
            destroy: unused_snow_line_destroy,
        },
        station_index: short,
        station_had_vehicle_of_type: unexpected_station_visits,
        station_add_vehicle_of_type: unexpected_station_visit,
        station_had_vehicle_of_type_field: unexpected_station_field_address,
        station_xy: unexpected_station_field,
        base_station: unexpected_base_station,
        base_station_xy: unexpected_station_field,
        station_facilities: unexpected_station_visits,
        waypoint_is_single_tile: unexpected_waypoint,
        road_commands: fixture_road_commands,
        kdtree_partition: fixture_kdtree_partition,
        station_commands: fixture_station_commands,
        station_catchment: fixture_station_catchment,
        station_serve_neutral: flag0,
        station_type: fixture_station_type,

        town_next_id: word,
        town_by_id: fixture_town_by_id,
        town_owner_by_id: unused_town_owner_by_id,
        utf8_length: unused_utf8_length,
        vehicle_next: unused_vehicle_next,
        tile_max_z: height,
        tile_owner: byte,
        tile_slope: byte,
        tile_type: byte,
        tile_valid: flag,
        tile_z: height,
        town_index: index,
        town_owner: unused_town_owner,
        train_trackdir: fixture_train_trackdir,
        tropic_zone: byte,
        update_level_crossing: fixture_crossing_update,
        recession: flag0,
        tick_counter: tick0,
        town_count: count0,
        apply_foundation,
        clear_ground,
        make_shore: tile,
        make_snow,
        play_sound,
        play_tile_sound: crate::test_tables::unreachable3,
        set_fence,
        tree_ground,
        water_services: fixture_water_services,
        for_each_station: fixture_stations,
        road_stops: fixture_road_stops,
    }
}
#[cfg(test)]
extern "C" fn fixture_crossing_update(_: u32, _: bool) {}
#[cfg(test)]
extern "C" fn fixture_train_trackdir(_: *const Train) -> Trackdir {
    Trackdir(0)
}

#[cfg(test)]
pub(crate) extern "C" fn unused_set_local_company_id(_: u8) {
    unreachable!("the fixture does not write the local company");
}
#[cfg(test)]
pub(crate) extern "C" fn unused_company_valid(_: u8) -> bool {
    false
}
#[cfg(test)]
pub(crate) extern "C" fn unused_next_company(_: u8) -> u8 {
    u8::MAX
}

#[cfg(test)]
pub(crate) extern "C" fn unused_town_owner(_: *const TownHandle) -> *mut crate::town::State {
    std::ptr::null_mut()
}

#[cfg(test)]
pub(crate) extern "C" fn unused_cargo_name(_: u8) -> u32 {
    u32::MAX
}

#[cfg(test)]
pub(crate) extern "C" fn unused_current_company() -> u8 {
    u8::MAX
}

#[cfg(test)]
mod tests {
    use crate::random_func::chance16_i;
    #[test]
    fn chance_retains_low_word_rounding_and_u32_wrap() {
        assert!(chance16_i(1, 200, 0));
        assert!(chance16_i(1, 200, 327));
        assert!(!chance16_i(1, 200, 328));
        assert!(!chance16_i(1, 200, 65535));
        assert!(chance16_i(1, 200, 0xffff_0000));
        // 0xffff_ffff + 0x7fff_ffff wraps to 0x7fff_fffe, so the quotient is 32767.
        assert!(chance16_i(32768, u32::MAX, 1));
        assert!(!chance16_i(32767, u32::MAX, 1));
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
    /// Save both streams without a draw.
    pub save: unsafe extern "C" fn() -> RandomSeeds,
    /// Restore both streams without a draw.
    pub restore: unsafe extern "C" fn(RandomSeeds),
    /// Original `SetRandomSeed` operation.
    pub set_seed: unsafe extern "C" fn(u32),
}

/// Native `Axis` with its unchanged uint8 representation.
pub use crate::direction_type::Axis;
/// Canonical shared rail/signal map operations; pointers remain immutable for the call.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RailMapServices {
    /// Canonical track bits and terrain leaves, shared with water and tile loops.
    pub ground: *const crate::ground::RailServices,
    /// Native `set_signal_state` map operation at the original observation point.
    pub set_signal_state: extern "C" fn(u32, u8, u8) -> (),
    /// Native `INVALID_RAILTYPE`.
    pub invalid_rail_type: extern "C" fn() -> RailType,
    /// Native `SetRailType`.
    pub set_rail_type: extern "C" fn(u32, u8),
    /// Native `SetTrackBits`.
    pub set_track_bits: extern "C" fn(u32, u8),
    /// Native `SetPresentSignals`.
    pub set_present_signals: extern "C" fn(u32, u8),
    /// Native `SetSignalStates`.
    pub set_signal_states: extern "C" fn(u32, u8),
    /// Native `SetHasSignals`.
    pub set_has_signals: extern "C" fn(u32, bool),
    /// Native `SetSignalType`.
    pub set_signal_type: extern "C" fn(u32, u8, u8),
    /// Native `GetSignalVariant`.
    pub signal_variant: extern "C" fn(u32, u8) -> SignalVariant,
    /// Native `SetSignalVariant`.
    pub set_signal_variant: extern "C" fn(u32, u8, u8),
    /// Native `CycleSignalSide`.
    pub cycle_signal_side: extern "C" fn(u32, u8),
    /// Native `GetRailReservationTrackBits`.
    pub rail_reservation: extern "C" fn(u32) -> TrackBits,
    /// Native `SetTrackReservation`.
    pub set_track_reservation: extern "C" fn(u32, u8),
    /// Native `HasDepotReservation`.
    pub depot_reserved: extern "C" fn(u32) -> bool,
    /// Native `SetRailDepotExitDirection`.
    pub set_depot_exit: extern "C" fn(u32, u8),
    /// Native `MakeRailNormal(tile, owner, bits, railtype)`.
    pub make_rail_normal: extern "C" fn(u32, u8, u8, u8),
    /// Native `MakeRailDepot(tile, owner, depot, dir, railtype)`.
    pub make_rail_depot: extern "C" fn(u32, u8, u16, u8, u8),
}

/// A live native `CommandCost` borrowed for the synchronous entry.
#[derive(Clone, Copy)]
pub(crate) struct Cost<'a>(
    pub(crate) *mut CommandCost,
    pub(crate) &'a CommandCostServices,
);
impl Cost<'_> {
    pub(crate) fn zero(self) {
        (self.1.zero)(self.0);
    }
    pub(crate) fn error(self, message: u32) {
        (self.1.error)(self.0, message);
    }
    /// `CommandCost(msg, extra_msg)`: an error with an extra message.
    pub(crate) fn error_extra(
        self,
        msg: crate::strings_type::StringID,
        extra_msg: crate::strings_type::StringID,
    ) {
        (self.1.error_extra)(self.0, msg.0, extra_msg.0);
    }
    pub(crate) fn set(self, money: i64) {
        (self.1.expense_money)(self.0, crate::economy_type::EXPENSES_CONSTRUCTION, money);
    }
    /// `CommandCost(expense, money)`.
    pub(crate) fn expense_money(self, expense: crate::economy_type::ExpensesType, money: i64) {
        (self.1.expense_money)(self.0, expense.0, money);
    }
    pub(crate) fn add_money(self, money: i64) {
        (self.1.amount)(self.0, money);
    }
    /// `AddCost(CommandCost &&)`.
    pub(crate) fn add(self, other: Self) {
        (self.1.add)(self.0, other.0);
    }
    pub(crate) fn take(self, other: Self) {
        (self.1.move_cost)(self.0, other.0);
    }
    pub(crate) fn make_error(self, message: u32) {
        unsafe { (self.1.make_error)(self.0, message) };
    }
    pub(crate) fn ok(self) -> bool {
        (self.1.success)(self.0)
    }
    pub(crate) fn message(self) -> u32 {
        (self.1.error_message)(self.0)
    }
    pub(crate) fn money(self) -> i64 {
        (self.1.money)(self.0)
    }
}
/// Command checks that write their result into a `Cost`, whose native slot is live for
/// the synchronous entry; the checks take plain tile, owner and track values.
impl Cost<'_> {
    /// `CheckTileOwnership`.
    pub(crate) fn tile_ownership(self, command: &CommandServices, tile: u32) {
        // SAFETY: The impl contract above.
        crate::company::check_tile_ownership(
            unsafe { &*(command.company)() },
            self,
            crate::tile_type::TileIndex(tile),
        );
    }
    /// `CheckOwnership`.
    pub(crate) fn ownership(self, command: &CommandServices, owner: u8, tile: u32) {
        // SAFETY: The impl contract above.
        crate::company::check_ownership(
            unsafe { &*(command.company)() },
            self,
            crate::company_type::CompanyID(owner),
            crate::tile_type::TileIndex(tile),
        );
    }
    /// `EnsureNoVehicleOnGround`.
    pub(crate) fn no_vehicle(self, command: &CommandServices, tile: u32) {
        command.no_vehicle_raw(self.0, tile);
    }
}

#[cfg(test)]
extern "C" fn fixture_road_stops() -> *const crate::road_stop::RoadStopServices {
    panic!("unused road stop table")
}
#[cfg(test)]
extern "C" fn fixture_station_type(_: u32) -> StationType {
    panic!("unused station type")
}

#[cfg(test)]
extern "C" fn unused_town_owner_by_id(_: u32) -> *mut crate::town::State {
    panic!("unused town lookup");
}
#[cfg(test)]
extern "C" fn unused_utf8_length(_: *const u8, _: usize) -> usize {
    panic!("unused text length");
}
#[cfg(test)]
extern "C" fn unused_vehicle_next(_: u32) -> Option<crate::vehicle::VehicleRef> {
    panic!("unused vehicle iteration");
}

#[cfg(test)]
extern "C" fn fixture_stations(_: *mut c_void, _: StationVisitor) {}
#[cfg(test)]
extern "C" fn fixture_water_services() -> *const crate::water::WaterServices {
    panic!("unexpected water service access");
}

#[cfg(test)]
extern "C" fn fixture_station_commands() -> *const crate::station_cmd::CommandServicesTable {
    panic!("unused station command table");
}
#[cfg(test)]
extern "C" fn fixture_station_catchment() -> *const crate::station::CatchmentServices {
    panic!("unused station catchment table");
}

#[cfg(test)]
#[cfg(test)]
extern "C" fn fixture_road_commands() -> *const crate::road_cmd::RoadCommandServices {
    panic!("unused road commands")
}

#[cfg(test)]
extern "C" fn fixture_type_availability() -> *const crate::type_availability::Services {
    std::process::abort()
}

#[cfg(test)]
extern "C" fn fixture_town_by_id(_: u32) -> *mut TownHandle {
    panic!("unused town shell")
}

#[cfg(test)]
extern "C" fn fixture_kdtree_partition(_: *mut crate::kdtree::SplitKey<u16>, _: usize) -> usize {
    unreachable!()
}

#[cfg(test)]
extern "C" fn fixture_cost_animation(_: i32, _: i32, _: i32, _: i64) {
    panic!("unused cost animation")
}

/// Fixture leaf for entries that do not observe company infrastructure.
#[cfg(test)]
pub(crate) extern "C" fn unused_company_infrastructure(
    _: u8,
) -> *mut crate::company_base::CompanyInfrastructure {
    panic!("unexpected company infrastructure access")
}
