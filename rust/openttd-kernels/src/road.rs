/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `roadveh_cmd.cpp`: handling of road vehicles, with the `RoadVehicle` members of
//! `roadveh.h` whose state Rust owns.
//! It also holds the ports of `road.h` and `road.cpp`: the road type information handle, the
//! road costs and `CleanUpRoadBits`, with `availability`.
//!
//! Each entry receives a live vehicle record and the road state it holds. Both stay
//! live and serialized by the game-state mutex for the synchronous call. Every field is
//! read and written in place at the original's observation point, and no owner borrow spans
//! a service that can reenter or mutate it.
#![allow(
    unsafe_code,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::verbose_bit_mask,
    clippy::items_after_statements,
    clippy::collapsible_if,
    clippy::if_not_else
)]

use crate::base_station_base::{self, BaseStation, Station};
use crate::cargo_type::CargoType;
use crate::command::PostedCommand;
use crate::command_type::DoCommandFlags;
use crate::company_func::{current_company, set_current_company};
use crate::company_type::Owner;
use crate::direction_func::is_diagonal_direction;
use crate::direction_func::{
    change_dir, diag_dir_to_axis, diag_dir_to_dir, dir_difference, dir_to_diag_dir,
    reverse_diag_dir, reverse_dir,
};
use crate::direction_type::{Axis, DiagDirection, DirDiff, Direction};
use crate::economy_type::Price;
use crate::endian_buffer::command_args;
use crate::engine_gui::{EnginePicture, EngineSpriteSize};
use crate::engine_type::EngineID;
use crate::flatset_type;
use crate::framerate_type::{PerformanceAccumulator, PerformanceElement};
use crate::geometry_type::Point;
use crate::gfx_type::{CursorID, PixelColour, SpriteID};
use crate::ground_vehicle::GroundVehicleFlags;
use crate::industrytype::NativeVec;
use crate::map_func::{Map, World};
use crate::math::is_inside_mm;
use crate::movement::CachedTable;
use crate::newgrf::GRFFile;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_commons::TileContext;
use crate::newgrf_engine::ROADVEHINFO_DEFAULT_VEHICLE_WIDTH;
use crate::newgrf_properties::PropertyID;
use crate::newgrf_roadtype::get_custom_road_sprite;
use crate::newgrf_sound::VehicleSoundEvent;
use crate::newgrf_sound::play_vehicle_sound;
use crate::newgrf_specs::BadgeSpan;
use crate::newgrf_spritegroup::SpriteGroup;
use crate::newgrf_vehicle::{get_custom_vehicle_icon, get_custom_vehicle_sprite};
use crate::news_func::{add_tile_news_item, add_vehicle_news_item};
use crate::news_type::NewsType;
use crate::order_type::{
    DestinationID, OrderDepotActionFlags, OrderDepotTypeFlag, OrderDepotTypeFlags,
    OrderNonStopFlag, OrderNonStopFlags, OrderType,
};
use crate::pathfinder_type::FindDepotData;
use crate::random_func;
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::road_type::{RoadBits, RoadTramType, RoadType, RoadTypeLabel, RoadTypes};
use crate::roadveh::{
    RDE_NEXT_TILE, RDE_TURNED, RV_OVERTAKE_TIMEOUT, RVC_DEFAULT_START_FRAME, RVC_DEPOT_START_FRAME,
    RVC_DRIVE_THROUGH_STOP_FRAME, RVC_START_FRAME_AFTER_LONG_TRAM, RVC_TURN_AROUND_START_FRAME,
    RVC_TURN_AROUND_START_FRAME_SHORT_TRAM, RoadVehicleStates,
};
use crate::script_event_types::{CrashReason, ScriptEvent};
use crate::services::{Cost, Services};
use crate::services_assert::native_assert;
use crate::settings_type::{settings_client, settings_game};
use crate::slope_type::Slope;
use crate::sound::snd_play_vehicle_fx;
use crate::sound_type::{SoundFx, SoundID};
use crate::sprite::SpriteBounds;
use crate::station_type::RoadStopType;
use crate::station_type::{
    StationAnimationTrigger, StationHadVehicleOfType, StationID, StationRandomTrigger,
};
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_NEWS_FIRST_BUS_ARRIVAL, STR_NEWS_FIRST_CARGO_TRAM_ARRIVAL,
    STR_NEWS_FIRST_PASSENGER_TRAM_ARRIVAL, STR_NEWS_FIRST_TRUCK_ARRIVAL,
    STR_NEWS_ROAD_VEHICLE_CRASH, STR_NEWS_ROAD_VEHICLE_CRASH_DRIVER,
};
use crate::tile_cmd::{VehicleEnterTileState, VehicleEnterTileStates};
use crate::tile_type::{TILE_SIZE, TileIndex, TileType};
use crate::timer_game_calendar::CalendarDate;
use crate::track_func::{
    diag_dir_to_diag_trackdir, diagdir_reaches_trackdirs, is_reversing_road_trackdir,
    is_straight_road_trackdir, track_status_to_red_signals, track_status_to_trackdir_bits,
    trackdir_bits_to_track_bits,
};
use crate::track_type::{TrackBits, TrackStatus, Trackdir, TrackdirBits};
use crate::transport_type::TransportType;
use crate::type_registry::roadtypes;
use crate::vehicle::maintenance;
use crate::vehicle::viewport::{update_place_on_viewport, update_viewport};
use crate::vehicle::{GroundServices, VehicleRef, VehicleServices};
use crate::vehicle_base::ClosestDepot;
use crate::vehicle_base::VehicleSpriteSeq;
use crate::vehicle_base::{VehState, VehStates};
use crate::vehicle_func::{CustomVehicleSpriteNum, is_custom_vehicle_sprite_num};
use crate::vehicle_type::EngineImageType;
use crate::vehicle_type::{AccelerationModel, VEHICLE_LENGTH, VehicleID, VehicleType};
use crate::zoom_func::scale_sprite_trad;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

/// Roadtype flags (`road.h`), as bit numbers, retaining every underlying byte.
/// The other enumerators join with their first Rust user.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadTypeFlag(u8);
crate::enum_type::impl_underlying!(RoadTypeFlag, u8; #[cfg(test)] from_underlying);
impl RoadTypeFlag {
    /// Bit number for adding catenary
    pub const Catenary: Self = Self(0);
    /// Bit number for disabling level crossing
    pub const NoLevelCrossing: Self = Self(1);
    /// Bit number for setting this roadtype as not house friendly
    pub const NoHouses: Self = Self(2);
    /// Bit number for hidden from construction.
    pub const Hidden: Self = Self(3);
    /// Bit number for allowing towns to build this roadtype.
    pub const TownBuild: Self = Self(4);
}
/// Set of `RoadTypeFlag`s (`road.h`), retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadTypeFlags(u8);
crate::strong_typedef_type::impl_base!(RoadTypeFlags, u8; #[cfg(test)] base, from_base);
crate::base_bitset_type::impl_enum_bitset!(RoadTypeFlags, RoadTypeFlag, u8; EMPTY, from_element, set, test);

/// `RoadTypeSpriteGroup`: sprite groups for a road type.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadTypeSpriteGroup(u8);
crate::enum_type::impl_underlying!(RoadTypeSpriteGroup, u8);

#[allow(
    dead_code,
    reason = "road.h's whole enum, whose other groups the C++ drawing names"
)]
impl RoadTypeSpriteGroup {
    /// Optional: Cursor and toolbar icon images
    pub const ROTSG_CURSORS: Self = Self(0);
    /// Optional: Images for overlaying track
    pub const ROTSG_OVERLAY: Self = Self(1);
    /// Required: Main group of ground images
    pub const ROTSG_GROUND: Self = Self(2);
    /// Optional: Ground images for tunnels
    pub const ROTSG_TUNNEL: Self = Self(3);
    /// Optional: Catenary front
    pub const ROTSG_CATENARY_FRONT: Self = Self(4);
    /// Optional: Catenary back
    pub const ROTSG_CATENARY_BACK: Self = Self(5);
    /// Required: Bridge surface images
    pub const ROTSG_BRIDGE: Self = Self(6);
    /// Placeholder, if we need specific level crossing sprites.
    pub const ROTSG_reserved2: Self = Self(7);
    /// Optional: Depot images
    pub const ROTSG_DEPOT: Self = Self(8);
    /// Placeholder, if we add road fences (for highways).
    pub const ROTSG_reserved3: Self = Self(9);
    /// Required: Bay stop surface
    pub const ROTSG_ROADSTOP: Self = Self(10);
    /// Optional: One-way indicator images
    pub const ROTSG_ONEWAY: Self = Self(11);
    /// `ROTSG_END`.
    pub const ROTSG_END: Self = Self(12);
}

/// `ROTSG_END`, as the bound of a C array.
pub(crate) const ROTSG_END: usize = RoadTypeSpriteGroup::ROTSG_END.to_underlying() as usize;

/// A `RoadTypeInfo *`: an element of `_roadtypes`, which lives for the process, so that a handle
/// may be kept across any call. What a member holds is read again at each call.
///
/// `_roadtypes` is a static of `type_registry.rs`, which C++ reads in place. Each member is
/// reached by one field-sized raw load or store, and a reference to a vector member lives only
/// inside one accessor call. An element never moves: the string mappings of Action 0 hold the
/// addresses of its `strings` until `FinaliseStringMapping`. `NewGRF` loading alone changes the
/// types, outside the game loop and command execution.
#[derive(Clone, Copy, Debug)]
pub struct RoadTypeInfoRef(pub(crate) *mut RoadTypeInfo);

/// `GetRoadTypeInfo`: returns a pointer to the Roadtype information for a given roadtype.
#[inline]
#[must_use]
pub fn get_road_type_info(roadtype: RoadType) -> RoadTypeInfoRef {
    native_assert!(roadtype < RoadType::ROADTYPE_END);
    roadtypes(roadtype)
}

/// The cursors of a road type, read in place one by one.
#[derive(Clone, Copy, Debug)]
pub struct RoadTypeCursorsRef(RoadTypeInfoRef);

impl RoadTypeCursorsRef {
    record_accessors! {
        self => self.0.0, cursor;
        /// Cursor for building rail in X direction.
        @public get road_swne: CursorID;
        /// Cursor for building rail in Y direction.
        @public get road_nwse: CursorID;
        /// Cursor for autorail tool.
        @public get autoroad: CursorID;
        /// Cursor for building a depot.
        @public get depot: CursorID;
        /// Cursor for building a tunnel.
        @public get tunnel: CursorID;
        /// Cursor for converting road types.
        @public get convert_road: SpriteID;
    }
}

impl RoadTypeInfoRef {
    record_accessors! {
        self => self.0, strings;
        /// `RoadTypeInfo::strings.name`: name of this rail type.
        get name: StringID;
        /// `RoadTypeInfo::strings.toolbar_caption`: caption in the construction toolbar GUI for this
        /// rail type.
        @public get toolbar_caption: StringID;
        /// `RoadTypeInfo::strings.menu_text`: name of this rail type in the main toolbar dropdown.
        @public get menu_text: StringID;
        /// `RoadTypeInfo::strings.replace_text`: text used in the autoreplace GUI.
        @public get replace_text: StringID;
        /// `RoadTypeInfo::strings.new_engine`: name of an engine for this type of road in the
        /// engine preview GUI.
        get new_engine: StringID;
        /// `RoadTypeInfo::strings.err_build_road`: building a normal piece of road.
        @public get err_build_road: StringID;
        /// `RoadTypeInfo::strings.err_remove_road`: removing a normal piece of road.
        @public get err_remove_road: StringID;
        /// `RoadTypeInfo::strings.err_depot`: building a depot.
        @public get err_depot: StringID;
        /// `RoadTypeInfo::strings.err_build_station`: building a bus or truck station.
        @public get err_build_station: [StringID; 2];
        /// `RoadTypeInfo::strings.err_remove_station`: removing of a bus or truck station.
        @public get err_remove_station: [StringID; 2];
        /// `RoadTypeInfo::strings.err_convert_road`: converting a road type.
        @public get err_convert_road: StringID;
        /// `RoadTypeInfo::strings.picker_title`: title for the station picker for bus or truck
        /// stations.
        @public get picker_title: [StringID; 2];
        /// `RoadTypeInfo::strings.picker_tooltip`: tooltip for the station picker for bus or truck
        /// stations.
        @public get picker_tooltip: [StringID; 2];
    }
    record_accessors! {
        self => self.0, gui_sprites;
        /// `RoadTypeInfo::gui_sprites.build_x_road`: button for building single road in X direction.
        @public get build_x_road: SpriteID;
        /// `RoadTypeInfo::gui_sprites.build_y_road`: button for building single road in Y direction.
        @public get build_y_road: SpriteID;
        /// `RoadTypeInfo::gui_sprites.auto_road`: button for the autoroad construction.
        @public get auto_road: SpriteID;
        /// `RoadTypeInfo::gui_sprites.build_depot`: button for building depots.
        @public get build_depot: SpriteID;
        /// `RoadTypeInfo::gui_sprites.build_tunnel`: button for building a tunnel.
        @public get build_tunnel: SpriteID;
        /// `RoadTypeInfo::gui_sprites.convert_road`: button for converting road types.
        @public get convert_road: SpriteID;
    }
    record_accessors! {
        self => self.0;
        /// `RoadTypeInfo::powered_roadtypes`: bitmask to the OTHER roadtypes on which a vehicle of
        /// THIS roadtype generates power.
        both powered_roadtypes, set_powered_roadtypes: RoadTypes;
        /// `RoadTypeInfo::flags`: bit mask of road type flags.
        both flags, set_flags: RoadTypeFlags;
        /// `RoadTypeInfo::cost_multiplier`: cost multiplier for building this road type.
        both cost_multiplier, set_cost_multiplier: u16;
        /// `RoadTypeInfo::maintenance_multiplier`: cost multiplier for maintenance of this road
        /// type.
        both maintenance_multiplier, set_maintenance_multiplier: u16;
        /// `RoadTypeInfo::max_speed`: maximum speed for vehicles travelling on this road type.
        @public both max_speed, set_max_speed: u16;
        /// `RoadTypeInfo::label`: unique 32 bit road type identifier.
        both label, set_label: RoadTypeLabel;
        /// Store `RoadTypeInfo::map_colour`: colour on mini-map.
        set map_colour, set_map_colour: PixelColour;
        /// `RoadTypeInfo::introduction_date`: introduction date. When `INVALID_DATE` or a vehicle
        /// using this roadtype gets introduced earlier, the vehicle's introduction date will be
        /// used instead for this roadtype.
        @public both introduction_date, set_introduction_date: CalendarDate;
        /// `RoadTypeInfo::introduction_required_roadtypes`: bitmask of roadtypes that are required
        /// for this roadtype to be introduced at a given `introduction_date`.
        both introduction_required_roadtypes, set_introduction_required_roadtypes: RoadTypes;
        /// `RoadTypeInfo::introduces_roadtypes`: bitmask of which other roadtypes are introduced
        /// when this roadtype is introduced.
        both introduces_roadtypes, set_introduces_roadtypes: RoadTypes;
        /// `RoadTypeInfo::sorting_order`: the sorting order of this roadtype for the toolbar
        /// dropdown.
        both sorting_order, set_sorting_order: u8;
    }
}

impl RoadTypeInfoRef {
    /// `RoadTypeInfo::cursor`: the cursors associated with the road type.
    #[must_use]
    pub const fn cursor(self) -> RoadTypeCursorsRef {
        RoadTypeCursorsRef(self)
    }

    /// The element's value.
    #[cfg(test)]
    pub(crate) fn load(self) -> RoadTypeInfo {
        // SAFETY: As for `assign`.
        unsafe { (*self.0).clone() }
    }

    /// `*this = rti`, which frees the vectors the element held.
    pub(crate) fn assign(self, rti: RoadTypeInfo) {
        // SAFETY: The contract of `RoadTypeInfoRef`: a live element, which always holds a value
        // and to which no reference is live.
        unsafe { *self.0 = rti };
    }

    /// `&RoadTypeInfo::strings.name`: name of this rail type.
    pub(crate) fn strings_name(self) -> *mut StringID {
        // SAFETY: The contract of `RoadTypeInfoRef`: a place in a live element.
        unsafe { &raw mut (*self.0).strings.name }
    }

    /// `&RoadTypeInfo::strings.toolbar_caption`: caption in the construction toolbar GUI for this
    /// rail type.
    pub(crate) fn strings_toolbar_caption(self) -> *mut StringID {
        // SAFETY: As for `strings_name`.
        unsafe { &raw mut (*self.0).strings.toolbar_caption }
    }

    /// `&RoadTypeInfo::strings.menu_text`: name of this rail type in the main toolbar dropdown.
    pub(crate) fn strings_menu_text(self) -> *mut StringID {
        // SAFETY: As for `strings_name`.
        unsafe { &raw mut (*self.0).strings.menu_text }
    }

    /// `&RoadTypeInfo::strings.build_caption`: caption of the build vehicle GUI for this rail
    /// type.
    pub(crate) fn strings_build_caption(self) -> *mut StringID {
        // SAFETY: As for `strings_name`.
        unsafe { &raw mut (*self.0).strings.build_caption }
    }

    /// `&RoadTypeInfo::strings.replace_text`: text used in the autoreplace GUI.
    pub(crate) fn strings_replace_text(self) -> *mut StringID {
        // SAFETY: As for `strings_name`.
        unsafe { &raw mut (*self.0).strings.replace_text }
    }

    /// `&RoadTypeInfo::strings.new_engine`: name of an engine for this type of road in the engine
    /// preview GUI.
    pub(crate) fn strings_new_engine(self) -> *mut StringID {
        // SAFETY: As for `strings_name`.
        unsafe { &raw mut (*self.0).strings.new_engine }
    }

    /// `alternate_labels.clear()`.
    pub(crate) fn alternate_labels_clear(self) {
        // SAFETY: The contract of `RoadTypeInfoRef`: the one reference to the member, which ends
        // here.
        unsafe { (*self.0).alternate_labels.clear() };
    }

    /// `alternate_labels.contains(label)`.
    pub(crate) fn alternate_labels_contains(self, label: RoadTypeLabel) -> bool {
        // SAFETY: As for `alternate_labels_clear`.
        flatset_type::contains(unsafe { (*self.0).alternate_labels.as_slice() }, &label)
    }

    /// `alternate_labels.insert(label)`.
    pub(crate) fn alternate_labels_insert(self, label: RoadTypeLabel) {
        // SAFETY: As for `alternate_labels_clear`.
        unsafe {
            (*self.0)
                .alternate_labels
                .edit(|data| flatset_type::insert(data, label));
        }
    }

    /// `RoadTypeInfo::UsesOverlay`.
    pub(crate) fn uses_overlay(self) -> bool {
        !self.group(RoadTypeSpriteGroup::ROTSG_GROUND).is_null()
    }

    /// `RoadTypeInfo::Index`: get the `RoadType` for this `RoadTypeInfo`: the `RoadType` in static
    /// `RoadTypeInfo` definitions.
    pub(crate) fn index(self) -> RoadType {
        let index = (self.0.addr() - roadtypes(RoadType::ROADTYPE_BEGIN).0.addr())
            / size_of::<RoadTypeInfo>();
        native_assert!(index < usize::from(RoadType::ROADTYPE_END.to_underlying()));
        RoadType::from_underlying(u8::try_from(index).expect("an element of the array"))
    }

    /// `RoadTypeInfo::grffile[rotsg]`: `NewGRF` providing the Action3 for the roadtype.
    pub(crate) fn grffile(self, rotsg: RoadTypeSpriteGroup) -> *const GRFFile {
        read_field!(self.0, grffile[usize::from(rotsg.to_underlying())])
    }

