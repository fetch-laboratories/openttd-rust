/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `table/sprites.h` identifiers used by simulation.
use crate::gfx_type::{PaletteID, SpriteID};
/// `SPR_MAPGEN_BEGIN`.
pub const SPR_MAPGEN_BEGIN: SpriteID = 4845;

/// `SPR_IMG_QUERY`.
pub const SPR_IMG_QUERY: SpriteID = 723;

/// Extra graphic spritenumbers (`SPR_OPENTTD_BASE`).
pub const SPR_OPENTTD_BASE: SpriteID = 4896;
/// `OPENTTD_SPRITE_COUNT`.
pub const OPENTTD_SPRITE_COUNT: u16 = 192;

/// `SPR_SIGNALS_BASE`.
pub const SPR_SIGNALS_BASE: SpriteID = SPR_OPENTTD_BASE + OPENTTD_SPRITE_COUNT as SpriteID;
/// `PRESIGNAL_SEMAPHORE_AND_PBS_SPRITE_COUNT`.
pub const PRESIGNAL_SEMAPHORE_AND_PBS_SPRITE_COUNT: u16 = 240;

/// `SPR_CANALS_BASE`.
pub const SPR_CANALS_BASE: SpriteID =
    SPR_SIGNALS_BASE + PRESIGNAL_SEMAPHORE_AND_PBS_SPRITE_COUNT as SpriteID;
/// `CANALS_SPRITE_COUNT`.
pub const CANALS_SPRITE_COUNT: u16 = 65;

/// Sprites for the Aqueduct (`SPR_AQUEDUCT_BASE`).
pub const SPR_AQUEDUCT_BASE: SpriteID = SPR_CANALS_BASE + CANALS_SPRITE_COUNT as SpriteID;
/// `AQUEDUCT_SPRITE_COUNT`.
pub const AQUEDUCT_SPRITE_COUNT: u16 = 8;

/// Sprites for 'highlighting' tracks on sloped land (`SPR_TRACKS_FOR_SLOPES_BASE`).
pub const SPR_TRACKS_FOR_SLOPES_BASE: SpriteID =
    SPR_AQUEDUCT_BASE + AQUEDUCT_SPRITE_COUNT as SpriteID;
/// `TRACKS_FOR_SLOPES_SPRITE_COUNT`.
pub const TRACKS_FOR_SLOPES_SPRITE_COUNT: u16 = 12;

/// `SPR_SLOPES_BASE`.
pub const SPR_SLOPES_BASE: SpriteID =
    SPR_TRACKS_FOR_SLOPES_BASE + TRACKS_FOR_SLOPES_SPRITE_COUNT as SpriteID;
/// `NORMAL_FOUNDATION_SPRITE_COUNT`.
pub const NORMAL_FOUNDATION_SPRITE_COUNT: u16 = 74;
/// Halftile foundations (`SPR_HALFTILE_FOUNDATION_BASE`).
pub const SPR_HALFTILE_FOUNDATION_BASE: SpriteID =
    SPR_SLOPES_BASE + NORMAL_FOUNDATION_SPRITE_COUNT as SpriteID;
/// `NORMAL_AND_HALFTILE_FOUNDATION_SPRITE_COUNT`.
pub const NORMAL_AND_HALFTILE_FOUNDATION_SPRITE_COUNT: u16 = 90;

/// `SPR_AUTORAIL_BASE`.
pub const SPR_AUTORAIL_BASE: SpriteID =
    SPR_HALFTILE_FOUNDATION_BASE + NORMAL_AND_HALFTILE_FOUNDATION_SPRITE_COUNT as SpriteID;
/// `AUTORAIL_SPRITE_COUNT`.
pub const AUTORAIL_SPRITE_COUNT: u16 = 55;

/// `SPR_ELRAIL_BASE`.
pub const SPR_ELRAIL_BASE: SpriteID = SPR_AUTORAIL_BASE + AUTORAIL_SPRITE_COUNT as SpriteID;
/// `ELRAIL_SPRITE_COUNT`.
pub const ELRAIL_SPRITE_COUNT: u16 = 48;

/// `SPR_2CCMAP_BASE`.
pub const SPR_2CCMAP_BASE: SpriteID = SPR_ELRAIL_BASE + ELRAIL_SPRITE_COUNT as SpriteID;
/// `TWOCCMAP_SPRITE_COUNT`.
pub const TWOCCMAP_SPRITE_COUNT: u16 = 256;

