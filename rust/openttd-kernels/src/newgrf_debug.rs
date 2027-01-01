/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to `NewGRF` debugging (`newgrf_debug.h`) and the feature inspection helpers
//! (`table/newgrf_debug_data.h`).
//!
//! Contract: everything here runs under the game-state mutex; the sprite picker is accessed on
//! the main thread. Each inspected pool index or tile satisfies the original helper's live-entity
//! precondition. All pool/spec/storage reads are field-sized or end before any callback runs.

use crate::base_station_base::{self, BaseStation, Station};
use crate::bitmath_func::gb;
use crate::blitter::{BlitterParams, current_blitter};
use crate::cargo_type::CargoType;
use crate::engine_capabilities::{engine_capabilities, get_grfid};
use crate::flatset_type;
use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::gfx_func::screen::{mark_whole_screen_dirty, screen};
use crate::gfx_type::SpriteID;
use crate::house::HouseSpecRef;
use crate::industry::record::INDUSTRY_POOL;
use crate::industry::resolver::{
    IndustriesResolverArgs, IndustriesResolverObject, IndustryTileResolverArgs,
    IndustryTileResolverObject,
};
use crate::industry_type::IndustryID;
use crate::industrytype::{IndustrySpecRef, NativeVec, get_industry_spec, get_industry_tile_spec};
use crate::map_func::World;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_airport::{
    AirportResolverObject, AirportSpec, AirportSpecRef, AirportTileResolverObject, AirportTileSpec,
};
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_railtype::inspect_rail_type;
use crate::newgrf_roadstop::{RoadStopResolverObject, RoadStopScopeResolver, get_road_stop_spec};
use crate::newgrf_roadtype::inspect_road_type;
use crate::newgrf_specs::BadgeSpan;
use crate::newgrf_spritegroup::{ResolverObject, ResolverObjectMethods};
use crate::newgrf_station::{StationResolverObject, get_station_spec};
use crate::newgrf_storage::PersistentStorage;
use crate::newgrf_vehicle::{VehicleResolverObject, WagonOverride};
use crate::object_base::ObjectRef;
use crate::objects::{self, ObjectResolverArgs, ObjectResolverObject};
use crate::rail::get_rail_type_info;
use crate::raw_field::{read_field, write_field};
use crate::road::get_road_type_info;
use crate::road_type::{RoadTramType, RoadType};
use crate::services_assert::{native_assert, shared};
use crate::station_map::get_airport_gfx;
use crate::station_type::{StationID, StationType};
use crate::strings_func::get_string;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_INDUSTRY_NAME, STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT,
    STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT_OBJECT, STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT_RAIL_TYPE,
    STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT_ROAD_TYPE, STR_STATION_NAME, STR_TOWN_NAME,
    STR_VEHICLE_NAME,
};
use crate::tile_type::{TileIndex, TileType};
use crate::town::record::TOWN_POOL;
use crate::town::resolver::{CallbackArgs, HouseResolverObject, TownScope, town_get_variable};
use crate::town_type::TownID;
use crate::vehicle::{EngineRef, VehicleRef};
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::window_func::{close_window_by_id, invalidate_window_data};
use crate::window_type::{WindowClass, WindowNumber};
use std::ffi::c_void;
use std::ptr;

/// `NewGrfDebugSpritePickerMode`: current state of spritepicker
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewGrfDebugSpritePickerMode(u8);
impl NewGrfDebugSpritePickerMode {
    /// `SPM_NONE`.
    pub const SPM_NONE: Self = Self(0);
    /// `SPM_WAIT_CLICK`.
    pub const SPM_WAIT_CLICK: Self = Self(1);
    /// `SPM_REDRAW`.
    pub const SPM_REDRAW: Self = Self(2);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `NewGrfDebugSpritePicker`: spritepicker of `SpriteAligner`
    #[derive(Debug)]
    "NewGrfDebugSpritePicker" ["newgrf_debug"] => pub struct NewGrfDebugSpritePicker {
        /// Current state
        pub mode: NewGrfDebugSpritePickerMode => "NewGrfDebugSpritePickerMode",
        /// Clicked pixel (pointer to blitter buffer)
        pub clicked_pixel: *mut c_void,
        /// Sprites found, a `FlatSet`: sorted, and each sprite once.
        pub sprites: NativeVec<SpriteID> => "RustVector<SpriteID>",
    }
}

/// `_newgrf_debug_sprite_picker`.
#[unsafe(export_name = "_newgrf_debug_sprite_picker")]
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
static SPRITE_PICKER: GameState<NewGrfDebugSpritePicker> =
    GameState::new(NewGrfDebugSpritePicker {
        mode: NewGrfDebugSpritePickerMode::SPM_NONE,
        clicked_pixel: ptr::null_mut(),
        sprites: NativeVec::new(),
    });

/// Current mode of `_newgrf_debug_sprite_picker`.
#[expect(unsafe_code, reason = "a field-sized load of the module's static")]
#[must_use]
pub fn sprite_picker_mode() -> NewGrfDebugSpritePickerMode {
    read_field!(SPRITE_PICKER.get(), mode)
}

/// Update `_newgrf_debug_sprite_picker.mode`.
#[expect(unsafe_code, reason = "a field-sized store to the module's static")]
pub fn set_sprite_picker_mode(mode: NewGrfDebugSpritePickerMode) {
    write_field!(SPRITE_PICKER.get(), mode, mode);
}

