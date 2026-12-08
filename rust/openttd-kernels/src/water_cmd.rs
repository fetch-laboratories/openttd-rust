/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Water construction, clearing, restoration and tile policy. Map and pool identities and
//! `CommandCost` storage stay native; nested clear commands may reenter any owner.
#![allow(
    unsafe_code,
    missing_docs,
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::if_not_else
)]
use crate::command_type::DoCommandFlag;
use crate::company_base::CompanyInfrastructure;
use crate::company_type::CompanyID;
use crate::company_type::{INVALID_OWNER, OWNER_NONE, OWNER_WATER};
use crate::direction_type::DiagDirection;
use crate::direction_type::INVALID_DIAGDIR;
use crate::services::{
    CommandCost, CommandCostServices, CommandServices, Cost, Map, Services, WaterClass,
};
use crate::slope_func::{
    get_inclined_slope_direction_raw, is_inclined_slope_raw, is_slope_with_one_corner_raised_raw,
};
use crate::strings_type::INVALID_STRING_ID;
use crate::table::strings::{
    STR_ERROR_ALREADY_BUILT, STR_ERROR_BRIDGE_TOO_LOW_FOR_LOCK,
    STR_ERROR_BUILDING_MUST_BE_DEMOLISHED, STR_ERROR_CAN_T_BUILD_ON_WATER,
    STR_ERROR_FLAT_LAND_REQUIRED, STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION,
    STR_ERROR_MUST_BE_BUILT_ON_WATER, STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST,
    STR_ERROR_MUST_DEMOLISH_CANAL_FIRST, STR_ERROR_SITE_UNSUITABLE,
    STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP,
};
use crate::tile_type::{INVALID_TILE, MP_WATER, TileIndex};
use crate::viewport_func::TILE_HEIGHT_STEP;
use crate::water::{RIVER_OFFSET_DESERT_DISTANCE, WaterServices};
use crate::witness as w;

pub use crate::direction_type::Axis;
pub use crate::water_map::DepotPart;
pub use crate::water_map::{LockPart, WaterTileType};
#[repr(C)]
pub struct WaterCommandServices {
    pub shared: *const Services,
    pub cost: *const CommandCostServices,
    pub command: *const CommandServices,
    pub water: *const WaterServices,
    pub rail: *const crate::rail_cmd::RailCommandServices,
    pub water_type: extern "C" fn(u32) -> WaterTileType,
    pub lock_part: extern "C" fn(u32) -> LockPart,
    pub lock_direction: extern "C" fn(u32) -> crate::services::DiagDirection,
    pub other_depot_tile: extern "C" fn(u32) -> u32,
    pub restoration: crate::water::RestorationServices,
    pub environment: crate::services::EnvironmentServices,
    pub make_depot: extern "C" fn(u32, u8, u16, DepotPart, Axis, WaterClass),
    pub make_lock_tile:
        extern "C" fn(u32, u8, LockPart, crate::services::DiagDirection, WaterClass),
}
const FACTOR: u32 = 2;

/// `GetLockPartMinimalBridgeHeight`.
fn get_lock_part_minimal_bridge_height(lock_part: usize) -> i32 {
    const MINIMAL_BRIDGE_HEIGHT: [u8; 3] = [
        2, // LockPart::Middle
        3, // LockPart::Lower
        2, // LockPart::Upper
    ];
    i32::from(MINIMAL_BRIDGE_HEIGHT[lock_part])
}