/// Shore tiles - action 05-0D (`SPR_SHORE_BASE`).
pub const SPR_SHORE_BASE: SpriteID = SPR_2CCMAP_BASE + TWOCCMAP_SPRITE_COUNT as SpriteID;
/// `SHORE_SPRITE_COUNT`.
pub const SHORE_SPRITE_COUNT: u16 = 18;
/// `SPR_ORIGINALSHORE_START`.
pub const SPR_ORIGINALSHORE_START: SpriteID = 4062;
/// `SPR_ORIGINALSHORE_END`.
pub const SPR_ORIGINALSHORE_END: SpriteID = 4069;

/// The sprites used for other airport angles (`SPR_AIRPORTX_BASE`).
pub const SPR_AIRPORTX_BASE: SpriteID = SPR_SHORE_BASE + SHORE_SPRITE_COUNT as SpriteID;
/// `AIRPORTX_SPRITE_COUNT`.
pub const AIRPORTX_SPRITE_COUNT: u16 = 15;

/// Airport preview sprites (`SPR_AIRPORT_PREVIEW_BASE`).
pub const SPR_AIRPORT_PREVIEW_BASE: SpriteID =
    SPR_AIRPORTX_BASE + AIRPORTX_SPRITE_COUNT as SpriteID;
/// `SPR_AIRPORT_PREVIEW_SMALL`.
pub const SPR_AIRPORT_PREVIEW_SMALL: SpriteID = SPR_AIRPORT_PREVIEW_BASE;
/// `SPR_AIRPORT_PREVIEW_LARGE`.
pub const SPR_AIRPORT_PREVIEW_LARGE: SpriteID = SPR_AIRPORT_PREVIEW_BASE + 1;
/// `SPR_AIRPORT_PREVIEW_HELIPORT`.
pub const SPR_AIRPORT_PREVIEW_HELIPORT: SpriteID = SPR_AIRPORT_PREVIEW_BASE + 2;
/// `SPR_AIRPORT_PREVIEW_METROPOLITAN`.
pub const SPR_AIRPORT_PREVIEW_METROPOLITAN: SpriteID = SPR_AIRPORT_PREVIEW_BASE + 3;
/// `SPR_AIRPORT_PREVIEW_INTERNATIONAL`.
pub const SPR_AIRPORT_PREVIEW_INTERNATIONAL: SpriteID = SPR_AIRPORT_PREVIEW_BASE + 4;
/// `SPR_AIRPORT_PREVIEW_COMMUTER`.
pub const SPR_AIRPORT_PREVIEW_COMMUTER: SpriteID = SPR_AIRPORT_PREVIEW_BASE + 5;
/// `SPR_AIRPORT_PREVIEW_HELIDEPOT`.
pub const SPR_AIRPORT_PREVIEW_HELIDEPOT: SpriteID = SPR_AIRPORT_PREVIEW_BASE + 6;
/// `SPR_AIRPORT_PREVIEW_INTERCONTINENTAL`.
pub const SPR_AIRPORT_PREVIEW_INTERCONTINENTAL: SpriteID = SPR_AIRPORT_PREVIEW_BASE + 7;
/// `SPR_AIRPORT_PREVIEW_HELISTATION`.
pub const SPR_AIRPORT_PREVIEW_HELISTATION: SpriteID = SPR_AIRPORT_PREVIEW_BASE + 8;
/// `AIRPORT_PREVIEW_SPRITE_COUNT`.
pub const AIRPORT_PREVIEW_SPRITE_COUNT: u16 = 9;

/// The sprites used for drive-through road stops (`SPR_ROADSTOP_BASE`).
pub const SPR_ROADSTOP_BASE: SpriteID =
    SPR_AIRPORT_PREVIEW_BASE + AIRPORT_PREVIEW_SPRITE_COUNT as SpriteID;
/// `ROADSTOP_SPRITE_COUNT`.
pub const ROADSTOP_SPRITE_COUNT: u16 = 8;

