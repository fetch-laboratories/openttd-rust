/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `table/sprites.h` identifiers used by simulation.
use crate::gfx_type::{CursorID, PaletteID, SpriteID};
/// `SPR_MAPGEN_BEGIN`.
pub const SPR_MAPGEN_BEGIN: SpriteID = 4845;
/// `SPR_MAPGEN_END`.
pub const SPR_MAPGEN_END: SpriteID = 4882;

/// `SPR_IMG_ZOOMIN`.
pub const SPR_IMG_ZOOMIN: SpriteID = 735;
/// `SPR_IMG_ZOOMOUT`.
pub const SPR_IMG_ZOOMOUT: SpriteID = 736;
/// `SPR_IMG_QUERY`.
pub const SPR_IMG_QUERY: SpriteID = 723;

/// Extra graphic spritenumbers (`SPR_OPENTTD_BASE`).
pub const SPR_OPENTTD_BASE: SpriteID = 4896;
/// Resize icon to the right (`SPR_WINDOW_RESIZE_RIGHT`).
pub const SPR_WINDOW_RESIZE_RIGHT: SpriteID = SPR_OPENTTD_BASE + 44;
/// `SPR_ARROW_DOWN`.
pub const SPR_ARROW_DOWN: SpriteID = SPR_OPENTTD_BASE + 45;
/// `SPR_ARROW_UP`.
pub const SPR_ARROW_UP: SpriteID = SPR_OPENTTD_BASE + 46;
/// `SPR_ARROW_LEFT`.
pub const SPR_ARROW_LEFT: SpriteID = SPR_OPENTTD_BASE + 47;
/// `SPR_ARROW_RIGHT`.
pub const SPR_ARROW_RIGHT: SpriteID = SPR_OPENTTD_BASE + 48;
/// Pin icon (`SPR_PIN_UP`).
pub const SPR_PIN_UP: SpriteID = SPR_OPENTTD_BASE + 51;
/// `SPR_PIN_DOWN`.
pub const SPR_PIN_DOWN: SpriteID = SPR_OPENTTD_BASE + 52;
/// Resize icon to the left (`SPR_WINDOW_RESIZE_LEFT`).
pub const SPR_WINDOW_RESIZE_LEFT: SpriteID = SPR_OPENTTD_BASE + 149;
/// Shade the window icon (`SPR_WINDOW_SHADE`).
pub const SPR_WINDOW_SHADE: SpriteID = SPR_OPENTTD_BASE + 151;
/// Unshade the window icon (`SPR_WINDOW_UNSHADE`).
pub const SPR_WINDOW_UNSHADE: SpriteID = SPR_OPENTTD_BASE + 152;
/// `NewGRF` debug window icon (`SPR_WINDOW_DEBUG`).
pub const SPR_WINDOW_DEBUG: SpriteID = SPR_OPENTTD_BASE + 153;
/// `SPR_IMG_DELETE_LEFT`.
pub const SPR_IMG_DELETE_LEFT: SpriteID = SPR_OPENTTD_BASE + 166;
/// `SPR_IMG_DELETE_RIGHT`.
pub const SPR_IMG_DELETE_RIGHT: SpriteID = SPR_OPENTTD_BASE + 167;
/// `SPR_WINDOW_DEFSIZE`.
pub const SPR_WINDOW_DEFSIZE: SpriteID = SPR_OPENTTD_BASE + 168;
/// `SPR_CLOSEBOX`.
pub const SPR_CLOSEBOX: SpriteID = 143;
/// `SPR_CIRCLE_FOLDED`: (+) icon.
pub const SPR_CIRCLE_FOLDED: SpriteID = SPR_OPENTTD_BASE + 147;
/// `SPR_CIRCLE_UNFOLDED`: (-) icon.
pub const SPR_CIRCLE_UNFOLDED: SpriteID = SPR_OPENTTD_BASE + 148;
/// `SPR_GROUP_REPLACE_ACTIVE`.
pub const SPR_GROUP_REPLACE_ACTIVE: SpriteID = SPR_OPENTTD_BASE + 161;
/// `SPR_GOTO_LOCATION`.
pub const SPR_GOTO_LOCATION: SpriteID = SPR_OPENTTD_BASE + 185;
/// `SPR_COMPANY_ICON`.
pub const SPR_COMPANY_ICON: SpriteID = 747;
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
/// `SPR_AQUEDUCT_RAMP_SW`.
pub(crate) const SPR_AQUEDUCT_RAMP_SW: SpriteID = SPR_AQUEDUCT_BASE;
/// `SPR_AQUEDUCT_RAMP_SE`.
pub(crate) const SPR_AQUEDUCT_RAMP_SE: SpriteID = SPR_AQUEDUCT_BASE + 1;
/// `SPR_AQUEDUCT_RAMP_NE`.
pub(crate) const SPR_AQUEDUCT_RAMP_NE: SpriteID = SPR_AQUEDUCT_BASE + 2;
/// `SPR_AQUEDUCT_RAMP_NW`.
pub(crate) const SPR_AQUEDUCT_RAMP_NW: SpriteID = SPR_AQUEDUCT_BASE + 3;
/// `SPR_AQUEDUCT_MIDDLE_X`.
pub(crate) const SPR_AQUEDUCT_MIDDLE_X: SpriteID = SPR_AQUEDUCT_BASE + 4;
/// `SPR_AQUEDUCT_MIDDLE_Y`.
pub(crate) const SPR_AQUEDUCT_MIDDLE_Y: SpriteID = SPR_AQUEDUCT_BASE + 5;
/// `SPR_AQUEDUCT_PILLAR_X`.
pub(crate) const SPR_AQUEDUCT_PILLAR_X: SpriteID = SPR_AQUEDUCT_BASE + 6;
/// `SPR_AQUEDUCT_PILLAR_Y`.
pub(crate) const SPR_AQUEDUCT_PILLAR_Y: SpriteID = SPR_AQUEDUCT_BASE + 7;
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
/// `SPR_WIRE_BASE`.
///
/// Offsets via an enum are used so a complete list of absolute sprite numbers is unnecessary.
pub const SPR_WIRE_BASE: SpriteID = SPR_ELRAIL_BASE;
/// `SPR_PYLON_BASE`, as [`SPR_WIRE_BASE`].
pub const SPR_PYLON_BASE: SpriteID = SPR_ELRAIL_BASE + 28;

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
/// `SPR_TRAMWAY_OVERLAY`.
pub const SPR_TRAMWAY_OVERLAY: SpriteID = SPR_TRAMWAY_BASE + 4;
/// `SPR_TRAMWAY_TRAM`.
pub const SPR_TRAMWAY_TRAM: SpriteID = SPR_TRAMWAY_BASE + 27;
/// `SPR_TRAMWAY_DEPOT_WITH_TRACK`.
pub const SPR_TRAMWAY_DEPOT_WITH_TRACK: SpriteID = SPR_TRAMWAY_BASE + 49;
/// `SPR_TRAMWAY_BACK_WIRES_SLOPED`.
pub const SPR_TRAMWAY_BACK_WIRES_SLOPED: SpriteID = SPR_TRAMWAY_BASE + 68;
/// `SPR_TRAMWAY_FRONT_WIRES_SLOPED`.
pub const SPR_TRAMWAY_FRONT_WIRES_SLOPED: SpriteID = SPR_TRAMWAY_BASE + 72;
/// `SPR_TRAMWAY_TUNNEL_WIRES`.
pub(crate) const SPR_TRAMWAY_TUNNEL_WIRES: SpriteID = SPR_TRAMWAY_BASE + 80;
/// `SPR_TRAMWAY_BRIDGE`.
pub(crate) const SPR_TRAMWAY_BRIDGE: SpriteID = SPR_TRAMWAY_BASE + 107;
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

/// From where can we start putting `NewGRFs`? (`SPR_NEWGRFS_BASE`)
pub const SPR_NEWGRFS_BASE: SpriteID =
    SPR_BRIDGE_DECKS_BASE + BRIDGE_DECKS_SPRITE_COUNT as SpriteID;