/// Number of sprites currently collected in `_newgrf_debug_sprite_picker.sprites`.
#[expect(unsafe_code, reason = "reads the length of the module's static set")]
#[must_use]
pub fn sprite_picker_len() -> usize {
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { (*SPRITE_PICKER.get()).sprites.len() }
}

/// Element `index` of `_newgrf_debug_sprite_picker.sprites`, if in bounds.
#[expect(unsafe_code, reason = "reads one element of the module's static set")]
#[must_use]
pub fn sprite_picker_get(index: usize) -> Option<SpriteID> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe {
        (*SPRITE_PICKER.get())
            .sprites
            .as_slice()
            .get(index)
            .copied()
    }
}

/// Whether the picker collects the sprites that are drawn.
#[inline]
pub(crate) fn picks_sprites() -> bool {
    sprite_picker_mode() == NewGrfDebugSpritePickerMode::SPM_REDRAW
}

/// Stop collecting sprites after a frame. Returns whether the picker did collect them.
pub(crate) fn end_sprite_picking() -> bool {
    if !picks_sprites() {
        return false;
    }
    set_sprite_picker_mode(NewGrfDebugSpritePickerMode::SPM_NONE);
    true
}

/// Add a sprite to the picker's if the clicked pixel lies in what `bp` draws of it.
#[expect(
    unsafe_code,
    clippy::cast_sign_loss,
    reason = "the one mutable borrow of the picker's set; the original computes the offset in `size_t`"
)]
#[cold]
pub(crate) fn pick_sprite(sprite_id: SpriteID, bp: &BlitterParams) {
    let blitter = current_blitter();
    let topleft = blitter.move_to(bp.dst, bp.left, bp.top);
    let bottomright = blitter.move_to(topleft, bp.width - 1, bp.height - 1);

    let clicked = read_field!(SPRITE_PICKER.get(), clicked_pixel);

    if topleft <= clicked && clicked <= bottomright {
        let pixel_size = usize::from(blitter.screen_depth() / 8);
        let offset = (clicked.addr() - topleft.addr()) / pixel_size % bp.pitch as usize;
        if offset < bp.width.cast_unsigned() as usize {
            // SAFETY: The module's contract; the borrow makes no call that leaves Rust.
            unsafe { &mut (*SPRITE_PICKER.get()).sprites }
                .edit(|sprites| flatset_type::insert(sprites, sprite_id));
        }
    }
}

/// Begin to collect the sprites at a clicked place of the screen, if the picker waits for a click.
/// Returns whether it did.
#[expect(
    unsafe_code,
    reason = "field-sized accesses to the module's static, and a borrow of its set"
)]
pub(crate) fn start_sprite_picking(pos: Point) -> bool {
    if sprite_picker_mode() != NewGrfDebugSpritePickerMode::SPM_WAIT_CLICK {
        return false;
    }
    // Mark whole screen dirty, and wait for the next realtime tick, when drawing is finished.
    let clicked_pixel = current_blitter().move_to(screen().dst_ptr, pos.x, pos.y);
    write_field!(SPRITE_PICKER.get(), clicked_pixel, clicked_pixel);
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { &mut (*SPRITE_PICKER.get()).sprites }.clear();
    set_sprite_picker_mode(NewGrfDebugSpritePickerMode::SPM_REDRAW);
    mark_whole_screen_dirty();
    true
}

/// `GetFeatureIndex`: get the feature index related to the window number.
#[must_use]
pub const fn get_feature_index(window_number: u32) -> u32 {
    gb(window_number, 0, 24)
}

/// `GetFeatureNum`: get the feature number related to the window number.
#[expect(
    clippy::cast_possible_truncation,
    reason = "GB(window_number, 24, 8) fits in u8"
)]
#[must_use]
pub const fn get_feature_num(window_number: u32) -> GrfSpecFeature {
    GrfSpecFeature::from_underlying(gb(window_number, 24, 8) as u8)
}

/// `GetInspectWindowNumber`: get the window number for the inspect window given a feature and
/// index.
#[must_use]
pub fn get_inspect_window_number(feature: GrfSpecFeature, index: u32) -> u32 {
    native_assert!((index >> 24) == 0);
    (u32::from(feature.to_underlying()) << 24) | index
}

/// `GetGrfSpecFeature(VehicleType)`: get the `GrfSpecFeature` associated with a `VehicleType`,
/// or `GSF_INVALID`.
#[must_use]
pub fn get_grf_spec_feature(r#type: VehicleType) -> GrfSpecFeature {
    match r#type {
        VehicleType::VEH_TRAIN => GrfSpecFeature::GSF_TRAINS,
        VehicleType::VEH_ROAD => GrfSpecFeature::GSF_ROADVEHICLES,
        VehicleType::VEH_SHIP => GrfSpecFeature::GSF_SHIPS,
        VehicleType::VEH_AIRCRAFT => GrfSpecFeature::GSF_AIRCRAFT,
        _ => GrfSpecFeature::GSF_INVALID,
    }
}

/// `GetGrfSpecFeature(TileIndex)`: get the `GrfSpecFeature` associated with the tile, or
/// `GSF_INVALID`.
#[must_use]
pub fn get_grf_spec_feature_of_tile(tile: TileIndex) -> GrfSpecFeature {
    let world = World::new(shared());
    match world.kind(tile) {
        TileType::MP_RAILWAY => GrfSpecFeature::GSF_RAILTYPES,
        TileType::MP_ROAD => {
            if world.is_level_crossing(tile) {
                GrfSpecFeature::GSF_RAILTYPES
            } else {
                GrfSpecFeature::GSF_ROADTYPES
            }
        }
        TileType::MP_HOUSE => GrfSpecFeature::GSF_HOUSES,
        TileType::MP_INDUSTRY => GrfSpecFeature::GSF_INDUSTRYTILES,
        TileType::MP_OBJECT => GrfSpecFeature::GSF_OBJECTS,

        TileType::MP_STATION => match world.get_station_type(tile) {
            StationType::Rail => GrfSpecFeature::GSF_STATIONS,
            StationType::Airport => GrfSpecFeature::GSF_AIRPORTTILES,
            StationType::Bus | StationType::Truck => GrfSpecFeature::GSF_ROADSTOPS,
            _ => GrfSpecFeature::GSF_INVALID,
        },
        _ => GrfSpecFeature::GSF_INVALID,
    }
}