/// Tramway sprites (`SPR_TRAMWAY_BASE`).
pub const SPR_TRAMWAY_BASE: SpriteID = SPR_ROADSTOP_BASE + ROADSTOP_SPRITE_COUNT as SpriteID;
/// `SPR_TRAMWAY_DEPOT_WITH_TRACK`.
pub const SPR_TRAMWAY_DEPOT_WITH_TRACK: SpriteID = SPR_TRAMWAY_BASE + 49;
/// `SPR_TRAMWAY_DEPOT_NO_TRACK`.
pub const SPR_TRAMWAY_DEPOT_NO_TRACK: SpriteID = SPR_TRAMWAY_BASE + 113;
/// `TRAMWAY_SPRITE_COUNT`.
pub const TRAMWAY_SPRITE_COUNT: u16 = 119;

/// One way road sprites (`SPR_ONEWAY_BASE`).
pub const SPR_ONEWAY_BASE: SpriteID = SPR_TRAMWAY_BASE + TRAMWAY_SPRITE_COUNT as SpriteID;
/// `ONEWAY_SLOPE_N_OFFSET`.
pub const ONEWAY_SLOPE_N_OFFSET: u16 = 6;
/// `ONEWAY_SLOPE_S_OFFSET`.
pub const ONEWAY_SLOPE_S_OFFSET: u16 = 12;
/// `ONEWAY_SPRITE_COUNT`.
pub const ONEWAY_SPRITE_COUNT: u16 = 18;

/// Tunnel sprites with grass only for custom railtype tunnel (`SPR_RAILTYPE_TUNNEL_BASE`).
pub const SPR_RAILTYPE_TUNNEL_BASE: SpriteID = SPR_ONEWAY_BASE + ONEWAY_SPRITE_COUNT as SpriteID;
/// `RAILTYPE_TUNNEL_BASE_COUNT`.
pub const RAILTYPE_TUNNEL_BASE_COUNT: u16 = 16;

/// Empty bounding box (`SPR_EMPTY_BOUNDING_BOX`).
pub const SPR_EMPTY_BOUNDING_BOX: SpriteID =
    SPR_RAILTYPE_TUNNEL_BASE + RAILTYPE_TUNNEL_BASE_COUNT as SpriteID;
/// `EMPTY_BOUNDING_BOX_SPRITE_COUNT`.
pub const EMPTY_BOUNDING_BOX_SPRITE_COUNT: u16 = 1;

/// Black palette sprite, needed for painting (`SPR_PALETTE_BASE`).
pub const SPR_PALETTE_BASE: SpriteID =
    SPR_EMPTY_BOUNDING_BOX + EMPTY_BOUNDING_BOX_SPRITE_COUNT as SpriteID;
/// `PALETTE_SPRITE_COUNT`.
pub const PALETTE_SPRITE_COUNT: u16 = 1;

/// Road waypoint sprites (`SPR_ROAD_WAYPOINTS_BASE`).
pub const SPR_ROAD_WAYPOINTS_BASE: SpriteID = SPR_PALETTE_BASE + PALETTE_SPRITE_COUNT as SpriteID;
/// `ROAD_WAYPOINTS_SPRITE_COUNT`.
pub const ROAD_WAYPOINTS_SPRITE_COUNT: u16 = 4;

/// Overlay rocks sprites (`SPR_OVERLAY_ROCKS_BASE`).
pub const SPR_OVERLAY_ROCKS_BASE: SpriteID =
    SPR_ROAD_WAYPOINTS_BASE + ROAD_WAYPOINTS_SPRITE_COUNT as SpriteID;
/// Rock overlays: plain, snow 1, snow 2, snow 3 and full snow (`OVERLAY_ROCKS_SPRITE_COUNT`).
pub const OVERLAY_ROCKS_SPRITE_COUNT: u16 = 19 * 5;

/// Bridge deck sprites (`SPR_BRIDGE_DECKS_BASE`).
pub const SPR_BRIDGE_DECKS_BASE: SpriteID =
    SPR_OVERLAY_ROCKS_BASE + OVERLAY_ROCKS_SPRITE_COUNT as SpriteID;
/// Bridge deck sprites: 6 directions * (3 track types + 1 road type)
/// (`BRIDGE_DECKS_SPRITE_COUNT`).
pub const BRIDGE_DECKS_SPRITE_COUNT: u16 = 6 * 4;