/* The sprites and cursors of the original rail and road types. */
/// `SPR_TRACKS_FOR_SLOPES_RAIL_BASE`.
pub const SPR_TRACKS_FOR_SLOPES_RAIL_BASE: SpriteID = SPR_TRACKS_FOR_SLOPES_BASE;
/// `SPR_TRACKS_FOR_SLOPES_MONO_BASE`.
pub const SPR_TRACKS_FOR_SLOPES_MONO_BASE: SpriteID = SPR_TRACKS_FOR_SLOPES_BASE + 4;
/// `SPR_TRACKS_FOR_SLOPES_MAGLEV_BASE`.
pub const SPR_TRACKS_FOR_SLOPES_MAGLEV_BASE: SpriteID = SPR_TRACKS_FOR_SLOPES_BASE + 8;
/// `SPR_BRIDGE_DECKS_RAIL`.
pub const SPR_BRIDGE_DECKS_RAIL: SpriteID = SPR_BRIDGE_DECKS_BASE;
/// `SPR_BRIDGE_DECKS_MONO`.
pub const SPR_BRIDGE_DECKS_MONO: SpriteID = SPR_BRIDGE_DECKS_BASE + 6;
/// `SPR_BRIDGE_DECKS_MGLV`.
pub const SPR_BRIDGE_DECKS_MGLV: SpriteID = SPR_BRIDGE_DECKS_BASE + 12;
/// `SPR_BRIDGE_DECKS_ROAD`.
pub(crate) const SPR_BRIDGE_DECKS_ROAD: SpriteID = SPR_BRIDGE_DECKS_BASE + 18;
/// `SPR_RAIL_SNOW_OFFSET`.
pub const SPR_RAIL_SNOW_OFFSET: u16 = 26;
/// `SPR_MONO_SNOW_OFFSET`.
pub const SPR_MONO_SNOW_OFFSET: u16 = 26;
/// `SPR_MGLV_SNOW_OFFSET`.
pub const SPR_MGLV_SNOW_OFFSET: u16 = 26;
/// `SPR_RAIL_SINGLE_X`.
pub const SPR_RAIL_SINGLE_X: SpriteID = 1005;
/// `SPR_RAIL_SINGLE_Y`.
pub const SPR_RAIL_SINGLE_Y: SpriteID = 1006;
/// `SPR_RAIL_SINGLE_NORTH`.
pub const SPR_RAIL_SINGLE_NORTH: SpriteID = 1007;
/// `SPR_RAIL_SINGLE_SOUTH`.
pub const SPR_RAIL_SINGLE_SOUTH: SpriteID = 1008;
/// `SPR_RAIL_SINGLE_EAST`.
pub const SPR_RAIL_SINGLE_EAST: SpriteID = 1009;
/// `SPR_RAIL_SINGLE_WEST`.
pub const SPR_RAIL_SINGLE_WEST: SpriteID = 1010;
/// `SPR_RAIL_TRACK_Y`.
pub const SPR_RAIL_TRACK_Y: SpriteID = 1011;
/// `SPR_RAIL_TRACK_X`.
pub const SPR_RAIL_TRACK_X: SpriteID = 1012;
/// `SPR_RAIL_TRACK_BASE`.
pub const SPR_RAIL_TRACK_BASE: SpriteID = 1018;
/// `SPR_RAIL_TRACK_N_S`.
pub const SPR_RAIL_TRACK_N_S: SpriteID = 1035;
/// `SPR_MONO_SINGLE_X`.
pub const SPR_MONO_SINGLE_X: SpriteID = 1087;
/// `SPR_MONO_SINGLE_Y`.
pub const SPR_MONO_SINGLE_Y: SpriteID = 1088;
/// `SPR_MONO_SINGLE_NORTH`.
pub const SPR_MONO_SINGLE_NORTH: SpriteID = 1089;
/// `SPR_MONO_SINGLE_SOUTH`.
pub const SPR_MONO_SINGLE_SOUTH: SpriteID = 1090;
/// `SPR_MONO_SINGLE_EAST`.
pub const SPR_MONO_SINGLE_EAST: SpriteID = 1091;
/// `SPR_MONO_SINGLE_WEST`.
pub const SPR_MONO_SINGLE_WEST: SpriteID = 1092;
/// `SPR_MONO_TRACK_Y`.
pub const SPR_MONO_TRACK_Y: SpriteID = 1093;
/// `SPR_MONO_TRACK_BASE`.
pub const SPR_MONO_TRACK_BASE: SpriteID = 1100;
/// `SPR_MONO_TRACK_N_S`.
pub const SPR_MONO_TRACK_N_S: SpriteID = 1117;
/// `SPR_MGLV_SINGLE_X`.
pub const SPR_MGLV_SINGLE_X: SpriteID = 1169;
/// `SPR_MGLV_SINGLE_Y`.
pub const SPR_MGLV_SINGLE_Y: SpriteID = 1170;
/// `SPR_MGLV_SINGLE_NORTH`.
pub const SPR_MGLV_SINGLE_NORTH: SpriteID = 1171;
/// `SPR_MGLV_SINGLE_SOUTH`.
pub const SPR_MGLV_SINGLE_SOUTH: SpriteID = 1172;
/// `SPR_MGLV_SINGLE_EAST`.
pub const SPR_MGLV_SINGLE_EAST: SpriteID = 1173;
/// `SPR_MGLV_SINGLE_WEST`.
pub const SPR_MGLV_SINGLE_WEST: SpriteID = 1174;
/// `SPR_MGLV_TRACK_Y`.
pub const SPR_MGLV_TRACK_Y: SpriteID = 1175;
/// `SPR_MGLV_TRACK_BASE`.
pub const SPR_MGLV_TRACK_BASE: SpriteID = 1182;
/// `SPR_MGLV_TRACK_N_S`.
pub const SPR_MGLV_TRACK_N_S: SpriteID = 1199;
/// `SPR_TUNNEL_ENTRY_REAR_RAIL`.
pub const SPR_TUNNEL_ENTRY_REAR_RAIL: SpriteID = 2365;
/// `SPR_TUNNEL_ENTRY_REAR_MONO`.
pub const SPR_TUNNEL_ENTRY_REAR_MONO: SpriteID = 2373;
/// `SPR_TUNNEL_ENTRY_REAR_MAGLEV`.
pub const SPR_TUNNEL_ENTRY_REAR_MAGLEV: SpriteID = 2381;
/// `SPR_TUNNEL_ENTRY_REAR_ROAD`.
pub(crate) const SPR_TUNNEL_ENTRY_REAR_ROAD: SpriteID = 2389;
/// `SPR_CROSSING_OFF_X_RAIL`.
pub const SPR_CROSSING_OFF_X_RAIL: SpriteID = 1370;
/// `SPR_CROSSING_OFF_X_MONO`.
pub const SPR_CROSSING_OFF_X_MONO: SpriteID = 1382;
/// `SPR_CROSSING_OFF_X_MAGLEV`.
pub const SPR_CROSSING_OFF_X_MAGLEV: SpriteID = 1394;
/// `SPR_BUILD_NS_ELRAIL`.
pub const SPR_BUILD_NS_ELRAIL: SpriteID = SPR_ELRAIL_BASE + 36;
/// `SPR_BUILD_X_ELRAIL`.
pub const SPR_BUILD_X_ELRAIL: SpriteID = SPR_ELRAIL_BASE + 37;
/// `SPR_BUILD_EW_ELRAIL`.
pub const SPR_BUILD_EW_ELRAIL: SpriteID = SPR_ELRAIL_BASE + 38;
/// `SPR_BUILD_Y_ELRAIL`.
pub const SPR_BUILD_Y_ELRAIL: SpriteID = SPR_ELRAIL_BASE + 39;
/// `SPR_BUILD_TUNNEL_ELRAIL`.
pub const SPR_BUILD_TUNNEL_ELRAIL: SpriteID = SPR_ELRAIL_BASE + 44;
/// `SPR_IMG_ROAD_Y_DIR`.
pub const SPR_IMG_ROAD_Y_DIR: SpriteID = 1309;
/// `SPR_IMG_ROAD_X_DIR`.
pub const SPR_IMG_ROAD_X_DIR: SpriteID = 1310;
/// `SPR_IMG_AUTOROAD`.
pub const SPR_IMG_AUTOROAD: SpriteID = SPR_OPENTTD_BASE + 82;
/// `SPR_IMG_ROAD_DEPOT`.
pub const SPR_IMG_ROAD_DEPOT: SpriteID = 1295;
/// `SPR_IMG_ROAD_TUNNEL`.
pub const SPR_IMG_ROAD_TUNNEL: SpriteID = 2429;
/// `SPR_IMG_TRAMWAY_Y_DIR`.
pub const SPR_IMG_TRAMWAY_Y_DIR: SpriteID = SPR_TRAMWAY_BASE;
/// `SPR_IMG_TRAMWAY_X_DIR`.
pub const SPR_IMG_TRAMWAY_X_DIR: SpriteID = SPR_TRAMWAY_BASE + 1;
/// `SPR_IMG_AUTOTRAM`.
pub const SPR_IMG_AUTOTRAM: SpriteID = SPR_OPENTTD_BASE + 84;
/// `SPR_IMG_AUTORAIL`.
pub const SPR_IMG_AUTORAIL: SpriteID = SPR_OPENTTD_BASE + 53;
/// `SPR_IMG_AUTOELRAIL`.
pub const SPR_IMG_AUTOELRAIL: SpriteID = SPR_OPENTTD_BASE + 57;
/// `SPR_IMG_AUTOMONO`.
pub const SPR_IMG_AUTOMONO: SpriteID = SPR_OPENTTD_BASE + 63;
/// `SPR_IMG_AUTOMAGLEV`.
pub const SPR_IMG_AUTOMAGLEV: SpriteID = SPR_OPENTTD_BASE + 69;
/// `SPR_IMG_DEPOT_RAIL`.
pub const SPR_IMG_DEPOT_RAIL: SpriteID = 1294;
/// `SPR_IMG_DEPOT_ELRAIL`.
pub const SPR_IMG_DEPOT_ELRAIL: SpriteID = SPR_OPENTTD_BASE + 61;
/// `SPR_IMG_DEPOT_MONO`.
pub const SPR_IMG_DEPOT_MONO: SpriteID = SPR_OPENTTD_BASE + 67;
/// `SPR_IMG_DEPOT_MAGLEV`.
pub const SPR_IMG_DEPOT_MAGLEV: SpriteID = SPR_OPENTTD_BASE + 73;
/// `SPR_IMG_TUNNEL_RAIL`.
pub const SPR_IMG_TUNNEL_RAIL: SpriteID = 2430;
/// `SPR_IMG_TUNNEL_MONO`.
pub const SPR_IMG_TUNNEL_MONO: SpriteID = 2431;
/// `SPR_IMG_TUNNEL_MAGLEV`.
pub const SPR_IMG_TUNNEL_MAGLEV: SpriteID = 2432;
/// `SPR_IMG_CONVERT_RAIL`.
pub const SPR_IMG_CONVERT_RAIL: SpriteID = SPR_OPENTTD_BASE + 55;
/// `SPR_IMG_CONVERT_ELRAIL`.
pub const SPR_IMG_CONVERT_ELRAIL: SpriteID = SPR_OPENTTD_BASE + 59;
/// `SPR_IMG_CONVERT_MONO`.
pub const SPR_IMG_CONVERT_MONO: SpriteID = SPR_OPENTTD_BASE + 65;
/// `SPR_IMG_CONVERT_MAGLEV`.
pub const SPR_IMG_CONVERT_MAGLEV: SpriteID = SPR_OPENTTD_BASE + 71;
/// `SPR_IMG_CONVERT_ROAD`.
pub const SPR_IMG_CONVERT_ROAD: SpriteID = SPR_OPENTTD_BASE + 180;
/// `SPR_CURSOR_CONVERT_ROAD`.
pub const SPR_CURSOR_CONVERT_ROAD: CursorID = SPR_OPENTTD_BASE + 181;
/// `SPR_IMG_CONVERT_TRAM`.
pub const SPR_IMG_CONVERT_TRAM: SpriteID = SPR_OPENTTD_BASE + 182;
/// `SPR_CURSOR_CONVERT_TRAM`.
pub const SPR_CURSOR_CONVERT_TRAM: CursorID = SPR_OPENTTD_BASE + 183;
/// `SPR_CURSOR_NS_TRACK`.
pub const SPR_CURSOR_NS_TRACK: CursorID = 1263;
/// `SPR_CURSOR_SWNE_TRACK`.
pub const SPR_CURSOR_SWNE_TRACK: CursorID = 1264;
/// `SPR_CURSOR_EW_TRACK`.
pub const SPR_CURSOR_EW_TRACK: CursorID = 1265;
/// `SPR_CURSOR_NWSE_TRACK`.
pub const SPR_CURSOR_NWSE_TRACK: CursorID = 1266;
/// `SPR_CURSOR_NS_MONO`.
pub const SPR_CURSOR_NS_MONO: CursorID = 1267;
/// `SPR_CURSOR_SWNE_MONO`.
pub const SPR_CURSOR_SWNE_MONO: CursorID = 1268;
/// `SPR_CURSOR_EW_MONO`.
pub const SPR_CURSOR_EW_MONO: CursorID = 1269;
/// `SPR_CURSOR_NWSE_MONO`.
pub const SPR_CURSOR_NWSE_MONO: CursorID = 1270;
/// `SPR_CURSOR_NS_MAGLEV`.
pub const SPR_CURSOR_NS_MAGLEV: CursorID = 1271;
/// `SPR_CURSOR_SWNE_MAGLEV`.
pub const SPR_CURSOR_SWNE_MAGLEV: CursorID = 1272;
/// `SPR_CURSOR_EW_MAGLEV`.
pub const SPR_CURSOR_EW_MAGLEV: CursorID = 1273;
/// `SPR_CURSOR_NWSE_MAGLEV`.
pub const SPR_CURSOR_NWSE_MAGLEV: CursorID = 1274;
/// `SPR_CURSOR_NS_ELRAIL`.
pub const SPR_CURSOR_NS_ELRAIL: CursorID = SPR_ELRAIL_BASE + 40;
/// `SPR_CURSOR_SWNE_ELRAIL`.
pub const SPR_CURSOR_SWNE_ELRAIL: CursorID = SPR_ELRAIL_BASE + 41;
/// `SPR_CURSOR_EW_ELRAIL`.
pub const SPR_CURSOR_EW_ELRAIL: CursorID = SPR_ELRAIL_BASE + 42;
/// `SPR_CURSOR_NWSE_ELRAIL`.
pub const SPR_CURSOR_NWSE_ELRAIL: CursorID = SPR_ELRAIL_BASE + 43;
/// `SPR_CURSOR_TUNNEL_RAIL`.
pub const SPR_CURSOR_TUNNEL_RAIL: CursorID = 2434;
/// `SPR_CURSOR_TUNNEL_ELRAIL`.
pub const SPR_CURSOR_TUNNEL_ELRAIL: CursorID = SPR_ELRAIL_BASE + 45;
/// `SPR_CURSOR_TUNNEL_MONO`.
pub const SPR_CURSOR_TUNNEL_MONO: CursorID = 2435;
/// `SPR_CURSOR_TUNNEL_MAGLEV`.
pub const SPR_CURSOR_TUNNEL_MAGLEV: CursorID = 2436;
/// `SPR_CURSOR_AUTORAIL`.
pub const SPR_CURSOR_AUTORAIL: CursorID = SPR_OPENTTD_BASE + 54;
/// `SPR_CURSOR_AUTOELRAIL`.
pub const SPR_CURSOR_AUTOELRAIL: CursorID = SPR_OPENTTD_BASE + 58;
/// `SPR_CURSOR_AUTOMONO`.
pub const SPR_CURSOR_AUTOMONO: CursorID = SPR_OPENTTD_BASE + 64;
/// `SPR_CURSOR_AUTOMAGLEV`.
pub const SPR_CURSOR_AUTOMAGLEV: CursorID = SPR_OPENTTD_BASE + 70;
/// `SPR_CURSOR_RAIL_DEPOT`.
pub const SPR_CURSOR_RAIL_DEPOT: CursorID = 1296;
/// `SPR_CURSOR_ELRAIL_DEPOT`.
pub const SPR_CURSOR_ELRAIL_DEPOT: CursorID = SPR_OPENTTD_BASE + 62;
/// `SPR_CURSOR_MONO_DEPOT`.
pub const SPR_CURSOR_MONO_DEPOT: CursorID = SPR_OPENTTD_BASE + 68;
/// `SPR_CURSOR_MAGLEV_DEPOT`.
pub const SPR_CURSOR_MAGLEV_DEPOT: CursorID = SPR_OPENTTD_BASE + 74;
/// `SPR_CURSOR_CONVERT_RAIL`.
pub const SPR_CURSOR_CONVERT_RAIL: CursorID = SPR_OPENTTD_BASE + 56;
/// `SPR_CURSOR_CONVERT_ELRAIL`.
pub const SPR_CURSOR_CONVERT_ELRAIL: CursorID = SPR_OPENTTD_BASE + 60;
/// `SPR_CURSOR_CONVERT_MONO`.
pub const SPR_CURSOR_CONVERT_MONO: CursorID = SPR_OPENTTD_BASE + 66;
/// `SPR_CURSOR_CONVERT_MAGLEV`.
pub const SPR_CURSOR_CONVERT_MAGLEV: CursorID = SPR_OPENTTD_BASE + 72;
/// `SPR_CURSOR_ROAD_NESW`.
pub const SPR_CURSOR_ROAD_NESW: CursorID = 1311;
/// `SPR_CURSOR_ROAD_NWSE`.
pub const SPR_CURSOR_ROAD_NWSE: CursorID = 1312;
/// `SPR_CURSOR_AUTOROAD`.
pub const SPR_CURSOR_AUTOROAD: CursorID = SPR_OPENTTD_BASE + 83;
/// `SPR_CURSOR_TRAMWAY_NESW`.
pub const SPR_CURSOR_TRAMWAY_NESW: CursorID = SPR_TRAMWAY_BASE + 2;
/// `SPR_CURSOR_TRAMWAY_NWSE`.
pub const SPR_CURSOR_TRAMWAY_NWSE: CursorID = SPR_TRAMWAY_BASE + 3;
/// `SPR_CURSOR_AUTOTRAM`.
pub const SPR_CURSOR_AUTOTRAM: CursorID = SPR_OPENTTD_BASE + 85;
/// `SPR_CURSOR_MOUSE`.
pub const SPR_CURSOR_MOUSE: CursorID = 0;
/// `SPR_CURSOR_SIGN`.
pub const SPR_CURSOR_SIGN: CursorID = 722;
/// `SPR_CURSOR_ZZZ`.
pub const SPR_CURSOR_ZZZ: CursorID = 1;
/// `SPR_CURSOR_DEMOLISH_FIRST`.
pub const SPR_CURSOR_DEMOLISH_FIRST: CursorID = 704;
/// `SPR_CURSOR_DEMOLISH_1`.
pub const SPR_CURSOR_DEMOLISH_1: CursorID = 705;
/// `SPR_CURSOR_DEMOLISH_2`.
pub const SPR_CURSOR_DEMOLISH_2: CursorID = 706;
/// `SPR_CURSOR_DEMOLISH_LAST`.
pub const SPR_CURSOR_DEMOLISH_LAST: CursorID = 707;
/// `SPR_CURSOR_LOWERLAND_FIRST`.
pub const SPR_CURSOR_LOWERLAND_FIRST: CursorID = 699;
/// `SPR_CURSOR_LOWERLAND_1`.
pub const SPR_CURSOR_LOWERLAND_1: CursorID = 700;
/// `SPR_CURSOR_LOWERLAND_LAST`.
pub const SPR_CURSOR_LOWERLAND_LAST: CursorID = 701;
/// `SPR_CURSOR_RAISELAND_FIRST`.
pub const SPR_CURSOR_RAISELAND_FIRST: CursorID = 696;
/// `SPR_CURSOR_RAISELAND_1`.
pub const SPR_CURSOR_RAISELAND_1: CursorID = 697;
/// `SPR_CURSOR_RAISELAND_LAST`.
pub const SPR_CURSOR_RAISELAND_LAST: CursorID = 698;
/// `SPR_CURSOR_PICKSTATION_FIRST`.
pub const SPR_CURSOR_PICKSTATION_FIRST: CursorID = 716;
/// `SPR_CURSOR_PICKSTATION_1`.
pub const SPR_CURSOR_PICKSTATION_1: CursorID = 717;
/// `SPR_CURSOR_PICKSTATION_LAST`.
pub const SPR_CURSOR_PICKSTATION_LAST: CursorID = 718;
/// `SPR_CURSOR_BUILDSIGNALS_FIRST`.
pub const SPR_CURSOR_BUILDSIGNALS_FIRST: CursorID = 1292;
/// `SPR_CURSOR_BUILDSIGNALS_LAST`.
pub const SPR_CURSOR_BUILDSIGNALS_LAST: CursorID = 1293;
/// `ANIMCURSOR_FLAG`: flag for saying a cursor sprite is an animated cursor.
pub const ANIMCURSOR_FLAG: CursorID = 1 << 31;
/// `SPR_CURSOR_ROAD_DEPOT`.
pub const SPR_CURSOR_ROAD_DEPOT: CursorID = 1297;
/// `SPR_CURSOR_ROAD_TUNNEL`.
pub const SPR_CURSOR_ROAD_TUNNEL: CursorID = 2433;

