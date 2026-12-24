/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Commands related to clearing and terraforming: `CmdLandscapeClear` and `CmdClearArea`
//! (`landscape.cpp`) and `terraform_cmd.cpp`, with the dispatch that
//! `_tile_type_procs[GetTileType(tile)]` stands for.
//!
//! Entry contract: the game-state mutex is held; the tables a [`LandscapeServices`] names
//! are live for the call; each cost slot is a live native `CommandCost`, exclusively this
//! call's; and a company's finances pointer is live until the command returns. The clear
//! and terraform limits are read and written by field-sized loads and stores through that
//! pointer, with no reference formed, since the nested clear commands write the same
//! fields.
use crate::bitmath_func::gb;
use crate::command::with_cost;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_base::CompanyInfrastructure;
use crate::company_type::CompanyID;
use crate::direction_type::DiagDirection;
use crate::economy_type::Price;
use crate::effectvehicle_func::EffectVehicleType;
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::map_func::{self, Map};
use crate::map_type::LevelMode;
use crate::openttd::GameMode;
use crate::script_object::PackCommand;
use crate::services::{CommandCost, CommandCostServices, CommandServices, Cost, Services};
use crate::services_assert::native_assert;
use crate::slope_type::Slope;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_ALREADY_AT_SEA_LEVEL, STR_ERROR_ALREADY_LEVELLED,
    STR_ERROR_BRIDGE_TOO_HIGH_AFTER_LOWER_LAND, STR_ERROR_CAN_T_BUILD_ON_WATER,
    STR_ERROR_CLEARING_LIMIT_REACHED, STR_ERROR_EXCAVATION_WOULD_DAMAGE,
    STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST, STR_ERROR_MUST_DEMOLISH_CANAL_FIRST,
    STR_ERROR_TERRAFORM_LIMIT_REACHED, STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP, STR_ERROR_TOO_HIGH,
};
use crate::tile_map::{set_tile_height, tile_height_in};
use crate::tile_type::{TILE_SIZE, TileIndex, TileType};
use crate::tilearea::TileIterator;
use crate::water_map::WaterClass;
use std::collections::{BTreeMap, BTreeSet};
use std::ptr::{addr_of, addr_of_mut};

/// The tables the landscape commands reach.
#[repr(C)]
pub struct LandscapeServices {
    /// The command lifecycle and command-check services.
    pub commands: *const CommandServices,
    /// The native `CommandCost` operations.
    pub costs: *const CommandCostServices,
    /// Native `MarkTileDirtyByTile(tile, 0, height)`.
    pub mark_dirty_height: extern "C" fn(u32, i32),
    /// The shared service table.
    pub shared: *const Services,
    /// The tables of the tile type procs the two dispatches call.
    pub tile_procs: *const TileServices,
}
#[cfg(test)]
pub(crate) mod fixture;
/// The tables of the Rust tile owners whose clear and terraform procs the dispatches call.
#[repr(C)]
pub struct TileServices {
    /// The industry tiles' cost services.
    pub industry_costs: *const crate::industry::IndustryCostServices,
    /// The industry generation services.
    pub industry_generation: *const crate::industry::GenerationServices,
    /// The industry tiles' policy services.
    pub industry_policy: *const crate::industry::TilePolicyServices,
    /// The tile owners' tables.
    pub owners: *const crate::tile_owner::Services,
    /// The trees' tables.
    pub trees: *const crate::trees::TreeServices,
}

/// The arguments of `CmdClearArea`.
#[derive(Clone, Copy)]
struct CmdClearArea {
    /// End tile of area dragging.
    tile: TileIndex,
    /// Start tile of area dragging.
    start_tile: TileIndex,
    /// Whether to use the Orthogonal (false) or Diagonal (true) iterator.
    diagonal: bool,
}
/// The arguments of `CmdTerraformLand`.
#[derive(Clone, Copy)]
pub(crate) struct CmdTerraformLand {
    /// Tile to terraform.
    pub(crate) tile: TileIndex,
    /// Corners to terraform (`SLOPE_xxx`).
    pub(crate) slope: Slope,
    /// Direction; eg up (true) or down (false).
    pub(crate) dir_up: bool,
}

impl PackCommand for CmdTerraformLand {
    const PACKED_SIZE: usize = 6;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u8(self.slope.to_underlying())
            .write_bool(self.dir_up);
    }
}
/// The arguments of `CmdLevelLand`.
#[derive(Clone, Copy)]
pub(crate) struct CmdLevelLand {
    /// End tile of area-drag.
    pub(crate) tile: TileIndex,
    /// Start tile of area drag.
    pub(crate) start_tile: TileIndex,
    /// Whether to use the Orthogonal (false) or Diagonal (true) iterator.
    pub(crate) diagonal: bool,
    /// Mode of leveling `LevelMode`.
    pub(crate) lm: LevelMode,
}

impl PackCommand for CmdLevelLand {
    const PACKED_SIZE: usize = 10;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u32(self.start_tile.base())
            .write_bool(self.diagonal)
            .write_u8(self.lm.to_underlying());
    }
}

/// `CmdLandscapeClear`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdLandscapeClear {
    /// Tile to clear.
    pub(crate) tile: TileIndex,
}

impl PackCommand for CmdLandscapeClear {
    const PACKED_SIZE: usize = 4;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base());
    }
}

/// Set of tiles.
type TileIndexSet = BTreeSet<TileIndex>;
/// Mapping of tiles to their height.
type TileIndexToHeightMap = BTreeMap<TileIndex, i32>;

/// State of the terraforming.
#[derive(Default)]
struct TerraformerState {
    /// The tiles that need to be redrawn.
    dirty_tiles: TileIndexSet,
    /// The tiles for which the height has changed.
    tile_to_new_height: TileIndexToHeightMap,
}

/// Gets the `TileHeight` (height of north corner) of a tile as of current terraforming
/// progress.
#[allow(
    clippy::cast_possible_wrap,
    reason = "TerraformGetHeightOfTile returns TileHeight's uint as int"
)]
fn terraform_get_height_of_tile(
    map: &map_func::World<'_>,
    ts: &TerraformerState,
    tile: TileIndex,
) -> i32 {
    match ts.tile_to_new_height.get(&tile) {
        Some(&height) => height,
        None => tile_height_in(map, tile) as i32,
    }
}

/// Stores the `TileHeight` (height of north corner) of a tile in a `TerraformerState`.
fn terraform_set_height_of_tile(ts: &mut TerraformerState, tile: TileIndex, height: i32) {
    ts.tile_to_new_height.insert(tile, height);
}