/// `SPR_ROAD_DEPOT`.
pub const SPR_ROAD_DEPOT: SpriteID = 1408;
/// `SPR_FLAT_GRASS_TILE`.
pub const SPR_FLAT_GRASS_TILE: SpriteID = 3981;
/// `PAL_NONE`.
pub const PAL_NONE: PaletteID = 0;
/// Sets bridge or structure to brown (e.g. cantilever bridge) (`PALETTE_TO_STRUCT_BROWN`).
pub const PALETTE_TO_STRUCT_BROWN: PaletteID = 796;
/// Sets bridge or structure to red (e.g. concrete and cantilever bridge) (`PALETTE_TO_STRUCT_RED`).
pub const PALETTE_TO_STRUCT_RED: PaletteID = 798;
/// Sets the suspension bridge to concrete, also other structures use it (`PALETTE_TO_STRUCT_CONCRETE`).
pub const PALETTE_TO_STRUCT_CONCRETE: PaletteID = 800;
/// Sets the bridge colour to yellow (suspension and tubular) (`PALETTE_TO_STRUCT_YELLOW`).
pub const PALETTE_TO_STRUCT_YELLOW: PaletteID = 801;
/// This sets the sprite to transparent (`PALETTE_TO_TRANSPARENT`).
pub const PALETTE_TO_TRANSPARENT: PaletteID = 802;
/// Recolour sprite for newspaper-greying (`PALETTE_NEWSPAPER`).
pub const PALETTE_NEWSPAPER: PaletteID = 803;
/// Number of bits for the sprite number (`SPRITE_WIDTH`).
pub const SPRITE_WIDTH: u8 = 24;

/* These bits are applied to sprite ID */
/// Toggles transparency in the sprite.
pub const TRANSPARENT_BIT: u8 = 31;
/// Toggles recolouring in the sprite.
pub const RECOLOUR_BIT: u8 = 30;
/// Custom sprite modifier bit.
pub const CUSTOM_BIT: u8 = 29;
/// Opaque sprite modifier bit.
pub const OPAQUE_BIT: u8 = 28;

// These masks change the colours of the palette for a sprite. Apart from this
// bit, a sprite number is needed to define the palette used for recolouring.
// This palette is stored in the bits marked by PALETTE_SPRITE_MASK.
// Do not modify the native enum; alter SpriteSetup instead.
/// Set when a sprite originates from an Action 1.
pub const SPRITE_MODIFIER_CUSTOM_SPRITE: u8 = CUSTOM_BIT;
/// Set when a sprite must not ever be displayed transparently.
pub const SPRITE_MODIFIER_OPAQUE: u8 = OPAQUE_BIT;
/// Set when a sprite is to be displayed transparently.
pub const PALETTE_MODIFIER_TRANSPARENT: u8 = TRANSPARENT_BIT;
/// Set when a recolouring process is in action.
pub const PALETTE_MODIFIER_COLOUR: u8 = RECOLOUR_BIT;

/* Easter egg/disaster sprites */
/// `SPR_BLIMP`.
pub const SPR_BLIMP: SpriteID = 3905; // Zeppelin
/// `SPR_BLIMP_CRASHING`.
pub const SPR_BLIMP_CRASHING: SpriteID = 3906;
/// `SPR_BLIMP_CRASHED`.
pub const SPR_BLIMP_CRASHED: SpriteID = 3907;
/// `SPR_UFO_SMALL_SCOUT`.
pub const SPR_UFO_SMALL_SCOUT: SpriteID = 3908; // XCOM - UFO Defense
/// `SPR_UFO_SMALL_SCOUT_DARKER`.
pub const SPR_UFO_SMALL_SCOUT_DARKER: SpriteID = 3909;
/// `SPR_SUB_SMALL_NE`.
pub const SPR_SUB_SMALL_NE: SpriteID = 3910; // Silent Service
/// `SPR_SUB_SMALL_SE`.
pub const SPR_SUB_SMALL_SE: SpriteID = 3911;
/// `SPR_SUB_SMALL_SW`.
pub const SPR_SUB_SMALL_SW: SpriteID = 3912;
/// `SPR_SUB_SMALL_NW`.
pub const SPR_SUB_SMALL_NW: SpriteID = 3913;
/// `SPR_SUB_LARGE_NE`.
pub const SPR_SUB_LARGE_NE: SpriteID = 3914;
/// `SPR_SUB_LARGE_SE`.
pub const SPR_SUB_LARGE_SE: SpriteID = 3915;
/// `SPR_SUB_LARGE_SW`.
pub const SPR_SUB_LARGE_SW: SpriteID = 3916;
/// `SPR_SUB_LARGE_NW`.
pub const SPR_SUB_LARGE_NW: SpriteID = 3917;
/// `SPR_F_15`.
pub const SPR_F_15: SpriteID = 3918; // F-15 Strike Eagle
/// `SPR_F_15_FIRING`.
pub const SPR_F_15_FIRING: SpriteID = 3919;
/// `SPR_UFO_HARVESTER`.
pub const SPR_UFO_HARVESTER: SpriteID = 3920; // XCOM - UFO Defense
/// `SPR_XCOM_SKYRANGER`.
pub const SPR_XCOM_SKYRANGER: SpriteID = 3921;
/// `SPR_AH_64A`.
pub const SPR_AH_64A: SpriteID = 3922; // Gunship
/// `SPR_AH_64A_FIRING`.
pub const SPR_AH_64A_FIRING: SpriteID = 3923;
/// `SPR_ROTOR_STOPPED`.
pub const SPR_ROTOR_STOPPED: SpriteID = 3901;
/// `SPR_ROTOR_MOVING_1`.
pub const SPR_ROTOR_MOVING_1: SpriteID = 3902;
/// `SPR_ROTOR_MOVING_3`.
pub const SPR_ROTOR_MOVING_3: SpriteID = 3904;

