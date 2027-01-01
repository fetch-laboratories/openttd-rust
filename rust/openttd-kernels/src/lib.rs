/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Migrated game and text kernels exposed through the documented `src/rust` ABIs. Entries are
//! synchronous calls with typed `noexcept` C++ services; both profiles abort on panic, so nothing
//! unwinds across the boundary. Game-state entries hold the native mutex; worker jobs use private
//! snapshots. No borrow of owner or world state survives a service that can reenter Rust. Each
//! module holds its own exports and layout declarations.

mod abi;
mod address;
mod admin_conversion;
mod afterload;
mod ai;
mod ai_config;
mod ai_info;
mod ai_scanner;
mod aircraft;
mod airport;
mod airport_definitions;
mod airport_gui;
#[cfg(feature = "allegro")]
mod allegro;
#[cfg(feature = "allegro")]
mod allegro_m;
#[cfg(feature = "allegro")]
mod allegro_s;
#[cfg(all(not(openttd_dedicated), any(feature = "allegro", test)))]
mod allegro_v;
mod alloc_type;
mod alternating;
mod animated_tile;
mod animated_tile_map;
mod auth;
mod autocompletion;
mod autoreplace_base;
mod autoreplace_func;
mod autoreplace_gui;
mod autoslope;
mod backup_type;
pub mod base_bitset_type;
mod base_consist;
mod base_media_base;
mod base_media_func;
mod base_media_graphics;
mod base_media_music;
mod base_media_sounds;
mod base_station_base;
mod binaryheap;
mod bitmap_type;
mod bitmath_func;
pub mod blitter;
mod bmp;
mod bridge;
mod bridge_gui;
mod bridge_map;
mod bridge_type;
mod builder;
mod byte_strings;
mod cachecheck;
mod cargo_flow;
mod cargo_payment;
mod cargo_registry;
mod cargo_storage;
pub mod cargo_type;
mod cargomonitor;
pub mod cargopacket;
pub mod cargotype;
mod cheat;
mod cheat_type;
mod clear_cmd;
mod clear_map;
mod command;
mod command_func;
mod command_post;
mod command_table;
pub mod command_type;
mod company;
mod company_base;
mod company_cmd;
mod company_func;
mod company_gui;
mod company_identity;
mod company_manager_face;
pub mod company_type;
mod console;
mod console_cmds;
mod console_func;
mod console_type;
mod consumer;
mod container_func;
mod cpu;
mod crashlog;
mod crypto;
mod currency;
mod dbg_helpers;
mod debug;
mod dedicated;
mod dedicated_v;
mod depot_base;
mod depot_cmd;
mod depot_func;
mod depot_gui;
mod depot_map;
pub mod depot_type;
mod direction_func;
pub mod direction_type;
mod disaster;
mod disaster_vehicle;
#[cfg(all(not(openttd_dedicated), any(windows, test)))]
mod dmusic;
mod dock_gui;
mod driver;
mod dropdown_common_type;
mod dropdown_func;
mod dropdown_type;
mod economy_func;
pub mod economy_type;
mod effect;
mod effectvehicle_func;
mod elrail;
mod encoded;
mod endian_buffer;
mod engine;
mod engine_capabilities;
mod engine_gui;
mod engine_loading;
mod engine_type;
mod enum_type;
mod error;
mod error_func;
#[cfg(all(unix, not(openttd_dedicated)))]
mod extmidi;
mod fileio_func;
mod fileio_type;
mod fios;
mod flatset_type;
mod fleet;
#[cfg(feature = "fluidsynth")]
mod fluidsynth;
mod fmt;
mod follow_track;
#[cfg(feature = "fontconfig")]
mod font_unix;
mod fontcache;
#[cfg(feature = "fontconfig")]
mod fontconfig;
mod framerate_type;
#[cfg(feature = "freetype")]
mod freetype;
mod game;
mod game_config;
mod game_info;
mod game_scanner;
mod game_state;
mod game_text;
mod gamelog;
mod gamelog_internal;
mod genland;
mod genworld;

