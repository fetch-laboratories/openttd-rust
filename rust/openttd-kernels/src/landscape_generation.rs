/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Landscape generation: `InitializeLandscape` through `GenerateLandscape` (`landscape.cpp`),
//! the conversion of a heightmap image into heights (`heightmap.cpp`) and
//! `ConvertGroundTilesIntoWaterTiles` (`water_cmd.cpp`). The river builder that
//! `FlowRiver` calls is `yapf_river_builder.rs`.
//!
//! Entry contract: the game-state mutex is held, except inside a progress call, which
//! may yield it; the tables a [`GenerationServices`] names are live for the call; `frame`
//! is the native frame of this call; a [`Template`]'s `data` holds `width * height` bytes
//! for the life of its sprite cache entry, which no call in `generate_terrain` evicts; and
//! `file_to_saveload_detailed` addresses the live `_file_to_saveload.ftype.detailed`. Each
//! body takes the map view once, and again after every progress call.
use crate::clear_map::{ClearGround, ClearTile};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::direction_func::{change_diag_dir, diag_dir_to_axis, reverse_diag_dir};
use crate::direction_type::{Axis, DiagDirDiff, DiagDirection};
use crate::fileio_type::DetailedFileType;
use crate::genworld::{
    CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY, GenWorldMode, GenWorldProgress, LandscapeGenerator,
};
use crate::ground::ClearServices;
use crate::heightmap::{HeightmapRotation, Input, MAX_HEIGHTMAP_SIDE_LENGTH_IN_PIXELS};
use crate::landscape::TILE_UPDATE_FREQUENCY;
use crate::landscape_type::LandscapeType;
use crate::map_func::{Map, tile_index_diff_c_by_diag_dir};
use crate::node_hash::NodeSet;
use crate::random_func::chance16;
use crate::services::Services;
use crate::services_assert::{assert_with, native_check, not_reached};
use crate::settings_type::{SettingAddresses, TreePlacer};
use crate::slope_func::{
    complement_slope, get_inclined_slope_direction, is_inclined_slope,
    is_slope_with_one_corner_raised, is_slope_with_three_corners_raised, is_steep_slope,
};
use crate::slope_type::Slope;
use crate::tile_map::{is_inner_tile, set_tile_height, tile_height_in};
use crate::tile_type::{MAX_TILE_HEIGHT, TileIndex, TileType, TropicZone};
use crate::water::WaterServices;
use crate::water_cmd::make_river_and_modify_desert_zone_around;
use crate::water_map::WaterClass;
use crate::witness as w;

/// The native frame of one generation call.
#[repr(C)]
pub struct Frame {
    _private: [u8; 0],
}
/// A map generator sprite: `width * height` template heights.
#[repr(C)]
pub struct Template {
    /// `Sprite::width`.
    pub width: u32,
    /// `Sprite::height`.
    pub height: u32,
    /// `Sprite::data`.
    pub data: *const u8,
}
/// The native tile loop frame of one `RunTileLoop`.
#[repr(C)]
pub struct Loop {
    /// The tree loop's settings.
    pub settings: crate::trees::LoopSettings,
    /// The tile loop's tables.
    pub services: *const crate::tile_loop::Services,
}
/// Uninterpreted native stack capacity for one `RunTileLoop`'s tables; C++ checks that they
/// fit its size and alignment.
#[repr(C, align(16))]
pub struct LoopStorage {
    /// The tables' bytes, which only C++ interprets.
    pub storage: [std::mem::MaybeUninit<u8>; 1024],
}
/// The tables and native leaves of landscape generation.
#[repr(C)]
pub struct GenerationServices {
    /// The shared table.
    pub shared: *const Services,
    /// `MakeClear`, a native map writer.
    pub clear: *const ClearServices,
    /// `MakeSea`, a native map writer.
    pub water: *const WaterServices,
    /// `PlaceTree`'s tables.
    pub trees: *const crate::trees::TreeServices,
    /// `CMD_TERRAFORM_LAND`'s tables.
    pub landscape_commands: *const crate::landscape_cmd::LandscapeServices,
    /// `MakeRiverAndModifyDesertZoneAround`'s tables.
    pub water_commands: *const crate::water_cmd::WaterCommandServices,
    /// `SetGeneratingWorldProgress`; false when the progress call aborted generation.
    pub set_progress: extern "C" fn(*mut Frame, GenWorldProgress, u32) -> bool,
    /// `IncreaseGeneratingWorldProgress`; false when the progress call aborted generation.
    pub increase_progress: extern "C" fn(*mut Frame, GenWorldProgress) -> bool,
    /// Construct a native tile loop in the storage.
    pub begin_loop: extern "C" fn(*mut LoopStorage) -> *const Loop,
    /// Destroy the storage's native tile loop.
    pub end_loop: extern "C" fn(*mut LoopStorage),
    /// `GetSprite(index, SpriteType::MapGen)`, with its `UserError` when it is missing.
    pub terrain_template: extern "C" fn(u32) -> Template,
    /// `&_file_to_saveload.ftype.detailed`.
    pub file_to_saveload_detailed: *const DetailedFileType,
}

/// The tables of one generation call, with the map view each body takes.
pub(crate) struct World<'a> {
    pub(crate) a: &'a GenerationServices,
    pub(crate) s: &'a Services,
    pub(crate) clear: &'a ClearServices,
}
impl<'a> World<'a> {
    /// The context of one call.
    /// # Safety
    /// The module's entry contract.
    #[allow(
        unsafe_code,
        reason = "the module's entry contract: the call's live tables"
    )]
    unsafe fn new(a: &'a GenerationServices) -> Self {
        // SAFETY: The module's entry contract.
        let (s, clear) = unsafe { (&*a.shared, &*a.clear) };
        Self { a, s, clear }
    }
    /// The canonical map view. Generation yields the game-state mutex only in a progress
    /// call, after which each body takes the view again.
    fn view(&self) -> crate::map_func::World<'a> {
        crate::map_func::World::new(self.s)
    }
    /// The settings catalog.
    fn settings(&self) -> &'a SettingAddresses {
        self.s.settings()
    }
    /// The `CMD_TERRAFORM_LAND` tables.
    #[allow(
        unsafe_code,
        reason = "the module's entry contract: the call's live tables"
    )]
    fn landscape_commands(&self) -> &'a crate::landscape_cmd::LandscapeServices {
        // SAFETY: The module's entry contract.
        unsafe { &*self.a.landscape_commands }
    }
    /// `IncreaseGeneratingWorldProgress(stage)`; false when it aborted generation.
    pub(crate) fn increase_progress(&self, frame: *mut Frame, stage: GenWorldProgress) -> bool {
        (self.a.increase_progress)(frame, stage)
    }
    /// `SetGeneratingWorldProgress(stage, total)`; false when it aborted generation.
    fn set_progress(&self, frame: *mut Frame, stage: GenWorldProgress, total: u32) -> bool {
        (self.a.set_progress)(frame, stage, total)
    }
    /// `MakeClear(tile, g, density)`.
    pub(crate) fn make_clear(&self, tile: TileIndex, g: ClearGround, density: u32) {
        (self.clear.make_clear)(tile.base(), g, density);
    }
    /// The two loops the original writes wherever freeform edges void the map's north
    /// edges: `MakeVoid(TileXY(x, 0))` along x, then `MakeVoid(TileXY(0, y))` along y.
    pub(crate) fn void_top_edges(&self) {
        let view = self.view();
        let map = view.dimensions;
        for x in 0..map.size_x() {
            crate::void_map::make_void(&view, map.tile_xy(x, 0), || {
                self.settings().freeform_edges()
            });
        }
        for y in 0..view.size_y() {
            crate::void_map::make_void(&view, map.tile_xy(0, y), || {
                self.settings().freeform_edges()
            });
        }
    }
    /// `MarkWholeScreenDirty`.
    fn mark_whole_screen_dirty(&self) {
        (self.s.screen_dirty)();
    }
    /// `Command<CMD_TERRAFORM_LAND>::Do(flags, tile, slope, dir_up)`, with its own result.
    #[allow(
        unsafe_code,
        reason = "the module's entry contract: the command tables and a call-local result"
    )]
    fn terraform_land(&self, flags: DoCommandFlags, tile: TileIndex, slope: Slope, dir_up: bool) {
        let landscape = self.landscape_commands();
        // SAFETY: The module's entry contract; the scratch result never leaves the call.
        unsafe {
            let (commands, costs) = (&*landscape.commands, &*landscape.costs);
            crate::command::with_cost(costs, |out| {
                crate::landscape_cmd::terraform_command(commands, out.0, tile, slope, dir_up, flags)
            });
        }
    }
    /// The `water_cmd.cpp` tables, for `MakeRiverAndModifyDesertZoneAround`.
    #[allow(
        unsafe_code,
        reason = "the module's entry contract: the call's live tables"
    )]
    pub(crate) fn water_commands(&self) -> &'a crate::water_cmd::WaterCommandServices {
        // SAFETY: The module's entry contract.
        unsafe { &*self.a.water_commands }
    }
}

// landscape.cpp

impl World<'_> {
    /// `InitializeLandscape`.
    fn initialize_landscape(&self) {
        w::hit(w::GENERATION_INITIALIZE);
        let view = self.view();
        let map = view.dimensions;
        let max_y = Map::max_y(view.size_y());
        let freeform = || self.settings().freeform_edges();
        let mut y = u32::from(freeform());
        while y < max_y {
            let mut x = u32::from(freeform());
            while x < map.max_x() {
                self.make_clear(map.tile_xy(x, y), ClearGround::CLEAR_GRASS, 3);
                set_tile_height(&view, map.tile_xy(x, y), 0);
                (self.s.set_tropic_zone)(
                    map.tile_xy(x, y).base(),
                    TropicZone::TROPICZONE_NORMAL.to_underlying(),
                );
                (self.s.clear_bridge_middle)(map.tile_xy(x, y).base());
                x += 1;
            }
            y += 1;
        }

        for x in 0..map.size_x() {
            crate::void_map::make_void(&view, map.tile_xy(x, max_y), freeform);
        }
        for y in 0..view.size_y() {
            crate::void_map::make_void(&view, map.tile_xy(map.max_x(), y), freeform);
        }
    }
}

const _GENTERRAIN_TBL_1: [u8; 5] = [10, 22, 33, 37, 4];
const _GENTERRAIN_TBL_2: [u8; 5] = [0, 0, 0, 0, 33];