/// `SPR_ROAD_Y`.
pub const SPR_ROAD_Y: SpriteID = 1332;
/// `SPR_ROAD_DEPOT`.
pub const SPR_ROAD_DEPOT: SpriteID = 1408;
/// `SPR_EXCAVATION_X`.
pub const SPR_EXCAVATION_X: SpriteID = 1414;
/// `SPR_EXCAVATION_Y`.
pub const SPR_EXCAVATION_Y: SpriteID = 1415;
/// `SPR_FLAT_GRASS_TILE`.
pub const SPR_FLAT_GRASS_TILE: SpriteID = 3981;
/// `SPR_SELECT_TILE`.
pub const SPR_SELECT_TILE: SpriteID = 752;
/// corner marker for lower/raise land (`SPR_DOT`).
pub const SPR_DOT: SpriteID = 774;
/// `SPR_HALFTILE_SELECTION_FLAT`.
pub const SPR_HALFTILE_SELECTION_FLAT: SpriteID = SPR_OPENTTD_BASE;
/// `SPR_HALFTILE_SELECTION_DOWN`.
pub const SPR_HALFTILE_SELECTION_DOWN: SpriteID = SPR_OPENTTD_BASE + 4;
/// `SPR_HALFTILE_SELECTION_UP`.
pub const SPR_HALFTILE_SELECTION_UP: SpriteID = SPR_OPENTTD_BASE + 8;
/// `PAL_NONE`.
pub const PAL_NONE: PaletteID = 0;
/// pulsating red tile drawn if you try to build a wrong tunnel or raise/lower land where it is not
/// possible (`PALETTE_TILE_RED_PULSATING`).
pub const PALETTE_TILE_RED_PULSATING: PaletteID = 771;
/// makes a square red. is used when removing rails or other stuff (`PALETTE_SEL_TILE_RED`).
pub const PALETTE_SEL_TILE_RED: PaletteID = 772;
/// This draws a blueish square (catchment areas for example) (`PALETTE_SEL_TILE_BLUE`).
pub const PALETTE_SEL_TILE_BLUE: PaletteID = 773;
/// Sets bridge or structure to blue (e.g. some town houses) (`PALETTE_TO_STRUCT_BLUE`).
pub const PALETTE_TO_STRUCT_BLUE: PaletteID = 795;
/// Sets bridge or structure to brown (e.g. cantilever bridge) (`PALETTE_TO_STRUCT_BROWN`).
pub const PALETTE_TO_STRUCT_BROWN: PaletteID = 796;
/// Sets bridge or structure to white (e.g. some town houses) (`PALETTE_TO_STRUCT_WHITE`).
pub const PALETTE_TO_STRUCT_WHITE: PaletteID = 797;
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
/// Recolour sprite greying of crashed vehicles (`PALETTE_CRASH`).
pub const PALETTE_CRASH: PaletteID = 804;
/// Exchange any colour by black, needed for painting fictive tiles outside map
/// (`PALETTE_ALL_BLACK`).
pub const PALETTE_ALL_BLACK: PaletteID = SPR_PALETTE_BASE;
/// Set if palette is actually a magic text recolour (`PALETTE_TEXT_RECOLOUR`).
pub const PALETTE_TEXT_RECOLOUR: u8 = 31;
/// Number of bits of the sprite containing the recolour palette (`PALETTE_WIDTH`).
pub const PALETTE_WIDTH: u8 = 24;
/// Number of bits for the sprite number (`SPRITE_WIDTH`).
pub const SPRITE_WIDTH: u8 = 24;
/// Maximum number of sprites that can be loaded at a given time (`MAX_SPRITES`).
pub const MAX_SPRITES: SpriteID = 1 << SPRITE_WIDTH;
/// The mask to for the main sprite (`SPRITE_MASK`).
pub const SPRITE_MASK: SpriteID = MAX_SPRITES - 1;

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
/// `SPR_RAIL_PLATFORM_Y_FRONT`.
pub const SPR_RAIL_PLATFORM_Y_FRONT: SpriteID = 1069;

/// `SPR_IMG_SIGNAL_ELECTRIC_NORM`.
pub const SPR_IMG_SIGNAL_ELECTRIC_NORM: SpriteID = 1287;
/// `SPR_IMG_SIGNAL_ELECTRIC_ENTRY`.
pub const SPR_IMG_SIGNAL_ELECTRIC_ENTRY: SpriteID = SPR_SIGNALS_BASE + 12;
/// `SPR_IMG_SIGNAL_ELECTRIC_EXIT`.
pub const SPR_IMG_SIGNAL_ELECTRIC_EXIT: SpriteID = SPR_SIGNALS_BASE + 28;
/// `SPR_IMG_SIGNAL_ELECTRIC_COMBO`.
pub const SPR_IMG_SIGNAL_ELECTRIC_COMBO: SpriteID = SPR_SIGNALS_BASE + 44;
/// `SPR_IMG_SIGNAL_ELECTRIC_PBS`.
pub const SPR_IMG_SIGNAL_ELECTRIC_PBS: SpriteID = SPR_SIGNALS_BASE + 124;
/// `SPR_IMG_SIGNAL_ELECTRIC_PBS_OWAY`.
pub const SPR_IMG_SIGNAL_ELECTRIC_PBS_OWAY: SpriteID = SPR_SIGNALS_BASE + 140;
/// `SPR_IMG_SIGNAL_SEMAPHORE_NORM`.
pub const SPR_IMG_SIGNAL_SEMAPHORE_NORM: SpriteID = SPR_SIGNALS_BASE + 60;
/// `SPR_IMG_SIGNAL_SEMAPHORE_ENTRY`.
pub const SPR_IMG_SIGNAL_SEMAPHORE_ENTRY: SpriteID = SPR_SIGNALS_BASE + 76;
/// `SPR_IMG_SIGNAL_SEMAPHORE_EXIT`.
pub const SPR_IMG_SIGNAL_SEMAPHORE_EXIT: SpriteID = SPR_SIGNALS_BASE + 92;
/// `SPR_IMG_SIGNAL_SEMAPHORE_COMBO`.
pub const SPR_IMG_SIGNAL_SEMAPHORE_COMBO: SpriteID = SPR_SIGNALS_BASE + 108;
/// `SPR_IMG_SIGNAL_SEMAPHORE_PBS`.
pub const SPR_IMG_SIGNAL_SEMAPHORE_PBS: SpriteID = SPR_SIGNALS_BASE + 188;
/// `SPR_IMG_SIGNAL_SEMAPHORE_PBS_OWAY`.
pub const SPR_IMG_SIGNAL_SEMAPHORE_PBS_OWAY: SpriteID = SPR_SIGNALS_BASE + 204;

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
/// `SPR_ASCII_SPACE_SMALL`.
pub const SPR_ASCII_SPACE_SMALL: SpriteID = 226;
/// `SPR_ASCII_SPACE_BIG`.
pub const SPR_ASCII_SPACE_BIG: SpriteID = 450;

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

/* Foundations. */
/// `HALFTILE_BLOCK_SIZE`: The half tile foundation sprites are organized in blocks of 4.
pub const HALFTILE_BLOCK_SIZE: u16 = 4;
/// `SLOPES_INCLINED_OFFSET`: the inclined foundations follow the fifteen leveled ones.
pub const SLOPES_INCLINED_OFFSET: u16 = 15;
/// `SPR_FOUNDATION_BASE`: is itself no foundation sprite, because tileh 0 has no foundation.
pub const SPR_FOUNDATION_BASE: SpriteID = 989;
/// `SPR_SLOPES_VIRTUAL_BASE`: The original foundations (see `SPR_FOUNDATION_BASE`) are mapped before the additional foundations.
pub const SPR_SLOPES_VIRTUAL_BASE: SpriteID = SPR_SLOPES_BASE - SLOPES_INCLINED_OFFSET as SpriteID;
/// `TRKFOUND_BLOCK_SIZE`: The normal track foundation sprites are organized in blocks of 22.
pub const TRKFOUND_BLOCK_SIZE: u16 = 22;

/* Clear land. */
/// `SPR_FARMLAND_BARE`.
pub const SPR_FARMLAND_BARE: SpriteID = 4126;
/// `SPR_FARMLAND_HAYPACKS`.
pub const SPR_FARMLAND_HAYPACKS: SpriteID = 4278;
/// `SPR_FARMLAND_STATE_1`.
pub const SPR_FARMLAND_STATE_1: SpriteID = 4145;
/// `SPR_FARMLAND_STATE_2`.
pub const SPR_FARMLAND_STATE_2: SpriteID = 4164;
/// `SPR_FARMLAND_STATE_3`.
pub const SPR_FARMLAND_STATE_3: SpriteID = 4183;
/// `SPR_FARMLAND_STATE_4`.
pub const SPR_FARMLAND_STATE_4: SpriteID = 4202;
/// `SPR_FARMLAND_STATE_5`.
pub const SPR_FARMLAND_STATE_5: SpriteID = 4221;
/// `SPR_FARMLAND_STATE_6`.
pub const SPR_FARMLAND_STATE_6: SpriteID = 4240;
/// `SPR_FARMLAND_STATE_7`.
pub const SPR_FARMLAND_STATE_7: SpriteID = 4259;
/// `SPR_FLAT_1_QUART_SNOW_DESERT_TILE`.
pub const SPR_FLAT_1_QUART_SNOW_DESERT_TILE: SpriteID = 4493;
/// `SPR_FLAT_2_QUART_SNOW_DESERT_TILE`.
pub const SPR_FLAT_2_QUART_SNOW_DESERT_TILE: SpriteID = 4512;
/// `SPR_FLAT_3_QUART_SNOW_DESERT_TILE`.
pub const SPR_FLAT_3_QUART_SNOW_DESERT_TILE: SpriteID = 4531;
/// `SPR_CONCRETE_GROUND`.
pub const SPR_CONCRETE_GROUND: SpriteID = 1420;
/// `SPR_FLAT_BARE_LAND`.
pub const SPR_FLAT_BARE_LAND: SpriteID = 3924;
/// `SPR_FLAT_1_THIRD_GRASS_TILE`.
pub(crate) const SPR_FLAT_1_THIRD_GRASS_TILE: SpriteID = 3943;
/// `SPR_FLAT_2_THIRD_GRASS_TILE`.
pub(crate) const SPR_FLAT_2_THIRD_GRASS_TILE: SpriteID = 3962;
/// `SPR_FLAT_ROCKY_LAND_1`.
pub const SPR_FLAT_ROCKY_LAND_1: SpriteID = 4023;
/// `SPR_FLAT_ROCKY_LAND_2`.
pub const SPR_FLAT_ROCKY_LAND_2: SpriteID = 4042;
/// `SPR_FLAT_ROUGH_LAND`.
pub const SPR_FLAT_ROUGH_LAND: SpriteID = 4000;
/// `SPR_FLAT_ROUGH_LAND_1`.
pub const SPR_FLAT_ROUGH_LAND_1: SpriteID = 4019;
/// `SPR_FLAT_ROUGH_LAND_2`.
pub const SPR_FLAT_ROUGH_LAND_2: SpriteID = 4020;
/// `SPR_FLAT_ROUGH_LAND_3`.
pub const SPR_FLAT_ROUGH_LAND_3: SpriteID = 4021;
/// `SPR_FLAT_ROUGH_LAND_4`.
pub const SPR_FLAT_ROUGH_LAND_4: SpriteID = 4022;
/// `SPR_FLAT_SNOW_DESERT_TILE`.
pub const SPR_FLAT_SNOW_DESERT_TILE: SpriteID = 4550;
/// `SPR_HEDGE_BLOOMBUSH_RED`.
pub const SPR_HEDGE_BLOOMBUSH_RED: SpriteID = 4114;
/// `SPR_HEDGE_BLOOMBUSH_YELLOW`.
pub const SPR_HEDGE_BLOOMBUSH_YELLOW: SpriteID = 4108;
/// `SPR_HEDGE_BUSHES`.
pub const SPR_HEDGE_BUSHES: SpriteID = 4090;
/// `SPR_HEDGE_BUSHES_WITH_GATE`.
pub const SPR_HEDGE_BUSHES_WITH_GATE: SpriteID = 4096;
/// `SPR_HEDGE_FENCE`.
pub const SPR_HEDGE_FENCE: SpriteID = 4102;
/// `SPR_HEDGE_STONE`.
pub const SPR_HEDGE_STONE: SpriteID = 4120;

/* Town/house sprites. */
/// `SPR_LIFT`.
pub const SPR_LIFT: SpriteID = 1443;
/// Stadium ground at north (`SPR_GRND_STADIUM_N`).
pub const SPR_GRND_STADIUM_N: SpriteID = 1479;
/// Stadium ground at east (`SPR_GRND_STADIUM_E`).
pub const SPR_GRND_STADIUM_E: SpriteID = 1480;
/// Stadium ground at west (`SPR_GRND_STADIUM_W`).
pub const SPR_GRND_STADIUM_W: SpriteID = 1481;
/// Stadium ground at south (`SPR_GRND_STADIUM_S`).
pub const SPR_GRND_STADIUM_S: SpriteID = 1482;
/// `SPR_GRND_HOUSE_TOY1`.
pub const SPR_GRND_HOUSE_TOY1: SpriteID = 4675;
/// `SPR_GRND_HOUSE_TOY2`.
pub const SPR_GRND_HOUSE_TOY2: SpriteID = 4676;

/* Rail tiles. */
/// `SPR_ORIGINAL_SIGNALS_BASE`.
pub const SPR_ORIGINAL_SIGNALS_BASE: SpriteID = 1275;
/// `SPR_RAIL_DEPOT_NE`.
pub const SPR_RAIL_DEPOT_NE: SpriteID = 1067;
/// `SPR_RAIL_DEPOT_NW`.
pub const SPR_RAIL_DEPOT_NW: SpriteID = 1068;
/// `SPR_RAIL_DEPOT_SE_1`.
pub const SPR_RAIL_DEPOT_SE_1: SpriteID = 1063;
/// `SPR_RAIL_DEPOT_SE_2`.
pub const SPR_RAIL_DEPOT_SE_2: SpriteID = 1064;
/// `SPR_RAIL_DEPOT_SW_1`.
pub const SPR_RAIL_DEPOT_SW_1: SpriteID = 1065;
/// `SPR_RAIL_DEPOT_SW_2`.
pub const SPR_RAIL_DEPOT_SW_2: SpriteID = 1066;
/// `SPR_TRACK_FENCE_FLAT_X`.
pub const SPR_TRACK_FENCE_FLAT_X: SpriteID = 1301;