    /// `RoadTypeInfo::group[rotsg]`: sprite groups for resolving sprites.
    pub(crate) fn group(self, rotsg: RoadTypeSpriteGroup) -> *const SpriteGroup {
        read_field!(self.0, group[usize::from(rotsg.to_underlying())])
    }

    /// Store `RoadTypeInfo::grffile[rotsg]`: `NewGRF` providing the Action3 for the roadtype.
    #[expect(unsafe_code, reason = "a field-sized store to the live element")]
    pub(crate) fn set_grffile(self, rotsg: RoadTypeSpriteGroup, grffile: *const GRFFile) {
        write_field!(self.0, grffile[usize::from(rotsg.to_underlying())], grffile);
    }

    /// Store `RoadTypeInfo::group[rotsg]`: sprite groups for resolving sprites.
    #[expect(unsafe_code, reason = "a field-sized store to the live element")]
    pub(crate) fn set_group(self, rotsg: RoadTypeSpriteGroup, group: *const SpriteGroup) {
        write_field!(self.0, group[usize::from(rotsg.to_underlying())], group);
    }

    /// `RoadTypeInfo::badges`.
    #[must_use]
    pub fn badges(self) -> BadgeSpan {
        // SAFETY: As for `alternate_labels_clear`.
        unsafe { &(*self.0).badges }.badge_view()
    }

    /// `badges = badges`, which frees the list the element held.
    pub(crate) fn set_badges(self, badges: Vec<BadgeID>) {
        // SAFETY: As for `alternate_labels_clear`.
        unsafe { (*self.0).badges = NativeVec::from_vec(badges) };
    }
}

/// `ResolveRoadTypeGUISprites` (`road_cmd.cpp`): the sprites and cursors of the road GUI of the
/// road type `rti`, where its `NewGRF` gives any.
#[expect(
    unsafe_code,
    reason = "field-sized stores to a live element (the contract of `RoadTypeInfoRef`)"
)]
pub(crate) fn resolve_road_type_gui_sprites(rti: RoadTypeInfoRef) {
    let cursors_base = get_custom_road_sprite(
        rti,
        TileIndex::INVALID_TILE,
        RoadTypeSpriteGroup::ROTSG_CURSORS,
        TileContext::TCX_NORMAL,
        None,
    );
    if cursors_base != 0 {
        // SAFETY: The contract of `RoadTypeInfoRef`: a live element, to which no reference is
        // live.
        unsafe {
            (*rti.0).gui_sprites.build_y_road = cursors_base;
            (*rti.0).gui_sprites.build_x_road = cursors_base + 1;
            (*rti.0).gui_sprites.auto_road = cursors_base + 2;
            (*rti.0).gui_sprites.build_depot = cursors_base + 3;
            (*rti.0).gui_sprites.build_tunnel = cursors_base + 4;
            (*rti.0).gui_sprites.convert_road = cursors_base + 5;
            (*rti.0).cursor.road_swne = cursors_base + 6;
            (*rti.0).cursor.road_nwse = cursors_base + 7;
            (*rti.0).cursor.autoroad = cursors_base + 8;
            (*rti.0).cursor.depot = cursors_base + 9;
            (*rti.0).cursor.tunnel = cursors_base + 10;
            (*rti.0).cursor.convert_road = cursors_base + 11;
        }
    }
}

/// `OtherRoadTramType` (`road.h`).
#[must_use]
pub(crate) fn other_road_tram_type(rtt: RoadTramType) -> RoadTramType {
    if rtt == RoadTramType::RTT_ROAD {
        RoadTramType::RTT_TRAM
    } else {
        RoadTramType::RTT_ROAD
    }
}

/// `HasPowerOnRoad` (`road.h`): checks if an engine of the given `RoadType` got power on a
/// tile with a given `RoadType`. This would normally just be an equality check, but for
/// electrified roads (which also support non-electric vehicles) this is not the case.
pub(crate) fn has_power_on_road(enginetype: RoadType, tiletype: RoadType) -> bool {
    get_road_type_info(enginetype)
        .powered_roadtypes()
        .test(tiletype)
}

/// `RoadBuildCost` (`road.h`): returns the cost of building the specified roadtype.
#[must_use]
pub fn road_build_cost(roadtype: RoadType) -> i64 {
    native_assert!(roadtype < RoadType::ROADTYPE_END);
    crate::company::price(Price::PR_BUILD_ROAD)
        .saturating_mul(i64::from(get_road_type_info(roadtype).cost_multiplier()))
        >> 3
}

/// `RoadClearCost` (`road.h`): returns the cost of clearing the specified roadtype.
pub(crate) fn road_clear_cost(roadtype: RoadType) -> i64 {
    native_assert!(roadtype < RoadType::ROADTYPE_END);

    /* Flat fee for removing road. */
    if road_type_is_road(roadtype) {
        return crate::company::price(Price::PR_CLEAR_ROAD);
    }

    /* Clearing tram earns a little money, but also incurs the standard clear road cost,
     * so no profit can be made. */
    crate::company::price(Price::PR_CLEAR_ROAD)
        .saturating_sub(road_build_cost(roadtype).saturating_mul(3) / 4)
}

/// `RoadConvertCost` (`road.h`): calculates the cost of road conversion.
pub(crate) fn road_convert_cost(from: RoadType, to: RoadType) -> i64 {
    /* Don't apply convert costs when converting to the same roadtype (ex. building a roadstop over existing road) */
    if from == to {
        return 0;
    }

    /* Same cost as removing and then building. */
    road_build_cost(to).saturating_add(road_clear_cost(from))
}

/// `RoadNoLevelCrossing` (`road.h`): test if road disallows level crossings.
pub(crate) fn road_no_level_crossing(roadtype: RoadType) -> bool {
    native_assert!(roadtype < RoadType::ROADTYPE_END);
    get_road_type_info(roadtype)
        .flags()
        .test(RoadTypeFlag::NoLevelCrossing)
}

/// `RoadBuildCost`, for `road.h`'s native callers.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_build_cost(roadtype: RoadType) -> i64 {
    road_build_cost(roadtype)
}

/// `IsPossibleCrossing` (`road.cpp`): return if the tile is a valid tile for a crossing.
fn is_possible_crossing(world: &World<'_>, tile: TileIndex, ax: Axis) -> bool {
    world.is_tile_type(tile, TileType::MP_RAILWAY)
        && world.get_rail_tile_type(tile) == crate::rail_map::RailTileType::Normal
        && world.get_track_bits(tile)
            == (if ax == Axis::AXIS_X {
                TrackBits::TRACK_BIT_Y
            } else {
                TrackBits::TRACK_BIT_X
            })
        && crate::movement::get_foundation_slope(world.shared, tile).0 == Slope::SLOPE_FLAT
}

/// `CleanUpRoadBits` (`road.cpp`): clean up unnecessary `RoadBits` of a planned tile.
///
/// Every `RoadBit` that leads to a tile that cannot be connected to by a road is removed:
/// a tile with a non-connective road, or one that cannot take a road at all.
pub(crate) fn clean_up_road_bits(
    shared: &Services,
    tile: TileIndex,
    mut org_rb: RoadBits,
) -> RoadBits {
    let world = World::new(shared);
    if !world.is_valid_tile(tile) {
        return RoadBits::ROAD_NONE;
    }
    for dir in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
        let neighbour_tile = world.dimensions.tile_add_by_diag_dir(tile, dir);

        /* Get the Roadbit pointing to the neighbour_tile */
        let target_rb = crate::road_func::diag_dir_to_road_bits(dir);

        /* If the roadbit is in the current plan */
        if org_rb & target_rb != RoadBits::ROAD_NONE {
            let mut connective = false;
            let mirrored_rb = crate::road_func::mirror_road_bits(target_rb);

            if world.is_valid_tile(neighbour_tile) {
                match world.kind(neighbour_tile) {
                    /* Always connective ones */
                    TileType::MP_CLEAR | TileType::MP_TREES => {
                        connective = true;
                    }

                    /* The conditionally connective ones */
                    TileType::MP_TUNNELBRIDGE | TileType::MP_STATION | TileType::MP_ROAD => {
                        if world.is_normal_road_tile(neighbour_tile) {
                            /* Always connective */
                            connective = true;
                        } else {
                            let neighbour_rb = world.get_any_road_bits(
                                neighbour_tile,
                                RoadTramType::RTT_ROAD,
                                false,
                            ) | world.get_any_road_bits(
                                neighbour_tile,
                                RoadTramType::RTT_TRAM,
                                false,
                            );

                            /* Accept only connective tiles */
                            connective = (neighbour_rb & mirrored_rb) != RoadBits::ROAD_NONE;
                        }
                    }

                    TileType::MP_RAILWAY => {
                        connective =
                            is_possible_crossing(&world, neighbour_tile, diag_dir_to_axis(dir));
                    }

                    TileType::MP_WATER => {
                        /* Check for real water tile */
                        connective = !world.is_water(neighbour_tile);
                    }

                    /* The definitely not connective ones */
                    _ => {}
                }
            }

            /* If the neighbour tile is inconnective, remove the planned road connection to it */
            if !connective {
                org_rb ^= target_rb;
            }
        }
    }

    org_rb
}

pub(crate) mod availability;
pub(crate) use availability::{
    get_mask_for_road_tram_type, get_road_tram_type, road_type_is_road, road_type_is_tram,
    val_param_road_type,
};

/// `RoadDriveEntry`: one position of a road vehicle on a tile in `_road_drive_data`, or a
/// `RDE_NEXT_TILE` or `RDE_TURNED` marker in `x`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadDriveEntry {
    pub x: u8,
    pub y: u8,
}

/// `_road_reverse_table`.
const ROAD_REVERSE_TABLE: [Trackdir; 4] = [
    Trackdir::TRACKDIR_RVREV_NE,
    Trackdir::TRACKDIR_RVREV_SE,
    Trackdir::TRACKDIR_RVREV_SW,
    Trackdir::TRACKDIR_RVREV_NW,
];

crate::abi::shared_records! {
    fn abi_record;
    /// `RoadTypeInfo::gui_sprites`: struct containing the sprites for the road GUI. Only sprites
    /// referred to directly in the code are listed.
    #[derive(Clone, Debug, PartialEq)]
    "OpenTTDRoadTypeGuiSprites" ["road_type_info"] => pub struct RoadTypeGuiSprites {
        /// button for building single rail in X direction
        pub build_x_road: SpriteID,
        /// button for building single rail in Y direction
        pub build_y_road: SpriteID,
        /// button for the autoroad construction
        pub auto_road: SpriteID,
        /// button for building depots
        pub build_depot: SpriteID,
        /// button for building a tunnel
        pub build_tunnel: SpriteID,
        /// button for converting road types
        pub convert_road: SpriteID,
    }
    /// `RoadTypeInfo::cursor`: cursors associated with the road type.
    #[derive(Clone, Debug, PartialEq)]
    "OpenTTDRoadTypeCursors" ["road_type_info"] => pub struct RoadTypeCursors {
        /// Cursor for building rail in X direction
        pub road_swne: CursorID,
        /// Cursor for building rail in Y direction
        pub road_nwse: CursorID,
        /// Cursor for autorail tool
        pub autoroad: CursorID,
        /// Cursor for building a depot
        pub depot: CursorID,
        /// Cursor for building a tunnel
        pub tunnel: CursorID,
        /// Cursor for converting road types
        pub convert_road: SpriteID,
    }
    /// `RoadTypeInfo::strings`: strings associated with the rail type.
    #[derive(Clone, Debug, PartialEq)]
    "OpenTTDRoadTypeStrings" ["road_type_info"] => pub struct RoadTypeStrings {
        /// Name of this rail type.
        pub name: StringID => "StringID",
        /// Caption in the construction toolbar GUI for this rail type.
        pub toolbar_caption: StringID => "StringID",
        /// Name of this rail type in the main toolbar dropdown.
        pub menu_text: StringID => "StringID",
        /// Caption of the build vehicle GUI for this rail type.
        pub build_caption: StringID => "StringID",
        /// Text used in the autoreplace GUI.
        pub replace_text: StringID => "StringID",
        /// Name of an engine for this type of road in the engine preview GUI.
        pub new_engine: StringID => "StringID",
        /// Building a normal piece of road
        pub err_build_road: StringID => "StringID",
        /// Removing a normal piece of road
        pub err_remove_road: StringID => "StringID",
        /// Building a depot
        pub err_depot: StringID => "StringID",
        /// Building a bus or truck station
        pub err_build_station: [StringID; 2] => "StringID[2]",
        /// Removing of a bus or truck station
        pub err_remove_station: [StringID; 2] => "StringID[2]",
        /// Converting a road type
        pub err_convert_road: StringID => "StringID",
        /// Title for the station picker for bus or truck stations
        pub picker_title: [StringID; 2] => "StringID[2]",
        /// Tooltip for the station picker for bus or truck stations
        pub picker_tooltip: [StringID; 2] => "StringID[2]",
    }
    /// `RoadTypeInfo`: C++ derives its `RoadTypeInfo` from the generated declaration and adds the
    /// original's member functions, but no data.
    #[derive(Clone, Debug, PartialEq)]
    "OpenTTDRoadTypeInfo" ["road_type_info"] => pub struct RoadTypeInfo {
        /// The sprites for the road GUI.
        pub gui_sprites: RoadTypeGuiSprites,
        /// Cursors associated with the road type.
        pub cursor: RoadTypeCursors,
        /// Strings associated with the rail type.
        pub strings: RoadTypeStrings,
        /// bitmask to the OTHER roadtypes on which a vehicle of THIS roadtype generates power
        pub powered_roadtypes: RoadTypes => "RoadTypes",
        /// Bit mask of road type flags
        pub flags: RoadTypeFlags => "RoadTypeFlags",
        /// Cost multiplier for building this road type
        pub cost_multiplier: u16,
        /// Cost multiplier for maintenance of this road type
        pub maintenance_multiplier: u16,
        /// Maximum speed for vehicles travelling on this road type
        pub max_speed: u16,
        /// Unique 32 bit road type identifier
        pub label: RoadTypeLabel => "RoadTypeLabel",
        /// Road type labels this type provides in addition to the main label: a `FlatSet`,
        /// ascending and unique.
        pub alternate_labels: NativeVec<RoadTypeLabel> => "RustVector<RoadTypeLabel>",
        /// Colour on mini-map
        pub map_colour: PixelColour => "PixelColour",
        /// Introduction date.
        /// When `INVALID_DATE` or a vehicle using this roadtype gets introduced earlier,
        /// the vehicle's introduction date will be used instead for this roadtype.
        /// The introduction at this date is furthermore limited by the
        /// `introduction_required_types`.
        pub introduction_date: CalendarDate => "TimerGameCalendar::Date",
        /// Bitmask of roadtypes that are required for this roadtype to be introduced
        /// at a given `introduction_date`.
        pub introduction_required_roadtypes: RoadTypes => "RoadTypes",
        /// Bitmask of which other roadtypes are introduced when this roadtype is introduced.
        pub introduces_roadtypes: RoadTypes => "RoadTypes",
        /// The sorting order of this roadtype for the toolbar dropdown.
        pub sorting_order: u8,
        /// `NewGRF` providing the Action3 for the roadtype. `nullptr` if not available.
        pub grffile: [*const GRFFile; ROTSG_END] => "const GRFFile *[ROTSG_END]",
        /// Sprite groups for resolving sprites
        pub group: [*const SpriteGroup; ROTSG_END] => "const SpriteGroup *[ROTSG_END]",
        /// Badges of the road type.
        pub badges: NativeVec<BadgeID> => "RustVector<BadgeID>",
    }
    /// The scalar members of `RoadVehicle`, with the original widths and zero defaults.
    /// This is the first member of the stable allocation; the path stays Rust-private.
    "OpenTTDRoadState" ["road_state"] => pub struct OpenTTDRoadState {
        /// @see `RoadVehicleStates`
        pub state: u8,
        pub frame: u8,
        pub blocked_ctr: u16,
        /// Set to `RVSB_DRIVE_SIDE` when overtaking, otherwise 0.
        pub overtaking: u8,
        /// The length of the current overtake attempt.
        pub overtaking_ctr: u8,
        /// Animation counter when the vehicle has crashed. @see `RoadVehIsCrashed`
        pub crashed_ctr: u16,
        pub reverse_ctr: u8,
        /// NOSAVE: Roadtype of this vehicle.
        pub roadtype: RoadType,
        /// NOSAVE: Disaster vehicle targetting this vehicle.
        pub disaster_vehicle: VehicleID,
        /// NOSAVE: Roadtypes this consist is powered on.
        pub compatible_roadtypes: RoadTypes,
    }
}

impl RoadTypeInfo {
    /// `RoadTypeInfo{}`.
    pub(crate) const DEFAULT: Self = Self {
        gui_sprites: RoadTypeGuiSprites {
            build_x_road: 0,
            build_y_road: 0,
            auto_road: 0,
            build_depot: 0,
            build_tunnel: 0,
            convert_road: 0,
        },
        cursor: RoadTypeCursors {
            road_swne: 0,
            road_nwse: 0,
            autoroad: 0,
            depot: 0,
            tunnel: 0,
            convert_road: 0,
        },
        strings: RoadTypeStrings {
            name: StringID::from_base(0),
            toolbar_caption: StringID::from_base(0),
            menu_text: StringID::from_base(0),
            build_caption: StringID::from_base(0),
            replace_text: StringID::from_base(0),
            new_engine: StringID::from_base(0),
            err_build_road: StringID::from_base(0),
            err_remove_road: StringID::from_base(0),
            err_depot: StringID::from_base(0),
            err_build_station: [StringID::from_base(0); 2],
            err_remove_station: [StringID::from_base(0); 2],
            err_convert_road: StringID::from_base(0),
            picker_title: [StringID::from_base(0); 2],
            picker_tooltip: [StringID::from_base(0); 2],
        },
        powered_roadtypes: RoadTypes::EMPTY,
        flags: RoadTypeFlags::EMPTY,
        cost_multiplier: 0,
        maintenance_multiplier: 0,
        max_speed: 0,
        label: RoadTypeLabel::from_base(0),
        alternate_labels: NativeVec::new(),
        map_colour: PixelColour { p: 0 },
        introduction_date: CalendarDate::from_base(0),
        introduction_required_roadtypes: RoadTypes::EMPTY,
        introduces_roadtypes: RoadTypes::EMPTY,
        sorting_order: 0,
        grffile: [std::ptr::null(); ROTSG_END],
        group: [std::ptr::null(); ROTSG_END],
        badges: NativeVec::new(),
    };
}

impl Default for OpenTTDRoadState {
    fn default() -> Self {
        Self {
            state: 0,
            frame: 0,
            blocked_ctr: 0,
            overtaking: 0,
            overtaking_ctr: 0,
            crashed_ctr: 0,
            reverse_ctr: 0,
            roadtype: RoadType::INVALID_ROADTYPE,
            disaster_vehicle: VehicleID::Invalid,
            compatible_roadtypes: RoadTypes::EMPTY,
        }
    }
}

/// Element of the `RoadVehPathCache`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PathElement {
    /// Trackdir for this element.
    pub trackdir: u8,
    /// Tile for this element.
    pub tile: u32,
}
/// The members `RoadVehicle` adds: its scalar members and its cached path.
#[repr(C)]
#[derive(Default)]
pub struct State {
    pub fields: OpenTTDRoadState,
    /// Cached path.
    pub(crate) path: Vec<PathElement>,
}

/// # Safety
/// A live owner, not mutated during this accessor.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_path_size(state: *const State) -> usize {
    // SAFETY: As this function's contract.
    unsafe { (*state).path.len() }
}
/// # Safety
/// Exclusive game-thread access to a live owner.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_path_push(state: *mut State, item: PathElement) {
    // SAFETY: As this function's contract.
    unsafe {
        (*state).path.push(item);
    }
}

