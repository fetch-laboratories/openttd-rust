/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of tree tiles (`tree_cmd.cpp`). Tiles stay in the native map arrays, which these
//! functions read in place through a `World` view; the `tree_map.h` writers stay native leaves.
//! Flooding, the `NewGRF` ambient callback and the nested landscape clear may reenter tree
//! entries but cannot reset or load the map, so a view lives for its entry. A world-generation
//! progress update yields the game-state mutex: generation builds a new view after each one. A
//! generation abort is the one C++ exception: its progress service reports it and the entry
//! returns. Settings are read through the catalog's process-wide addresses, one field-sized
//! load at the original's observation point.
#![allow(
    unsafe_code,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    reason = "the original's coordinate and random names; CmdPlantTree and TileLoop_Trees are one function each"
)]

use crate::bitmath_func::gb;
use crate::clear_map::{ClearGround, get_clear_density, get_clear_ground, is_clear_ground};
use crate::command_func::cmd_error;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::CompanyID;
use crate::economy_type::ExpensesType;
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::geometry_type::Point;
use crate::landscape_type::LandscapeType;
use crate::map_func::{Map, TileTypeAccess, World};
use crate::math::{delta, is_inside_bs, is_inside_mm};
use crate::openttd::GameMode;
use crate::random_func::chance16_i;
use crate::script_object::PackCommand;
use crate::services::{CommandCost, CommandServices, Cost, Services};
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::TreePlacer;
use crate::sound_type::SoundFx;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_CAN_T_BUILD_ON_WATER, STR_ERROR_SITE_UNSUITABLE, STR_ERROR_TREE_ALREADY_HERE,
    STR_ERROR_TREE_PLANT_LIMIT_REACHED, STR_ERROR_TREE_WRONG_TERRAIN_FOR_TREE_TYPE,
};
use crate::tile_type::{TileIndex, TileType, TropicZone};
use crate::town_type::TownHandle;
use crate::tree_land::{TREE_BASE_BY_LANDSCAPE, TREE_COUNT_BY_LANDSCAPE};
use crate::tree_map::{
    TREE_COUNT_RAINFOREST, TREE_COUNT_SUB_ARCTIC, TREE_COUNT_SUB_TROPICAL, TREE_COUNT_TEMPERATE,
    TREE_COUNT_TOYLAND, TreeGround, TreeGrowthStage, TreeType, get_tree_count, get_tree_density,
    get_tree_ground, get_tree_growth, get_tree_type,
};

/// Where to place trees while in-game?
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtraTreePlacement(u8);
crate::enum_type::impl_underlying!(ExtraTreePlacement, u8; #[cfg(test)] from_underlying);
impl ExtraTreePlacement {
    /// Grow trees on tiles that have them but don't spread to new ones
    pub const ETP_NO_SPREAD: Self = Self(0);
    /// Grow trees on tiles that have them, only spread to new ones in rainforests
    pub const ETP_SPREAD_RAINFOREST: Self = Self(1);
    /// Grow trees and spread them without restrictions
    pub const ETP_SPREAD_ALL: Self = Self(2);
    /// Don't grow trees and don't spread them at all
    pub const ETP_NO_GROWTH_NO_SPREAD: Self = Self(3);
}

/// Determines when to consider building more trees.
// Process-wide, initialized without runtime construction. The game-state mutex serializes
// access; save/load dereferences its address only when no Rust call is active, and no Rust
// reference to it is formed.
#[allow(non_upper_case_globals, reason = "the original's name")]
static mut _trees_tick_ctr: u8 = 0;

/// Default number of attempts for placing trees.
const DEFAULT_TREE_STEPS: u16 = 1000;
/// Default number of attempts for placing extra trees at rainforest in tropic.
const DEFAULT_RAINFOREST_TREE_STEPS: u16 = 15000;
/// Game editor tree generation divisor factor.
const EDITOR_TREE_DIV: u16 = 5;

/// Stable address of `_trees_tick_ctr` for the DATE and legacy TTD/TTO save descriptors.
/// `LoadCheck` does not access this byte.
pub(crate) fn trees_tick_ctr_storage() -> *mut u8 {
    &raw mut _trees_tick_ctr
}

/// [`trees_tick_ctr_storage`].
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_tree_counter() -> *mut u8 {
    trees_tick_ctr_storage()
}

/// `TileLoop_Trees` settings of one tile-loop batch. `ambient` is the client sound setting;
/// `ambient_callback` is the `NewGRF` feature gate of `AmbientSoundEffect`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LoopSettings {
    pub size_x: u32,
    pub climate: LandscapeType,
    pub extra: ExtraTreePlacement,
    pub ambient: bool,
    pub ambient_callback: bool,
}

/// Tree services: the `tree_map.h` and `clear_map.h` writers of the same names, the native
/// `sinf` and `cosf` that keep grove shapes identical across platforms, and the generation
/// progress updates. `progress` and `progress_total` return true when world generation was
/// aborted; C++ then holds the exception and rethrows it after the entry returns.
#[repr(C)]
pub struct TreeServices {
    pub add_count: extern "C" fn(u32, i32),
    pub add_growth: extern "C" fn(u32, i32),
    /// The magic bulldozer cheat and town indices of `ChangeTownRating`.
    pub authority: *const crate::town::AuthorityServices,
    pub cos: extern "C" fn(f32) -> f32,
    pub make_clear: extern "C" fn(u32, u8, u32),
    pub make_tree: extern "C" fn(u32, u8, u32, u8, u8, u32),
    pub progress: extern "C" fn() -> bool,
    pub progress_total: extern "C" fn(u32) -> bool,
    pub set_ground_density: extern "C" fn(u32, u8, u32),
    pub set_growth: extern "C" fn(u32, u8),
    pub sin: extern "C" fn(f32) -> f32,
    /// Town leaves of `ChangeTownRating`.
    pub town: *const crate::town::Leaves,
}

crate::abi::shared_records! {
    fn abi_record;
    /// The parameters of `CmdPlantTree`, in the original's order; tiles are base `TileIndex`
    /// values.
    "OpenTTDPlantTreeArgs" ["probe"] => pub struct PlantTreeArgs {
        /// End tile of area-drag.
        pub tile: u32,
        /// Start tile of area-drag of tree plantation.
        pub start_tile: u32,
        /// Tree type, `TREE_INVALID` means random.
        pub tree_to_plant: u8,
        /// Whether to use the Orthogonal (false) or Diagonal (true) iterator.
        pub diagonal: bool,
    }
}

impl PackCommand for PlantTreeArgs {
    const PACKED_SIZE: usize = 10;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile)
            .write_u32(self.start_tile)
            .write_u8(self.tree_to_plant)
            .write_bool(self.diagonal);
    }
}