/* Water-related sprites. */
/// `SPR_CANAL_DIKES_BASE`.
pub const SPR_CANAL_DIKES_BASE: SpriteID = SPR_CANALS_BASE + 52;
/// `SPR_FLAT_WATER_TILE`.
pub const SPR_FLAT_WATER_TILE: SpriteID = 4061;
/// `SPR_LOCK_BASE`: sprites for the locks.
///
/// there are 4 kinds of locks, each of them is 3 tiles long.
/// the four kinds are running in the X and Y direction and
/// are "lowering" either in the "+" or the "-" direction.
/// the three tiles are the center tile (where the slope is)
/// and a bottom and a top tile
pub const SPR_LOCK_BASE: SpriteID = SPR_CANALS_BASE + 4;
/// `SPR_WATER_SLOPE_X_DOWN`: positive X.
pub const SPR_WATER_SLOPE_X_DOWN: SpriteID = SPR_CANALS_BASE + 1;
/// `SPR_WATER_SLOPE_X_UP`: negative X.
pub const SPR_WATER_SLOPE_X_UP: SpriteID = SPR_CANALS_BASE + 2;
/// `SPR_WATER_SLOPE_Y_DOWN`: positive Y.
pub const SPR_WATER_SLOPE_Y_DOWN: SpriteID = SPR_CANALS_BASE + 3;
/// `SPR_WATER_SLOPE_Y_UP`: Water flowing negative Y direction.
pub const SPR_WATER_SLOPE_Y_UP: SpriteID = SPR_CANALS_BASE;

/* Wooden bridge (type 0). */
/// `SPR_BTWDN_RAIL_Y_REAR`.
pub(crate) const SPR_BTWDN_RAIL_Y_REAR: SpriteID = 2545;
/// `SPR_BTWDN_RAIL_X_REAR`.
pub(crate) const SPR_BTWDN_RAIL_X_REAR: SpriteID = 2546;
/// `SPR_BTWDN_ROAD_Y_REAR`.
pub(crate) const SPR_BTWDN_ROAD_Y_REAR: SpriteID = 2547;
/// `SPR_BTWDN_ROAD_X_REAR`.
pub(crate) const SPR_BTWDN_ROAD_X_REAR: SpriteID = 2548;
/// `SPR_BTWDN_Y_FRONT`.
pub(crate) const SPR_BTWDN_Y_FRONT: SpriteID = 2549;
/// `SPR_BTWDN_X_FRONT`.
pub(crate) const SPR_BTWDN_X_FRONT: SpriteID = 2550;
/// `SPR_BTWDN_Y_PILLAR`.
pub(crate) const SPR_BTWDN_Y_PILLAR: SpriteID = 2551;
/// `SPR_BTWDN_X_PILLAR`.
pub(crate) const SPR_BTWDN_X_PILLAR: SpriteID = 2552;
/// `SPR_BTWDN_MONO_Y_REAR`.
pub(crate) const SPR_BTWDN_MONO_Y_REAR: SpriteID = 4360;
/// `SPR_BTWDN_MONO_X_REAR`.
pub(crate) const SPR_BTWDN_MONO_X_REAR: SpriteID = 4361;
/// `SPR_BTWDN_MGLV_Y_REAR`.
pub(crate) const SPR_BTWDN_MGLV_Y_REAR: SpriteID = 4400;
/// `SPR_BTWDN_MGLV_X_REAR`.
pub(crate) const SPR_BTWDN_MGLV_X_REAR: SpriteID = 4401;
/// `SPR_BTWDN_ROAD_RAMP_Y_DOWN`.
pub(crate) const SPR_BTWDN_ROAD_RAMP_Y_DOWN: SpriteID = 2529;
/// `SPR_BTWDN_ROAD_RAMP_X_DOWN`.
pub(crate) const SPR_BTWDN_ROAD_RAMP_X_DOWN: SpriteID = 2530;
/// `SPR_BTWDN_ROAD_RAMP_X_UP`: for some weird reason the order is swapped between X and Y.
pub(crate) const SPR_BTWDN_ROAD_RAMP_X_UP: SpriteID = 2531;
/// `SPR_BTWDN_ROAD_RAMP_Y_UP`.
pub(crate) const SPR_BTWDN_ROAD_RAMP_Y_UP: SpriteID = 2532;
/// `SPR_BTWDN_ROAD_Y_SLOPE_UP`.
pub(crate) const SPR_BTWDN_ROAD_Y_SLOPE_UP: SpriteID = 2533;
/// `SPR_BTWDN_ROAD_X_SLOPE_UP`.
pub(crate) const SPR_BTWDN_ROAD_X_SLOPE_UP: SpriteID = 2534;
/// `SPR_BTWDN_ROAD_Y_SLOPE_DOWN`.
pub(crate) const SPR_BTWDN_ROAD_Y_SLOPE_DOWN: SpriteID = 2535;
/// `SPR_BTWDN_ROAD_X_SLOPE_DOWN`.
pub(crate) const SPR_BTWDN_ROAD_X_SLOPE_DOWN: SpriteID = 2536;
/// `SPR_BTWDN_RAIL_RAMP_Y_DOWN`.
pub(crate) const SPR_BTWDN_RAIL_RAMP_Y_DOWN: SpriteID = 2537;
/// `SPR_BTWDN_RAIL_RAMP_X_DOWN`.
pub(crate) const SPR_BTWDN_RAIL_RAMP_X_DOWN: SpriteID = 2538;
/// `SPR_BTWDN_RAIL_RAMP_X_UP`: for some weird reason the order is swapped between X and Y.
pub(crate) const SPR_BTWDN_RAIL_RAMP_X_UP: SpriteID = 2539;
/// `SPR_BTWDN_RAIL_RAMP_Y_UP`.
pub(crate) const SPR_BTWDN_RAIL_RAMP_Y_UP: SpriteID = 2540;
/// `SPR_BTWDN_RAIL_Y_SLOPE_UP`.
pub(crate) const SPR_BTWDN_RAIL_Y_SLOPE_UP: SpriteID = 2541;
/// `SPR_BTWDN_RAIL_X_SLOPE_UP`.
pub(crate) const SPR_BTWDN_RAIL_X_SLOPE_UP: SpriteID = 2542;
/// `SPR_BTWDN_RAIL_Y_SLOPE_DOWN`.
pub(crate) const SPR_BTWDN_RAIL_Y_SLOPE_DOWN: SpriteID = 2543;
/// `SPR_BTWDN_RAIL_X_SLOPE_DOWN`.
pub(crate) const SPR_BTWDN_RAIL_X_SLOPE_DOWN: SpriteID = 2544;
/// `SPR_BTWDN_MONO_RAMP_Y_DOWN`.
pub(crate) const SPR_BTWDN_MONO_RAMP_Y_DOWN: SpriteID = 4352;
/// `SPR_BTWDN_MONO_RAMP_X_DOWN`.
pub(crate) const SPR_BTWDN_MONO_RAMP_X_DOWN: SpriteID = 4353;
/// `SPR_BTWDN_MONO_RAMP_X_UP`: for some weird reason the order is swapped between X and Y.
pub(crate) const SPR_BTWDN_MONO_RAMP_X_UP: SpriteID = 4354;
/// `SPR_BTWDN_MONO_RAMP_Y_UP`.
pub(crate) const SPR_BTWDN_MONO_RAMP_Y_UP: SpriteID = 4355;
/// `SPR_BTWDN_MONO_Y_SLOPE_UP`.
pub(crate) const SPR_BTWDN_MONO_Y_SLOPE_UP: SpriteID = 4356;
/// `SPR_BTWDN_MONO_X_SLOPE_UP`.
pub(crate) const SPR_BTWDN_MONO_X_SLOPE_UP: SpriteID = 4357;
/// `SPR_BTWDN_MONO_Y_SLOPE_DOWN`.
pub(crate) const SPR_BTWDN_MONO_Y_SLOPE_DOWN: SpriteID = 4358;
/// `SPR_BTWDN_MONO_X_SLOPE_DOWN`.
pub(crate) const SPR_BTWDN_MONO_X_SLOPE_DOWN: SpriteID = 4359;
/// `SPR_BTWDN_MGLV_RAMP_Y_DOWN`.
pub(crate) const SPR_BTWDN_MGLV_RAMP_Y_DOWN: SpriteID = 4392;
/// `SPR_BTWDN_MGLV_RAMP_X_DOWN`.
pub(crate) const SPR_BTWDN_MGLV_RAMP_X_DOWN: SpriteID = 4393;
/// `SPR_BTWDN_MGLV_RAMP_X_UP`: for some weird reason the order is swapped between X and Y.
pub(crate) const SPR_BTWDN_MGLV_RAMP_X_UP: SpriteID = 4394;
/// `SPR_BTWDN_MGLV_RAMP_Y_UP`.
pub(crate) const SPR_BTWDN_MGLV_RAMP_Y_UP: SpriteID = 4395;
/// `SPR_BTWDN_MGLV_Y_SLOPE_UP`.
pub(crate) const SPR_BTWDN_MGLV_Y_SLOPE_UP: SpriteID = 4396;
/// `SPR_BTWDN_MGLV_X_SLOPE_UP`.
pub(crate) const SPR_BTWDN_MGLV_X_SLOPE_UP: SpriteID = 4397;
/// `SPR_BTWDN_MGLV_Y_SLOPE_DOWN`.
pub(crate) const SPR_BTWDN_MGLV_Y_SLOPE_DOWN: SpriteID = 4398;
/// `SPR_BTWDN_MGLV_X_SLOPE_DOWN`.
pub(crate) const SPR_BTWDN_MGLV_X_SLOPE_DOWN: SpriteID = 4399;

/* Steel Girder with arches
 * BTSGA == Bridge Type Steel Girder Arched
 * This is bridge type number 2 */
/// `SPR_BTSGA_RAIL_X_REAR`.
pub(crate) const SPR_BTSGA_RAIL_X_REAR: SpriteID = 2499;
/// `SPR_BTSGA_RAIL_Y_REAR`.
pub(crate) const SPR_BTSGA_RAIL_Y_REAR: SpriteID = 2500;
/// `SPR_BTSGA_ROAD_X_REAR`.
pub(crate) const SPR_BTSGA_ROAD_X_REAR: SpriteID = 2501;
/// `SPR_BTSGA_ROAD_Y_REAR`.
pub(crate) const SPR_BTSGA_ROAD_Y_REAR: SpriteID = 2502;
/// `SPR_BTSGA_X_FRONT`.
pub(crate) const SPR_BTSGA_X_FRONT: SpriteID = 2503;
/// `SPR_BTSGA_Y_FRONT`.
pub(crate) const SPR_BTSGA_Y_FRONT: SpriteID = 2504;
/// `SPR_BTSGA_X_PILLAR`.
pub(crate) const SPR_BTSGA_X_PILLAR: SpriteID = 2505;
/// `SPR_BTSGA_Y_PILLAR`.
pub(crate) const SPR_BTSGA_Y_PILLAR: SpriteID = 2506;
/// `SPR_BTSGA_MONO_X_REAR`.
pub(crate) const SPR_BTSGA_MONO_X_REAR: SpriteID = 4324;
/// `SPR_BTSGA_MONO_Y_REAR`.
pub(crate) const SPR_BTSGA_MONO_Y_REAR: SpriteID = 4325;
/// `SPR_BTSGA_MGLV_X_REAR`.
pub(crate) const SPR_BTSGA_MGLV_X_REAR: SpriteID = 4364;
/// `SPR_BTSGA_MGLV_Y_REAR`.
pub(crate) const SPR_BTSGA_MGLV_Y_REAR: SpriteID = 4365;

/* BTSUS == Suspension bridge
 * TILE_* denotes the different tiles a suspension bridge
 * can have
 * TILE_A and TILE_B are the "beginnings" and "ends" of the
 *   suspension system. They have small rectangular endcaps
 * TILE_C and TILE_D look almost identical to TILE_A and
 *   TILE_B, but they do not have the "endcaps". They form the
 *   middle part
 * TILE_E is a condensed configuration of two pillars. while they
 *   are usually 2 pillars apart, they only have 1 pillar separation
 *   here
 * TILE_F is an extended configuration of pillars. They are
 *   plugged in when pillars should be 3 tiles apart
 */