/// The 13 populated slots of `_nifeatures` (`table/newgrf_debug_data.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectFeature {
    /// `GSF_TRAINS`, `GSF_ROADVEHICLES`, `GSF_SHIPS`, `GSF_AIRCRAFT` (`_nif_vehicle`).
    Vehicle,
    /// `GSF_STATIONS` (`_nif_station`).
    Station,
    /// `GSF_HOUSES` (`_nif_house`).
    House,
    /// `GSF_INDUSTRYTILES` (`_nif_industrytile`).
    IndustryTile,
    /// `GSF_INDUSTRIES` (`_nif_industry`).
    Industry,
    /// `GSF_AIRPORTS` (`_nif_airport`).
    Airport,
    /// `GSF_OBJECTS` (`_nif_object`).
    Object,
    /// `GSF_RAILTYPES` (`_nif_railtype`).
    RailType,
    /// `GSF_AIRPORTTILES` (`_nif_airporttile`).
    AirportTile,
    /// `GSF_ROADTYPES` (`_nif_roadtype`).
    RoadType,
    /// `GSF_TRAMTYPES` (`_nif_tramtype`).
    TramType,
    /// `GSF_ROADSTOPS` (`_nif_roadstop`).
    RoadStop,
    /// Slot 21 (`GSF_BADGES` in pinned `OpenTTD` 15.3; `_nif_town`).
    Town,
}

/// Look up the `_nifeatures` entry for `feature`, preserving pinned `OpenTTD` 15.3's exact slot
/// table (`table/newgrf_debug_data.h`).
///
/// Upstream `OpenTTD` 15.3 quirk: `GSF_BADGES == 21` and `GSF_FAKE_TOWNS == GSF_END == 22`, yet
/// `_nifeatures[23]` puts `&_nif_town` at index 21 and `nullptr` at index 22. Preserving that
/// layout keeps `IsNewGRFInspectable(GSF_FAKE_TOWNS, _)` returning `false` as in pinned 15.3.
#[must_use]
pub const fn inspect_feature(feature: GrfSpecFeature) -> Option<InspectFeature> {
    match feature {
        GrfSpecFeature::GSF_TRAINS
        | GrfSpecFeature::GSF_ROADVEHICLES
        | GrfSpecFeature::GSF_SHIPS
        | GrfSpecFeature::GSF_AIRCRAFT => Some(InspectFeature::Vehicle),
        GrfSpecFeature::GSF_STATIONS => Some(InspectFeature::Station),
        GrfSpecFeature::GSF_HOUSES => Some(InspectFeature::House),
        GrfSpecFeature::GSF_INDUSTRYTILES => Some(InspectFeature::IndustryTile),
        GrfSpecFeature::GSF_INDUSTRIES => Some(InspectFeature::Industry),
        GrfSpecFeature::GSF_AIRPORTS => Some(InspectFeature::Airport),
        GrfSpecFeature::GSF_OBJECTS => Some(InspectFeature::Object),
        GrfSpecFeature::GSF_RAILTYPES => Some(InspectFeature::RailType),
        GrfSpecFeature::GSF_AIRPORTTILES => Some(InspectFeature::AirportTile),
        GrfSpecFeature::GSF_ROADTYPES => Some(InspectFeature::RoadType),
        GrfSpecFeature::GSF_TRAMTYPES => Some(InspectFeature::TramType),
        GrfSpecFeature::GSF_ROADSTOPS => Some(InspectFeature::RoadStop),
        // Pinned OpenTTD 15.3 `_nifeatures[21] == &_nif_town`, `_nifeatures[22] == nullptr`.
        GrfSpecFeature::GSF_BADGES => Some(InspectFeature::Town),
        _ => None,
    }
}

/// Read `town->index` from a live `Town *`.
#[expect(unsafe_code, reason = "a field-sized load of a live town")]
fn town_id(town: *const crate::town::Town) -> TownID {
    read_field!(town, index)
}

/// `IndustryID::from_base(index)` for an `NIHIndustry` index.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original passes a valid IndustryID widened to uint"
)]
const fn industry_id(index: u32) -> IndustryID {
    IndustryID::from_base(index as u16)
}

/// `StationID::from_base(index)` for an `NIHAirport` index.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original passes a valid StationID widened to uint"
)]
const fn station_id(index: u32) -> StationID {
    StationID::from_base(index as u16)
}

/// `TownID::from_base(index)` for an `NIHTown` index.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original passes a valid TownID widened to uint"
)]
const fn town_id_from_index(index: u32) -> TownID {
    TownID::from_base(index as u16)
}

