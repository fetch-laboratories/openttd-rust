/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `tile_cmd.h`: vehicle tile-admission results, and the dispatch on the type of a tile of the
//! cargo procedures, the descriptions and the clicks.
#![allow(unsafe_code)]
use crate::cargo_type::{CargoArray, CargoTypes, EMPTY_CARGO_ARRAY};
use crate::company_type::Owner;
use crate::map_func::World;
use crate::services_assert::shared;
use crate::slope_type::Slope;
use crate::sprite::Coord3D;
use crate::strings_type::StringID;
use crate::table::strings::STR_NULL;
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_calendar::{CalendarDate, CalendarTime};

/// `TileInfo`: tile information, used while rendering the tile, with the members of its base
/// `Coord3D<int>`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileInfo {
    /// X position (world coordinates) of the northern corner.
    pub x: i32,
    /// Y position (world coordinates) of the northern corner.
    pub y: i32,
    /// Z position (world coordinates).
    pub z: i32,
    /// Slope of the tile
    pub tileh: Slope,
    /// Tile index
    pub tile: TileIndex,
}

impl TileInfo {
    /// The zero-initialized object.
    pub(crate) const fn new() -> Self {
        Self {
            x: 0,
            y: 0,
            z: 0,
            tileh: Slope::SLOPE_FLAT,
            tile: TileIndex::from_base(0),
        }
    }

    /// The base object.
    pub(crate) const fn position(&self) -> Coord3D<i32> {
        Coord3D {
            x: self.x,
            y: self.y,
            z: self.z,
        }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "TileInfo" ["sprite"] => TileInfo { x, y, z, tileh, tile };
}

/// `TileDesc`: tile description for the 'land area information' tool.
#[derive(Debug)]
pub struct TileDesc {
    /// Description of the tile
    pub str: StringID,
    /// Parameter of the `str` string
    pub dparam: u64,
    /// Name of the owner(s)
    pub owner: [Owner; 4],
    /// Type of each owner
    pub owner_type: [StringID; 4],
    /// Date of construction of tile contents
    pub build_date: CalendarDate,
    /// Class of station
    pub station_class: StringID,
    /// Type of station within the class
    pub station_name: StringID,
    /// Name of the airport class
    pub airport_class: StringID,
    /// Name of the airport
    pub airport_name: StringID,
    /// Name of the airport tile
    pub airport_tile_name: StringID,
    /// newGRF used for the tile contents
    pub grf: Option<Vec<u8>>,
    /// Type of rail on the tile.
    pub railtype: StringID,
    /// Speed limit of rail (bridges and track)
    pub rail_speed: u16,
    /// Type of road on the tile.
    pub roadtype: StringID,
    /// Speed limit of road (bridges and track)
    pub road_speed: u16,
    /// Type of tram on the tile.
    pub tramtype: StringID,
    /// Speed limit of tram (bridges and track)
    pub tram_speed: u16,
    /// Whether the town can upgrade this house during town growth.
    pub town_can_upgrade: Option<bool>,
}

impl Default for TileDesc {
    fn default() -> Self {
        Self {
            str: STR_NULL,
            dparam: 0,
            owner: [Owner::from_base(0); 4],
            owner_type: [STR_NULL; 4],
            build_date: CalendarTime::INVALID_DATE,
            station_class: STR_NULL,
            station_name: STR_NULL,
            airport_class: STR_NULL,
            airport_name: STR_NULL,
            airport_tile_name: STR_NULL,
            grf: None,
            railtype: STR_NULL,
            rail_speed: 0,
            roadtype: STR_NULL,
            road_speed: 0,
            tramtype: STR_NULL,
            tram_speed: 0,
            town_can_upgrade: None,
        }
    }
}

impl TileDesc {
    /// `td.railtype` and `td.rail_speed` of the tile's rail type.
    pub(crate) fn set_rail_type(&mut self, world: &World<'_>, tile: TileIndex) {
        let rti = crate::rail::get_rail_type_info(world.get_rail_type(tile));
        self.rail_speed = rti.max_speed();
        self.railtype = rti.name();
    }

