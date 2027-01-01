/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Core small map state, legend tables and builders, tile/owner pixel colour functions, and
//! direct blitter tile/vehicle painters (`smallmap_gui.cpp`, `smallmap_gui.h`).
//!
//! # Contract
//!
//! Everything here runs serially on the thread holding the game-state mutex. Every borrow of
//! `STATE` ends before any callback, string formatting, or window invalidation. Direct blitter
//! painting uses raw screen/DPI pointers under `blitter.rs`'s contract.

use crate::blitter::{Blitter, current_blitter};
use crate::cargo_registry::{sorted_cargo_spec, sorted_cargo_specs_len};
use crate::cargo_type::{CargoType, CargoTypes};
use crate::clear_map::{ClearGround, ClearTile};
use crate::company::CompanyRef;
use crate::company_base::CompanyPoolSource;
use crate::company_type::{CompanyID, MAX_COMPANIES, Owner};
use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::gfx_func::screen::screen_address;
use crate::gfx_type::{DrawPixelInfo, PixelColour};
use crate::industry::policy::is_tile_forest_industry_in;
use crate::industry_gui::{is_displayed_industry, sorted_industry_types};
use crate::industry_type::IndustryType;
use crate::industrytype::IndustrySpecRef;
use crate::landscape_type::LandscapeType;
use crate::linkgraph::overlay::LINK_COLOURS;
use crate::map_func::{Map, World};
use crate::math::{ceil_div, is_inside_mm};
use crate::palette::get_colour_gradient;
use crate::palette_func::{
    ColourShade, PC_BARE_LAND, PC_BLACK, PC_DARK_GREY, PC_DARK_RED, PC_FIELDS, PC_GRASS_LAND,
    PC_GREEN, PC_GREY, PC_LIGHT_BLUE, PC_ORANGE, PC_RAINFOREST, PC_RED, PC_ROUGH_LAND, PC_TREES,
    PC_VERY_DARK_BROWN, PC_WATER, PC_WHITE, PC_YELLOW,
};
use crate::rail::get_rail_type_info;
use crate::raw_field::read_field;
use crate::road::get_road_type_info;
use crate::road_type::{RoadTramType, RoadType};
use crate::services_assert::{native_assert, not_reached, shared};
use crate::settings_type::{settings_client, settings_game};
use crate::station_type::StationType;
use crate::strings_type::StringID;
use crate::table::heightmap_colours::{
    DARK_GREEN_MAP_HEIGHTS, GREEN_MAP_HEIGHTS, MKCOLOUR_0000, MKCOLOUR_F00F, MKCOLOUR_FFFF,
    VIOLET_MAP_HEIGHTS, mkcolour_0xx0, mkcolour_xxxx, mkcolour_xyyx,
};
use crate::table::strings::{
    STR_EMPTY, STR_LINKGRAPH_LEGEND_OVERLOADED, STR_LINKGRAPH_LEGEND_SATURATED,
    STR_LINKGRAPH_LEGEND_UNUSED, STR_NULL, STR_SMALLMAP_LEGENDA_AIRCRAFT,
    STR_SMALLMAP_LEGENDA_AIRPORT_HELIPORT, STR_SMALLMAP_LEGENDA_BARE_LAND,
    STR_SMALLMAP_LEGENDA_BUILDINGS_INDUSTRIES, STR_SMALLMAP_LEGENDA_BUS_STATION,
    STR_SMALLMAP_LEGENDA_DESERT, STR_SMALLMAP_LEGENDA_DOCK, STR_SMALLMAP_LEGENDA_FIELDS,
    STR_SMALLMAP_LEGENDA_FOREST, STR_SMALLMAP_LEGENDA_GRASS_LAND, STR_SMALLMAP_LEGENDA_INDUSTRIES,
    STR_SMALLMAP_LEGENDA_NO_OWNER, STR_SMALLMAP_LEGENDA_RAILROAD_STATION,
    STR_SMALLMAP_LEGENDA_RAILROADS, STR_SMALLMAP_LEGENDA_RAINFOREST,
    STR_SMALLMAP_LEGENDA_ROAD_VEHICLES, STR_SMALLMAP_LEGENDA_ROADS, STR_SMALLMAP_LEGENDA_ROCKS,
    STR_SMALLMAP_LEGENDA_ROUGH_LAND, STR_SMALLMAP_LEGENDA_SHIPS, STR_SMALLMAP_LEGENDA_SNOW,
    STR_SMALLMAP_LEGENDA_STATIONS_AIRPORTS_DOCKS, STR_SMALLMAP_LEGENDA_TOWNS,
    STR_SMALLMAP_LEGENDA_TRAINS, STR_SMALLMAP_LEGENDA_TRANSPORT_ROUTES, STR_SMALLMAP_LEGENDA_TREES,
    STR_SMALLMAP_LEGENDA_TRUCK_LOADING_BAY, STR_SMALLMAP_LEGENDA_VEHICLES,
    STR_SMALLMAP_LEGENDA_WATER, STR_TINY_BLACK_HEIGHT,
};
use crate::tile_type::{MAX_TILE_HEIGHT, TILE_SIZE, TileIndex, TileType, TropicZone};
use crate::tilearea::TileArea;
use crate::transport_type::TransportType;
use crate::tree_map::TreeGround;
use crate::vehicle_base::{VehState, VehStates, vehicles};
use crate::vehicle_type::VehicleType;
use std::ffi::c_void;

/// `NUM_INDUSTRYTYPES` as `usize`.
const NUM_INDUSTRYTYPES: usize = IndustryType::NUM_INDUSTRYTYPES.base() as usize;
/// `MAX_COMPANIES` as `usize`.
const MAX_COMPANIES_USIZE: usize = MAX_COMPANIES as usize;
/// `NUM_CARGO` as `usize`.
const NUM_CARGO_USIZE: usize = CargoType::NUM_CARGO.base() as usize;
/// `TILE_SIZE` as `i32`.
const TILE_SIZE_I32: i32 = TILE_SIZE.cast_signed();

/// Link stat colours shown in legenda (`_linkstat_colours_in_legenda`).
pub const LINKSTAT_COLOURS_IN_LEGENDA: [usize; 7] = [0, 1, 3, 5, 7, 9, 11];

/// Number of entries in the owner legend that are not companies (`NUM_NO_COMPANY_ENTRIES`).
pub const NUM_NO_COMPANY_ENTRIES: usize = 4;

/// Enum for how to include the heightmap pixels/colours in small map related functions
/// (`IncludeHeightmap`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IncludeHeightmap(u8);
impl IncludeHeightmap {
    /// Never include the heightmap.
    pub(crate) const Never: Self = Self(0);
    /// Only include the heightmap if its enabled in the gui by the player.
    pub(crate) const IfEnabled: Self = Self(1);
    /// Always include the heightmap.
    pub(crate) const Always: Self = Self(2);
}

/// Types of legends in the `WID_SM_LEGEND` widget (`SmallMapType`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SmallMapType(u8);
crate::enum_type::impl_underlying!(SmallMapType, u8; to_underlying, from_underlying);
impl SmallMapType {
    /// Land contours.
    pub const SMT_CONTOUR: Self = Self(0);
    /// Vehicles.
    pub const SMT_VEHICLES: Self = Self(1);
    /// Industries.
    pub const SMT_INDUSTRY: Self = Self(2);
    /// Link stats.
    pub const SMT_LINKSTATS: Self = Self(3);
    /// Transport routes.
    pub const SMT_ROUTES: Self = Self(4);
    /// Vegetation.
    pub const SMT_VEGETATION: Self = Self(5);
    /// Land owners.
    pub const SMT_OWNER: Self = Self(6);
    /// Number of small map legend tables.
    pub const COUNT: usize = 7;
}

/// Structure for holding relevant data for legends in small map (`LegendAndColour`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegendAndColour {
    /// Colour of the item on the map.
    pub colour: PixelColour,
    /// String corresponding to the coloured item.
    pub legend: StringID,
    /// Type of industry (or cargo index for `SMT_LINKSTATS`). Only valid for industry/linkstats entries.
    pub r#type: IndustryType,
    /// Height in tiles. Only valid for height legend entries.
    pub height: u8,
    /// Company to display. Only valid for company entries of the owner legend.
    pub company: CompanyID,
    /// For filtering industries, if `true`, industry is shown on the map in colour.
    pub show_on_map: bool,
    /// This is the end of the list.
    pub end: bool,
    /// Perform a column break and go further at the next column.
    pub col_break: bool,
}

impl LegendAndColour {
    /// Zero-initialized entry (`LegendAndColour{}`).
    const EMPTY: Self = Self {
        colour: PixelColour { p: 0 },
        legend: STR_NULL,
        r#type: IndustryType::from_base(0),
        height: 0,
        company: CompanyID::from_base(0),
        show_on_map: false,
        end: false,
        col_break: false,
    };

    /// Ordinary entry (`MK(a, b)`).
    const fn mk(colour: PixelColour, legend: StringID) -> Self {
        Self {
            colour,
            legend,
            r#type: IndustryType::IT_INVALID,
            height: 0,
            company: CompanyID::Invalid,
            show_on_map: true,
            end: false,
            col_break: false,
        }
    }

    /// Height legend entry with configurable colour (`MC(col_break)`).
    const fn mc(col_break: bool) -> Self {
        Self {
            colour: PixelColour { p: 0 },
            legend: STR_TINY_BLACK_HEIGHT,
            r#type: IndustryType::IT_INVALID,
            height: 0,
            company: CompanyID::Invalid,
            show_on_map: true,
            end: false,
            col_break,
        }
    }

    /// Terminator used for forcing a rebuild of the owner legend the first time it is used (`MOEND()`).
    const fn moend() -> Self {
        Self {
            colour: PixelColour { p: 0 },
            legend: STR_NULL,
            r#type: IndustryType::IT_INVALID,
            height: 0,
            company: CompanyID::OWNER_NONE,
            show_on_map: true,
            end: true,
            col_break: false,
        }
    }

    /// End of list marker (`MKEND()`).
    const fn mkend() -> Self {
        Self {
            colour: PixelColour { p: 0 },
            legend: STR_NULL,
            r#type: IndustryType::IT_INVALID,
            height: 0,
            company: CompanyID::Invalid,
            show_on_map: true,
            end: true,
            col_break: false,
        }
    }