impl World<'_> {
    /// `GenerateTerrain`.
    #[allow(
        unsafe_code,
        reason = "the module's entry contract: the template's width * height bytes"
    )]
    #[allow(
        clippy::cast_sign_loss,
        reason = "the original indexes its tables with the int `type`"
    )]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "`(DiagDirection)GB(r, 22, 2)` keeps two bits"
    )]
    #[allow(clippy::too_many_lines, reason = "the original's four direction loops")]
    #[allow(
        clippy::many_single_char_names,
        reason = "the original's `r`, `x`, `y`, `w`, `h` and `p`"
    )]
    fn generate_terrain(&self, r#type: i32, flag: u32) {
        let r = self.s.random();

        /* Choose one of the templates from the graphics file. */
        let templ = (self.a.terrain_template)(
            (((r >> 24) * u32::from(_GENTERRAIN_TBL_1[r#type as usize])) >> 8)
                + u32::from(_GENTERRAIN_TBL_2[r#type as usize])
                + crate::sprites::SPR_MAPGEN_BEGIN,
        );

        let view = self.view();
        let map = view.dimensions;
        let size_y = view.size_y();
        /* Chose a random location to apply the template to. */
        let x = r & map.max_x();
        let y = (r >> map.log_x) & Map::max_y(size_y);

        /* Make sure the template is not too close to the upper edges; bottom edges are checked later. */
        let edge_distance = 1 + u32::from(self.settings().freeform_edges());
        if x <= edge_distance || y <= edge_distance {
            return;
        }

        let direction = DiagDirection::from_underlying(crate::bitmath_func::gb(r, 22, 2) as u8);
        let mut w = templ.width;
        let mut h = templ.height;

        if diag_dir_to_axis(direction, native_check) == Axis::AXIS_Y {
            std::mem::swap(&mut w, &mut h);
        }

        let mut p = templ.data;

        if (flag & 4) != 0 {
            /* This is only executed in secondary/tertiary loops to generate the terrain for arctic and tropic.
             * It prevents the templates to be applied to certain parts of the map based on the flags, thus
             * creating regions with different elevations/topography. */
            let xw = x * size_y;
            let yw = y * map.size_x();
            let bias = (map.size_x() + size_y) * 16;
            let size = view.types.count();

            match flag & 3 {
                0 => {
                    if xw + yw > size - bias {
                        return;
                    }
                }
                1 => {
                    if yw < xw + bias {
                        return;
                    }
                }
                2 => {
                    if xw + yw < size + bias {
                        return;
                    }
                }
                3 => {
                    if xw < yw + bias {
                        return;
                    }
                }
                _ => not_reached(),
            }
        }

        /* Ensure the template does not overflow at the bottom edges of the map; upper edges were checked before. */
        if x + w >= map.max_x() {
            return;
        }
        if y + h >= Map::max_y(size_y) {
            return;
        }

        let mut tile = map.tile_xy(x, y);

        // One template height: `GB(*p, 0, 4)`, then `p++`.
        let mut next = || {
            // SAFETY: The module's entry contract: each loop reads `w * h` bytes.
            let height = u32::from(crate::bitmath_func::gb_u8(unsafe { *p }, 0, 4));
            p = p.wrapping_add(1);
            height
        };
        let mut raise = |tile_cur: TileIndex| {
            let height = next();
            if height >= tile_height_in(&view, tile_cur) {
                set_tile_height(&view, tile_cur, height);
            }
        };

        /* Get the template and overlay in a particular direction over the map's height from the given
         * origin point (tile), and update the map's height everywhere where the height from the template
         * is higher than the height of the map. In other words, this only raises the tile heights. */
        // Each `do { … } while (--h != 0)` wraps an unsigned zero, as the original's does.
        match direction {
            DiagDirection::DIAGDIR_NE => {
                w::hit(w::GENERATION_TEMPLATE_NE);
                loop {
                    let mut tile_cur = tile;

                    let mut w_cur = w;
                    while w_cur != 0 {
                        raise(tile_cur);
                        tile_cur += map.diff(1, 0);
                        w_cur -= 1;
                    }
                    tile += map.diff(0, 1);
                    h = h.wrapping_sub(1);
                    if h == 0 {
                        break;
                    }
                }
            }

            DiagDirection::DIAGDIR_SE => {
                w::hit(w::GENERATION_TEMPLATE_SE);
                loop {
                    let mut tile_cur = tile;

                    let mut h_cur = h;
                    while h_cur != 0 {
                        raise(tile_cur);
                        tile_cur += map.diff(0, 1);
                        h_cur -= 1;
                    }
                    tile += map.diff(1, 0);
                    w = w.wrapping_sub(1);
                    if w == 0 {
                        break;
                    }
                }
            }

            DiagDirection::DIAGDIR_SW => {
                w::hit(w::GENERATION_TEMPLATE_SW);
                tile += map.diff(w.wrapping_sub(1).cast_signed(), 0);
                loop {
                    let mut tile_cur = tile;

                    let mut w_cur = w;
                    while w_cur != 0 {
                        raise(tile_cur);
                        tile_cur = tile_cur - map.diff(1, 0);
                        w_cur -= 1;
                    }
                    tile += map.diff(0, 1);
                    h = h.wrapping_sub(1);
                    if h == 0 {
                        break;
                    }
                }
            }

            DiagDirection::DIAGDIR_NW => {
                w::hit(w::GENERATION_TEMPLATE_NW);
                tile += map.diff(0, h.wrapping_sub(1).cast_signed());
                loop {
                    let mut tile_cur = tile;

                    let mut h_cur = h;
                    while h_cur != 0 {
                        raise(tile_cur);
                        tile_cur = tile_cur - map.diff(0, 1);
                        h_cur -= 1;
                    }
                    tile += map.diff(1, 0);
                    w = w.wrapping_sub(1);
                    if w == 0 {
                        break;
                    }
                }
            }
            _ => not_reached(),
        }
    }

    /// `CreateDesertOrRainForest`; false when a progress call aborted generation.
    fn create_desert_or_rain_forest(&self, frame: *mut Frame, desert_tropic_line: u32) -> bool {
        let mut view = self.view();
        // `Map::Size() / 4` and each `Map::Iterate()`'s end are read where each loop
        // starts; the neighbours' wraps read the dimensions again after each progress call.
        let (mut map, mut size_y) = (view.dimensions, view.size_y());
        let update_freq = view.types.count() / 4;

        for tile in Map::iterate(view.types.count()) {
            if (tile.base() % update_freq) == 0 {
                if !self.increase_progress(frame, GenWorldProgress::GWP_LANDSCAPE) {
                    return false;
                }
                view = self.view();
                (map, size_y) = (view.dimensions, view.size_y());
            }

            if !view.is_valid_tile(tile) {
                continue;
            }

            let allows_desert = |offset: &crate::map_type::TileIndexDiffC| {
                let t = map.add_tile_index_diff_c_wrap(tile, *offset, size_y);
                t == TileIndex::INVALID
                    || (tile_height_in(&view, t) < desert_tropic_line
                        && !view.is_tile_type(t, TileType::MP_WATER))
            };
            if crate::genland::MAKE_DESERT_OR_RAINFOREST_DATA
                .iter()
                .all(allows_desert)
            {
                (self.s.set_tropic_zone)(
                    tile.base(),
                    TropicZone::TROPICZONE_DESERT.to_underlying(),
                );
                w::hit(w::GENERATION_DESERT);
            }
        }

        for i in 0..TILE_UPDATE_FREQUENCY {
            if (i % 64) == 0 && !self.increase_progress(frame, GenWorldProgress::GWP_LANDSCAPE) {
                return false;
            }

            run_tile_loop(self.a);
        }

        let mut view = self.view();
        (map, size_y) = (view.dimensions, view.size_y());
        for tile in Map::iterate(view.types.count()) {
            if (tile.base() % update_freq) == 0 {
                if !self.increase_progress(frame, GenWorldProgress::GWP_LANDSCAPE) {
                    return false;
                }
                view = self.view();
                (map, size_y) = (view.dimensions, view.size_y());
            }

            if !view.is_valid_tile(tile) {
                continue;
            }

            let allows_rainforest = |offset: &crate::map_type::TileIndexDiffC| {
                let t = map.add_tile_index_diff_c_wrap(tile, *offset, size_y);
                t == TileIndex::INVALID
                    || !view.is_tile_type(t, TileType::MP_CLEAR)
                    || !ClearTile::new(&view, t).is_clear_ground(ClearGround::CLEAR_DESERT)
            };
            if crate::genland::MAKE_DESERT_OR_RAINFOREST_DATA
                .iter()
                .all(allows_rainforest)
            {
                (self.s.set_tropic_zone)(
                    tile.base(),
                    TropicZone::TROPICZONE_RAINFOREST.to_underlying(),
                );
                w::hit(w::GENERATION_RAINFOREST);
            }
        }
        true
    }

    /// `FindSpring`: find the spring of a river. `tile` is the tile to consider for being
    /// the spring. Returns true iff it is suitable as a spring.
    fn find_spring(&self, tile: TileIndex) -> bool {
        let view = self.view();
        let reference_height = match view.tile_flat_height(tile) {
            Some(height) if !view.is_water_tile(tile) => height,
            _ => return false,
        };

        /* In the tropics rivers start in the rainforest. */
        if self.settings().landscape() == LandscapeType::Tropic
            && view.asserted(|m| crate::tile_map::get_tropic_zone(m, tile))
                != TropicZone::TROPICZONE_RAINFOREST
        {
            return false;
        }

        let map = view.dimensions;
        let size_y = view.size_y();
        let tile_add_wrap = |dx: i32, dy: i32| {
            map.tile_add_wrap(tile, dx, dy, size_y, self.settings().freeform_edges())
        };

        /* Are there enough higher tiles to warrant a 'spring'? */
        let mut num: u32 = 0;
        for dx in -1..=1 {
            for dy in -1..=1 {
                let t = tile_add_wrap(dx, dy);
                if t != TileIndex::INVALID && view.tile_max_z(t) > reference_height {
                    num += 1;
                }
            }
        }

        if num < 4 {
            return false;
        }

        /* Are we near the top of a hill? */
        for dx in -16..=16 {
            for dy in -16..=16 {
                let t = tile_add_wrap(dx, dy);
                if t != TileIndex::INVALID && view.tile_max_z(t) > reference_height + 2 {
                    return false;
                }
            }
        }

        true
    }

    /// `IsValidRiverTerminusTile`: is this a valid tile for the water feature at the end
    /// of a river? `height` is the height of the rest of the water feature, which must
    /// match. Returns true iff this is a valid tile to be part of the river terminus.
    fn is_valid_river_terminus_tile(&self, tile: TileIndex, height: u32) -> bool {
        let view = self.view();
        if !view.is_valid_tile(tile)
            || tile_height_in(&view, tile) != height
            || !view.tile_flat(tile)
        {
            return false;
        }
        if self.settings().landscape() == LandscapeType::Tropic
            && view.asserted(|m| crate::tile_map::get_tropic_zone(m, tile))
                == TropicZone::TROPICZONE_DESERT
        {
            return false;
        }

        true
    }

    /// `MakeLake`: make a lake centred on the given tile, of a random diameter.
    /// `lake_centre` is the middle tile of the lake; `height_lake` the height of the lake.
    fn make_lake(&self, lake_centre: TileIndex, height_lake: u32) {
        w::hit(w::GENERATION_LAKE);
        make_river_and_modify_desert_zone_around(self.water_commands(), lake_centre);
        let diameter = self.s.random_range(8) + 3;

        let view = self.view();
        /* Run the loop twice, so artefacts from going circular in one direction get (mostly) hidden. */
        for _loops in 0..2 {
            for tile in crate::spiral::spiral_tile_sequence(&view, lake_centre, diameter) {
                if !self.is_valid_river_terminus_tile(tile, height_lake) {
                    continue;
                }
                for d in
                    DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END)
                {
                    let t = tile + view.dimensions.tile_offs_by_diag_dir(d, native_check);
                    if view.is_water_tile(t) {
                        make_river_and_modify_desert_zone_around(self.water_commands(), tile);
                        break;
                    }
                }
            }
        }
    }

    /// `MakeWetlands`: make wetlands around the given tile. `centre` is the starting tile,
    /// `height` the height of the wetlands and `river_length` the length of the river.
    #[allow(
        unsafe_code,
        reason = "the module's entry contract: `PlaceTree`'s live tables"
    )]
    fn make_wetlands(&self, centre: TileIndex, height: u32, river_length: u32) {
        w::hit(w::GENERATION_WETLAND);
        make_river_and_modify_desert_zone_around(self.water_commands(), centre);

        let diameter = river_length.max(16);

        /* Some wetlands have trees planted among the water tiles. */
        let has_trees = chance16(self.s, 1, 2);

        let view = self.view();
        /* Create the main wetland area. */
        for tile in crate::spiral::spiral_tile_sequence(&view, centre, diameter) {
            if !self.is_valid_river_terminus_tile(tile, height) {
                continue;
            }

            /* Don't make a perfect square, but a circle with a noisy border. */
            let radius = diameter / 2;
            if (view.dimensions.distance_square(tile, centre) > radius * radius)
                && chance16(self.s, 3, 4)
            {
                continue;
            }

            if chance16(self.s, 1, 3) {
                /* This tile is water. */
                make_river_and_modify_desert_zone_around(self.water_commands(), tile);
            } else if view.is_tile_type(tile, TileType::MP_CLEAR) {
                /* This tile is ground, which we always make rough. */
                ClearTile::new(&view, tile).set_clear_ground_density(ClearGround::CLEAR_ROUGH, 3);
                /* Maybe place trees? */
                if has_trees && self.settings().tree_placer() != TreePlacer::TP_NONE {
                    w::hit(w::GENERATION_WETLAND_TREES);
                    let r = self.s.random();
                    // SAFETY: The module's entry contract.
                    let trees = unsafe { crate::trees::Trees::new(self.a.trees, self.a.shared) };
                    crate::trees::place_tree(&trees, &view, tile, r, true);
                }
            }
        }
    }

    /// `TryMakeRiverTerminus`: try to end a river at a tile which is not the sea. `tile`
    /// is the tile to try ending the river at, `begin` the starting tile of the river.
    /// Returns whether we succesfully ended the river on the given tile.
    fn try_make_river_terminus(&self, tile: TileIndex, begin: TileIndex) -> bool {
        let view = self.view();
        if !view.is_valid_tile(tile) {
            return false;
        }

        /* We don't want to end the river at the entry of the valley. */
        if tile == begin {
            return false;
        }

        /* We don't want the river to end in the desert. */
        if self.settings().landscape() == LandscapeType::Tropic
            && view.asserted(|m| crate::tile_map::get_tropic_zone(m, tile))
                == TropicZone::TROPICZONE_DESERT
        {
            return false;
        }

        /* Only end on flat slopes. */
        let Some(height_lake) = view.tile_flat_height(tile) else {
            return false;
        };

        /* Only build at the height of the river. */
        let height_begin = tile_height_in(&view, begin).cast_signed();
        if height_lake != height_begin {
            return false;
        }

        /* Checks successful, time to build.
         * Chance of water feature is split evenly between a lake, a wetland with trees, and a wetland with grass. */
        if chance16(self.s, 1, 3) {
            self.make_lake(tile, height_lake.cast_unsigned());
        } else {
            self.make_wetlands(
                tile,
                height_lake.cast_unsigned(),
                view.dimensions.distance_manhattan(tile, begin),
            );
        }

        /* This is the new end of the river. */
        true
    }

    /// `RiverMakeWider`: widen a river by expanding into adjacent tiles via circular tile
    /// search. `tile` is the tile to try expanding the river into, `origin_tile` the tile
    /// to try surrounding the river around.
    #[allow(
        clippy::too_many_lines,
        reason = "the original's body, with its comments"
    )]
    pub(crate) fn river_make_wider(&self, tile: TileIndex, origin_tile: TileIndex) {
        let view = self.view();
        let map = view.dimensions;
        let both = DoCommandFlags::from_element(DoCommandFlag::Execute).set(DoCommandFlag::Auto);

        /* Don't expand into void tiles. */
        if !view.is_valid_tile(tile) {
            return;
        }

        /* If the tile is already sea or river, don't expand. */
        if view.is_water_tile(tile) {
            return;
        }

        /* If the tile is at height 0 after terraforming but the ocean hasn't flooded yet, don't build river. */
        if view.tile_max_z(tile) == 0 {
            return;
        }

        let mut cur_slope = view.tile_slope(tile);
        let mut desired_slope = view.tile_slope(origin_tile); // Initialize matching the origin tile as a shortcut if no terraforming is needed.

        /* Never flow uphill. */
        if view.tile_max_z(tile) > view.tile_max_z(origin_tile) {
            return;
        }

        /* If the new tile can't hold a river tile, try terraforming. */
        if !view.tile_flat(tile) && !is_inclined_slope(cur_slope) {
            /* Don't try to terraform steep slopes. */
            if is_steep_slope(cur_slope) {
                return;
            }

            let mut flat_river_found = false;
            let mut sloped_river_found = false;

            /* There are two common possibilities:
             * 1. River flat, adjacent tile has one corner lowered.
             * 2. River descending, adjacent tile has either one or three corners raised.
             */

            /* First, determine the desired slope based on adjacent river tiles. This doesn't necessarily match the origin tile for the SpiralTileSequence. */
            for d in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END)
            {
                let other_tile = map.tile_add_by_diag_dir(tile, d, native_check);
                let other_slope = view.tile_slope(other_tile);

                /* Only consider river tiles. */
                if view.is_water_tile(other_tile) && view.is_river(other_tile) {
                    /* If the adjacent river tile flows downhill, we need to check where we are relative to the slope. */
                    if is_inclined_slope(other_slope)
                        && view.tile_max_z(tile) == view.tile_max_z(other_tile)
                    {
                        /* Check for a parallel slope. If we don't find one, we're above or below the slope instead. */
                        if get_inclined_slope_direction(other_slope)
                            == change_diag_dir(d, DiagDirDiff::DIAGDIRDIFF_90RIGHT, native_check)
                            || get_inclined_slope_direction(other_slope)
                                == change_diag_dir(d, DiagDirDiff::DIAGDIRDIFF_90LEFT, native_check)
                        {
                            desired_slope = other_slope;
                            sloped_river_found = true;
                            break;
                        }
                    }
                    /* If we find an adjacent river tile, remember it. We'll terraform to match it later if we don't find a slope. */
                    if view.tile_flat(other_tile) {
                        flat_river_found = true;
                    }
                }
            }
            /* We didn't find either an inclined or flat river, so we're climbing the wrong slope. Bail out. */
            if !sloped_river_found && !flat_river_found {
                return;
            }

            /* We didn't find an inclined river, but there is a flat river. */
            if !sloped_river_found && flat_river_found {
                desired_slope = Slope::SLOPE_FLAT;
            }

            /* Now that we know the desired slope, it's time to terraform! */

            /* If the river is flat and the adjacent tile has one corner lowered, we want to raise it. */
            if desired_slope == Slope::SLOPE_FLAT && is_slope_with_three_corners_raised(cur_slope) {
                /* Make sure we're not affecting an existing river slope tile. */
                for d in
                    DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END)
                {
                    let other_tile = map.tile_add_by_diag_dir(tile, d, native_check);
                    if is_inclined_slope(view.tile_slope(other_tile))
                        && view.is_water_tile(other_tile)
                    {
                        return;
                    }
                }
                w::hit(w::GENERATION_WIDEN_TERRAFORM);
                self.terraform_land(both, tile, complement_slope(cur_slope, native_check), true);

            /* If the river is descending and the adjacent tile has either one or three corners raised, we want to make it match the slope. */
            } else if is_inclined_slope(desired_slope) {
                /* Don't break existing flat river tiles by terraforming under them. */
                let river_direction =
                    reverse_diag_dir(get_inclined_slope_direction(desired_slope), native_check);

                for d in
                    DiagDirDiff::range(DiagDirDiff::DIAGDIRDIFF_BEGIN, DiagDirDiff::DIAGDIRDIFF_END)
                {
                    /* We don't care about downstream or upstream tiles, just the riverbanks. */
                    if d == DiagDirDiff::DIAGDIRDIFF_SAME || d == DiagDirDiff::DIAGDIRDIFF_REVERSE {
                        continue;
                    }

                    let other_tile = map.tile_add_by_diag_dir(
                        tile,
                        change_diag_dir(river_direction, d, native_check),
                        native_check,
                    );
                    if view.is_water_tile(other_tile)
                        && view.is_river(other_tile)
                        && view.tile_flat(other_tile)
                    {
                        return;
                    }
                }

                /* Get the corners which are different between the current and desired slope. */
                let mut to_change = cur_slope ^ desired_slope;

                /* Lower unwanted corners first. If only one corner is raised, no corners need lowering. */
                if !is_slope_with_one_corner_raised(cur_slope) {
                    to_change &= complement_slope(desired_slope, native_check);
                    self.terraform_land(both, tile, to_change, false);
                }

                /* Now check the match and raise any corners needed. */
                cur_slope = view.tile_slope(tile);
                if cur_slope != desired_slope && is_slope_with_one_corner_raised(cur_slope) {
                    to_change = cur_slope ^ desired_slope;
                    self.terraform_land(both, tile, to_change, true);
                }
            }
            /* Update cur_slope after possibly terraforming. */
            cur_slope = view.tile_slope(tile);
        }

        /* Sloped rivers need water both upstream and downstream. */
        if is_inclined_slope(cur_slope) {
            w::hit(w::GENERATION_WIDEN_SLOPE);
            let slope_direction = get_inclined_slope_direction(cur_slope);

            let upstream_tile = map.tile_add_by_diag_dir(tile, slope_direction, native_check);
            let downstream_tile = map.tile_add_by_diag_dir(
                tile,
                reverse_diag_dir(slope_direction, native_check),
                native_check,
            );

            /* Don't look outside the map. */
            if !view.is_valid_tile(upstream_tile) || !view.is_valid_tile(downstream_tile) {
                return;
            }

            /* Downstream might be new ocean created by our terraforming, and it hasn't flooded yet. */
            let downstream_is_ocean = view.tile_z(downstream_tile) == 0
                && (view.tile_slope(downstream_tile) == Slope::SLOPE_FLAT
                    || is_slope_with_one_corner_raised(view.tile_slope(downstream_tile)));

            /* If downstream is dry, flat, and not ocean, try making it a river tile. */
            if !view.is_water_tile(downstream_tile) && !downstream_is_ocean {
                /* If the tile upstream isn't flat, don't bother. */
                if view.tile_slope(downstream_tile) != Slope::SLOPE_FLAT {
                    return;
                }

                make_river_and_modify_desert_zone_around(self.water_commands(), downstream_tile);
            }

            /* If upstream is dry and flat, try making it a river tile. */
            if !view.is_water_tile(upstream_tile) {
                /* If the tile upstream isn't flat, don't bother. */
                if view.tile_slope(upstream_tile) != Slope::SLOPE_FLAT {
                    return;
                }

                make_river_and_modify_desert_zone_around(self.water_commands(), upstream_tile);
            }
        }

        /* If the tile slope matches the desired slope, add a river tile. */
        if cur_slope == desired_slope {
            w::hit(w::GENERATION_WIDEN);
            make_river_and_modify_desert_zone_around(self.water_commands(), tile);
        }
    }
}