    /// `td.grf` of a file: the name of its current config, which the original takes untested.
    #[expect(unsafe_code, reason = "reads the live config of a file in use")]
    pub(crate) fn set_grf(&mut self, grfid: u32) {
        let config = crate::newgrf_config::get_grf_config(grfid, u32::MAX);
        // SAFETY: As in the original, a file that defines something on the map has a live config
        // in the current list; the borrow ends with the statement.
        self.grf = Some(unsafe { (*config).get_name().bytes() }.to_vec());
    }
}

/// `GetTileDesc`: get a description of a tile (for the 'land area information' tool).
///
/// `td` already has what a tile without that member shows: the caller sets `owner_type[0]`.
#[expect(
    unsafe_code,
    reason = "the original indexes its table by the type unchecked, and the map holds only its types"
)]
pub fn get_tile_desc(tile: TileIndex, td: &mut TileDesc) {
    let world = &World::new(shared());
    match world.kind(tile) {
        TileType::MP_CLEAR => crate::clear_cmd::get_tile_desc_clear(world, tile, td),
        TileType::MP_RAILWAY => crate::rail_cmd::get_tile_desc_track(world, tile, td),
        TileType::MP_ROAD => crate::road_cmd::get_tile_desc_road(world, tile, td),
        TileType::MP_HOUSE => crate::town::house::get_tile_desc_town(world, tile, td),
        TileType::MP_TREES => crate::tree_cmd::get_tile_desc_trees(world, tile, td),
        TileType::MP_STATION => {
            crate::station_cmd::describe::get_tile_desc_station(world, tile, td);
        }
        TileType::MP_WATER => crate::water_cmd::get_tile_desc_water(world, tile, td),
        TileType::MP_VOID => crate::void_cmd::get_tile_desc_void(td),
        TileType::MP_INDUSTRY => crate::industry::tile::get_tile_desc_industry(world, tile, td),
        TileType::MP_TUNNELBRIDGE => {
            crate::tunnelbridge_cmd::get_tile_desc_tunnel_bridge(world, tile, td);
        }
        TileType::MP_OBJECT => crate::objects::get_tile_desc_object(world, tile, td),
        // SAFETY: `_tile_type_procs[GetTileType(tile)]` indexes its 16 entries without a check,
        // and only the original tile types above are ever stored.
        _ => unsafe { std::hint::unreachable_unchecked() },
    }
}

/// `ClickTile`: called when a tile is clicked. Returns whether the click did something.
#[expect(
    unsafe_code,
    reason = "the original indexes its table by the type unchecked, and the map holds only its types"
)]
pub(crate) fn click_tile(tile: TileIndex) -> bool {
    let world = &World::new(shared());
    match world.kind(tile) {
        TileType::MP_RAILWAY => crate::rail_cmd::click_tile_track(world, tile),
        TileType::MP_ROAD => crate::road_cmd::click_tile_road(world, tile),
        TileType::MP_STATION => crate::station_cmd::describe::click_tile_station(world, tile),
        TileType::MP_WATER => crate::water_cmd::click_tile_water(world, tile),
        TileType::MP_INDUSTRY => crate::industry::tile::click_tile_industry(world, tile),
        TileType::MP_OBJECT => crate::objects::click_tile_object(world, tile),
        TileType::MP_CLEAR
        | TileType::MP_HOUSE
        | TileType::MP_TREES
        | TileType::MP_VOID
        | TileType::MP_TUNNELBRIDGE => false,
        // SAFETY: As in `get_tile_desc`.
        _ => unsafe { std::hint::unreachable_unchecked() },
    }
}

/// `MayAnimateTile`: test if a tile may be animated: whether the type of the tile has a
/// handler for tile animation.
pub(crate) fn may_animate_tile(map: &crate::map_func::World<'_>, tile: TileIndex) -> bool {
    has_animate_tile_proc(map.kind(tile))
}
/// `_tile_type_procs[kind]->animate_tile_proc != nullptr`: whether tiles of `kind` have a
/// handler for tile animation.
pub(crate) const fn has_animate_tile_proc(kind: TileType) -> bool {
    matches!(
        kind,
        TileType::MP_HOUSE | TileType::MP_STATION | TileType::MP_INDUSTRY | TileType::MP_OBJECT
    )
}
/// `MayAnimateTile`, for `tile_cmd.h`'s inline facade.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_may_animate_abi(tile: u32) -> u8 {
    let map = crate::map_func::World::new(crate::animated_tile::services().shared());
    u8::from(may_animate_tile(&map, TileIndex::from_base(tile)))
}