/// `SPR_BTSUS_ROAD_Y_REAR_TILE_A`.
pub(crate) const SPR_BTSUS_ROAD_Y_REAR_TILE_A: SpriteID = 2453;
/// `SPR_BTSUS_ROAD_Y_REAR_TILE_B`.
pub(crate) const SPR_BTSUS_ROAD_Y_REAR_TILE_B: SpriteID = 2454;
/// `SPR_BTSUS_Y_FRONT_TILE_A`.
pub(crate) const SPR_BTSUS_Y_FRONT_TILE_A: SpriteID = 2455;
/// `SPR_BTSUS_Y_FRONT_TILE_B`.
pub(crate) const SPR_BTSUS_Y_FRONT_TILE_B: SpriteID = 2456;
/// `SPR_BTSUS_ROAD_Y_REAR_TILE_D`.
pub(crate) const SPR_BTSUS_ROAD_Y_REAR_TILE_D: SpriteID = 2457;
/// `SPR_BTSUS_ROAD_Y_REAR_TILE_C`.
pub(crate) const SPR_BTSUS_ROAD_Y_REAR_TILE_C: SpriteID = 2458;
/// `SPR_BTSUS_Y_FRONT_TILE_D`.
pub(crate) const SPR_BTSUS_Y_FRONT_TILE_D: SpriteID = 2459;
/// `SPR_BTSUS_Y_FRONT_TILE_C`.
pub(crate) const SPR_BTSUS_Y_FRONT_TILE_C: SpriteID = 2460;
/// `SPR_BTSUS_ROAD_X_REAR_TILE_A`.
pub(crate) const SPR_BTSUS_ROAD_X_REAR_TILE_A: SpriteID = 2461;
/// `SPR_BTSUS_ROAD_X_REAR_TILE_B`.
pub(crate) const SPR_BTSUS_ROAD_X_REAR_TILE_B: SpriteID = 2462;
/// `SPR_BTSUS_X_FRONT_TILE_A`.
pub(crate) const SPR_BTSUS_X_FRONT_TILE_A: SpriteID = 2463;
/// `SPR_BTSUS_X_FRONT_TILE_B`.
pub(crate) const SPR_BTSUS_X_FRONT_TILE_B: SpriteID = 2464;
/// `SPR_BTSUS_ROAD_X_REAR_TILE_D`.
pub(crate) const SPR_BTSUS_ROAD_X_REAR_TILE_D: SpriteID = 2465;
/// `SPR_BTSUS_ROAD_X_REAR_TILE_C`.
pub(crate) const SPR_BTSUS_ROAD_X_REAR_TILE_C: SpriteID = 2466;
/// `SPR_BTSUS_X_FRONT_TILE_D`.
pub(crate) const SPR_BTSUS_X_FRONT_TILE_D: SpriteID = 2467;
/// `SPR_BTSUS_X_FRONT_TILE_C`.
pub(crate) const SPR_BTSUS_X_FRONT_TILE_C: SpriteID = 2468;
/// `SPR_BTSUS_RAIL_Y_REAR_TILE_A`.
pub(crate) const SPR_BTSUS_RAIL_Y_REAR_TILE_A: SpriteID = 2469;
/// `SPR_BTSUS_RAIL_Y_REAR_TILE_B`.
pub(crate) const SPR_BTSUS_RAIL_Y_REAR_TILE_B: SpriteID = 2470;
/// `SPR_BTSUS_RAIL_Y_REAR_TILE_D`.
pub(crate) const SPR_BTSUS_RAIL_Y_REAR_TILE_D: SpriteID = 2471;
/// `SPR_BTSUS_RAIL_Y_REAR_TILE_C`.
pub(crate) const SPR_BTSUS_RAIL_Y_REAR_TILE_C: SpriteID = 2472;
/// `SPR_BTSUS_RAIL_X_REAR_TILE_A`.
pub(crate) const SPR_BTSUS_RAIL_X_REAR_TILE_A: SpriteID = 2473;
/// `SPR_BTSUS_RAIL_X_REAR_TILE_B`.
pub(crate) const SPR_BTSUS_RAIL_X_REAR_TILE_B: SpriteID = 2474;
/// `SPR_BTSUS_RAIL_X_REAR_TILE_D`.
pub(crate) const SPR_BTSUS_RAIL_X_REAR_TILE_D: SpriteID = 2475;
/// `SPR_BTSUS_RAIL_X_REAR_TILE_C`.
pub(crate) const SPR_BTSUS_RAIL_X_REAR_TILE_C: SpriteID = 2476;
/// `SPR_BTSUS_Y_PILLAR_TILE_A`.
pub(crate) const SPR_BTSUS_Y_PILLAR_TILE_A: SpriteID = 2477;
/// `SPR_BTSUS_Y_PILLAR_TILE_B`.
pub(crate) const SPR_BTSUS_Y_PILLAR_TILE_B: SpriteID = 2478;
/// `SPR_BTSUS_Y_PILLAR_TILE_D`.
pub(crate) const SPR_BTSUS_Y_PILLAR_TILE_D: SpriteID = 2479;
/// `SPR_BTSUS_Y_PILLAR_TILE_C`.
pub(crate) const SPR_BTSUS_Y_PILLAR_TILE_C: SpriteID = 2480;
/// `SPR_BTSUS_X_PILLAR_TILE_A`.
pub(crate) const SPR_BTSUS_X_PILLAR_TILE_A: SpriteID = 2481;
/// `SPR_BTSUS_X_PILLAR_TILE_B`.
pub(crate) const SPR_BTSUS_X_PILLAR_TILE_B: SpriteID = 2482;
/// `SPR_BTSUS_X_PILLAR_TILE_D`.
pub(crate) const SPR_BTSUS_X_PILLAR_TILE_D: SpriteID = 2483;
/// `SPR_BTSUS_X_PILLAR_TILE_C`.
pub(crate) const SPR_BTSUS_X_PILLAR_TILE_C: SpriteID = 2484;
/// `SPR_BTSUS_RAIL_Y_REAR_TILE_E`.
pub(crate) const SPR_BTSUS_RAIL_Y_REAR_TILE_E: SpriteID = 2485;
/// `SPR_BTSUS_RAIL_X_REAR_TILE_E`.
pub(crate) const SPR_BTSUS_RAIL_X_REAR_TILE_E: SpriteID = 2486;
/// `SPR_BTSUS_ROAD_Y_REAR_TILE_E`.
pub(crate) const SPR_BTSUS_ROAD_Y_REAR_TILE_E: SpriteID = 2487;
/// `SPR_BTSUS_ROAD_X_REAR_TILE_E`.
pub(crate) const SPR_BTSUS_ROAD_X_REAR_TILE_E: SpriteID = 2488;
/// `SPR_BTSUS_Y_FRONT_TILE_E`.
pub(crate) const SPR_BTSUS_Y_FRONT_TILE_E: SpriteID = 2489;
/// `SPR_BTSUS_X_FRONT_TILE_E`.
pub(crate) const SPR_BTSUS_X_FRONT_TILE_E: SpriteID = 2490;
/// `SPR_BTSUS_Y_PILLAR_TILE_E`.
pub(crate) const SPR_BTSUS_Y_PILLAR_TILE_E: SpriteID = 2491;
/// `SPR_BTSUS_X_PILLAR_TILE_E`.
pub(crate) const SPR_BTSUS_X_PILLAR_TILE_E: SpriteID = 2492;
/// `SPR_BTSUS_RAIL_X_REAR_TILE_F`.
pub(crate) const SPR_BTSUS_RAIL_X_REAR_TILE_F: SpriteID = 2493;
/// `SPR_BTSUS_RAIL_Y_REAR_TILE_F`.
pub(crate) const SPR_BTSUS_RAIL_Y_REAR_TILE_F: SpriteID = 2494;
/// `SPR_BTSUS_ROAD_X_REAR_TILE_F`.
pub(crate) const SPR_BTSUS_ROAD_X_REAR_TILE_F: SpriteID = 2495;
/// `SPR_BTSUS_ROAD_Y_REAR_TILE_F`.
pub(crate) const SPR_BTSUS_ROAD_Y_REAR_TILE_F: SpriteID = 2496;
/// `SPR_BTSUS_X_FRONT`.
pub(crate) const SPR_BTSUS_X_FRONT: SpriteID = 2497;
/// `SPR_BTSUS_Y_FRONT`.
pub(crate) const SPR_BTSUS_Y_FRONT: SpriteID = 2498;
/// `SPR_BTSUS_MONO_Y_REAR_TILE_A`.
pub(crate) const SPR_BTSUS_MONO_Y_REAR_TILE_A: SpriteID = 4334;
/// `SPR_BTSUS_MONO_Y_REAR_TILE_B`.
pub(crate) const SPR_BTSUS_MONO_Y_REAR_TILE_B: SpriteID = 4335;
/// `SPR_BTSUS_MONO_Y_REAR_TILE_D`.
pub(crate) const SPR_BTSUS_MONO_Y_REAR_TILE_D: SpriteID = 4336;
/// `SPR_BTSUS_MONO_Y_REAR_TILE_C`.
pub(crate) const SPR_BTSUS_MONO_Y_REAR_TILE_C: SpriteID = 4337;
/// `SPR_BTSUS_MONO_X_REAR_TILE_A`.
pub(crate) const SPR_BTSUS_MONO_X_REAR_TILE_A: SpriteID = 4338;
/// `SPR_BTSUS_MONO_X_REAR_TILE_B`.
pub(crate) const SPR_BTSUS_MONO_X_REAR_TILE_B: SpriteID = 4339;
/// `SPR_BTSUS_MONO_X_REAR_TILE_D`.
pub(crate) const SPR_BTSUS_MONO_X_REAR_TILE_D: SpriteID = 4340;
/// `SPR_BTSUS_MONO_X_REAR_TILE_C`.
pub(crate) const SPR_BTSUS_MONO_X_REAR_TILE_C: SpriteID = 4341;
/// `SPR_BTSUS_MONO_Y_REAR_TILE_E`.
pub(crate) const SPR_BTSUS_MONO_Y_REAR_TILE_E: SpriteID = 4342;
/// `SPR_BTSUS_MONO_X_REAR_TILE_E`.
pub(crate) const SPR_BTSUS_MONO_X_REAR_TILE_E: SpriteID = 4343;
/// `SPR_BTSUS_MONO_X_REAR_TILE_F`.
pub(crate) const SPR_BTSUS_MONO_X_REAR_TILE_F: SpriteID = 4344;
/// `SPR_BTSUS_MONO_Y_REAR_TILE_F`.
pub(crate) const SPR_BTSUS_MONO_Y_REAR_TILE_F: SpriteID = 4345;
/// `SPR_BTSUS_MGLV_Y_REAR_TILE_A`.
pub(crate) const SPR_BTSUS_MGLV_Y_REAR_TILE_A: SpriteID = 4374;
/// `SPR_BTSUS_MGLV_Y_REAR_TILE_B`.
pub(crate) const SPR_BTSUS_MGLV_Y_REAR_TILE_B: SpriteID = 4375;
/// `SPR_BTSUS_MGLV_Y_REAR_TILE_D`.
pub(crate) const SPR_BTSUS_MGLV_Y_REAR_TILE_D: SpriteID = 4376;
/// `SPR_BTSUS_MGLV_Y_REAR_TILE_C`.
pub(crate) const SPR_BTSUS_MGLV_Y_REAR_TILE_C: SpriteID = 4377;
/// `SPR_BTSUS_MGLV_X_REAR_TILE_A`.
pub(crate) const SPR_BTSUS_MGLV_X_REAR_TILE_A: SpriteID = 4378;
/// `SPR_BTSUS_MGLV_X_REAR_TILE_B`.
pub(crate) const SPR_BTSUS_MGLV_X_REAR_TILE_B: SpriteID = 4379;
/// `SPR_BTSUS_MGLV_X_REAR_TILE_D`.
pub(crate) const SPR_BTSUS_MGLV_X_REAR_TILE_D: SpriteID = 4380;
/// `SPR_BTSUS_MGLV_X_REAR_TILE_C`.
pub(crate) const SPR_BTSUS_MGLV_X_REAR_TILE_C: SpriteID = 4381;
/// `SPR_BTSUS_MGLV_Y_REAR_TILE_E`.
pub(crate) const SPR_BTSUS_MGLV_Y_REAR_TILE_E: SpriteID = 4382;
/// `SPR_BTSUS_MGLV_X_REAR_TILE_E`.
pub(crate) const SPR_BTSUS_MGLV_X_REAR_TILE_E: SpriteID = 4383;
/// `SPR_BTSUS_MGLV_X_REAR_TILE_F`.
pub(crate) const SPR_BTSUS_MGLV_X_REAR_TILE_F: SpriteID = 4384;
/// `SPR_BTSUS_MGLV_Y_REAR_TILE_F`.
pub(crate) const SPR_BTSUS_MGLV_Y_REAR_TILE_F: SpriteID = 4385;

/* little concrete bridge. */
/// `SPR_BTCON_RAIL_X`.
pub(crate) const SPR_BTCON_RAIL_X: SpriteID = 2493;
/// `SPR_BTCON_RAIL_Y`.
pub(crate) const SPR_BTCON_RAIL_Y: SpriteID = 2494;
/// `SPR_BTCON_ROAD_X`.
pub(crate) const SPR_BTCON_ROAD_X: SpriteID = 2495;
/// `SPR_BTCON_ROAD_Y`.
pub(crate) const SPR_BTCON_ROAD_Y: SpriteID = 2496;
/// `SPR_BTCON_X_FRONT`.
pub(crate) const SPR_BTCON_X_FRONT: SpriteID = 2497;
/// `SPR_BTCON_Y_FRONT`.
pub(crate) const SPR_BTCON_Y_FRONT: SpriteID = 2498;
/// `SPR_BTCON_X_PILLAR`.
pub(crate) const SPR_BTCON_X_PILLAR: SpriteID = 2505;
/// `SPR_BTCON_Y_PILLAR`.
pub(crate) const SPR_BTCON_Y_PILLAR: SpriteID = 2506;
/// `SPR_BTCON_MONO_X`.
pub(crate) const SPR_BTCON_MONO_X: SpriteID = 4344;
/// `SPR_BTCON_MONO_Y`.
pub(crate) const SPR_BTCON_MONO_Y: SpriteID = 4345;
/// `SPR_BTCON_MGLV_X`.
pub(crate) const SPR_BTCON_MGLV_X: SpriteID = 4384;
/// `SPR_BTCON_MGLV_Y`.
pub(crate) const SPR_BTCON_MGLV_Y: SpriteID = 4385;