/// `RoadVehicle::state`.
/// # Safety
/// The serialized vehicle record owns this live state for the scalar access.
pub(crate) unsafe fn state(s: *const State) -> u8 {
    read_field!(s, fields.state)
}
/// `RoadVehicle::IsInDepot`: reads only `state`.
/// # Safety
/// The serialized vehicle record owns this live state for the scalar access.
pub(crate) unsafe fn is_in_depot(s: *const State) -> bool {
    unsafe { state(s) == crate::roadveh::RoadVehicleStates::RVSB_IN_DEPOT.to_underlying() }
}
/// Store `RoadVehicle::state`.
/// # Safety
/// The serialized vehicle record owns this live state for the scalar access.
pub(crate) unsafe fn set_state(s: *mut State, state: u8) {
    write_field!(s, fields.state, state);
}
/// `RoadVehicle::frame`.
/// # Safety
/// The serialized vehicle record owns this live state for the scalar access.
pub(crate) unsafe fn frame(s: *const State) -> u8 {
    read_field!(s, fields.frame)
}
/// Store `RoadVehicle::frame`.
/// # Safety
/// The serialized vehicle record owns this live state for the scalar access.
pub(crate) unsafe fn set_frame(s: *mut State, frame: u8) {
    write_field!(s, fields.frame, frame);
}
/// `RoadVehicle::blocked_ctr`.
/// # Safety
/// The serialized vehicle record owns this live state for the scalar access.
pub(crate) unsafe fn blocked_ctr(s: *const State) -> u16 {
    read_field!(s, fields.blocked_ctr)
}
/// `RoadVehicle::overtaking`.
/// # Safety
/// The serialized vehicle record owns this live state for the scalar access.
pub(crate) unsafe fn overtaking(s: *const State) -> u8 {
    read_field!(s, fields.overtaking)
}
/// `RoadVehicle::overtaking_ctr`.
/// # Safety
/// The serialized vehicle record owns this live state for the scalar access.
pub(crate) unsafe fn overtaking_ctr(s: *const State) -> u8 {
    read_field!(s, fields.overtaking_ctr)
}
/// `RoadVehicle::crashed_ctr`.
/// # Safety
/// The serialized vehicle record owns this live state for the scalar access.
pub(crate) unsafe fn crashed_ctr(s: *const State) -> u16 {
    read_field!(s, fields.crashed_ctr)
}
/// `RoadVehicle::disaster_vehicle`.
/// # Safety
/// As [`crashed_ctr`].
pub(crate) unsafe fn disaster_vehicle(s: *const State) -> VehicleID {
    read_field!(s, fields.disaster_vehicle)
}
/// Store `RoadVehicle::disaster_vehicle`.
/// # Safety
/// As [`crashed_ctr`].
pub(crate) unsafe fn set_disaster_vehicle(s: *mut State, disaster_vehicle: VehicleID) {
    write_field!(s, fields.disaster_vehicle, disaster_vehicle);
}
/// `RoadVehicle::roadtype`.
/// # Safety
/// As [`crashed_ctr`].
#[expect(unsafe_code, reason = "reads the road owner's field in place")]
pub(crate) unsafe fn roadtype(s: *const State) -> RoadType {
    read_field!(s, fields.roadtype)
}
/// Store `RoadVehicle::roadtype`.
/// # Safety
/// As [`crashed_ctr`].
#[expect(unsafe_code, reason = "writes the road owner's field in place")]
pub(crate) unsafe fn set_roadtype(s: *mut State, roadtype: RoadType) {
    write_field!(s, fields.roadtype, roadtype);
}
/// `RoadVehicle::compatible_roadtypes`.
/// # Safety
/// As [`crashed_ctr`].
#[expect(unsafe_code, reason = "reads the road owner's field in place")]
pub(crate) unsafe fn compatible_roadtypes(s: *const State) -> RoadTypes {
    read_field!(s, fields.compatible_roadtypes)
}
/// Store `RoadVehicle::compatible_roadtypes`.
/// # Safety
/// As [`crashed_ctr`].
#[expect(unsafe_code, reason = "writes the road owner's field in place")]
pub(crate) unsafe fn set_compatible_roadtypes(s: *mut State, roadtypes: RoadTypes) {
    write_field!(s, fields.compatible_roadtypes, roadtypes);
}

impl VehicleRef {
    /// `RoadVehicle::roadtype` of a live road vehicle: roadtype of this vehicle.
    #[expect(unsafe_code, reason = "reads the live road vehicle's owner")]
    pub(crate) fn roadtype(self) -> RoadType {
        // SAFETY: The road vehicle's live owner.
        unsafe { roadtype(self.road()) }
    }
    /// `RoadVehicle::compatible_roadtypes` of a live road vehicle: roadtypes this consist is
    /// powered on.
    #[expect(unsafe_code, reason = "reads the live road vehicle's owner")]
    pub(crate) fn compatible_roadtypes(self) -> RoadTypes {
        // SAFETY: The road vehicle's live owner.
        unsafe { compatible_roadtypes(self.road()) }
    }
}

/// The services a road vehicle entry calls; the shared tables are borrowed through pointers.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Leaves {
    /// Construct, in the controller's native stack slot, the road command context that
    /// `CanBuildTramTrackOnTile` runs `CmdBuildRoad` in.
    pub build_road_context:
        extern "C" fn(*mut crate::road_cmd::CommandSlot) -> *const crate::road_cmd::CommandContext,
    pub ground: *const GroundServices,
    pub shared: *const Services,
    pub vehicle: *const VehicleServices,
}

/// Count one C++ service call for the road witness; returns the unchanged function pointer.
macro_rules! service {
    ($function:expr) => {
        crate::witness::counted!(before ROAD_SERVICES, $function)
    };
}

/// A road vehicle part: its live record and the road state it holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) v: VehicleRef,
    s: NonNull<State>,
}
/// `prev` for a part after the front, which `IndividualRoadVehicleController` dereferences
/// without a test (`roadveh_cmd.cpp:1217,1392`). Its callers, `RoadVehController`'s chain walk
/// and `AfterLoadGame`'s frame replay, pass null only with the front engine; every later part
/// receives the part before it.
fn previous_part(prev: Option<Part>) -> Part {
    // SAFETY: Only the non-front branches call this, and the callers above pass each non-front
    // part its predecessor, as the original's unchecked dereference requires.
    unsafe { prev.unwrap_unchecked() }
}
impl Part {
    fn new(v: VehicleRef, s: *mut State) -> Self {
        // SAFETY: Every road vehicle's record holds its road state.
        Self {
            v,
            s: unsafe { NonNull::new_unchecked(s) },
        }
    }
    /// The road vehicle record `v` with the road owner its record names.
    #[inline]
    pub(crate) fn of(v: VehicleRef) -> Self {
        Self::new(v, v.road())
    }
    /// `RoadVehicle::Next`.
    #[inline]
    pub(crate) fn next(self) -> Option<Self> {
        self.v.next().map(Self::of)
    }
    /// `RoadVehicle::First`.
    #[inline]
    pub(crate) fn first(self) -> Self {
        Self::of(self.v.first())
    }
    /// The ground vehicle owners of this part.
    #[inline]
    fn ground(self) -> crate::ground_vehicle::Owner {
        crate::ground_vehicle::Owner::for_road(self.v.ground(), self.s.as_ptr())
    }
    /// `RoadVehicle::state`, through the shared field accessor.
    pub(crate) fn state(self) -> u8 {
        // SAFETY: A live serialized road owner; one scalar read.
        unsafe { state(self.s.as_ptr()) }
    }
    /// `RoadVehicle::IsInDepot`, over the road owner alone.
    fn is_in_depot(self) -> bool {
        // SAFETY: A live serialized road owner; one scalar read.
        unsafe { is_in_depot(self.s.as_ptr()) }
    }
    pub(crate) fn set_state(self, value: u8) {
        // SAFETY: A live serialized road owner; one scalar store.
        unsafe { set_state(self.s.as_ptr(), value) }
    }
    pub(crate) fn frame(self) -> u8 {
        // SAFETY: A live serialized road owner; one scalar read.
        unsafe { frame(self.s.as_ptr()) }
    }
    pub(crate) fn set_frame(self, value: u8) {
        // SAFETY: A live serialized road owner; one scalar store.
        unsafe { set_frame(self.s.as_ptr(), value) }
    }
    fn blocked_ctr(self) -> u16 {
        // SAFETY: A live serialized road owner; one scalar read.
        unsafe { blocked_ctr(self.s.as_ptr()) }
    }
    pub(crate) fn set_blocked_ctr(self, blocked_ctr: u16) {
        write_field!(self.s.as_ptr(), fields.blocked_ctr, blocked_ctr);
    }
    fn overtaking(self) -> u8 {
        // SAFETY: A live serialized road owner; one scalar read.
        unsafe { overtaking(self.s.as_ptr()) }
    }
    pub(crate) fn set_overtaking(self, overtaking: u8) {
        write_field!(self.s.as_ptr(), fields.overtaking, overtaking);
    }
    fn overtaking_ctr(self) -> u8 {
        // SAFETY: A live serialized road owner; one scalar read.
        unsafe { overtaking_ctr(self.s.as_ptr()) }
    }
    pub(crate) fn set_overtaking_ctr(self, overtaking_ctr: u8) {
        write_field!(self.s.as_ptr(), fields.overtaking_ctr, overtaking_ctr);
    }
    fn crashed_ctr(self) -> u16 {
        // SAFETY: A live serialized road owner; one scalar read.
        unsafe { crashed_ctr(self.s.as_ptr()) }
    }
    pub(crate) fn set_crashed_ctr(self, crashed_ctr: u16) {
        write_field!(self.s.as_ptr(), fields.crashed_ctr, crashed_ctr);
    }
    fn reverse_ctr(self) -> u8 {
        read_field!(self.s.as_ptr(), fields.reverse_ctr)
    }
    pub(crate) fn set_reverse_ctr(self, reverse_ctr: u8) {
        write_field!(self.s.as_ptr(), fields.reverse_ctr, reverse_ctr);
    }
    /// `path.empty()`.
    fn path_empty(self) -> bool {
        // SAFETY: A live owner; the length read ends here.
        unsafe { (*self.s.as_ptr()).path.is_empty() }
    }
    /// `path.back()`, under the original's nonempty precondition.
    fn path_back(self) -> PathElement {
        // SAFETY: A live owner; the copy ends the borrow.
        unsafe { (&(*self.s.as_ptr()).path)[(*self.s.as_ptr()).path.len() - 1] }
    }
    /// `path.clear()`.
    fn path_clear(self) {
        // SAFETY: A live owner on the game thread.
        unsafe { (*self.s.as_ptr()).path.clear() }
    }
    /// `path.pop_back()`.
    fn path_pop_back(self) {
        // SAFETY: A live owner on the game thread.
        unsafe {
            (*self.s.as_ptr()).path.pop();
        }
    }
    /// `path.emplace_back(trackdir, tile)`.
    fn path_emplace_back(self, trackdir: Trackdir, tile: TileIndex) {
        // SAFETY: A live owner on the game thread.
        unsafe {
            (*self.s.as_ptr()).path.push(PathElement {
                trackdir: trackdir.to_underlying(),
                tile: tile.base(),
            });
        }
    }
}

/// A `Station *` from `Station::GetByTile`, carried through the arrival and its
/// triggers. Its `index` is read at each original use.
#[derive(Clone, Copy)]
struct StationHandle {
    st: *mut BaseStation,
}
impl StationHandle {
    /// `st->index`.
    fn index(self) -> StationID {
        base_station_base::index(self.st)
    }
    /// The station's record.
    fn base(self) -> *mut BaseStation {
        self.st
    }
}

/// `Station::GetByTile(tile)`.
#[inline]
fn station_get_by_tile(tile: TileIndex) -> StationHandle {
    StationHandle {
        st: Station::get_by_tile(&World::new(crate::newgrf_airport::runtime().shared()), tile),
    }
}

/// `IndividualRoadVehicleController`: the road bits a tram needs on its tile to turn
/// around on the reversing trackdir `dir` using the 'big' corner loop. The caller has
/// tested `IsReversingRoadTrackdir(dir)`, so the default is unreachable.
fn tram_turn_around_needed(dir: Trackdir) -> RoadBits {
    match dir {
        Trackdir::TRACKDIR_RVREV_NE => RoadBits::ROAD_SW,
        Trackdir::TRACKDIR_RVREV_SE => RoadBits::ROAD_NW,
        Trackdir::TRACKDIR_RVREV_SW => RoadBits::ROAD_NE,
        Trackdir::TRACKDIR_RVREV_NW => RoadBits::ROAD_SE,
        _ => crate::services_assert::not_reached(),
    }
}

/// `IndividualRoadVehicleController`: the reversing trackdir that shows a tram's turn
/// around the long corner, from the drive data's `x` direction bits. Two bits name
/// every `DiagDirection`, so the default is unreachable.
fn tram_long_corner_trackdir(x: u8) -> Trackdir {
    match DiagDirection::from_underlying(x & 0x3) {
        DiagDirection::DIAGDIR_NW => Trackdir::TRACKDIR_RVREV_SE,
        DiagDirection::DIAGDIR_NE => Trackdir::TRACKDIR_RVREV_SW,
        DiagDirection::DIAGDIR_SE => Trackdir::TRACKDIR_RVREV_NW,
        DiagDirection::DIAGDIR_SW => Trackdir::TRACKDIR_RVREV_NE,
        _ => crate::services_assert::not_reached(),
    }
}

/// `RoadVehFindData`.
struct RoadVehFindData {
    x: i32,
    y: i32,
    veh: VehicleRef,
    best: Option<VehicleRef>,
    best_diff: u32,
    dir: Direction,
}

/// `OvertakeData`.
struct OvertakeData {
    u: VehicleRef,
    v: Part,
    tile: TileIndex,
    trackdir: Trackdir,
}

/// The context one road vehicle entry runs in: the service tables, the map descriptor and
/// the native command slot.
struct Game<'a> {
    l: &'a Leaves,
    vs: &'a VehicleServices,
    gs: &'a GroundServices,
    ss: &'a Services,
    movement: CachedTable<'a>,
    /// The native command slot for `CanBuildTramTrackOnTile`: the session frame's for a
    /// vehicle tick, or the entry's caller's; null elsewhere.
    road: *mut crate::road_cmd::CommandSlot,
}