mod geometry_func;
mod geometry_type;
mod gfx_func;
mod gfx_layout;
mod gfx_layout_fallback;
#[cfg(feature = "harfbuzz")]
mod gfx_layout_icu;
pub mod gfx_type;
mod gfxinit;
mod goal_base;
pub mod goal_type;
mod ground;
mod ground_vehicle;
pub mod group;
pub mod group_cmd;
mod group_gui;
pub mod group_type;
mod gui;
pub mod gui_api;
#[cfg(feature = "harfbuzz-library")]
mod harfbuzz;
mod heightmap;
mod highscore;
mod history;
mod history_type;
mod host;
mod hotkeys;
pub mod house;
mod house_definition;
pub mod house_type;
mod http;
#[cfg(all(unix, feature = "curl"))]
mod http_curl;
#[cfg(any(windows, feature = "curl", test))]
mod http_shared;
#[cfg(windows)]
mod http_winhttp;
#[cfg(feature = "icu-i18n")]
mod icu;
mod industry;
mod industry_gui;
mod industry_map;
pub mod industry_type;
mod industrytype;
mod ini;
mod ini_type;
mod integer;
mod json;
mod kdtree;
mod landscape;
pub mod landscape_cmd;
mod landscape_generation;
pub mod landscape_type;
pub mod language;
mod league_base;
pub mod league_type;
mod library_loader;
mod linkgraph;
mod linkgraph_schedule;
pub mod linkgraph_type;
mod livery;
mod local_time;
mod lrucache;
#[cfg(feature = "liblzma")]
mod lzma;
#[cfg(feature = "lzo")]
mod lzo;
mod main_gui;
mod map;
mod map_func;
mod map_type;
mod math;
mod md5;
#[cfg(not(openttd_dedicated))]
mod midi;
#[cfg(not(openttd_dedicated))]
mod midifile;
mod misc;
mod misc_cmd;
mod mixer;
mod movement;
mod music;
mod music_driver;
mod music_gui;
#[cfg(feature = "native-test-support")]
mod native_test_support;
mod network;
mod network_admin;
mod network_auth;
pub mod network_base;
mod network_chat_gui;
mod network_client;
mod network_command;
mod network_config;
mod network_connection;
mod network_content;
mod network_coordinator;
mod network_core;
mod network_crypto;
mod network_crypto_internal;
mod network_dispatch;
mod network_frame;
mod network_game_info;
mod network_gamelist;
mod network_gui;
pub mod network_internal;
mod network_lifecycle;
mod network_query;
mod network_server;
mod network_socket;
mod network_stun;
mod network_survey;
mod network_tcp;
mod network_turn;
pub mod network_type;
mod network_udp;
pub mod newgrf;
mod newgrf_act0;
mod newgrf_act0_badges;
mod newgrf_act0_bridges;
mod newgrf_act0_canals;
mod newgrf_act0_cargo;
mod newgrf_act0_globalvar;
mod newgrf_act0_objects;
mod newgrf_act0_sounds;
mod newgrf_act1;
mod newgrf_act11;
mod newgrf_act12;
mod newgrf_act14;
mod newgrf_act2;
mod newgrf_act3;
mod newgrf_act5;
mod newgrf_acta;
mod newgrf_actb;
mod newgrf_actc;
mod newgrf_airport;
mod newgrf_animation_base;
pub mod newgrf_animation_type;
mod newgrf_badge;
mod newgrf_badge_config;
mod newgrf_badge_gui;
pub mod newgrf_badge_type;
pub mod newgrf_bytereader;
pub mod newgrf_callbacks;
mod newgrf_canal;
mod newgrf_class;
pub mod newgrf_commons;
mod newgrf_config;
mod newgrf_debug;
mod newgrf_engine;
mod newgrf_generic;
mod newgrf_industries;
pub mod newgrf_internal;
mod newgrf_loading;
pub mod newgrf_object;
mod newgrf_profiling;
mod newgrf_properties;
mod newgrf_railtype;
mod newgrf_roadstop;
mod newgrf_roadtype;
mod newgrf_sound;
mod newgrf_specs;
mod newgrf_spritegroup;
mod newgrf_station;
mod newgrf_storage;
mod newgrf_stringmapping;
mod newgrf_text;
pub mod newgrf_text_type;
mod newgrf_townname;
pub mod newgrf_translation;
mod newgrf_vehicle;
mod news_cmd;
mod news_func;
mod news_gui;
pub mod news_type;
mod node_hash;
mod nodelist;
mod null_m;
mod null_s;
mod null_v;
mod object_base;
mod object_map;
pub mod object_type;
mod objectives;
mod objects;
#[cfg(any(feature = "opengl", test))]
mod opengl;
pub mod openttd;
#[cfg(test)]
mod oracle;
mod order_backup;
mod order_func;
pub mod order_type;
mod orders;
mod os_abstraction;
mod overflowsafe_type;
mod override_manager;
mod owned_bytes;
mod owned_record;
mod packet;
pub mod palette;
mod palette_func;
mod pathfinder_func;
mod pathfinder_type;
mod pbs;
mod picker_gui;
#[cfg(feature = "zlib")]
mod png;
pub mod pool;
mod progress;
mod querystring_gui;
mod rail;
mod rail_cmd;
mod rail_gui;
mod rail_map;
pub mod rail_type;
pub mod rail_yapf;
mod random_access_file_type;
mod random_func;
mod raw_field;
mod rev;
mod road;
mod road_cmd;
mod road_data;
mod road_func;
mod road_gui;
mod road_map;
mod road_stop;
pub mod road_type;
mod road_yapf;
pub mod roadstop_base;
mod roadveh;
mod saveload;
mod screenshot;
mod screenshot_bmp;
mod screenshot_pcx;
#[cfg(feature = "zlib")]
mod screenshot_png;
mod script_airport;
mod script_base;
mod script_basestation;
mod script_bridge;
mod script_bridgelist;
mod script_cargo;
mod script_cargolist;
mod script_cargomonitor;
mod script_client;
mod script_company;
mod script_companymode;
mod script_config;
mod script_date;
mod script_depotlist;
mod script_engine;
mod script_enginelist;
mod script_error;
mod script_event;
mod script_event_types;
mod script_game;
mod script_gamesettings;
pub mod script_goal;
mod script_group;
mod script_host;
mod script_industry;
mod script_industrylist;
mod script_industrytype;
mod script_industrytypelist;
mod script_info;
mod script_infrastructure;
mod script_instance;
mod script_league;
mod script_list;
mod script_log;
mod script_map;
mod script_marine;
mod script_newgrf;
mod script_news;
mod script_object;
mod script_objecttype;
mod script_objecttypelist;
mod script_order;
mod script_rail;
mod script_railtypelist;
mod script_road;
mod script_roadtypelist;
mod script_scanner;
mod script_sign;
mod script_station;
mod script_stationlist;
mod script_story_page;
mod script_storypageelementlist;
mod script_storypagelist;
mod script_subsidy;
mod script_text;
mod script_tile;
mod script_tilelist;
mod script_town;
mod script_townlist;
mod script_tunnel;
mod script_types;
mod script_vehicle;
mod script_vehiclelist;
mod script_viewport;
mod script_waypoint;
mod script_waypointlist;
#[cfg(any(feature = "harfbuzz", test))]
mod scriptrun;
#[cfg(feature = "sdl2")]
mod sdl2;
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
mod sdl2_default_v;
#[cfg(all(feature = "sdl2", feature = "opengl", not(openttd_dedicated)))]
mod sdl2_opengl_v;
#[cfg(feature = "sdl2")]
mod sdl2_s;
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
mod sdl2_v;
pub mod services;
pub mod services_assert;
mod session;
mod settings;
mod settings_gui;
mod settings_internal;
mod settings_table;
mod settings_type;
mod ship_control;
mod ship_yapf;
mod signal;
mod signal_func;
pub mod signal_type;
mod signature;
pub mod signs_base;
mod signs_cmd;
pub mod signs_type;
mod slider;
mod slope_func;
pub mod slope_type;
mod smallmap_gui;
mod snow_line;
mod social_integration;
mod sortlist_type;
mod sound;
mod sound_driver;
mod sound_type;
mod soundloader;
pub mod source_type;
mod spiral;
mod sprite;
mod sprite_file_type;
mod spritecache;
pub mod spritecache_type;
pub mod spriteloader;
mod sprites;
mod squirrel;
mod station;
mod station_association;
mod station_base;
mod station_cmd;
mod station_definitions;
mod station_func;
mod station_lifecycle;
mod station_map;
pub(crate) mod station_ref;
mod station_service;
pub mod station_type;
mod statusbar_gui;
mod std_sort;
mod stdio;
mod story_base;
pub mod story_type;
mod string_base;
mod string_func;
mod string_services;
pub mod string_type;
#[cfg(windows)]
mod string_uniscribe;
mod string_validation;
mod stringfilter_type;
mod strings;
mod strings_func;
mod strings_internal;
pub mod strings_type;
mod strong_typedef_type;
mod subsidy;
mod subsidy_base;
pub mod subsidy_type;
mod survey;
pub mod table;
mod tar_type;
pub mod tcp_admin;
mod tcp_connect;
mod tcp_content_type;
mod tcp_coordinator;
pub mod tcp_game;
mod tcp_listen;
mod tcp_stun;
mod tcp_turn;
mod terraform_gui;
#[cfg(test)]
mod test_alloc;
#[cfg(test)]
mod test_kit;
#[cfg(any(test, feature = "test-kit"))]
mod test_tables;
mod textbuf_gui;
mod textbuf_type;
mod texteff;
mod textfile_gui;
mod textfile_type;
mod tgp;
mod thread;
mod tile_cmd;
mod tile_loop;
mod tile_map;
mod tile_owner;
pub mod tile_type;
mod tilearea;
mod tilehighlight_type;
mod timer_game_calendar;
mod timer_game_common;
mod timer_game_economy;
mod timer_game_realtime;
mod timer_game_tick;
mod timer_manager;
mod timer_window;
mod timetable;
mod toolbar_gui;
mod town;
mod town_gui;
mod town_map;
pub mod town_type;
mod townname;
mod townname_data;
mod townname_type;
mod track_func;
pub mod track_type;
mod train;
mod train_gui;
mod train_reservation;
mod train_state;
mod transparency;
pub mod transport_type;
mod tree_cmd;
pub mod tree_map;
mod trees;
mod tunnel_map;
mod tunnelbridge;
mod tunnelbridge_cmd;
mod tunnelbridge_map;
mod type_availability;
pub mod type_definitions;
pub mod type_registry;
mod udp;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
mod unix_main;
mod utf8;
mod vehicle;
mod vehicle_base;
mod vehicle_effect;
pub mod vehicle_func;
mod vehicle_gui;
mod vehicle_transactions;
mod vehicle_type;
pub mod vehiclelist;
pub mod vehiclelist_func;
mod video_driver;
mod viewport;
mod viewport_cmd;
mod viewport_func;
mod viewport_type;
mod void_cmd;
mod void_map;
mod water;
mod water_cmd;
mod water_map;
mod water_regions;
mod waypoint_base;
pub mod widget;
mod widget_type;
pub mod widgets;
#[cfg(windows)]
mod win32;
#[cfg(all(windows, not(openttd_dedicated)))]
mod win32_gdi_v;
#[cfg(all(not(openttd_dedicated), any(windows, test)))]
mod win32_m;
#[cfg(any(windows, test))]
mod win32_main;
#[cfg(all(windows, not(openttd_dedicated), any(feature = "opengl", test)))]
mod win32_opengl_v;
#[cfg(all(windows, not(openttd_dedicated)))]
mod win32_s;
#[cfg(all(not(openttd_dedicated), any(windows, test)))]
mod win32_v;
mod window;
mod window_func;
mod window_gui;
mod window_openers;
mod window_type;
mod witness;
#[cfg(all(windows, not(openttd_dedicated)))]
mod xaudio2_s;
mod yapf_base;
mod yapf_common;
mod yapf_costbase;
mod yapf_node;
mod yapf_river_builder;
mod yapf_type;
#[cfg(feature = "zlib")]
mod zlib;
pub mod zoom_func;
pub mod zoom_type;