/// Adds a tile to the `dirty_tiles` of a `TerraformerState`.
fn terraform_add_dirty_tile(ts: &mut TerraformerState, tile: TileIndex) {
    ts.dirty_tiles.insert(tile);
}

/// Adds all tiles that incident with the north corner of a specific tile to the
/// `dirty_tiles` of a `TerraformerState`.
fn terraform_add_dirty_tile_around(map: Map, ts: &mut TerraformerState, tile: TileIndex) {
    /* Make sure all tiles passed to TerraformAddDirtyTile are within [0, Map::Size()] */
    if map.tile_y(tile) >= 1 {
        terraform_add_dirty_tile(ts, tile + map.diff(0, -1));
    }
    if map.tile_y(tile) >= 1 && map.tile_x(tile) >= 1 {
        terraform_add_dirty_tile(ts, tile + map.diff(-1, -1));
    }
    if map.tile_x(tile) >= 1 {
        terraform_add_dirty_tile(ts, tile + map.diff(-1, 0));
    }
    terraform_add_dirty_tile(ts, tile);
}

/// Terraform the north corner of a tile to a specific height.
///
/// @param w The command context.
/// @param ts `TerraformerState`.
/// @param tile Tile.
/// @param height Aimed height.
/// @return Error code or cost.
#[allow(
    unsafe_code,
    reason = "the module's entry contract: the native scratch results"
)]
fn terraform_tile_height(
    w: &World<'_>,
    ts: &mut TerraformerState,
    total_cost: Cost<'_>,
    tile: TileIndex,
    height: i32,
) -> TileIndex {
    native_assert!(tile < w.map.types.count());

    /* Check range of destination height */
    if height < 0 {
        total_cost.error(STR_ERROR_ALREADY_AT_SEA_LEVEL);
        return TileIndex::INVALID_TILE;
    }
    if height > i32::from(w.s.settings().map_height_limit()) {
        total_cost.error(STR_ERROR_TOO_HIGH);
        return TileIndex::INVALID_TILE;
    }

    /*
     * Check if the terraforming has any effect.
     * This can only be true, if multiple corners of the start-tile are terraformed (i.e. the terraforming is done by towns/industries etc.).
     * In this case the terraforming should fail. (Don't know why.)
     */
    if height == terraform_get_height_of_tile(&w.map, ts, tile) {
        // CMD_ERROR
        total_cost.error(StringID::INVALID_STRING_ID);
        return TileIndex::INVALID_TILE;
    }

    /* Check "too close to edge of map". Only possible when freeform-edges is off. */
    let map = w.map.dimensions;
    let mut x = map.tile_x(tile);
    let mut y = map.tile_y(tile);
    if !w.s.settings().freeform_edges()
        && ((x <= 1) || (y <= 1) || (x >= map.max_x() - 1) || (y >= Map::max_y(w.map.size_y()) - 1))
    {
        /*
         * Determine a sensible error tile
         */
        if x == 1 {
            x = 0;
        }
        if y == 1 {
            y = 0;
        }
        total_cost.error(STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP);
        return map.tile_xy(x, y);
    }

    /* Mark incident tiles that are involved in the terraforming. */
    terraform_add_dirty_tile_around(map, ts, tile);

    /* Store the height modification */
    terraform_set_height_of_tile(ts, tile, height);

    // CommandCost total_cost(EXPENSES_CONSTRUCTION);
    total_cost.set(0);

    /* Increment cost */
    total_cost.add_cost(crate::company::price(Price::PR_TERRAFORM));

    /* Recurse to neighboured corners if height difference is larger than 1 */
    for dir in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
        let neighbour_tile = map.add_diff_c_wrap(tile, dir, w.map.size_y());

        /* Not using IsValidTile as we want to also change MP_VOID tiles, which IsValidTile excludes. */
        if neighbour_tile == TileIndex::INVALID_TILE {
            continue;
        }

        /* Get TileHeight of neighboured tile as of current terraform progress */
        let r = terraform_get_height_of_tile(&w.map, ts, neighbour_tile);
        let mut height_diff = height - r;

        /* Is the height difference to the neighboured corner greater than 1? */
        if height_diff.abs() > 1 {
            crate::witness::hit(crate::witness::LANDSCAPE_CMD_RECURSIVE);
            /* Terraform the neighboured corner. The resulting height difference should be 1. */
            height_diff += if height_diff < 0 { 1 } else { -1 };
            // SAFETY: The scratch result never escapes the call.
            let failed = unsafe {
                with_cost(w.c, |cost| {
                    let err_tile =
                        terraform_tile_height(w, ts, cost, neighbour_tile, r + height_diff);
                    if cost.failed() {
                        total_cost.take(cost);
                        return Some(err_tile);
                    }
                    total_cost.add_cost(cost.get_cost());
                    None
                })
            };
            if let Some(err_tile) = failed {
                return err_tile;
            }
        }
    }

    TileIndex::INVALID_TILE
}