impl<'a> Game<'a> {
    /// # Safety
    /// The tables outlive the synchronous entry and every nested entry.
    unsafe fn new(leaves: *const Leaves) -> Self {
        // SAFETY: Immutable static tables supplied by the C++ facade.
        unsafe {
            let l = &*leaves;
            Game {
                l,
                vs: &*l.vehicle,
                gs: &*l.ground,
                ss: &*l.shared,
                movement: CachedTable::audited(&*l.shared),
                road: std::ptr::null_mut(),
            }
        }
    }
    /// Whether the native build asserts: the policy of `native_assert!(self.assertions() => …)`.
    fn assertions(&self) -> bool {
        self.world().assertions()
    }
    /// The entry's map descriptor, loaded at its first map use and shared with the movement
    /// table's track queries. Orders, sound, `NewGRF`, movement, crash and viewport callbacks
    /// cannot load or reset the map or yield the game-state mutex; nested entries have their
    /// own `Game`.
    fn world(&self) -> &World<'a> {
        self.movement.world()
    }
    /// The map dimensions of [`Self::world`].
    fn map(&self) -> Map {
        self.world().dimensions
    }
    /// `GetTileTrackStatus(tile, TRANSPORT_ROAD, GetRoadTramType(v->roadtype))`.
    fn get_road_vehicle_track_status(&self, v: VehicleRef, tile: TileIndex) -> TrackStatus {
        let rtt = get_road_tram_type(v.roadtype());
        self.movement.get().get_tile_track_status_in_world(
            self.world(),
            tile,
            TransportType::TRANSPORT_ROAD,
            u32::from(rtt.to_underlying()),
            DiagDirection::INVALID_DIAGDIR,
        )
    }
    /// The company table, for the finances a tick charges.
    fn company(&self) -> &crate::company::Services {
        // SAFETY: Base maintenance names the shared static command and company tables.
        unsafe { &*((*(*(*self.vs.maintenance).transaction).commands).company)() }
    }
    /// The `RoadDriveEntry` row `_road_drive_data[GetRoadTramType(v->roadtype)][index]`,
    /// at `frame`. The arguments are evaluated in the subscripts' order: callers read and
    /// classify `v->roadtype` before computing the row index and the frame.
    fn road_drive_entry(rtt: RoadTramType, index: usize, frame: usize) -> RoadDriveEntry {
        crate::road_data::_ROAD_DRIVE_DATA[usize::from(rtt.to_underlying())][index][frame]
    }
    /// `v->UpdatePosition()`.
    fn update_position(&self, v: VehicleRef) {
        crate::vehicle::occupancy::update_position(v, self.map());
    }
    /// `v->UpdateInclination(new_tile, update_delta)`.
    fn update_inclination(&self, v: Part, new_tile: bool, update_delta: bool) -> i32 {
        crate::ground_vehicle::update_inclination_owned(
            self.gs.physics,
            &self.movement,
            v.v,
            v.ground(),
            new_tile,
            update_delta,
        )
    }
    /// `VehicleEnterTile(v, tile, x, y)`.
    fn vehicle_enter_tile(
        &self,
        v: VehicleRef,
        tile: TileIndex,
        x: i32,
        y: i32,
    ) -> VehicleEnterTileStates {
        // SAFETY: The same live serialized shell as the original callback; no owner borrow
        // spans it.
        unsafe { self.movement.get().vehicle_enter_tile(v, tile, x, y) }
    }
    /// `v->GetAcceleration()`.
    fn get_acceleration(&self, v: Part) -> i32 {
        crate::ground_vehicle::get_acceleration_owned(self.gs.physics, v.v, v.ground())
    }

    /// Get length of a road vehicle.
    #[inline]
    fn get_road_veh_length(&self, v: VehicleRef) -> u32 {
        let e = v.get_engine(self.vs);
        let mut length = VEHICLE_LENGTH;

        let mut veh_len;
        if e.get_grf(self.ss)
            .is_some_and(|file| file.grf_version() >= 8)
        {
            /* Use callback 36 */
            veh_len = crate::newgrf_vehicle::get_vehicle_property(
                self.vs.newgrf(),
                v,
                PropertyID::PROP_ROADVEH_SHORTEN_FACTOR,
                i32::from(crate::newgrf_callbacks::CALLBACK_FAILED),
                false,
            ) as u16;
            if veh_len != crate::newgrf_callbacks::CALLBACK_FAILED
                && u32::from(veh_len) >= VEHICLE_LENGTH
            {
                self.vs
                    .unknown_callback_result(e, CallbackID::CBID_VEHICLE_LENGTH, veh_len);
            }
        } else {
            /* Use callback 11 */
            veh_len = crate::newgrf_vehicle::get_vehicle_callback(
                self.vs.newgrf(),
                CallbackID::CBID_VEHICLE_LENGTH,
                0,
                0,
                v.engine_type(),
                Some(v),
                crate::newgrf_spritegroup::RegisterSpan::EMPTY,
            );
        }
        if veh_len == crate::newgrf_callbacks::CALLBACK_FAILED {
            veh_len = u16::from(e.road_veh_info().shorten_factor());
        }
        if veh_len != 0 {
            length -= crate::math::clamp(i32::from(veh_len), 0, (VEHICLE_LENGTH - 1) as i32) as u32;
        }

        length
    }

    /// Update the cache of a road vehicle. `v` must be the first road vehicle;
    /// `same_length` says whether the length of the vehicles should stay the same.
    #[inline]
    fn road_veh_update_cache(&self, v: Part, same_length: bool) {
        native_assert!(self.assertions() => v.v.r#type() == VehicleType::VEH_ROAD);
        native_assert!(self.assertions() => v.v.is_front_engine());

        crate::newgrf_vehicle::invalidate_newgrf_cache_of_chain(v.v);

        v.v.gcache().set_cached_total_length(0);

        let mut part = Some(v.v);
        while let Some(u) = part {
            /* Check the v->first cache. */
            native_assert!(self.assertions() => u.first_link() == Some(v.v));

            /* Update the 'first engine' */
            let first_engine = if v.v == u {
                EngineID::Invalid
            } else {
                v.v.engine_type()
            };
            u.gcache().set_first_engine(first_engine);

            /* Update the length of the vehicle. */
            let veh_len = self.get_road_veh_length(u);
            /* Verify length hasn't changed. */
            if same_length && veh_len != u32::from(u.gcache().cached_veh_length()) {
                crate::vehicle::vehicle_length_changed(self.vs, u);
            }

            let (u_cache, v_cache) = (u.gcache(), v.v.gcache());
            u_cache.set_cached_veh_length(veh_len as u8);
            v_cache.set_cached_total_length(
                v_cache
                    .cached_total_length()
                    .wrapping_add(u16::from(u_cache.cached_veh_length())),
            );

            /* Update visual effect */
            crate::vehicle_effect::update_visual_effect(self.vs, self.ss, u, true);

            /* Update cargo aging period. */
            let cargo_age_period = u.get_engine(self.vs).info().cargo_age_period();
            let period = crate::newgrf_vehicle::get_vehicle_property(
                self.vs.newgrf(),
                u,
                PropertyID::PROP_ROADVEH_CARGO_AGE_PERIOD,
                i32::from(cargo_age_period),
                false,
            );
            u.set_cached_cargo_age_period(period as u16);
            part = u.next();
        }

        let max_speed = crate::newgrf_vehicle::get_vehicle_property(
            self.vs.newgrf(),
            v.v,
            PropertyID::PROP_ROADVEH_SPEED,
            0,
            false,
        ) as u32;
        v.v.set_cached_max_speed(if max_speed != 0 {
            max_speed.wrapping_mul(4) as u16
        } else {
            v.v.get_engine(self.vs).road_veh_info().max_speed()
        });
    }

    /// `FindClosestRoadDepot`.
    #[inline]
    fn find_closest_road_depot(&self, v: Part, max_distance: i32) -> FindDepotData {
        if self.world().is_road_depot_tile(v.v.tile()) {
            return FindDepotData::new(v.v.tile(), 0, false);
        }

        let trackdir = self.get_vehicle_trackdir(v);
        // SAFETY: The live road vehicle; no service reenters it during the search.
        unsafe {
            crate::road_yapf::yapf_road_vehicle_find_nearest_depot(
                self.ss,
                v.v,
                trackdir,
                max_distance,
            )
        }
    }

    /// `RoadVehicle::FindClosestDepot`.
    #[inline]
    fn find_closest_depot(&self, v: Part) -> ClosestDepot {
        let rfdd = self.find_closest_road_depot(v, 0);
        if rfdd.best_length == u32::MAX {
            return ClosestDepot::default();
        }

        ClosestDepot::new(
            rfdd.tile,
            DestinationID::from_base(self.world().get_depot_index(rfdd.tile).base()),
            false,
        )
    }

    /// `CmdTurnRoadVeh`: turn a roadvehicle around. `cost` receives the cost of this operation
    /// or an error.
    fn cmd_turn_road_veh(
        &self,
        cost: Cost<'_>,
        flags: crate::command_type::DoCommandFlags,
        cmd: CmdTurnRoadVeh,
    ) {
        let CmdTurnRoadVeh { veh_id } = cmd;
        let orders = self.vs.orders();
        let Some(v) = crate::orders::vehicle_get_if_valid(veh_id, orders)
            .filter(|v| v.r#type() == VehicleType::VEH_ROAD)
        else {
            return crate::command_func::cmd_error(cost);
        };

        if !v.is_primary_vehicle() {
            return crate::command_func::cmd_error(cost);
        }

        cost.ownership(orders.commands(), v.owner(), TileIndex::from_base(0));
        if cost.failed() {
            return;
        }

        if !self.turn_road_veh(Part::of(v), flags) {
            return crate::command_func::cmd_error(cost);
        }

        cost.zero();
    }

    /// `CmdTurnRoadVeh` after its vehicle, primary and ownership checks. Returns false for
    /// `CMD_ERROR`.
    fn turn_road_veh(&self, v: Part, flags: crate::command_type::DoCommandFlags) -> bool {
        if v.v.vehstatus().any(
            VehStates::from_element(VehState::Stopped)
                .with(VehStates::from_element(VehState::Crashed)),
        ) || v.v.breakdown_ctr() != 0
            || v.overtaking() != 0
            || v.state() == crate::roadveh::RoadVehicleStates::RVSB_WORMHOLE.to_underlying()
            || v.is_in_depot()
            || v.v.current_order().is_type(OrderType::OT_LOADING)
        {
            return false;
        }

        if self.world().is_normal_road_tile(v.v.tile())
            && self.world().get_disallowed_road_directions(v.v.tile())
                != crate::road_type::DisallowedRoadDirections::DRD_NONE
        {
            return false;
        }

        if self
            .world()
            .is_tile_type(v.v.tile(), TileType::MP_TUNNELBRIDGE)
            && dir_to_diag_dir(v.v.direction())
                == self.world().get_tunnel_bridge_direction(v.v.tile())
        {
            return false;
        }

        if flags.test(crate::command_type::DoCommandFlag::Execute) {
            v.set_reverse_ctr(180);

            /* Unbunching data is no longer valid. */
            crate::orders::reset_depot_unbunching(v.v);
        }

        true
    }

    /// Delete last vehicle of a chain road vehicles. `v` is the first road vehicle.
    #[inline]
    fn delete_last_road_veh(&self, mut v: Part) {
        let first = v.first();
        let mut u = v;
        while let Some(next) = v.next() {
            u = v;
            v = next;
        }
        // SAFETY: The crashed chain stays live through the unlinking.
        unsafe { crate::vehicle_base::set_next(u.v.0.as_ptr(), std::ptr::null_mut()) };
        v.v.set_last_station_visited(first.v.last_station_visited()); // for PreDestructor

        /* Only leave the road stop when we're really gone. */
        if is_inside_mm(
            usize::from(v.state()),
            usize::from(crate::roadveh::RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying()),
            usize::from(RoadVehicleStates::RVSB_IN_ROAD_STOP_END.to_underlying()),
        ) {
            // SAFETY: A live last-part owner; no owner access spans the stop update.
            unsafe { crate::road_stop::leave_vehicle(self.ss, v.v, v.s.as_ptr()) };
        }

        crate::vehicle::lifecycle::delete_vehicle(v.v, self.vs);
    }

    /// `RoadVehSetRandomDirection`.
    #[inline]
    fn road_veh_set_random_direction(&self, v: VehicleRef) {
        const DELTA: [DirDiff; 4] = [
            DirDiff::DIRDIFF_45LEFT,
            DirDiff::DIRDIFF_SAME,
            DirDiff::DIRDIFF_SAME,
            DirDiff::DIRDIFF_45RIGHT,
        ];

        let mut part = Some(v);
        while let Some(v) = part {
            let r = random_func::random();

            v.set_direction(change_dir(v.direction(), DELTA[(r & 3) as usize]));
            update_viewport(self.vs, v, true, true);
            part = v.next();
        }
    }

    /// Road vehicle chain has crashed. `v` is the first road vehicle; returns whether the
    /// chain still exists.
    #[inline]
    fn road_veh_is_crashed(&self, v: Part) -> bool {
        v.set_crashed_ctr(v.crashed_ctr().wrapping_add(1));
        if v.crashed_ctr() == 2 {
            let _ = crate::effect::create_effect_vehicle_rel(
                v.v,
                4,
                4,
                8,
                crate::effectvehicle_func::EffectVehicleType::EV_EXPLOSION_LARGE,
            );
        } else if v.crashed_ctr() <= 45 {
            if (v.v.tick_counter() & 7) == 0 {
                self.road_veh_set_random_direction(v.v);
            }
        } else if v.crashed_ctr() >= 2220 && (v.v.tick_counter() & 0x1F) == 0 {
            let ret = v.next().is_some();
            self.delete_last_road_veh(v);
            return ret;
        }

        true
    }

    /// `RoadVehicle::Crash`.
    #[inline]
    fn crash(&self, v: Part, flooded: bool) -> u32 {
        let mut victims = crate::ground_vehicle::crash(self.gs.physics, v.v, flooded);
        if v.v.is_front_engine() {
            victims = victims.wrapping_add(1); // driver

            /* If we're in a drive through road stop we ought to leave it */
            if is_inside_mm(
                usize::from(v.state()),
                usize::from(RoadVehicleStates::RVSB_IN_DT_ROAD_STOP.to_underlying()),
                usize::from(RoadVehicleStates::RVSB_IN_DT_ROAD_STOP_END.to_underlying()),
            ) {
                // SAFETY: A live front owner; no owner access spans the stop update.
                unsafe { crate::road_stop::leave_vehicle(self.ss, v.v, v.s.as_ptr()) };
            }
        }
        v.set_crashed_ctr(if flooded { 2000 } else { 1 }); // max 2220, disappear pretty fast when flooded
        victims
    }

    /// `RoadVehCrash`.
    #[inline]
    fn road_veh_crash(&self, v: Part) {
        let victims = self.crash(v, false);

        let crashed = || {
            ScriptEvent::vehicle_crashed(
                v.v.index(),
                v.v.tile(),
                CrashReason::CRASH_RV_LEVEL_CROSSING,
                victims,
                v.v.owner(),
            )
        };
        crate::ai::new_event(v.v.owner(), &crashed());
        crate::game::new_event(&crashed());

        let headline = if victims == 1 {
            get_encoded_string(STR_NEWS_ROAD_VEHICLE_CRASH_DRIVER, &[])
        } else {
            get_encoded_string(STR_NEWS_ROAD_VEHICLE_CRASH, &[Integer(u64::from(victims))])
        };
        let newstype = if v.v.owner() == service!(self.ss.local_company)() {
            NewsType::Accident
        } else {
            NewsType::AccidentOther
        };

        add_tile_news_item(&headline, newstype, v.v.tile(), StationID::Invalid);

        crate::station::spatial::modify_station_rating_around(
            self.ss,
            v.v.tile(),
            v.v.owner(),
            -160,
            22,
        );
        if settings_client().sound.disaster.get() {
            snd_play_vehicle_fx(SoundFx::SND_12_EXPLOSION.into(), v.v);
        }
    }

    /// `RoadVehCheckTrainCrash`.
    #[expect(
        clippy::inline_always,
        reason = "Reject noncrossing parts in the controller frame."
    )]
    #[inline(always)]
    fn road_veh_check_train_crash(&self, v: Part) -> bool {
        let mut part = Some(v);
        while let Some(u) = part {
            'next: {
                if u.state() == crate::roadveh::RoadVehicleStates::RVSB_WORMHOLE.to_underlying() {
                    break 'next;
                }

                let tile = u.v.tile();

                if !self.world().is_level_crossing_tile(tile) {
                    break 'next;
                }

                if crate::vehicle_func::has_vehicle_near_tile_xy(v.v.x_pos(), v.v.y_pos(), 4, |t| {
                    t.r#type() == VehicleType::VEH_TRAIN
                        && t.z_pos().wrapping_sub(u.v.z_pos()).wrapping_abs() <= 6
                }) {
                    self.road_veh_crash(v);
                    return true;
                }
            }
            part = u.next();
        }

        false
    }

    /// `StartRoadVehSound`.
    #[inline]
    fn start_road_veh_sound(&self, v: VehicleRef) {
        if !play_vehicle_sound(self.vs, v, VehicleSoundEvent::VSE_START, false) {
            let mut s = v.get_engine(self.vs).road_veh_info().sfx();
            if s == SoundID::from(SoundFx::SND_19_DEPARTURE_OLD_RV_1) && (v.tick_counter() & 3) == 0
            {
                s = SoundID::from(SoundFx::SND_1A_DEPARTURE_OLD_RV_2);
            }
            snd_play_vehicle_fx(s, v);
        }
    }

    /// `FindClosestBlockingRoadVeh`.
    #[inline]
    fn find_closest_blocking_road_veh(v: VehicleRef, rvf: &mut RoadVehFindData) {
        const DIST_X: [i8; 8] = [-4, -8, -4, -1, 4, 8, 4, 1];
        const DIST_Y: [i8; 8] = [-4, -1, 4, 8, 4, 1, -4, -8];
        crate::witness::hit(crate::witness::ROAD_VISITORS);

        let x_diff = v.x_pos().wrapping_sub(rvf.x);
        let y_diff = v.y_pos().wrapping_sub(rvf.y);

        /* Not a close Road vehicle when it's not a road vehicle, in the depot, or ourself. */
        if v.r#type() != VehicleType::VEH_ROAD
            || Part::of(v).is_in_depot()
            || rvf.veh.first() == v.first()
        {
            return;
        }

        /* Not close when at a different height or when going in a different direction. */
        if v.z_pos().wrapping_sub(rvf.veh.z_pos()).wrapping_abs() >= 6 || v.direction() != rvf.dir {
            return;
        }

        /* We 'return' the closest vehicle, in distance and then VehicleID as tie-breaker. */
        let diff = x_diff.wrapping_abs().wrapping_add(y_diff.wrapping_abs()) as u32;
        if diff > rvf.best_diff
            || (diff == rvf.best_diff && rvf.best.is_some_and(|best| v.index() > best.index()))
        {
            return;
        }

        let is_close_on_axis = |dist: i32, diff: i32| {
            if dist < 0 {
                return diff > dist && diff <= 0;
            }
            diff < dist && diff >= 0
        };

        if is_close_on_axis(
            i32::from(DIST_X[usize::from(v.direction().to_underlying())]),
            x_diff,
        ) && is_close_on_axis(
            i32::from(DIST_Y[usize::from(v.direction().to_underlying())]),
            y_diff,
        ) {
            rvf.best = Some(v);
            rvf.best_diff = diff;
        }
    }

    /// `RoadVehFindCloseTo`.
    #[inline]
    fn road_veh_find_close_to(
        &self,
        v: Part,
        x: i32,
        y: i32,
        dir: Direction,
        update_blocked_ctr: bool,
    ) -> Option<VehicleRef> {
        let front = v.first();

        if front.reverse_ctr() != 0 {
            return None;
        }

        let mut rvf = RoadVehFindData {
            x,
            y,
            dir,
            veh: v.v,
            best: None,
            best_diff: u32::MAX,
        };

        if front.state() == crate::roadveh::RoadVehicleStates::RVSB_WORMHOLE.to_underlying() {
            crate::vehicle_func::vehicles_on_tile(self.map(), v.v.tile(), |u| {
                Self::find_closest_blocking_road_veh(u, &mut rvf);
            });
            crate::vehicle_func::vehicles_on_tile(
                self.map(),
                World::new(self.ss).get_other_tunnel_bridge_end(v.v.tile()),
                |u| {
                    Self::find_closest_blocking_road_veh(u, &mut rvf);
                },
            );
        } else {
            crate::vehicle_func::vehicles_near_tile_xy(x, y, 8, |u| {
                Self::find_closest_blocking_road_veh(u, &mut rvf);
            });
        }

        /* This code protects a roadvehicle from being blocked for ever
         * If more than 1480 / 74 days a road vehicle is blocked, it will
         * drive just through it. The ultimate backup-code of TTD.
         * It can be disabled. */
        if rvf.best_diff == u32::MAX {
            front.set_blocked_ctr(0);
            return None;
        }

        if update_blocked_ctr {
            front.set_blocked_ctr(front.blocked_ctr().wrapping_add(1));
            if front.blocked_ctr() > 1480 {
                return None;
            }
        }

        /* RoadVehicle::From */
        let best = rvf.best;
        native_assert!(self.assertions() => best.is_some_and(|best| best.r#type() == VehicleType::VEH_ROAD));
        best
    }

    /// A road vehicle arrives at a station. If it is the first time, create a news item.
    #[inline]
    fn road_veh_arrives_at(&self, v: Part, st: StationHandle) {
        if crate::road_stop::is_bus(v.v) {
            /* Check if station was ever visited before */
            if base_station_base::had_vehicle_of_type(st.st) & StationHadVehicleOfType::HVOT_BUS
                == StationHadVehicleOfType::HVOT_NONE
            {
                base_station_base::set_had_vehicle_of_type(
                    st.st,
                    base_station_base::had_vehicle_of_type(st.st)
                        | StationHadVehicleOfType::HVOT_BUS,
                );
                add_vehicle_news_item(
                    &get_encoded_string(
                        if road_type_is_road(v.v.roadtype()) {
                            STR_NEWS_FIRST_BUS_ARRIVAL
                        } else {
                            STR_NEWS_FIRST_PASSENGER_TRAM_ARRIVAL
                        },
                        &[Integer(u64::from(st.index().base()))],
                    ),
                    if v.v.owner() == service!(self.ss.local_company)() {
                        NewsType::ArrivalCompany
                    } else {
                        NewsType::ArrivalOther
                    },
                    v.v.index(),
                    st.index(),
                );
                crate::ai::new_event(
                    v.v.owner(),
                    &ScriptEvent::station_first_vehicle(st.index(), v.v.index()),
                );
                crate::game::new_event(&ScriptEvent::station_first_vehicle(
                    st.index(),
                    v.v.index(),
                ));
            }
        } else {
            /* Check if station was ever visited before */
            if base_station_base::had_vehicle_of_type(st.st) & StationHadVehicleOfType::HVOT_TRUCK
                == StationHadVehicleOfType::HVOT_NONE
            {
                base_station_base::set_had_vehicle_of_type(
                    st.st,
                    base_station_base::had_vehicle_of_type(st.st)
                        | StationHadVehicleOfType::HVOT_TRUCK,
                );
                add_vehicle_news_item(
                    &get_encoded_string(
                        if road_type_is_road(v.v.roadtype()) {
                            STR_NEWS_FIRST_TRUCK_ARRIVAL
                        } else {
                            STR_NEWS_FIRST_CARGO_TRAM_ARRIVAL
                        },
                        &[Integer(u64::from(st.index().base()))],
                    ),
                    if v.v.owner() == service!(self.ss.local_company)() {
                        NewsType::ArrivalCompany
                    } else {
                        NewsType::ArrivalOther
                    },
                    v.v.index(),
                    st.index(),
                );
                crate::ai::new_event(
                    v.v.owner(),
                    &ScriptEvent::station_first_vehicle(st.index(), v.v.index()),
                );
                crate::game::new_event(&ScriptEvent::station_first_vehicle(
                    st.index(),
                    v.v.index(),
                ));
            }
        }
    }

    /// This function looks at the vehicle and updates its speed (`cur_speed` and
    /// `subspeed`) variables. Furthermore, it returns the distance that the vehicle can drive
    /// this tick. `Vehicle::GetAdvanceDistance()` determines the distance to drive before
    /// moving a step on the map.
    #[inline]
    fn update_speed(&self, v: Part) -> i32 {
        match settings_game().vehicle.roadveh_acceleration_model.get() {
            AccelerationModel::AM_ORIGINAL => crate::ground_vehicle::do_update_speed(
                v.v,
                if v.overtaking() != 0 { 512 } else { 256 },
                0,
                get_current_max_speed(|| self.world(), v),
            ) as i32,

            AccelerationModel::AM_REALISTIC => {
                let accel = self
                    .get_acceleration(v)
                    .wrapping_add(if v.overtaking() != 0 { 256 } else { 0 });
                let min_speed =
                    if crate::ground_vehicle::get_acceleration_status_owned(v.v, v.ground())
                        == crate::ground_vehicle::AccelStatus::AS_BRAKE
                    {
                        0
                    } else {
                        4
                    };
                crate::ground_vehicle::do_update_speed(
                    v.v,
                    accel as u32,
                    min_speed,
                    get_current_max_speed(|| self.world(), v),
                ) as i32
            }
            _ => crate::services_assert::not_reached(),
        }
    }

    /// `RoadVehGetNewDirection`.
    #[inline]
    fn road_veh_get_new_direction(v: VehicleRef, x: i32, y: i32) -> Direction {
        const ROADVEH_NEW_DIR: [Direction; 11] = [
            Direction::DIR_N,
            Direction::DIR_NW,
            Direction::DIR_W,
            Direction::INVALID_DIR,
            Direction::DIR_NE,
            Direction::DIR_N,
            Direction::DIR_SW,
            Direction::INVALID_DIR,
            Direction::DIR_E,
            Direction::DIR_SE,
            Direction::DIR_S,
        ];

        let x = x.wrapping_sub(v.x_pos()).wrapping_add(1);
        let y = y.wrapping_sub(v.y_pos()).wrapping_add(1);

        if x as u32 > 2 || y as u32 > 2 {
            return v.direction();
        }
        ROADVEH_NEW_DIR[(y * 4 + x) as usize]
    }

    /// `RoadVehGetSlidingDirection`.
    #[inline]
    fn road_veh_get_sliding_direction(v: VehicleRef, x: i32, y: i32) -> Direction {
        let new_dir = Self::road_veh_get_new_direction(v, x, y);
        let old_dir = v.direction();

        if new_dir == old_dir {
            return old_dir;
        }
        let delta = if dir_difference(new_dir, old_dir) > DirDiff::DIRDIFF_REVERSE {
            DirDiff::DIRDIFF_45LEFT
        } else {
            DirDiff::DIRDIFF_45RIGHT
        };
        change_dir(old_dir, delta)
    }

    /// Check if overtaking is possible on a piece of track. Returns true if we have to
    /// abort overtaking.
    #[inline]
    fn check_road_blocked_for_overtaking(&self, od: &OvertakeData) -> bool {
        if !self
            .world()
            .has_tile_any_road_type(od.tile, od.v.v.compatible_roadtypes())
        {
            return true;
        }
        let ts = self.get_road_vehicle_track_status(od.v.v, od.tile);
        let trackdirbits = track_status_to_trackdir_bits(ts);
        let red_signals = track_status_to_red_signals(ts); // barred level crossing
        let trackbits = trackdir_bits_to_track_bits(trackdirbits);

        /* Track does not continue along overtaking direction || track has junction || levelcrossing is barred */
        if !crate::bitmath_func::has_bit(trackdirbits.to_underlying(), od.trackdir.to_underlying())
            || (trackbits & !TrackBits::TRACK_BIT_CROSS) != TrackBits::TRACK_BIT_NONE
            || red_signals != TrackdirBits::TRACKDIR_BIT_NONE
        {
            return true;
        }

        /* Are there more vehicles on the tile except the two vehicles involved in overtaking */
        crate::vehicle_func::has_vehicle_on_tile(self.map(), od.tile, |v| {
            v.r#type() == VehicleType::VEH_ROAD && v.first() == v && v != od.u && v != od.v.v
        })
    }

    /// `RoadVehCheckOvertake`.
    #[inline]
    fn road_veh_check_overtake(&self, v: Part, u: Part) {
        /* Trams can't overtake other trams */
        if road_type_is_tram(v.v.roadtype()) {
            return;
        }

        /* Don't overtake in stations */
        if self.world().is_tile_type(v.v.tile(), TileType::MP_STATION)
            || self.world().is_tile_type(u.v.tile(), TileType::MP_STATION)
        {
            return;
        }

        /* For now, articulated road vehicles can't overtake anything. */
        if v.v.has_articulated_part() {
            return;
        }

        /* Vehicles are not driving in same direction || direction is not a diagonal direction */
        if v.v.direction() != u.v.direction() || (v.v.direction().to_underlying() & 1) == 0 {
            return;
        }

        /* Check if vehicle is in a road stop, depot, tunnel or bridge or not on a straight road */
        if v.state() >= crate::roadveh::RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying()
            || !is_straight_road_trackdir(Trackdir::from_underlying(
                v.state() & RoadVehicleStates::RVSB_TRACKDIR_MASK.to_underlying(),
            ))
        {
            return;
        }

        /* Can't overtake a vehicle that is moving faster than us. If the vehicle in front is
         * accelerating, take the maximum speed for the comparison, else the current speed.
         * Original acceleration always accelerates, so always use the maximum speed. */
        let u_speed = if settings_game().vehicle.roadveh_acceleration_model.get()
            == AccelerationModel::AM_ORIGINAL
            || self.get_acceleration(u) > 0
        {
            get_current_max_speed(|| self.world(), u)
        } else {
            i32::from(u.v.cur_speed())
        };
        if u_speed >= get_current_max_speed(|| self.world(), v)
            && !u.v.vehstatus().test(VehState::Stopped)
            && u.v.cur_speed() != 0
        {
            return;
        }

        let trackdir = diag_dir_to_diag_trackdir(dir_to_diag_dir(v.v.direction()));

        /* Are the current and the next tile suitable for overtaking?
         *  - Does the track continue along od.trackdir
         *  - No junctions
         *  - No barred levelcrossing
         *  - No other vehicles in the way
         */
        let mut od = OvertakeData {
            u: u.v,
            v,
            tile: v.v.tile(),
            trackdir,
        };
        if self.check_road_blocked_for_overtaking(&od) {
            return;
        }

        od.tile = v.v.tile()
            + self
                .map()
                .tile_offs_by_diag_dir(dir_to_diag_dir(v.v.direction()));
        if self.check_road_blocked_for_overtaking(&od) {
            return;
        }

        /* When the vehicle in front of us is stopped we may only take
         * half the time to pass it than when the vehicle is moving. */
        v.set_overtaking_ctr(
            if od.u.cur_speed() == 0 || od.u.vehstatus().test(VehState::Stopped) {
                RV_OVERTAKE_TIMEOUT / 2
            } else {
                0
            },
        );
        v.set_overtaking(RoadVehicleStates::RVSB_DRIVE_SIDE.to_underlying());
    }

    /// `RoadZPosAffectSpeed`.
    #[inline]
    fn road_z_pos_affect_speed(v: Part, old_z: i32) {
        if old_z == v.v.z_pos()
            || settings_game().vehicle.roadveh_acceleration_model.get()
                != AccelerationModel::AM_ORIGINAL
        {
            return;
        }

        if old_z < v.v.z_pos() {
            v.v.set_cur_speed((i32::from(v.v.cur_speed()) * 232 / 256) as u16); // slow down by ~10%
        } else {
            let spd = v.v.cur_speed().wrapping_add(2);
            if spd <= v.v.gcache().cached_max_track_speed() {
                v.v.set_cur_speed(spd);
            }
        }
    }

    /// `PickRandomBit`.
    #[inline]
    fn pick_random_bit(mut bits: u32) -> u32 {
        let mut i = 0;
        let mut num = random_func::random_range(bits.count_ones());

        while (bits & 1) == 0 || {
            num = num.wrapping_sub(1);
            num as i32 >= 0
        } {
            bits >>= 1;
            i += 1;
        }
        i
    }

    /// Returns direction to for a road vehicle to take or `INVALID_TRACKDIR` if the
    /// direction is currently blocked. `v` is the vehicle to do the pathfinding for, `tile`
    /// the tile where to start the pathfinding and `enterdir` the direction the vehicle
    /// enters the tile from.
    #[inline]
    fn road_find_path_to_dest(
        &self,
        v: Part,
        tile: TileIndex,
        enterdir: DiagDirection,
    ) -> Trackdir {
        let mut path_found = true;

        let ts = self.get_road_vehicle_track_status(v.v, tile);
        let red_signals = track_status_to_red_signals(ts); // crossing
        let mut trackdirs = track_status_to_trackdir_bits(ts);

        if self.world().is_tile_type(tile, TileType::MP_ROAD) {
            if self.world().is_road_depot(tile)
                && (!self.world().is_tile_owner(tile, v.v.owner())
                    || self.world().get_road_depot_direction(tile) == enterdir)
            {
                /* Road depot owned by another company or with the wrong orientation */
                trackdirs = TrackdirBits::TRACKDIR_BIT_NONE;
            }
        } else if self.world().is_tile_type(tile, TileType::MP_STATION)
            && self.world().is_bay_road_stop_tile(tile)
        {
            /* Standard road stop (drive-through stops are treated as normal road) */

            if !self.world().is_tile_owner(tile, v.v.owner())
                || self.world().get_bay_road_stop_dir(tile) == enterdir
                || v.v.has_articulated_part()
            {
                /* different station owner or wrong orientation or the vehicle has articulated parts */
                trackdirs = TrackdirBits::TRACKDIR_BIT_NONE;
            } else {
                /* Our station */
                let rstype = if crate::road_stop::is_bus(v.v) {
                    RoadStopType::Bus
                } else {
                    RoadStopType::Truck
                };

                if self.world().get_road_stop_type(tile) != rstype {
                    /* Wrong station type */
                    trackdirs = TrackdirBits::TRACKDIR_BIT_NONE;
                } else {
                    /* Proper station type, check if there is free loading bay */
                    if !settings_game().pf.roadveh_queue.get()
                        && self.world().is_bay_road_stop_tile(tile)
                        && !crate::road_stop::has_free_bay(crate::road_stop::get_by_tile(
                            self.ss, tile, rstype,
                        ))
                    {
                        /* Station is full and RV queuing is off */
                        trackdirs = TrackdirBits::TRACKDIR_BIT_NONE;
                    }
                }
            }
        }
        /* The above lookups should be moved to GetTileTrackStatus in the
         * future, but that requires more changes to the pathfinder and other
         * stuff, probably even more arguments to GTTS.
         */

        /* Remove tracks unreachable from the enter dir */
        trackdirs &= diagdir_reaches_trackdirs(enterdir);
        let best_track = 'found_best_track: {
            if trackdirs == TrackdirBits::TRACKDIR_BIT_NONE {
                /* If vehicle expected a path, it no longer exists, so invalidate it. */
                if !v.path_empty() {
                    v.path_clear();
                }
                /* No reachable tracks, so we'll reverse */
                break 'found_best_track ROAD_REVERSE_TABLE[usize::from(enterdir.to_underlying())];
            }

            if v.reverse_ctr() != 0 {
                let mut reverse = true;
                if road_type_is_tram(v.v.roadtype()) {
                    /* Trams may only reverse on a tile if it contains at least the straight
                     * trackbits or when it is a valid turning tile (i.e. one roadbit) */
                    let rb = self
                        .world()
                        .get_any_road_bits(tile, RoadTramType::RTT_TRAM, false);
                    let straight = crate::road_func::axis_to_road_bits(diag_dir_to_axis(enterdir));
                    reverse = ((rb & straight) == straight)
                        || (rb == crate::road_func::diag_dir_to_road_bits(enterdir));
                }
                if reverse {
                    v.set_reverse_ctr(0);
                    if v.v.tile() != tile {
                        break 'found_best_track ROAD_REVERSE_TABLE
                            [usize::from(enterdir.to_underlying())];
                    }
                }
            }

            let desttile = v.v.dest_tile();
            if desttile == TileIndex::from_base(0) {
                /* We've got no destination, pick a random track */
                break 'found_best_track Trackdir::from_underlying(
                    Self::pick_random_bit(u32::from(trackdirs.to_underlying())) as u8,
                );
            }

            /* Only one track to choose between? */
            if trackdirs.kill_first_bit() == TrackdirBits::TRACKDIR_BIT_NONE {
                if !v.path_empty() && TileIndex::from_base(v.path_back().tile) == tile {
                    /* Vehicle expected a choice here, invalidate its path. */
                    v.path_clear();
                }
                break 'found_best_track Trackdir::from_underlying(
                    crate::bitmath_func::find_first_bit(u64::from(trackdirs.to_underlying())),
                );
            }

            /* Attempt to follow cached path. */
            if !v.path_empty() {
                if TileIndex::from_base(v.path_back().tile) != tile {
                    /* Vehicle didn't expect a choice here, invalidate its path. */
                    v.path_clear();
                } else {
                    let trackdir = Trackdir::from_underlying(v.path_back().trackdir);

                    if crate::bitmath_func::has_bit(
                        trackdirs.to_underlying(),
                        trackdir.to_underlying(),
                    ) {
                        v.path_pop_back();
                        break 'found_best_track trackdir;
                    }

                    /* Vehicle expected a choice which is no longer available. */
                    v.path_clear();
                }
            }

            // SAFETY: The live road vehicle and its road owner; no service reenters either.
            let best_track = unsafe {
                crate::road_yapf::yapf_road_vehicle_choose_track(
                    self.ss,
                    v.v,
                    v.s.as_ptr(),
                    tile,
                    enterdir,
                    trackdirs,
                    &mut path_found,
                )
            };

            crate::vehicle::lifecycle::handle_pathfinding_result(v.v, path_found, self.vs);

            best_track
        };

        if crate::bitmath_func::has_bit(red_signals.to_underlying(), best_track.to_underlying()) {
            return Trackdir::INVALID_TRACKDIR;
        }

        best_track
    }

    /// `RoadVehLeaveDepot`.
    #[inline]
    fn road_veh_leave_depot(&self, v: Part, first: bool) -> bool {
        /* Don't leave unless v and following wagons are in the depot. */
        let mut part = Some(v);
        while let Some(u) = part {
            if u.state() != crate::roadveh::RoadVehicleStates::RVSB_IN_DEPOT.to_underlying()
                || u.v.tile() != v.v.tile()
            {
                return false;
            }
            part = u.next();
        }

        let dir = self.world().get_road_depot_direction(v.v.tile());
        v.v.set_direction(diag_dir_to_dir(dir));

        let tdir = diag_dir_to_diag_trackdir(dir);
        let rdp = Self::road_drive_entry(
            get_road_tram_type(v.v.roadtype()),
            (usize::from(settings_game().vehicle.road_side.get())
                << RoadVehicleStates::RVS_DRIVE_SIDE.to_underlying())
                + usize::from(tdir.to_underlying()),
            usize::from(RVC_DEPOT_START_FRAME),
        );

        let x = (self.map().tile_x(v.v.tile()) * TILE_SIZE + u32::from(rdp.x & 0xF)) as i32;
        let y = (self.map().tile_y(v.v.tile()) * TILE_SIZE + u32::from(rdp.y & 0xF)) as i32;

        if first {
            /* We are leaving a depot, but have to go to the exact same one; re-enter */
            if v.v.current_order().is_type(OrderType::OT_GOTO_DEPOT)
                && v.v.tile() == v.v.dest_tile()
            {
                crate::vehicle::visits::enter_depot(v.v, self.vs.visits());
                return true;
            }

            if self
                .road_veh_find_close_to(v, x, y, v.v.direction(), false)
                .is_some()
            {
                return true;
            }

            maintenance::vehicle_service_in_depot(v.v, self.vs);
            crate::orders::leave_unbunching_depot(v.v);

            self.start_road_veh_sound(v.v);

            /* Vehicle is about to leave a depot */
            v.v.set_cur_speed(0);
        }

        v.v.set_vehstatus(v.v.vehstatus().reset(VehState::Hidden));
        v.set_state(tdir.to_underlying());
        v.set_frame(RVC_DEPOT_START_FRAME);

        v.v.set_x_pos(x);
        v.v.set_y_pos(y);
        self.update_position(v.v);
        self.update_inclination(v, true, true);

        crate::window_func::invalidate_window_data(
            crate::window_type::WindowClass::WC_VEHICLE_DEPOT,
            crate::window_type::WindowNumber::from(v.v.tile()),
            0,
            false,
        );

        true
    }

    /// `FollowPreviousRoadVehicle`.
    #[inline]
    fn follow_previous_road_vehicle(
        &self,
        v: Part,
        prev: Part,
        tile: TileIndex,
        entry_dir: DiagDirection,
        already_reversed: bool,
    ) -> Trackdir {
        if prev.v.tile() == v.v.tile() && !already_reversed {
            /* If the previous vehicle is on the same tile as this vehicle is
             * then it must have reversed. */
            return ROAD_REVERSE_TABLE[usize::from(entry_dir.to_underlying())];
        }

        let prev_state = prev.state();
        let mut dir;

        if prev_state == crate::roadveh::RoadVehicleStates::RVSB_WORMHOLE.to_underlying()
            || prev_state == crate::roadveh::RoadVehicleStates::RVSB_IN_DEPOT.to_underlying()
        {
            let mut diag_dir = DiagDirection::INVALID_DIAGDIR;

            if self.world().is_tile_type(tile, TileType::MP_TUNNELBRIDGE) {
                diag_dir = self.world().get_tunnel_bridge_direction(tile);
            } else if self.world().is_road_depot_tile(tile) {
                diag_dir = reverse_diag_dir(self.world().get_road_depot_direction(tile));
            }

            if diag_dir == DiagDirection::INVALID_DIAGDIR {
                return Trackdir::INVALID_TRACKDIR;
            }
            dir = diag_dir_to_diag_trackdir(diag_dir);
        } else if already_reversed
            && (prev.v.tile() != tile
                || (prev_state < Trackdir::TRACKDIR_END.to_underlying()
                    && is_reversing_road_trackdir(Trackdir::from_underlying(prev_state))))
        {
            /*
             * The vehicle has reversed, but did not go straight back.
             * It immediately turn onto another tile. This means that
             * the roadstate of the previous vehicle cannot be used
             * as the direction we have to go with this vehicle.
             *
             * Next table is build in the following way:
             *  - first row for when the vehicle in front went to the northern or
             *    western tile, second for southern and eastern.
             *  - columns represent the entry direction.
             *  - cell values are determined by the Trackdir one has to take from
             *    the entry dir (column) to the tile in north or south by only
             *    going over the trackdirs used for turning 90 degrees, i.e.
             *    TRACKDIR_{UPPER,RIGHT,LOWER,LEFT}_{N,E,S,W}.
             */
            let north = if prev.v.tile() != tile {
                prev.v.tile() < tile
            } else {
                prev_state == Trackdir::TRACKDIR_RVREV_NW.to_underlying()
                    || prev_state == Trackdir::TRACKDIR_RVREV_NE.to_underlying()
            };
            const REVERSED_TURN_LOOKUP: [[Trackdir; 4]; 2] = [
                [
                    Trackdir::TRACKDIR_UPPER_W,
                    Trackdir::TRACKDIR_RIGHT_N,
                    Trackdir::TRACKDIR_LEFT_N,
                    Trackdir::TRACKDIR_UPPER_E,
                ],
                [
                    Trackdir::TRACKDIR_RIGHT_S,
                    Trackdir::TRACKDIR_LOWER_W,
                    Trackdir::TRACKDIR_LOWER_E,
                    Trackdir::TRACKDIR_LEFT_S,
                ],
            ];
            dir = REVERSED_TURN_LOOKUP[usize::from(!north)]
                [usize::from(reverse_diag_dir(entry_dir).to_underlying())];
        } else if crate::bitmath_func::has_bit(
            prev_state,
            crate::roadveh::RoadVehicleStates::RVS_IN_DT_ROAD_STOP.to_underlying(),
        ) {
            dir = Trackdir::from_underlying(
                prev_state & RoadVehicleStates::RVSB_ROAD_STOP_TRACKDIR_MASK.to_underlying(),
            );
        } else if prev_state < Trackdir::TRACKDIR_END.to_underlying() {
            dir = Trackdir::from_underlying(prev_state);
        } else {
            return Trackdir::INVALID_TRACKDIR;
        }

        /* Do some sanity checking. */
        const REQUIRED_ROADBITS: [RoadBits; 8] = [
            RoadBits::ROAD_X,
            RoadBits::ROAD_Y,
            RoadBits::ROAD_NW.union(RoadBits::ROAD_NE),
            RoadBits::ROAD_SW.union(RoadBits::ROAD_SE),
            RoadBits::ROAD_NW.union(RoadBits::ROAD_SW),
            RoadBits::ROAD_NE.union(RoadBits::ROAD_SE),
            RoadBits::ROAD_X,
            RoadBits::ROAD_Y,
        ];
        let required = REQUIRED_ROADBITS[usize::from(dir.to_underlying() & 0x07)];

        if (required
            & self
                .world()
                .get_any_road_bits(tile, get_road_tram_type(v.v.roadtype()), true))
            == RoadBits::ROAD_NONE
        {
            dir = Trackdir::INVALID_TRACKDIR;
        }

        dir
    }

    /// Can a tram track build without destruction on the given tile? `c` is the company
    /// that would be building the tram tracks, `t` the tile to build on, `rt` the tram type
    /// to build and `r` the road bits needed.
    #[inline]
    fn can_build_tram_track_on_tile(
        &self,
        c: Owner,
        t: TileIndex,
        rt: RoadType,
        r: RoadBits,
    ) -> bool {
        let road = service!(self.l.build_road_context)(self.road);
        // SAFETY: The leaf constructed a live native stack context and results in the slot.
        unsafe {
            let context = &*road;
            /* The 'current' company is not necessarily the owner of the vehicle. */
            let cur_company = current_company();
            set_current_company(c);

            context.do_build(
                crate::command_type::DoCommandFlags::from_element(
                    crate::command_type::DoCommandFlag::NoWater,
                ),
                t,
                r,
                rt,
                crate::road_type::DisallowedRoadDirections::DRD_NONE,
                crate::town_type::TownID::Invalid,
            );

            set_current_company(cur_company);
            let succeeded = context.succeeded();
            crate::witness::hit(if succeeded {
                crate::witness::ROAD_TRAM_BUILD
            } else {
                crate::witness::ROAD_TRAM_REFUSED
            });
            succeeded
        }
    }

    /// `IndividualRoadVehicleController`.
    #[inline]
    fn individual_road_vehicle_controller(&self, v: Part, prev: Option<Part>) -> bool {
        if v.overtaking() != 0 {
            if self.world().is_tile_type(v.v.tile(), TileType::MP_STATION) {
                /* Force us to be not overtaking! */
                v.set_overtaking(0);
            } else {
                v.set_overtaking_ctr(v.overtaking_ctr().wrapping_add(1));
                if v.overtaking_ctr() >= RV_OVERTAKE_TIMEOUT {
                    /* If overtaking just aborts at a random moment, we can have a out-of-bound problem,
                     *  if the vehicle started a corner. To protect that, only allow an abort of
                     *  overtake if we are on straight roads */
                    if v.state()
                        < crate::roadveh::RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying()
                        && is_straight_road_trackdir(Trackdir::from_underlying(v.state()))
                    {
                        v.set_overtaking(0);
                    }
                }
            }
        }

        /* If this vehicle is in a depot and we've reached this point it must be
         * one of the articulated parts. It will stay in the depot until activated
         * by the previous vehicle in the chain when it gets to the right place. */
        if v.is_in_depot() {
            return true;
        }

        if v.state() == crate::roadveh::RoadVehicleStates::RVSB_WORMHOLE.to_underlying() {
            /* Vehicle is entering a depot or is on a bridge or in a tunnel */
            let gp = crate::vehicle::get_new_vehicle_pos(v.v, self.map());

            if v.v.is_front_engine() {
                if let Some(u) = self.road_veh_find_close_to(v, gp.x, gp.y, v.v.direction(), true) {
                    v.v.set_cur_speed(u.first().cur_speed());
                    return false;
                }
            }

            if self
                .world()
                .is_tile_type(gp.new_tile, TileType::MP_TUNNELBRIDGE)
                && self
                    .vehicle_enter_tile(v.v, gp.new_tile, gp.x, gp.y)
                    .test(VehicleEnterTileState::EnteredWormhole)
            {
                /* Vehicle has just entered a bridge or tunnel */
                v.v.set_x_pos(gp.x);
                v.v.set_y_pos(gp.y);
                self.update_position(v.v);
                self.update_inclination(v, true, true);
                return true;
            }

            v.v.set_x_pos(gp.x);
            v.v.set_y_pos(gp.y);
            self.update_position(v.v);
            if !v.v.vehstatus().test(VehState::Hidden) {
                update_place_on_viewport(v.v, true);
            }
            return true;
        }

        /* Get move position data for next frame.
         * For a drive-through road stop use 'straight road' move data.
         * In this case v->state is masked to give the road stop entry direction. */
        let rd = Self::road_drive_entry(
            get_road_tram_type(v.v.roadtype()),
            (usize::from(
                if crate::bitmath_func::has_bit(
                    v.state(),
                    crate::roadveh::RoadVehicleStates::RVS_IN_DT_ROAD_STOP.to_underlying(),
                ) {
                    v.state() & RoadVehicleStates::RVSB_ROAD_STOP_TRACKDIR_MASK.to_underlying()
                } else {
                    v.state()
                },
            ) + (usize::from(settings_game().vehicle.road_side.get())
                << RoadVehicleStates::RVS_DRIVE_SIDE.to_underlying()))
                ^ usize::from(v.overtaking()),
            usize::from(v.frame()) + 1,
        );

        if rd.x & RDE_NEXT_TILE != 0 {
            let mut tile = v.v.tile()
                + self
                    .map()
                    .tile_offs_by_diag_dir(DiagDirection::from_underlying(rd.x & 3));
            let mut dir;

            if v.v.is_front_engine() {
                /* If this is the front engine, look for the right path. */
                if self
                    .world()
                    .has_tile_any_road_type(tile, v.v.compatible_roadtypes())
                {
                    dir = self.road_find_path_to_dest(
                        v,
                        tile,
                        DiagDirection::from_underlying(rd.x & 3),
                    );
                } else {
                    dir = ROAD_REVERSE_TABLE[usize::from(rd.x & 3)];
                }
            } else {
                dir = self.follow_previous_road_vehicle(
                    v,
                    previous_part(prev),
                    tile,
                    DiagDirection::from_underlying(rd.x & 3),
                    false,
                );
            }

            if dir == Trackdir::INVALID_TRACKDIR {
                if !v.v.is_front_engine() {
                    crate::error_func::fatal_error("Disconnecting road vehicle.");
                }
                v.v.set_cur_speed(0);
                return false;
            }

            loop {
                // again:
                let mut start_frame = RVC_DEFAULT_START_FRAME;
                if is_reversing_road_trackdir(dir) {
                    /* When turning around we can't be overtaking. */
                    v.set_overtaking(0);

                    /* Turning around */
                    if road_type_is_tram(v.v.roadtype()) {
                        /* Determine the road bits the tram needs to be able to turn around
                         * using the 'big' corner loop. */
                        let needed = tram_turn_around_needed(dir);
                        if v.v
                            .previous()
                            .is_some_and(|previous| previous.tile() == tile)
                            || (v.v.is_front_engine()
                                && self.world().is_normal_road_tile(tile)
                                && !self.world().has_road_works(tile)
                                && self
                                    .world()
                                    .has_tile_any_road_type(tile, v.v.compatible_roadtypes())
                                && (needed
                                    & self.world().get_road_bits(tile, RoadTramType::RTT_TRAM))
                                    != RoadBits::ROAD_NONE)
                        {
                            /*
                             * Taking the 'big' corner for trams only happens when:
                             * - The previous vehicle in this (articulated) tram chain is
                             *   already on the 'next' tile, we just follow them regardless of
                             *   anything. When it is NOT on the 'next' tile, the tram started
                             *   doing a reversing turn when the piece of tram track on the next
                             *   tile did not exist yet. Do not use the big tram loop as that is
                             *   going to cause the tram to split up.
                             * - Or the front of the tram can drive over the next tile.
                             */
                        } else if !v.v.is_front_engine()
                            || !self.can_build_tram_track_on_tile(
                                v.v.owner(),
                                tile,
                                v.v.roadtype(),
                                needed,
                            )
                            || ((!needed
                                & self.world().get_any_road_bits(
                                    v.v.tile(),
                                    RoadTramType::RTT_TRAM,
                                    false,
                                ))
                                == RoadBits::ROAD_NONE)
                        {
                            /*
                             * Taking the 'small' corner for trams only happens when:
                             * - We are not the from vehicle of an articulated tram.
                             * - Or when the company cannot build on the next tile.
                             *
                             * The 'small' corner means that the vehicle is on the end of a
                             * tram track and needs to start turning there. To do this properly
                             * the tram needs to start at an offset in the tram turning 'code'
                             * for 'big' corners. It furthermore does not go to the next tile,
                             * so that needs to be fixed too.
                             */
                            tile = v.v.tile();
                            start_frame = RVC_TURN_AROUND_START_FRAME_SHORT_TRAM;
                        } else {
                            /* The company can build on the next tile, so wait till they do. */
                            v.v.set_cur_speed(0);
                            return false;
                        }
                    } else if self.world().is_normal_road_tile(v.v.tile())
                        && self.world().get_disallowed_road_directions(v.v.tile())
                            != crate::road_type::DisallowedRoadDirections::DRD_NONE
                    {
                        v.v.set_cur_speed(0);
                        return false;
                    } else {
                        tile = v.v.tile();
                    }
                }

                /* Get position data for first frame on the new tile */
                let rdp = Self::road_drive_entry(
                    get_road_tram_type(v.v.roadtype()),
                    (usize::from(dir.to_underlying())
                        + (usize::from(settings_game().vehicle.road_side.get())
                            << RoadVehicleStates::RVS_DRIVE_SIDE.to_underlying()))
                        ^ usize::from(v.overtaking()),
                    usize::from(start_frame),
                );

                let x = (self.map().tile_x(tile) * TILE_SIZE + u32::from(rdp.x)) as i32;
                let y = (self.map().tile_y(tile) * TILE_SIZE + u32::from(rdp.y)) as i32;

                let new_dir = Self::road_veh_get_sliding_direction(v.v, x, y);
                if v.v.is_front_engine() {
                    if let Some(u) = self.road_veh_find_close_to(v, x, y, new_dir, true) {
                        v.v.set_cur_speed(u.first().cur_speed());
                        /* We might be blocked, prevent pathfinding rerun as we already know where we are heading to. */
                        v.path_emplace_back(dir, tile);
                        return false;
                    }
                }

                let vets = self.vehicle_enter_tile(v.v, tile, x, y);
                if vets.test(VehicleEnterTileState::CannotEnter) {
                    if !self.world().is_tile_type(tile, TileType::MP_TUNNELBRIDGE) {
                        v.v.set_cur_speed(0);
                        return false;
                    }
                    /* Try an about turn to re-enter the previous tile */
                    dir = ROAD_REVERSE_TABLE[usize::from(rd.x & 3)];
                    continue;
                }

                if is_inside_mm(
                    usize::from(v.state()),
                    usize::from(
                        crate::roadveh::RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying(),
                    ),
                    usize::from(RoadVehicleStates::RVSB_IN_DT_ROAD_STOP_END.to_underlying()),
                ) && self.world().is_tile_type(v.v.tile(), TileType::MP_STATION)
                {
                    if is_reversing_road_trackdir(dir)
                        && is_inside_mm(
                            usize::from(v.state()),
                            usize::from(
                                crate::roadveh::RoadVehicleStates::RVSB_IN_ROAD_STOP
                                    .to_underlying(),
                            ),
                            usize::from(RoadVehicleStates::RVSB_IN_ROAD_STOP_END.to_underlying()),
                        )
                    {
                        /* New direction is trying to turn vehicle around.
                         * We can't turn at the exit of a road stop so wait.*/
                        v.v.set_cur_speed(0);
                        return false;
                    }

                    /* If we are a drive through road stop and the next tile is of
                     * the same road stop and the next tile isn't this one (i.e. we
                     * are not reversing), then keep the reservation and state.
                     * This way we will not be shortly unregister from the road
                     * stop. It also makes it possible to load when on the edge of
                     * two road stops; otherwise you could get vehicles that should
                     * be loading but are not actually loading. */
                    if self.world().is_drive_through_stop_tile(v.v.tile())
                        && crate::road_stop::is_drive_through_road_stop_continuation(
                            self.ss,
                            v.v.tile(),
                            tile,
                        )
                        && v.v.tile() != tile
                    {
                        /* So, keep 'our' state */
                        dir = Trackdir::from_underlying(v.state());
                    } else if self.world().asserted({
                        let vehicle_tile = v.v.tile();
                        move |m| crate::station_map::is_station_road_stop(m, vehicle_tile)
                    }) {
                        /* We're not continuing our drive through road stop, so leave. */
                        // SAFETY: A live front owner; no owner access spans the stop update.
                        unsafe { crate::road_stop::leave_vehicle(self.ss, v.v, v.s.as_ptr()) };
                    }
                }

                if !vets.test(VehicleEnterTileState::EnteredWormhole) {
                    let old_tile = v.v.tile();

                    v.v.set_tile(tile);
                    v.set_state(dir.to_underlying());
                    v.set_frame(start_frame);
                    let rtt = get_road_tram_type(v.v.roadtype());
                    if self.world().get_road_type(old_tile, rtt)
                        != self.world().get_road_type(tile, rtt)
                    {
                        if v.v.is_front_engine() {
                            self.road_veh_update_cache(v, false);
                        }
                        crate::ground_vehicle::cargo_changed(self.gs.physics, v.v.first());
                    }
                }
                if new_dir != v.v.direction() {
                    v.v.set_direction(new_dir);
                    if settings_game().vehicle.roadveh_acceleration_model.get()
                        == AccelerationModel::AM_ORIGINAL
                    {
                        v.v.set_cur_speed(v.v.cur_speed() - (v.v.cur_speed() >> 2));
                    }
                }
                v.v.set_x_pos(x);
                v.v.set_y_pos(y);
                self.update_position(v.v);
                Self::road_z_pos_affect_speed(v, self.update_inclination(v, true, true));
                return true;
            }
        }

        if rd.x & RDE_TURNED != 0 {
            /* Vehicle has finished turning around, it will now head back onto the same tile */
            let dir;
            let mut turn_around_start_frame = RVC_TURN_AROUND_START_FRAME;

            if road_type_is_tram(v.v.roadtype())
                && !self.world().is_road_depot_tile(v.v.tile())
                && crate::bitmath_func::has_exactly_one_bit(
                    self.world()
                        .get_any_road_bits(v.v.tile(), RoadTramType::RTT_TRAM, true)
                        .to_underlying(),
                )
            {
                /*
                 * The tram is turning around with one tram 'roadbit'. This means that
                 * it is using the 'big' corner 'drive data'. However, to support the
                 * trams to take a small corner, there is a 'turned' marker in the middle
                 * of the turning 'drive data'. When the tram took the long corner, we
                 * will still use the 'big' corner drive data, but we advance it one
                 * frame. We furthermore set the driving direction so the turning is
                 * going to be properly shown.
                 */
                turn_around_start_frame = RVC_START_FRAME_AFTER_LONG_TRAM;
                dir = tram_long_corner_trackdir(rd.x);
            } else if v.v.is_front_engine() {
                /* If this is the front engine, look for the right path. */
                dir = self.road_find_path_to_dest(
                    v,
                    v.v.tile(),
                    DiagDirection::from_underlying(rd.x & 3),
                );
            } else {
                dir = self.follow_previous_road_vehicle(
                    v,
                    previous_part(prev),
                    v.v.tile(),
                    DiagDirection::from_underlying(rd.x & 3),
                    true,
                );
            }

            if dir == Trackdir::INVALID_TRACKDIR {
                v.v.set_cur_speed(0);
                return false;
            }

            let rdp = Self::road_drive_entry(
                get_road_tram_type(v.v.roadtype()),
                (usize::from(settings_game().vehicle.road_side.get())
                    << RoadVehicleStates::RVS_DRIVE_SIDE.to_underlying())
                    + usize::from(dir.to_underlying()),
                usize::from(turn_around_start_frame),
            );

            let x = (self.map().tile_x(v.v.tile()) * TILE_SIZE + u32::from(rdp.x)) as i32;
            let y = (self.map().tile_y(v.v.tile()) * TILE_SIZE + u32::from(rdp.y)) as i32;

            let new_dir = Self::road_veh_get_sliding_direction(v.v, x, y);
            if v.v.is_front_engine() {
                if let Some(u) = self.road_veh_find_close_to(v, x, y, new_dir, true) {
                    v.v.set_cur_speed(u.first().cur_speed());
                    /* We might be blocked, prevent pathfinding rerun as we already know where we are heading to. */
                    v.path_emplace_back(dir, v.v.tile());
                    return false;
                }
            }

            let vets = self.vehicle_enter_tile(v.v, v.v.tile(), x, y);
            if vets.test(VehicleEnterTileState::CannotEnter) {
                v.v.set_cur_speed(0);
                return false;
            }

            v.set_state(dir.to_underlying());
            v.set_frame(turn_around_start_frame);

            if new_dir != v.v.direction() {
                v.v.set_direction(new_dir);
                if settings_game().vehicle.roadveh_acceleration_model.get()
                    == AccelerationModel::AM_ORIGINAL
                {
                    v.v.set_cur_speed(v.v.cur_speed() - (v.v.cur_speed() >> 2));
                }
            }

            v.v.set_x_pos(x);
            v.v.set_y_pos(y);
            self.update_position(v.v);
            Self::road_z_pos_affect_speed(v, self.update_inclination(v, true, true));
            return true;
        }

        /* This vehicle is not in a wormhole and it hasn't entered a new tile. If
         * it's on a depot tile, check if it's time to activate the next vehicle in
         * the chain yet. */
        if v.v.next().is_some() && self.world().is_road_depot_tile(v.v.tile()) {
            if u32::from(v.frame())
                == u32::from(v.v.gcache().cached_veh_length()) + u32::from(RVC_DEPOT_START_FRAME)
            {
                if let Some(next) = v.next() {
                    self.road_veh_leave_depot(next, false);
                }
            }
        }

        /* Calculate new position for the vehicle */
        let x = (v.v.x_pos() & !15) + i32::from(rd.x & 15);
        let y = (v.v.y_pos() & !15) + i32::from(rd.y & 15);

        let new_dir = Self::road_veh_get_sliding_direction(v.v, x, y);

        if v.v.is_front_engine()
            && !is_inside_mm(
                usize::from(v.state()),
                usize::from(crate::roadveh::RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying()),
                usize::from(RoadVehicleStates::RVSB_IN_ROAD_STOP_END.to_underlying()),
            )
        {
            /* Vehicle is not in a road stop.
             * Check for another vehicle to overtake */
            if let Some(u) = self.road_veh_find_close_to(v, x, y, new_dir, true) {
                let u = Part::of(u.first());
                /* There is a vehicle in front overtake it if possible */
                if v.overtaking() == 0 {
                    self.road_veh_check_overtake(v, u);
                }
                if v.overtaking() == 0 {
                    v.v.set_cur_speed(u.v.cur_speed());
                }

                /* In case an RV is stopped in a road stop, why not try to load? */
                if v.v.cur_speed() == 0
                    && is_inside_mm(
                        usize::from(v.state()),
                        usize::from(RoadVehicleStates::RVSB_IN_DT_ROAD_STOP.to_underlying()),
                        usize::from(RoadVehicleStates::RVSB_IN_DT_ROAD_STOP_END.to_underlying()),
                    )
                    && crate::movement::should_stop_at_station(
                        v.v,
                        self.world().get_station_index(v.v.tile()),
                    )
                    && v.v.owner() == self.world().owner(v.v.tile())
                    && !v.v.current_order().is_type(OrderType::OT_LEAVESTATION)
                    && self.world().get_road_stop_type(v.v.tile())
                        == (if crate::road_stop::is_bus(v.v) {
                            RoadStopType::Bus
                        } else {
                            RoadStopType::Truck
                        })
                {
                    let st = station_get_by_tile(v.v.tile());
                    v.v.set_last_station_visited(st.index());
                    self.road_veh_arrives_at(v, st);
                    crate::vehicle::visits::begin_loading(v.v, self.vs.visits());
                    crate::newgrf_roadstop::trigger_road_stop_randomisation(
                        st.base(),
                        v.v.tile(),
                        StationRandomTrigger::VehicleArrives,
                        CargoType::INVALID_CARGO,
                    );
                    crate::newgrf_roadstop::trigger_road_stop_animation(
                        st.base(),
                        v.v.tile(),
                        StationAnimationTrigger::VehicleArrives,
                        CargoType::INVALID_CARGO,
                    );
                }
                return false;
            }
        }

        let old_dir = v.v.direction();
        if new_dir != old_dir {
            v.v.set_direction(new_dir);
            if settings_game().vehicle.roadveh_acceleration_model.get()
                == AccelerationModel::AM_ORIGINAL
            {
                v.v.set_cur_speed(v.v.cur_speed() - (v.v.cur_speed() >> 2));
            }

            /* Delay the vehicle in curves by making it require one additional frame per turning direction (two in total).
             * A vehicle has to spend at least 9 frames on a tile, so the following articulated part can follow.
             * (The following part may only be one tile behind, and the front part is moved before the following ones.)
             * The short (inner) curve has 8 frames, this elongates it to 10. */
            update_viewport(self.vs, v.v, true, true);
            return true;
        }

        /* If the vehicle is in a normal road stop and the frame equals the stop frame OR
         * if the vehicle is in a drive-through road stop and this is the destination station
         * and it's the correct type of stop (bus or truck) and the frame equals the stop frame...
         * (the station test and stop type test ensure that other vehicles, using the road stop as
         * a through route, do not stop) */
        if v.v.is_front_engine()
            && ((is_inside_mm(
                usize::from(v.state()),
                usize::from(crate::roadveh::RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying()),
                usize::from(RoadVehicleStates::RVSB_IN_ROAD_STOP_END.to_underlying()),
            ) && crate::road_data::_ROAD_STOP_STOP_FRAME[usize::from(
                v.state() - crate::roadveh::RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying(),
            ) + (usize::from(
                settings_game().vehicle.road_side.get(),
            )
                << RoadVehicleStates::RVS_DRIVE_SIDE.to_underlying())]
                == v.frame())
                || (is_inside_mm(
                    usize::from(v.state()),
                    usize::from(RoadVehicleStates::RVSB_IN_DT_ROAD_STOP.to_underlying()),
                    usize::from(RoadVehicleStates::RVSB_IN_DT_ROAD_STOP_END.to_underlying()),
                ) && crate::movement::should_stop_at_station(
                    v.v,
                    self.world().get_station_index(v.v.tile()),
                ) && v.v.owner() == self.world().owner(v.v.tile())
                    && self.world().get_road_stop_type(v.v.tile())
                        == (if crate::road_stop::is_bus(v.v) {
                            RoadStopType::Bus
                        } else {
                            RoadStopType::Truck
                        })
                    && v.frame() == RVC_DRIVE_THROUGH_STOP_FRAME))
        {
            let rs = crate::road_stop::at(self.ss, v.v.tile());
            let st = station_get_by_tile(v.v.tile());

            /* Vehicle is at the stop position (at a bay) in a road stop.
             * Note, if vehicle is loading/unloading it has already been handled,
             * so if we get here the vehicle has just arrived or is just ready to leave. */
            if !crate::bitmath_func::has_bit(
                v.state(),
                RoadVehicleStates::RVS_ENTERED_STOP.to_underlying(),
            ) {
                /* Vehicle has arrived at a bay in a road stop */

                if self.world().is_drive_through_stop_tile(v.v.tile()) {
                    let next_tile = self.map().tile_add_by_dir(v.v.tile(), v.v.direction());

                    /* Check if next inline bay is free and has compatible road. */
                    if crate::road_stop::is_drive_through_road_stop_continuation(
                        self.ss,
                        v.v.tile(),
                        next_tile,
                    ) && self
                        .world()
                        .has_tile_any_road_type(next_tile, v.v.compatible_roadtypes())
                    {
                        v.set_frame(v.frame().wrapping_add(1));
                        v.v.set_x_pos(x);
                        v.v.set_y_pos(y);
                        self.update_position(v.v);
                        Self::road_z_pos_affect_speed(v, self.update_inclination(v, true, false));
                        return true;
                    }
                }

                crate::road_stop::set_entrance_busy(rs, false);
                let mut state = v.state();
                crate::bitmath_func::set_bit8(
                    &mut state,
                    RoadVehicleStates::RVS_ENTERED_STOP.to_underlying(),
                );
                v.set_state(state);

                v.v.set_last_station_visited(st.index());

                if self.world().is_drive_through_stop_tile(v.v.tile())
                    || (v.v.current_order().is_type(OrderType::OT_GOTO_STATION)
                        && v.v.current_order().get_destination() == st.index())
                {
                    self.road_veh_arrives_at(v, st);
                    crate::vehicle::visits::begin_loading(v.v, self.vs.visits());
                    crate::newgrf_roadstop::trigger_road_stop_randomisation(
                        st.base(),
                        v.v.tile(),
                        StationRandomTrigger::VehicleArrives,
                        CargoType::INVALID_CARGO,
                    );
                    crate::newgrf_roadstop::trigger_road_stop_animation(
                        st.base(),
                        v.v.tile(),
                        StationAnimationTrigger::VehicleArrives,
                        CargoType::INVALID_CARGO,
                    );
                    return false;
                }
            } else {
                /* Vehicle is ready to leave a bay in a road stop */
                if crate::road_stop::is_entrance_busy(rs) {
                    /* Road stop entrance is busy, so wait as there is nowhere else to go */
                    v.v.set_cur_speed(0);
                    return false;
                }
                if v.v.current_order().is_type(OrderType::OT_LEAVESTATION) {
                    crate::orders::free(v.v);
                }
            }

            if self.world().is_bay_road_stop_tile(v.v.tile()) {
                crate::road_stop::set_entrance_busy(rs, true);
            }

            self.start_road_veh_sound(v.v);
            crate::window_func::set_window_widget_dirty(
                crate::window_type::WindowClass::WC_VEHICLE_VIEW,
                crate::window_type::WindowNumber::from(v.v.index()),
                crate::widgets::WID_VV_START_STOP,
            );
        }

        /* Check tile position conditions - i.e. stop position in depot,
         * entry onto bridge or into tunnel */
        let vets = self.vehicle_enter_tile(v.v, v.v.tile(), x, y);
        if vets.test(VehicleEnterTileState::CannotEnter) {
            v.v.set_cur_speed(0);
            return false;
        }

        if v.v.current_order().is_type(OrderType::OT_LEAVESTATION)
            && self.world().is_drive_through_stop_tile(v.v.tile())
        {
            crate::orders::free(v.v);
        }

        /* Move to next frame unless vehicle arrived at a stop position
         * in a depot or entered a tunnel/bridge */
        if !vets.test(VehicleEnterTileState::EnteredWormhole) {
            v.set_frame(v.frame().wrapping_add(1));
        }
        v.v.set_x_pos(x);
        v.v.set_y_pos(y);
        self.update_position(v.v);
        Self::road_z_pos_affect_speed(v, self.update_inclination(v, false, true));
        true
    }

    /// `RoadVehController`.
    #[inline]
    fn road_veh_controller(&self, v: Part) -> bool {
        /* decrease counters */
        v.v.set_current_order_time(v.v.current_order_time().wrapping_add(1));
        if v.reverse_ctr() != 0 {
            v.set_reverse_ctr(v.reverse_ctr() - 1);
        }

        /* handle crashed */
        if v.v.vehstatus().test(VehState::Crashed) || self.road_veh_check_train_crash(v) {
            return self.road_veh_is_crashed(v);
        }

        /* road vehicle has broken down? */
        if maintenance::handle_breakdown(v.v, self.vs) {
            return true;
        }
        if v.v.vehstatus().test(VehState::Stopped) {
            crate::ground_vehicle::set_last_speed_owned(v.v, v.ground());
            return true;
        }

        let orders = self.vs.orders();
        crate::orders::process_orders(v.v, orders);
        self.vs.handle_loading(v.v, false);

        if v.v.current_order().is_type(OrderType::OT_LOADING) {
            return true;
        }

        if v.is_in_depot() {
            /* Check if we should wait here for unbunching. */
            if crate::vehicle::is_waiting_for_unbunching(v.v, || v.is_in_depot()) {
                return true;
            }
            if self.road_veh_leave_depot(v, true) {
                return true;
            }
        }

        crate::vehicle_effect::show_visual_effect(self.vs, self.ss, v.v, || {
            get_current_max_speed(|| self.world(), v)
        });

        /* Check how far the vehicle needs to proceed */
        let mut j = self.update_speed(v);

        // `int adv_spd`: the unsigned distance converts to the signed comparison type.
        let mut adv_spd = v.v.get_advance_distance().cast_signed();
        let mut blocked = false;
        while j >= adv_spd {
            j -= adv_spd;

            let mut u = Some(v);
            let mut prev = None;
            while let Some(part) = u {
                if !self.individual_road_vehicle_controller(part, prev) {
                    blocked = true;
                    break;
                }
                prev = Some(part);
                u = part.next();
            }
            if blocked {
                break;
            }

            /* Determine distance to next map position */
            adv_spd = v.v.get_advance_distance().cast_signed();

            /* Test for a collision, but only if another movement will occur. */
            if j >= adv_spd && self.road_veh_check_train_crash(v) {
                break;
            }
        }

        crate::ground_vehicle::set_last_speed_owned(v.v, v.ground());

        let mut part = Some(v.v);
        while let Some(u) = part {
            if !u.vehstatus().test(VehState::Hidden) {
                update_viewport(self.vs, u, false, false);
            }
            part = u.next();
        }

        /* If movement is blocked, set 'progress' to its maximum, so the roadvehicle does
         * not accelerate again before it can actually move. I.e. make sure it tries to advance again
         * on next tick to discover whether it is still blocked. */
        if v.v.progress() == 0 {
            v.v.set_progress(if blocked { adv_spd - 1 } else { j } as u8);
        }

        true
    }

    /// `RoadVehicle::GetRunningCost`.
    #[inline]
    fn get_running_cost(&self, v: Part) -> i64 {
        let e = v.v.get_engine(self.vs);
        if e.road_veh_info().running_cost_class() == crate::economy_type::Price::INVALID_PRICE {
            return 0;
        }

        let cost_factor = crate::newgrf_vehicle::get_vehicle_property(
            self.vs.newgrf(),
            v.v,
            PropertyID::PROP_ROADVEH_RUNNING_COST_FACTOR,
            i32::from(e.road_veh_info().running_cost()),
            false,
        ) as u32;
        if cost_factor == 0 {
            return 0;
        }

        let shared = self.vs.newgrf().shared;
        crate::economy_func::get_price(
            shared,
            e.road_veh_info().running_cost_class(),
            cost_factor,
            e.get_grf(shared),
            0,
        )
    }

    /// `RoadVehicle::Tick`.
    #[inline]
    fn tick(&self, v: Part) -> bool {
        let mut storage = MaybeUninit::uninit();
        // SAFETY: The scheduler's `Tick` runs in the game loop, serialized by the game-state
        // mutex; the guard drops when this body returns, after a `RoadVehController` that
        // deleted the vehicle, and holds no reference to it.
        let _framerate = unsafe {
            PerformanceAccumulator::new(&mut storage, PerformanceElement::PFE_GL_ROADVEHS)
        };

        v.v.set_tick_counter(v.v.tick_counter().wrapping_add(1));

        if v.v.is_front_engine() {
            if !v.v.vehstatus().test(VehState::Stopped) {
                v.v.set_running_ticks(v.v.running_ticks().wrapping_add(1));
            }
            return self.road_veh_controller(v);
        }

        true
    }

    /// `CheckIfRoadVehNeedsService`.
    #[inline]
    fn check_if_road_veh_needs_service(&self, v: Part) {
        // SAFETY: Base maintenance names the shared static command and company tables.
        let company = unsafe { &*((*(*(*self.vs.maintenance).transaction).commands).company)() };
        let defaults =
            crate::company::CompanyRef::get(company.identity, v.v.owner()).vehicle_defaults();
        /* If we already got a slot at a stop, use that FIRST, and go to a depot later */
        if read_field!(defaults, servint_roadveh) == 0
            || !maintenance::needs_automatic_servicing(v.v, self.vs)
        {
            return;
        }
        if crate::ground_vehicle::is_chain_in_depot(self.gs.physics, v.v) {
            maintenance::vehicle_service_in_depot(v.v, self.vs);
            return;
        }

        let max_penalty = settings_game().pf.yapf.maximum_go_to_depot_penalty.get();

        let rfdd = self.find_closest_road_depot(v, max_penalty as i32);
        /* Only go to the depot if it is not too far out of our way. */
        if rfdd.best_length == u32::MAX || rfdd.best_length > max_penalty {
            if v.v.current_order().is_type(OrderType::OT_GOTO_DEPOT) {
                /* If we were already heading for a depot but it has
                 * suddenly moved farther away, we continue our normal
                 * schedule? */
                crate::orders::make_dummy(v.v);
                crate::window_func::set_window_widget_dirty(
                    crate::window_type::WindowClass::WC_VEHICLE_VIEW,
                    crate::window_type::WindowNumber::from(v.v.index()),
                    crate::widgets::WID_VV_START_STOP,
                );
            }
            return;
        }

        let depot = self.world().get_depot_index(rfdd.tile).base();

        if v.v.current_order().is_type(OrderType::OT_GOTO_DEPOT)
            && v.v
                .current_order()
                .get_non_stop_type()
                .test(OrderNonStopFlag::NoIntermediate)
            && !random_func::chance16(1, 20)
        {
            return;
        }

        let mut gv_flags = read_field!(v.v.ground(), flags);
        crate::bitmath_func::set_bit16(
            &mut gv_flags,
            GroundVehicleFlags::GVF_SUPPRESS_IMPLICIT_ORDERS.to_underlying(),
        );
        write_field!(v.v.ground(), flags, gv_flags);
        crate::orders::current_order(v.v).make_go_to_depot(
            DestinationID::from_base(depot),
            OrderDepotTypeFlags::from_element(OrderDepotTypeFlag::Service),
            OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate),
            OrderDepotActionFlags::EMPTY,
            crate::cargo_type::CargoType::CARGO_NO_REFIT,
        );
        set_dest_tile(v, rfdd.tile);
        crate::window_func::set_window_widget_dirty(
            crate::window_type::WindowClass::WC_VEHICLE_VIEW,
            crate::window_type::WindowNumber::from(v.v.index()),
            crate::widgets::WID_VV_START_STOP,
        );
    }

    /// Calendar day handler.
    #[inline]
    fn on_new_calendar_day(&self, v: Part) {
        if !v.v.is_front_engine() {
            return;
        }
        maintenance::age_vehicle(v.v, self.vs);
    }

    /// Economy day handler.
    #[inline]
    fn on_new_economy_day(&self, v: Part) {
        if !v.v.is_front_engine() {
            return;
        }
        maintenance::economy_age_vehicle(v.v, self.vs);

        v.v.set_day_counter(v.v.day_counter().wrapping_add(1));
        if (v.v.day_counter() & 7) == 0 {
            maintenance::decrease_vehicle_value(v.v);
        }
        if v.blocked_ctr() == 0 {
            maintenance::check_vehicle_breakdown(v.v);
        }

        self.check_if_road_veh_needs_service(v);

        crate::orders::check_orders(v.v, self.vs.orders());

        if v.v.running_ticks() == 0 {
            return;
        }

        let cost = self
            .get_running_cost(v)
            .saturating_mul(i64::from(v.v.running_ticks()))
            / i64::from(
                crate::timer_game_calendar::CalendarTime::DAYS_IN_YEAR
                    * crate::timer_game_tick::DAY_TICKS,
            );

        v.v.set_profit_this_year(v.v.profit_this_year().saturating_sub(cost));
        v.v.set_running_ticks(0);

        crate::company::subtract_money_from_company_fract(
            self.company().finance,
            v.v.owner(),
            cost,
            crate::economy_type::ExpensesType::EXPENSES_ROADVEH_RUN,
        );

        crate::window_func::set_window_dirty(
            crate::window_type::WindowClass::WC_VEHICLE_DETAILS,
            crate::window_type::WindowNumber::from(v.v.index()),
        );
        crate::window_func::set_window_classes_dirty(
            crate::window_type::WindowClass::WC_ROADVEH_LIST,
        );
    }

    /// `RoadVehicle::GetVehicleTrackdir`.
    #[inline]
    fn get_vehicle_trackdir(&self, v: Part) -> Trackdir {
        if v.v.vehstatus().test(VehState::Crashed) {
            return Trackdir::INVALID_TRACKDIR;
        }

        if v.is_in_depot() {
            /* We'll assume the road vehicle is facing outwards */
            return diag_dir_to_diag_trackdir(self.world().get_road_depot_direction(v.v.tile()));
        }

        if self.world().is_bay_road_stop_tile(v.v.tile()) {
            /* We'll assume the road vehicle is facing outwards */
            return diag_dir_to_diag_trackdir(self.world().get_bay_road_stop_dir(v.v.tile())); // Road vehicle in a station
        }

        /* Drive through road stops / wormholes (tunnels) */
        if v.state() > RoadVehicleStates::RVSB_TRACKDIR_MASK.to_underlying() {
            return diag_dir_to_diag_trackdir(dir_to_diag_dir(v.v.direction()));
        }

        /* If vehicle's state is a valid track direction (vehicle is not turning around) return it,
         * otherwise transform it into a valid track direction */
        Trackdir::from_underlying(
            if is_reversing_road_trackdir(Trackdir::from_underlying(v.state())) {
                v.state() - 6
            } else {
                v.state()
            },
        )
    }
}