/* ramps (for all bridges except wood and tubular?). */
/// `SPR_BTGEN_RAIL_X_SLOPE_DOWN`.
pub(crate) const SPR_BTGEN_RAIL_X_SLOPE_DOWN: SpriteID = 2437;
/// `SPR_BTGEN_RAIL_X_SLOPE_UP`.
pub(crate) const SPR_BTGEN_RAIL_X_SLOPE_UP: SpriteID = 2438;
/// `SPR_BTGEN_RAIL_Y_SLOPE_DOWN`.
pub(crate) const SPR_BTGEN_RAIL_Y_SLOPE_DOWN: SpriteID = 2439;
/// `SPR_BTGEN_RAIL_Y_SLOPE_UP`.
pub(crate) const SPR_BTGEN_RAIL_Y_SLOPE_UP: SpriteID = 2440;
/// `SPR_BTGEN_RAIL_RAMP_X_UP`.
pub(crate) const SPR_BTGEN_RAIL_RAMP_X_UP: SpriteID = 2441;
/// `SPR_BTGEN_RAIL_RAMP_X_DOWN`.
pub(crate) const SPR_BTGEN_RAIL_RAMP_X_DOWN: SpriteID = 2442;
/// `SPR_BTGEN_RAIL_RAMP_Y_UP`.
pub(crate) const SPR_BTGEN_RAIL_RAMP_Y_UP: SpriteID = 2443;
/// `SPR_BTGEN_RAIL_RAMP_Y_DOWN`.
pub(crate) const SPR_BTGEN_RAIL_RAMP_Y_DOWN: SpriteID = 2444;
/// `SPR_BTGEN_ROAD_X_SLOPE_DOWN`.
pub(crate) const SPR_BTGEN_ROAD_X_SLOPE_DOWN: SpriteID = 2445;
/// `SPR_BTGEN_ROAD_X_SLOPE_UP`.
pub(crate) const SPR_BTGEN_ROAD_X_SLOPE_UP: SpriteID = 2446;
/// `SPR_BTGEN_ROAD_Y_SLOPE_DOWN`.
pub(crate) const SPR_BTGEN_ROAD_Y_SLOPE_DOWN: SpriteID = 2447;
/// `SPR_BTGEN_ROAD_Y_SLOPE_UP`.
pub(crate) const SPR_BTGEN_ROAD_Y_SLOPE_UP: SpriteID = 2448;
/// `SPR_BTGEN_ROAD_RAMP_X_UP`.
pub(crate) const SPR_BTGEN_ROAD_RAMP_X_UP: SpriteID = 2449;
/// `SPR_BTGEN_ROAD_RAMP_X_DOWN`.
pub(crate) const SPR_BTGEN_ROAD_RAMP_X_DOWN: SpriteID = 2450;
/// `SPR_BTGEN_ROAD_RAMP_Y_UP`.
pub(crate) const SPR_BTGEN_ROAD_RAMP_Y_UP: SpriteID = 2451;
/// `SPR_BTGEN_ROAD_RAMP_Y_DOWN`.
pub(crate) const SPR_BTGEN_ROAD_RAMP_Y_DOWN: SpriteID = 2452;
/// `SPR_BTGEN_MONO_X_SLOPE_DOWN`.
pub(crate) const SPR_BTGEN_MONO_X_SLOPE_DOWN: SpriteID = 4326;
/// `SPR_BTGEN_MONO_X_SLOPE_UP`.
pub(crate) const SPR_BTGEN_MONO_X_SLOPE_UP: SpriteID = 4327;
/// `SPR_BTGEN_MONO_Y_SLOPE_DOWN`.
pub(crate) const SPR_BTGEN_MONO_Y_SLOPE_DOWN: SpriteID = 4328;
/// `SPR_BTGEN_MONO_Y_SLOPE_UP`.
pub(crate) const SPR_BTGEN_MONO_Y_SLOPE_UP: SpriteID = 4329;
/// `SPR_BTGEN_MONO_RAMP_X_UP`.
pub(crate) const SPR_BTGEN_MONO_RAMP_X_UP: SpriteID = 4330;
/// `SPR_BTGEN_MONO_RAMP_X_DOWN`.
pub(crate) const SPR_BTGEN_MONO_RAMP_X_DOWN: SpriteID = 4331;
/// `SPR_BTGEN_MONO_RAMP_Y_UP`.
pub(crate) const SPR_BTGEN_MONO_RAMP_Y_UP: SpriteID = 4332;
/// `SPR_BTGEN_MONO_RAMP_Y_DOWN`.
pub(crate) const SPR_BTGEN_MONO_RAMP_Y_DOWN: SpriteID = 4333;
/// `SPR_BTGEN_MGLV_X_SLOPE_DOWN`.
pub(crate) const SPR_BTGEN_MGLV_X_SLOPE_DOWN: SpriteID = 4366;
/// `SPR_BTGEN_MGLV_X_SLOPE_UP`.
pub(crate) const SPR_BTGEN_MGLV_X_SLOPE_UP: SpriteID = 4367;
/// `SPR_BTGEN_MGLV_Y_SLOPE_DOWN`.
pub(crate) const SPR_BTGEN_MGLV_Y_SLOPE_DOWN: SpriteID = 4368;
/// `SPR_BTGEN_MGLV_Y_SLOPE_UP`.
pub(crate) const SPR_BTGEN_MGLV_Y_SLOPE_UP: SpriteID = 4369;
/// `SPR_BTGEN_MGLV_RAMP_X_UP`.
pub(crate) const SPR_BTGEN_MGLV_RAMP_X_UP: SpriteID = 4370;
/// `SPR_BTGEN_MGLV_RAMP_X_DOWN`.
pub(crate) const SPR_BTGEN_MGLV_RAMP_X_DOWN: SpriteID = 4371;
/// `SPR_BTGEN_MGLV_RAMP_Y_UP`.
pub(crate) const SPR_BTGEN_MGLV_RAMP_Y_UP: SpriteID = 4372;
/// `SPR_BTGEN_MGLV_RAMP_Y_DOWN`.
pub(crate) const SPR_BTGEN_MGLV_RAMP_Y_DOWN: SpriteID = 4373;

/* Recolour sprites. */
/// `PALETTE_RECOLOUR_START`: First recolour sprite for company colours.
pub const PALETTE_RECOLOUR_START: PaletteID = 775;
/// `PALETTE_TO_BARE_LAND`: sets colour to bare land stuff for rail, road and crossings
pub const PALETTE_TO_BARE_LAND: PaletteID = 791;
/// `PALETTE_TO_BLUE`.
pub const PALETTE_TO_BLUE: PaletteID = 783;
/// `PALETTE_TO_BROWN`.
pub const PALETTE_TO_BROWN: PaletteID = 788;
/// `PALETTE_TO_CREAM`.
pub const PALETTE_TO_CREAM: PaletteID = 784;
/// `PALETTE_TO_DARK_BLUE`.
pub const PALETTE_TO_DARK_BLUE: PaletteID = 775;
/// `PALETTE_TO_DARK_GREEN`.
pub const PALETTE_TO_DARK_GREEN: PaletteID = 782;
/// `PALETTE_TO_GREEN`.
pub const PALETTE_TO_GREEN: PaletteID = 781;
/// `PALETTE_TO_GREY`.
pub const PALETTE_TO_GREY: PaletteID = 789;
/// `PALETTE_TO_MAUVE`.
pub const PALETTE_TO_MAUVE: PaletteID = 785;
/// `PALETTE_TO_ORANGE`.
pub const PALETTE_TO_ORANGE: PaletteID = 787;
/// `PALETTE_TO_PALE_GREEN`.
pub const PALETTE_TO_PALE_GREEN: PaletteID = 776;
/// `PALETTE_TO_PINK`.
pub const PALETTE_TO_PINK: PaletteID = 777;
/// `PALETTE_TO_PURPLE`.
pub const PALETTE_TO_PURPLE: PaletteID = 786;
/// `PALETTE_TO_RED`.
pub const PALETTE_TO_RED: PaletteID = 779;
/// `PALETTE_TO_WHITE`.
pub const PALETTE_TO_WHITE: PaletteID = 790;
/// `PALETTE_TO_YELLOW`.
pub const PALETTE_TO_YELLOW: PaletteID = 778;

// The images of the toolbars and of their menus.
/// `SPR_IMG_AIRPLANESLIST`.
pub const SPR_IMG_AIRPLANESLIST: SpriteID = 734;
/// `SPR_IMG_AIRPORT`.
pub const SPR_IMG_AIRPORT: SpriteID = 744;
/// `SPR_IMG_BUILDAIR`.
pub const SPR_IMG_BUILDAIR: SpriteID = 730;
/// `SPR_IMG_BUILDRAIL`.
pub const SPR_IMG_BUILDRAIL: SpriteID = 727;
/// `SPR_IMG_BUILDROAD`.
pub const SPR_IMG_BUILDROAD: SpriteID = 728;
/// `SPR_IMG_BUILDTRAMS`.
pub const SPR_IMG_BUILDTRAMS: SpriteID = SPR_OPENTTD_BASE + 179;
/// `SPR_IMG_BUILDWATER`.
pub const SPR_IMG_BUILDWATER: SpriteID = 729;
/// `SPR_IMG_BUILD_CANAL`.
pub const SPR_IMG_BUILD_CANAL: SpriteID = SPR_OPENTTD_BASE + 88;
/// `SPR_IMG_COMPANY_FINANCE`.
pub const SPR_IMG_COMPANY_FINANCE: SpriteID = 737;
/// `SPR_IMG_COMPANY_GENERAL`.
pub const SPR_IMG_COMPANY_GENERAL: SpriteID = 743;
/// `SPR_IMG_COMPANY_LEAGUE`.
pub const SPR_IMG_COMPANY_LEAGUE: SpriteID = 684;
/// `SPR_IMG_COMPANY_LIST`.
pub const SPR_IMG_COMPANY_LIST: SpriteID = 1299;
/// `SPR_IMG_FASTFORWARD`.
pub const SPR_IMG_FASTFORWARD: SpriteID = SPR_OPENTTD_BASE + 90;
/// `SPR_IMG_GOAL`.
pub const SPR_IMG_GOAL: SpriteID = SPR_OPENTTD_BASE + 171;
/// `SPR_IMG_GRAPHS`.
pub const SPR_IMG_GRAPHS: SpriteID = 745;
/// `SPR_IMG_INDUSTRY`.
pub const SPR_IMG_INDUSTRY: SpriteID = 741;
/// `SPR_IMG_LANDSCAPING`.
pub const SPR_IMG_LANDSCAPING: SpriteID = 4083;
/// `SPR_IMG_MESSAGES`.
pub const SPR_IMG_MESSAGES: SpriteID = 680;
/// `SPR_IMG_MUSIC`.
pub const SPR_IMG_MUSIC: SpriteID = 713;
/// `SPR_IMG_PAUSE`.
pub const SPR_IMG_PAUSE: SpriteID = 726;
/// `SPR_IMG_PLANTTREES`.
pub const SPR_IMG_PLANTTREES: SpriteID = 742;
/// `SPR_IMG_SAVE`.
pub const SPR_IMG_SAVE: SpriteID = 724;
/// `SPR_IMG_SETTINGS`.
pub const SPR_IMG_SETTINGS: SpriteID = 751;
/// `SPR_IMG_SHIPLIST`.
pub const SPR_IMG_SHIPLIST: SpriteID = 733;
/// `SPR_IMG_SIGN`.
pub const SPR_IMG_SIGN: SpriteID = 4082;
/// `SPR_IMG_SMALLMAP`.
pub const SPR_IMG_SMALLMAP: SpriteID = 708;
/// `SPR_IMG_STORY_BOOK`.
pub const SPR_IMG_STORY_BOOK: SpriteID = SPR_OPENTTD_BASE + 169;
/// `SPR_IMG_SUBSIDIES`.
pub const SPR_IMG_SUBSIDIES: SpriteID = 679;
/// `SPR_IMG_SWITCH_TOOLBAR`.
pub const SPR_IMG_SWITCH_TOOLBAR: SpriteID = SPR_OPENTTD_BASE + 144;
/// `SPR_IMG_TOWN`.
pub const SPR_IMG_TOWN: SpriteID = 4077;
/// `SPR_IMG_TRAINLIST`.
pub const SPR_IMG_TRAINLIST: SpriteID = 731;
/// `SPR_IMG_TRUCKLIST`.
pub const SPR_IMG_TRUCKLIST: SpriteID = 732;
/// `SPR_EMPTY`: empty (transparent blue) sprite.
pub const SPR_EMPTY: SpriteID = 4078;
/// `SPR_LOCK`: lock icon (for password protected servers).
pub const SPR_LOCK: SpriteID = SPR_OPENTTD_BASE + 40;
/// `SPR_WARNING_SIGN`: warning sign (shown if there are any newgrf errors).
pub const SPR_WARNING_SIGN: SpriteID = SPR_OPENTTD_BASE + 43;
/// `SPR_PROFIT_NA`: the profit of a vehicle that is too young for one.
pub const SPR_PROFIT_NA: SpriteID = SPR_OPENTTD_BASE + 154;
/// `SPR_PROFIT_NEGATIVE`.
pub const SPR_PROFIT_NEGATIVE: SpriteID = SPR_OPENTTD_BASE + 155;
/// `SPR_PROFIT_SOME`.
pub const SPR_PROFIT_SOME: SpriteID = SPR_OPENTTD_BASE + 156;
/// `SPR_PROFIT_LOT`.
pub const SPR_PROFIT_LOT: SpriteID = SPR_OPENTTD_BASE + 157;
/// `SPR_FLAG_VEH_STOPPED`.
pub const SPR_FLAG_VEH_STOPPED: SpriteID = 3090;
/// `SPR_FLAG_VEH_RUNNING`.
pub const SPR_FLAG_VEH_RUNNING: SpriteID = 3091;
/// `SPR_CURSOR_QUERY`.
pub const SPR_CURSOR_QUERY: CursorID = 719;
/// Recolour sprite for reddish churches (`PALETTE_CHURCH_RED`), used only by the church.
pub const PALETTE_CHURCH_RED: PaletteID = 1438;
/// Recolour sprite for white churches (`PALETTE_CHURCH_CREAM`), used only by the church.
pub const PALETTE_CHURCH_CREAM: PaletteID = 1439;
/// Coloured circle, used for server compatibility and installed content (`SPR_BLOT`).
pub const SPR_BLOT: SpriteID = SPR_OPENTTD_BASE + 39;
/// `SPR_EXTRA_MENU`.
pub const SPR_EXTRA_MENU: SpriteID = SPR_OPENTTD_BASE + 191;
/// `SPR_CURSOR_TOWN`.
pub const SPR_CURSOR_TOWN: CursorID = 4080;
/// `SPR_CURSOR_TRANSMITTER`.
pub const SPR_CURSOR_TRANSMITTER: CursorID = 4089;