    /// Break marker with valid data (`MS(a, b)`).
    const fn ms(colour: PixelColour, legend: StringID) -> Self {
        Self {
            colour,
            legend,
            r#type: IndustryType::IT_INVALID,
            height: 0,
            company: CompanyID::Invalid,
            show_on_map: true,
            end: false,
            col_break: true,
        }
    }
}

/// Scroll and zoom parameters of a smallmap viewport (`SmallMapWindow::{scroll_x, scroll_y, subscroll, zoom}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SmallMapView {
    /// Horizontal world coordinate of the base tile left of the top-left corner of the display.
    pub scroll_x: i32,
    /// Vertical world coordinate of the base tile left of the top-left corner of the display.
    pub scroll_y: i32,
    /// Number of pixels (`0..3`) between the right end of the base tile and the top-left pixel.
    pub subscroll: i32,
    /// Zoom level. Bigger number means more zoom-out (further away).
    pub zoom: i32,
}

/// Geometry of `WID_SM_LEGEND` for hit-testing (`SmallMapWindow::GetPositionOnLegend`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegendGeometry {
    /// Top-left widget position `(wi.pos_x, wi.pos_y)`.
    pub pos: Point,
    /// Current widget width (`wi.current_x`).
    pub current_x: u32,
    /// `WidgetDimensions::scaled.framerect.left`.
    pub framerect_left: i32,
    /// `WidgetDimensions::scaled.framerect.top`.
    pub framerect_top: i32,
    /// `GetCharacterHeight(FS_SMALL)`.
    pub row_height: i32,
    /// Width of one legend column (`column_width`).
    pub column_width: u32,
    /// Number of rows per column (`GetNumberRowsLegend`).
    pub number_of_rows: u32,
    /// Whether text direction is right-to-left (`_current_text_dir == TD_RTL`).
    pub rtl: bool,
}

/// Initial `_legend_land_contours`.
const INITIAL_LEGEND_LAND_CONTOURS: [LegendAndColour; 18] = [
    LegendAndColour::mk(PC_BLACK, STR_SMALLMAP_LEGENDA_ROADS),
    LegendAndColour::mk(PC_GREY, STR_SMALLMAP_LEGENDA_RAILROADS),
    LegendAndColour::mk(PC_LIGHT_BLUE, STR_SMALLMAP_LEGENDA_STATIONS_AIRPORTS_DOCKS),
    LegendAndColour::mk(PC_DARK_RED, STR_SMALLMAP_LEGENDA_BUILDINGS_INDUSTRIES),
    LegendAndColour::mk(PC_WHITE, STR_SMALLMAP_LEGENDA_VEHICLES),
    // Placeholders for the colours and heights of the legend.
    // The following values are set at BuildLandLegend() based
    // on each colour scheme and the maximum map height.
    LegendAndColour::mc(true),
    LegendAndColour::mc(false),
    LegendAndColour::mc(false),
    LegendAndColour::mc(false),
    LegendAndColour::mc(false),
    LegendAndColour::mc(false),
    LegendAndColour::mc(true),
    LegendAndColour::mc(false),
    LegendAndColour::mc(false),
    LegendAndColour::mc(false),
    LegendAndColour::mc(false),
    LegendAndColour::mc(false),
    LegendAndColour::mkend(),
];

/// `_legend_vehicles`.
const LEGEND_VEHICLES: [LegendAndColour; 7] = [
    LegendAndColour::mk(PC_RED, STR_SMALLMAP_LEGENDA_TRAINS),
    LegendAndColour::mk(PC_YELLOW, STR_SMALLMAP_LEGENDA_ROAD_VEHICLES),
    LegendAndColour::mk(PC_LIGHT_BLUE, STR_SMALLMAP_LEGENDA_SHIPS),
    LegendAndColour::mk(PC_WHITE, STR_SMALLMAP_LEGENDA_AIRCRAFT),
    LegendAndColour::ms(PC_BLACK, STR_SMALLMAP_LEGENDA_TRANSPORT_ROUTES),
    LegendAndColour::mk(PC_DARK_RED, STR_SMALLMAP_LEGENDA_BUILDINGS_INDUSTRIES),
    LegendAndColour::mkend(),
];

/// `_legend_routes`.
const LEGEND_ROUTES: [LegendAndColour; 9] = [
    LegendAndColour::mk(PC_BLACK, STR_SMALLMAP_LEGENDA_ROADS),
    LegendAndColour::mk(PC_GREY, STR_SMALLMAP_LEGENDA_RAILROADS),
    LegendAndColour::mk(PC_DARK_RED, STR_SMALLMAP_LEGENDA_BUILDINGS_INDUSTRIES),
    LegendAndColour::ms(PC_VERY_DARK_BROWN, STR_SMALLMAP_LEGENDA_RAILROAD_STATION),
    LegendAndColour::mk(PC_ORANGE, STR_SMALLMAP_LEGENDA_TRUCK_LOADING_BAY),
    LegendAndColour::mk(PC_YELLOW, STR_SMALLMAP_LEGENDA_BUS_STATION),
    LegendAndColour::mk(PC_RED, STR_SMALLMAP_LEGENDA_AIRPORT_HELIPORT),
    LegendAndColour::mk(PC_LIGHT_BLUE, STR_SMALLMAP_LEGENDA_DOCK),
    LegendAndColour::mkend(),
];

/// `_legend_vegetation`.
const LEGEND_VEGETATION: [LegendAndColour; 13] = [
    LegendAndColour::mk(PC_ROUGH_LAND, STR_SMALLMAP_LEGENDA_ROUGH_LAND),
    LegendAndColour::mk(PC_GRASS_LAND, STR_SMALLMAP_LEGENDA_GRASS_LAND),
    LegendAndColour::mk(PC_BARE_LAND, STR_SMALLMAP_LEGENDA_BARE_LAND),
    LegendAndColour::mk(PC_RAINFOREST, STR_SMALLMAP_LEGENDA_RAINFOREST),
    LegendAndColour::mk(PC_FIELDS, STR_SMALLMAP_LEGENDA_FIELDS),
    LegendAndColour::mk(PC_TREES, STR_SMALLMAP_LEGENDA_TREES),
    LegendAndColour::ms(PC_GREEN, STR_SMALLMAP_LEGENDA_FOREST),
    LegendAndColour::mk(PC_GREY, STR_SMALLMAP_LEGENDA_ROCKS),
    LegendAndColour::mk(PC_ORANGE, STR_SMALLMAP_LEGENDA_DESERT),
    LegendAndColour::mk(PC_LIGHT_BLUE, STR_SMALLMAP_LEGENDA_SNOW),
    LegendAndColour::mk(PC_BLACK, STR_SMALLMAP_LEGENDA_TRANSPORT_ROUTES),
    LegendAndColour::mk(PC_DARK_RED, STR_SMALLMAP_LEGENDA_BUILDINGS_INDUSTRIES),
    LegendAndColour::mkend(),
];

/// Initial `_legend_land_owners`.
const fn initial_legend_land_owners()
-> [LegendAndColour; NUM_NO_COMPANY_ENTRIES + MAX_COMPANIES_USIZE + 1] {
    let mut table = [LegendAndColour::EMPTY; NUM_NO_COMPANY_ENTRIES + MAX_COMPANIES_USIZE + 1];
    table[0] = LegendAndColour::mk(PC_WATER, STR_SMALLMAP_LEGENDA_WATER);
    // This colour will vary depending on settings.
    table[1] = LegendAndColour::mk(PixelColour { p: 0 }, STR_SMALLMAP_LEGENDA_NO_OWNER);
    table[2] = LegendAndColour::mk(PC_DARK_RED, STR_SMALLMAP_LEGENDA_TOWNS);
    table[3] = LegendAndColour::mk(PC_DARK_GREY, STR_SMALLMAP_LEGENDA_INDUSTRIES);
    // The legend will be terminated the first time it is used.
    table[4] = LegendAndColour::moend();
    table
}

/// Colour scheme of the smallmap (`SmallMapColourScheme`).
struct SmallMapColourScheme {
    /// Cached colours for each level in a map (`height_colours`).
    height_colours: Vec<u32>,
    /// Base table for determining the colours (`height_colours_base`).
    height_colours_base: &'static [u32],
    /// Default colour of the land (`default_colour`).
    default_colour: u32,
}

/// Highlighted industry and its blink toggle (`_smallmap_industry_highlight{,_state}`).
struct IndustryHighlight {
    /// Highlight a specific industry type.
    ind_type: IndustryType,
    /// State of highlight blinking.
    state: bool,
}

/// Process-wide statics of `src/smallmap_gui.cpp`.
struct SmallMapState {
    /// `_smallmap_industry_count`: number of used industries.
    industry_count: i32,
    /// `_smallmap_company_count`: number of entries in the owner legend.
    company_count: i32,
    /// `_smallmap_cargo_count`: number of cargos in the link stats legend.
    cargo_count: i32,
    /// `_legend_land_contours`.
    legend_land_contours: [LegendAndColour; 18],
    /// `_legend_land_owners`.
    legend_land_owners: [LegendAndColour; NUM_NO_COMPANY_ENTRIES + MAX_COMPANIES_USIZE + 1],
    /// `_legend_linkstats`.
    legend_linkstats: [LegendAndColour; NUM_CARGO_USIZE + LINKSTAT_COLOURS_IN_LEGENDA.len() + 1],
    /// `_legend_from_industries`.
    legend_from_industries: [LegendAndColour; NUM_INDUSTRYTYPES + 1],
    /// `_industry_to_list_pos`: connecting industry type to position in industries list.
    industry_to_list_pos: [u32; NUM_INDUSTRYTYPES],
    /// `_industry_to_name_string_width`: string bounding box width for each industry type.
    industry_to_name_string_width: [u16; NUM_INDUSTRYTYPES],
    /// `_smallmap_show_heightmap`: show heightmap in industry and owner mode.
    show_heightmap: bool,
    /// `_smallmap_industry_highlight` and `_smallmap_industry_highlight_state`.
    highlight: IndustryHighlight,
    /// `_company_to_list_pos`: connecting company ID to position in owner list.
    company_to_list_pos: [u32; MAX_COMPANIES_USIZE],
    /// `_heightmap_schemes`: available colour schemes for height maps.
    heightmap_schemes: [SmallMapColourScheme; 3],
    /// `SmallMapWindow::map_type`: currently displayed legends.
    map_type: SmallMapType,
    /// `SmallMapWindow::show_towns`: display town names in the smallmap.
    show_towns: bool,
    /// `SmallMapWindow::show_ind_names`: display industry names in the smallmap.
    show_ind_names: bool,
    /// `SmallMapWindow::map_height_limit`: currently used/cached map height limit.
    map_height_limit: i32,
}