/// Calculates the maximum speed of the vehicle under its current conditions.
#[expect(
    clippy::inline_always,
    reason = "Specialize the existing loop at each speed observation."
)]
#[inline(always)]
fn get_current_max_speed<'w, 'a: 'w>(world: impl Fn() -> &'w World<'a>, v: Part) -> i32 {
    // The loop only reads the map and the bridge spec; the cache stays this part's.
    let gcache = v.v.gcache();
    let cached_max_track_speed = || i32::from(gcache.cached_max_track_speed());
    let mut max_speed = cached_max_track_speed();

    /* Limit speed to 50% while reversing, 75% in curves. */
    let mut part = Some(v);
    while let Some(u) = part {
        if settings_game().vehicle.roadveh_acceleration_model.get()
            == AccelerationModel::AM_REALISTIC
        {
            if v.state() <= RoadVehicleStates::RVSB_TRACKDIR_MASK.to_underlying()
                && is_reversing_road_trackdir(Trackdir::from_underlying(v.state()))
            {
                max_speed = cached_max_track_speed() / 2;
                break;
            } else if (u.v.direction().to_underlying() & 1) == 0 {
                max_speed = cached_max_track_speed() * 3 / 4;
            }
        }

        /* Vehicle is on the middle part of a bridge. */
        if u.state() == crate::roadveh::RoadVehicleStates::RVSB_WORMHOLE.to_underlying()
            && !u.v.vehstatus().test(VehState::Hidden)
        {
            let bridge_type = world().get_bridge_type(u.v.tile());
            let speed = crate::bridge::get_bridge_spec(bridge_type).speed();
            max_speed = max_speed.min(i32::from(speed) * 2);
        }
        part = u.next();
    }

    max_speed.min(i32::from(v.v.current_order().max_speed()) * 2)
}