/// `RiverFlowsDown`: check whether a river at `begin` could (logically) flow down to
/// `end`. Returns true iff the water can be flowing down.
pub(crate) fn river_flows_down(
    view: &crate::map_func::World<'_>,
    begin: TileIndex,
    end: TileIndex,
) -> bool {
    assert_with(|| view.dimensions.distance_manhattan(begin, end) == 1);

    let (slope_end, height_end) = view.tile_slope_z(end);

    /* Slope either is inclined or flat; rivers don't support other slopes. */
    if slope_end != Slope::SLOPE_FLAT && !is_inclined_slope(slope_end) {
        return false;
    }

    let (slope_begin, height_begin) = view.tile_slope_z(begin);

    /* It can't flow uphill. */
    if height_end > height_begin {
        return false;
    }

    /* Slope continues, then it must be lower... */
    if slope_end == slope_begin && height_end < height_begin {
        return true;
    }

    /* ... or either end must be flat. */
    slope_end == Slope::SLOPE_FLAT || slope_begin == Slope::SLOPE_FLAT
}

/// `CountConnectedSeaTiles`: find the size of a patch of connected sea tiles. `tile` is
/// the starting tile to search, `sea` the set of sea tiles found and `limit` how many
/// tiles to find before cutting the search short. Returns true iff we found a map edge and
/// broke out early, otherwise false (use the sea parameter as the output count/tile set).
fn count_connected_sea_tiles(
    view: &crate::map_func::World<'_>,
    tile: TileIndex,
    sea: &mut SeaSet,
    limit: u32,
) -> bool {
    /* This tile might not be sea. */
    if !view.is_water_tile(tile)
        || view.get_water_class(tile) != WaterClass::Sea
        || !view.tile_flat(tile)
    {
        return false;
    }

    /* If we've found an edge tile, we are "connected to the sea outside the map." */
    if view.dimensions.distance_from_edge(tile, view.size_y()) <= 1 {
        w::hit(w::GENERATION_SEA_EDGE);
        return true;
    }

    /* We have now evaluated this tile and don't want to check it again. */
    sea.insert(tile);

    /* We might want to cut our search short if the size of the sea is "big enough".
     * Count this tile but don't check its neighbors. */
    if sea.size() > limit as usize {
        w::hit(w::GENERATION_SEA_CUTOFF);
        return false;
    }

    /* Count adjacent tiles using recusion. */
    for d in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
        let t = tile + view.dimensions.tile_offs_by_diag_dir(d, native_check);
        if view.is_valid_tile(t)
            && !sea.contains(t)
            && count_connected_sea_tiles(view, t, sea, limit)
        {
            return true;
        }
    }

    false
}