/// The immutable service tables of one entry. They are C++ statics, never world storage, so
/// holding them across reentrant services is sound.
pub(crate) struct Trees<'a> {
    t: &'a TreeServices,
    s: &'a Services,
}
impl Trees<'_> {
    /// # Safety
    /// Both pointers address live immutable tables for the whole entry.
    pub(crate) unsafe fn new(services: *const TreeServices, shared: *const Services) -> Self {
        // SAFETY: This function's contract.
        unsafe {
            Self {
                t: &*services,
                s: &*shared,
            }
        }
    }
    /// `MakeTree`: make a tree-tile.
    ///
    /// This functions change the tile to a tile with trees and all information which belongs
    /// to it. `count` is the number of trees, `density` the density (not the number of trees).
    fn make_tree(
        &self,
        t: TileIndex,
        r#type: TreeType,
        count: u32,
        growth: TreeGrowthStage,
        ground: TreeGround,
        density: u32,
    ) {
        (self.t.make_tree)(
            t.base(),
            r#type.to_underlying(),
            count,
            growth.to_underlying(),
            ground.to_underlying(),
            density,
        );
    }
    /// `SetTreeGroundDensity`: set the density and ground type of a tile with trees.
    ///
    /// This functions saves the ground type and the density which belongs to it for a given
    /// tile.
    fn set_tree_ground_density(&self, t: TileIndex, g: TreeGround, d: u32) {
        (self.t.set_ground_density)(t.base(), g.to_underlying(), d);
    }
    /// `AddTreeCount`: add a amount to the tree-count value of a tile with trees.
    ///
    /// This function add a value to the tree-count value of a tile. This value may be negative
    /// to reduce the tree-counter. If the resulting value reach 0 it doesn't get converted to a
    /// "normal" tile.
    fn add_tree_count(&self, t: TileIndex, c: i32) {
        (self.t.add_count)(t.base(), c);
    }
    /// `AddTreeGrowth`: add a value to the tree growth stage.
    ///
    /// This function adds a value to the tree grow stage of a tile.
    fn add_tree_growth(&self, t: TileIndex, a: i32) {
        (self.t.add_growth)(t.base(), a);
    }
    /// `SetTreeGrowth`: sets the tree growth stage of a tile.
    ///
    /// This function sets the tree growth stage of a tile directly with the given value.
    fn set_tree_growth(&self, t: TileIndex, g: TreeGrowthStage) {
        (self.t.set_growth)(t.base(), g.to_underlying());
    }
    /// `MakeClear`.
    fn make_clear(&self, t: TileIndex, g: ClearGround, density: u32) {
        (self.t.make_clear)(t.base(), g.to_underlying(), density);
    }
    /// `MarkTileDirtyByTile`.
    fn mark_tile_dirty_by_tile(&self, tile: TileIndex) {
        (self.s.mark_dirty)(tile.base());
    }
    /// `ChangeTownRating(t, add, max, flags)` for `_current_company`; `t` is not null.
    fn change_town_rating(&self, t: *const TownHandle, add: i32, max: i32, flags: DoCommandFlags) {
        // SAFETY: The tables are live for the entry and the town is live; the rating owner ends
        // its access before its native window invalidation.
        unsafe {
            let authority = &*self.t.authority;
            crate::town::change_town_rating(
                &*self.t.town,
                self.s,
                crate::town::RatedTown {
                    state: (self.s.town_owner)(t),
                    id: authority.index(t),
                    shell: t,
                },
                crate::town::RatingChange {
                    company: CompanyID::from_base((self.s.current_company)()),
                    add,
                    maximum: max,
                    flags,
                    bulldozer: crate::cheat::magic_bulldozer(),
                },
            );
        }
    }
}

/// `_game_mode == GM_EDITOR`.
fn editor() -> bool {
    crate::session::game_mode() == GameMode::GM_EDITOR
}

/// Tests if a tile can be converted to `MP_TREES`.
/// This is true for clear ground without farms or rocks.
fn can_plant_trees_on_tile(w: &World, tile: TileIndex, allow_desert: bool) -> bool {
    match w.kind(tile) {
        TileType::MP_WATER => {
            !w.is_bridge_above(tile)
                && w.is_coast(tile)
                && !crate::slope_func::is_slope_with_one_corner_raised(w.tile_slope(tile))
        }
        TileType::MP_CLEAR => {
            !w.is_bridge_above(tile)
                && !w.asserted(move |m| is_clear_ground(m, tile, ClearGround::CLEAR_FIELDS))
                && !w.asserted(move |m| is_clear_ground(m, tile, ClearGround::CLEAR_ROCKS))
                && (allow_desert
                    || !w.asserted(move |m| is_clear_ground(m, tile, ClearGround::CLEAR_DESERT)))
        }
        _ => false,
    }
}

/// Creates a tree tile.
/// Ground type and density is preserved.
/// `count` is the number of trees (minus 1).
fn plant_trees_on_tile(
    c: &Trees,
    w: &World,
    tile: TileIndex,
    treetype: TreeType,
    count: u32,
    growth: TreeGrowthStage,
) {
    native_assert!(w.assertions() => treetype != TreeType::TREE_INVALID);
    native_assert!(w.assertions() => can_plant_trees_on_tile(w, tile, true));

    let ground;
    let mut density = 3;

    match w.kind(tile) {
        TileType::MP_WATER => {
            ground = TreeGround::TREE_GROUND_SHORE;
            // SAFETY: the getter lends the process-lifetime water table.
            let water = unsafe { &*(c.s.water_services)() };
            crate::water::Flood::new(w, water).clear_neighbour_non_flooding_states(tile);
        }
        TileType::MP_CLEAR => {
            let clearground = w.asserted(move |m| get_clear_ground(m, tile));
            if w.asserted(move |m| crate::clear_map::is_snow_tile(m, tile)) {
                ground = if clearground == ClearGround::CLEAR_ROUGH {
                    TreeGround::TREE_GROUND_ROUGH_SNOW
                } else {
                    TreeGround::TREE_GROUND_SNOW_DESERT
                };
            } else {
                ground = match clearground {
                    ClearGround::CLEAR_GRASS => TreeGround::TREE_GROUND_GRASS,
                    ClearGround::CLEAR_ROUGH => TreeGround::TREE_GROUND_ROUGH,
                    _ => TreeGround::TREE_GROUND_SNOW_DESERT,
                };
            }
            if clearground != ClearGround::CLEAR_ROUGH {
                density = u32::from(w.asserted(move |m| get_clear_density(m, tile)));
            }
        }
        _ => not_reached(),
    }

    c.make_tree(tile, treetype, count, growth, ground, density);
}

/// Get a random `TreeType` for the given tile based on a given seed.
///
/// This function returns a random `TreeType` which can be placed on the given tile.
/// The seed for randomness must be less or equal 256, use `GB` on the value of `Random()`
/// to get such a value.
#[allow(
    clippy::cast_possible_truncation,
    reason = "static_cast<TreeType> of a uint"
)]
fn get_random_tree_type(w: &World, tile: TileIndex, seed: u32) -> TreeType {
    let tree = |count: u32, base: TreeType| {
        TreeType::from_underlying(
            seed.wrapping_mul(count)
                .wrapping_div(256)
                .wrapping_add(u32::from(base.to_underlying())) as u8,
        )
    };
    match w.shared.settings().landscape() {
        LandscapeType::Temperate => tree(TREE_COUNT_TEMPERATE, TreeType::TREE_TEMPERATE),
        LandscapeType::Arctic => tree(TREE_COUNT_SUB_ARCTIC, TreeType::TREE_SUB_ARCTIC),
        LandscapeType::Tropic => {
            match w.asserted(move |m| crate::tile_map::get_tropic_zone(m, tile)) {
                TropicZone::TROPICZONE_NORMAL => {
                    tree(TREE_COUNT_SUB_TROPICAL, TreeType::TREE_SUB_TROPICAL)
                }
                TropicZone::TROPICZONE_DESERT => {
                    if seed > 12 {
                        TreeType::TREE_INVALID
                    } else {
                        TreeType::TREE_CACTUS
                    }
                }
                _ => tree(TREE_COUNT_RAINFOREST, TreeType::TREE_RAINFOREST),
            }
        }
        _ => tree(TREE_COUNT_TOYLAND, TreeType::TREE_TOYLAND),
    }
}