/// The landscape commands' context: the tables of one entry and its map descriptor.
struct World<'a> {
    a: &'a LandscapeServices,
    s: &'a Services,
    c: &'a CommandCostServices,
    cmd: &'a CommandServices,
    map: map_func::World<'a>,
}
impl<'a> World<'a> {
    /// # Safety
    /// The module's entry contract.
    #[allow(unsafe_code, reason = "the module's entry contract")]
    unsafe fn new(a: &'a LandscapeServices) -> Self {
        // SAFETY: The module's entry contract.
        let (s, c, cmd) = unsafe { (&*a.shared, &*a.costs, &*a.commands) };
        Self {
            a,
            s,
            c,
            cmd,
            map: map_func::World::new(s),
        }
    }
    fn cost(&self, out: *mut CommandCost) -> Cost<'_> {
        Cost(out, self.c)
    }
    /// `coa != nullptr && coa->first_tile != t` over `FindClearedObject(t)`: whether the
    /// tile belongs to an object which was already cleared via another tile.
    fn indirectly_cleared(&self, t: TileIndex) -> bool {
        crate::objects::find_cleared_object(self.map.dimensions, t)
            .is_some_and(|coa| crate::objects::first_tile(coa) != t)
    }

    /// `_tile_type_procs[GetTileType(tile)]->clear_tile_proc(tile, flags)`, into `cost`.
    /// Each arm opens the scratch results its proc takes.
    #[allow(unsafe_code, reason = "the module's entry contract")]
    fn clear_tile_proc(&self, cost: Cost<'_>, tile: TileIndex, flags: DoCommandFlags) {
        // SAFETY: The module's entry contract; the scratch results never escape the call.
        unsafe {
            let procs = &*self.a.tile_procs;
            let owners = &*procs.owners;
            match self.map.kind(tile) {
                TileType::MP_CLEAR => crate::ground::clear_tile_clear(cost, tile, flags, self.s),
                TileType::MP_RAILWAY => with_cost(self.c, |ret| {
                    crate::rail_cmd::clear_tile_track(owners.rail, cost.0, ret.0, tile, flags);
                }),
                TileType::MP_ROAD => with_cost(self.c, |ret| {
                    crate::road_cmd::clear_tile_road(
                        &*(self.s.road_commands)(),
                        cost.0,
                        ret.0,
                        tile,
                        flags,
                    );
                }),
                TileType::MP_HOUSE => crate::town::house::clear_tile_town(
                    (*owners.objects).towns,
                    self.s,
                    cost.0,
                    tile,
                    flags,
                ),
                TileType::MP_TREES => cost.set(crate::trees::clear_tile_trees(
                    &crate::trees::Trees::new(procs.trees, self.s),
                    tile,
                    flags,
                )),
                TileType::MP_STATION => with_cost(self.c, |ret| {
                    with_cost(self.c, |error| {
                        crate::station_cmd::clear_tile_station(
                            owners.station,
                            cost.0,
                            ret.0,
                            error.0,
                            tile,
                            flags,
                        );
                    });
                }),
                TileType::MP_WATER => {
                    crate::water_cmd::clear_tile_water(&*owners.water, cost.0, tile, flags);
                }
                TileType::MP_VOID => crate::void_cmd::clear_tile_void(cost, tile, flags),
                TileType::MP_INDUSTRY => crate::industry::clear_tile_industry(
                    cost.0.cast(),
                    tile,
                    flags,
                    owners.industry,
                    procs.industry_policy,
                    procs.industry_costs,
                    procs.industry_generation,
                ),
                TileType::MP_TUNNELBRIDGE => with_cost(self.c, |ret| {
                    crate::tunnelbridge_cmd::clear_tile_tunnel_bridge(
                        &*owners.tunnel_bridge,
                        cost.0,
                        ret.0,
                        tile,
                        flags,
                    );
                }),
                TileType::MP_OBJECT => with_cost(self.c, |ret| {
                    crate::objects::clear_tile_object_entry(
                        &*owners.objects,
                        cost.0,
                        ret.0,
                        tile,
                        flags,
                    );
                }),
                // Like the native table, which the map's type indexes, the map holds
                // only defined tile types.
                _ => std::hint::unreachable_unchecked(),
            }
        }
    }

    /// `_tile_type_procs[GetTileType(tile)]->terraform_tile_proc(tile, flags, z_new,
    /// tileh_new)`, into `cost`. Each arm opens the scratch results its proc takes.
    #[allow(unsafe_code, reason = "the module's entry contract")]
    fn terraform_tile_proc(
        &self,
        cost: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        z_new: i32,
        tileh_new: Slope,
    ) {
        // SAFETY: The module's entry contract; the scratch results never escape the call.
        unsafe {
            let procs = &*self.a.tile_procs;
            let owners = &*procs.owners;
            match self.map.kind(tile) {
                // `TerraformTile_Clear` and `TerraformTile_Trees` are each this one call.
                TileType::MP_CLEAR | TileType::MP_TREES => {
                    self.do_landscape_clear(cost, flags, tile);
                }
                TileType::MP_RAILWAY => crate::rail_cmd::terraform_tile_track(
                    owners.rail,
                    cost.0,
                    tile,
                    flags,
                    z_new,
                    tileh_new,
                ),
                TileType::MP_ROAD => with_cost(self.c, |ret| {
                    crate::road_cmd::terraform_tile_road(
                        &*(self.s.road_commands)(),
                        cost.0,
                        ret.0,
                        tile,
                        flags,
                        z_new,
                        tileh_new,
                    );
                }),
                TileType::MP_HOUSE => crate::town::house::terraform_tile_town(
                    (*owners.objects).towns,
                    self.s,
                    cost.0,
                    tile,
                    flags,
                    z_new,
                    tileh_new,
                ),
                TileType::MP_STATION => crate::station_cmd::terraform_tile_station(
                    owners.station,
                    cost.0,
                    tile,
                    flags,
                    z_new,
                    tileh_new,
                ),
                TileType::MP_WATER => {
                    crate::water_cmd::terraform_tile_water(&*owners.water, cost.0, tile, flags);
                }
                TileType::MP_VOID => {
                    crate::void_cmd::terraform_tile_void(cost, tile, flags, z_new, tileh_new);
                }
                TileType::MP_INDUSTRY => crate::industry::terraform_tile_industry(
                    cost.0.cast(),
                    tile,
                    flags,
                    z_new,
                    tileh_new,
                    &crate::industry::TerraformServices {
                        shared: self.s,
                        tiles: &*owners.industry,
                        policy: &*procs.industry_policy,
                        costs: &*procs.industry_costs,
                    },
                ),
                TileType::MP_TUNNELBRIDGE => with_cost(self.c, |res| {
                    crate::tunnelbridge_cmd::terraform_tile_tunnel_bridge(
                        &*owners.tunnel_bridge,
                        cost.0,
                        res.0,
                        tile,
                        flags,
                        z_new,
                        tileh_new,
                    );
                }),
                TileType::MP_OBJECT => crate::objects::terraform_tile_object_entry(
                    &*owners.objects,
                    cost.0,
                    tile,
                    flags,
                    z_new,
                    tileh_new,
                ),
                // Like the native table, which the map's type indexes, the map holds
                // only defined tile types.
                _ => std::hint::unreachable_unchecked(),
            }
        }
    }

    /// `Command<CMD_LANDSCAPE_CLEAR>::Do(flags, tile)`.
    fn do_landscape_clear(&self, out: Cost<'_>, flags: DoCommandFlags, tile: TileIndex) {
        crate::command::command_do(self.cmd, out, tile, flags, |f| {
            self.cmd_landscape_clear(out, f, tile);
        });
    }

    /// `Command<CMD_TERRAFORM_LAND>::Do(flags, tile, slope, dir_up)`, returning its error
    /// tile. A rejected tile returns the default-constructed `TileIndex`, 0.
    fn do_terraform_land(
        &self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        tile: TileIndex,
        slope: Slope,
        dir_up: bool,
    ) -> TileIndex {
        TileIndex::from_base(crate::command::command_do(
            self.cmd,
            out,
            tile,
            flags,
            |f| {
                self.cmd_terraform_land(
                    out,
                    f,
                    &CmdTerraformLand {
                        tile,
                        slope,
                        dir_up,
                    },
                )
                .base()
            },
        ))
    }

    /// Clear a piece of landscape
    /// @param flags of operation to conduct
    /// @param tile tile to clear
    /// @return the cost of this operation or an error
    #[allow(
        clippy::cast_possible_wrap,
        reason = "CmdLandscapeClear's (int)GB(c->clear_limit, 16, 16)"
    )]
    #[allow(unsafe_code, reason = "the module's entry contract")]
    fn cmd_landscape_clear(&self, cost: Cost<'_>, flags: DoCommandFlags, tile: TileIndex) {
        // CommandCost cost(EXPENSES_CONSTRUCTION);
        cost.set(0);
        let mut do_clear = false;
        /* Test for stuff which results in water when cleared. Then add the cost to also clear the water. */
        if flags.test(DoCommandFlag::ForceClearTile)
            && self.map.has_tile_water_class(tile)
            && self.map.is_tile_on_water(tile)
            && !self.map.is_water_tile(tile)
            && !self.map.is_coast_tile(tile)
        {
            if flags.test(DoCommandFlag::Auto)
                && self.map.get_water_class(tile) == WaterClass::Canal
            {
                cost.error(STR_ERROR_MUST_DEMOLISH_CANAL_FIRST);
                return;
            }
            /* Buoy tiles are special as they can be cleared by anyone, but the underlying tile shouldn't be cleared if it has a different owner. */
            if !self.map.is_buoy_tile(tile)
                || self.map.owner(tile) == CompanyID::from_base((self.s.current_company)())
            {
                do_clear = true;
                cost.add_cost(if self.map.get_water_class(tile) == WaterClass::Canal {
                    crate::company::price(Price::PR_CLEAR_CANAL)
                } else {
                    crate::company::price(Price::PR_CLEAR_WATER)
                });
            }
        }

        let c = if flags
            .any(DoCommandFlags::from_element(DoCommandFlag::Auto).set(DoCommandFlag::Bankrupt))
        {
            std::ptr::null_mut()
        } else {
            crate::company::finances_if_valid(
                self.cmd.finance,
                CompanyID::from_base((self.s.current_company)()),
            )
        };
        // SAFETY: A valid company's finances; one field-sized load.
        if !c.is_null() && (gb(unsafe { addr_of!((*c).clear_limit).read() }, 16, 16) as i32) < 1 {
            cost.error(STR_ERROR_CLEARING_LIMIT_REACHED);
            return;
        }

        /* If this tile was the first tile which caused object destruction, always
         * pass it on to the tile_type_proc. That way multiple test runs and the exec run stay consistent. */
        if self.indirectly_cleared(tile) {
            /* If this tile belongs to an object which was already cleared via another tile, pretend it has been
             * already removed.
             * However, we need to check stuff, which is not the same for all object tiles. (e.g. being on water or not) */

            /* If a object is removed, it leaves either bare land or water. */
            if flags.test(DoCommandFlag::NoWater)
                && self.map.has_tile_water_class(tile)
                && self.map.is_tile_on_water(tile)
            {
                cost.error(STR_ERROR_CAN_T_BUILD_ON_WATER);
                return;
            }
        } else {
            // SAFETY: The scratch result never escapes the call.
            unsafe {
                with_cost(self.c, |ret| {
                    self.clear_tile_proc(ret, tile, flags);
                    cost.add_cost_from(ret);
                });
            }
        }

        if flags.test(DoCommandFlag::Execute) {
            if !c.is_null() {
                // SAFETY: A valid company's finances; field-sized load and store.
                unsafe {
                    let clear_limit = addr_of_mut!((*c).clear_limit);
                    clear_limit.write(clear_limit.read().wrapping_sub(1 << 16));
                }
            }
            if do_clear {
                if self.map.is_water_tile(tile) && self.map.is_canal(tile) {
                    let owner = self.map.owner(tile);
                    if crate::company_base::is_valid_id(self.s, owner) {
                        // SAFETY: A valid company's live infrastructure record.
                        unsafe {
                            CompanyInfrastructure::add_water(
                                CompanyInfrastructure::get(self.s, owner),
                                u32::MAX,
                            );
                        }
                        (self.cmd.infrastructure_dirty)(owner.base());
                    }
                }
                crate::ground::do_clear_square(tile, self.s);
                // SAFETY: The native getter supplies the immutable process-lifetime table.
                let water = unsafe { &*(self.s.water_services)() };
                crate::water::Flood::new(&self.map, water)
                    .clear_neighbour_non_flooding_states(tile);
            }
        }
    }

    /// Clear a big piece of landscape
    /// @param flags of operation to conduct
    /// @param tile end tile of area dragging
    /// @param `start_tile` start tile of area dragging
    /// @param diagonal Whether to use the Orthogonal (false) or Diagonal (true) iterator.
    /// @return the cost of this operation or an error
    #[allow(
        clippy::cast_possible_wrap,
        reason = "CmdClearArea's int limit holds GB(c->clear_limit, 16, 16)"
    )]
    #[allow(unsafe_code, reason = "the module's entry contract")]
    fn cmd_clear_area(
        &self,
        cost: Cost<'_>,
        last_error: Cost<'_>,
        ret: Cost<'_>,
        mut flags: DoCommandFlags,
        args: &CmdClearArea,
    ) -> i64 {
        let CmdClearArea {
            tile,
            start_tile,
            diagonal,
        } = *args;
        if start_tile >= self.map.types.count() {
            // CMD_ERROR
            cost.error(StringID::INVALID_STRING_ID);
            return 0;
        }

        let mut money =
            crate::company::get_available_money_for_command(self.cmd.shared, self.cmd.finance);
        // CommandCost cost(EXPENSES_CONSTRUCTION);
        cost.set(0);
        // CommandCost last_error = CMD_ERROR;
        last_error.error(StringID::INVALID_STRING_ID);
        let mut had_success = false;

        let c = if flags
            .any(DoCommandFlags::from_element(DoCommandFlag::Auto).set(DoCommandFlag::Bankrupt))
        {
            std::ptr::null_mut()
        } else {
            crate::company::finances_if_valid(
                self.cmd.finance,
                CompanyID::from_base((self.s.current_company)()),
            )
        };
        let mut limit = if c.is_null() {
            i32::MAX
        } else {
            // SAFETY: A valid company's finances; one field-sized load.
            gb(unsafe { addr_of!((*c).clear_limit).read() }, 16, 16) as i32
        };

        if tile != start_tile {
            flags = flags.set(DoCommandFlag::ForceClearTile);
        }

        let (map, size) = (self.map.dimensions, self.map.types.count());
        let mut iter = TileIterator::create(map, size, tile, start_tile, diagonal);
        while iter.tile() != TileIndex::INVALID_TILE {
            let t = iter.tile();
            self.do_landscape_clear(ret, flags.reset(DoCommandFlag::Execute), t);
            if ret.failed() {
                if had_success {
                    crate::witness::hit(crate::witness::LANDSCAPE_CMD_PARTIAL);
                }
                last_error.take(ret);

                /* We may not clear more tiles. */
                // SAFETY: A valid company's finances; one field-sized load.
                if !c.is_null() && gb(unsafe { addr_of!((*c).clear_limit).read() }, 16, 16) < 1 {
                    break;
                }
                iter.advance(map, size);
                continue;
            }

            had_success = true;
            if flags.test(DoCommandFlag::Execute) {
                money = money.saturating_sub(ret.get_cost());
                if ret.get_cost() > 0 && money < 0 {
                    return ret.get_cost();
                }
                // SAFETY: The discarded result never escapes the call.
                unsafe { with_cost(self.c, |done| self.do_landscape_clear(done, flags, t)) };

                /* draw explosion animation...
                 * Disable explosions when game is paused. Looks silly and blocks the view. */
                if (t == tile || t == start_tile) && crate::session::pause_mode().none() {
                    /* big explosion in two corners, or small explosion for single tiles */
                    let _ = crate::effect::create_effect_vehicle_above(
                        (map.tile_x(t) * TILE_SIZE + TILE_SIZE / 2).cast_signed(),
                        (map.tile_y(t) * TILE_SIZE + TILE_SIZE / 2).cast_signed(),
                        2,
                        if map.tile_x(tile) == map.tile_x(start_tile)
                            && map.tile_y(tile) == map.tile_y(start_tile)
                        {
                            EffectVehicleType::EV_EXPLOSION_SMALL
                        } else {
                            EffectVehicleType::EV_EXPLOSION_LARGE
                        },
                    );
                }
            } else {
                /* When we're at the clearing limit we better bail (unneed) testing as well. */
                if ret.get_cost() != 0 {
                    limit -= 1;
                    if limit <= 0 {
                        break;
                    }
                }
            }
            cost.add_cost(ret.get_cost());
            iter.advance(map, size);
        }

        // had_success ? cost : last_error
        if !had_success {
            cost.take(last_error);
        }
        0
    }

    /// Terraform land
    /// @param flags for this command type
    /// @param tile tile to terraform
    /// @param slope corners to terraform (`SLOPE_xxx`)
    /// @param `dir_up` direction; eg up (true) or down (false)
    /// @return the cost of this operation or an error
    #[allow(
        clippy::too_many_lines,
        reason = "CmdTerraformLand's body, kept as the original's one function"
    )]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "CmdTerraformLand's (uint32_t)ts.tile_to_new_height.size()"
    )]
    #[allow(unsafe_code, reason = "the module's entry contract")]
    fn cmd_terraform_land(
        &self,
        total_cost: Cost<'_>,
        flags: DoCommandFlags,
        args: &CmdTerraformLand,
    ) -> TileIndex {
        let CmdTerraformLand {
            tile,
            slope,
            dir_up,
        } = *args;
        // CommandCost total_cost(EXPENSES_CONSTRUCTION);
        total_cost.set(0);
        let direction = if dir_up { 1 } else { -1 };
        let mut ts = TerraformerState::default();
        let map = self.map.dimensions;

        /* Compute the costs and the terraforming result in a model of the landscape */
        // The four corner blocks differ only in their offset and guard: each terraforms
        // corner tile `t` to `TileHeight(t) + direction` and returns its error tile on
        // failure.
        let terraform_corner = |ts: &mut TerraformerState, t: TileIndex| -> Option<TileIndex> {
            // SAFETY: The scratch result never escapes the call.
            unsafe {
                with_cost(self.c, |cost| {
                    let err_tile = terraform_tile_height(
                        self,
                        ts,
                        cost,
                        t,
                        tile_height_in(&self.map, t)
                            .wrapping_add_signed(direction)
                            .cast_signed(),
                    );
                    if cost.failed() {
                        total_cost.take(cost);
                        return Some(err_tile);
                    }
                    total_cost.add_cost(cost.get_cost());
                    None
                })
            }
        };

        if (slope & Slope::SLOPE_W).to_underlying() != 0
            && (tile + map.diff(1, 0)) < self.map.types.count()
        {
            let t = tile + map.diff(1, 0);
            if let Some(err_tile) = terraform_corner(&mut ts, t) {
                return err_tile;
            }
        }

        if (slope & Slope::SLOPE_S).to_underlying() != 0
            && (tile + map.diff(1, 1)) < self.map.types.count()
        {
            let t = tile + map.diff(1, 1);
            if let Some(err_tile) = terraform_corner(&mut ts, t) {
                return err_tile;
            }
        }

        if (slope & Slope::SLOPE_E).to_underlying() != 0
            && (tile + map.diff(0, 1)) < self.map.types.count()
        {
            let t = tile + map.diff(0, 1);
            if let Some(err_tile) = terraform_corner(&mut ts, t) {
                return err_tile;
            }
        }

        if (slope & Slope::SLOPE_N).to_underlying() != 0 {
            let t = tile + map.diff(0, 0);
            if let Some(err_tile) = terraform_corner(&mut ts, t) {
                return err_tile;
            }
        }

        /* Check if the terraforming is valid wrt. tunnels, bridges and objects on the surface
         * Pass == 0: Collect tileareas which are caused to be auto-cleared.
         * Pass == 1: Collect the actual cost. */
        for pass in 0..2 {
            if pass == 1 {
                crate::witness::hit(crate::witness::LANDSCAPE_CMD_TWO_PASS);
            }
            for &t in &ts.dirty_tiles {
                native_assert!(t < self.map.types.count());
                /* MP_VOID tiles can be terraformed but as tunnels and bridges
                 * cannot go under / over these tiles they don't need checking. */
                if self.map.is_tile_type(t, TileType::MP_VOID) {
                    continue;
                }

                /* Find new heights of tile corners */
                let z_n = terraform_get_height_of_tile(&self.map, &ts, t + map.diff(0, 0));
                let z_w = terraform_get_height_of_tile(&self.map, &ts, t + map.diff(1, 0));
                let z_s = terraform_get_height_of_tile(&self.map, &ts, t + map.diff(1, 1));
                let z_e = terraform_get_height_of_tile(&self.map, &ts, t + map.diff(0, 1));

                /* Find min and max height of tile */
                let z_min = z_n.min(z_w).min(z_s).min(z_e);
                let z_max = z_n.max(z_w).max(z_s).max(z_e);

                /* Compute tile slope */
                let mut tileh = if z_max > z_min + 1 {
                    Slope::SLOPE_STEEP
                } else {
                    Slope::SLOPE_FLAT
                };
                if z_w > z_min {
                    tileh |= Slope::SLOPE_W;
                }
                if z_s > z_min {
                    tileh |= Slope::SLOPE_S;
                }
                if z_e > z_min {
                    tileh |= Slope::SLOPE_E;
                }
                if z_n > z_min {
                    tileh |= Slope::SLOPE_N;
                }

                if pass == 0 {
                    /* Check if bridge would take damage */
                    if self.map.is_bridge_above(t) {
                        let bridge_height = self
                            .map
                            .get_bridge_height(self.map.get_southern_bridge_end(t));

                        /* Check if bridge would take damage. */
                        if direction == 1 && bridge_height <= z_max {
                            total_cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
                            return t; // highlight the tile under the bridge
                        }

                        /* Is the bridge above not too high afterwards? */
                        if direction == -1
                            && bridge_height
                                > (z_min + i32::from(self.s.settings().max_bridge_height()))
                        {
                            total_cost.error(STR_ERROR_BRIDGE_TOO_HIGH_AFTER_LOWER_LAND);
                            return t;
                        }
                    }
                    /* Check if tunnel would take damage */
                    if direction == -1 && self.map.is_tunnel_in_way(t, z_min) {
                        total_cost.error(STR_ERROR_EXCAVATION_WOULD_DAMAGE);
                        return t; // highlight the tile above the tunnel
                    }
                }

                /* Is the tile already cleared? */
                let indirectly_cleared = self.indirectly_cleared(t);

                /* Check tiletype-specific things, and add extra-cost */
                // Backup<bool> old_generating_world(_generating_world);
                let old_generating_world = crate::genworld::generating();
                if crate::session::game_mode() == GameMode::GM_EDITOR {
                    crate::genworld::set_generating(true); // used to create green terraformed land
                }
                let mut tile_flags = flags
                    .set(DoCommandFlag::Auto)
                    .set(DoCommandFlag::ForceClearTile);
                if pass == 0 {
                    tile_flags = tile_flags.reset(DoCommandFlag::Execute);
                    tile_flags = tile_flags.set(DoCommandFlag::NoModifyTownRating);
                }
                // SAFETY: The scratch result never escapes the call.
                let failed = unsafe {
                    with_cost(self.c, |cost| {
                        if indirectly_cleared {
                            crate::witness::hit(crate::witness::LANDSCAPE_CMD_INDIRECT);
                            self.do_landscape_clear(cost, tile_flags, t);
                        } else {
                            self.terraform_tile_proc(cost, t, tile_flags, z_min, tileh);
                        }
                        // old_generating_world.Restore();
                        crate::genworld::set_generating(old_generating_world);
                        if cost.failed() {
                            total_cost.take(cost);
                            return true;
                        }
                        if pass == 1 {
                            total_cost.add_cost(cost.get_cost());
                        }
                        false
                    })
                };
                if failed {
                    return t;
                }
            }
        }

        let c = crate::company::finances_if_valid(
            self.cmd.finance,
            CompanyID::from_base((self.s.current_company)()),
        );
        // SAFETY: A valid company's finances; one field-sized load.
        if !c.is_null()
            && (gb(unsafe { addr_of!((*c).terraform_limit).read() }, 16, 16) as usize)
                < ts.tile_to_new_height.len()
        {
            total_cost.error(STR_ERROR_TERRAFORM_LIMIT_REACHED);
            return TileIndex::INVALID_TILE;
        }

        if flags.test(DoCommandFlag::Execute) {
            /* Mark affected areas dirty. */
            for &t in &ts.dirty_tiles {
                (self.s.mark_dirty)(t.base());
                let Some(&new_height) = ts.tile_to_new_height.get(&t) else {
                    continue;
                };
                (self.a.mark_dirty_height)(t.base(), new_height);
            }

            /* change the height */
            for (&t, &height) in &ts.tile_to_new_height {
                set_tile_height(&self.map, t, height.cast_unsigned());
            }

            if !c.is_null() {
                let count = ts.tile_to_new_height.len() as u32;
                // SAFETY: A valid company's finances; field-sized load and store.
                unsafe {
                    let terraform_limit = addr_of_mut!((*c).terraform_limit);
                    terraform_limit.write(terraform_limit.read().wrapping_sub(count << 16));
                }
            }
        }
        if total_cost.succeeded() {
            tile
        } else {
            TileIndex::INVALID_TILE
        }
    }

    /// Levels a selected (rectangle) area of land
    /// @param flags for this command type
    /// @param tile end tile of area-drag
    /// @param `start_tile` start tile of area drag
    /// @param diagonal Whether to use the Orthogonal (false) or Diagonal (true) iterator.
    /// @param `LevelMode` Mode of leveling `LevelMode`.
    /// @return the cost of this operation or an error
    #[allow(
        clippy::too_many_lines,
        reason = "CmdLevelLand's body, kept as the original's one function"
    )]
    #[allow(
        clippy::cast_possible_wrap,
        reason = "CmdLevelLand's int limit holds GB(c->terraform_limit, 16, 16)"
    )]
    #[allow(unsafe_code, reason = "the module's entry contract")]
    fn cmd_level_land(
        &self,
        cost: Cost<'_>,
        last_error: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: &CmdLevelLand,
    ) -> (i64, TileIndex) {
        let CmdLevelLand {
            tile,
            start_tile,
            diagonal,
            lm,
        } = *args;
        if start_tile >= self.map.types.count() {
            // CMD_ERROR
            cost.error(StringID::INVALID_STRING_ID);
            return (0, TileIndex::INVALID_TILE);
        }

        /* remember level height */
        let oldh = tile_height_in(&self.map, start_tile);

        /* compute new height */
        let mut h = oldh;
        match lm {
            LevelMode::LM_LEVEL => {}
            LevelMode::LM_RAISE => h = h.wrapping_add(1),
            LevelMode::LM_LOWER => h = h.wrapping_sub(1),
            _ => {
                // CMD_ERROR
                cost.error(StringID::INVALID_STRING_ID);
                return (0, TileIndex::INVALID_TILE);
            }
        }

        /* Check range of destination height */
        if h > u32::from(self.s.settings().map_height_limit()) {
            cost.error(if oldh == 0 {
                STR_ERROR_ALREADY_AT_SEA_LEVEL
            } else {
                STR_ERROR_TOO_HIGH
            });
            return (0, TileIndex::INVALID_TILE);
        }

        let mut money =
            crate::company::get_available_money_for_command(self.cmd.shared, self.cmd.finance);
        // CommandCost cost(EXPENSES_CONSTRUCTION);
        cost.set(0);
        last_error.error(if lm == LevelMode::LM_LEVEL {
            STR_ERROR_ALREADY_LEVELLED
        } else {
            StringID::INVALID_STRING_ID
        });
        let mut had_success = false;

        let c = crate::company::finances_if_valid(
            self.cmd.finance,
            CompanyID::from_base((self.s.current_company)()),
        );
        let mut limit = if c.is_null() {
            i32::MAX
        } else {
            // SAFETY: A valid company's finances; one field-sized load.
            gb(unsafe { addr_of!((*c).terraform_limit).read() }, 16, 16) as i32
        };
        if limit == 0 {
            cost.error(STR_ERROR_TERRAFORM_LIMIT_REACHED);
            return (0, TileIndex::INVALID_TILE);
        }

        let mut error_tile = TileIndex::INVALID_TILE;
        let (map, size) = (self.map.dimensions, self.map.types.count());
        let mut iter = TileIterator::create(map, size, tile, start_tile, diagonal);
        while iter.tile() != TileIndex::INVALID_TILE {
            let t = iter.tile();
            let mut curh = tile_height_in(&self.map, t);
            while curh != h {
                error_tile = self.do_terraform_land(
                    ret,
                    flags.reset(DoCommandFlag::Execute),
                    t,
                    Slope::SLOPE_N,
                    curh <= h,
                );
                if ret.failed() {
                    last_error.take(ret);

                    /* Did we reach the limit? */
                    if last_error.get_error_message() == STR_ERROR_TERRAFORM_LIMIT_REACHED {
                        limit = 0;
                    }
                    break;
                }

                if flags.test(DoCommandFlag::Execute) {
                    money = money.saturating_sub(ret.get_cost());
                    if money < 0 {
                        return (ret.get_cost(), error_tile);
                    }
                    // SAFETY: The discarded result never escapes the call.
                    unsafe {
                        with_cost(self.c, |done| {
                            self.do_terraform_land(done, flags, t, Slope::SLOPE_N, curh <= h);
                        });
                    }
                } else {
                    /* When we're at the terraform limit we better bail (unneeded) testing as well.
                     * This will probably cause the terraforming cost to be underestimated, but only
                     * when it's near the terraforming limit. Even then, the estimation is
                     * completely off due to it basically counting terraforming double, so it being
                     * cut off earlier might even give a better estimate in some cases. */
                    limit -= 1;
                    if limit <= 0 {
                        had_success = true;
                        break;
                    }
                }

                cost.add_cost(ret.get_cost());
                curh = curh.wrapping_add_signed(if curh > h { -1 } else { 1 });
                had_success = true;
            }

            if limit <= 0 {
                break;
            }
            iter.advance(map, size);
        }

        // CommandCost cc_ret = had_success ? cost : last_error;
        if !had_success {
            cost.take(last_error);
        }
        (0, if cost.succeeded() { tile } else { error_tile })
    }
}