impl World<'_> {
    /// `FlowRiver`: try to flow the river down from a given begin. `spring` is the
    /// springing point of the river, `begin` the begin point we are looking from, somewhere
    /// down hill from the spring, and `min_river_length` the minimum length for the river.
    /// Returns, first, true iff a river could/has been built, otherwise false; second,
    /// whether the river ends at sea.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`static_cast<uint>` of the threshold's double and `static_cast<uint32_t>(queue.size())`"
    )]
    fn flow_river(
        &self,
        spring: TileIndex,
        begin: TileIndex,
        min_river_length: u32,
    ) -> (bool, bool) {
        let view = self.view();
        let map = view.dimensions;
        if view.is_water_tile(begin) {
            return (
                map.distance_manhattan(spring, begin) > min_river_length,
                view.tile_z(begin) == 0,
            );
        }

        let height_begin = tile_height_in(&view, begin).cast_signed();

        let mut marks: NodeSet<TileIndex> = NodeSet::default();
        marks.insert(begin);

        let mut queue: Vec<TileIndex> = vec![begin];

        /* Breadth first search for the closest tile we can flow down to.
         * We keep the queue to find the Nth tile for lake guessing. The tiles
         * in the queue are neatly ordered by insertion.
         */
        let mut found = false;
        let mut end = begin;
        let mut i = 0;
        while i != queue.len() {
            end = queue[i];

            match view.tile_flat_height(end) {
                Some(height_end)
                    if height_end < height_begin
                        || (height_end == height_begin && view.is_water_tile(end)) =>
                {
                    if view.is_water_tile(end) && view.get_water_class(end) == WaterClass::Sea {
                        /* If we've found the sea, make sure it's large enough. Scale by the map size but set a cap to avoid performance issues on large maps. */
                        const MAX_SEA_SIZE_THRESHOLD: u32 = 1024;
                        let sea_size_threshold =
                            ((2.0 * f64::from(map.size_x() * view.size_y()).sqrt()) as u32)
                                .min(MAX_SEA_SIZE_THRESHOLD);
                        let mut sea = SeaSet::new();
                        /* Count the connected tiles, if the sea is large we can end the river here. */
                        let found_edge =
                            count_connected_sea_tiles(&view, end, &mut sea, sea_size_threshold);
                        if found_edge || sea.size() > sea_size_threshold as usize {
                            found = true;
                            break;
                        }
                        /* Sea is too small, flatten it so the river keeps looking or forms a lake / wetland. */
                        w::hit(w::GENERATION_SEA_FLATTEN);
                        let execute = DoCommandFlags::from_element(DoCommandFlag::Execute);
                        for sea_tile in sea.iter() {
                            self.terraform_land(execute, sea_tile, Slope::SLOPE_ELEVATED, false);
                            let slope = complement_slope(view.tile_slope(sea_tile), native_check);
                            self.terraform_land(execute, sea_tile, slope, true);
                        }
                    } else {
                        /* We've found a river. */
                        found = true;
                        break;
                    }
                }
                _ => {}
            }

            for d in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END)
            {
                let t = end + map.tile_offs_by_diag_dir(d, native_check);
                if view.is_valid_tile(t) && !marks.contains(&t) && river_flows_down(&view, end, t) {
                    marks.insert(t);
                    queue.push(t);
                }
            }
            i += 1;
        }

        let mut main_river = false;
        if found {
            w::hit(w::GENERATION_FLOW_RECURSE);
            /* Flow further down hill. */
            (found, main_river) = self.flow_river(spring, end, min_river_length);
        } else if queue.len() > 32 {
            /* Maybe we can make a lake. Find the Nth of the considered tiles. */
            let lake_centre = queue[self.s.random_range(queue.len() as u32) as usize];
            if map.distance_manhattan(spring, lake_centre) > min_river_length
                && self.try_make_river_terminus(lake_centre, begin)
            {
                /* If successful, this becomes the new end of the river. */
                end = lake_centre;
                found = true;
            }
        }

        if found {
            crate::yapf_river_builder::yapf_build_river(self, begin, end, spring, main_river);
        }
        (found, main_river)
    }

    /// `CreateRivers`: actually (try to) create some rivers. False when a progress call
    /// aborted generation.
    fn create_rivers(&self, frame: *mut Frame) -> bool {
        let amount = i32::from(self.settings().amount_of_rivers());
        if amount == 0 {
            return true;
        }

        let view = self.view();
        let map = view.dimensions;
        let size_y = view.size_y();
        let mut wells = map.scale_by_size(
            size_y,
            4_u32.wrapping_shl(u32::from(self.settings().amount_of_rivers())),
        );
        let num_short_rivers = wells.wrapping_sub(1_u32.max(wells / 10));
        // Include the tile loop calls below.
        if !self.set_progress(
            frame,
            GenWorldProgress::GWP_RIVER,
            wells + TILE_UPDATE_FREQUENCY / 64,
        ) {
            return false;
        }

        /* Try to create long rivers. */
        while wells > num_short_rivers {
            w::hit(w::GENERATION_LONG_ATTEMPT);
            if !self.increase_progress(frame, GenWorldProgress::GWP_RIVER) {
                return false;
            }
            let view = self.view();
            let (map, size_y) = (view.dimensions, view.size_y());
            let mut done = false;
            for _tries in 0..512 {
                let random_tile = map.random_tile_seed(size_y, self.s.random());
                for t in crate::spiral::spiral_tile_sequence(&view, random_tile, 8) {
                    if self.find_spring(t) {
                        w::hit(w::GENERATION_SPRING);
                        done = self
                            .flow_river(t, t, u32::from(self.settings().min_river_length()) * 4)
                            .0;
                        break;
                    }
                }
                if done {
                    break;
                }
            }
            wells -= 1;
        }

        /* Try to create short rivers. */
        while wells != 0 {
            w::hit(w::GENERATION_SHORT_ATTEMPT);
            if !self.increase_progress(frame, GenWorldProgress::GWP_RIVER) {
                return false;
            }
            let view = self.view();
            let (map, size_y) = (view.dimensions, view.size_y());
            let mut done = false;
            for _tries in 0..128 {
                let random_tile = map.random_tile_seed(size_y, self.s.random());
                for t in crate::spiral::spiral_tile_sequence(&view, random_tile, 8) {
                    if self.find_spring(t) {
                        w::hit(w::GENERATION_SPRING);
                        done = self
                            .flow_river(t, t, u32::from(self.settings().min_river_length()))
                            .0;
                        break;
                    }
                }
                if done {
                    break;
                }
            }
            wells -= 1;
        }

        /* Widening rivers may have left some tiles requiring to be watered. */
        self.convert_ground_tiles_into_water_tiles();

        /* Run tile loop to update the ground density. */
        for i in 0..TILE_UPDATE_FREQUENCY {
            if i % 64 == 0 && !self.increase_progress(frame, GenWorldProgress::GWP_RIVER) {
                return false;
            }
            run_tile_loop(self.a);
        }
        true
    }

    /// `CalculateCoverageLine`: calculate what height would be needed to cover N% of the
    /// landmass.
    ///
    /// The function allows both snow and desert/tropic line to be calculated. It
    /// tries to find the closest height which covers N% of the landmass; it can
    /// be below or above it.
    ///
    /// Tropic has a mechanism where water and tropic tiles in mountains grow
    /// inside the desert. To better approximate the requested coverage, this is
    /// taken into account via an edge histogram, which tells how many neighbouring
    /// tiles are lower than the tiles of that height. The multiplier indicates how
    /// severe this has to be taken into account.
    ///
    /// `coverage` is a value between 0 and 100 indicating a percentage of landmass that
    /// should be covered; `edge_multiplier` how much effect neighbouring tiles that are of
    /// a lower height level have on the score. Returns the estimated best height to use to
    /// cover N% of the landmass.
    fn calculate_coverage_line(&self, coverage: u32, edge_multiplier: u32) -> u32 {
        if edge_multiplier != 0 {
            w::hit(w::GENERATION_COVERAGE_EDGE);
        }
        /* Histogram of how many tiles per height level exist. */
        let mut histogram = [0_i32; MAX_TILE_HEIGHT as usize + 1];
        /* Histogram of how many neighbour tiles are lower than the tiles of the height level. */
        let mut edge_histogram = [0_i32; MAX_TILE_HEIGHT as usize + 1];

        let view = self.view();
        let map = view.dimensions;
        let size_y = view.size_y();
        /* Build a histogram of the map height. */
        for tile in Map::iterate(view.types.count()) {
            let h = tile_height_in(&view, tile);
            histogram[h as usize] += 1;

            if edge_multiplier != 0 {
                /* Check if any of our neighbours is below us. */
                for dir in
                    DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END)
                {
                    let neighbour_tile = map.add_tile_index_diff_c_wrap(
                        tile,
                        tile_index_diff_c_by_diag_dir(dir, native_check),
                        size_y,
                    );
                    if view.is_valid_tile(neighbour_tile)
                        && tile_height_in(&view, neighbour_tile) < h
                    {
                        edge_histogram[h as usize] += 1;
                    }
                }
            }
        }

        /* The amount of land we have is the map size minus the first (sea) layer. */
        let land_tiles = (view.types.count()).wrapping_sub(histogram[0].cast_unsigned());
        let mut best_score = land_tiles.cast_signed();

        /* Our goal is the coverage amount of the land-mass. */
        let goal_tiles = (land_tiles.wrapping_mul(coverage) / 100).cast_signed();

        /* We scan from top to bottom. */
        let mut h = MAX_TILE_HEIGHT;
        let mut best_h = h;

        let mut current_tiles: i32 = 0;
        while h > 0 {
            current_tiles += histogram[h as usize];
            let mut current_score = goal_tiles - current_tiles;

            /* Tropic grows from water and mountains into the desert. This is a
             * great visual, but it also means we* need to take into account how
             * much less desert tiles are being created if we are on this
             * height-level. We estimate this based on how many neighbouring
             * tiles are below us for a given length, assuming that is where
             * tropic is growing from.
             */
            // Each `int -= int * uint` is unsigned arithmetic converted back to int.
            if edge_multiplier != 0 && h > 1 {
                /* From water tropic tiles grow for a few tiles land inward. */
                current_score = current_score
                    .cast_unsigned()
                    .wrapping_sub(
                        edge_histogram[1]
                            .cast_unsigned()
                            .wrapping_mul(edge_multiplier),
                    )
                    .cast_signed();
                /* Tropic tiles grow into the desert for a few tiles. */
                current_score = current_score
                    .cast_unsigned()
                    .wrapping_sub(
                        edge_histogram[h as usize]
                            .cast_unsigned()
                            .wrapping_mul(edge_multiplier),
                    )
                    .cast_signed();
            }

            if current_score.wrapping_abs() < best_score.wrapping_abs() {
                best_score = current_score;
                best_h = h;
            }

            /* Always scan all height-levels, as h == 1 might give a better
             * score than any before. This is true for example with 0% desert
             * coverage. */
            h -= 1;
        }

        best_h
    }

    /// `CalculateSnowLine`: calculate the line from which snow begins.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the uint8_t setting takes the uint's low byte"
    )]
    fn calculate_snow_line(&self) {
        /* We do not have snow sprites on coastal tiles, so never allow "1" as height. */
        self.settings().set_snow_line_height(
            self.calculate_coverage_line(u32::from(self.settings().snow_coverage()), 0)
                .max(2) as u8,
        );
    }

    /// `CalculateDesertLine`: calculate the line (in height) between desert and tropic.
    /// Returns the height of the line between desert and tropic.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the uint8_t result takes the uint's low byte"
    )]
    fn calculate_desert_line(&self) -> u8 {
        /* CalculateCoverageLine() runs from top to bottom, so we need to invert the coverage. */
        self.calculate_coverage_line(
            (100 - i32::from(self.settings().desert_coverage())).cast_unsigned(),
            4,
        ) as u8
    }

    /// `GenerateLandscape`; false when loading the heightmap failed or a progress call
    /// aborted generation.
    #[allow(
        unsafe_code,
        reason = "the module's entry contract: the live `_file_to_saveload` field"
    )]
    #[allow(
        clippy::too_many_lines,
        reason = "the original's body, with its comments"
    )]
    fn generate_landscape(&self, frame: *mut Frame, input: &Input, mode: GenWorldMode) -> bool {
        /* Number of steps of landscape generation */
        /// Loading a heightmap
        const GLS_HEIGHTMAP: u32 = 3;
        /// Terragenesis generator
        const GLS_TERRAGENESIS: u32 = 4;
        /// Original generator
        const GLS_ORIGINAL: u32 = 2;
        /// Extra steps needed for tropic landscape
        const GLS_TROPIC: u32 = 12;
        /// Extra steps for other landscapes
        const GLS_OTHER: u32 = 0;
        let steps = if self.settings().landscape() == LandscapeType::Tropic {
            GLS_TROPIC
        } else {
            GLS_OTHER
        };

        if mode == GenWorldMode::GWM_HEIGHTMAP {
            if !self.set_progress(
                frame,
                GenWorldProgress::GWP_LANDSCAPE,
                steps + GLS_HEIGHTMAP,
            ) {
                return false;
            }
            // `LoadHeightmap`'s first argument, read after the progress call returns.
            // SAFETY: The module's entry contract.
            let dft = unsafe { self.a.file_to_saveload_detailed.read() };
            if !self.load_heightmap(input, dft) {
                return false;
            }
            if !self.increase_progress(frame, GenWorldProgress::GWP_LANDSCAPE) {
                return false;
            }
        } else if self.settings().land_generator() == LandscapeGenerator::LG_TERRAGENESIS {
            w::hit(w::GENERATION_TGP);
            if !self.set_progress(
                frame,
                GenWorldProgress::GWP_LANDSCAPE,
                steps + GLS_TERRAGENESIS,
            ) {
                return false;
            }
            if !crate::tgp::generate_terrain_perlin(self, frame) {
                return false;
            }
        } else {
            w::hit(w::GENERATION_ORIGINAL);
            if !self.set_progress(frame, GenWorldProgress::GWP_LANDSCAPE, steps + GLS_ORIGINAL) {
                return false;
            }
            if self.settings().freeform_edges() {
                self.void_top_edges();
            }
            let view = self.view();
            let map = view.dimensions;
            let size_y = view.size_y();
            let gb = crate::bitmath_func::gb;
            match self.settings().landscape() {
                LandscapeType::Arctic => {
                    let r = self.s.random();

                    for _ in 0..map.scale_by_size(size_y, gb(r, 0, 7) + 950) {
                        self.generate_terrain(2, 0);
                    }

                    let flag = gb(r, 7, 2) | 4;
                    for _ in 0..map.scale_by_size(size_y, gb(r, 9, 7) + 450) {
                        self.generate_terrain(4, flag);
                    }
                }

                LandscapeType::Tropic => {
                    let r = self.s.random();

                    for _ in 0..map.scale_by_size(size_y, gb(r, 0, 7) + 170) {
                        self.generate_terrain(0, 0);
                    }

                    let mut flag = gb(r, 7, 2) | 4;
                    for _ in 0..map.scale_by_size(size_y, gb(r, 9, 8) + 1700) {
                        self.generate_terrain(0, flag);
                    }

                    flag ^= 2;

                    for _ in 0..map.scale_by_size(size_y, gb(r, 17, 7) + 410) {
                        self.generate_terrain(3, flag);
                    }
                }

                _ => {
                    let r = self.s.random();

                    assert_with(|| {
                        u32::from(self.settings().quantity_sea_lakes())
                            != CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY
                    });
                    // `(3 - quantity_sea_lakes) * 256` is int arithmetic, added to the uint.
                    let i = map.scale_by_size(
                        size_y,
                        gb(r, 0, 7)
                            .wrapping_add(
                                ((3 - i32::from(self.settings().quantity_sea_lakes())) * 256)
                                    .cast_unsigned(),
                            )
                            .wrapping_add(100),
                    );
                    for _ in 0..i {
                        /* Make sure we do not overflow. */
                        self.generate_terrain(
                            crate::math::clamp(
                                i32::from(self.settings().terrain_type()),
                                0,
                                3,
                                native_check,
                            ),
                            0,
                        );
                    }
                }
            }
        }

        /* Do not call IncreaseGeneratingWorldProgress() before FixSlopes(),
         * it allows screen redraw. Drawing of broken slopes crashes the game */
        self.fix_slopes();
        self.mark_whole_screen_dirty();
        if !self.increase_progress(frame, GenWorldProgress::GWP_LANDSCAPE) {
            return false;
        }

        self.convert_ground_tiles_into_water_tiles();
        self.mark_whole_screen_dirty();
        if !self.increase_progress(frame, GenWorldProgress::GWP_LANDSCAPE) {
            return false;
        }

        match self.settings().landscape() {
            LandscapeType::Arctic => {
                w::hit(w::GENERATION_SNOW);
                self.calculate_snow_line();
            }

            LandscapeType::Tropic => {
                let desert_tropic_line = u32::from(self.calculate_desert_line());
                if !self.create_desert_or_rain_forest(frame, desert_tropic_line) {
                    return false;
                }
            }

            _ => {}
        }

        self.create_rivers(frame)
    }
}