// Stations.
/// `SPR_NEWHELIPAD`.
pub(crate) const SPR_NEWHELIPAD: SpriteID = SPR_AIRPORTX_BASE + 12;
/// `SPR_GRASS_RIGHT`.
pub(crate) const SPR_GRASS_RIGHT: SpriteID = SPR_AIRPORTX_BASE + 13;
/// `SPR_GRASS_LEFT`.
pub(crate) const SPR_GRASS_LEFT: SpriteID = SPR_AIRPORTX_BASE + 14;
/// `SPR_BUS_STOP_DT_Y_W`.
pub(crate) const SPR_BUS_STOP_DT_Y_W: SpriteID = SPR_ROADSTOP_BASE;
/// `SPR_BUS_STOP_DT_Y_E`.
pub(crate) const SPR_BUS_STOP_DT_Y_E: SpriteID = SPR_ROADSTOP_BASE + 1;
/// `SPR_BUS_STOP_DT_X_W`.
pub(crate) const SPR_BUS_STOP_DT_X_W: SpriteID = SPR_ROADSTOP_BASE + 2;
/// `SPR_BUS_STOP_DT_X_E`.
pub(crate) const SPR_BUS_STOP_DT_X_E: SpriteID = SPR_ROADSTOP_BASE + 3;
/// `SPR_TRUCK_STOP_DT_Y_W`.
pub(crate) const SPR_TRUCK_STOP_DT_Y_W: SpriteID = SPR_ROADSTOP_BASE + 4;
/// `SPR_TRUCK_STOP_DT_Y_E`.
pub(crate) const SPR_TRUCK_STOP_DT_Y_E: SpriteID = SPR_ROADSTOP_BASE + 5;
/// `SPR_TRUCK_STOP_DT_X_W`.
pub(crate) const SPR_TRUCK_STOP_DT_X_W: SpriteID = SPR_ROADSTOP_BASE + 6;
/// `SPR_TRUCK_STOP_DT_X_E`.
pub(crate) const SPR_TRUCK_STOP_DT_X_E: SpriteID = SPR_ROADSTOP_BASE + 7;
/// `SPR_ROAD_WAYPOINT_Y_W`.
pub(crate) const SPR_ROAD_WAYPOINT_Y_W: SpriteID = SPR_ROAD_WAYPOINTS_BASE;
/// `SPR_ROAD_WAYPOINT_Y_E`.
pub(crate) const SPR_ROAD_WAYPOINT_Y_E: SpriteID = SPR_ROAD_WAYPOINTS_BASE + 1;
/// `SPR_ROAD_WAYPOINT_X_W`.
pub(crate) const SPR_ROAD_WAYPOINT_X_W: SpriteID = SPR_ROAD_WAYPOINTS_BASE + 2;
/// `SPR_ROAD_WAYPOINT_X_E`.
pub(crate) const SPR_ROAD_WAYPOINT_X_E: SpriteID = SPR_ROAD_WAYPOINTS_BASE + 3;
/// `SPR_TRANSMITTER`.
pub(crate) const SPR_TRANSMITTER: SpriteID = 2601;
/// `SPR_RAIL_TRACK_Y_SNOW`.
pub(crate) const SPR_RAIL_TRACK_Y_SNOW: SpriteID = 1037;
/// `SPR_RAIL_TRACK_X_SNOW`.
pub(crate) const SPR_RAIL_TRACK_X_SNOW: SpriteID = 1038;
/// `SPR_RAIL_PLATFORM_X_REAR`.
pub(crate) const SPR_RAIL_PLATFORM_X_REAR: SpriteID = 1070;
/// `SPR_RAIL_PLATFORM_Y_REAR`.
pub(crate) const SPR_RAIL_PLATFORM_Y_REAR: SpriteID = 1071;
/// `SPR_RAIL_PLATFORM_X_FRONT`.
pub(crate) const SPR_RAIL_PLATFORM_X_FRONT: SpriteID = 1072;
/// `SPR_RAIL_PLATFORM_BUILDING_X`.
pub(crate) const SPR_RAIL_PLATFORM_BUILDING_X: SpriteID = 1073;
/// `SPR_RAIL_PLATFORM_BUILDING_Y`.
pub(crate) const SPR_RAIL_PLATFORM_BUILDING_Y: SpriteID = 1074;
/// `SPR_RAIL_PLATFORM_PILLARS_Y_FRONT`.
pub(crate) const SPR_RAIL_PLATFORM_PILLARS_Y_FRONT: SpriteID = 1075;
/// `SPR_RAIL_PLATFORM_PILLARS_X_REAR`.
pub(crate) const SPR_RAIL_PLATFORM_PILLARS_X_REAR: SpriteID = 1076;
/// `SPR_RAIL_PLATFORM_PILLARS_Y_REAR`.
pub(crate) const SPR_RAIL_PLATFORM_PILLARS_Y_REAR: SpriteID = 1077;
/// `SPR_RAIL_PLATFORM_PILLARS_X_FRONT`.
pub(crate) const SPR_RAIL_PLATFORM_PILLARS_X_FRONT: SpriteID = 1078;
/// `SPR_RAIL_ROOF_STRUCTURE_X_TILE_A`.
pub(crate) const SPR_RAIL_ROOF_STRUCTURE_X_TILE_A: SpriteID = 1079;
/// `SPR_RAIL_ROOF_STRUCTURE_Y_TILE_A`.
pub(crate) const SPR_RAIL_ROOF_STRUCTURE_Y_TILE_A: SpriteID = 1080;
/// `SPR_RAIL_ROOF_STRUCTURE_X_TILE_B`.
pub(crate) const SPR_RAIL_ROOF_STRUCTURE_X_TILE_B: SpriteID = 1081;
/// `SPR_RAIL_ROOF_STRUCTURE_Y_TILE_B`.
pub(crate) const SPR_RAIL_ROOF_STRUCTURE_Y_TILE_B: SpriteID = 1082;
/// `SPR_RAIL_ROOF_GLASS_X_TILE_A`.
pub(crate) const SPR_RAIL_ROOF_GLASS_X_TILE_A: SpriteID = 1083;
/// `SPR_RAIL_ROOF_GLASS_Y_TILE_A`.
pub(crate) const SPR_RAIL_ROOF_GLASS_Y_TILE_A: SpriteID = 1084;
/// `SPR_RAIL_ROOF_GLASS_X_TILE_B`.
pub(crate) const SPR_RAIL_ROOF_GLASS_X_TILE_B: SpriteID = 1085;
/// `SPR_RAIL_ROOF_GLASS_Y_TILE_B`.
pub(crate) const SPR_RAIL_ROOF_GLASS_Y_TILE_B: SpriteID = 1086;
/// `SPR_MONO_TRACK_X`.
pub(crate) const SPR_MONO_TRACK_X: SpriteID = 1094;
/// `SPR_MONO_TRACK_Y_SNOW`.
pub(crate) const SPR_MONO_TRACK_Y_SNOW: SpriteID = 1119;
/// `SPR_MONO_TRACK_X_SNOW`.
pub(crate) const SPR_MONO_TRACK_X_SNOW: SpriteID = 1120;
/// `SPR_MGLV_TRACK_X`.
pub(crate) const SPR_MGLV_TRACK_X: SpriteID = 1176;
/// `SPR_MGLV_TRACK_Y_SNOW`.
pub(crate) const SPR_MGLV_TRACK_Y_SNOW: SpriteID = 1184;
/// `SPR_MGLV_TRACK_X_SNOW`.
pub(crate) const SPR_MGLV_TRACK_X_SNOW: SpriteID = 1185;
/// `SPR_WAYPOINT_X_1`.
pub(crate) const SPR_WAYPOINT_X_1: SpriteID = SPR_OPENTTD_BASE + 78;
/// `SPR_WAYPOINT_X_2`.
pub(crate) const SPR_WAYPOINT_X_2: SpriteID = SPR_OPENTTD_BASE + 79;
/// `SPR_WAYPOINT_Y_1`.
pub(crate) const SPR_WAYPOINT_Y_1: SpriteID = SPR_OPENTTD_BASE + 80;
/// `SPR_WAYPOINT_Y_2`.
pub(crate) const SPR_WAYPOINT_Y_2: SpriteID = SPR_OPENTTD_BASE + 81;
/// `SPR_ROAD_PAVED_STRAIGHT_Y`.
pub(crate) const SPR_ROAD_PAVED_STRAIGHT_Y: SpriteID = 1313;
/// `SPR_ROAD_PAVED_STRAIGHT_X`.
pub(crate) const SPR_ROAD_PAVED_STRAIGHT_X: SpriteID = 1314;
/// `SPR_HELIPORT`.
pub(crate) const SPR_HELIPORT: SpriteID = 2633;
/// `SPR_AIRPORT_APRON`.
pub(crate) const SPR_AIRPORT_APRON: SpriteID = 2634;
/// `SPR_AIRPORT_AIRCRAFT_STAND`.
pub(crate) const SPR_AIRPORT_AIRCRAFT_STAND: SpriteID = 2635;
/// `SPR_AIRPORT_TAXIWAY_NS_WEST`.
pub(crate) const SPR_AIRPORT_TAXIWAY_NS_WEST: SpriteID = 2636;
/// `SPR_AIRPORT_TAXIWAY_EW_SOUTH`.
pub(crate) const SPR_AIRPORT_TAXIWAY_EW_SOUTH: SpriteID = 2637;
/// `SPR_AIRPORT_TAXIWAY_XING_SOUTH`.
pub(crate) const SPR_AIRPORT_TAXIWAY_XING_SOUTH: SpriteID = 2638;
/// `SPR_AIRPORT_TAXIWAY_XING_WEST`.
pub(crate) const SPR_AIRPORT_TAXIWAY_XING_WEST: SpriteID = 2639;
/// `SPR_AIRPORT_TAXIWAY_NS_CTR`.
pub(crate) const SPR_AIRPORT_TAXIWAY_NS_CTR: SpriteID = 2640;
/// `SPR_AIRPORT_TAXIWAY_XING_EAST`.
pub(crate) const SPR_AIRPORT_TAXIWAY_XING_EAST: SpriteID = 2641;
/// `SPR_AIRPORT_TAXIWAY_NS_EAST`.
pub(crate) const SPR_AIRPORT_TAXIWAY_NS_EAST: SpriteID = 2642;
/// `SPR_AIRPORT_TAXIWAY_EW_NORTH`.
pub(crate) const SPR_AIRPORT_TAXIWAY_EW_NORTH: SpriteID = 2643;
/// `SPR_AIRPORT_TAXIWAY_EW_CTR`.
pub(crate) const SPR_AIRPORT_TAXIWAY_EW_CTR: SpriteID = 2644;
/// `SPR_AIRPORT_RUNWAY_EXIT_A`.
pub(crate) const SPR_AIRPORT_RUNWAY_EXIT_A: SpriteID = 2645;
/// `SPR_AIRPORT_RUNWAY_EXIT_B`.
pub(crate) const SPR_AIRPORT_RUNWAY_EXIT_B: SpriteID = 2646;
/// `SPR_AIRPORT_RUNWAY_EXIT_C`.
pub(crate) const SPR_AIRPORT_RUNWAY_EXIT_C: SpriteID = 2647;
/// `SPR_AIRPORT_RUNWAY_EXIT_D`.
pub(crate) const SPR_AIRPORT_RUNWAY_EXIT_D: SpriteID = 2648;
/// `SPR_AIRPORT_RUNWAY_END`.
pub(crate) const SPR_AIRPORT_RUNWAY_END: SpriteID = 2649;
/// `SPR_AIRPORT_TERMINAL_A`.
pub(crate) const SPR_AIRPORT_TERMINAL_A: SpriteID = 2650;
/// `SPR_AIRPORT_TOWER`.
pub(crate) const SPR_AIRPORT_TOWER: SpriteID = 2651;
/// `SPR_AIRPORT_CONCOURSE`.
pub(crate) const SPR_AIRPORT_CONCOURSE: SpriteID = 2652;
/// `SPR_AIRPORT_TERMINAL_B`.
pub(crate) const SPR_AIRPORT_TERMINAL_B: SpriteID = 2653;
/// `SPR_AIRPORT_TERMINAL_C`.
pub(crate) const SPR_AIRPORT_TERMINAL_C: SpriteID = 2654;
/// `SPR_AIRPORT_HANGAR_FRONT`.
pub(crate) const SPR_AIRPORT_HANGAR_FRONT: SpriteID = 2655;
/// `SPR_AIRPORT_HANGAR_REAR`.
pub(crate) const SPR_AIRPORT_HANGAR_REAR: SpriteID = 2656;
/// `SPR_AIRFIELD_HANGAR_FRONT`.
pub(crate) const SPR_AIRFIELD_HANGAR_FRONT: SpriteID = 2657;
/// `SPR_AIRFIELD_HANGAR_REAR`.
pub(crate) const SPR_AIRFIELD_HANGAR_REAR: SpriteID = 2658;
/// `SPR_AIRPORT_JETWAY_1`.
pub(crate) const SPR_AIRPORT_JETWAY_1: SpriteID = 2659;
/// `SPR_AIRPORT_JETWAY_2`.
pub(crate) const SPR_AIRPORT_JETWAY_2: SpriteID = 2660;
/// `SPR_AIRPORT_JETWAY_3`.
pub(crate) const SPR_AIRPORT_JETWAY_3: SpriteID = 2661;
/// `SPR_AIRPORT_PASSENGER_TUNNEL`.
pub(crate) const SPR_AIRPORT_PASSENGER_TUNNEL: SpriteID = 2662;
/// `SPR_AIRPORT_FENCE_Y`.
pub(crate) const SPR_AIRPORT_FENCE_Y: SpriteID = 2663;
/// `SPR_AIRPORT_FENCE_X`.
pub(crate) const SPR_AIRPORT_FENCE_X: SpriteID = 2664;
/// `SPR_AIRFIELD_TERM_A`.
pub(crate) const SPR_AIRFIELD_TERM_A: SpriteID = 2665;
/// `SPR_AIRFIELD_TERM_B`.
pub(crate) const SPR_AIRFIELD_TERM_B: SpriteID = 2666;
/// `SPR_AIRFIELD_TERM_C_GROUND`.
pub(crate) const SPR_AIRFIELD_TERM_C_GROUND: SpriteID = 2667;
/// `SPR_AIRFIELD_TERM_C_BUILD`.
pub(crate) const SPR_AIRFIELD_TERM_C_BUILD: SpriteID = 2668;
/// `SPR_AIRFIELD_APRON_A`.
pub(crate) const SPR_AIRFIELD_APRON_A: SpriteID = 2669;
/// `SPR_AIRFIELD_APRON_B`.
pub(crate) const SPR_AIRFIELD_APRON_B: SpriteID = 2670;
/// `SPR_AIRFIELD_APRON_C`.
pub(crate) const SPR_AIRFIELD_APRON_C: SpriteID = 2671;
/// `SPR_AIRFIELD_APRON_D`.
pub(crate) const SPR_AIRFIELD_APRON_D: SpriteID = 2672;
/// `SPR_AIRFIELD_RUNWAY_NEAR_END`.
pub(crate) const SPR_AIRFIELD_RUNWAY_NEAR_END: SpriteID = 2673;
/// `SPR_AIRFIELD_RUNWAY_MIDDLE`.
pub(crate) const SPR_AIRFIELD_RUNWAY_MIDDLE: SpriteID = 2674;
/// `SPR_AIRFIELD_RUNWAY_FAR_END`.
pub(crate) const SPR_AIRFIELD_RUNWAY_FAR_END: SpriteID = 2675;
/// `SPR_AIRFIELD_WIND_1`.
pub(crate) const SPR_AIRFIELD_WIND_1: SpriteID = 2676;
/// `SPR_AIRFIELD_WIND_2`.
pub(crate) const SPR_AIRFIELD_WIND_2: SpriteID = 2677;
/// `SPR_AIRFIELD_WIND_3`.
pub(crate) const SPR_AIRFIELD_WIND_3: SpriteID = 2678;
/// `SPR_AIRFIELD_WIND_4`.
pub(crate) const SPR_AIRFIELD_WIND_4: SpriteID = 2679;
/// `SPR_AIRPORT_RADAR_1`.
pub(crate) const SPR_AIRPORT_RADAR_1: SpriteID = 2680;
/// `SPR_AIRPORT_RADAR_2`.
pub(crate) const SPR_AIRPORT_RADAR_2: SpriteID = 2681;
/// `SPR_AIRPORT_RADAR_3`.
pub(crate) const SPR_AIRPORT_RADAR_3: SpriteID = 2682;
/// `SPR_AIRPORT_RADAR_4`.
pub(crate) const SPR_AIRPORT_RADAR_4: SpriteID = 2683;
/// `SPR_AIRPORT_RADAR_5`.
pub(crate) const SPR_AIRPORT_RADAR_5: SpriteID = 2684;
/// `SPR_AIRPORT_RADAR_6`.
pub(crate) const SPR_AIRPORT_RADAR_6: SpriteID = 2685;
/// `SPR_AIRPORT_RADAR_7`.
pub(crate) const SPR_AIRPORT_RADAR_7: SpriteID = 2686;
/// `SPR_AIRPORT_RADAR_8`.
pub(crate) const SPR_AIRPORT_RADAR_8: SpriteID = 2687;
/// `SPR_AIRPORT_RADAR_9`.
pub(crate) const SPR_AIRPORT_RADAR_9: SpriteID = 2688;
/// `SPR_AIRPORT_RADAR_A`.
pub(crate) const SPR_AIRPORT_RADAR_A: SpriteID = 2689;
/// `SPR_AIRPORT_RADAR_B`.
pub(crate) const SPR_AIRPORT_RADAR_B: SpriteID = 2690;
/// `SPR_AIRPORT_RADAR_C`.
pub(crate) const SPR_AIRPORT_RADAR_C: SpriteID = 2691;
/// `SPR_AIRPORT_HELIPAD`.
pub(crate) const SPR_AIRPORT_HELIPAD: SpriteID = SPR_OPENTTD_BASE + 86;
/// `SPR_AIRPORT_HELIDEPOT_OFFICE`.
pub(crate) const SPR_AIRPORT_HELIDEPOT_OFFICE: SpriteID = 2095;
/// `SPR_BUS_STOP_NE_GROUND`.
pub(crate) const SPR_BUS_STOP_NE_GROUND: SpriteID = 2692;
/// `SPR_BUS_STOP_SE_GROUND`.
pub(crate) const SPR_BUS_STOP_SE_GROUND: SpriteID = 2693;
/// `SPR_BUS_STOP_SW_GROUND`.
pub(crate) const SPR_BUS_STOP_SW_GROUND: SpriteID = 2694;
/// `SPR_BUS_STOP_NW_GROUND`.
pub(crate) const SPR_BUS_STOP_NW_GROUND: SpriteID = 2695;
/// `SPR_BUS_STOP_NE_BUILD_A`.
pub(crate) const SPR_BUS_STOP_NE_BUILD_A: SpriteID = 2696;
/// `SPR_BUS_STOP_SE_BUILD_A`.
pub(crate) const SPR_BUS_STOP_SE_BUILD_A: SpriteID = 2697;
/// `SPR_BUS_STOP_SW_BUILD_A`.
pub(crate) const SPR_BUS_STOP_SW_BUILD_A: SpriteID = 2698;
/// `SPR_BUS_STOP_NW_BUILD_A`.
pub(crate) const SPR_BUS_STOP_NW_BUILD_A: SpriteID = 2699;
/// `SPR_BUS_STOP_NE_BUILD_B`.
pub(crate) const SPR_BUS_STOP_NE_BUILD_B: SpriteID = 2700;
/// `SPR_BUS_STOP_SE_BUILD_B`.
pub(crate) const SPR_BUS_STOP_SE_BUILD_B: SpriteID = 2701;
/// `SPR_BUS_STOP_SW_BUILD_B`.
pub(crate) const SPR_BUS_STOP_SW_BUILD_B: SpriteID = 2702;
/// `SPR_BUS_STOP_NW_BUILD_B`.
pub(crate) const SPR_BUS_STOP_NW_BUILD_B: SpriteID = 2703;
/// `SPR_BUS_STOP_NE_BUILD_C`.
pub(crate) const SPR_BUS_STOP_NE_BUILD_C: SpriteID = 2704;
/// `SPR_BUS_STOP_SE_BUILD_C`.
pub(crate) const SPR_BUS_STOP_SE_BUILD_C: SpriteID = 2705;
/// `SPR_BUS_STOP_SW_BUILD_C`.
pub(crate) const SPR_BUS_STOP_SW_BUILD_C: SpriteID = 2706;
/// `SPR_BUS_STOP_NW_BUILD_C`.
pub(crate) const SPR_BUS_STOP_NW_BUILD_C: SpriteID = 2707;
/// `SPR_TRUCK_STOP_NE_GROUND`.
pub(crate) const SPR_TRUCK_STOP_NE_GROUND: SpriteID = 2708;
/// `SPR_TRUCK_STOP_SE_GROUND`.
pub(crate) const SPR_TRUCK_STOP_SE_GROUND: SpriteID = 2709;
/// `SPR_TRUCK_STOP_SW_GROUND`.
pub(crate) const SPR_TRUCK_STOP_SW_GROUND: SpriteID = 2710;
/// `SPR_TRUCK_STOP_NW_GROUND`.
pub(crate) const SPR_TRUCK_STOP_NW_GROUND: SpriteID = 2711;
/// `SPR_TRUCK_STOP_NE_BUILD_A`.
pub(crate) const SPR_TRUCK_STOP_NE_BUILD_A: SpriteID = 2712;
/// `SPR_TRUCK_STOP_SE_BUILD_A`.
pub(crate) const SPR_TRUCK_STOP_SE_BUILD_A: SpriteID = 2713;
/// `SPR_TRUCK_STOP_SW_BUILD_A`.
pub(crate) const SPR_TRUCK_STOP_SW_BUILD_A: SpriteID = 2714;
/// `SPR_TRUCK_STOP_NW_BUILD_A`.
pub(crate) const SPR_TRUCK_STOP_NW_BUILD_A: SpriteID = 2715;
/// `SPR_TRUCK_STOP_NE_BUILD_B`.
pub(crate) const SPR_TRUCK_STOP_NE_BUILD_B: SpriteID = 2716;
/// `SPR_TRUCK_STOP_SE_BUILD_B`.
pub(crate) const SPR_TRUCK_STOP_SE_BUILD_B: SpriteID = 2717;
/// `SPR_TRUCK_STOP_SW_BUILD_B`.
pub(crate) const SPR_TRUCK_STOP_SW_BUILD_B: SpriteID = 2718;
/// `SPR_TRUCK_STOP_NW_BUILD_B`.
pub(crate) const SPR_TRUCK_STOP_NW_BUILD_B: SpriteID = 2719;
/// `SPR_TRUCK_STOP_NE_BUILD_C`.
pub(crate) const SPR_TRUCK_STOP_NE_BUILD_C: SpriteID = 2720;
/// `SPR_TRUCK_STOP_SE_BUILD_C`.
pub(crate) const SPR_TRUCK_STOP_SE_BUILD_C: SpriteID = 2721;
/// `SPR_TRUCK_STOP_SW_BUILD_C`.
pub(crate) const SPR_TRUCK_STOP_SW_BUILD_C: SpriteID = 2722;
/// `SPR_TRUCK_STOP_NW_BUILD_C`.
pub(crate) const SPR_TRUCK_STOP_NW_BUILD_C: SpriteID = 2723;
/// `SPR_DOCK_SLOPE_NE`.
pub(crate) const SPR_DOCK_SLOPE_NE: SpriteID = 2727;
/// `SPR_DOCK_SLOPE_SE`.
pub(crate) const SPR_DOCK_SLOPE_SE: SpriteID = 2728;
/// `SPR_DOCK_SLOPE_SW`.
pub(crate) const SPR_DOCK_SLOPE_SW: SpriteID = 2729;
/// `SPR_DOCK_SLOPE_NW`.
pub(crate) const SPR_DOCK_SLOPE_NW: SpriteID = 2730;
/// `SPR_DOCK_FLAT_X`.
pub(crate) const SPR_DOCK_FLAT_X: SpriteID = 2731;
/// `SPR_DOCK_FLAT_Y`.
pub(crate) const SPR_DOCK_FLAT_Y: SpriteID = 2732;
/// `SPR_IMG_BUOY`.
pub(crate) const SPR_IMG_BUOY: SpriteID = 693;