/// Make a random tree tile of the given tile.
///
/// Create a new tree-tile for the given tile. `r`, a `Random()` value, is used for
/// randomness like type and number of trees. `keep_density` keeps the existing ground density
/// of the tile.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GB of a uint into a uint8_t field"
)]
pub(crate) fn place_tree(c: &Trees, w: &World, tile: TileIndex, r: u32, keep_density: bool) {
    let tree = get_random_tree_type(w, tile, gb(r, 24, 8));

    if tree != TreeType::TREE_INVALID {
        plant_trees_on_tile(
            c,
            w,
            tile,
            tree,
            gb(r, 22, 2),
            TreeGrowthStage::from_underlying((gb(r, 16, 3) as u8).min(6)),
        );
        c.mark_tile_dirty_by_tile(tile);

        // Maybe keep the existing ground density.
        if keep_density {
            return;
        }

        // Rerandomize ground, if neither snow nor shore
        let ground = w.asserted(move |m| get_tree_ground(m, tile));
        if ground != TreeGround::TREE_GROUND_SNOW_DESERT
            && ground != TreeGround::TREE_GROUND_ROUGH_SNOW
            && ground != TreeGround::TREE_GROUND_SHORE
        {
            c.set_tree_ground_density(tile, TreeGround::from_underlying(gb(r, 28, 1) as u8), 3);
        }
    }
}

/// One harmonic of a star-shaped polygon.
struct BlobHarmonic {
    amplitude: i32,
    phase: f32,
    frequency: i32,
}

/// Creates a star-shaped polygon originating from (0, 0) as defined by the given harmonics.
/// The shape is placed into a pre-allocated span so the caller controls allocation.
/// `radius` is the maximum radius of the polygon. May be smaller, but will not be larger.
#[allow(
    clippy::cast_possible_truncation,
    reason = "CreateStarShapedPolygon's size_t, int and float conversions"
)]
fn create_star_shaped_polygon(
    c: &Trees,
    radius: i32,
    harmonics: &[BlobHarmonic],
    shape: &mut [Point],
) {
    let mut theta = 0.0_f32;
    let step = (std::f64::consts::PI * 2.0 / f64::from(shape.len() as u32)) as f32;

    // Divide a circle into a number of equally spaced divisions.
    for vertex in shape {
        // Add up the values of each harmonic at this segment.
        let deviation = harmonics.iter().fold(0.0_f32, |d, harmonic| {
            d + (c.t.sin)((theta + harmonic.phase) * f64::from(harmonic.frequency) as f32)
                * f64::from(harmonic.amplitude) as f32
        });

        // Smooth out changes.
        let adjusted_radius = (f64::from(radius) as f32 / 2.0) + (deviation / 2.0);

        // Add to the final polygon.
        vertex.x = ((c.t.cos)(theta) * adjusted_radius) as i32;
        vertex.y = ((c.t.sin)(theta) * adjusted_radius) as i32;

        // Proceed to the next segment.
        theta += step;
    }
}

/// Creates a random star-shaped polygon originating from (0, 0).
/// The shape is placed into a pre-allocated span so the caller controls allocation.
/// `radius` is the maximum radius of the blob. May be smaller, but will not be larger.
#[allow(
    clippy::cast_possible_truncation,
    reason = "PHASE_DIVISOR's double and Random()'s uint32_t converted to float"
)]
fn create_random_star_shaped_polygon(c: &Trees, radius: i32, shape: &mut [Point]) {
    // Valid values for the phase of blob harmonics are between 0 and Tau. we can get a value in
    // the correct range from Random() by dividing the maximum possible value by the desired
    // maximum, and then dividing the random value by the result.
    const PHASE_DIVISOR: f32 = (i32::MAX as f64 / std::f64::consts::PI * 2.0) as f32;

    // These values are ones found in testing that result in suitable-looking polygons that did
    // not self-intersect and fit within a square of radius * radius dimensions.
    let harmonics = [
        BlobHarmonic {
            amplitude: radius / 2,
            phase: f64::from(c.s.random()) as f32 / PHASE_DIVISOR,
            frequency: 1,
        },
        BlobHarmonic {
            amplitude: radius / 4,
            phase: f64::from(c.s.random()) as f32 / PHASE_DIVISOR,
            frequency: 2,
        },
        BlobHarmonic {
            amplitude: radius / 8,
            phase: f64::from(c.s.random()) as f32 / PHASE_DIVISOR,
            frequency: 3,
        },
        BlobHarmonic {
            amplitude: radius / 16,
            phase: f64::from(c.s.random()) as f32 / PHASE_DIVISOR,
            frequency: 4,
        },
    ];

    create_star_shaped_polygon(c, radius, &harmonics, shape);
}

/// Returns true if the given coordinates (relative to the centre of the shape) lie within a
/// triangle.
fn is_point_in_triangle(x: i32, y: i32, v1: Point, v2: Point, v3: Point) -> bool {
    let s = ((v1.x.wrapping_sub(v3.x)).wrapping_mul(y.wrapping_sub(v3.y)))
        .wrapping_sub((v1.y.wrapping_sub(v3.y)).wrapping_mul(x.wrapping_sub(v3.x)));
    let t = ((v2.x.wrapping_sub(v1.x)).wrapping_mul(y.wrapping_sub(v1.y)))
        .wrapping_sub((v2.y.wrapping_sub(v1.y)).wrapping_mul(x.wrapping_sub(v1.x)));

    if (s < 0) != (t < 0) && s != 0 && t != 0 {
        return false;
    }

    let d = (v3.x.wrapping_sub(v2.x))
        .wrapping_mul(y.wrapping_sub(v2.y))
        .wrapping_sub((v3.y.wrapping_sub(v2.y)).wrapping_mul(x.wrapping_sub(v2.x)));
    (d < 0) == (s.wrapping_add(t) <= 0)
}

/// Returns true if the given coordinates (relative to the centre of the shape) lie within a
/// star shaped polygon.
/// Breaks the polygon into a series of triangles around the centre point (0, 0) and then tests
/// the coordinates against each triangle until a match is found (or not).
fn is_point_in_star_shaped_polygon(x: i32, y: i32, shape: &[Point]) -> bool {
    let mut it = 0;
    while it != shape.len() {
        // The iterator advances inside the body.
        let v1 = shape[it];
        it += 1;
        let v2 = if it == shape.len() {
            shape[0]
        } else {
            shape[it]
        };

        if is_point_in_triangle(x, y, v1, v2, Point { x: 0, y: 0 }) {
            return true;
        }
    }

    false
}

/// `TileAddWrap`, with `construction.freeform_edges` read at the call.
fn tile_add_wrap(w: &World, tile: TileIndex, x: i32, y: i32) -> TileIndex {
    // SAFETY: The module's settings contract.
    let freeform = unsafe { w.shared.settings().freeform_edges.read() };
    w.dimensions.tile_add_wrap(tile, x, y, w.size_y(), freeform)
}

/// Creates a number of tree groups.
/// The number of trees in each group depends on how many trees are actually placed around the
/// given tile. Returns true on world-generation abort.
fn place_tree_groups(c: &Trees, num_groups: u32) -> bool {
    /// How many segments make up the tree group.
    const GROVE_SEGMENTS: usize = 16;
    /// Maximum radius of tree groups.
    const GROVE_RADIUS: u32 = 16;

    // Shape in which trees may be contained. Array is here to reduce allocations.
    let mut grove = [Point::default(); GROVE_SEGMENTS];

    let mut num_groups = num_groups;
    loop {
        let w = World::new(c.s);
        let center_tile = w.dimensions.random_tile_seed(w.size_y(), c.s.random());

        create_random_star_shaped_polygon(c, GROVE_RADIUS.cast_signed(), &mut grove);

        for _ in 0..DEFAULT_TREE_STEPS {
            if (c.t.progress)() {
                return true;
            }
            let w = World::new(c.s);

            let r = c.s.random();
            let x = gb(r, 0, 5).wrapping_sub(GROVE_RADIUS).cast_signed();
            let y = gb(r, 8, 5).wrapping_sub(GROVE_RADIUS).cast_signed();
            let cur_tile = tile_add_wrap(&w, center_tile, x, y);

            if cur_tile == TileIndex::INVALID_TILE {
                continue;
            }
            if !can_plant_trees_on_tile(&w, cur_tile, true) {
                continue;
            }
            if !is_point_in_star_shaped_polygon(x, y, &grove) {
                continue;
            }

            place_tree(c, &w, cur_tile, r, false);
        }

        num_groups = num_groups.wrapping_sub(1);
        if num_groups == 0 {
            return false;
        }
    }
}