impl SmallMapState {
    /// Initial state matching the static initializers in `src/smallmap_gui.cpp`.
    const fn new() -> Self {
        Self {
            industry_count: 0,
            company_count: 0,
            cargo_count: 0,
            legend_land_contours: INITIAL_LEGEND_LAND_CONTOURS,
            legend_land_owners: initial_legend_land_owners(),
            legend_linkstats: [LegendAndColour::EMPTY;
                NUM_CARGO_USIZE + LINKSTAT_COLOURS_IN_LEGENDA.len() + 1],
            legend_from_industries: [LegendAndColour::EMPTY; NUM_INDUSTRYTYPES + 1],
            industry_to_list_pos: [0; NUM_INDUSTRYTYPES],
            industry_to_name_string_width: [0; NUM_INDUSTRYTYPES],
            show_heightmap: false,
            highlight: IndustryHighlight {
                ind_type: IndustryType::IT_INVALID,
                state: false,
            },
            company_to_list_pos: [0; MAX_COMPANIES_USIZE],
            heightmap_schemes: [
                // Green colour scheme.
                SmallMapColourScheme {
                    height_colours: Vec::new(),
                    height_colours_base: GREEN_MAP_HEIGHTS,
                    default_colour: mkcolour_xxxx(PixelColour { p: 0x54 }),
                },
                // Dark green colour scheme.
                SmallMapColourScheme {
                    height_colours: Vec::new(),
                    height_colours_base: DARK_GREEN_MAP_HEIGHTS,
                    default_colour: mkcolour_xxxx(PixelColour { p: 0x62 }),
                },
                // Violet colour scheme.
                SmallMapColourScheme {
                    height_colours: Vec::new(),
                    height_colours_base: VIOLET_MAP_HEIGHTS,
                    default_colour: mkcolour_xxxx(PixelColour { p: 0x81 }),
                },
            ],
            map_type: SmallMapType::SMT_CONTOUR,
            show_towns: true,
            show_ind_names: false,
            map_height_limit: -1,
        }
    }

    /// `_legend_table[map_type]`.
    fn legend_slice(&self, map_type: SmallMapType) -> &[LegendAndColour] {
        match map_type {
            SmallMapType::SMT_CONTOUR => &self.legend_land_contours,
            SmallMapType::SMT_VEHICLES => &LEGEND_VEHICLES,
            SmallMapType::SMT_INDUSTRY => &self.legend_from_industries,
            SmallMapType::SMT_LINKSTATS => &self.legend_linkstats,
            SmallMapType::SMT_ROUTES => &LEGEND_ROUTES,
            SmallMapType::SMT_VEGETATION => &LEGEND_VEGETATION,
            SmallMapType::SMT_OWNER => &self.legend_land_owners,
            _ => not_reached(),
        }
    }
}

static STATE: GameState<SmallMapState> = GameState::new(SmallMapState::new());

/// Run `f` with exclusive access to [`STATE`]. `f` must not call anything that re-enters this module.
#[expect(unsafe_code, reason = "the single borrow of the module's static")]
fn with_state<R>(f: impl FnOnce(&mut SmallMapState) -> R) -> R {
    // SAFETY: The module's contract; every borrow ends before any callback or window call.
    f(unsafe { &mut *STATE.get() })
}

/// `AndOr`: mask applied to base tile colour.
struct AndOr {
    mor: u32,
    mand: u32,
}

/// `ApplyMask`: `(colour & mask->mand) | mask->mor`.
#[inline]
const fn apply_mask(colour: u32, mask: &AndOr) -> u32 {
    (colour & mask.mand) | mask.mor
}

/// Colour masks for "Contour" and "Routes" modes (`_smallmap_contours_andor`).
const SMALLMAP_CONTOURS_ANDOR: [AndOr; 12] = [
    AndOr {
        mor: MKCOLOUR_0000,
        mand: MKCOLOUR_FFFF,
    }, // MP_CLEAR
    AndOr {
        mor: mkcolour_0xx0(PC_GREY),
        mand: MKCOLOUR_F00F,
    }, // MP_RAILWAY
    AndOr {
        mor: mkcolour_0xx0(PC_BLACK),
        mand: MKCOLOUR_F00F,
    }, // MP_ROAD
    AndOr {
        mor: mkcolour_0xx0(PC_DARK_RED),
        mand: MKCOLOUR_F00F,
    }, // MP_HOUSE
    AndOr {
        mor: MKCOLOUR_0000,
        mand: MKCOLOUR_FFFF,
    }, // MP_TREES
    AndOr {
        mor: mkcolour_xxxx(PC_LIGHT_BLUE),
        mand: MKCOLOUR_0000,
    }, // MP_STATION
    AndOr {
        mor: mkcolour_xxxx(PC_WATER),
        mand: MKCOLOUR_0000,
    }, // MP_WATER
    AndOr {
        mor: MKCOLOUR_0000,
        mand: MKCOLOUR_FFFF,
    }, // MP_VOID
    AndOr {
        mor: mkcolour_xxxx(PC_DARK_RED),
        mand: MKCOLOUR_0000,
    }, // MP_INDUSTRY
    AndOr {
        mor: MKCOLOUR_0000,
        mand: MKCOLOUR_FFFF,
    }, // MP_TUNNELBRIDGE
    AndOr {
        mor: mkcolour_0xx0(PC_DARK_RED),
        mand: MKCOLOUR_F00F,
    }, // MP_OBJECT
    AndOr {
        mor: mkcolour_0xx0(PC_GREY),
        mand: MKCOLOUR_F00F,
    },
];

/// Colour masks for "Vehicles", "Industry", and "Vegetation" modes (`_smallmap_vehicles_andor`).
const SMALLMAP_VEHICLES_ANDOR: [AndOr; 12] = [
    AndOr {
        mor: MKCOLOUR_0000,
        mand: MKCOLOUR_FFFF,
    }, // MP_CLEAR
    AndOr {
        mor: mkcolour_0xx0(PC_BLACK),
        mand: MKCOLOUR_F00F,
    }, // MP_RAILWAY
    AndOr {
        mor: mkcolour_0xx0(PC_BLACK),
        mand: MKCOLOUR_F00F,
    }, // MP_ROAD
    AndOr {
        mor: mkcolour_0xx0(PC_DARK_RED),
        mand: MKCOLOUR_F00F,
    }, // MP_HOUSE
    AndOr {
        mor: MKCOLOUR_0000,
        mand: MKCOLOUR_FFFF,
    }, // MP_TREES
    AndOr {
        mor: mkcolour_0xx0(PC_BLACK),
        mand: MKCOLOUR_F00F,
    }, // MP_STATION
    AndOr {
        mor: mkcolour_xxxx(PC_WATER),
        mand: MKCOLOUR_0000,
    }, // MP_WATER
    AndOr {
        mor: MKCOLOUR_0000,
        mand: MKCOLOUR_FFFF,
    }, // MP_VOID
    AndOr {
        mor: mkcolour_xxxx(PC_DARK_RED),
        mand: MKCOLOUR_0000,
    }, // MP_INDUSTRY
    AndOr {
        mor: MKCOLOUR_0000,
        mand: MKCOLOUR_FFFF,
    }, // MP_TUNNELBRIDGE
    AndOr {
        mor: mkcolour_0xx0(PC_DARK_RED),
        mand: MKCOLOUR_F00F,
    }, // MP_OBJECT
    AndOr {
        mor: mkcolour_0xx0(PC_BLACK),
        mand: MKCOLOUR_F00F,
    },
];

/// Mapping of tile type to importance of the tile (higher number means more interesting to show)
/// (`_tiletype_importance`).
const TILETYPE_IMPORTANCE: [u8; 12] = [
    2, // MP_CLEAR
    8, // MP_RAILWAY
    7, // MP_ROAD
    5, // MP_HOUSE
    2, // MP_TREES
    9, // MP_STATION
    2, // MP_WATER
    1, // MP_VOID
    6, // MP_INDUSTRY
    8, // MP_TUNNELBRIDGE
    2, // MP_OBJECT
    0,
];

/// Clear ground pixel colours in `SMT_VEGETATION` mode (`_vegetation_clear_bits`).
const VEGETATION_CLEAR_BITS: [u32; 8] = [
    mkcolour_xxxx(PC_GRASS_LAND), // full grass
    mkcolour_xxxx(PC_ROUGH_LAND), // rough land
    mkcolour_xxxx(PC_GREY),       // rocks
    mkcolour_xxxx(PC_FIELDS),     // fields
    mkcolour_xxxx(PC_LIGHT_BLUE), // snow
    mkcolour_xxxx(PC_ORANGE),     // desert
    mkcolour_xxxx(PC_GRASS_LAND), // unused
    mkcolour_xxxx(PC_GRASS_LAND), // unused
];

/// Vehicle colours in `SMT_VEHICLES` mode. Indexed by `VehicleType` (`_vehicle_type_colours`).
const VEHICLE_TYPE_COLOURS: [PixelColour; 6] =
    [PC_RED, PC_YELLOW, PC_LIGHT_BLUE, PC_WHITE, PC_BLACK, PC_RED];