// Industries and objects.
/// `SPR_LIGHTHOUSE`.
pub(crate) const SPR_LIGHTHOUSE: SpriteID = 2602;
/// `SPR_TINYHQ_NORTH`.
pub(crate) const SPR_TINYHQ_NORTH: SpriteID = 2603;
/// `SPR_TINYHQ_EAST`.
pub(crate) const SPR_TINYHQ_EAST: SpriteID = 2604;
/// `SPR_TINYHQ_WEST`.
pub(crate) const SPR_TINYHQ_WEST: SpriteID = 2605;
/// `SPR_TINYHQ_SOUTH`.
pub(crate) const SPR_TINYHQ_SOUTH: SpriteID = 2606;
/// `SPR_SMALLHQ_NORTH`.
pub(crate) const SPR_SMALLHQ_NORTH: SpriteID = 2607;
/// `SPR_SMALLHQ_EAST`.
pub(crate) const SPR_SMALLHQ_EAST: SpriteID = 2608;
/// `SPR_SMALLHQ_WEST`.
pub(crate) const SPR_SMALLHQ_WEST: SpriteID = 2609;
/// `SPR_SMALLHQ_SOUTH`.
pub(crate) const SPR_SMALLHQ_SOUTH: SpriteID = 2610;
/// `SPR_MEDIUMHQ_NORTH`.
pub(crate) const SPR_MEDIUMHQ_NORTH: SpriteID = 2611;
/// `SPR_MEDIUMHQ_NORTH_WALL`.
pub(crate) const SPR_MEDIUMHQ_NORTH_WALL: SpriteID = 2612;
/// `SPR_MEDIUMHQ_EAST`.
pub(crate) const SPR_MEDIUMHQ_EAST: SpriteID = 2613;
/// `SPR_MEDIUMHQ_EAST_WALL`.
pub(crate) const SPR_MEDIUMHQ_EAST_WALL: SpriteID = 2614;
/// `SPR_MEDIUMHQ_WEST`.
pub(crate) const SPR_MEDIUMHQ_WEST: SpriteID = 2615;
/// `SPR_MEDIUMHQ_WEST_WALL`: very tiny piece of wall.
pub(crate) const SPR_MEDIUMHQ_WEST_WALL: SpriteID = 2616;
/// `SPR_MEDIUMHQ_SOUTH`.
pub(crate) const SPR_MEDIUMHQ_SOUTH: SpriteID = 2617;
/// `SPR_LARGEHQ_NORTH_GROUND`.
pub(crate) const SPR_LARGEHQ_NORTH_GROUND: SpriteID = 2618;
/// `SPR_LARGEHQ_NORTH_BUILD`.
pub(crate) const SPR_LARGEHQ_NORTH_BUILD: SpriteID = 2619;
/// `SPR_LARGEHQ_EAST_GROUND`.
pub(crate) const SPR_LARGEHQ_EAST_GROUND: SpriteID = 2620;
/// `SPR_LARGEHQ_EAST_BUILD`.
pub(crate) const SPR_LARGEHQ_EAST_BUILD: SpriteID = 2621;
/// `SPR_LARGEHQ_WEST_GROUND`.
pub(crate) const SPR_LARGEHQ_WEST_GROUND: SpriteID = 2622;
/// `SPR_LARGEHQ_WEST_BUILD`.
pub(crate) const SPR_LARGEHQ_WEST_BUILD: SpriteID = 2623;
/// `SPR_LARGEHQ_SOUTH`.
pub(crate) const SPR_LARGEHQ_SOUTH: SpriteID = 2624;
/// `SPR_HUGEHQ_NORTH_GROUND`.
pub(crate) const SPR_HUGEHQ_NORTH_GROUND: SpriteID = 2625;
/// `SPR_HUGEHQ_NORTH_BUILD`.
pub(crate) const SPR_HUGEHQ_NORTH_BUILD: SpriteID = 2626;
/// `SPR_HUGEHQ_EAST_GROUND`.
pub(crate) const SPR_HUGEHQ_EAST_GROUND: SpriteID = 2627;
/// `SPR_HUGEHQ_EAST_BUILD`.
pub(crate) const SPR_HUGEHQ_EAST_BUILD: SpriteID = 2628;
/// `SPR_HUGEHQ_WEST_GROUND`.
pub(crate) const SPR_HUGEHQ_WEST_GROUND: SpriteID = 2629;
/// `SPR_HUGEHQ_WEST_BUILD`.
pub(crate) const SPR_HUGEHQ_WEST_BUILD: SpriteID = 2630;
/// `SPR_HUGEHQ_SOUTH`.
pub(crate) const SPR_HUGEHQ_SOUTH: SpriteID = 2631;
/// `SPR_STATUE_COMPANY`.
pub(crate) const SPR_STATUE_COMPANY: SpriteID = 2632;
/// `SPR_BOUGHT_LAND`.
pub(crate) const SPR_BOUGHT_LAND: SpriteID = 4790;
/// `SPR_IT_SUGAR_MINE_SIEVE`.
pub(crate) const SPR_IT_SUGAR_MINE_SIEVE: SpriteID = 4775;
/// `SPR_IT_SUGAR_MINE_CLOUDS`.
pub(crate) const SPR_IT_SUGAR_MINE_CLOUDS: SpriteID = 4784;
/// `SPR_IT_SUGAR_MINE_PILE`.
pub(crate) const SPR_IT_SUGAR_MINE_PILE: SpriteID = 4780;
/// `SPR_IT_TOFFEE_QUARRY_TOFFEE`.
pub(crate) const SPR_IT_TOFFEE_QUARRY_TOFFEE: SpriteID = 4766;
/// `SPR_IT_TOFFEE_QUARRY_SHOVEL`.
pub(crate) const SPR_IT_TOFFEE_QUARRY_SHOVEL: SpriteID = 4767;
/// `SPR_IT_BUBBLE_GENERATOR_SPRING`.
pub(crate) const SPR_IT_BUBBLE_GENERATOR_SPRING: SpriteID = 4746;
/// `SPR_IT_BUBBLE_GENERATOR_BUBBLE`.
pub(crate) const SPR_IT_BUBBLE_GENERATOR_BUBBLE: SpriteID = 4747;
/// `SPR_IT_TOY_FACTORY_STAMP_HOLDER`.
pub(crate) const SPR_IT_TOY_FACTORY_STAMP_HOLDER: SpriteID = 4717;
/// `SPR_IT_TOY_FACTORY_STAMP`.
pub(crate) const SPR_IT_TOY_FACTORY_STAMP: SpriteID = 4718;
/// `SPR_IT_TOY_FACTORY_CLAY`.
pub(crate) const SPR_IT_TOY_FACTORY_CLAY: SpriteID = 4719;
/// `SPR_IT_TOY_FACTORY_ROBOT`.
pub(crate) const SPR_IT_TOY_FACTORY_ROBOT: SpriteID = 4720;
/// `SPR_IT_POWER_PLANT_TRANSFORMERS`.
pub(crate) const SPR_IT_POWER_PLANT_TRANSFORMERS: SpriteID = 2054;