/// Place a tree at the same height as an existing tree.
///
/// Add a new tree around the given tile which is at the same height or at some offset (2
/// units) of `height`, the height like the one from the tile.
fn place_tree_at_same_height(c: &Trees, w: &World, tile: TileIndex, height: i32) {
    for _ in 0..DEFAULT_TREE_STEPS {
        let r = c.s.random();
        let x = gb(r, 0, 5).wrapping_sub(16).cast_signed();
        let y = gb(r, 8, 5).wrapping_sub(16).cast_signed();
        let cur_tile = tile_add_wrap(w, tile, x, y);
        if cur_tile == TileIndex::INVALID_TILE {
            continue;
        }

        // Keep in range of the existing tree
        if x.abs() + y.abs() > 16 {
            continue;
        }

        // Clear tile, no farm-tiles or rocks
        if !can_plant_trees_on_tile(w, cur_tile, true) {
            continue;
        }

        // Not too much height difference
        if delta(w.tile_z(cur_tile), height) > 2 {
            continue;
        }

        // Place one tree and quit
        place_tree(c, w, cur_tile, r, false);
        break;
    }
}

/// Place some trees randomly.
///
/// This function just place some trees randomly on the map. Returns true on world-generation
/// abort.
pub(crate) fn place_trees_randomly(c: &Trees) -> bool {
    let s = c.s;
    let max_height = s.settings().map_height_limit();

    let w = World::new(s);
    let mut i = w
        .dimensions
        .scale_by_size(w.size_y(), u32::from(DEFAULT_TREE_STEPS))
        .cast_signed();
    if editor() {
        i /= i32::from(EDITOR_TREE_DIV);
    }
    loop {
        'attempt: {
            let w = World::new(s);
            let r = s.random();
            let tile = w.dimensions.random_tile_seed(w.size_y(), r);

            if (c.t.progress)() {
                return true;
            }
            let w = World::new(s);

            if can_plant_trees_on_tile(&w, tile, true) {
                place_tree(c, &w, tile, r, false);
                if s.settings().tree_placer() != TreePlacer::TP_IMPROVED {
                    break 'attempt;
                }

                // Place a number of trees based on the tile height.
                //  This gives a cool effect of multiple trees close together.
                //  It is almost real life ;)
                let ht = w.tile_z(tile);
                // The higher we get, the more trees we plant
                let mut j = w.tile_z(tile) * 2;
                // Above snowline more trees!
                if s.settings().landscape() == LandscapeType::Arctic
                    && ht > i32::from(crate::snow_line::get_snow_line(s))
                {
                    j *= 3;
                }
                // Scale generation by maximum map height.
                if u32::from(max_height) > crate::genworld::MAP_HEIGHT_LIMIT_ORIGINAL {
                    j = (j
                        .cast_unsigned()
                        .wrapping_mul(crate::genworld::MAP_HEIGHT_LIMIT_ORIGINAL)
                        / u32::from(max_height))
                    .cast_signed();
                }
                while j != 0 {
                    j -= 1;
                    place_tree_at_same_height(c, &w, tile, ht);
                }
            }
        }
        i -= 1;
        if i == 0 {
            break;
        }
    }

    // place extra trees at rainforest area
    if s.settings().landscape() == LandscapeType::Tropic {
        let w = World::new(s);
        i = w
            .dimensions
            .scale_by_size(w.size_y(), u32::from(DEFAULT_RAINFOREST_TREE_STEPS))
            .cast_signed();
        if editor() {
            i /= i32::from(EDITOR_TREE_DIV);
        }

        loop {
            let w = World::new(s);
            let r = s.random();
            let tile = w.dimensions.random_tile_seed(w.size_y(), r);

            if (c.t.progress)() {
                return true;
            }
            let w = World::new(s);

            if w.asserted(move |m| crate::tile_map::get_tropic_zone(m, tile))
                == TropicZone::TROPICZONE_RAINFOREST
                && can_plant_trees_on_tile(&w, tile, false)
            {
                place_tree(c, &w, tile, r, false);
            }
            i -= 1;
            if i == 0 {
                break;
            }
        }
    }
    false
}

/// Place some trees in a radius around a tile.
/// The trees are placed in an quasi-normal distribution around the indicated tile, meaning that
/// while the radius does define a square, the distribution inside the square will be roughly
/// circular. This function uses the interactive RNG and must only be used in editor and map
/// generation. `treetype` must be a valid tree type for the climate; `radius` is the maximum
/// distance (on each axis) from tile to place trees, `count` the maximum number of trees to
/// place, and `set_zone` whether to create a rainforest zone when placing rainforest trees.
/// Returns the number of trees actually placed.
pub(crate) fn place_tree_group_around_tile(
    c: &Trees,
    random: &crate::genworld::WorldServices,
    tile: TileIndex,
    treetype: TreeType,
    radius: u32,
    count: u32,
    set_zone: bool,
) -> u32 {
    let w = World::new(c.s);
    native_assert!(w.assertions() => editor()); // Due to InteractiveRandom being used in this function
    native_assert!(w.assertions() => u32::from(treetype.to_underlying())
            < u32::from(TreeType::TREE_TOYLAND.to_underlying()) + TREE_COUNT_TOYLAND);
    let allow_desert = treetype == TreeType::TREE_CACTUS;
    let mut planted = 0_u32;

    for _ in 0..count {
        // Simple quasi-normal distribution with range [-radius; radius)
        let mkcoord = || {
            let rand = (random.interactive_random)();
            let dist = gb(rand, 0, 8) + gb(rand, 8, 8) + gb(rand, 16, 8) + gb(rand, 24, 8);
            let scu = dist.wrapping_mul(radius) / 512;
            scu.wrapping_sub(radius).cast_signed()
        };
        let xofs = mkcoord();
        let yofs = mkcoord();
        let tile_to_plant = tile_add_wrap(&w, tile, xofs, yofs);
        if tile_to_plant != TileIndex::INVALID_TILE {
            if w.kind(tile_to_plant) == TileType::MP_TREES
                && w.asserted(move |m| get_tree_count(m, tile_to_plant)) < 4
            {
                c.add_tree_count(tile_to_plant, 1);
                c.set_tree_growth(tile_to_plant, TreeGrowthStage::Growing1);
                c.mark_tile_dirty_by_tile(tile_to_plant);
                planted += 1;
            } else if can_plant_trees_on_tile(&w, tile_to_plant, allow_desert) {
                plant_trees_on_tile(c, &w, tile_to_plant, treetype, 0, TreeGrowthStage::Grown);
                c.mark_tile_dirty_by_tile(tile_to_plant);
                planted += 1;
            }
        }
    }

    if set_zone
        && is_inside_mm(
            usize::from(treetype.to_underlying()),
            usize::from(TreeType::TREE_RAINFOREST.to_underlying()),
            usize::from(TreeType::TREE_CACTUS.to_underlying()),
        )
    {
        let map = w.dimensions;
        // The native TileArea(tile) constructor starts with zero extents.
        let mut area = crate::tilearea::TileArea { tile, w: 0, h: 0 };
        area.expand(radius.cast_signed(), map, w.size_y());
        for t in area.tiles(map) {
            if w.kind(t) != TileType::MP_VOID
                && map.distance_square(tile, t) < radius.wrapping_mul(radius)
            {
                (c.s.set_tropic_zone)(t.base(), TropicZone::TROPICZONE_RAINFOREST.to_underlying());
            }
        }
    }

    planted
}