/// `BuildIndustriesLegend`: fills an array for the industries legends.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "count <= NUM_INDUSTRYTYPES (64) fits in u32 and i32"
)]
pub fn build_industries_legend() {
    let sorted = sorted_industry_types();
    let mut entries: [(IndustryType, StringID, PixelColour); NUM_INDUSTRYTYPES] =
        [(IndustryType::IT_INVALID, STR_NULL, PixelColour { p: 0 }); NUM_INDUSTRYTYPES];
    let mut count = 0_usize;

    // Add each name
    for ind in sorted {
        let indsp = IndustrySpecRef::get(ind);
        if indsp.enabled() {
            entries[count] = (
                ind,
                indsp.name(),
                PixelColour {
                    p: indsp.map_colour(),
                },
            );
            count += 1;
        }
    }

    with_state(|state| {
        for (j, &(ind, legend, colour)) in entries[..count].iter().enumerate() {
            state.legend_from_industries[j].legend = legend;
            state.legend_from_industries[j].colour = colour;
            state.legend_from_industries[j].r#type = ind;
            state.legend_from_industries[j].show_on_map = true;
            state.legend_from_industries[j].col_break = false;
            state.legend_from_industries[j].end = false;

            // Store widget number for this industry type.
            state.industry_to_list_pos[usize::from(ind.base())] = j as u32;
        }
        // Terminate the list
        state.legend_from_industries[count].end = true;

        // Store number of enabled industries
        state.industry_count = count as i32;
    });
}

/// `BuildIndustriesLegend`, for C++ (`src/strings.cpp` until `#1517` PR 1b).
#[expect(unsafe_code, reason = "C ABI export for src/smallmap_gui.h")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_build_industries_legend() {
    build_industries_legend();
}

/// `BuildLinkStatsLegend`: populate legend table for the link stat view.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "cargo_count <= NUM_CARGO (64) fits in i32"
)]
pub fn build_link_stats_legend() {
    let cargo_count = sorted_cargo_specs_len();
    let mut entries: [(StringID, PixelColour, IndustryType); NUM_CARGO_USIZE] =
        [(STR_NULL, PixelColour { p: 0 }, IndustryType::IT_INVALID); NUM_CARGO_USIZE];
    for (i, slot) in entries[..cargo_count].iter_mut().enumerate() {
        let cs = sorted_cargo_spec(i);
        *slot = (
            cs.name(),
            cs.legend_colour(),
            IndustryType::from_base(cs.index().base()),
        );
    }
    let colour_scheme = usize::from(settings_client().gui.linkgraph_colours.get());

    with_state(|state| {
        // Clear the legend
        state.legend_linkstats.fill(LegendAndColour::EMPTY);

        for (i, &(legend, colour, ind_type)) in entries[..cargo_count].iter().enumerate() {
            state.legend_linkstats[i].legend = legend;
            state.legend_linkstats[i].colour = colour;
            state.legend_linkstats[i].r#type = ind_type;
            state.legend_linkstats[i].show_on_map = true;
        }

        state.legend_linkstats[cargo_count].col_break = true;
        state.cargo_count = cargo_count as i32;

        for (offset, &colour_idx) in LINKSTAT_COLOURS_IN_LEGENDA.iter().enumerate() {
            let i = cargo_count + offset;
            state.legend_linkstats[i].legend = STR_EMPTY;
            state.legend_linkstats[i].colour = LINK_COLOURS[colour_scheme][colour_idx];
            state.legend_linkstats[i].show_on_map = true;
        }

        let end_idx = cargo_count + LINKSTAT_COLOURS_IN_LEGENDA.len();
        state.legend_linkstats[cargo_count].legend = STR_LINKGRAPH_LEGEND_UNUSED;
        state.legend_linkstats[end_idx - 1].legend = STR_LINKGRAPH_LEGEND_OVERLOADED;
        state.legend_linkstats[(cargo_count + end_idx - 1) / 2].legend =
            STR_LINKGRAPH_LEGEND_SATURATED;
        state.legend_linkstats[end_idx].end = true;
    });
}

/// Core logic of `BuildLandLegend` operating on `state`, `max_height_limit`, and `land_colour`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "legend height <= MAX_TILE_HEIGHT (255) fits in u8, and packed pixel low byte narrows to u8"
)]
fn build_land_legend_in(state: &mut SmallMapState, max_height_limit: u32, land_colour: usize) {
    // Table for delta; if max_height is less than the first column, use the second column as value.
    const DELTAS: [[u32; 2]; 7] = [
        [24, 2],
        [48, 4],
        [72, 6],
        [120, 10],
        [180, 15],
        [240, 20],
        [MAX_TILE_HEIGHT + 1, 25],
    ];

    // The smallmap window has never been initialized, so no need to change the legend.
    if state.heightmap_schemes[0].height_colours.is_empty() {
        return;
    }

    // The general idea of this function is to fill the legend with an appropriate evenly spaced
    // selection of height levels. All entries with STR_TINY_BLACK_HEIGHT are reserved for this.
    // At the moment there are twelve of these.
    //
    // The table below defines up to which height level a particular delta in the legend should be
    // used. One could opt for just dividing the maximum height and use that as delta, but that
    // creates many "ugly" legend labels, e.g. once every 950 meter. As a result, this table will
    // reduce the number of deltas to 7: every 100m, 200m, 300m, 500m, 750m, 1000m and 1250m. The
    // deltas are closer together at the lower numbers because going from 12 entries to just 4, as
    // would happen when replacing 200m and 300m by 250m, would mean the legend would be short and
    // that might not be considered appropriate.
    //
    // The current method yields at least 7 legend entries and at most 12. It can be increased to
    // 8 by adding a 150m and 400m option, but especially 150m creates ugly heights.
    //
    // It tries to evenly space the legend items over the two columns that are there for the legend.
    let mut i = 0_usize;
    while max_height_limit >= DELTAS[i][0] {
        i += 1;
    }
    let delta = DELTAS[i][1];

    let total_entries = (max_height_limit / delta) + 1;
    let rows = ceil_div(total_entries, 2);
    let mut j = 0_u32;

    let mut idx = 0_usize;
    while idx < state.legend_land_contours.len() - 1 && j < total_entries {
        if state.legend_land_contours[idx].legend == STR_TINY_BLACK_HEIGHT {
            state.legend_land_contours[idx].col_break = j.is_multiple_of(rows);
            state.legend_land_contours[idx].end = false;
            let height = (j * delta) as u8;
            state.legend_land_contours[idx].height = height;
            state.legend_land_contours[idx].colour = PixelColour {
                p: state.heightmap_schemes[land_colour].height_colours[usize::from(height)] as u8,
            };
            j += 1;
        }
        idx += 1;
    }
    state.legend_land_contours[idx].end = true;
}

/// `BuildLandLegend`: (re)build the colour tables for the legends.
pub fn build_land_legend() {
    let max_height_limit = u32::from(settings_game().construction.map_height_limit.get());
    let land_colour = usize::from(settings_client().gui.smallmap_land_colour.get());
    with_state(|state| build_land_legend_in(state, max_height_limit, land_colour));
}

/// `SmallMapWindow::RebuildColourIndexIfNecessary`: rebuilds the colour indices used for fast
/// access to the smallmap contour colours based on the heightlevel.
pub fn rebuild_colour_index_if_necessary() {
    let max_hl = i32::from(settings_game().construction.map_height_limit.get());
    let land_colour = usize::from(settings_client().gui.smallmap_land_colour.get());
    with_state(|state| {
        rebuild_colour_index_in(state, max_hl, land_colour);
    });
}

/// Core logic of `RebuildColourIndexIfNecessary`.
fn rebuild_colour_index_in(state: &mut SmallMapState, max_hl: i32, land_colour: usize) {
    // Rebuild colour indices if necessary.
    if state.map_height_limit == max_hl {
        return;
    }

    let heights = max_hl.cast_unsigned() as usize + 1;
    for heightmap_scheme in &mut state.heightmap_schemes {
        // The heights go from 0 up to and including maximum.
        heightmap_scheme.height_colours.resize(heights, 0);

        let base_len = heightmap_scheme.height_colours_base.len();
        for (z, slot) in heightmap_scheme.height_colours.iter_mut().enumerate() {
            let access_index = (base_len * z) / heights;

            // Choose colour by mapping the range (0..max heightlevel) on the complete colour table.
            *slot = heightmap_scheme.height_colours_base[access_index];
        }
    }

    state.map_height_limit = max_hl;
    build_land_legend_in(state, max_hl.cast_unsigned(), land_colour);
}

/// `BuildOwnerLegend`: completes the array for the owned property legend using `s`'s company pool.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "owner legend index <= NUM_NO_COMPANY_ENTRIES + MAX_COMPANIES (19) fits in u32 and i32; default_colour low byte narrows to u8"
)]
pub(crate) fn build_owner_legend_with(s: &(impl CompanyPoolSource + ?Sized)) {
    let land_colour = usize::from(settings_client().gui.smallmap_land_colour.get());
    let mut entries: [(CompanyID, PixelColour); MAX_COMPANIES_USIZE] =
        [(CompanyID::Invalid, PixelColour { p: 0 }); MAX_COMPANIES_USIZE];
    let mut count = 0_usize;
    for c in CompanyRef::iterate(s) {
        let index = c.index();
        let colour = get_colour_gradient(c.colour(), ColourShade::SHADE_LIGHT);
        entries[count] = (index, colour);
        count += 1;
    }

    with_state(|state| {
        state.legend_land_owners[1].colour = PixelColour {
            p: state.heightmap_schemes[land_colour].default_colour as u8,
        };

        let mut i = NUM_NO_COMPANY_ENTRIES;
        for &(company, colour) in &entries[..count] {
            state.legend_land_owners[i].colour = colour;
            state.legend_land_owners[i].company = company;
            state.legend_land_owners[i].show_on_map = true;
            state.legend_land_owners[i].col_break = false;
            state.legend_land_owners[i].end = false;
            state.company_to_list_pos[usize::from(company.base())] = i as u32;
            i += 1;
        }

        // Terminate the list
        state.legend_land_owners[i].end = true;

        // Store maximum amount of owner legend entries.
        state.company_count = i as i32;
    });
}

/// `BuildOwnerLegend`: completes the array for the owned property legend.
pub fn build_owner_legend() {
    build_owner_legend_with(shared());
}

/// `GetSmallMapContoursPixels`: return the colour a tile would be displayed with in mode "Contour".
#[inline]
fn get_small_map_contours_pixels(
    world: &World<'_>,
    cs: &SmallMapColourScheme,
    tile: TileIndex,
    t: TileType,
) -> u32 {
    let height = world.tile_height(tile).cast_unsigned() as usize;
    apply_mask(
        cs.height_colours[height],
        &SMALLMAP_CONTOURS_ANDOR[usize::from(t.to_underlying())],
    )
}