/// `Command<CMD_LANDSCAPE_CLEAR>::Do(flags, tile)` for every Rust owner.
#[allow(
    unsafe_code,
    reason = "the module's entry contract: the getter's process-lifetime table and the caller's cost slot"
)]
pub(crate) fn clear_command(
    commands: &CommandServices,
    out: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    // SAFETY: The getter lends the immutable process-lifetime tables; the calling command
    // owns its native result and the serialized map for this invocation.
    let world = unsafe { World::new(&*(commands.landscape_commands)()) };
    world.do_landscape_clear(world.cost(out), flags, tile);
}

/// `Command<CMD_TERRAFORM_LAND>::Do(flags, tile, slope, dir_up)` for every Rust owner,
/// returning the command's error tile.
#[allow(
    unsafe_code,
    reason = "the module's entry contract: the getter's process-lifetime table and the caller's cost slot"
)]
pub(crate) fn terraform_command(
    commands: &CommandServices,
    out: *mut CommandCost,
    tile: TileIndex,
    slope: Slope,
    dir_up: bool,
    flags: DoCommandFlags,
) -> TileIndex {
    // SAFETY: The getter lends the immutable process-lifetime tables; the calling command
    // owns its native result and the serialized map for this invocation.
    let world = unsafe { World::new(&*(commands.landscape_commands)()) };
    world.do_terraform_land(world.cost(out), flags, tile, slope, dir_up)
}