/// Place new trees.
///
/// This function takes care of the selected tree placer algorithm and place randomly the trees
/// for a new game. Returns true on world-generation abort.
pub(crate) fn generate_trees(c: &Trees) -> bool {
    let s = c.s;
    let tree_placer = || s.settings().tree_placer();

    if tree_placer() == TreePlacer::TP_NONE {
        return false;
    }

    let mut i: u32 = match tree_placer() {
        TreePlacer::TP_ORIGINAL => {
            if s.settings().landscape() == LandscapeType::Arctic {
                15
            } else {
                6
            }
        }
        TreePlacer::TP_IMPROVED => {
            if s.settings().landscape() == LandscapeType::Arctic {
                4
            } else {
                2
            }
        }
        _ => not_reached(),
    };

    let w = World::new(s);
    let scale_by_size = |n: u32| w.dimensions.scale_by_size(w.size_y(), n);
    let mut total = scale_by_size(u32::from(DEFAULT_TREE_STEPS));
    if s.settings().landscape() == LandscapeType::Tropic {
        total = total.wrapping_add(scale_by_size(u32::from(DEFAULT_RAINFOREST_TREE_STEPS)));
    }
    total = total.wrapping_mul(i);
    let num_groups = if s.settings().landscape() == LandscapeType::Toyland {
        0
    } else {
        scale_by_size(gb(s.random(), 0, 5) + 25)
    };
    total = total.wrapping_add(num_groups.wrapping_mul(u32::from(DEFAULT_TREE_STEPS)));
    if (c.t.progress_total)(total) {
        return true;
    }

    if num_groups != 0 && place_tree_groups(c, num_groups) {
        return true;
    }

    while i != 0 {
        if place_trees_randomly(c) {
            return true;
        }
        i -= 1;
    }
    false
}

/// Plant a tree. `args.tile` is the end tile of area-drag; `args.tree_to_plant`
/// `TREE_INVALID` means random. Writes the cost of this operation or an error to `out`.
fn cmd_plant_tree(
    c: &Trees,
    commands: &CommandServices,
    flags: DoCommandFlags,
    args: &PlantTreeArgs,
    out: Cost<'_>,
) {
    let s = c.s;
    let mut msg = StringID::INVALID_STRING_ID;
    // CommandCost cost(EXPENSES_OTHER): `AddCost` saturates.
    let mut cost: i64 = 0;
    let w = World::new(s);

    if args.start_tile >= w.types.count() {
        cmd_error(out);
        return;
    }
    // Check the tree type within the current climate
    let climate = usize::from(s.settings().landscape().to_underlying());
    if TreeType::from_underlying(args.tree_to_plant) != TreeType::TREE_INVALID
        && !is_inside_bs(
            usize::from(args.tree_to_plant),
            usize::from(TREE_BASE_BY_LANDSCAPE[climate]),
            usize::from(TREE_COUNT_BY_LANDSCAPE[climate]),
        )
    {
        cmd_error(out);
        return;
    }

    let company = if editor() {
        std::ptr::null_mut()
    } else {
        crate::company::finances_if_valid(
            commands.finance,
            CompanyID::from_base((commands.shared.current_company)()),
        )
    };
    let mut limit = if company.is_null() {
        i32::MAX
    } else {
        // SAFETY: A valid company's finances; one field-sized load.
        gb(
            unsafe { std::ptr::addr_of!((*company).tree_limit).read() },
            16,
            16,
        )
        .cast_signed()
    };
    // `c->tree_limit -= 1 << 16`.
    let debit = || {
        if !company.is_null() {
            // SAFETY: As above; one field-sized load and store with no call between.
            unsafe {
                let field = std::ptr::addr_of_mut!((*company).tree_limit);
                field.write(field.read().wrapping_sub(1 << 16));
            }
        }
    };

    let mut iter = crate::tilearea::TileIterator::create(
        w.dimensions,
        w.types.count(),
        TileIndex::from_base(args.tile),
        TileIndex::from_base(args.start_tile),
        args.diagonal,
    );
    'tiles: while iter.tile() != TileIndex::INVALID_TILE {
        let current_tile = iter.tile();
        'next: {
            match w.kind(current_tile) {
                TileType::MP_TREES => {
                    // no more space for trees?
                    if w.asserted(move |m| get_tree_count(m, current_tile)) == 4 {
                        msg = STR_ERROR_TREE_ALREADY_HERE;
                        break 'next;
                    }

                    // Test tree limit.
                    limit -= 1;
                    if limit < 1 {
                        msg = STR_ERROR_TREE_PLANT_LIMIT_REACHED;
                    } else {
                        if flags.test(DoCommandFlag::Execute) {
                            c.add_tree_count(current_tile, 1);
                            c.mark_tile_dirty_by_tile(current_tile);
                            debit();
                        }
                        // 2x as expensive to add more trees to an existing tile
                        cost = cost.saturating_add(
                            crate::company::price(crate::economy_type::Price::PR_BUILD_TREES)
                                .saturating_mul(2),
                        );
                    }
                }

                kind @ (TileType::MP_WATER | TileType::MP_CLEAR) => {
                    if kind == TileType::MP_WATER
                        && (!w.is_coast(current_tile)
                            || crate::slope_func::is_slope_with_one_corner_raised(
                                w.tile_slope(current_tile),
                            ))
                    {
                        msg = STR_ERROR_CAN_T_BUILD_ON_WATER;
                        break 'next;
                    }

                    if w.is_bridge_above(current_tile) {
                        msg = STR_ERROR_SITE_UNSUITABLE;
                        break 'next;
                    }

                    let mut treetype = TreeType::from_underlying(args.tree_to_plant);
                    let zone =
                        || w.asserted(move |m| crate::tile_map::get_tropic_zone(m, current_tile));
                    // Be a bit picky about which trees go where.
                    if s.settings().landscape() == LandscapeType::Tropic
                        && treetype != TreeType::TREE_INVALID
                        && (
                            // No cacti outside the desert
                            (treetype == TreeType::TREE_CACTUS
                                && zone() != TropicZone::TROPICZONE_DESERT)
                                // No rainforest trees outside the rainforest, except in the editor mode where it makes those tiles rainforest tile
                                || (is_inside_mm(
                                    usize::from(treetype.to_underlying()),
                                    usize::from(TreeType::TREE_RAINFOREST.to_underlying()),
                                    usize::from(TreeType::TREE_CACTUS.to_underlying()),
                                ) && zone() != TropicZone::TROPICZONE_RAINFOREST
                                    && !editor())
                                // And no subtropical trees in the desert/rainforest
                                || (is_inside_mm(
                                    usize::from(treetype.to_underlying()),
                                    usize::from(TreeType::TREE_SUB_TROPICAL.to_underlying()),
                                    usize::from(TreeType::TREE_TOYLAND.to_underlying()),
                                ) && zone() != TropicZone::TROPICZONE_NORMAL)
                        )
                    {
                        msg = STR_ERROR_TREE_WRONG_TERRAIN_FOR_TREE_TYPE;
                        break 'next;
                    }

                    // Test tree limit.
                    limit -= 1;
                    if limit < 1 {
                        msg = STR_ERROR_TREE_PLANT_LIMIT_REACHED;
                    } else {
                        if w.kind(current_tile) == TileType::MP_CLEAR {
                            // Remove fields or rocks. Note that the ground will get barrened
                            match w.asserted(move |m| get_clear_ground(m, current_tile)) {
                                ClearGround::CLEAR_FIELDS | ClearGround::CLEAR_ROCKS => {
                                    crate::landscape_cmd::clear_command(
                                        commands,
                                        out.0,
                                        current_tile,
                                        flags,
                                    );
                                    // A failed clear is the command's result.
                                    if out.failed() {
                                        return;
                                    }
                                    cost = cost.saturating_add(out.get_cost());
                                }
                                _ => {}
                            }
                        }

                        if !editor()
                            && crate::company_base::is_valid_id(
                                s,
                                crate::company_type::CompanyID::from_base((s.current_company)()),
                            )
                        {
                            let t = crate::town::spatial::closest_town_from_tile(
                                s,
                                current_tile,
                                u32::from(crate::town::authority_distance(s)),
                            );
                            if !t.is_null() {
                                c.change_town_rating(
                                    t,
                                    crate::town_type::RATING_TREE_UP_STEP,
                                    crate::town_type::RATING_TREE_MAXIMUM,
                                    flags,
                                );
                            }
                        }

                        if flags.test(DoCommandFlag::Execute) {
                            if treetype == TreeType::TREE_INVALID {
                                treetype =
                                    get_random_tree_type(&w, current_tile, gb(s.random(), 24, 8));
                                if treetype == TreeType::TREE_INVALID {
                                    treetype = TreeType::TREE_CACTUS;
                                }
                            }

                            // Plant full grown trees in scenario editor
                            plant_trees_on_tile(
                                c,
                                &w,
                                current_tile,
                                treetype,
                                0,
                                if editor() {
                                    TreeGrowthStage::Grown
                                } else {
                                    TreeGrowthStage::Growing1
                                },
                            );
                            c.mark_tile_dirty_by_tile(current_tile);
                            debit();

                            // When planting rainforest-trees, set tropiczone to rainforest in editor.
                            if editor()
                                && is_inside_mm(
                                    usize::from(treetype.to_underlying()),
                                    usize::from(TreeType::TREE_RAINFOREST.to_underlying()),
                                    usize::from(TreeType::TREE_CACTUS.to_underlying()),
                                )
                            {
                                (s.set_tropic_zone)(
                                    current_tile.base(),
                                    TropicZone::TROPICZONE_RAINFOREST.to_underlying(),
                                );
                            }
                        }
                        cost = cost.saturating_add(crate::company::price(
                            crate::economy_type::Price::PR_BUILD_TREES,
                        ));
                    }
                }

                _ => msg = STR_ERROR_SITE_UNSUITABLE,
            }

            // Tree limit used up? No need to check more.
            if limit < 0 {
                break 'tiles;
            }
        }
        iter.advance(w.dimensions, w.types.count());
    }

    if cost == 0 {
        out.error(msg);
    } else {
        (out.1.expense_money)(out.0, ExpensesType::EXPENSES_OTHER.to_underlying(), cost);
    }
}