/// `GetSmallMapVehiclesPixels`: return the colour a tile would be displayed with in mode "Vehicles".
#[inline]
fn get_small_map_vehicles_pixels(cs: &SmallMapColourScheme, t: TileType) -> u32 {
    apply_mask(
        cs.default_colour,
        &SMALLMAP_VEHICLES_ANDOR[usize::from(t.to_underlying())],
    )
}

/// `GetSmallMapIndustriesPixels`: return the colour a tile would be displayed with in mode "Industries".
#[inline]
fn get_small_map_industries_pixels(
    world: &World<'_>,
    cs: &SmallMapColourScheme,
    show_heightmap: bool,
    tile: TileIndex,
    t: TileType,
) -> u32 {
    let base = if show_heightmap {
        cs.height_colours[world.tile_height(tile).cast_unsigned() as usize]
    } else {
        cs.default_colour
    };
    apply_mask(
        base,
        &SMALLMAP_VEHICLES_ANDOR[usize::from(t.to_underlying())],
    )
}

/// `GetSmallMapRoutesPixels`: return the colour a tile would be displayed with in mode "Routes".
#[inline]
fn get_small_map_routes_pixels(
    world: &World<'_>,
    cs: &SmallMapColourScheme,
    tile: TileIndex,
    t: TileType,
) -> u32 {
    let t_idx = usize::from(t.to_underlying());
    match t {
        TileType::MP_STATION => match world.get_station_type(tile) {
            StationType::Rail => mkcolour_xxxx(PC_VERY_DARK_BROWN),
            StationType::Airport => mkcolour_xxxx(PC_RED),
            StationType::Truck => mkcolour_xxxx(PC_ORANGE),
            StationType::Bus => mkcolour_xxxx(PC_YELLOW),
            StationType::Dock => mkcolour_xxxx(PC_LIGHT_BLUE),
            _ => MKCOLOUR_FFFF,
        },
        TileType::MP_RAILWAY => {
            let andor = AndOr {
                mor: mkcolour_0xx0(get_rail_type_info(world.get_rail_type(tile)).map_colour()),
                mand: SMALLMAP_CONTOURS_ANDOR[t_idx].mand,
            };
            apply_mask(cs.default_colour, &andor)
        }
        TileType::MP_ROAD => {
            let rt = world.get_road_type_road(tile);
            let rt = if rt == RoadType::INVALID_ROADTYPE {
                world.get_road_type_tram(tile)
            } else {
                rt
            };
            let rti = get_road_type_info(rt);
            let andor = AndOr {
                mor: mkcolour_0xx0(rti.map_colour()),
                mand: SMALLMAP_CONTOURS_ANDOR[t_idx].mand,
            };
            apply_mask(cs.default_colour, &andor)
        }
        _ => {
            // Ground colour
            apply_mask(cs.default_colour, &SMALLMAP_CONTOURS_ANDOR[t_idx])
        }
    }
}

/// `GetSmallMapLinkStatsPixels`: return the colour a tile would be displayed with in mode "link stats".
#[inline]
fn get_small_map_link_stats_pixels(
    world: &World<'_>,
    cs: &SmallMapColourScheme,
    show_heightmap: bool,
    tile: TileIndex,
    t: TileType,
) -> u32 {
    if show_heightmap {
        get_small_map_contours_pixels(world, cs, tile, t)
    } else {
        get_small_map_routes_pixels(world, cs, tile, t)
    }
}

/// `GetSmallMapVegetationPixels`: return the colour a tile would be displayed with in mode "Vegetation".
#[inline]
fn get_small_map_vegetation_pixels(
    world: &World<'_>,
    landscape: LandscapeType,
    tile: TileIndex,
    t: TileType,
) -> u32 {
    match t {
        TileType::MP_CLEAR => {
            let clear = ClearTile::new(world, tile);
            if clear.get_clear_ground() == ClearGround::CLEAR_GRASS {
                if clear.get_clear_density() < 3 {
                    return mkcolour_xxxx(PC_BARE_LAND);
                }
                if world.get_tropic_zone(tile) == TropicZone::TROPICZONE_RAINFOREST {
                    return mkcolour_xxxx(PC_RAINFOREST);
                }
            }
            let ground = if clear.is_snow_tile() {
                ClearGround::CLEAR_SNOW
            } else {
                clear.get_clear_ground()
            };
            VEGETATION_CLEAR_BITS[usize::from(ground.to_underlying())]
        }
        TileType::MP_INDUSTRY => {
            if is_tile_forest_industry_in(world, tile) {
                mkcolour_xxxx(PC_GREEN)
            } else {
                mkcolour_xxxx(PC_DARK_RED)
            }
        }
        TileType::MP_TREES => {
            let tree_ground = world.get_tree_ground(tile);
            if tree_ground == TreeGround::TREE_GROUND_SNOW_DESERT
                || tree_ground == TreeGround::TREE_GROUND_ROUGH_SNOW
            {
                if landscape == LandscapeType::Arctic {
                    return mkcolour_xyyx(PC_LIGHT_BLUE, PC_TREES);
                }
                return mkcolour_xyyx(PC_ORANGE, PC_TREES);
            }
            if world.get_tropic_zone(tile) == TropicZone::TROPICZONE_RAINFOREST {
                mkcolour_xyyx(PC_RAINFOREST, PC_TREES)
            } else {
                mkcolour_xyyx(PC_GRASS_LAND, PC_TREES)
            }
        }
        _ => apply_mask(
            mkcolour_xxxx(PC_GRASS_LAND),
            &SMALLMAP_VEHICLES_ANDOR[usize::from(t.to_underlying())],
        ),
    }
}

/// Core logic of `GetSmallMapOwnerPixels` using already-resolved `world`, `state`, and `cs`.
#[inline]
fn get_small_map_owner_pixels_in(
    world: &World<'_>,
    state: &SmallMapState,
    cs: &SmallMapColourScheme,
    tile: TileIndex,
    t: TileType,
    include_heightmap: IncludeHeightmap,
) -> u32 {
    let o: Owner = match t {
        TileType::MP_VOID => return mkcolour_xxxx(PC_BLACK),
        TileType::MP_INDUSTRY => return mkcolour_xxxx(PC_DARK_GREY),
        TileType::MP_HOUSE => return mkcolour_xxxx(PC_DARK_RED),
        TileType::MP_ROAD => {
            let rtt = if world.get_road_type_road(tile) == RoadType::INVALID_ROADTYPE {
                RoadTramType::RTT_TRAM
            } else {
                RoadTramType::RTT_ROAD
            };
            world.get_road_owner(tile, rtt)
        }
        _ => world.owner(tile),
    };

    if (o.base() < MAX_COMPANIES
        && !state.legend_land_owners[state.company_to_list_pos[usize::from(o.base())] as usize]
            .show_on_map)
        || o == CompanyID::OWNER_NONE
        || o == CompanyID::OWNER_WATER
    {
        if t == TileType::MP_WATER {
            return mkcolour_xxxx(PC_WATER);
        }
        let use_heightmap = (include_heightmap == IncludeHeightmap::IfEnabled
            && state.show_heightmap)
            || include_heightmap == IncludeHeightmap::Always;
        return if use_heightmap {
            cs.height_colours[world.tile_height(tile).cast_unsigned() as usize]
        } else {
            cs.default_colour
        };
    } else if o == CompanyID::OWNER_TOWN {
        return mkcolour_xxxx(PC_DARK_RED);
    }

    mkcolour_xxxx(
        state.legend_land_owners[state.company_to_list_pos[usize::from(o.base())] as usize].colour,
    )
}

/// `GetSmallMapOwnerPixels`: return the colour a tile would be displayed with in mode "Owner".
///
/// If `include_heightmap` is [`IncludeHeightmap::Never`], the return value can safely be used as
/// a palette colour (by masking it to a `u8`).
pub(crate) fn get_small_map_owner_pixels(
    world: &World<'_>,
    tile: TileIndex,
    t: TileType,
    include_heightmap: IncludeHeightmap,
) -> u32 {
    let land_colour = usize::from(settings_client().gui.smallmap_land_colour.get());
    with_state(|state| {
        let cs = &state.heightmap_schemes[land_colour];
        get_small_map_owner_pixels_in(world, state, cs, tile, t, include_heightmap)
    })
}

/// Read `GetIndustryByTile(tile)->type` via one field-sized load.
#[expect(unsafe_code, reason = "one field-sized load of a live industry")]
#[inline]
fn industry_type_by_tile(world: &World<'_>, tile: TileIndex) -> IndustryType {
    let ind = crate::industry::record::get_by_tile(&world.types, tile);
    // SAFETY: `tile` is `MP_INDUSTRY` under the game-state mutex; `ind` is live.
    read_field!(ind, r#type)
}

/// Context held constant across the entire `draw_small_map_tiles` call.
struct TileDrawContext<'a> {
    world: &'a World<'a>,
    state: &'a SmallMapState,
    cs: &'a SmallMapColourScheme,
    landscape: LandscapeType,
    map_type: SmallMapType,
    blitter: &'static dyn Blitter,
    screen_dst_ptr: *mut c_void,
    dst_ptr_abs_end: *mut c_void,
    min_xy: u32,
    max_x: u32,
    max_y: u32,
    map: Map,
    map_size: u32,
    zoom: u32,
}

/// Per-column parameters for `draw_small_map_column`.
struct ColumnParams {
    dst: *mut c_void,
    xc: u32,
    yc: u32,
    pitch: i32,
    reps: i32,
    start_pos: i32,
    end_pos: i32,
}

