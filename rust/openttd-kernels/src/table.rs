/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Tables of `src/table` and the build's generated `table` headers.

pub(crate) mod airport_defaults;
pub(crate) mod airport_movement;
pub(crate) mod airporttile_ids;
pub(crate) mod airporttiles;
pub(crate) mod animcursors;
pub(crate) mod autorail;
pub(crate) mod bridge_land;
pub(crate) mod build_industry;
pub(crate) mod cargo_const;
pub(crate) mod clear_land;
pub(crate) mod company_face;
pub(crate) mod elrail_data;
pub(crate) mod engines;
pub(crate) mod heightmap_colours;
pub(crate) mod industry_land;
pub(crate) mod landscape_sprite;
pub(crate) mod object_land;
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
pub(crate) mod opengl_shader;
pub(crate) mod palette_convert;
pub(crate) mod palettes;
pub(crate) mod pricebase;
pub(crate) mod railtypes;
pub(crate) mod road_land;
pub(crate) mod roadtypes;
pub(crate) mod settings;
pub(crate) mod station_land;
pub(crate) mod string_colours;
pub mod strings;
pub(crate) mod town_land;
pub(crate) mod track_land;
pub(crate) mod train_sprites;
pub(crate) mod tree_land;
pub(crate) mod unicode;
pub(crate) mod water_land;