// The exports below are the native command facades' shims: each takes the command's
// parameters as base integers, with the facade's results, and builds the command's
// argument struct. Every entry shares the module's contract.

/// `CmdLandscapeClear`.
/// # Safety
/// The module's entry contract.
#[allow(unsafe_code, reason = "export attribute; the module's entry contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_landscape_clear(
    a: &LandscapeServices,
    out: *mut CommandCost,
    tile: u32,
    flags: u16,
) {
    // SAFETY: The module's entry contract.
    let w = unsafe { World::new(a) };
    w.cmd_landscape_clear(
        w.cost(out),
        DoCommandFlags::from_base(flags),
        TileIndex::from_base(tile),
    );
}
/// `CmdClearArea`; returns the tuple's `Money`.
/// # Safety
/// The module's entry contract; the three results are distinct.
#[allow(unsafe_code, reason = "export attribute; the module's entry contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_landscape_clear_area(
    a: &LandscapeServices,
    out: *mut CommandCost,
    last_error: *mut CommandCost,
    ret: *mut CommandCost,
    tile: u32,
    start_tile: u32,
    diagonal: bool,
    flags: u16,
) -> i64 {
    // SAFETY: The module's entry contract.
    let w = unsafe { World::new(a) };
    w.cmd_clear_area(
        w.cost(out),
        w.cost(last_error),
        w.cost(ret),
        DoCommandFlags::from_base(flags),
        &CmdClearArea {
            tile: TileIndex::from_base(tile),
            start_tile: TileIndex::from_base(start_tile),
            diagonal,
        },
    )
}
/// `CmdTerraformLand`; returns the tuple's `TileIndex`. Its `Money` is the constant 0,
/// which the facade supplies.
/// # Safety
/// The module's entry contract.
#[allow(unsafe_code, reason = "export attribute; the module's entry contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_landscape_terraform(
    a: &LandscapeServices,
    out: *mut CommandCost,
    tile: u32,
    slope: u8,
    dir_up: bool,
    flags: u16,
) -> u32 {
    // SAFETY: The module's entry contract.
    let w = unsafe { World::new(a) };
    w.cmd_terraform_land(
        w.cost(out),
        DoCommandFlags::from_base(flags),
        &CmdTerraformLand {
            tile: TileIndex::from_base(tile),
            slope: Slope::from_underlying(slope),
            dir_up,
        },
    )
    .base()
}
/// `CmdLevelLand`; returns the tuple's `TileIndex` and writes its `Money` to `extra`.
/// # Safety
/// The module's entry contract; the three results are distinct.
#[allow(unsafe_code, reason = "export attribute; the module's entry contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_landscape_level(
    a: &LandscapeServices,
    out: *mut CommandCost,
    last_error: *mut CommandCost,
    ret: *mut CommandCost,
    tile: u32,
    start_tile: u32,
    diagonal: bool,
    lm: u8,
    flags: u16,
    extra: &mut i64,
) -> u32 {
    // SAFETY: The module's entry contract.
    let w = unsafe { World::new(a) };
    let (money, error_tile) = w.cmd_level_land(
        w.cost(out),
        w.cost(last_error),
        w.cost(ret),
        DoCommandFlags::from_base(flags),
        &CmdLevelLand {
            tile: TileIndex::from_base(tile),
            start_tile: TileIndex::from_base(start_tile),
            diagonal,
            lm: LevelMode::from_underlying(lm),
        },
    );
    *extra = money;
    error_tile.base()
}