/// `RoadVehicle::GetCurrentMaxSpeed` of the road vehicle record `v`.
pub(crate) fn current_max_speed(ss: &Services, v: VehicleRef) -> i32 {
    let world = std::cell::OnceCell::new();
    get_current_max_speed(|| world.get_or_init(|| World::new(ss)), Part::of(v))
}

/// `RoadVehicle::SetDestTile` on a live road vehicle record, for the Rust dispatch of the
/// virtual.
pub(crate) fn set_dest_tile_of(v: VehicleRef, tile: TileIndex) {
    set_dest_tile(Part::of(v), tile);
}

/// `RoadVehicle::SetDestTile`.
fn set_dest_tile(v: Part, tile: TileIndex) {
    if tile == v.v.dest_tile() {
        return;
    }
    v.path_clear();
    v.v.set_dest_tile(tile);
}

/// Construction removal clears only drive-through stop state bits. The raw field access ends
/// before any callback can reenter this owner.
/// # Safety
/// `rv` is live and serialized by the game-state mutex.
pub(crate) unsafe fn clear_removed_drive_stop(rv: *mut State) {
    // SAFETY: As this function's contract.
    unsafe {
        if crate::bitmath_func::has_bit(
            state(rv),
            crate::roadveh::RoadVehicleStates::RVS_IN_DT_ROAD_STOP.to_underlying(),
        ) {
            set_state(
                rv,
                state(rv) & RoadVehicleStates::RVSB_ROAD_STOP_TRACKDIR_MASK.to_underlying(),
            );
        }
    }
}