/// `table/control_codes.h`, which `openttd-core` defines for the build tools too.
use openttd_core::control_codes;
/// The system calls of the system that the game runs on.
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
use win32 as os;

// These modules define the original's enumerators and constants whether or not Rust code names
// each yet; the root exports them so that the unused-item lint does not fire on those not yet
// named.
pub use engine_type::{
    EngineClass, EngineFlag, EngineFlags, EngineID, EngineMiscFlag, EngineMiscFlags,
    ExtraEngineFlag, ExtraEngineFlags, RailVehicleTypes, VehicleAccelerationModel,
};
pub use industry::{
    IndustryControlFlag, IndustryControlFlags, IndustryDirectoryInvalidateWindowData,
};
pub use industry_map::IndustryGraphics;
pub use industrytype::{
    CheckProc, IndustryBehaviour, IndustryBehaviours, IndustryConstructionType, IndustryLifeType,
    IndustryLifeTypes, IndustryTileSpecialFlag, IndustryTileSpecialFlags,
};
pub use newgrf_industries::{IndustryAvailabilityCallType, IndustryTrigger};
pub use newgrf_roadstop::{
    ROADSTOP_CLASS_LABEL_DEFAULT, ROADSTOP_CLASS_LABEL_WAYPOINT, RoadStopAvailabilityType,
    RoadStopClassID, RoadStopDrawMode, RoadStopDrawModes, RoadStopSpecFlag, RoadStopSpecFlags,
    RoadStopView,
};
pub use newgrf_spritegroup::SpriteGroupID;
pub use newgrf_station::{
    STATION_CLASS_LABEL_DEFAULT, StationClassID, StationSpecFlag, StationSpecFlags, TileFlag,
    TileFlags,
};
pub use newgrf_storage::PersistentStorageID;
pub use settings_type::IndustryDensity;
pub use sound_type::{SoundFx, SoundID};
pub use tcp_content_type::{ContentID, ContentType, PacketContentType};
pub use vehicle_type::{
    DepotCommandFlag, DepotCommandFlags, VehicleID, VehicleRandomTrigger, VehicleRandomTriggers,
    VehicleType,
};