// heightmap.cpp

impl World<'_> {
    /// `GreyscaleToMapHeights`: converts a given greyscale map to something that fits in
    /// OTTD map system and create a map of that data. `img_width` is the with of the image
    /// in pixels/tiles, `img_height` the height of the image in pixels/tiles and `map` the
    /// input map.
    #[allow(
        clippy::too_many_lines,
        reason = "the original's body, with its comments"
    )]
    fn greyscale_to_map_heights(&self, img_width: u32, img_height: u32, map: &[u8]) {
        /* Defines the detail of the aspect ratio (to avoid doubles) */
        const NUM_DIV: u32 = 16384;
        /* Ensure multiplication with num_div does not cause overflows. */
        const _: () = assert!(NUM_DIV <= u32::MAX / MAX_HEIGHTMAP_SIDE_LENGTH_IN_PIXELS);

        let mut row_pad: u32 = 0;
        let mut col_pad: u32 = 0;
        let img_scale;

        let view = self.view();
        let dimensions = view.dimensions;
        let size_y = view.size_y();
        let settings = self.settings();
        let freeform = || settings.freeform_edges();

        /* Get map size and calculate scale and padding values */
        let (width, height) = match settings.heightmap_rotation() {
            HeightmapRotation::HM_COUNTER_CLOCKWISE => (dimensions.size_x(), size_y),
            HeightmapRotation::HM_CLOCKWISE => (size_y, dimensions.size_x()),
            _ => not_reached(),
        };

        if (img_width * NUM_DIV) / img_height > ((width * NUM_DIV) / height) {
            /* Image is wider than map - center vertically */
            img_scale = (width * NUM_DIV) / img_width;
            row_pad = (1 + height).wrapping_sub((img_height * img_scale) / NUM_DIV) / 2;
        } else {
            /* Image is taller than map - center horizontally */
            img_scale = (height * NUM_DIV) / img_height;
            col_pad = (1 + width).wrapping_sub((img_width * img_scale) / NUM_DIV) / 2;
        }

        if freeform() {
            self.void_top_edges();
        }

        /* Form the landscape */
        for row in 0..height {
            for col in 0..width {
                let tile = match settings.heightmap_rotation() {
                    HeightmapRotation::HM_COUNTER_CLOCKWISE => dimensions.tile_xy(col, row),
                    HeightmapRotation::HM_CLOCKWISE => dimensions.tile_xy(row, col),
                    _ => not_reached(),
                };

                /* Check if current tile is within the 1-pixel map edge or padding regions */
                if (!freeform() && dimensions.distance_from_edge(tile, size_y) <= 1)
                    || (row < row_pad)
                    || (row
                        >= height
                            .wrapping_sub(row_pad)
                            .wrapping_sub(u32::from(!freeform())))
                    || (col < col_pad)
                    || (col
                        >= width
                            .wrapping_sub(col_pad)
                            .wrapping_sub(u32::from(!freeform())))
                {
                    set_tile_height(&view, tile, 0);
                } else {
                    /* Use nearest neighbour resizing to scale map data.
                     *  We rotate the map 45 degrees (counter)clockwise */
                    let img_row = ((row - row_pad) * NUM_DIV) / img_scale;
                    let img_col = match settings.heightmap_rotation() {
                        HeightmapRotation::HM_COUNTER_CLOCKWISE => {
                            ((width - 1 - col - col_pad) * NUM_DIV) / img_scale
                        }
                        HeightmapRotation::HM_CLOCKWISE => ((col - col_pad) * NUM_DIV) / img_scale,
                        _ => not_reached(),
                    };

                    assert_with(|| img_row < img_height);
                    assert_with(|| img_col < img_width);

                    let mut heightmap_height =
                        u32::from(map[(img_row * img_width + img_col) as usize]);

                    if heightmap_height > 0 {
                        /* 0 is sea level.
                         * Other grey scales are scaled evenly to the available height levels > 0.
                         * (The coastline is independent from the number of height levels) */
                        heightmap_height = 1
                            + (heightmap_height - 1) * u32::from(settings.heightmap_height()) / 255;
                    }

                    set_tile_height(&view, tile, heightmap_height);
                }
                /* Only clear the tiles within the map area. */
                if is_inner_tile(&view, tile, freeform) {
                    self.make_clear(tile, ClearGround::CLEAR_GRASS, 3);
                }
            }
        }
    }

    /// `FixSlopes`: this function takes care of the fact that land in `OpenTTD` can never
    /// differ more than 1 in height.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "`uint8_t current_height` takes `TileHeight`'s low byte"
    )]
    fn fix_slopes(&self) {
        w::hit(w::GENERATION_FIX_SLOPES);
        let view = self.view();
        let map = view.dimensions;
        let max_height: u8 = self.settings().map_height_limit();

        /* Adjust height difference to maximum one horizontal/vertical change. */
        let width = map.size_x();
        let height = view.size_y();

        let tile_xy = |col: i32, row: i32| map.tile_xy(col.cast_unsigned(), row.cast_unsigned());
        // The tail both nests share, from `TileIndex tile = TileXY(col, row)` on.
        let fix = |col: i32, row: i32, current_height: u8| {
            /* Does the height differ more than one? */
            let tile = tile_xy(col, row);
            if tile_height_in(&view, tile) >= u32::from(current_height) + 2 {
                /* Then change the height to be no more than one */
                set_tile_height(&view, tile, u32::from(current_height) + 1);
                /* Height was changed so now there's a chance, more likely at higher altitude, of the
                 * tile turning into rock. */
                if is_inner_tile(&view, tile, || self.settings().freeform_edges())
                    && self.s.random_range(u32::from(max_height)) <= u32::from(current_height)
                {
                    self.make_clear(tile, ClearGround::CLEAR_ROCKS, 3);
                }
            }
        };

        /* Top and left edge */
        let mut row: i32 = 0;
        while row.cast_unsigned() < height {
            let mut col: i32 = 0;
            while col.cast_unsigned() < width {
                let mut current_height = MAX_TILE_HEIGHT as u8;
                if col != 0 {
                    /* Find lowest tile; either the top or left one */
                    current_height = tile_height_in(&view, tile_xy(col - 1, row)) as u8; // top edge
                }
                if row != 0
                    && tile_height_in(&view, tile_xy(col, row - 1)) < u32::from(current_height)
                {
                    current_height = tile_height_in(&view, tile_xy(col, row - 1)) as u8; // left edge
                }

                fix(col, row, current_height);
                col += 1;
            }
            row += 1;
        }

        /* Bottom and right edge */
        let mut row = (height - 1).cast_signed();
        while row >= 0 {
            let mut col = (width - 1).cast_signed();
            while col >= 0 {
                let mut current_height = MAX_TILE_HEIGHT as u8;
                if col.cast_unsigned() != width - 1 {
                    /* Find lowest tile; either the bottom and right one */
                    current_height = tile_height_in(&view, tile_xy(col + 1, row)) as u8; // bottom edge
                }

                if row.cast_unsigned() != height - 1
                    && tile_height_in(&view, tile_xy(col, row + 1)) < u32::from(current_height)
                {
                    current_height = tile_height_in(&view, tile_xy(col, row + 1)) as u8; // right edge
                }

                fix(col, row, current_height);
                col -= 1;
            }
            row -= 1;
        }
    }

    /// `LoadHeightmap`: load a heightmap from file and change the map in its current
    /// dimensions to a landscape representing the heightmap. It converts pixels to height.
    /// The brighter, the higher. `dft` is the type of image file; `input` reads the file
    /// of the heightmap to be imported.
    fn load_heightmap(&self, input: &Input, dft: DetailedFileType) -> bool {
        let Some(image) = crate::heightmap::read_height_map(input, dft, true) else {
            w::hit(w::GENERATION_LOAD_FAILURE);
            return false;
        };
        w::hit(w::GENERATION_HEIGHTMAP);
        w::hit(
            if self.settings().heightmap_rotation() == HeightmapRotation::HM_COUNTER_CLOCKWISE {
                w::GENERATION_HEIGHTMAP_CCW
            } else {
                w::GENERATION_HEIGHTMAP_CW
            },
        );

        self.greyscale_to_map_heights(image.width, image.height, &image.map);

        self.fix_slopes();

        /* If all map borders are water, we will draw infinite water. */
        self.settings()
            .set_freeform_edges(!crate::landscape::is_map_surrounded_by_water(&self.view()));

        self.mark_whole_screen_dirty();

        true
    }

    /// `FlatEmptyWorld`: make an empty world where all tiles are of height `tile_height`.
    fn flat_empty_world(&self, tile_height: u8) {
        w::hit(w::GENERATION_FLAT);
        let edge_distance: u32 = if self.settings().freeform_edges() {
            0
        } else {
            2
        };
        let view = self.view();
        let map = view.dimensions;
        for row in edge_distance..view.size_y() - edge_distance {
            for col in edge_distance..map.size_x() - edge_distance {
                set_tile_height(&view, map.tile_xy(col, row), u32::from(tile_height));
            }
        }

        self.fix_slopes();
        self.mark_whole_screen_dirty();
    }
}