/// `SmallMapWindow::GetTileColours`: decide which colours to show to the user for a group of tiles.
fn get_tile_colours(ctx: &TileDrawContext<'_>, ta: TileArea) -> u32 {
    let mut importance = 0_u8;
    let mut tile = TileIndex::INVALID_TILE; // Position of the most important tile.
    let mut et = TileType::MP_VOID; // Effective tile type at that position.

    for ti in ta.tiles(ctx.map) {
        let mut ttype = ctx.world.kind(ti);

        match ttype {
            TileType::MP_TUNNELBRIDGE => {
                ttype = match ctx.world.get_tunnel_bridge_transport_type(ti) {
                    TransportType::TRANSPORT_RAIL => TileType::MP_RAILWAY,
                    TransportType::TRANSPORT_ROAD => TileType::MP_ROAD,
                    _ => TileType::MP_WATER,
                };
            }
            TileType::MP_INDUSTRY if ctx.map_type == SmallMapType::SMT_INDUSTRY => {
                // Special handling of industries while in "Industries" smallmap view.
                // If industry is allowed to be seen, use its colour on the map.
                // This has the highest priority above any value in _tiletype_importance.
                let ind_type = industry_type_by_tile(ctx.world, ti);
                let pos = ctx.state.industry_to_list_pos[usize::from(ind_type.base())] as usize;
                if ctx.state.legend_from_industries[pos].show_on_map {
                    if ind_type == ctx.state.highlight.ind_type {
                        if ctx.state.highlight.state {
                            return mkcolour_xxxx(PC_WHITE);
                        }
                    } else {
                        return u32::from(IndustrySpecRef::get(ind_type).map_colour())
                            * 0x0101_0101;
                    }
                }
                // Otherwise make it disappear
                ttype = if ctx.world.is_tile_on_water(ti) {
                    TileType::MP_WATER
                } else {
                    TileType::MP_CLEAR
                };
            }
            _ => {}
        }

        let ti_imp = TILETYPE_IMPORTANCE[usize::from(ttype.to_underlying())];
        if ti_imp > importance {
            importance = ti_imp;
            tile = ti;
            et = ttype;
        }
    }

    match ctx.map_type {
        SmallMapType::SMT_CONTOUR => get_small_map_contours_pixels(ctx.world, ctx.cs, tile, et),
        SmallMapType::SMT_VEHICLES => get_small_map_vehicles_pixels(ctx.cs, et),
        SmallMapType::SMT_INDUSTRY => {
            get_small_map_industries_pixels(ctx.world, ctx.cs, ctx.state.show_heightmap, tile, et)
        }
        SmallMapType::SMT_LINKSTATS => {
            get_small_map_link_stats_pixels(ctx.world, ctx.cs, ctx.state.show_heightmap, tile, et)
        }
        SmallMapType::SMT_ROUTES => get_small_map_routes_pixels(ctx.world, ctx.cs, tile, et),
        SmallMapType::SMT_VEGETATION => {
            get_small_map_vegetation_pixels(ctx.world, ctx.landscape, tile, et)
        }
        SmallMapType::SMT_OWNER => get_small_map_owner_pixels_in(
            ctx.world,
            ctx.state,
            ctx.cs,
            tile,
            et,
            IncludeHeightmap::IfEnabled,
        ),
        _ => not_reached(),
    }
}

/// `SmallMapWindow::DrawSmallMapColumn`: draws one column of tiles of the small map onto the
/// screen buffer, skipping the shifted rows in between.
#[expect(
    clippy::cast_possible_truncation,
    reason = "zoom is in 1..=8 (fits in u16)"
)]
fn draw_small_map_column(ctx: &TileDrawContext<'_>, col: &ColumnParams) {
    let mut dst = col.dst;
    let mut xc = col.xc;
    let mut yc = col.yc;

    for _ in 0..col.reps {
        // Check if the tile (xc,yc) is within the map range
        // Check if the dst pointer points to a pixel inside the screen buffer
        if xc < ctx.max_x
            && yc < ctx.max_y
            && dst >= ctx.screen_dst_ptr
            && dst < ctx.dst_ptr_abs_end
        {
            // Construct tilearea covered by (xc, yc, xc + zoom, yc + zoom) within min_xy limits.
            let ta = if ctx.min_xy == 1 && (xc == 0 || yc == 0) {
                if ctx.zoom == 1 {
                    None // The tile area is empty, don't draw anything.
                } else {
                    Some(TileArea {
                        tile: ctx.map.tile_xy(ctx.min_xy.max(xc), ctx.min_xy.max(yc)),
                        w: (ctx.zoom - u32::from(xc == 0)) as u16,
                        h: (ctx.zoom - u32::from(yc == 0)) as u16,
                    })
                }
            } else {
                Some(TileArea {
                    tile: ctx.map.tile_xy(xc, yc),
                    w: ctx.zoom as u16,
                    h: ctx.zoom as u16,
                })
            };

            if let Some(mut ta) = ta {
                ta.clamp_to_map(ctx.map, ctx.map_size); // Clamp to map boundaries (may contain MP_VOID tiles!).

                let val = get_tile_colours(ctx, ta);
                let val8 = val.to_ne_bytes();
                for (idx, _pos) in
                    (0_i32.max(-col.start_pos)..).zip(0_i32.max(col.start_pos)..col.end_pos)
                {
                    ctx.blitter.set_pixel(
                        dst,
                        idx,
                        0,
                        PixelColour {
                            p: val8[idx.cast_unsigned() as usize],
                        },
                    );
                }
            }
        }

        // Switch to next tile in the column
        xc = xc.wrapping_add(ctx.zoom);
        yc = yc.wrapping_add(ctx.zoom);
        dst = ctx.blitter.move_to(dst, col.pitch, 0);
    }
}

/// Draw all tile columns of the smallmap into `dpi` (`SmallMapWindow::DrawSmallMap` tile pass).
#[expect(unsafe_code, reason = "field-sized reads of _screen for bounds checks")]
pub fn draw_small_map_tiles(dpi: &DrawPixelInfo, map_type: SmallMapType, view: SmallMapView) {
    let blitter = current_blitter();
    let screen = screen_address();
    // SAFETY: `_screen` is the process-wide screen DPI under `blitter.rs`'s contract.
    let screen_dst_ptr = read_field!(screen, dst_ptr);
    let screen_height = read_field!(screen, height);
    let dst_ptr_abs_end = blitter.move_to(screen_dst_ptr, 0, screen_height);

    let world = World::new(shared());
    let map = world.dimensions;
    let map_size = world.types.count();
    let max_x = map.max_x();
    let max_y = Map::max_y(world.size_y());
    let min_xy = u32::from(settings_game().construction.freeform_edges.get());
    let landscape = settings_game().game_creation.landscape.get();
    let land_colour = usize::from(settings_client().gui.smallmap_land_colour.get());

    // Which tile is displayed at (dpi->left, dpi->top)?
    let (tile, dx) = pixel_to_tile(view, dpi.left, dpi.top, true);
    let mut tile_x = (view.scroll_x / TILE_SIZE_I32).wrapping_add(tile.x);
    let mut tile_y = (view.scroll_y / TILE_SIZE_I32).wrapping_add(tile.y);

    let mut ptr = blitter.move_to(dpi.dst_ptr, -dx - 4, 0);
    let mut x = -dx - 4;
    let mut y = 0_i32;

    with_state(|state| {
        let cs = &state.heightmap_schemes[land_colour];
        let ctx = TileDrawContext {
            world: &world,
            state,
            cs,
            landscape,
            map_type,
            blitter,
            screen_dst_ptr,
            dst_ptr_abs_end,
            min_xy,
            max_x,
            max_y,
            map,
            map_size,
            zoom: view.zoom.cast_unsigned(),
        };

        loop {
            // Distance from left edge
            if x >= -3 {
                if x >= dpi.width {
                    break; // Exit the loop.
                }

                let end_pos = dpi.width.min(x + 4);
                let reps = (dpi.height - y + 1) / 2; // Number of lines.
                if reps > 0 {
                    draw_small_map_column(
                        &ctx,
                        &ColumnParams {
                            dst: ptr,
                            xc: tile_x.cast_unsigned(),
                            yc: tile_y.cast_unsigned(),
                            pitch: dpi.pitch.wrapping_mul(2),
                            reps,
                            start_pos: x,
                            end_pos,
                        },
                    );
                }
            }

            if y == 0 {
                tile_y = tile_y.wrapping_add(view.zoom);
                y += 1;
                ptr = blitter.move_to(ptr, 0, 1);
            } else {
                tile_x = tile_x.wrapping_sub(view.zoom);
                y -= 1;
                ptr = blitter.move_to(ptr, 0, -1);
            }
            ptr = blitter.move_to(ptr, 2, 0);
            x += 2;
        }
    });
}

/// `SmallMapWindow::DrawVehicles`: adds vehicles to the smallmap.
pub fn draw_small_map_vehicles(dpi: &DrawPixelInfo, map_type: SmallMapType, view: SmallMapView) {
    let blitter = current_blitter();
    let hidden_or_unclickable = VehStates::from_element(VehState::Hidden)
        .with(VehStates::from_element(VehState::Unclickable));
    for v in vehicles(shared()) {
        let vtype = v.r#type();
        if vtype == VehicleType::VEH_EFFECT {
            continue;
        }
        if v.vehstatus().any(hidden_or_unclickable) {
            continue;
        }

        // Remap into flat coordinates.
        let pt = remap_tile(view, v.x_pos() / TILE_SIZE_I32, v.y_pos() / TILE_SIZE_I32);

        let y = pt.y.wrapping_sub(dpi.top);
        if !is_inside_mm(
            y.cast_unsigned() as usize,
            0,
            dpi.height.cast_unsigned() as usize,
        ) {
            continue; // y is out of bounds.
        }

        let mut skip = false; // Default is to draw both pixels.
        let mut x =
            pt.x.wrapping_sub(view.subscroll)
                .wrapping_sub(3)
                .wrapping_sub(dpi.left); // Offset X coordinate.
        if x < 0 {
            // if x+1 is 0, that means we're on the very left edge,
            // and should thus only draw a single pixel
            x = x.wrapping_add(1);
            if x != 0 {
                continue;
            }
            skip = true;
        } else if x >= dpi.width.wrapping_sub(1) {
            // Check if we're at the very right edge, and if so draw only a single pixel
            if x != dpi.width.wrapping_sub(1) {
                continue;
            }
            skip = true;
        }

        // Calculate pointer to pixel and the colour
        let colour = if map_type == SmallMapType::SMT_VEHICLES {
            VEHICLE_TYPE_COLOURS[usize::from(vtype.to_underlying())]
        } else {
            PC_WHITE
        };

        // And draw either one or two pixels depending on clipping
        blitter.set_pixel(dpi.dst_ptr, x, y, colour);
        if !skip {
            blitter.set_pixel(dpi.dst_ptr, x.wrapping_add(1), y, colour);
        }
    }
}