/// Native `VehicleEnterTileState`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleEnterTileState(u8);
crate::enum_type::impl_underlying!(VehicleEnterTileState, u8; #[cfg(test)] from_underlying);
impl VehicleEnterTileState {
    /// The vehicle entered a station
    pub const EnteredStation: Self = Self(0);
    /// The vehicle either entered a bridge, tunnel or depot tile (this includes the last
    /// tile of the bridge/tunnel)
    pub const EnteredWormhole: Self = Self(1);
    /// The vehicle cannot enter the tile
    pub const CannotEnter: Self = Self(2);
}
/// Native `VehicleEnterTileStates`; elements are `VehicleEnterTileState` bit positions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleEnterTileStates(u8);
crate::strong_typedef_type::impl_base!(VehicleEnterTileStates, u8);
crate::base_bitset_type::impl_enum_bitset!(
    VehicleEnterTileStates, VehicleEnterTileState, u8;
    from_element, test
);

/// `AddAcceptedCargo`: the tile type's `add_accepted_cargo_proc`, with a fresh
/// dummy mask when the caller passes none. Only houses, industries and objects
/// have one. The type is read through the caller's entry descriptor.
pub(crate) fn add_accepted_cargo(
    world: &crate::map_func::World<'_>,
    tile: TileIndex,
    acceptance: &mut CargoArray,
    always_accepted: *mut CargoTypes,
    c: &crate::station::Ctx<'_>,
) {
    let kind = world.kind(tile);
    if !matches!(
        kind,
        TileType::MP_HOUSE | TileType::MP_INDUSTRY | TileType::MP_OBJECT
    ) {
        return;
    }
    let mut dummy = CargoTypes::from_base(0);
    let always = if always_accepted.is_null() {
        &raw mut dummy
    } else {
        always_accepted
    };
    // SAFETY: Live immutable tables; both outputs outlive the synchronous procs.
    unsafe {
        let always = &mut *always;
        match kind {
            TileType::MP_HOUSE => {
                crate::town::house::add_accepted_cargo_town(
                    c.c.town, c.s, tile, acceptance, always,
                );
            }
            TileType::MP_INDUSTRY => {
                crate::industry::tile::add_accepted_cargo_industry(
                    tile,
                    acceptance,
                    always,
                    &*c.c.industry_tile,
                );
            }
            _ => {
                crate::objects::add_accepted_cargo_object(&*c.c.object, tile, acceptance, always);
            }
        }
    }
}

/// `AddProducedCargo`: the tile type's `add_produced_cargo_proc`. Only houses
/// and objects have one. The type is read through the caller's entry descriptor.
pub(crate) fn add_produced_cargo(
    world: &crate::map_func::World<'_>,
    tile: TileIndex,
    produced: &mut CargoArray,
    c: &crate::station::Ctx<'_>,
) {
    // SAFETY: Live immutable tables; the output outlives the synchronous procs.
    unsafe {
        match world.kind(tile) {
            TileType::MP_HOUSE => {
                crate::town::house::add_produced_cargo_town(c.c.town, c.s, tile, produced);
            }
            TileType::MP_OBJECT => {
                crate::objects::add_produced_cargo_object(&*c.c.object, tile, &mut *produced);
            }
            _ => {}
        }
    }
}

/// `AddAcceptedCargo`, for the land information window.
///
/// # Safety
/// `acceptance` is the caller's live `CargoArray`, and `always_accepted` its live mask or null.
#[expect(unsafe_code, reason = "a C ABI export that fills the caller's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_add_accepted_cargo(
    tile: TileIndex,
    acceptance: *mut u32,
    always_accepted: *mut u64,
) {
    let world = &World::new(shared());
    // SAFETY: The caller's array, which nothing else reaches during the call.
    let acceptance = unsafe { &mut *acceptance.cast::<CargoArray>() };
    add_accepted_cargo(
        world,
        tile,
        acceptance,
        always_accepted.cast(),
        &crate::station::Ctx::from_world(world),
    );
}

/// `AddAcceptedCargo(tile, acceptance, nullptr)`, for the windows: the cargo that a tile accepts.
#[must_use]
pub fn accepted_cargo_of_tile(tile: TileIndex) -> CargoArray {
    let world = &World::new(shared());
    let mut acceptance = EMPTY_CARGO_ARRAY;
    let c = crate::station::Ctx::from_world(world);
    add_accepted_cargo(world, tile, &mut acceptance, std::ptr::null_mut(), &c);
    acceptance
}

/// `AddProducedCargo`, for the console fixtures of objects and towns.
///
/// # Safety
/// `produced` is the caller's live `CargoArray`.
#[expect(unsafe_code, reason = "a C ABI export that fills the caller's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_add_produced_cargo(tile: TileIndex, produced: *mut u32) {
    let world = &World::new(shared());
    // SAFETY: The caller's array, which nothing else reaches during the call.
    let produced = unsafe { &mut *produced.cast::<CargoArray>() };
    add_produced_cargo(
        world,
        tile,
        produced,
        &crate::station::Ctx::from_world(world),
    );
}

#[cfg(test)]
mod tests;