#[cfg(test)]
mod tests {
    use super::{LandscapeServices, TerraformerState, World};
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, fixture};
    use crate::services::CommandCost;
    use crate::table::strings::STR_ERROR_ALREADY_AT_SEA_LEVEL;
    use crate::tile_type::TileIndex;
    use std::cell::RefCell;

    /// One callback the entry makes, in order.
    #[derive(Debug, PartialEq, Eq)]
    enum Call {
        /// A failed native assertion.
        FailedCheck,
        /// `CommandCost(message)` written to the result.
        Error(u32),
    }
    thread_local! {
        static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    }
    extern "C" fn record_failed_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        CALLS.with_borrow_mut(|calls| calls.push(Call::FailedCheck));
    }
    extern "C" fn error(_: *mut CommandCost, message: u32) {
        CALLS.with_borrow_mut(|calls| calls.push(Call::Error(message)));
    }
    extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
        unreachable!("the test draws nothing")
    }

    /// `TerraformTileHeight` asserts `tile < Map::Size()` before its range checks of the
    /// height (`terraform_cmd.cpp:101`). The commands never pass such a tile: with a
    /// recording check, a tile at `Map::Size()` with a negative height reports the
    /// assertion once, before the first height check writes
    /// `STR_ERROR_ALREADY_AT_SEA_LEVEL` and returns, with no map read.
    #[test]
    #[allow(unsafe_code)]
    fn terraform_tile_height_asserts_the_tile_before_its_height_checks() {
        if crate::services_assert::isolate_test_check(
            "landscape_cmd::tests::terraform_tile_height_asserts_the_tile_before_its_height_checks",
            record_failed_check,
        ) {
            return;
        }
        // A 64x64 map; its tiles' fields are never read.
        let base: Vec<_> = (0..4096)
            .map(|_| BaseTileLayout {
                r#type: 0,
                height: 0,
                m1: 0,
                m2: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let extended: Vec<_> = (0..4096)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        fixture::set(
            TileTypeAllocation {
                base: base.as_ptr(),
                extended: extended.as_ptr(),
                count: 4096,
                assertions: true,
            },
            6,
        );
        let mut shared = crate::services::fixture(std::ptr::null_mut(), random);
        shared.map = fixture::statics();
        let costs = crate::services::CommandCostServices {
            error,
            ..crate::test_tables::COMMAND_COSTS
        };
        let commands = crate::test_tables::COMMANDS;
        let landscape = LandscapeServices {
            shared: &raw const shared,
            costs: &raw const costs,
            commands: &raw const commands,
            ..crate::test_tables::LANDSCAPE
        };
        // SAFETY: The tables are this frame's; the cost slot is never dereferenced by the
        // recording `error`.
        let w = unsafe { World::new(&landscape) };
        let mut ts = TerraformerState::default();
        let err_tile = super::terraform_tile_height(
            &w,
            &mut ts,
            w.cost(std::ptr::null_mut()),
            TileIndex::from_base(4096),
            -1,
        );

        assert_eq!(err_tile, TileIndex::INVALID_TILE);
        assert_eq!(
            CALLS.take(),
            [
                Call::FailedCheck,
                Call::Error(STR_ERROR_ALREADY_AT_SEA_LEVEL.base())
            ]
        );
        assert!(ts.dirty_tiles.is_empty() && ts.tile_to_new_height.is_empty());
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDLandscapeCommandServices" ["landscape"] => crate::landscape_cmd::LandscapeServices {
        commands,
        costs,
        mark_dirty_height,
        shared,
        tile_procs,
    };
    "OpenTTDLandscapeTileServices" ["landscape"] => crate::landscape_cmd::TileServices {
        industry_costs,
        industry_generation,
        industry_policy,
        owners,
        trees,
    };
}

#[cfg(test)]
mod packing_tests {
    use super::*;
    use crate::script_object::packed;

    /// Each argument struct with distinct field values packs to the little-endian bytes of
    /// its command's parameters in their order and native widths (`misc/endian_buffer.hpp`),
    /// as the network and `ScriptObject::DoPlanned` read them.
    #[test]
    fn arguments_pack_as_the_native_parameter_tuple() {
        // CmdTerraformLand(flags, TileIndex tile, Slope slope, bool dir_up)
        assert_eq!(
            packed(&CmdTerraformLand {
                tile: TileIndex::from_base(0x1413_1211),
                slope: crate::slope_type::Slope::from_underlying(0x15),
                dir_up: true,
            }),
            [0x11, 0x12, 0x13, 0x14, 0x15, 0x01]
        );
        // CmdLevelLand(flags, TileIndex tile, TileIndex start_tile, bool diagonal, LevelMode lm)
        assert_eq!(
            packed(&CmdLevelLand {
                tile: TileIndex::from_base(0x1A19_1817),
                start_tile: TileIndex::from_base(0x1E1D_1C1B),
                diagonal: false,
                lm: crate::map_type::LevelMode::from_underlying(0x20),
            }),
            [0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x00, 0x20]
        );
        // CmdLandscapeClear(flags, TileIndex tile)
        assert_eq!(
            packed(&CmdLandscapeClear {
                tile: TileIndex::from_base(0x2423_2221),
            }),
            [0x21, 0x22, 0x23, 0x24]
        );
    }
}