/// `SmallMapWindow::SmallmapRemapCoords`.
#[must_use]
pub const fn smallmap_remap_coords(x: i32, y: i32) -> Point {
    Point {
        x: y.wrapping_sub(x).wrapping_mul(2),
        y: y.wrapping_add(x),
    }
}

/// `SmallMapWindow::RemapTile`: remap tile to location on this smallmap.
#[must_use]
pub const fn remap_tile(view: SmallMapView, tile_x: i32, tile_y: i32) -> Point {
    let mut x_offset = tile_x.wrapping_sub(view.scroll_x / TILE_SIZE_I32);
    let mut y_offset = tile_y.wrapping_sub(view.scroll_y / TILE_SIZE_I32);

    if view.zoom == 1 {
        return smallmap_remap_coords(x_offset, y_offset);
    }

    // For negative offsets, round towards -inf.
    if x_offset < 0 {
        x_offset = x_offset.wrapping_sub(view.zoom - 1);
    }
    if y_offset < 0 {
        y_offset = y_offset.wrapping_sub(view.zoom - 1);
    }

    smallmap_remap_coords(x_offset / view.zoom, y_offset / view.zoom)
}

/// `SmallMapWindow::PixelToTile`: determine the tile relative to the base tile of the smallmap,
/// and the pixel position (`0..3`) at that tile for a point in the smallmap.
#[must_use]
pub const fn pixel_to_tile(
    view: SmallMapView,
    mut px: i32,
    py: i32,
    add_sub: bool,
) -> (Point, i32) {
    if add_sub {
        px = px.wrapping_add(view.subscroll); // Total horizontal offset.
    }

    // For each two rows down, add a x and a y tile, and
    // For each four pixels to the right, move a tile to the right.
    let mut pt = Point {
        x: (py >> 1).wrapping_sub(px >> 2).wrapping_mul(view.zoom),
        y: (py >> 1).wrapping_add(px >> 2).wrapping_mul(view.zoom),
    };
    px &= 3;

    if (py & 1) != 0 {
        // Odd number of rows, handle the 2 pixel shift.
        if px < 2 {
            pt.x = pt.x.wrapping_add(view.zoom);
            px += 2;
        } else {
            pt.y = pt.y.wrapping_add(view.zoom);
            px -= 2;
        }
    }

    (pt, px)
}

/// `SmallMapWindow::ComputeScroll`: compute base parameters `(scroll_x, scroll_y)` and `subscroll`
/// such that tile `(tx, ty)` starts at pixel `(x, y)`.
#[must_use]
pub fn compute_scroll(zoom: i32, mut tx: i32, mut ty: i32, x: i32, y: i32) -> (Point, i32) {
    native_assert!(x >= 0 && y >= 0);

    let dummy = SmallMapView {
        scroll_x: 0,
        scroll_y: 0,
        subscroll: 0,
        zoom,
    };
    let (tile_xy, new_sub) = pixel_to_tile(dummy, x, y, false);
    tx = tx.wrapping_sub(tile_xy.x);
    ty = ty.wrapping_sub(tile_xy.y);

    if new_sub == 0 {
        (
            Point {
                x: tx.wrapping_add(zoom).wrapping_mul(TILE_SIZE_I32),
                y: ty.wrapping_sub(zoom).wrapping_mul(TILE_SIZE_I32),
            },
            0,
        )
    } else {
        let two_zoom = zoom.wrapping_mul(2);
        (
            Point {
                x: tx.wrapping_add(two_zoom).wrapping_mul(TILE_SIZE_I32),
                y: ty.wrapping_sub(two_zoom).wrapping_mul(TILE_SIZE_I32),
            },
            4 - new_sub,
        )
    }
}

/// `SmallMapWindow::GetPositionOnLegend`: determine the legend item index under `pt`, or `-1`
/// if outside the legend rows.
#[must_use]
pub const fn get_position_on_legend(pt: Point, geom: &LegendGeometry) -> i32 {
    // Signed i32 division before cast to u32 matches original `int / int` assigned to `uint`:
    // e.g. with 1 px top padding, `pt.y == pos.y` gives `-1 / row_height == 0` (row 0).
    let line = (pt
        .y
        .wrapping_sub(geom.pos.y)
        .wrapping_sub(geom.framerect_top)
        / geom.row_height)
        .cast_unsigned();
    if line >= geom.number_of_rows {
        return -1;
    }

    let mut x = pt.x.wrapping_sub(geom.pos.x);
    if geom.rtl {
        x = geom.current_x.cast_signed().wrapping_sub(x);
    }
    // Unsigned u32 division matches original `(int) / uint column_width`.
    let column = x.wrapping_sub(geom.framerect_left).cast_unsigned() / geom.column_width;

    column
        .wrapping_mul(geom.number_of_rows)
        .wrapping_add(line)
        .cast_signed()
}

/// `SmallMapWindow::map_type`.
#[must_use]
pub fn smallmap_map_type() -> SmallMapType {
    with_state(|state| state.map_type)
}

/// Set `SmallMapWindow::map_type`.
pub fn set_smallmap_map_type(map_type: SmallMapType) {
    with_state(|state| state.map_type = map_type);
}

/// `SmallMapWindow::show_towns`.
#[must_use]
pub fn smallmap_show_towns() -> bool {
    with_state(|state| state.show_towns)
}

/// Set `SmallMapWindow::show_towns`.
pub fn set_smallmap_show_towns(show: bool) {
    with_state(|state| state.show_towns = show);
}

/// `SmallMapWindow::show_ind_names`.
#[must_use]
pub fn smallmap_show_ind_names() -> bool {
    with_state(|state| state.show_ind_names)
}

/// Set `SmallMapWindow::show_ind_names`.
pub fn set_smallmap_show_ind_names(show: bool) {
    with_state(|state| state.show_ind_names = show);
}

/// `_smallmap_show_heightmap`.
#[must_use]
pub fn smallmap_show_heightmap() -> bool {
    with_state(|state| state.show_heightmap)
}

/// Set `_smallmap_show_heightmap`.
pub fn set_smallmap_show_heightmap(show: bool) {
    with_state(|state| state.show_heightmap = show);
}

/// `_smallmap_industry_highlight`.
#[must_use]
pub fn smallmap_industry_highlight() -> IndustryType {
    with_state(|state| state.highlight.ind_type)
}

/// Set `_smallmap_industry_highlight`.
pub fn set_smallmap_industry_highlight(ind: IndustryType) {
    with_state(|state| state.highlight.ind_type = ind);
}

/// `_smallmap_industry_highlight_state`.
#[must_use]
pub fn smallmap_industry_highlight_state() -> bool {
    with_state(|state| state.highlight.state)
}

/// Set `_smallmap_industry_highlight_state`.
pub fn set_smallmap_industry_highlight_state(active: bool) {
    with_state(|state| state.highlight.state = active);
}

/// Toggle `_smallmap_industry_highlight_state`.
pub fn toggle_smallmap_industry_highlight_state() {
    with_state(|state| state.highlight.state = !state.highlight.state);
}

/// `_smallmap_industry_count`.
#[must_use]
pub fn smallmap_industry_count() -> i32 {
    with_state(|state| state.industry_count)
}

/// `_smallmap_company_count`.
#[must_use]
pub fn smallmap_company_count() -> i32 {
    with_state(|state| state.company_count)
}

/// `_smallmap_cargo_count`.
#[must_use]
pub fn smallmap_cargo_count() -> i32 {
    with_state(|state| state.cargo_count)
}

/// Read one entry from `_legend_table[map_type][index]`.
#[must_use]
pub fn smallmap_legend_entry(map_type: SmallMapType, index: usize) -> LegendAndColour {
    with_state(|state| state.legend_slice(map_type)[index])
}

/// Read `_legend_from_industries[_industry_to_list_pos[ind]]`.
#[must_use]
pub fn smallmap_industry_legend_for_type(ind: IndustryType) -> LegendAndColour {
    with_state(|state| {
        let pos = state.industry_to_list_pos[usize::from(ind.base())] as usize;
        state.legend_from_industries[pos]
    })
}

/// Read `_industry_to_name_string_width[ind]`.
#[must_use]
pub fn smallmap_industry_name_width(ind: IndustryType) -> u16 {
    with_state(|state| state.industry_to_name_string_width[usize::from(ind.base())])
}

/// Store `_industry_to_name_string_width[ind] = width`.
pub fn set_smallmap_industry_name_width(ind: IndustryType, width: u16) {
    with_state(|state| state.industry_to_name_string_width[usize::from(ind.base())] = width);
}

/// Clear `_industry_to_name_string_width` (`std::fill(..., 0)`).
pub fn clear_industry_name_string_widths() {
    with_state(|state| state.industry_to_name_string_width.fill(0));
}

/// `SmallMapWindow::SelectLegendItem` state update (without `BreakIndustryChainLink`).
pub fn select_legend_item(
    map_type: SmallMapType,
    click_pos: usize,
    end_legend_item: usize,
    begin_legend_item: usize,
    ctrl_pressed: bool,
) {
    with_state(|state| {
        let legend: &mut [LegendAndColour] = match map_type {
            SmallMapType::SMT_INDUSTRY => &mut state.legend_from_industries,
            SmallMapType::SMT_LINKSTATS => &mut state.legend_linkstats,
            SmallMapType::SMT_OWNER => &mut state.legend_land_owners,
            _ => not_reached(),
        };

        if ctrl_pressed {
            // Disable all, except the clicked one
            let mut changes = false;
            for (i, item) in legend
                .iter_mut()
                .enumerate()
                .take(end_legend_item)
                .skip(begin_legend_item)
            {
                let new_state = i == click_pos;
                if item.show_on_map != new_state {
                    changes = true;
                    item.show_on_map = new_state;
                }
            }
            if !changes {
                // Nothing changed? Then show all (again).
                for item in &mut legend[begin_legend_item..end_legend_item] {
                    item.show_on_map = true;
                }
            }
        } else {
            legend[click_pos].show_on_map = !legend[click_pos].show_on_map;
        }
    });
}