/// Whether `feature` at `index` is inspectable (`NIHelper::IsInspectable`).
#[expect(unsafe_code, reason = "field-sized loads of live specs and entities")]
fn helper_is_inspectable(feature: InspectFeature, index: u32) -> bool {
    let s = shared();
    match feature {
        InspectFeature::Vehicle => {
            let v = VehicleRef::get(VehicleID::from_base(index));
            EngineRef::get(v.engine_type()).get_grf(s).is_some()
        }
        InspectFeature::Station => !get_station_spec(s, TileIndex::from_base(index)).is_null(),
        InspectFeature::House => {
            let world = World::new(s);
            HouseSpecRef::get(world.get_house_type(TileIndex::from_base(index))).has_grf_file()
        }
        InspectFeature::IndustryTile => {
            let world = World::new(s);
            let spec = get_industry_tile_spec(world.get_industry_gfx(TileIndex::from_base(index)));
            !read_field!(spec, grf_prop.props.grffile).is_null()
        }
        InspectFeature::Industry => {
            let ind = INDUSTRY_POOL.get(industry_id(index));
            IndustrySpecRef::get(read_field!(ind, r#type)).has_grf_file()
        }
        InspectFeature::Airport => {
            let st = Station::get(s, station_id(index));
            let spec = AirportSpec::get(read_field!(st, members.airport.r#type));
            !read_field!(spec, grf_prop.props.grffile).is_null()
        }
        InspectFeature::Object => {
            let world = World::new(s);
            let spec = objects::spec_get_by_tile(&world, TileIndex::from_base(index));
            !read_field!(spec, grf_prop.grffile).is_null()
        }
        InspectFeature::RailType | InspectFeature::RoadType | InspectFeature::TramType => true,
        InspectFeature::AirportTile => {
            let spec = AirportTileSpec::get(get_airport_gfx(TileIndex::from_base(index), s));
            !read_field!(spec, grf_prop.props.grffile).is_null()
        }
        InspectFeature::RoadStop => !get_road_stop_spec(TileIndex::from_base(index)).is_null(),
        InspectFeature::Town => crate::town::record::is_valid_id(index),
    }
}

/// `IsNewGRFInspectable`: can we inspect the data given a certain feature and index.
///
/// The index is normally an in-game location/identifier, such as a `TileIndex` or an `IndustryID`,
/// passed as its base.
#[must_use]
pub fn is_newgrf_inspectable(feature: GrfSpecFeature, index: u32) -> bool {
    let feature = get_feature_num(get_inspect_window_number(feature, index));
    let Some(feature) = inspect_feature(feature) else {
        return false;
    };
    helper_is_inspectable(feature, index)
}

/// `NIHelper::GetParent`: the parent's packed window number, or `None` where the original returns
/// `UINT32_MAX`.
#[expect(unsafe_code, reason = "field-sized loads of live entities")]
#[must_use]
pub fn inspect_parent(feature: InspectFeature, index: u32) -> Option<u32> {
    let s = shared();
    match feature {
        InspectFeature::Vehicle => {
            let first = VehicleRef::get(VehicleID::from_base(index)).first();
            Some(get_inspect_window_number(
                get_grf_spec_feature(first.r#type()),
                first.index().base(),
            ))
        }
        InspectFeature::Station => {
            let world = World::new(s);
            let st = Station::get_by_tile(&world, TileIndex::from_base(index));
            Some(get_inspect_window_number(
                GrfSpecFeature::GSF_FAKE_TOWNS,
                u32::from(town_id(base_station_base::town(st)).base()),
            ))
        }
        InspectFeature::House => {
            let world = World::new(s);
            Some(get_inspect_window_number(
                GrfSpecFeature::GSF_FAKE_TOWNS,
                u32::from(world.get_town_index(TileIndex::from_base(index)).base()),
            ))
        }
        InspectFeature::IndustryTile => {
            let world = World::new(s);
            Some(get_inspect_window_number(
                GrfSpecFeature::GSF_INDUSTRIES,
                u32::from(world.get_industry_index(TileIndex::from_base(index)).base()),
            ))
        }
        InspectFeature::Industry => {
            let ind = INDUSTRY_POOL.get(industry_id(index));
            Some(get_inspect_window_number(
                GrfSpecFeature::GSF_FAKE_TOWNS,
                u32::from(town_id(read_field!(ind, town)).base()),
            ))
        }
        InspectFeature::Airport => {
            let st = Station::get(s, station_id(index));
            Some(get_inspect_window_number(
                GrfSpecFeature::GSF_FAKE_TOWNS,
                u32::from(town_id(base_station_base::town(st)).base()),
            ))
        }
        InspectFeature::Object => {
            let world = World::new(s);
            let obj = ObjectRef::get_by_tile(&world, TileIndex::from_base(index));
            Some(get_inspect_window_number(
                GrfSpecFeature::GSF_FAKE_TOWNS,
                u32::from(town_id(obj.town()).base()),
            ))
        }
        InspectFeature::AirportTile => {
            let world = World::new(s);
            Some(get_inspect_window_number(
                GrfSpecFeature::GSF_AIRPORTS,
                u32::from(world.get_station_index(TileIndex::from_base(index)).base()),
            ))
        }
        InspectFeature::RoadStop => {
            let world = World::new(s);
            let st = BaseStation::get_by_tile(&world, TileIndex::from_base(index));
            Some(get_inspect_window_number(
                GrfSpecFeature::GSF_FAKE_TOWNS,
                u32::from(town_id(base_station_base::town(st)).base()),
            ))
        }
        InspectFeature::RailType
        | InspectFeature::RoadType
        | InspectFeature::TramType
        | InspectFeature::Town => None,
    }
}

/// `NIHelper::GetName`: formatted window caption for the inspected item.
#[expect(unsafe_code, reason = "field-sized load of live airport tile")]
#[must_use]
pub fn inspect_name(feature: InspectFeature, index: u32) -> Vec<u8> {
    let s = shared();
    match feature {
        InspectFeature::Vehicle => get_string(STR_VEHICLE_NAME, [Integer(u64::from(index))]),
        InspectFeature::Station | InspectFeature::AirportTile | InspectFeature::RoadStop => {
            let world = World::new(s);
            let station = world.get_station_index(TileIndex::from_base(index));
            get_string(
                STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT,
                [
                    Integer(STR_STATION_NAME.base().into()),
                    Integer(station.base().into()),
                    Integer(u64::from(index)),
                ],
            )
        }
        InspectFeature::House => {
            let world = World::new(s);
            let town = world.get_town_index(TileIndex::from_base(index));
            get_string(
                STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT,
                [
                    Integer(STR_TOWN_NAME.base().into()),
                    Integer(town.base().into()),
                    Integer(u64::from(index)),
                ],
            )
        }
        InspectFeature::IndustryTile => {
            let world = World::new(s);
            let ind = world.get_industry_index(TileIndex::from_base(index));
            get_string(
                STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT,
                [
                    Integer(STR_INDUSTRY_NAME.base().into()),
                    Integer(ind.base().into()),
                    Integer(u64::from(index)),
                ],
            )
        }
        InspectFeature::Industry => get_string(STR_INDUSTRY_NAME, [Integer(u64::from(index))]),
        InspectFeature::Airport => {
            let st = Station::get(s, station_id(index));
            let tile = read_field!(st, members.airport.tile);
            get_string(
                STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT,
                [
                    Integer(STR_STATION_NAME.base().into()),
                    Integer(u64::from(index)),
                    Integer(tile.base().into()),
                ],
            )
        }
        InspectFeature::Object => get_string(
            STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT,
            [
                Integer(STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT_OBJECT.base().into()),
                Integer(StringID::INVALID_STRING_ID.base().into()),
                Integer(u64::from(index)),
            ],
        ),
        InspectFeature::RailType => get_string(
            STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT,
            [
                Integer(STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT_RAIL_TYPE.base().into()),
                Integer(StringID::INVALID_STRING_ID.base().into()),
                Integer(u64::from(index)),
            ],
        ),
        InspectFeature::RoadType | InspectFeature::TramType => get_string(
            STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT,
            [
                Integer(STR_NEWGRF_INSPECT_CAPTION_OBJECT_AT_ROAD_TYPE.base().into()),
                Integer(StringID::INVALID_STRING_ID.base().into()),
                Integer(u64::from(index)),
            ],
        ),
        InspectFeature::Town => get_string(STR_TOWN_NAME, [Integer(u64::from(index))]),
    }
}

/// `NIHelper::GetGRFID`: GRFID of the file that includes this item, or 0 if not inspectable.
#[expect(unsafe_code, reason = "field-sized loads of live specs")]
#[must_use]
pub fn inspect_grfid(feature: InspectFeature, index: u32) -> u32 {
    let s = shared();
    match feature {
        InspectFeature::Vehicle => {
            let v = VehicleRef::get(VehicleID::from_base(index));
            get_grfid(engine_capabilities(), EngineRef::get(v.engine_type()))
        }
        InspectFeature::Station => {
            let spec = get_station_spec(s, TileIndex::from_base(index));
            if spec.is_null() {
                0
            } else {
                read_field!(spec, grf_prop.grfid)
            }
        }
        InspectFeature::House => {
            let world = World::new(s);
            let hs = HouseSpecRef::get(world.get_house_type(TileIndex::from_base(index)));
            if hs.has_grf_file() {
                read_field!(hs.as_ptr(), grf_prop.props.grfid)
            } else {
                0
            }
        }
        InspectFeature::IndustryTile => {
            let world = World::new(s);
            let spec = get_industry_tile_spec(world.get_industry_gfx(TileIndex::from_base(index)));
            if read_field!(spec, grf_prop.props.grffile).is_null() {
                0
            } else {
                read_field!(spec, grf_prop.props.grfid)
            }
        }
        InspectFeature::Industry => {
            let ind = INDUSTRY_POOL.get(industry_id(index));
            let spec = get_industry_spec(read_field!(ind, r#type));
            if read_field!(spec, grf_prop.props.grffile).is_null() {
                0
            } else {
                read_field!(spec, grf_prop.props.grfid)
            }
        }
        InspectFeature::Airport => {
            let st = Station::get(s, station_id(index));
            let spec = AirportSpec::get(read_field!(st, members.airport.r#type));
            if read_field!(spec, grf_prop.props.grffile).is_null() {
                0
            } else {
                read_field!(spec, grf_prop.props.grfid)
            }
        }
        InspectFeature::Object => {
            let world = World::new(s);
            let spec = objects::spec_get_by_tile(&world, TileIndex::from_base(index));
            if read_field!(spec, grf_prop.grffile).is_null() {
                0
            } else {
                read_field!(spec, grf_prop.grfid)
            }
        }
        InspectFeature::AirportTile => {
            let spec = AirportTileSpec::get(get_airport_gfx(TileIndex::from_base(index), s));
            if read_field!(spec, grf_prop.props.grffile).is_null() {
                0
            } else {
                read_field!(spec, grf_prop.props.grfid)
            }
        }
        InspectFeature::RoadStop => {
            let spec = get_road_stop_spec(TileIndex::from_base(index));
            if spec.is_null() {
                0
            } else {
                read_field!(spec, grf_prop.grfid)
            }
        }
        InspectFeature::RailType
        | InspectFeature::RoadType
        | InspectFeature::TramType
        | InspectFeature::Town => 0,
    }
}

/// `NIHelper::GetBadges`: list of badges of this item.
#[expect(unsafe_code, reason = "borrows a live spec's badge vector into a span")]
#[must_use]
pub fn inspect_badges(feature: InspectFeature, index: u32) -> BadgeSpan {
    let s = shared();
    match feature {
        InspectFeature::Vehicle => {
            let v = VehicleRef::get(VehicleID::from_base(index));
            EngineRef::get(v.engine_type()).badges()
        }
        InspectFeature::Station => {
            let spec = get_station_spec(s, TileIndex::from_base(index));
            if spec.is_null() {
                BadgeSpan::EMPTY
            } else {
                // SAFETY: The module's contract; the borrow ends with `badge_view()`.
                unsafe { (*spec).badges.badge_view() }
            }
        }
        InspectFeature::House => {
            let world = World::new(s);
            HouseSpecRef::get(world.get_house_type(TileIndex::from_base(index))).badges()
        }
        InspectFeature::IndustryTile => {
            let world = World::new(s);
            let spec = get_industry_tile_spec(world.get_industry_gfx(TileIndex::from_base(index)));
            // SAFETY: The module's contract; the borrow ends with `badge_view()`.
            unsafe { (*spec).badges.badge_view() }
        }
        InspectFeature::Industry => {
            let ind = INDUSTRY_POOL.get(industry_id(index));
            IndustrySpecRef::get(read_field!(ind, r#type)).badges()
        }
        InspectFeature::Airport => {
            let st = Station::get(s, station_id(index));
            AirportSpecRef::get(read_field!(st, members.airport.r#type)).badges()
        }
        InspectFeature::Object => {
            let world = World::new(s);
            let spec = objects::spec_get_by_tile(&world, TileIndex::from_base(index));
            // SAFETY: The module's contract; the borrow ends with `badge_view()`.
            unsafe { (*spec).badges.badge_view() }
        }
        InspectFeature::RailType => {
            let world = World::new(s);
            get_rail_type_info(world.get_rail_type(TileIndex::from_base(index))).badges()
        }
        InspectFeature::AirportTile => {
            let spec = AirportTileSpec::get(get_airport_gfx(TileIndex::from_base(index), s));
            // SAFETY: The module's contract; the borrow ends with `badge_view()`.
            unsafe { (*spec).badges.badge_view() }
        }
        InspectFeature::RoadType | InspectFeature::TramType => {
            let world = World::new(s);
            let rtt = if feature == InspectFeature::TramType {
                RoadTramType::RTT_TRAM
            } else {
                RoadTramType::RTT_ROAD
            };
            let rt = world.get_road_type(TileIndex::from_base(index), rtt);
            if rt == RoadType::INVALID_ROADTYPE {
                BadgeSpan::EMPTY
            } else {
                get_road_type_info(rt).badges()
            }
        }
        InspectFeature::RoadStop => {
            let spec = get_road_stop_spec(TileIndex::from_base(index));
            if spec.is_null() {
                BadgeSpan::EMPTY
            } else {
                // SAFETY: The module's contract; the borrow ends with `badge_view()`.
                unsafe { (*spec).badges.badge_view() }
            }
        }
        InspectFeature::Town => BadgeSpan::EMPTY,
    }
}

/// Resolve an Action 2 variable for a tile-indexed `InspectFeature`.
#[expect(unsafe_code, reason = "uses live process service tables and resolvers")]
fn inspect_resolve_tile_feature(
    feature: InspectFeature,
    tile: TileIndex,
    var: u8,
    param: u32,
    avail: &mut bool,
) -> u32 {
    let s = shared();
    let world = World::new(s);
    match feature {
        InspectFeature::Station => {
            let mut ro = StationResolverObject::new(
                get_station_spec(s, tile),
                Station::get_by_tile(&world, tile),
                tile,
                CallbackID::CBID_NO_CALLBACK,
                0,
                0,
            );
            ro.resolve_self_variable(var, param, avail)
        }
        InspectFeature::House => {
            let args = CallbackArgs::new(
                world.get_house_type(tile),
                tile,
                crate::town::record::get_by_tile(&world, tile),
            );
            let mut ro = HouseResolverObject::new(&args);
            ro.resolve_self_variable(var, param, avail)
        }
        InspectFeature::IndustryTile => {
            // SAFETY: Process-lifetime industry resolver service table.
            let is = unsafe { &*s.sprite_groups().industry };
            let ind = INDUSTRY_POOL.get(world.get_industry_index(tile));
            let args = IndustryTileResolverArgs::new(world.get_industry_gfx(tile), tile, ind);
            let mut ro = IndustryTileResolverObject::new(is, &args);
            ro.resolve_self_variable(var, param, avail)
        }
        InspectFeature::Object => {
            let args = ObjectResolverArgs::new(
                objects::spec_get_by_tile(&world, tile),
                ObjectRef::get_by_tile(&world, tile).0,
                tile,
            );
            let mut ro = ObjectResolverObject::new(&args);
            ro.resolve_self_variable(var, param, avail)
        }
        InspectFeature::RailType => {
            // There is no unique GRFFile for the tile. Multiple GRFs can define different parts of
            // the railtype. However, currently the NewGRF Debug GUI does not display variables
            // depending on the GRF (like 0x7F) anyway.
            inspect_rail_type(tile, var, avail)
        }
        InspectFeature::AirportTile => {
            let mut ro = AirportTileResolverObject::new(
                AirportTileSpec::get(get_airport_gfx(tile, s)),
                tile,
                Station::get_by_tile(&world, tile),
                CallbackID::CBID_NO_CALLBACK,
                0,
                0,
            );
            ro.resolve_self_variable(var, param, avail)
        }
        InspectFeature::RoadType | InspectFeature::TramType => inspect_road_type(tile, var, avail),
        InspectFeature::RoadStop => {
            let scope = RoadStopScopeResolver::new(
                BaseStation::get_by_tile(&world, tile),
                get_road_stop_spec(tile),
                tile,
                RoadType::INVALID_ROADTYPE,
                world.get_station_type(tile),
                world.get_station_gfx(tile).base(),
            );
            let mut ro = RoadStopResolverObject::new(scope, CallbackID::CBID_NO_CALLBACK, 0, 0);
            ro.resolve_self_variable(var, param, avail)
        }
        InspectFeature::Vehicle
        | InspectFeature::Industry
        | InspectFeature::Airport
        | InspectFeature::Town => crate::services_assert::not_reached(),
    }
}

/// `NIHelper::Resolve`: resolve an Action 2 variable for `index`, returning `(value, available)`.
#[expect(unsafe_code, reason = "uses live process service tables and resolvers")]
#[must_use]
pub fn inspect_resolve(feature: InspectFeature, index: u32, var: u8, param: u32) -> (u32, bool) {
    let s = shared();
    let mut avail = true;
    let value = match feature {
        InspectFeature::Vehicle => {
            let v = VehicleRef::get(VehicleID::from_base(index));
            // SAFETY: Process-lifetime vehicle resolver service table.
            let vs = unsafe { &*s.sprite_groups().vehicle };
            let mut ro = VehicleResolverObject::new(
                vs,
                v.engine_type(),
                Some(v),
                WagonOverride::WO_CACHED,
                CallbackID::CBID_NO_CALLBACK,
                0,
                0,
            );
            ro.resolve_self_variable(vs, var, param, &mut avail)
        }
        InspectFeature::Industry => {
            // SAFETY: Process-lifetime industry resolver service table.
            let is = unsafe { &*s.sprite_groups().industry };
            let ind = INDUSTRY_POOL.get(industry_id(index));
            let args = IndustriesResolverArgs::new(
                read_field!(ind, location.tile),
                ind,
                read_field!(ind, r#type),
            );
            let mut ro = IndustriesResolverObject::new(is, &args);
            ro.resolve_self_variable(var, param, &mut avail)
        }
        InspectFeature::Airport => {
            let st = Station::get(s, station_id(index));
            let tile = read_field!(st, members.airport.tile);
            let kind = read_field!(st, members.airport.r#type);
            let layout = read_field!(st, members.airport.layout);
            let mut ro = AirportResolverObject::new(
                tile,
                st,
                AirportSpec::get(kind),
                layout,
                CallbackID::CBID_NO_CALLBACK,
                0,
                0,
            );
            ro.resolve_self_variable(var, param, &mut avail)
        }
        InspectFeature::Town => {
            let town = TOWN_POOL.get(town_id_from_index(index));
            let scope = TownScope::new(town, true);
            let ro = ResolverObject::new(ptr::null(), CallbackID::CBID_NO_CALLBACK, 0, 0);
            // SAFETY: Process-lifetime house resolver table, local scope and resolver.
            unsafe {
                town_get_variable(
                    &*s.sprite_groups().house,
                    &raw const scope,
                    &raw const ro,
                    var,
                    param,
                    &raw mut avail,
                )
            }
        }
        _ => inspect_resolve_tile_feature(
            feature,
            TileIndex::from_base(index),
            var,
            param,
            &mut avail,
        ),
    };
    (value, avail)
}

/// `NIHelper::PSAWithParameter`: whether the feature's PSA needs a GRFID parameter.
#[must_use]
pub const fn inspect_psa_with_parameter(feature: InspectFeature) -> bool {
    matches!(feature, InspectFeature::Town)
}

/// Locate the [`PersistentStorage`] for `(feature, index, grfid)`, or null if absent.
#[expect(unsafe_code, reason = "field-sized loads of live entity PSA pointers")]
fn inspect_psa_ptr(feature: InspectFeature, index: u32, grfid: u32) -> *const PersistentStorage {
    match feature {
        InspectFeature::Industry => {
            let ind = INDUSTRY_POOL.get(industry_id(index));
            read_field!(ind, psa)
        }
        InspectFeature::Airport => {
            let st = Station::get(shared(), station_id(index));
            read_field!(st, members.airport.psa)
        }
        InspectFeature::Town => {
            let town = TOWN_POOL.get(town_id_from_index(index));
            // SAFETY: The module's contract; raw pointer iteration avoids holding a slice borrow.
            let (list, count) = unsafe { NativeVec::raw_parts(&raw const (*town).psa_list) };
            for i in 0..count {
                // SAFETY: `i < count` within `psa_list`.
                let psa = unsafe { list.add(i).read() };
                if read_field!(psa, grfid) == grfid {
                    return psa;
                }
            }
            ptr::null()
        }
        _ => ptr::null(),
    }
}

/// Visit the persistent storage of `(feature, index, grfid)` in rows of 4 `i32`s (`NIHelper::GetPSA`).
///
/// Each row is read via element-sized loads before calling `on_row`, so no borrow of storage
/// lives across callbacks.
#[expect(
    unsafe_code,
    reason = "element-sized loads of a live PersistentStorage"
)]
pub fn inspect_for_each_psa_row(
    feature: InspectFeature,
    index: u32,
    grfid: u32,
    mut on_row: impl FnMut(usize, [i32; 4]),
) {
    let psa = inspect_psa_ptr(feature, index, grfid);
    if psa.is_null() {
        return;
    }
    let len = 256_usize;
    native_assert!(len.is_multiple_of(4));
    // SAFETY: `psa` is live; taking the field address forms no reference.
    let base = unsafe { ptr::addr_of!((*psa).storage).cast::<i32>() };
    for j in (0..len).step_by(4) {
        // SAFETY: `j + 3 < 256`; element-sized loads end before `on_row`.
        let row = unsafe {
            [
                base.add(j).read(),
                base.add(j + 1).read(),
                base.add(j + 2).read(),
                base.add(j + 3).read(),
            ]
        };
        on_row(j, row);
    }
}

/// Read the callback mask bits of the spec for `(feature, index)` once per panel draw.
#[expect(
    unsafe_code,
    reason = "field-sized load of a live spec's callback_mask"
)]
#[must_use]
pub fn inspect_callback_mask(feature: InspectFeature, index: u32) -> u32 {
    let s = shared();
    match feature {
        InspectFeature::Vehicle => {
            let v = VehicleRef::get(VehicleID::from_base(index));
            u32::from(
                EngineRef::get(v.engine_type())
                    .info()
                    .callback_mask()
                    .base(),
            )
        }
        InspectFeature::Station => {
            let spec = get_station_spec(s, TileIndex::from_base(index));
            u32::from(read_field!(spec, callback_mask).base())
        }
        InspectFeature::House => {
            let world = World::new(s);
            let hs = HouseSpecRef::get(world.get_house_type(TileIndex::from_base(index)));
            u32::from(read_field!(hs.as_ptr(), callback_mask).base())
        }
        InspectFeature::IndustryTile => {
            let world = World::new(s);
            let spec = get_industry_tile_spec(world.get_industry_gfx(TileIndex::from_base(index)));
            u32::from(read_field!(spec, callback_mask))
        }
        InspectFeature::Industry => {
            let ind = INDUSTRY_POOL.get(industry_id(index));
            let spec = get_industry_spec(read_field!(ind, r#type));
            u32::from(read_field!(spec, callback_mask))
        }
        InspectFeature::Object => {
            let world = World::new(s);
            let spec = objects::spec_get_by_tile(&world, TileIndex::from_base(index));
            u32::from(read_field!(spec, callback_mask).base())
        }
        InspectFeature::AirportTile => {
            let spec = AirportTileSpec::get(get_airport_gfx(TileIndex::from_base(index), s));
            u32::from(read_field!(spec, callback_mask).base())
        }
        InspectFeature::RoadStop => {
            let spec = get_road_stop_spec(TileIndex::from_base(index));
            u32::from(read_field!(spec, callback_mask).base())
        }
        InspectFeature::Airport
        | InspectFeature::RailType
        | InspectFeature::RoadType
        | InspectFeature::TramType
        | InspectFeature::Town => 0,
    }
}

/// Read all 16 produced and 16 accepted cargo slots of an industry (`_nip_industries`), using
/// `Industry::GetProduced` / `Industry::GetAccepted` (with `INVALID_CARGO` for out-of-range slots).
#[expect(
    unsafe_code,
    reason = "field-sized loads of a live industry's cargo slots"
)]
#[must_use]
pub fn inspect_industry_cargoes(index: u32) -> ([CargoType; 16], [CargoType; 16]) {
    let ind = INDUSTRY_POOL.get(industry_id(index));
    let mut produced = [CargoType::INVALID_CARGO; 16];
    let mut accepted = [CargoType::INVALID_CARGO; 16];
    for slot in 0..16 {
        // SAFETY: `ind` is a live industry; `get_produced`/`get_accepted` return a valid slot or
        // the static empty slot.
        let (p, a) = unsafe {
            (
                crate::industry::get_produced(ind, slot),
                crate::industry::get_accepted(ind, slot),
            )
        };
        produced[slot] = read_field!(p, cargo);
        accepted[slot] = read_field!(a, cargo);
    }
    (produced, accepted)
}

/// `DeleteNewGRFInspectWindow`: delete inspect window for a given feature and index. The
/// index is normally an in-game location/identifier, such as a `TileIndex` or an
/// `IndustryID`, passed as its base.
pub(crate) fn delete_newgrf_inspect_window(feature: GrfSpecFeature, index: u32) {
    if feature == GrfSpecFeature::GSF_INVALID {
        return;
    }

    let wno = WindowNumber::from_base(get_inspect_window_number(feature, index).cast_signed());
    close_window_by_id(WindowClass::WC_NEWGRF_INSPECT, wno, true, 0);

    // Reinitialise the land information window to remove the "debug" sprite if needed.
    // Note: Since we might be called from a command here, it is important to not execute
    // the invalidation immediately. The landinfo window tests commands itself.
    invalidate_window_data(
        WindowClass::WC_LAND_INFO,
        WindowNumber::from_base(0),
        1,
        false,
    );
}

/// `InvalidateNewGRFInspectWindow`: invalidate the inspect window for a given feature and
/// index. The index is normally an in-game location/identifier, such as a `TileIndex` or an
/// `IndustryID`, passed as its base.
pub(crate) fn invalidate_newgrf_inspect_window(feature: GrfSpecFeature, index: u32) {
    if feature == GrfSpecFeature::GSF_INVALID {
        return;
    }

    let wno = WindowNumber::from_base(get_inspect_window_number(feature, index).cast_signed());
    invalidate_window_data(WindowClass::WC_NEWGRF_INSPECT, wno, 0, false);
}