/// `ClearTile_Trees`; returns the cost, of `EXPENSES_CONSTRUCTION`.
pub(crate) fn clear_tile_trees(c: &Trees, tile: TileIndex, flags: DoCommandFlags) -> i64 {
    let s = c.s;

    if crate::company_base::is_valid_id(
        s,
        crate::company_type::CompanyID::from_base((s.current_company)()),
    ) {
        let t = crate::town::spatial::closest_town_from_tile(
            s,
            tile,
            u32::from(crate::town::authority_distance(s)),
        );
        if !t.is_null() {
            c.change_town_rating(
                t,
                crate::town_type::RATING_TREE_DOWN_STEP,
                crate::town_type::RATING_TREE_MINIMUM,
                flags,
            );
        }
    }

    let w = World::new(s);
    let mut num = u32::from(w.asserted(move |m| get_tree_count(m, tile)));
    if is_inside_mm(
        usize::from(w.asserted(move |m| get_tree_type(m, tile)).to_underlying()),
        usize::from(TreeType::TREE_RAINFOREST.to_underlying()),
        usize::from(TreeType::TREE_CACTUS.to_underlying()),
    ) {
        num *= 4;
    }

    if flags.test(DoCommandFlag::Execute) {
        crate::ground::do_clear_square(tile, s);
    }

    i64::from(num).saturating_mul(crate::company::price(
        crate::economy_type::Price::PR_CLEAR_TREES,
    ))
}

/// `TileLoopTreesDesert`.
fn tile_loop_trees_desert(c: &Trees, w: &World, tile: TileIndex, settings: LoopSettings) {
    match w.asserted(move |m| crate::tile_map::get_tropic_zone(m, tile)) {
        TropicZone::TROPICZONE_DESERT => {
            if w.asserted(move |m| get_tree_ground(m, tile)) != TreeGround::TREE_GROUND_SNOW_DESERT
            {
                c.set_tree_ground_density(tile, TreeGround::TREE_GROUND_SNOW_DESERT, 3);
                c.mark_tile_dirty_by_tile(tile);
            }
        }

        TropicZone::TROPICZONE_RAINFOREST => {
            const FOREST_SOUNDS: [SoundFx; 4] = [
                SoundFx::SND_42_RAINFOREST_1,
                SoundFx::SND_43_RAINFOREST_2,
                SoundFx::SND_44_RAINFOREST_3,
                SoundFx::SND_48_RAINFOREST_4,
            ];
            let r = c.s.random();

            if chance16_i(1, 200, r) && settings.ambient {
                (c.s.play_sound)(
                    tile.base(),
                    u16::from(FOREST_SOUNDS[gb(r, 16, 2) as usize].to_underlying()),
                );
            }
        }

        _ => {}
    }
}

/// `TileLoopTreesAlps`.
#[allow(clippy::cast_sign_loss, reason = "std::min<uint> of a nonnegative int")]
fn tile_loop_trees_alps(c: &Trees, w: &World, tile: TileIndex, settings: LoopSettings) {
    let k = w.tile_z(tile) - i32::from(crate::snow_line::get_snow_line(c.s)) + 1;

    if k < 0 {
        match w.asserted(move |m| get_tree_ground(m, tile)) {
            TreeGround::TREE_GROUND_SNOW_DESERT => {
                c.set_tree_ground_density(tile, TreeGround::TREE_GROUND_GRASS, 3);
            }
            TreeGround::TREE_GROUND_ROUGH_SNOW => {
                c.set_tree_ground_density(tile, TreeGround::TREE_GROUND_ROUGH, 3);
            }
            _ => return,
        }
    } else {
        let density = (k as u32).min(3);

        if w.asserted(move |m| get_tree_ground(m, tile)) != TreeGround::TREE_GROUND_SNOW_DESERT
            && w.asserted(move |m| get_tree_ground(m, tile)) != TreeGround::TREE_GROUND_ROUGH_SNOW
        {
            let tg =
                if w.asserted(move |m| get_tree_ground(m, tile)) == TreeGround::TREE_GROUND_ROUGH {
                    TreeGround::TREE_GROUND_ROUGH_SNOW
                } else {
                    TreeGround::TREE_GROUND_SNOW_DESERT
                };
            c.set_tree_ground_density(tile, tg, density);
        } else if u32::from(w.asserted(move |m| get_tree_density(m, tile))) != density {
            c.set_tree_ground_density(tile, w.asserted(move |m| get_tree_ground(m, tile)), density);
        } else {
            if w.asserted(move |m| get_tree_density(m, tile)) == 3 {
                let r = c.s.random();
                if chance16_i(1, 200, r) && settings.ambient {
                    let sound = if r & 0x8000_0000 != 0 {
                        SoundFx::SND_39_ARCTIC_SNOW_2
                    } else {
                        SoundFx::SND_34_ARCTIC_SNOW_1
                    };
                    (c.s.play_sound)(tile.base(), u16::from(sound.to_underlying()));
                }
            }
            return;
        }
    }
    c.mark_tile_dirty_by_tile(tile);
}