// water_cmd.cpp

impl World<'_> {
    /// `ConvertGroundTilesIntoWaterTiles`.
    #[allow(
        unsafe_code,
        reason = "the module's entry contract: the call's live tables"
    )]
    pub(crate) fn convert_ground_tiles_into_water_tiles(&self) {
        w::hit(w::GENERATION_WATERING);
        // SAFETY: The module's entry contract.
        let water = unsafe { &*self.a.water };
        let view = self.view();
        let map = view.dimensions;
        for tile in Map::iterate(view.types.count()) {
            let (slope, z) = view.tile_slope_z(tile);
            if view.is_tile_type(tile, TileType::MP_CLEAR) && z == 0 {
                /* Make both water for tiles at level 0
                 * and make shore, as that looks much better
                 * during the generation. */
                match slope {
                    Slope::SLOPE_FLAT => {
                        (water.make_sea)(tile.base());
                    }

                    Slope::SLOPE_N | Slope::SLOPE_E | Slope::SLOPE_S | Slope::SLOPE_W => {
                        (self.s.make_shore)(tile.base());
                    }

                    _ => {
                        // `_flood_from_dirs[slope & ~SLOPE_STEEP]`, in direction order.
                        let dirs = crate::water::FLOOD_FROM_DIRS
                            [usize::from((slope & !Slope::SLOPE_STEEP).to_underlying())];
                        for dir in dirs.iter() {
                            let dest = map.tile_add_by_dir(tile, dir, native_check);
                            let slope_dest = view.tile_slope(dest) & !Slope::SLOPE_STEEP;
                            if slope_dest == Slope::SLOPE_FLAT
                                || is_slope_with_one_corner_raised(slope_dest)
                                || view.is_tile_type(dest, TileType::MP_VOID)
                            {
                                (self.s.make_shore)(tile.base());
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
}

/// `std::unordered_set<TileIndex>`, the original's sea set, in libstdc++'s iteration
/// order: `CountConnectedSeaTiles` inserts and looks up, and `FlowRiver` terraforms its
/// tiles twice each in that order. The Rust build follows libstdc++'s order on every
/// platform (ADR 0055).
///
/// A node is a tile whose `std::hash` is the tile's index. A rehash may grow the bucket
/// count past what an iterated set can reach: a search that passes its limit goes on
/// inserting during its unwind, at most three tiles for each of the 1,025 calls on the
/// stack, so under 4,101 tiles and 5,087 buckets; the policy has no list that ends there.
///
/// An empty set allocates nothing, as the original's does: its one bucket
/// (`_M_single_bucket`) is implicit until the first insert rehashes.
struct SeaSet {
    /// The nodes, in insertion order.
    nodes: Vec<SeaNode>,
    /// `_M_before_begin._M_nxt`: the first node, or `NONE`.
    before_begin: usize,
    /// `_M_buckets`: each the node before the bucket's first (`BEFORE_BEGIN` for
    /// `_M_before_begin`), or `NONE`; empty for `_M_single_bucket`.
    buckets: Vec<usize>,
    /// `_Prime_rehash_policy::_M_next_resize`.
    next_resize: usize,
}
/// A node of the sea set's list.
struct SeaNode {
    tile: TileIndex,
    /// `_M_nxt`.
    next: usize,
}
/// `&_M_before_begin` in a bucket.
const BEFORE_BEGIN: usize = usize::MAX - 1;
/// A null node.
const NONE: usize = usize::MAX;
impl SeaSet {
    /// An empty set: `_M_single_bucket`, and no resize threshold.
    fn new() -> Self {
        Self {
            nodes: Vec::new(),
            before_begin: NONE,
            buckets: Vec::new(),
            next_resize: 0,
        }
    }
    /// `size()`.
    fn size(&self) -> usize {
        self.nodes.len()
    }
    /// `_M_bucket_count`.
    fn bucket_count(&self) -> usize {
        self.buckets.len().max(1)
    }
    /// `_M_buckets[bkt]`.
    fn bucket(&self, bkt: usize) -> usize {
        self.buckets.get(bkt).copied().unwrap_or(NONE)
    }
    /// `p->_M_nxt`.
    fn next(&self, p: usize) -> usize {
        if p == BEFORE_BEGIN {
            self.before_begin
        } else {
            self.nodes[p].next
        }
    }
    /// `p->_M_nxt = next`.
    fn set_next(&mut self, p: usize, next: usize) {
        if p == BEFORE_BEGIN {
            self.before_begin = next;
        } else {
            self.nodes[p].next = next;
        }
    }
    /// `_M_bucket_index`: the identity hash modulo the bucket count.
    fn bucket_index(&self, tile: TileIndex) -> usize {
        tile.base() as usize % self.bucket_count()
    }
    /// `contains(tile)`: `_M_find_before_node`'s walk of the tile's bucket.
    fn contains(&self, tile: TileIndex) -> bool {
        let bkt = self.bucket_index(tile);
        let prev = self.bucket(bkt);
        if prev == NONE {
            return false;
        }
        let mut p = self.next(prev);
        loop {
            if self.nodes[p].tile == tile {
                return true;
            }
            let next = self.nodes[p].next;
            if next == NONE || self.bucket_index(self.nodes[next].tile) != bkt {
                return false;
            }
            p = next;
        }
    }
    /// `insert(tile)`: `_M_insert_unique`, then `_M_insert_unique_node`, which rehashes by
    /// `_Prime_rehash_policy` before it links the node with `_M_insert_bucket_begin`.
    /// This function holds the whole order rule.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "the policy's double arithmetic and `__builtin_floor` back to size_t"
    )]
    fn insert(&mut self, tile: TileIndex) {
        // `__fast_bkt`, then `__prime_list` from its seventh entry (libstdc++'s
        // `hashtable-aux.cc`); the 64-bit list goes on past 2^32, which no map reaches.
        const FAST_BKT: [usize; 14] = [2, 2, 2, 3, 5, 5, 7, 7, 11, 11, 11, 11, 13, 13];
        #[rustfmt::skip]
        const PRIME_LIST: &[usize] = &[
            17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83, 89, 97, 103, 109,
            113, 127, 137, 139, 149, 157, 167, 179, 193, 199, 211, 227, 241, 257, 277, 293, 313,
            337, 359, 383, 409, 439, 467, 503, 541, 577, 619, 661, 709, 761, 823, 887, 953, 1031,
            1109, 1193, 1289, 1381, 1493, 1613, 1741, 1879, 2029, 2179, 2357, 2549, 2753, 2971,
            3209, 3469, 3739, 4027, 4349, 4703, 5087, 5503, 5953, 6427, 6949, 7517, 8123, 8783,
            9497, 10273, 11113, 12011, 12983, 14033, 15173, 16411, 17749, 19183, 20753, 22447,
            24281, 26267, 28411, 30727, 33223, 35933, 38873, 42043, 45481, 49201, 53201, 57557,
            62233, 67307, 72817, 78779, 85229, 92203, 99733, 107_897, 116_731, 126_271, 136_607,
            147_793, 159_871, 172_933, 187_091, 202_409, 218_971, 236_897, 256_279, 277_261,
            299_951, 324_503, 351_061, 379_787, 410_857, 444_487, 480_881, 520_241, 562_841,
            608_903, 658_753, 712_697, 771_049, 834_181, 902_483, 976_369, 1_056_323, 1_142_821,
            1_236_397, 1_337_629, 1_447_153, 1_565_659, 1_693_859, 1_832_561, 1_982_627, 2_144_977,
            2_320_627, 2_510_653, 2_716_249, 2_938_679, 3_179_303, 3_439_651, 3_721_303, 4_026_031,
            4_355_707, 4_712_381, 5_098_259, 5_515_729, 5_967_347, 6_456_007, 6_984_629, 7_556_579,
            8_175_383, 8_844_859, 9_569_143, 10_352_717, 11_200_489, 12_117_689, 13_109_983,
            14_183_539, 15_345_007, 16_601_593, 17_961_079, 19_431_899, 21_023_161, 22_744_717,
            24_607_243, 26_622_317, 28_802_401, 31_160_981, 33_712_729, 36_473_443, 39_460_231,
            42_691_603, 46_187_573, 49_969_847, 54_061_849, 58_488_943, 63_278_561, 68_460_391,
            74_066_549, 80_131_819, 86_693_767, 93_793_069, 101_473_717, 109_783_337, 118_773_397,
            128_499_677, 139_022_417, 150_406_843, 162_723_577, 176_048_909, 190_465_427,
            206_062_531, 222_936_881, 241_193_053, 260_944_219, 282_312_799, 305_431_229,
            330_442_829, 357_502_601, 386_778_277, 418_451_333, 452_718_089, 489_790_921,
            529_899_637, 573_292_817, 620_239_453, 671_030_513, 725_980_837, 785_430_967,
            849_749_479, 919_334_987, 994_618_837, 1_076_067_617, 1_164_186_217, 1_259_520_799,
            1_362_662_261, 1_474_249_943, 1_594_975_441, 1_725_587_117, 1_866_894_511,
            2_019_773_507, 2_185_171_673, 2_364_114_217, 2_557_710_269, 2_767_159_799,
            2_993_761_039, 3_238_918_481, 3_504_151_727, 3_791_104_843, 4_101_556_399,
            4_294_967_291,
        ];
        /// `_M_max_load_factor`.
        const MAX_LOAD_FACTOR: f64 = 1.0;
        /// `_S_growth_factor`.
        const GROWTH_FACTOR: usize = 2;

        if self.contains(tile) {
            return;
        }
        let mut bkt = self.bucket_index(tile);

        // `_M_need_rehash(_M_bucket_count, _M_element_count, 1)`.
        let n_bkt = self.bucket_count();
        let n_elt = self.size();
        if n_elt + 1 > self.next_resize {
            /* If _M_next_resize is 0 it means that we have nothing allocated so
             * far and that we start inserting elements. In this case we start
             * with an initial bucket size of 11. */
            let min_bkts = (n_elt + 1).max(if self.next_resize != 0 { 0 } else { 11 }) as f64
                / MAX_LOAD_FACTOR;
            if min_bkts >= n_bkt as f64 {
                // `_M_next_bkt`.
                let n = (min_bkts.floor() as usize + 1).max(n_bkt * GROWTH_FACTOR);
                let bkt_count = if n < FAST_BKT.len() {
                    self.next_resize = (FAST_BKT[n] as f64 * MAX_LOAD_FACTOR).floor() as usize;
                    FAST_BKT[n]
                } else {
                    // `std::lower_bound` over all but the last prime.
                    let last = PRIME_LIST.len() - 1;
                    let next = PRIME_LIST[..last].partition_point(|&prime| prime < n);
                    self.next_resize = if next == last {
                        usize::MAX
                    } else {
                        (PRIME_LIST[next] as f64 * MAX_LOAD_FACTOR).floor() as usize
                    };
                    PRIME_LIST[next]
                };

                // `_M_rehash_aux`: relink every node in list order.
                let mut new_buckets = vec![NONE; bkt_count];
                let mut p = self.before_begin;
                self.before_begin = NONE;
                let mut bbegin_bkt = 0;
                while p != NONE {
                    let next = self.nodes[p].next;
                    let bkt = self.nodes[p].tile.base() as usize % bkt_count;
                    if new_buckets[bkt] == NONE {
                        self.nodes[p].next = self.before_begin;
                        self.before_begin = p;
                        new_buckets[bkt] = BEFORE_BEGIN;
                        if self.nodes[p].next != NONE {
                            new_buckets[bbegin_bkt] = p;
                        }
                        bbegin_bkt = bkt;
                    } else {
                        self.nodes[p].next = self.next(new_buckets[bkt]);
                        self.set_next(new_buckets[bkt], p);
                    }
                    p = next;
                }
                self.buckets = new_buckets;
                bkt = self.bucket_index(tile);
            } else {
                self.next_resize = (n_bkt as f64 * MAX_LOAD_FACTOR).floor() as usize;
            }
        }

        // `_M_insert_bucket_begin`: always insert at the beginning of the bucket.
        let node = self.nodes.len();
        self.nodes.push(SeaNode { tile, next: NONE });
        if self.bucket(bkt) == NONE {
            /* The bucket is empty, the new node is inserted at the
             * beginning of the singly-linked list and the bucket will
             * contain _M_before_begin pointer. */
            self.nodes[node].next = self.before_begin;
            self.before_begin = node;
            if self.nodes[node].next != NONE {
                /* We must update former begin bucket that is pointing to
                 * _M_before_begin. */
                let former = self.bucket_index(self.nodes[self.nodes[node].next].tile);
                self.buckets[former] = node;
            }
            self.buckets[bkt] = BEFORE_BEGIN;
        } else {
            /* Bucket is not empty, we just need to insert the new node
             * after the bucket before begin. */
            self.nodes[node].next = self.next(self.buckets[bkt]);
            self.set_next(self.buckets[bkt], node);
        }
    }
    /// The set's tiles, from `begin()` to `end()`.
    fn iter(&self) -> impl Iterator<Item = TileIndex> + '_ {
        std::iter::successors(Some(self.before_begin).filter(|&p| p != NONE), |&p| {
            Some(self.nodes[p].next).filter(|&next| next != NONE)
        })
        .map(|p| self.nodes[p].tile)
    }
}

/// `InitializeLandscape`.
/// # Safety
/// The module's entry contract.
#[allow(unsafe_code, reason = "export attribute; the module's entry contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_initialize_landscape(a: *const GenerationServices) {
    // SAFETY: The module's entry contract.
    unsafe { World::new(&*a) }.initialize_landscape();
}
/// `RunTileLoop`, over native tables built in storage on this call's stack.
#[allow(
    unsafe_code,
    reason = "the module's entry contract: the tile loop's tables, live until `end_loop`"
)]
pub(crate) fn run_tile_loop(a: &GenerationServices) {
    let mut storage = std::mem::MaybeUninit::<LoopStorage>::uninit();
    // SAFETY: The module's entry contract; the tables live until `end_loop`.
    let input = unsafe { &*(a.begin_loop)(storage.as_mut_ptr()) };
    // SAFETY: As above; the tile loop takes its own map view.
    unsafe { crate::tile_loop::run(input.settings, input.services) };
    (a.end_loop)(storage.as_mut_ptr());
}
/// `GenerateLandscape(mode)`, with the native heightmap reader `input`; false when the
/// original returns false or a progress call aborted generation.
/// # Safety
/// The module's entry contract; `input` is live for the call.
#[allow(unsafe_code, reason = "the module's entry contract")]
pub(crate) unsafe fn generate_landscape(
    a: *const GenerationServices,
    frame: *mut Frame,
    input: *const Input,
    mode: GenWorldMode,
) -> bool {
    // SAFETY: The module's entry contract.
    unsafe { World::new(&*a) }.generate_landscape(frame, unsafe { &*input }, mode)
}
/// `FlatEmptyWorld(tile_height)`.
/// # Safety
/// The module's entry contract.
#[allow(unsafe_code, reason = "the module's entry contract")]
pub(crate) unsafe fn flat_empty_world(a: *const GenerationServices, tile_height: u8) {
    // SAFETY: The module's entry contract.
    unsafe { World::new(&*a) }.flat_empty_world(tile_height);
}
/// `ConvertGroundTilesIntoWaterTiles`.
/// # Safety
/// The module's entry contract.
#[allow(unsafe_code, reason = "the module's entry contract")]
pub(crate) unsafe fn convert_ground_tiles_into_water_tiles(a: *const GenerationServices) {
    // SAFETY: The module's entry contract.
    unsafe { World::new(&*a) }.convert_ground_tiles_into_water_tiles();
}
/// `LoadHeightmap(dft, filename)`, with the native reader `input` of the file; fixtures
/// call it, and generation through `generate_landscape`.
/// # Safety
/// The module's entry contract; `input` is live for the call.
#[cfg(feature = "native-test-support")]
#[allow(unsafe_code, reason = "the module's entry contract")]
pub(crate) unsafe fn load_heightmap(
    a: *const GenerationServices,
    input: *const Input,
    dft: DetailedFileType,
) -> bool {
    // SAFETY: The module's entry contract.
    unsafe { World::new(&*a) }.load_heightmap(unsafe { &*input }, dft)
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDTerrainTemplate" ["landscape"] => crate::landscape_generation::Template {width,height,data,};
    "OpenTTDGenerationLoop" ["landscape"] => crate::landscape_generation::Loop {settings,services,};
    "OpenTTDGenerationLoopStorage" ["landscape"] => crate::landscape_generation::LoopStorage {storage,};
    "OpenTTDLandscapeGenerationServices" ["landscape"] => crate::landscape_generation::GenerationServices {
        shared, clear, water, trees, landscape_commands, water_commands, set_progress, increase_progress, begin_loop, end_loop, terrain_template, file_to_saveload_detailed,
    };
}