/* Effect vehicles */
/// `SPR_BULLDOZER_NE`.
pub const SPR_BULLDOZER_NE: SpriteID = 1416;

/// `SPR_SMOKE_0`.
pub const SPR_SMOKE_0: SpriteID = 2040;
/// `SPR_SMOKE_4`.
pub const SPR_SMOKE_4: SpriteID = 2044;

/// `SPR_DIESEL_SMOKE_0`.
pub const SPR_DIESEL_SMOKE_0: SpriteID = 3073;
/// `SPR_DIESEL_SMOKE_5`.
pub const SPR_DIESEL_SMOKE_5: SpriteID = 3078;

/// `SPR_STEAM_SMOKE_0`.
pub const SPR_STEAM_SMOKE_0: SpriteID = 3079;
/// `SPR_STEAM_SMOKE_4`.
pub const SPR_STEAM_SMOKE_4: SpriteID = 3083;

/// `SPR_ELECTRIC_SPARK_0`.
pub const SPR_ELECTRIC_SPARK_0: SpriteID = 3084;
/// `SPR_ELECTRIC_SPARK_5`.
pub const SPR_ELECTRIC_SPARK_5: SpriteID = 3089;

/// `SPR_CHIMNEY_SMOKE_0`.
pub const SPR_CHIMNEY_SMOKE_0: SpriteID = 3701;
/// `SPR_CHIMNEY_SMOKE_7`.
pub const SPR_CHIMNEY_SMOKE_7: SpriteID = 3708;

/// `SPR_EXPLOSION_LARGE_0`.
pub const SPR_EXPLOSION_LARGE_0: SpriteID = 3709;
/// `SPR_EXPLOSION_LARGE_F`.
pub const SPR_EXPLOSION_LARGE_F: SpriteID = 3724;

/// `SPR_EXPLOSION_SMALL_0`.
pub const SPR_EXPLOSION_SMALL_0: SpriteID = 3725;
/// `SPR_EXPLOSION_SMALL_B`.
pub const SPR_EXPLOSION_SMALL_B: SpriteID = 3736;

/// `SPR_BREAKDOWN_SMOKE_0`.
pub const SPR_BREAKDOWN_SMOKE_0: SpriteID = 3737;
/// `SPR_BREAKDOWN_SMOKE_3`.
pub const SPR_BREAKDOWN_SMOKE_3: SpriteID = 3740;

/// `SPR_BUBBLE_0`.
pub const SPR_BUBBLE_0: SpriteID = 4748;
/// `SPR_BUBBLE_GENERATE_0`.
pub const SPR_BUBBLE_GENERATE_0: SpriteID = 4751;
/// `SPR_BUBBLE_GENERATE_3`.
pub const SPR_BUBBLE_GENERATE_3: SpriteID = 4754;

/// `SPR_ASCII_SPACE`.
pub const SPR_ASCII_SPACE: SpriteID = 2;