/// `RoadVehUpdateCache`.
/// # Safety
/// A live serialized front road vehicle and immutable tables for the call.
pub(crate) unsafe fn road_veh_update_cache(leaves: &Leaves, v: VehicleRef, same_length: bool) {
    // SAFETY: As this function's contract.
    unsafe { Game::new(leaves) }.road_veh_update_cache(Part::of(v), same_length);
}

macro_rules! entry {
    ($leaves:expr) => {{
        crate::witness::hit(crate::witness::ROAD_ENTRIES);
        // SAFETY: Immutable tables outlive this synchronous call and nested entries;
        // owners are accessed only through raw pointers between services.
        unsafe { Game::new($leaves) }
    }};
}

/// `RoadVehicle::Tick` over a live record and road owner pair; `road` is the native command
/// slot, which the tram track query of a front vehicle builds its context in.
fn tick_part(v: Part, leaves: *const Leaves, road: *mut crate::road_cmd::CommandSlot) -> bool {
    crate::witness::hit(crate::witness::ROAD_TICKS);
    let mut g = entry!(leaves);
    g.road = road;
    g.tick(v)
}
/// `RoadVehicle::Tick`, for the scheduler's dispatch over a live road vehicle record; `road`
/// is the session frame's command slot for the vehicle tick.
pub(crate) fn tick(
    v: VehicleRef,
    leaves: &Leaves,
    road: *mut crate::road_cmd::CommandSlot,
) -> bool {
    tick_part(Part::of(v), leaves, road)
}
/// `IndividualRoadVehicleController`, for Rust callers outside a road vehicle entry; `road` is
/// the caller's native command slot.
pub(crate) fn individual_road_vehicle_controller(
    leaves: &Leaves,
    v: VehicleRef,
    prev: Option<VehicleRef>,
    road: *mut crate::road_cmd::CommandSlot,
) -> bool {
    let mut g = entry!(leaves);
    g.road = road;
    g.individual_road_vehicle_controller(Part::of(v), prev.map(Part::of))
}
/// `RoadVehLeaveDepot`, for Rust callers outside a road vehicle entry.
pub(crate) fn road_veh_leave_depot(leaves: &Leaves, v: VehicleRef, first: bool) -> bool {
    entry!(leaves).road_veh_leave_depot(Part::of(v), first)
}
/// `RoadVehicle::Crash(flooded)`, for Rust callers.
///
/// # Safety
/// `v` is a live road vehicle record and `s` the road owner its record names, which the
/// caller has resolved.
pub(crate) unsafe fn crash(leaves: &Leaves, v: VehicleRef, s: *mut State, flooded: bool) -> u32 {
    entry!(leaves).crash(Part::new(v, s), flooded)
}
/// `RoadVehicle::FindClosestDepot` on a live road vehicle record, for the Rust dispatch of
/// the virtual.
pub(crate) fn find_closest_depot(v: VehicleRef, leaves: &Leaves) -> ClosestDepot {
    entry!(leaves).find_closest_depot(Part::of(v))
}
/// `RoadVehicle::GetOrderStationLocation`.
pub(crate) fn get_order_station_location(v: VehicleRef, station: StationID) -> TileIndex {
    if station == v.last_station_visited() {
        v.set_last_station_visited(StationID::Invalid);
    }

    let runtime = crate::newgrf_airport::runtime();
    let st = Station::get(runtime.shared(), station);
    if !crate::vehicle_func::can_vehicle_use_station(v, st, runtime) {
        /* There is no stop left at the station, so don't even TRY to go there */
        crate::orders::increment_real_order_index(v);
        return TileIndex::from_base(0);
    }

    crate::base_station_base::xy(st)
}
/// `RoadVehicle::MarkDirty`.
pub(crate) fn mark_dirty(this: VehicleRef, physics: &crate::ground_vehicle::Services) {
    let mut part = Some(this);
    while let Some(v) = part {
        v.set_colourmap(crate::sprites::PAL_NONE);
        update_viewport(physics.vehicle, v, true, false);
        part = v.next();
    }
    crate::ground_vehicle::cargo_changed(physics, this);
}
/// `RoadVehicle::OnNewCalendarDay`, for the scheduler's dispatch over a live road vehicle
/// record.
pub(crate) fn on_new_calendar_day(v: VehicleRef, leaves: &Leaves) {
    entry!(leaves).on_new_calendar_day(Part::of(v));
}
/// `RoadVehicle::OnNewEconomyDay`, for the scheduler's dispatch over a live road vehicle
/// record.
pub(crate) fn on_new_economy_day(v: VehicleRef, leaves: &Leaves) {
    entry!(leaves).on_new_economy_day(Part::of(v));
}
/// `_roadveh_images`.
const ROADVEH_IMAGES: [u16; 63] = [
    0xCD4, 0xCDC, 0xCE4, 0xCEC, 0xCF4, 0xCFC, 0xD0C, 0xD14, //
    0xD24, 0xD1C, 0xD2C, 0xD04, 0xD1C, 0xD24, 0xD6C, 0xD74, //
    0xD7C, 0xC14, 0xC1C, 0xC24, 0xC2C, 0xC34, 0xC3C, 0xC4C, //
    0xC54, 0xC64, 0xC5C, 0xC6C, 0xC44, 0xC5C, 0xC64, 0xCAC, //
    0xCB4, 0xCBC, 0xD94, 0xD9C, 0xDA4, 0xDAC, 0xDB4, 0xDBC, //
    0xDCC, 0xDD4, 0xDE4, 0xDDC, 0xDEC, 0xDC4, 0xDDC, 0xDE4, //
    0xE2C, 0xE34, 0xE3C, 0xC14, 0xC1C, 0xC2C, 0xC3C, 0xC4C, //
    0xC5C, 0xC64, 0xC6C, 0xC74, 0xC84, 0xC94, 0xCA4,
];