struct World<'a> {
    a: &'a WaterCommandServices,
    s: &'a Services,
    c: &'a CommandCostServices,
    cmd: &'a CommandServices,
    water: &'a WaterServices,
    size_x: u32,
    size_y: u32,
    map: Map,
}
impl World<'_> {
    unsafe fn new(a: *const WaterCommandServices) -> Self {
        // SAFETY: Each facade supplies immutable process-lifetime tables under
        // the game-state mutex. Only these tables are borrowed, never world state.
        let (a, s, c, cmd, water) = unsafe {
            (
                &*a,
                &*(*a).shared,
                &*(*a).cost,
                &*(*a).command,
                &*(*a).water,
            )
        };
        let size_x = (s.map_max_x)() + 1;
        Self {
            a,
            s,
            c,
            cmd,
            water,
            size_x,
            size_y: (s.map_max_y)() + 1,
            map: {
                let mut map = s.map();
                map.log_x = size_x.trailing_zeros();
                map
            },
        }
    }
    fn error(&self, out: *mut CommandCost, string: u32) {
        (self.c.error)(out, string);
    }
    fn expense(&self, out: *mut CommandCost, money: i64) {
        (self.c.expense_money)(out, 0, money);
    }
    fn failed(&self, out: *const CommandCost) -> bool {
        !(self.c.success)(out)
    }
    fn take_failure(&self, out: *mut CommandCost, ret: *mut CommandCost) -> bool {
        if self.failed(ret) {
            (self.c.move_cost)(out, ret);
            true
        } else {
            false
        }
    }
    fn clear_command(&self, ret: *mut CommandCost, tile: u32, flags: u16) {
        crate::landscape_cmd::clear_command_raw(self.cmd, ret, tile, flags);
    }
    fn cost(&self, ret: *mut CommandCost) -> Cost<'_> {
        Cost(ret, self.c)
    }
    fn class(&self, t: u32) -> u8 {
        crate::map_func::World::new(self.s)
            .get_water_class(TileIndex(t))
            .0
    }
    fn rail(&self) -> &crate::rail_cmd::RailCommandServices {
        // SAFETY: native getter supplies an immutable process-lifetime table.
        unsafe { &*self.a.rail }
    }
    fn bridge_height(&self, tile: u32) -> i32 {
        let w = crate::map_func::World::new(self.s);
        w.get_bridge_height(w.get_southern_bridge_end(TileIndex(tile)))
    }
    fn check_docking(&self, tile: u32) {
        // SAFETY: the immutable station table is live; docking borrows no water owner.
        unsafe {
            crate::station_cmd::openttd_rust_station_check_docking(
                (self.s.station_commands)(),
                tile,
            );
        }
    }
    fn kind(&self, t: u32) -> u8 {
        (self.a.water_type)(t).0
    }
    fn flat(&self, t: u32) -> bool {
        crate::map_func::World::new(self.s).tile_slope(TileIndex(t))
            == crate::slope_type::Slope::SLOPE_FLAT
    }
    fn canal(&self, t: u32) -> bool {
        self.kind(t) == 0 && self.class(t) == 1
    }
    fn edge(&self, t: u32) -> bool {
        let x = t % self.size_x;
        let y = t / self.size_x;
        !(1..self.size_x - 2).contains(&x) || !(1..self.size_y - 2).contains(&y)
    }
    fn infra(&self, owner: u8, delta: u32, dirty: bool) {
        let infrastructure = CompanyInfrastructure::get(self.s, CompanyID(owner));
        unsafe { CompanyInfrastructure::add_water(infrastructure, delta) };
        if dirty {
            (self.cmd.infrastructure_dirty)(owner);
        }
    }
    fn random(&self) -> u8 {
        (self.s.random)(self.s.context) as u8
    }
    fn dirty_neighbours(&self, tile: u32) {
        // SAFETY: Calls the Rust owner with the same tables.
        unsafe {
            crate::water::dirty_water_neighbours(
                tile,
                self.size_x,
                self.size_y,
                self.water,
                self.s,
            );
        }
    }
    fn wake_neighbours(&self, tile: u32) {
        // SAFETY: Direct call; no borrow of native map data spans this entry.
        unsafe {
            crate::water::clear_neighbour_non_flooding_states(
                TileIndex(tile),
                self.size_x,
                self.size_y,
                self.water,
                self.s,
            );
        }
    }
    fn restore(&self, tile: u32, owner: u8) {
        // SAFETY: All tables are immutable and world operations are serialized.
        unsafe {
            crate::water::restore(tile, owner, self.s, self.water, &self.a.restoration);
        }
        w::hit(w::WATER_CMD_RESTORE);
    }
    fn build_depot(
        &self,
        out: *mut CommandCost,
        ret: *mut CommandCost,
        flags: u16,
        tile: u32,
        axis: Axis,
    ) {
        if axis.0 >= 2 {
            self.error(out, INVALID_STRING_ID);
            return;
        }
        let tile2 = tile.wrapping_add(
            self.map
                .offs_by_axis(axis, |ok| crate::services_assert::check(ok))
                .cast_unsigned(),
        );
        if !crate::map_func::World::new(self.s).has_tile_water_ground(TileIndex(tile))
            || !crate::map_func::World::new(self.s).has_tile_water_ground(TileIndex(tile2))
        {
            self.error(out, STR_ERROR_MUST_BE_BUILT_ON_WATER.0);
            return;
        }
        if crate::map_func::World::new(self.s).is_bridge_above(TileIndex(tile))
            || crate::map_func::World::new(self.s).is_bridge_above(TileIndex(tile2))
        {
            self.error(out, STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST.0);
            return;
        }
        if !self.flat(tile) || !self.flat(tile2) {
            self.error(out, STR_ERROR_SITE_UNSUITABLE.0);
            return;
        }
        if !(self.rail().depot_available)() {
            self.error(out, INVALID_STRING_ID);
            return;
        }
        let wc1 = self.class(tile);
        let wc2 = self.class(tile2);
        self.expense(out, crate::company::price_raw(7));
        for t in [tile, tile2] {
            let add = !crate::map_func::World::new(self.s).is_water_tile(TileIndex(t));
            self.clear_command(ret, t, flags | DoCommandFlag::AUTO);
            if self.take_failure(out, ret) {
                return;
            }
            if add {
                (self.c.amount)(out, (self.c.money)(ret));
            }
        }
        if flags & DoCommandFlag::EXECUTE != 0 {
            let id = (self.rail().new_depot)(tile);
            let owner = (self.s.current_company)();
            let mut infra = 2 * FACTOR;
            for (t, wc) in [(tile, wc1), (tile2, wc2)] {
                if wc == 1
                    && !(crate::map_func::World::new(self.s).has_tile_water_class(TileIndex(t))
                        && self.class(t) == 1
                        && (self.s.tile_owner)(t) == owner)
                {
                    infra += 1;
                }
            }
            self.infra(owner, infra, true);
            (self.a.make_depot)(tile, owner, id, DepotPart::North, axis, WaterClass(wc1));
            (self.a.make_depot)(tile2, owner, id, DepotPart::South, axis, WaterClass(wc2));
            self.check_docking(tile);
            self.check_docking(tile2);
            (self.s.mark_dirty)(tile);
            (self.s.mark_dirty)(tile2);
            (self.rail().depot_name)(id);
            w::hit(w::WATER_CMD_DEPOT);
        }
    }
    fn remove_depot(&self, out: *mut CommandCost, ret: *mut CommandCost, flags: u16, tile: u32) {
        if self.kind(tile) != 3 {
            self.error(out, INVALID_STRING_ID);
            return;
        }
        self.cost(ret).tile_ownership(self.cmd, tile);
        if self.take_failure(out, ret) {
            return;
        }
        let tile2 = (self.a.other_depot_tile)(tile);
        if flags & DoCommandFlag::BANKRUPT == 0 {
            self.cost(ret).no_vehicle(self.cmd, tile);
            if !self.failed(ret) {
                self.cost(ret).no_vehicle(self.cmd, tile2);
            }
            if self.take_failure(out, ret) {
                return;
            }
        }
        let force = flags & DoCommandFlag::FORCE_CLEAR_TILE != 0;
        if flags & DoCommandFlag::EXECUTE != 0 {
            (self.rail().delete_depot)(tile);
            let owner = (self.s.tile_owner)(tile);
            if (self.s.company_valid)(owner) {
                let infrastructure = CompanyInfrastructure::get(self.s, CompanyID(owner));
                unsafe {
                    CompanyInfrastructure::add_water(infrastructure, 0u32.wrapping_sub(2 * FACTOR));
                };
                if force && self.class(tile) == 1 {
                    unsafe {
                        CompanyInfrastructure::add_water(infrastructure, u32::MAX);
                    };
                }
                (self.cmd.infrastructure_dirty)(owner);
            }
            if !force {
                self.restore(tile, (self.s.tile_owner)(tile));
            }
            self.restore(tile2, (self.s.tile_owner)(tile2));
            w::hit(w::WATER_CMD_REMOVE_DEPOT);
            if force {
                w::hit(w::WATER_CMD_FORCE);
            }
        }
        self.expense(out, crate::company::price_raw(32));
    }
    fn do_build_lock(
        &self,
        out: *mut CommandCost,
        ret: *mut CommandCost,
        flags: u16,
        tile: u32,
        dir: u8,
    ) {
        self.expense(out, 0);
        let delta = self
            .map
            .tile_offs_by_diag_dir(DiagDirection(dir), crate::map_func::native_check)
            .cast_unsigned();
        let lower = tile.wrapping_sub(delta);
        let upper = tile.wrapping_add(delta);
        for t in [tile, upper, lower] {
            self.cost(ret).no_vehicle(self.cmd, t);
            if self.take_failure(out, ret) {
                return;
            }
        }
        let middle_class =
            if crate::map_func::World::new(self.s).has_tile_water_ground(TileIndex(tile)) {
                self.class(tile)
            } else {
                1
            };
        self.clear_command(ret, tile, flags);
        if self.take_failure(out, ret) {
            return;
        }
        (self.c.amount)(out, (self.c.money)(ret));
        let mut classes = [middle_class, 0, 0];
        for (index, t) in [(1, lower), (2, upper)] {
            if !crate::map_func::World::new(self.s).is_water_tile(TileIndex(t)) {
                self.clear_command(ret, t, flags);
                if self.take_failure(out, ret) {
                    return;
                }
                (self.c.amount)(out, (self.c.money)(ret));
                (self.c.amount)(out, crate::company::price_raw(60));
            }
            if !self.flat(t) {
                self.error(out, STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION.0);
                return;
            }
            classes[index] = if crate::map_func::World::new(self.s).is_water_tile(TileIndex(t)) {
                self.class(t)
            } else {
                1
            };
        }
        for (part, t) in [tile, lower, upper].into_iter().enumerate() {
            if crate::map_func::World::new(self.s).is_bridge_above(TileIndex(t))
                && self.bridge_height(t)
                    < (self.s.tile_max_z)(t) + get_lock_part_minimal_bridge_height(part)
            {
                // The original error deliberately uses the MIDDLE tile height.
                let diff = ((self.s.tile_max_z)(tile) + get_lock_part_minimal_bridge_height(part))
                    .wrapping_sub(self.bridge_height(t))
                    .wrapping_mul(TILE_HEIGHT_STEP);
                (self.c.error_param)(out, STR_ERROR_BRIDGE_TOO_LOW_FOR_LOCK.0, diff as u64);
                return;
            }
        }
        if flags & DoCommandFlag::EXECUTE != 0 {
            /* Update company infrastructure counts. */
            let owner = (self.s.current_company)();
            if (self.s.company_valid)(owner) {
                let infrastructure = CompanyInfrastructure::get(self.s, CompanyID(owner));
                // SAFETY: Serialized field-sized writes; no native-state borrow crosses the tile reads.
                unsafe {
                    /* Counts for the water. */
                    if !crate::map_func::World::new(self.s).is_water_tile(TileIndex(lower)) {
                        CompanyInfrastructure::add_water(infrastructure, 1);
                    }
                    if !crate::map_func::World::new(self.s).is_water_tile(TileIndex(upper)) {
                        CompanyInfrastructure::add_water(infrastructure, 1);
                    }
                    // Count for the lock itself. Lock is three tiles.
                    CompanyInfrastructure::add_water(infrastructure, 3 * FACTOR);
                };
                (self.cmd.infrastructure_dirty)(owner);
            }
            for (part, t) in [tile, lower, upper].into_iter().enumerate() {
                let o = if part != 0
                    && crate::map_func::World::new(self.s).is_water_tile(TileIndex(t))
                {
                    (self.s.tile_owner)(t)
                } else {
                    owner
                };
                (self.a.make_lock_tile)(
                    t,
                    o,
                    LockPart(part as u8),
                    crate::services::DiagDirection(dir),
                    WaterClass(classes[part]),
                );
            }
            self.check_docking(lower);
            self.check_docking(upper);
            for t in [tile, lower, upper] {
                (self.s.mark_dirty)(t);
            }
            self.dirty_neighbours(lower);
            self.dirty_neighbours(upper);
            unsafe {
                self.water.invalidate_region(lower, self.s);
            }
            unsafe {
                self.water.invalidate_region(upper, self.s);
            }
            w::hit(w::WATER_CMD_LOCK);
        }
        (self.c.amount)(out, crate::company::price_raw(64));
    }
    fn build_lock(&self, out: *mut CommandCost, ret: *mut CommandCost, flags: u16, tile: u32) {
        let dir = get_inclined_slope_direction_raw(
            crate::map_func::World::new(self.s)
                .tile_slope(TileIndex(tile))
                .0,
        );
        if dir == INVALID_DIAGDIR {
            self.error(out, STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION.0);
            return;
        }
        let lower = self
            .map
            .tile_add_by_diag_dir(
                TileIndex(tile),
                crate::direction_func::reverse_diag_dir(
                    DiagDirection(dir),
                    crate::map_func::native_check,
                ),
                crate::map_func::native_check,
            )
            .0;
        /* If freeform edges are disabled, don't allow building on edge tiles. */
        if !(self.a.environment.freeform_edges)() && self.edge(lower) {
            self.error(out, STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP.0);
            return;
        }
        self.do_build_lock(out, ret, flags, tile, dir);
    }
    fn remove_lock(&self, out: *mut CommandCost, ret: *mut CommandCost, flags: u16, tile: u32) {
        if (self.s.tile_owner)(tile) != OWNER_NONE {
            self.cost(ret).tile_ownership(self.cmd, tile);
            if self.take_failure(out, ret) {
                return;
            }
        }
        let delta = self
            .map
            .tile_offs_by_diag_dir((self.a.lock_direction)(tile), crate::map_func::native_check)
            .cast_unsigned();
        let upper = tile.wrapping_add(delta);
        let lower = tile.wrapping_sub(delta);
        for t in [tile, upper, lower] {
            self.cost(ret).no_vehicle(self.cmd, t);
            if self.take_failure(out, ret) {
                return;
            }
        }
        if flags & DoCommandFlag::EXECUTE != 0 {
            let owner = (self.s.tile_owner)(tile);
            if (self.s.company_valid)(owner) {
                self.infra(owner, 0u32.wrapping_sub(3 * FACTOR), true);
            }
            if self.class(tile) == 2 {
                (self.a.restoration.make_river)(tile, self.random());
            } else {
                crate::ground::do_clear_square_raw(tile, self.s);
                self.wake_neighbours(tile);
            }
            self.restore(upper, (self.s.tile_owner)(upper));
            self.restore(lower, (self.s.tile_owner)(lower));
            for t in [tile, lower, upper] {
                self.dirty_neighbours(t);
            }
            w::hit(w::WATER_CMD_REMOVE_LOCK);
        }
        self.expense(out, crate::company::price_raw(65));
    }
    fn desert(&self, tile: u32) {
        let mut iter = crate::spiral::square(
            tile % self.size_x,
            tile / self.size_x,
            RIVER_OFFSET_DESERT_DISTANCE,
            self.size_x,
            self.size_y,
        );
        while !iter.is_end() {
            let t = iter.y * self.size_x + iter.x;
            if (self.s.tropic_zone)(t) == 1 {
                (self.s.set_tropic_zone)(t, 0);
                w::hit(w::WATER_CMD_DESERT);
            }
            iter = iter.advance(self.size_x, self.size_y);
        }
    }
    unsafe fn build_canal(
        &self,
        out: *mut CommandCost,
        ret: *mut CommandCost,
        flags: u16,
        end: u32,
        start: u32,
        wc: WaterClass,
        diagonal: bool,
    ) {
        if start >= self.size_x * self.size_y
            || !crate::water_map::is_valid_water_class(wc)
            || (wc.0 != 1 && !(self.a.environment.editor)())
        {
            self.error(out, INVALID_STRING_ID);
            return;
        }
        self.expense(out, 0);
        let check = |ok| crate::movement::native_assert(self.s, ok);
        let size = self.size_x * self.size_y;
        let mut iter = crate::tilearea::TileIterator::create(
            self.map,
            size,
            TileIndex(end),
            TileIndex(start),
            diagonal,
            check,
        );
        while iter.tile().0 != INVALID_TILE {
            let tile = iter.tile().0;
            let slope = crate::map_func::World::new(self.s).tile_slope(TileIndex(tile));
            if slope != crate::slope_type::Slope::SLOPE_FLAT
                && (wc != crate::water_map::WaterClass::River || !is_inclined_slope_raw(slope.0))
            {
                self.error(out, STR_ERROR_FLAT_LAND_REQUIRED.0);
                return;
            }
            let water = crate::map_func::World::new(self.s).is_water_tile(TileIndex(tile));
            if !(water
                && self.canal(tile)
                && !(self.a.environment.editor)()
                && ((self.s.tile_owner)(tile) == (self.s.current_company)()
                    || (self.s.tile_owner)(tile) == OWNER_NONE))
            {
                self.clear_command(ret, tile, flags);
                if self.take_failure(out, ret) {
                    return;
                }
                if !water {
                    (self.c.amount)(out, (self.c.money)(ret));
                }
                if flags & DoCommandFlag::EXECUTE != 0 {
                    if (self.s.tile_type)(tile) == MP_WATER && self.canal(tile) {
                        let owner = (self.s.tile_owner)(tile);
                        if (self.s.company_valid)(owner) {
                            self.infra(owner, u32::MAX, true);
                        }
                    }
                    match wc.0 {
                        2 => {
                            (self.a.restoration.make_river)(tile, self.random());
                            if (self.a.environment.editor)() {
                                self.desert(tile);
                            }
                        }
                        0 if crate::tile_map::tile_height_in(
                            &crate::map_func::World::new(self.s),
                            TileIndex(tile),
                        ) == 0 =>
                        {
                            (self.water.make_sea)(tile);
                        }
                        _ => {
                            let owner = (self.s.current_company)();
                            (self.a.restoration.make_canal)(tile, owner, self.random());
                            if (self.s.company_valid)(owner) {
                                self.infra(owner, 1, true);
                            }
                        }
                    }
                    (self.s.mark_dirty)(tile);
                    self.dirty_neighbours(tile);
                    self.check_docking(tile);
                    w::hit(w::WATER_CMD_CANAL);
                }
                (self.c.amount)(out, crate::company::price_raw(60));
            } else {
                w::hit(w::WATER_CMD_SKIP);
            }
            iter.advance(self.map, size, check);
        }
        if (self.c.money)(out) == 0 {
            self.error(out, STR_ERROR_ALREADY_BUILT.0);
        }
    }
    fn clear(&self, out: *mut CommandCost, ret: *mut CommandCost, flags: u16, tile: u32) {
        match self.kind(tile) {
            0 => {
                if flags & DoCommandFlag::NO_WATER != 0 {
                    self.error(out, STR_ERROR_CAN_T_BUILD_ON_WATER.0);
                    return;
                }
                let price = if self.canal(tile) {
                    crate::company::price_raw(61)
                } else {
                    crate::company::price_raw(34)
                };
                if !(self.a.environment.freeform_edges)() && self.edge(tile) {
                    self.error(out, STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP.0);
                    return;
                }
                self.cost(ret).no_vehicle(self.cmd, tile);
                if self.take_failure(out, ret) {
                    return;
                }
                let owner = (self.s.tile_owner)(tile);
                if owner != OWNER_WATER && owner != OWNER_NONE {
                    self.cost(ret).tile_ownership(self.cmd, tile);
                    if self.take_failure(out, ret) {
                        return;
                    }
                }
                if flags & DoCommandFlag::EXECUTE != 0 {
                    if self.canal(tile) && (self.s.company_valid)(owner) {
                        self.infra(owner, u32::MAX, true);
                    }
                    crate::ground::do_clear_square_raw(tile, self.s);
                    self.dirty_neighbours(tile);
                    self.wake_neighbours(tile);
                    w::hit(w::WATER_CMD_CLEAR);
                }
                self.expense(out, price);
            }
            1 => {
                let slope = crate::map_func::World::new(self.s).tile_slope(TileIndex(tile));
                self.cost(ret).no_vehicle(self.cmd, tile);
                if self.take_failure(out, ret) {
                    return;
                }
                if flags & DoCommandFlag::EXECUTE != 0 {
                    crate::ground::do_clear_square_raw(tile, self.s);
                    self.dirty_neighbours(tile);
                    self.wake_neighbours(tile);
                }
                self.expense(
                    out,
                    if is_slope_with_one_corner_raised_raw(slope.0) {
                        crate::company::price_raw(34)
                    } else {
                        crate::company::price_raw(23)
                    },
                );
            }
            2 => {
                if flags & DoCommandFlag::AUTO != 0 {
                    self.error(out, STR_ERROR_BUILDING_MUST_BE_DEMOLISHED.0);
                    return;
                }
                if (self.s.current_company)() == OWNER_WATER {
                    self.error(out, INVALID_STRING_ID);
                    return;
                }
                let part = (self.a.lock_part)(tile).0;
                let delta = self
                    .map
                    .tile_offs_by_diag_dir(
                        (self.a.lock_direction)(tile),
                        crate::map_func::native_check,
                    )
                    .cast_unsigned();
                let middle = match part {
                    0 => tile,
                    1 => tile.wrapping_add(delta),
                    2 => tile.wrapping_sub(delta),
                    _ => unreachable!(),
                };
                self.remove_lock(out, ret, flags, middle);
            }
            3 => {
                if flags & DoCommandFlag::AUTO != 0 {
                    self.error(out, STR_ERROR_BUILDING_MUST_BE_DEMOLISHED.0);
                    return;
                }
                self.remove_depot(out, ret, flags, tile);
            }
            _ => unreachable!("original water subtype"),
        }
    }
    fn owner(&self, ret: *mut CommandCost, tile: u32, old: u8, new: u8) {
        // SAFETY: Field-sized native accesses are serialized; raw pointers retain no owner borrow across callbacks.
        unsafe {
            // Resolve at the first original access; the raw pointer retains no Rust borrow.
            let mut new_infrastructure_ptr: *mut CompanyInfrastructure = std::ptr::null_mut();
            // Resolve at the first original access; the raw pointer retains no Rust borrow.
            let mut old_infrastructure_ptr: *mut CompanyInfrastructure = std::ptr::null_mut();
            if (self.s.tile_owner)(tile) != old {
                return;
            }
            let middle = {
                let w = crate::map_func::World::new(self.s);
                w.is_lock(TileIndex(tile)) && w.get_lock_part(TileIndex(tile)) == LockPart::Middle
            };
            /* No need to dirty company windows here, we'll redraw the whole screen anyway. */
            if middle {
                // Lock has three parts.
                CompanyInfrastructure::add_water(
                    {
                        if old_infrastructure_ptr.is_null() {
                            old_infrastructure_ptr =
                                CompanyInfrastructure::get(self.s, CompanyID(old));
                        }
                        old_infrastructure_ptr
                    },
                    0u32.wrapping_sub(3 * FACTOR),
                );
            }
            if new != INVALID_OWNER {
                if middle {
                    // Lock has three parts.
                    CompanyInfrastructure::add_water(
                        {
                            if new_infrastructure_ptr.is_null() {
                                new_infrastructure_ptr =
                                    CompanyInfrastructure::get(self.s, CompanyID(new));
                            }
                            new_infrastructure_ptr
                        },
                        3 * FACTOR,
                    );
                }
                /* Only subtract from the old owner here if the new owner is valid,
                 * otherwise we clear ship depots and canal water below. */
                if self.class(tile) == 1 && !middle {
                    CompanyInfrastructure::add_water(
                        {
                            if old_infrastructure_ptr.is_null() {
                                old_infrastructure_ptr =
                                    CompanyInfrastructure::get(self.s, CompanyID(old));
                            }
                            old_infrastructure_ptr
                        },
                        u32::MAX,
                    );
                    CompanyInfrastructure::add_water(
                        {
                            if new_infrastructure_ptr.is_null() {
                                new_infrastructure_ptr =
                                    CompanyInfrastructure::get(self.s, CompanyID(new));
                            }
                            new_infrastructure_ptr
                        },
                        1,
                    );
                }
                if self.kind(tile) == 3 {
                    CompanyInfrastructure::add_water(
                        {
                            if old_infrastructure_ptr.is_null() {
                                old_infrastructure_ptr =
                                    CompanyInfrastructure::get(self.s, CompanyID(old));
                            }
                            old_infrastructure_ptr
                        },
                        0u32.wrapping_sub(FACTOR),
                    );
                    CompanyInfrastructure::add_water(
                        {
                            if new_infrastructure_ptr.is_null() {
                                new_infrastructure_ptr =
                                    CompanyInfrastructure::get(self.s, CompanyID(new));
                            }
                            new_infrastructure_ptr
                        },
                        FACTOR,
                    );
                }
                (self.s.set_tile_owner)(tile, new);
                return;
            }
            /* Remove depot */
            if self.kind(tile) == 3 {
                self.clear_command(ret, tile, DoCommandFlag::EXECUTE | DoCommandFlag::BANKRUPT);
            }
            /* Set owner of canals and locks ... and also canal under dock there was before.
             * Check if the new owner after removing depot isn't OWNER_WATER. */
            if (self.s.tile_owner)(tile) == old {
                if self.class(tile) == 1 && !middle {
                    CompanyInfrastructure::add_water(
                        {
                            if old_infrastructure_ptr.is_null() {
                                old_infrastructure_ptr =
                                    CompanyInfrastructure::get(self.s, CompanyID(old));
                            }
                            old_infrastructure_ptr
                        },
                        u32::MAX,
                    );
                }
                (self.s.set_tile_owner)(tile, OWNER_NONE);
            }
            w::hit(w::WATER_CMD_OWNER);
        }
    }
}