/// `WID_SM_ENABLE_ALL` / `WID_SM_DISABLE_ALL`: set `show_on_map` for every toggleable entry in
/// `map_type`'s legend.
pub fn set_all_legend_items(map_type: SmallMapType, show: bool) {
    with_state(|state| {
        let slice: &mut [LegendAndColour] = match map_type {
            SmallMapType::SMT_INDUSTRY => &mut state.legend_from_industries,
            SmallMapType::SMT_OWNER => &mut state.legend_land_owners[NUM_NO_COMPANY_ENTRIES..],
            SmallMapType::SMT_LINKSTATS => &mut state.legend_linkstats,
            _ => not_reached(),
        };
        for tbl in slice {
            if tbl.end || tbl.legend == STR_LINKGRAPH_LEGEND_UNUSED {
                break;
            }
            tbl.show_on_map = show;
        }
    });
}

/// `OnInvalidateData(0)`: sync `_legend_from_industries` visibility with `_displayed_industries`.
pub fn sync_displayed_industries() {
    with_state(|state| {
        let count = state.industry_count.cast_unsigned() as usize;
        for tbl in &mut state.legend_from_industries[..count] {
            tbl.show_on_map = is_displayed_industry(tbl.r#type);
        }
    });
}

/// `SmallMapWindow::SetOverlayCargoMask`: build the `CargoTypes` mask from `_legend_linkstats`.
#[must_use]
pub fn overlay_cargo_mask_from_legend() -> CargoTypes {
    with_state(|state| {
        let count = state.cargo_count.cast_unsigned() as usize;
        let mut cargo_mask = CargoTypes::from_base(0);
        for tbl in &state.legend_linkstats[..count] {
            if tbl.show_on_map {
                cargo_mask.set_bit(CargoType::from_base(tbl.r#type.base()));
            }
        }
        cargo_mask
    })
}

/// Test reader for the rebuilt owner legend (`company::tests` and `company_identity::tests`).
#[cfg(test)]
pub(crate) fn owner_legend_entries() -> Vec<(CompanyID, PixelColour)> {
    with_state(|state| {
        let count = state.company_count.cast_unsigned() as usize;
        state.legend_land_owners[NUM_NO_COMPANY_ENTRIES..count]
            .iter()
            .map(|e| (e.company, e.colour))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::heightmap_colours::mkcolour_x00x;

    #[test]
    fn mkcolour_and_apply_mask_bytes() {
        let c = u32::to_le(0x1122_3344);
        assert_eq!(c.to_ne_bytes(), [0x44, 0x33, 0x22, 0x11]);
        assert_eq!(GREEN_MAP_HEIGHTS[0].to_ne_bytes(), [0x58, 0x59, 0x59, 0x59]);
        assert_eq!(mkcolour_xxxx(PC_WHITE).to_ne_bytes(), [PC_WHITE.p; 4]);
        assert_eq!(
            mkcolour_0xx0(PC_GREY).to_ne_bytes(),
            [0x00, PC_GREY.p, PC_GREY.p, 0x00]
        );
        assert_eq!(
            mkcolour_x00x(PC_ORANGE).to_ne_bytes(),
            [PC_ORANGE.p, 0x00, 0x00, PC_ORANGE.p]
        );
        assert_eq!(
            mkcolour_xyyx(PC_ORANGE, PC_TREES).to_ne_bytes(),
            [PC_ORANGE.p, PC_TREES.p, PC_TREES.p, PC_ORANGE.p]
        );
        assert_eq!(MKCOLOUR_FFFF.to_ne_bytes(), [0xFF; 4]);
        assert_ne!(MKCOLOUR_FFFF, mkcolour_xxxx(PC_WHITE));

        let masked = apply_mask(
            mkcolour_xxxx(PC_GRASS_LAND),
            &SMALLMAP_CONTOURS_ANDOR[usize::from(TileType::MP_ROAD.to_underlying())],
        );
        assert_eq!(
            masked.to_ne_bytes(),
            [PC_GRASS_LAND.p, PC_BLACK.p, PC_BLACK.p, PC_GRASS_LAND.p]
        );
    }

    #[test]
    fn smallmap_remap_coords_and_remap_tile_all_zooms() {
        assert_eq!(smallmap_remap_coords(0, 0), Point { x: 0, y: 0 });
        assert_eq!(smallmap_remap_coords(3, 5), Point { x: 4, y: 8 });
        assert_eq!(smallmap_remap_coords(5, 3), Point { x: -4, y: 8 });

        // Truncating division on negative scroll_x/scroll_y: -1 / 16 == 0 (not -1).
        let neg_view = SmallMapView {
            scroll_x: -1,
            scroll_y: -15,
            subscroll: 0,
            zoom: 1,
        };
        assert_eq!(remap_tile(neg_view, 0, 0), Point { x: 0, y: 0 });

        // Negative offsets at zoom > 1 round towards -inf.
        for zoom in [1, 2, 4, 6, 8] {
            let view = SmallMapView {
                scroll_x: 10 * TILE_SIZE_I32,
                scroll_y: 20 * TILE_SIZE_I32,
                subscroll: 0,
                zoom,
            };
            // Tile (9, 19) has offset (-1, -1) -> rounded to (-1, -1) for every zoom >= 1.
            assert_eq!(remap_tile(view, 9, 19), smallmap_remap_coords(-1, -1));
            // Tile (10 - zoom, 20 - zoom) has offset (-zoom, -zoom) -> (-1, -1) for zoom == 1,
            // and (-zoom - (zoom - 1)) / zoom == -1 for zoom > 1 too.
            assert_eq!(
                remap_tile(view, 10 - zoom, 20 - zoom),
                smallmap_remap_coords(-1, -1)
            );
            // Offset (-zoom - 1, 0) -> (-2, 0) for zoom > 1.
            if zoom > 1 {
                assert_eq!(
                    remap_tile(view, 10 - zoom - 1, 20),
                    smallmap_remap_coords(-2, 0)
                );
            }
        }
    }

    #[test]
    fn pixel_to_tile_and_compute_scroll_round_trip() {
        for zoom in [1, 2, 4, 6, 8] {
            for py in [0, 1, 2, 3, 17, 18] {
                for px in [0, 1, 2, 3, 4, 5, 6, 7, 25] {
                    let (scroll, subscroll) = compute_scroll(zoom, 40, 60, px, py);
                    assert!((0..4).contains(&subscroll));
                    let view = SmallMapView {
                        scroll_x: scroll.x,
                        scroll_y: scroll.y,
                        subscroll,
                        zoom,
                    };
                    let (rel, sub_out) = pixel_to_tile(view, px, py, true);
                    assert_eq!(sub_out, 0);
                    let tx = scroll.x / TILE_SIZE_I32 + rel.x;
                    let ty = scroll.y / TILE_SIZE_I32 + rel.y;
                    // ComputeScroll places tile (40, 60) at pixel (px, py) with a 1-zoom base
                    // offset in both cases (subscroll == 0 and subscroll != 0).
                    assert_eq!((tx - 40, ty - 60), (zoom, -zoom));
                }
            }
        }
    }

    #[test]
    fn build_land_legend_all_brackets_and_empty_early_return() {
        let mut state = SmallMapState::new();
        // Before RebuildColourIndexIfNecessary, height_colours is empty -> early return.
        build_land_legend_in(&mut state, 15, 0);
        assert_eq!(state.legend_land_contours[5].height, 0);
        assert!(!state.legend_land_contours[13].end);

        // Check all 7 delta brackets: <24 (2), <48 (4), <72 (6), <120 (10), <180 (15), <240 (20), <=255 (25).
        let cases: [(u32, u8, usize); 8] = [
            (15, 2, 8),
            (24, 4, 7),
            (48, 6, 9),
            (72, 10, 8),
            (120, 15, 9),
            (180, 20, 10),
            (240, 25, 10),
            (255, 25, 11),
        ];
        for (max_hl, expected_delta, expected_count) in cases {
            rebuild_colour_index_in(&mut state, max_hl.cast_signed(), 0);
            let heights: Vec<u8> = state
                .legend_land_contours
                .iter()
                .take_while(|e| !e.end)
                .filter(|e| e.legend == STR_TINY_BLACK_HEIGHT)
                .map(|e| e.height)
                .collect();
            assert_eq!(heights.len(), expected_count, "max_hl={max_hl}");
            for (k, &h) in heights.iter().enumerate() {
                assert_eq!(
                    h,
                    u8::try_from(k).expect("<= 12") * expected_delta,
                    "max_hl={max_hl} k={k}"
                );
            }
        }
    }

    #[test]
    fn get_position_on_legend_signed_y_and_unsigned_x() {
        let geom = LegendGeometry {
            pos: Point { x: 100, y: 200 },
            current_x: 300,
            framerect_left: 2,
            framerect_top: 1,
            row_height: 10,
            column_width: 100,
            number_of_rows: 6,
            rtl: false,
        };

        // Top 1 px padding: pt.y == pos.y gives (-1 / 10) == 0 -> selects row 0.
        assert_eq!(get_position_on_legend(Point { x: 102, y: 200 }, &geom), 0);
        // One full row above padding: (-10 / 10) == -1 -> u32::MAX >= 6 -> -1.
        assert_eq!(get_position_on_legend(Point { x: 102, y: 191 }, &geom), -1);
        // Row 5, column 1 -> 1 * 6 + 5 = 11.
        assert_eq!(get_position_on_legend(Point { x: 205, y: 251 }, &geom), 11);
        // Row 6 (past end) -> -1.
        assert_eq!(get_position_on_legend(Point { x: 105, y: 261 }, &geom), -1);
        // Left margin (x - framerect_left == -1) wraps in unsigned u32 -> huge column, not 0.
        let left_margin = get_position_on_legend(Point { x: 101, y: 201 }, &geom);
        assert_ne!(left_margin, 0);

        // RTL mirrors x across current_x (300): pt.x = 398 -> x = 298 -> mirrored = 2 -> col 0.
        let rtl_geom = LegendGeometry { rtl: true, ..geom };
        assert_eq!(
            get_position_on_legend(Point { x: 398, y: 201 }, &rtl_geom),
            0
        );
        // pt.x = 295 -> x = 195 -> mirrored = 105 -> (105 - 2) / 100 = col 1, row 2 -> 8.
        assert_eq!(
            get_position_on_legend(Point { x: 295, y: 221 }, &rtl_geom),
            8
        );
    }
}