/// Check if trees on this tile are allowed to spread.
/// If they are allowed to spread, they are also allowed to die.
fn trees_on_tile_can_spread(w: &World, tile: TileIndex, settings: LoopSettings) -> bool {
    // Desert and rainforest trees need special handling.
    if settings.climate == LandscapeType::Tropic {
        return match w.asserted(move |m| crate::tile_map::get_tropic_zone(m, tile)) {
            // Cacti never spread.
            TropicZone::TROPICZONE_DESERT => false,
            TropicZone::TROPICZONE_RAINFOREST => {
                settings.extra == ExtraTreePlacement::ETP_SPREAD_ALL
                    || settings.extra == ExtraTreePlacement::ETP_SPREAD_RAINFOREST
            }
            _ => settings.extra == ExtraTreePlacement::ETP_SPREAD_ALL,
        };
    }

    settings.extra == ExtraTreePlacement::ETP_SPREAD_ALL
}

/// `TileLoop_Trees`. `types` is the tile-loop batch's map descriptor; `tick_counter` is the
/// `TimerGameTick::counter` that `tile_loop::run` read for the batch.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the uint32_t cycle of a uint64_t sum"
)]
pub(crate) fn tile_loop_trees(
    c: &Trees,
    types: &TileTypeAccess,
    tile: TileIndex,
    settings: &LoopSettings,
    tick_counter: u64,
) {
    /// How many tile updates happen for one tree update
    const TREE_UPDATE_FREQUENCY: u32 = 16;

    let w = World {
        types: types.without_native_assert(),
        shared: c.s,
        dimensions: Map::from_log_x(settings.size_x.trailing_zeros()),
    };
    let mut tile = tile;

    if w.asserted(move |m| get_tree_ground(m, tile)) == TreeGround::TREE_GROUND_SHORE {
        // The tile's type is `MP_TREES`, read by the scheduler before this call, and the
        // `GetTreeGround` read above writes nothing.
        // SAFETY: the getter lends the process-lifetime water table; flooding may reenter
        // trees but cannot reset the map, and no owner state is borrowed here.
        let water = unsafe { &*(c.s.water_services)() };
        crate::water::tile_loop_water(
            &crate::water::Flood::new(&w, water),
            tile,
            TileType::MP_TREES,
            false,
        );
    } else {
        match settings.climate {
            LandscapeType::Tropic => tile_loop_trees_desert(c, &w, tile, *settings),
            LandscapeType::Arctic => tile_loop_trees_alps(c, &w, tile, *settings),
            _ => {}
        }
    }

    crate::newgrf_generic::ambient_sound_effect(settings.ambient_callback, tile);

    // TimerGameTick::counter is incremented by 256 between each call, so ignore lower 8 bits.
    // Also, we use a simple hash to spread the updates evenly over the map.
    // 11 and 9 are just some co-prime numbers for better spread.
    let cycle = (11 * w.dimensions.tile_x(tile))
        .wrapping_add(9 * w.dimensions.tile_y(tile))
        .wrapping_add((tick_counter >> 8) as u32);

    // Handle growth of grass (under trees/on MP_TREES tiles) at every 8th processings, like
    // it's done for grass on MP_CLEAR tiles.
    if (cycle & 7) == 7
        && w.asserted(move |m| get_tree_ground(m, tile)) == TreeGround::TREE_GROUND_GRASS
    {
        let density = u32::from(w.asserted(move |m| get_tree_density(m, tile)));
        if density < 3 {
            c.set_tree_ground_density(tile, TreeGround::TREE_GROUND_GRASS, density + 1);
            c.mark_tile_dirty_by_tile(tile);
        }
    }

    if settings.extra == ExtraTreePlacement::ETP_NO_GROWTH_NO_SPREAD {
        return;
    }

    if cycle % TREE_UPDATE_FREQUENCY != TREE_UPDATE_FREQUENCY - 1 {
        return;
    }

    match w.asserted(move |m| get_tree_growth(m, tile)) {
        // regular sized tree
        TreeGrowthStage::Grown => {
            if settings.climate == LandscapeType::Tropic
                && w.asserted(move |m| get_tree_type(m, tile)) != TreeType::TREE_CACTUS
                && w.asserted(move |m| crate::tile_map::get_tropic_zone(m, tile))
                    == TropicZone::TROPICZONE_DESERT
            {
                c.add_tree_growth(tile, 1);
            } else {
                let spread = match gb(c.s.random(), 0, 3) {
                    // start destructing
                    0 => {
                        c.add_tree_growth(tile, 1);
                        false
                    }
                    // add a tree
                    1 => {
                        if w.asserted(move |m| get_tree_count(m, tile)) < 4
                            && trees_on_tile_can_spread(&w, tile, *settings)
                        {
                            c.add_tree_count(tile, 1);
                            c.set_tree_growth(tile, TreeGrowthStage::Growing1);
                            false
                        } else {
                            true
                        }
                    }
                    2 => true,
                    _ => return,
                };
                // add a neighbouring tree
                if spread && trees_on_tile_can_spread(&w, tile, *settings) {
                    let treetype = w.asserted(move |m| get_tree_type(m, tile));

                    let direction = crate::direction_type::Direction::from_underlying(
                        (c.s.random()
                            % u32::from(crate::direction_type::Direction::DIR_END.to_underlying()))
                            as u8,
                    );
                    tile += w.dimensions.tile_offs_by_dir(direction);

                    if !can_plant_trees_on_tile(&w, tile, false) {
                        return;
                    }

                    // Don't plant trees, if ground was freshly cleared
                    if w.kind(tile) == TileType::MP_CLEAR
                        && w.asserted(move |m| get_clear_ground(m, tile))
                            == ClearGround::CLEAR_GRASS
                        && !w.asserted(move |m| crate::clear_map::is_snow_tile(m, tile))
                        && w.asserted(move |m| get_clear_density(m, tile)) != 3
                    {
                        return;
                    }

                    plant_trees_on_tile(c, &w, tile, treetype, 0, TreeGrowthStage::Growing1);
                }
            }
        }

        // final stage of tree destruction
        TreeGrowthStage::Dead => {
            if !trees_on_tile_can_spread(&w, tile, *settings) {
                // if trees can't spread just plant a new one to prevent deforestation
                c.set_tree_growth(tile, TreeGrowthStage::Growing1);
            } else if w.asserted(move |m| get_tree_count(m, tile)) > 1 {
                // more than one tree, delete it
                c.add_tree_count(tile, -1);
                c.set_tree_growth(tile, TreeGrowthStage::Grown);
            } else {
                // just one tree, change type into MP_CLEAR
                match w.asserted(move |m| get_tree_ground(m, tile)) {
                    TreeGround::TREE_GROUND_SHORE => (c.s.make_shore)(tile.base()),
                    TreeGround::TREE_GROUND_GRASS => c.make_clear(
                        tile,
                        ClearGround::CLEAR_GRASS,
                        u32::from(w.asserted(move |m| get_tree_density(m, tile))),
                    ),
                    TreeGround::TREE_GROUND_ROUGH => {
                        c.make_clear(tile, ClearGround::CLEAR_ROUGH, 3);
                    }
                    TreeGround::TREE_GROUND_ROUGH_SNOW => {
                        let density = u32::from(w.asserted(move |m| get_tree_density(m, tile)));
                        c.make_clear(tile, ClearGround::CLEAR_ROUGH, 3);
                        (c.s.make_snow)(tile.base(), density);
                    }
                    // snow or desert
                    _ => {
                        if settings.climate == LandscapeType::Tropic {
                            c.make_clear(
                                tile,
                                ClearGround::CLEAR_DESERT,
                                u32::from(w.asserted(move |m| get_tree_density(m, tile))),
                            );
                        } else {
                            let density = u32::from(w.asserted(move |m| get_tree_density(m, tile)));
                            c.make_clear(tile, ClearGround::CLEAR_GRASS, 3);
                            (c.s.make_snow)(tile.base(), density);
                        }
                    }
                }
            }
        }

        _ => c.add_tree_growth(tile, 1),
    }

    c.mark_tile_dirty_by_tile(tile);
}