// All exported entries share this contract: native stack result slots are live,
// independent and never dereferenced by Rust; tables are immutable for the call.
// No owner/map borrow spans a command, docking call or clear-square mutation.
macro_rules! entry {
    ($name:ident($($arg:ident:$ty:ty),*) $body:expr) => {
        /// # Safety
        /// Live immutable native tables, independent constructed result/iterator
        /// storage and original tile preconditions under the game-state mutex.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(a:*const WaterCommandServices,$($arg:$ty),*) {
            // SAFETY: The native facade upholds the common synchronous contract.
            let world=unsafe { World::new(a) };
            $body(&world);
        }
    };
}
entry!(openttd_rust_water_build_depot(out:*mut CommandCost,ret:*mut CommandCost,flags:u16,tile:u32,axis:Axis)
    |world:&World<'_>| world.build_depot(out,ret,flags,tile,axis));
entry!(openttd_rust_water_build_lock(out:*mut CommandCost,ret:*mut CommandCost,flags:u16,tile:u32)
    |world:&World<'_>| world.build_lock(out,ret,flags,tile));
entry!(openttd_rust_water_build_canal(out:*mut CommandCost,ret:*mut CommandCost,flags:u16,end:u32,start:u32,wc:WaterClass,diagonal:bool)
|world:&World<'_>| { // SAFETY: The facade owns the native result slots.
    unsafe { world.build_canal(out,ret,flags,end,start,wc,diagonal); }
});
entry!(openttd_rust_water_make_river(tile:u32) |world:&World<'_>| {
    (world.a.restoration.make_river)(tile,world.random()); (world.s.mark_dirty)(tile); world.desert(tile);
});
entry!(openttd_rust_water_clear(out:*mut CommandCost,ret:*mut CommandCost,flags:u16,tile:u32)
    |world:&World<'_>| world.clear(out,ret,flags,tile));
entry!(openttd_rust_water_terraform(out:*mut CommandCost,flags:u16,tile:u32) |world:&World<'_>| {
    let map = crate::map_func::World::new(world.s);
    if map.is_water_tile(TileIndex(tile)) && map.is_canal(TileIndex(tile)) { world.error(out,STR_ERROR_MUST_DEMOLISH_CANAL_FIRST.0); }
    else { world.clear_command(out,tile,flags); }
});
entry!(openttd_rust_water_build_above(out:*mut CommandCost,flags:u16,tile:u32,height:i32) |world:&World<'_>| {
    match world.kind(tile) {
        0|1=>(world.c.zero)(out),
        2=>{
            let required=(world.s.tile_max_z)(tile)+get_lock_part_minimal_bridge_height(usize::from((world.a.lock_part)(tile).0));
            if required<=height { (world.c.zero)(out); }
            else { (world.c.error_param)(out,STR_ERROR_BRIDGE_TOO_LOW_FOR_LOCK.0,required.wrapping_sub(height).wrapping_mul(TILE_HEIGHT_STEP) as u64); }
        },
        _=>world.clear_command(out,tile,flags),
    }
});
/// Original `ChangeTileOwner_Water`, called by the ownership dispatcher.
/// # Safety
/// As for the native entries: live immutable tables and an independent result.
pub(crate) unsafe fn openttd_rust_water_change_owner(
    a: *const WaterCommandServices,
    ret: *mut CommandCost,
    tile: u32,
    old: u8,
    new: u8,
) {
    // SAFETY: The ownership dispatcher upholds the common synchronous contract.
    let world = unsafe { World::new(a) };
    world.owner(ret, tile, old, new);
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDWaterCommandServices" ["common"] => WaterCommandServices {
        shared,
        cost,
        command,
        water,
        rail,
        water_type,
        lock_part,
        lock_direction,
        other_depot_tile,
        restoration,
        environment,
        make_depot,
        make_lock_tile,
    };
}