#[cfg(test)]
mod tests {
    use super::SeaSet;
    use crate::tile_type::TileIndex;

    /// The sea set's iteration order, `contains` and `size` after every insert, for the
    /// retired native case's four streams of `(i * 197 + 64) & 8191` (1, 1,025, 7 and 64
    /// tiles, each into a fresh set) and a fifth of 4,100 tiles, which grows the table to
    /// 2,357 and then 5,087 buckets as a search's unwind past its limit can. The 1,025
    /// stream crosses every bucket count a set that `FlowRiver` iterates can have. The
    /// oracle holds `std::unordered_set<TileIndex>`'s observations from the pinned
    /// original's headers.
    #[test]
    fn sea_set_follows_the_original_unordered_set() {
        let oracle = crate::oracle::parse(include_str!("landscape_generation/sea-set-oracle.txt"));
        let mut inserts = Vec::new();
        for count in [1_u32, 1025, 7, 64, 4100] {
            let mut sea = SeaSet::new();
            let (mut contained, mut sized) = (0, 0);
            for i in 0..count {
                let tile = TileIndex::from_base((i * 197 + 64) & 8191);
                sea.insert(tile);
                contained += u32::from(sea.contains(tile));
                sized += u32::from(sea.size() == i as usize + 1);
            }
            inserts.push((
                format!("count={count}"),
                format!("{count} {contained} {sized}"),
            ));
            let order = sea.iter().enumerate().map(|(i, tile)| {
                (
                    format!("count={count},position={i}"),
                    tile.base().to_string(),
                )
            });
            assert_eq!(
                crate::oracle::check(&oracle, &format!("order-{count}"), order),
                count as usize
            );
        }
        assert_eq!(crate::oracle::check(&oracle, "insert", inserts), 5);
    }