/// Decrement the tree tick counter.
/// The interval is scaled by map size to allow for the same density regardless of size.
/// Adjustment for map sizes below the standard 256 * 256 are handled earlier.
/// Returns true if the counter was decremented past zero.
#[allow(clippy::cast_possible_truncation, reason = "uint8_t -= uint")]
fn decrement_tree_counter(w: &World) -> bool {
    // Ensure _trees_tick_ctr can be decremented past zero only once for the largest map size.
    const _: () = assert!(
        2 * (crate::map_type::MAX_MAP_SIZE_BITS - crate::map_type::MIN_MAP_SIZE_BITS) - 4
            <= u8::BITS
    );

    // byte underflow
    let counter = &raw mut _trees_tick_ctr;
    // SAFETY: The counter's contract; no call runs between the load and the store.
    unsafe {
        let old_trees_tick_ctr = counter.read();
        counter.write(
            u32::from(old_trees_tick_ctr).wrapping_sub(w.dimensions.scale_by_size(w.size_y(), 1))
                as u8,
        );
        old_trees_tick_ctr <= counter.read()
    }
}

/// Place a random tree on a random tile.
/// If `rainforest` is set the random tile must be in a rainforest zone.
fn plant_random_tree(c: &Trees, w: &World, rainforest: bool) {
    let r = c.s.random();
    let tile = w.dimensions.random_tile_seed(w.size_y(), r);

    if rainforest
        && w.asserted(move |m| crate::tile_map::get_tropic_zone(m, tile))
            != TropicZone::TROPICZONE_RAINFOREST
    {
        return;
    }
    if !can_plant_trees_on_tile(w, tile, false) {
        return;
    }

    let tree = get_random_tree_type(w, tile, gb(r, 24, 8));
    if tree == TreeType::TREE_INVALID {
        return;
    }

    plant_trees_on_tile(c, w, tile, tree, 0, TreeGrowthStage::Growing1);
}

/// `OnTick_Trees`.
pub(crate) fn on_tick_trees(c: &Trees) {
    let s = c.s;
    // SAFETY: The module's settings contract.
    let extra_tree_placement =
        || ExtraTreePlacement(unsafe { s.settings().extra_tree_placement.read() });

    // Don't spread trees if that's not allowed
    if extra_tree_placement() == ExtraTreePlacement::ETP_NO_SPREAD
        || extra_tree_placement() == ExtraTreePlacement::ETP_NO_GROWTH_NO_SPREAD
    {
        return;
    }

    let w = World::new(s);
    // Skip some tree ticks for map sizes below 256 * 256. 64 * 64 is 16 times smaller, so
    // this is the maximum number of ticks that are skipped. Number of ticks to skip is
    // inversely proportional to map size, so that is handled to create a mask.
    let skip = w.dimensions.scale_by_size(w.size_y(), 16).cast_signed();
    if skip < 16 && ((s.tick_counter)() & i64::from(16 / skip - 1).cast_unsigned()) != 0 {
        return;
    }

    // place a tree at a random rainforest spot
    if s.settings().landscape() == LandscapeType::Tropic {
        let mut c_ = w.dimensions.scale_by_size(w.size_y(), 1);
        while c_ > 0 {
            plant_random_tree(c, &w, true);
            c_ -= 1;
        }
    }

    if !decrement_tree_counter(&w)
        || extra_tree_placement() == ExtraTreePlacement::ETP_SPREAD_RAINFOREST
    {
        return;
    }

    // place a tree at a random spot
    plant_random_tree(c, &w, false);
}

/// `InitializeTrees`.
pub(crate) fn initialize_trees() {
    // SAFETY: The counter's contract.
    unsafe { (&raw mut _trees_tick_ctr).write(0) };
}

/// `OnTick_Trees` from the session tick.
/// # Safety
/// Tables are live and immutable; game thread only. Services are `noexcept`.
pub(crate) unsafe fn tick(services: *const TreeServices, shared: *const Services) {
    // SAFETY: The caller supplies live immutable tables for this serialized entry.
    on_tick_trees(&unsafe { Trees::new(services, shared) });
}

/// `GenerateTrees` from world generation; true when a progress service reported a
/// world-generation abort.
/// # Safety
/// Tables are live and immutable; game thread only. Services are `noexcept`.
pub(crate) unsafe fn generate(services: *const TreeServices, shared: *const Services) -> bool {
    // SAFETY: The caller supplies live immutable tables for this serialized entry.
    generate_trees(&unsafe { Trees::new(services, shared) })
}

/// `InitializeTrees`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_trees_initialize() {
    initialize_trees();
}

/// `PlaceTreesRandomly`; 1 when a progress service reported a world-generation abort.
/// # Safety
/// Tables are live and immutable; game thread only. Services are `noexcept`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_trees_place_randomly_abi(
    services: *const TreeServices,
    shared: *const Services,
) -> u8 {
    // SAFETY: The caller supplies live immutable tables for this serialized entry.
    u8::from(place_trees_randomly(&unsafe {
        Trees::new(services, shared)
    }))
}

/// `PlaceTreeGroupAroundTile`, called by the native scenario-editor brush; a positional shim
/// over the typed entry.
/// # Safety
/// Tables and canonical map remain live under the game-state mutex; no reset or yield.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_trees_place_group(
    tile: u32,
    treetype: u8,
    radius: u32,
    count: u32,
    set_zone: bool,
    services: *const TreeServices,
    shared: *const Services,
    random: &crate::genworld::WorldServices,
) -> u32 {
    // SAFETY: The caller supplies live immutable tables for this serialized entry.
    let c = unsafe { Trees::new(services, shared) };
    place_tree_group_around_tile(
        &c,
        random,
        TileIndex::from_base(tile),
        TreeType::from_underlying(treetype),
        radius,
        count,
        set_zone,
    )
}

/// `CmdPlantTree`, writing its result to the native slot `out`.
/// # Safety
/// Tables are live and immutable; game thread only. Services are `noexcept`. `args` and the
/// native result slot live for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_trees_cmd_plant(
    flags: u16,
    args: *const PlantTreeArgs,
    out: *mut CommandCost,
    services: *const TreeServices,
    shared: *const Services,
    commands: *const CommandServices,
) {
    // SAFETY: The caller's contract.
    unsafe {
        let commands = &*commands;
        cmd_plant_tree(
            &Trees::new(services, shared),
            commands,
            DoCommandFlags::from_base(flags),
            &*args,
            Cost(out, commands.cost),
        );
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDTreeServices" ["probe"] => crate::trees::TreeServices {
        add_count,
        add_growth,
        authority,
        cos,
        make_clear,
        make_tree,
        progress,
        progress_total,
        set_ground_density,
        set_growth,
        sin,
        town,
    };
    "OpenTTDTreeLoopSettings" ["probe"] => LoopSettings {
        size_x,
        climate,
        extra,
        ambient,
        ambient_callback,
    };
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod packing_tests;