/// `SPR_CARGO_PASSENGERS`.
pub const SPR_CARGO_PASSENGERS: SpriteID = 4297;
/// `SPR_CARGO_COAL`.
pub const SPR_CARGO_COAL: SpriteID = 4298;
/// `SPR_CARGO_MAIL`.
pub const SPR_CARGO_MAIL: SpriteID = 4299;
/// `SPR_CARGO_OIL`.
pub const SPR_CARGO_OIL: SpriteID = 4300;
/// `SPR_CARGO_LIVESTOCK`.
pub const SPR_CARGO_LIVESTOCK: SpriteID = 4301;
/// `SPR_CARGO_GOODS`.
pub const SPR_CARGO_GOODS: SpriteID = 4302;
/// `SPR_CARGO_GRAIN`: shared sprite with `SPR_CARGO_WHEAT`, `SPR_CARGO_MAIZE`.
pub const SPR_CARGO_GRAIN: SpriteID = 4303;
/// `SPR_CARGO_WHEAT`: shared sprite with `SPR_CARGO_GRAIN`, `SPR_CARGO_MAIZE`.
pub const SPR_CARGO_WHEAT: SpriteID = 4303;
/// `SPR_CARGO_MAIZE`: shared sprite with `SPR_CARGO_GRAIN`, `SPR_CARGO_WHEAT`.
pub const SPR_CARGO_MAIZE: SpriteID = 4303;
/// `SPR_CARGO_WOOD`.
pub const SPR_CARGO_WOOD: SpriteID = 4304;
/// `SPR_CARGO_IRON_ORE`.
pub const SPR_CARGO_IRON_ORE: SpriteID = 4305;
/// `SPR_CARGO_STEEL`.
pub const SPR_CARGO_STEEL: SpriteID = 4306;
/// `SPR_CARGO_VALUABLES`: shared between temperate and arctic (`SPR_CARGO_GOLD`).
pub const SPR_CARGO_VALUABLES: SpriteID = 4307;
/// `SPR_CARGO_GOLD`: shared between temperate and arctic (`SPR_CARGO_VALUABLES`).
pub const SPR_CARGO_GOLD: SpriteID = 4307;
/// `SPR_CARGO_DIAMONDS`.
pub const SPR_CARGO_DIAMONDS: SpriteID = 4311;
/// `SPR_CARGO_PAPER`.
pub const SPR_CARGO_PAPER: SpriteID = 4313;
/// `SPR_CARGO_FOOD`.
pub const SPR_CARGO_FOOD: SpriteID = 4312;
/// `SPR_CARGO_FRUIT`.
pub const SPR_CARGO_FRUIT: SpriteID = 4308;
/// `SPR_CARGO_COPPER_ORE`.
pub const SPR_CARGO_COPPER_ORE: SpriteID = 4309;
/// `SPR_CARGO_WATER`: shared between desert and toyland (`SPR_CARGO_COLA`).
pub const SPR_CARGO_WATER: SpriteID = 4310;
/// `SPR_CARGO_RUBBER`.
pub const SPR_CARGO_RUBBER: SpriteID = 4314;
/// `SPR_CARGO_SUGAR`.
pub const SPR_CARGO_SUGAR: SpriteID = 4316;
/// `SPR_CARGO_TOYS`.
pub const SPR_CARGO_TOYS: SpriteID = 4317;
/// `SPR_CARGO_BATTERIES`.
pub const SPR_CARGO_BATTERIES: SpriteID = 4323;
/// `SPR_CARGO_SWEETS`.
pub const SPR_CARGO_SWEETS: SpriteID = 4315;
/// `SPR_CARGO_TOFFEE`.
pub const SPR_CARGO_TOFFEE: SpriteID = 4320;
/// `SPR_CARGO_COLA`: shared between desert and toyland (`SPR_CARGO_WATER`).
pub const SPR_CARGO_COLA: SpriteID = 4310;
/// `SPR_CARGO_CANDYFLOSS`.
pub const SPR_CARGO_CANDYFLOSS: SpriteID = 4318;
/// `SPR_CARGO_BUBBLES`.
pub const SPR_CARGO_BUBBLES: SpriteID = 4321;
/// `SPR_CARGO_PLASTIC`.
pub const SPR_CARGO_PLASTIC: SpriteID = 4322;
/// `SPR_CARGO_FIZZY_DRINKS`.
pub const SPR_CARGO_FIZZY_DRINKS: SpriteID = 4319;
/// `SPR_CARGO_NOTHING`: Placeholder for void cargo slots.
pub const SPR_CARGO_NOTHING: SpriteID = SPR_ASCII_SPACE;