    /// `CountConnectedSeaTiles` past its limit: a flat sea of 128 by 128 tiles at x and y
    /// 2 through 129 of a 512 by 512 map, searched from (2, 2) with the limit 1,024. The
    /// call that passes the limit returns false, and each ancestor goes on to its
    /// remaining neighbours, which are inserted and return at once: the set ends with
    /// 1,271 tiles in the original's order. `generate-original-settings-2`'s `sea_cutoff`
    /// compares only the map, which does not show the set.
    #[test]
    fn sea_search_past_its_limit_goes_on_inserting_during_its_unwind() {
        use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation};
        use crate::tile_type::TileType;
        const LOG: u32 = 9;
        const SIZE: u32 = 1 << LOG;
        let mut base: Vec<BaseTileLayout> = (0..SIZE * SIZE)
            .map(|tile| {
                let (x, y) = (tile % SIZE, tile / SIZE);
                let sea = (2..=129).contains(&x) && (2..=129).contains(&y);
                BaseTileLayout {
                    // Sea: `MP_WATER`, `WATER_CLASS_SEA` and `WATER_TILE_CLEAR`.
                    kind: if sea {
                        TileType::MP_WATER.to_underlying()
                    } else {
                        TileType::MP_CLEAR.to_underlying()
                    } << 4,
                    height: 0,
                    m2: 0,
                    m1: 0,
                    m3: 0,
                    m4: 0,
                    m5: 0,
                }
            })
            .collect();
        let extended: Vec<ExtendedTileLayout> = (0..SIZE * SIZE)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        let s = crate::services::Services {
            map: crate::map_func::fixture::statics(),
            ..crate::test_tables::SHARED
        };
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: base.as_mut_ptr(),
                extended: extended.as_ptr(),
                count: SIZE * SIZE,
                assertions: true,
            },
            LOG,
        );
        let view = crate::map_func::World::new(&s);
        let mut sea = SeaSet::new();
        let found_edge = super::count_connected_sea_tiles(
            &view,
            TileIndex::from_base(2 * SIZE + 2),
            &mut sea,
            1024,
        );

        let oracle = crate::oracle::parse(include_str!("landscape_generation/sea-set-oracle.txt"));
        assert_eq!(
            crate::oracle::check(
                &oracle,
                "cutoff",
                [(
                    "sea at 2..=129, limit 1024".to_owned(),
                    format!("{} {}", u8::from(found_edge), sea.size())
                )]
            ),
            1
        );
        let order = sea
            .iter()
            .enumerate()
            .map(|(i, tile)| (format!("position={i}"), tile.base().to_string()));
        assert_eq!(crate::oracle::check(&oracle, "order-cutoff", order), 1271);
    }
}