/// `_roadveh_full_adder`.
const ROADVEH_FULL_ADDER: [u16; ROADVEH_IMAGES.len()] = [
    0, 88, 0, 0, 0, 0, 48, 48, //
    48, 48, 0, 0, 64, 64, 0, 16, //
    16, 0, 88, 0, 0, 0, 0, 48, //
    48, 48, 48, 0, 0, 64, 64, 0, //
    16, 16, 0, 88, 0, 0, 0, 0, //
    48, 48, 48, 48, 0, 0, 64, 64, //
    0, 16, 16, 0, 8, 8, 8, 8, //
    0, 0, 0, 8, 8, 8, 8,
];

/// `IsValidImageIndex<VEH_ROAD>`.
pub(crate) fn is_valid_image_index(image_index: u8) -> bool {
    usize::from(image_index) < ROADVEH_IMAGES.len()
}

/// `GetRoadVehIcon`: the sprites of the engine `engine` facing west, in the visualisation context
/// `image_type`.
fn get_road_veh_icon(
    s: &crate::newgrf_vehicle::Services,
    engine: EngineID,
    image_type: EngineImageType,
    result: &mut VehicleSpriteSeq,
) {
    let e = crate::engine_capabilities::get(s.capabilities, engine);
    let mut spritenum = e.road_veh_info().image_index();

    if is_custom_vehicle_sprite_num(spritenum) {
        get_custom_vehicle_icon(s, engine, Direction::DIR_W, image_type, result);
        if result.is_valid() {
            return;
        }

        spritenum = e.original_image_index();
    }

    native_assert!(is_valid_image_index(spritenum));
    result.set(
        SpriteID::from(Direction::DIR_W.to_underlying())
            + SpriteID::from(ROADVEH_IMAGES[usize::from(spritenum)]),
    );
}

/// `RoadVehicle::GetImage`: get the sprite to display the road vehicle. `direction` is the
/// direction of view/travel and `image_type` the visualisation context.
pub(crate) fn get_image(
    s: &crate::newgrf_vehicle::Services,
    v: VehicleRef,
    mut direction: Direction,
    image_type: EngineImageType,
    result: &mut VehicleSpriteSeq,
) {
    let mut spritenum = v.spritenum();

    if is_custom_vehicle_sprite_num(spritenum) {
        if u32::from(spritenum)
            == CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM_REVERSED.to_underlying()
        {
            direction = reverse_dir(direction);
        }
        get_custom_vehicle_sprite(s, v, direction, image_type, result);
        if result.is_valid() {
            return;
        }

        spritenum = v.get_engine(s.capabilities).original_image_index();
    }

    native_assert!(is_valid_image_index(spritenum));
    let mut sprite = SpriteID::from(direction.to_underlying())
        + SpriteID::from(ROADVEH_IMAGES[usize::from(spritenum)]);

    if v.cargo_stored_count() >= u32::from(v.cargo_cap()) / 2 {
        sprite += SpriteID::from(ROADVEH_FULL_ADDER[usize::from(spritenum)]);
    }

    result.set(sprite);
}

/// `DrawRoadVehEngine`: draw a road vehicle engine.
pub(crate) fn draw_road_veh_engine(s: &crate::newgrf_vehicle::Services, picture: &EnginePicture) {
    let mut seq = VehicleSpriteSeq::EMPTY;
    get_road_veh_icon(s, picture.engine, picture.image_type, &mut seq);
    picture.draw_within(&seq, picture.y);
}

/// `GetRoadVehSpriteSize`: get the size of the sprite of a road vehicle sprite heading west (used for lists).
pub(crate) fn get_road_veh_sprite_size(
    s: &crate::newgrf_vehicle::Services,
    engine: EngineID,
    image_type: EngineImageType,
) -> EngineSpriteSize {
    let mut seq = VehicleSpriteSeq::EMPTY;
    get_road_veh_icon(s, engine, image_type, &mut seq);
    EngineSpriteSize::of(seq.get_bounds())
}

/// `RoadVehicle::GetDisplayImageWidth`: get the width of a road vehicle image in the GUI, in
/// pixels, and store an additional offset for positioning the sprite, if it is needed.
#[must_use]
pub fn get_display_image_width(v: VehicleRef, offset: Option<&mut Point>) -> i32 {
    let reference_width = ROADVEHINFO_DEFAULT_VEHICLE_WIDTH;

    if let Some(offset) = offset {
        offset.x = scale_sprite_trad(reference_width as i32) / 2;
        offset.y = 0;
    }
    scale_sprite_trad((u32::from(v.cached_veh_length()) * reference_width / VEHICLE_LENGTH) as i32)
}

/// `RoadVehicle::UpdateDeltaXY`.
pub(crate) fn update_delta_xy(v: VehicleRef) {
    /* Set common defaults. */
    let mut bounds = SpriteBounds::new([-1, -1, 0], [3, 3, 6]);
    let length = v.cached_veh_length();
    // `VEHICLE_LENGTH - cached_veh_length`, whose stores keep only eight bits.
    let shortened = VEHICLE_LENGTH.wrapping_sub(length.into());

    let direction = v.direction();
    if is_diagonal_direction(direction) {
        /* Unlike trains, road vehicles do not have their offsets moved to the centre. */
        match direction {
            /* Shorten southern corner of the bounding box according the vehicle length. */
            Direction::DIR_NE => {
                bounds.origin.x = -3;
                bounds.extent.x = length;
                bounds.offset.x = 1;
            }

            Direction::DIR_NW => {
                bounds.origin.y = -3;
                bounds.extent.y = length;
                bounds.offset.y = 1;
            }

            /* Move northern corner of the bounding box down according to vehicle length. */
            Direction::DIR_SW => {
                bounds.origin.x = (shortened as i8).wrapping_sub(3);
                bounds.extent.x = length;
                bounds.offset.x = 1_i8.wrapping_sub(shortened as i8);
            }

            Direction::DIR_SE => {
                bounds.origin.y = (shortened as i8).wrapping_sub(3);
                bounds.extent.y = length;
                bounds.offset.y = 1_i8.wrapping_sub(shortened as i8);
            }

            _ => crate::services_assert::not_reached(),
        }
    } else {
        let half_shorten = (shortened / 2) as i32;

        /* For all straight directions, move the bound box to the centre of the vehicle, but keep the size. */
        crate::ground_vehicle::move_to_centre(&mut bounds, direction, half_shorten);
    }
    v.set_bounds(bounds);
}

/// `RoadVehicle::GetRunningCost` of the live road vehicle `v`.
pub(crate) fn get_running_cost(v: VehicleRef, leaves: &Leaves) -> i64 {
    entry!(leaves).get_running_cost(Part::of(v))
}
/// `RoadVehicle::SetDestTile`.
/// # Safety
/// A live record and road owner pair.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_set_dest(v: VehicleRef, state: *mut State, tile: u32) {
    set_dest_tile(Part::new(v, state), TileIndex::from_base(tile));
}
/// `RoadVehicle::SetDestTile` on a live road vehicle record and the road owner it stores.
pub(crate) fn set_road_dest_tile(v: VehicleRef, tile: TileIndex) {
    set_dest_tile(Part::of(v), tile);
}
/// `CmdTurnRoadVeh`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdTurnRoadVeh {
    /// Vehicle ID to turn.
    pub(crate) veh_id: VehicleID,
}

command_args!(CMD_TURN_ROADVEH: CmdTurnRoadVeh { veh_id }, location);

impl PostedCommand for CmdTurnRoadVeh {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let entry = entry!(std::ptr::from_ref(
            crate::command_post::vehicle_build().refit.road
        ));
        entry.cmd_turn_road_veh(out, flags, *self);
    }
}

/// `RoadVehicle::GetVehicleTrackdir`.
/// # Safety
/// A live record and road owner pair and the static tables for this synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_trackdir(
    v: VehicleRef,
    state: *mut State,
    leaves: *const Leaves,
) -> u8 {
    entry!(leaves)
        .get_vehicle_trackdir(Part::new(v, state))
        .to_underlying()
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRoadPathElement" ["probe"] => PathElement {
        trackdir,
        tile,
    };
    "OpenTTDRoadLeaves" ["probe"] => Leaves {
        build_road_context,
        ground,
        shared,
        vehicle,
    };
}

#[cfg(test)]
mod connection_tests;
#[cfg(test)]
mod tests;

/// `RoadVehicle::SetDestTile`: the current destination leaves the path cache; another tile
/// clears the cache and stores the tile.
#[cfg(test)]
mod set_dest_tile_tests {
    use super::{PathElement, openttd_rust_road_path_push, set_road_dest_tile};
    use crate::tile_type::TileIndex;
    use crate::vehicle::VehicleRef;
    use crate::vehicle_type::VehicleType;

    #[test]
    fn set_dest_tile_clears_the_path_only_for_a_new_destination() {
        let record =
            crate::vehicle_base::VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_ROAD);
        let state = VehicleRef::of(record).road();
        // SAFETY: The test's fresh record and its road state.
        unsafe {
            openttd_rust_road_path_push(
                state,
                PathElement {
                    trackdir: 1,
                    tile: 7,
                },
            );
        }
        let v = VehicleRef::of(record);
        v.set_dest_tile(TileIndex::from_base(42));
        let path = || unsafe { super::openttd_rust_road_path_size(state) };
        set_road_dest_tile(v, TileIndex::from_base(42));
        assert_eq!((v.dest_tile(), path()), (TileIndex::from_base(42), 1));
        set_road_dest_tile(v, TileIndex::from_base(43));
        assert_eq!((v.dest_tile(), path()), (TileIndex::from_base(43), 0));
        // SAFETY: The test's record, deleted once.
        unsafe { crate::vehicle_base::VehicleRecord::delete(record) };
    }
}

#[cfg(test)]
mod map_context_tests {
    use super::*;
    use crate::test_tables::{GROUND_VEHICLE, ROAD_LEAVES, SHARED, VEHICLE};

    /// Pinned `RoadVehicle::Tick` returns for an articulated part after wrapping
    /// `tick_counter`. The test's tables have no map. It opens
    /// `PFE_GL_ROADVEHS` for every part, before the tick count, and ends it after.
    #[test]
    fn articulated_tick_keeps_early_return_without_map_metadata() {
        use crate::framerate_type::{
            PerformanceElement,
            testing::{Effect, sampling, take},
        };
        thread_local! {
            static RECORD: std::cell::Cell<*mut crate::vehicle_base::VehicleRecord> =
                const { std::cell::Cell::new(std::ptr::null_mut()) };
        }
        fn tick_counter() -> i64 {
            // SAFETY: The test's live record.
            i64::from(unsafe { (*RECORD.get()).tick_counter })
        }
        let mut shared = SHARED;
        shared.map = std::ptr::null_mut();
        let vehicle = VEHICLE;
        let ground = GroundServices {
            physics: &GROUND_VEHICLE,
        };
        let mut leaves = ROAD_LEAVES;
        leaves.ground = &raw const ground;
        leaves.shared = &raw const shared;
        leaves.vehicle = &raw const vehicle;
        let record = crate::vehicle_base::VehicleRecord::new(
            std::ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_ROAD,
        );
        // SAFETY: The record and tables remain live throughout this call. The
        // original articulated branch reads no orders, ground or map.
        unsafe {
            (*record).tick_counter = u8::MAX;
            (*record).running_ticks = 7;
            VehicleRef::of(record).set_current_order_time(i32::MAX);
            let part = Part::new(VehicleRef::of(record), VehicleRef::of(record).road());
            let game = Game::new(&raw const leaves);
            RECORD.set(record);
            let samples = sampling(tick_counter, || assert!(game.tick(part)));
            assert_eq!(
                take(),
                [
                    Effect::AccumulatorBegin(PerformanceElement::PFE_GL_ROADVEHS),
                    Effect::AccumulatorEnd(PerformanceElement::PFE_GL_ROADVEHS),
                ]
            );
            assert_eq!(samples, [255, 0], "the tick count lies inside the scope");
            assert_eq!(((*record).tick_counter, (*record).running_ticks), (0, 7));
            assert_eq!(VehicleRef::of(record).current_order_time(), i32::MAX);
            crate::vehicle_base::VehicleRecord::delete(record);
        }
    }
}
