/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file settings_type.h Types related to global configuration settings. */

#ifndef SETTINGS_TYPE_H
#define SETTINGS_TYPE_H

#include "command_type.h"
#include "timer/timer_game_calendar.h"
#include "economy_type.h"
#include "town_type.h"
#include "transport_type.h"
#include "network/network_type.h"
#include "company_type.h"
#include "cargotype.h"
#include "linkgraph/linkgraph_type.h"
#include "zoom_type.h"
#include "openttd.h"
#include "rail_gui.h"
#include "signal_type.h"
#include "timetable.h"
#include "rust/rust_vector.h"

/* Used to validate sizes of "max" value in settings. */
const size_t MAX_SLE_UINT8 = UINT8_MAX;
const size_t MAX_SLE_UINT16 = UINT16_MAX;
const size_t MAX_SLE_UINT32 = UINT32_MAX;
const size_t MAX_SLE_UINT = UINT_MAX;
const size_t MAX_SLE_INT8 = INT8_MAX;
const size_t MAX_SLE_INT16 = INT16_MAX;
const size_t MAX_SLE_INT32 = INT32_MAX;
const size_t MAX_SLE_INT = INT_MAX;

/** Settings profiles and highscore tables. */
enum SettingsProfile : uint8_t {
	SP_BEGIN = 0,
	SP_EASY = SP_BEGIN,                       ///< Easy difficulty.
	SP_MEDIUM,                                ///< Medium difficulty.
	SP_HARD,                                  ///< Hard difficulty.

	SP_END,                                   ///< End of setting profiles.

	SP_CUSTOM = SP_END,                       ///< No profile, special "custom" highscore.
	SP_SAVED_HIGHSCORE_END,                   ///< End of saved highscore tables.

	SP_MULTIPLAYER = SP_SAVED_HIGHSCORE_END,  ///< Special "multiplayer" highscore. Not saved, always specific to the current game.
	SP_HIGHSCORE_END,                         ///< End of highscore tables.
};

/** Available industry map generation densities. */
enum IndustryDensity : uint8_t {
	ID_FUND_ONLY, ///< The game does not build industries.
	ID_MINIMAL,   ///< Start with just the industries that must be present.
	ID_VERY_LOW,  ///< Very few industries at game start.
	ID_LOW,       ///< Few industries at game start.
	ID_NORMAL,    ///< Normal amount of industries at game start.
	ID_HIGH,      ///< Many industries at game start.

	ID_CUSTOM,    ///< Custom number of industries.

	ID_END,       ///< Number of industry density settings.
};

/** Possible options for the Borders pulldown in the Genworld GUI. */
enum BorderFlagPresets : uint8_t {
	BFP_RANDOM = 0,
	BFP_MANUAL,
	BFP_INFINITE_WATER,
};

/** Possible values for the "timekeeping_units" setting. */
enum TimekeepingUnits : uint8_t {
	TKU_CALENDAR = 0,
	TKU_WALLCLOCK,
};

/** Possible values for "use_relay_service" setting. */
enum UseRelayService : uint8_t {
	URS_NEVER = 0,
	URS_ASK,
	URS_ALLOW,
};

/** Possible values for "participate_survey" setting. */
enum ParticipateSurvey : uint8_t {
	PS_ASK = 0,
	PS_NO,
	PS_YES,
};

/** Right-click to close window actions. */
enum RightClickClose : uint8_t {
	RCC_NO = 0,
	RCC_YES,
	RCC_YES_EXCEPT_STICKY,
};

/** Possible values for "place_houses" setting. */
enum PlaceHouses : uint8_t {
	PH_FORBIDDEN = 0,
	PH_ALLOWED,
	PH_ALLOWED_CONSTRUCTED,
};

/* The game settings' records, which Rust defines (settings_type.rs). */
#include "abi-record-linkgraph_settings.h"
#include "abi-record-settings.h"
using LinkGraphSettings = OpenTTDLinkGraphJobSettings;

/** The distribution type that \a settings give a cargo. */
inline DistributionType GetDistributionType(const LinkGraphSettings &settings, CargoType cargo)
{
	if (IsCargoInClass(cargo, CargoClass::Passengers)) return static_cast<DistributionType>(settings.distribution_pax);
	if (IsCargoInClass(cargo, CargoClass::Mail)) return static_cast<DistributionType>(settings.distribution_mail);
	if (IsCargoInClass(cargo, CargoClass::Armoured)) return static_cast<DistributionType>(settings.distribution_armoured);
	return static_cast<DistributionType>(settings.distribution_default);
}

/** Settings relating to viewport/smallmap scrolling. */
enum ViewportScrollMode : uint8_t {
	VSM_VIEWPORT_RMB_FIXED, ///< Viewport moves with mouse movement on holding right mouse button, cursor position is fixed.
	VSM_MAP_RMB_FIXED,      ///< Map moves with mouse movement on holding right mouse button, cursor position is fixed.
	VSM_MAP_RMB,            ///< Map moves with mouse movement on holding right mouse button, cursor moves.
	VSM_MAP_LMB,            ///< Map moves with mouse movement on holding left mouse button, cursor moves.
	VSM_END,                ///< Number of scroll mode settings.
};

/** Settings related to scroll wheel behavior. */
enum ScrollWheelScrollingSetting : uint8_t {
	SWS_ZOOM_MAP = 0,       ///< Scroll wheel zooms the map.
	SWS_SCROLL_MAP = 1,     ///< Scroll wheel scrolls the map.
	SWS_OFF = 2             ///< Scroll wheel has no effect.
};

/** Settings related to the GUI and other stuff that is not saved in the savegame. */
struct GUISettings {
	bool   sg_full_load_any;                 ///< new full load calculation, any cargo must be full read from pre v93 savegames
	bool   lost_vehicle_warn;                ///< if a vehicle can't find its destination, show a warning
	uint8_t  order_review_system;              ///< perform order reviews on vehicles
	bool   vehicle_income_warn;              ///< if a vehicle isn't generating income, show a warning
	bool   old_vehicle_warn;                 ///< if a vehicle is getting old, show a warning
	bool   show_finances;                    ///< show finances at end of year
	bool   sg_new_nonstop;                   ///< ttdpatch compatible nonstop handling read from pre v93 savegames
	bool   new_nonstop;                      ///< ttdpatch compatible nonstop handling
	OrderStopLocation stop_location; ///< what is the default stop location of trains?
	uint8_t  auto_scrolling;                   ///< scroll when moving mouse to the edge (see #ViewportAutoscrolling)
	uint8_t errmsg_duration;                  ///< duration of error message
	uint16_t hover_delay_ms;                   ///< time required to activate a hover event, in milliseconds
	bool   link_terraform_toolbar;           ///< display terraform toolbar when displaying rail, road, water and airport toolbars
	uint8_t  smallmap_land_colour;             ///< colour used for land and heightmap at the smallmap
	uint8_t  linkgraph_colours;                ///< linkgraph overlay colours
	uint8_t  scroll_mode;                      ///< viewport scroll mode
	bool   smooth_scroll;                    ///< smooth scroll viewports
	bool   measure_tooltip;                  ///< show a permanent tooltip when dragging tools
	uint8_t liveries;                         ///< options for displaying company liveries, 0=none, 1=self, 2=all
	bool   prefer_teamchat;                  ///< choose the chat message target with \<ENTER\>, true=all clients, false=your team
	uint8_t  advanced_vehicle_list;            ///< use the "advanced" vehicle list
	uint8_t  loading_indicators;               ///< show loading indicators
	uint8_t  default_rail_type;                ///< the default rail type for the rail GUI
	uint8_t  toolbar_pos;                      ///< position of toolbars, 0=left, 1=center, 2=right
	uint8_t  statusbar_pos;                    ///< position of statusbar, 0=left, 1=center, 2=right
	uint8_t  window_snap_radius;               ///< windows snap at each other if closer than this
	uint8_t  window_soft_limit;                ///< soft limit of maximum number of non-stickied non-vital windows (0 = no limit)
	ZoomLevel zoom_min;                      ///< minimum zoom out level
	ZoomLevel zoom_max;                      ///< maximum zoom out level
	ZoomLevel sprite_zoom_min;               ///< maximum zoom level at which higher-resolution alternative sprites will be used (if available) instead of scaling a lower resolution sprite
	uint32_t autosave_interval;              ///< how often should we do autosaves?
	bool   threaded_saves;                   ///< should we do threaded saves?
	bool   keep_all_autosave;                ///< name the autosave in a different way
	bool   autosave_on_exit;                 ///< save an autosave when you quit the game, but do not ask "Do you really want to quit?"
	bool   autosave_on_network_disconnect;   ///< save an autosave when you get disconnected from a network game with an error?
	uint8_t  date_format_in_default_names;     ///< should the default savegame/screenshot name use long dates (31th Dec 2008), short dates (31-12-2008) or ISO dates (2008-12-31)
	uint8_t max_num_autosaves;                ///< controls how many autosavegames are made before the game starts to overwrite (names them 0 to max_num_autosaves - 1)
	bool   population_in_label;              ///< show the population of a town in its label?
	uint8_t  right_mouse_btn_emulation;        ///< should we emulate right mouse clicking?
	uint8_t  scrollwheel_scrolling;            ///< scrolling using the scroll wheel?
	uint8_t  scrollwheel_multiplier;           ///< how much 'wheel' per incoming event from the OS?
	bool   timetable_arrival_departure;      ///< show arrivals and departures in vehicle timetables
	RightClickClose  right_click_wnd_close;  ///< close window with right click
	bool   toolbar_dropdown_autoselect;      ///< should toolbar dropdown buttons autoselect when releasing the mouse button
	bool   pause_on_newgame;                 ///< whether to start new games paused or not
	SignalGUISettings signal_gui_mode;       ///< select which signal types are shown in the signal GUI
	SignalCycleSettings cycle_signal_types;  ///< Which signal types to cycle with the build signal tool.
	SignalType default_signal_type;          ///< The default signal type, which is set automatically by the last signal used. Not available in Settings.
	TimerGameCalendar::Year coloured_news_year; ///< when does newspaper become coloured?
	TimetableMode timetable_mode;            ///< Time units for timetables: days, seconds, or ticks
	bool   quick_goto;                       ///< Allow quick access to 'goto button' in vehicle orders window
	bool   auto_euro;                        ///< automatically switch to euro in 2002
	uint8_t drag_signals_density;             ///< many signals density
	bool   drag_signals_fixed_distance;      ///< keep fixed distance between signals when dragging
	TimerGameCalendar::Year semaphore_build_before; ///< build semaphore signals automatically before this year
	uint8_t news_message_timeout;             ///< how much longer than the news message "age" should we keep the message in the history
	bool   show_track_reservation;           ///< highlight reserved tracks.
	uint8_t station_numtracks;                ///< the number of platforms to default on for rail stations
	uint8_t station_platlength;               ///< the platform length, in tiles, for rail stations
	bool   station_dragdrop;                 ///< whether drag and drop is enabled for stations
	bool   station_show_coverage;            ///< whether to highlight coverage area
	bool   persistent_buildingtools;         ///< keep the building tools active after usage
	bool   expenses_layout;                  ///< layout of expenses window
	uint32_t last_newgrf_count;                ///< the numbers of NewGRFs we found during the last scan
	uint8_t missing_strings_threshold;        ///< the number of missing strings before showing the warning
	uint8_t  graph_line_thickness;             ///< the thickness of the lines in the various graph guis
	uint8_t  osk_activation;                   ///< Mouse gesture to trigger the OSK.
	Colours starting_colour;                 ///< default colour scheme for the company to start a new game with
	Colours starting_colour_secondary;       ///< default secondary colour scheme for the company to start a new game with
	bool   show_newgrf_name;                 ///< Show the name of the NewGRF in the build vehicle window
	bool   show_cargo_in_vehicle_lists;      ///< Show the cargoes the vehicles can carry in the list windows
	bool   auto_remove_signals;              ///< automatically remove signals when in the way during rail construction
	uint16_t refresh_rate;                     ///< How often we refresh the screen (time between draw-ticks).
	uint16_t fast_forward_speed_limit;         ///< Game speed to use when fast-forward is enabled.

	uint16_t console_backlog_timeout;          ///< the minimum amount of time items should be in the console backlog before they will be removed in ~3 seconds granularity.
	uint16_t console_backlog_length;           ///< the minimum amount of items in the console backlog before items will be removed.

	uint8_t  station_gui_group_order;          ///< the order of grouping cargo entries in the station gui
	uint8_t  station_gui_sort_by;              ///< sort cargo entries in the station gui by station name or amount
	uint8_t  station_gui_sort_order;           ///< the sort order of entries in the station gui - ascending or descending
	uint16_t network_chat_box_width_pct;       ///< width of the chat box in percent
	uint8_t  network_chat_box_height;          ///< height of the chat box in lines
	uint16_t network_chat_timeout;             ///< timeout of chat messages in seconds

	uint8_t  developer;                        ///< print non-fatal warnings in console (>= 1), copy debug output to console (== 2)
	bool   show_date_in_logs;                ///< whether to show dates in console logs
	bool   newgrf_developer_tools;           ///< activate NewGRF developer tools and allow modifying NewGRFs in an existing game
	bool   ai_developer_tools;               ///< activate AI/GS developer tools
	bool   scenario_developer;               ///< activate scenario developer: allow modifying NewGRFs in an existing game
	uint8_t  settings_restriction_mode;        ///< selected restriction mode in adv. settings GUI. @see RestrictionMode
	bool   newgrf_show_old_versions;         ///< whether to show old versions in the NewGRF list
	uint8_t  newgrf_default_palette;           ///< default palette to use for NewGRFs without action 14 palette information

	bool   scale_bevels;                     ///< bevels are scaled with GUI scale.

	/**
	 * Returns true when the user has sufficient privileges to edit newgrfs on a running game
	 * @return whether the user has sufficient privileges to edit newgrfs in an existing game
	 */
	bool UserIsAllowedToChangeNewGRFs() const
	{
		return this->scenario_developer || this->newgrf_developer_tools;
	}
};

/** Settings related to sound effects. */
struct SoundSettings {
	bool   news_ticker;                      ///< Play a ticker sound when a news item is published.
	bool   news_full;                        ///< Play sound effects associated to certain news types.
	bool   new_year;                         ///< Play sound on new year, summarising the performance during the last year.
	bool   confirm;                          ///< Play sound effect on successful constructions or other actions.
	bool   click_beep;                       ///< Beep on a random selection of buttons.
	bool   disaster;                         ///< Play disaster and accident sounds.
	bool   vehicle;                          ///< Play vehicle sound effects.
	bool   ambient;                          ///< Play ambient, industry and town sounds.
};

/** Settings related to music. */
struct MusicSettings {
	uint8_t playlist;     ///< The playlist (number) to play
	uint8_t music_vol;    ///< The requested music volume
	uint8_t effect_vol;   ///< The requested effects volume
	uint8_t custom_1[33]; ///< The order of the first custom playlist
	uint8_t custom_2[33]; ///< The order of the second custom playlist
	bool playing;      ///< Whether music is playing
	bool shuffle;      ///< Whether to shuffle the music
};

/** Settings related to news */
struct NewsSettings {
	uint8_t arrival_player;                                 ///< NewsDisplay of vehicles arriving at new stations of current player
	uint8_t arrival_other;                                  ///< NewsDisplay of vehicles arriving at new stations of other players
	uint8_t accident;                                       ///< NewsDisplay of accidents that occur
	uint8_t accident_other;                                 ///< NewsDisplay if a vehicle from another company is involved in an accident
	uint8_t company_info;                                   ///< NewsDisplay of general company information
	uint8_t open;                                           ///< NewsDisplay on new industry constructions
	uint8_t close;                                          ///< NewsDisplay about closing industries
	uint8_t economy;                                        ///< NewsDisplay on economical changes
	uint8_t production_player;                              ///< NewsDisplay of production changes of industries affecting current player
	uint8_t production_other;                               ///< NewsDisplay of production changes of industries affecting competitors
	uint8_t production_nobody;                              ///< NewsDisplay of production changes of industries affecting no one
	uint8_t advice;                                         ///< NewsDisplay on advice affecting the player's vehicles
	uint8_t new_vehicles;                                   ///< NewsDisplay of new vehicles becoming available
	uint8_t acceptance;                                     ///< NewsDisplay on changes affecting the acceptance of cargo at stations
	uint8_t subsidies;                                      ///< NewsDisplay of changes on subsidies
	uint8_t general;                                        ///< NewsDisplay of other topics
};

/** All settings related to the network. */
struct NetworkSettings {
	uint16_t      sync_freq;                                ///< how often do we check whether we are still in-sync
	uint8_t       frame_freq;                               ///< how often do we send commands to the clients
	uint16_t      commands_per_frame;                       ///< how many commands may be sent each frame_freq frames?
	uint16_t      commands_per_frame_server;                ///< how many commands may be sent each frame_freq frames? (server-originating commands)
	uint16_t      max_commands_in_queue;                    ///< how many commands may there be in the incoming queue before dropping the connection?
	uint16_t      bytes_per_frame;                          ///< how many bytes may, over a long period, be received per frame?
	uint16_t      bytes_per_frame_burst;                    ///< how many bytes may, over a short period, be received?
	uint16_t      max_init_time;                            ///< maximum amount of time, in game ticks, a client may take to initiate joining
	uint16_t      max_join_time;                            ///< maximum amount of time, in game ticks, a client may take to sync up during joining
	uint16_t      max_download_time;                        ///< maximum amount of time, in game ticks, a client may take to download the map
	uint16_t      max_password_time;                        ///< maximum amount of time, in game ticks, a client may take to enter the password
	uint16_t      max_lag_time;                             ///< maximum amount of time, in game ticks, a client may be lagging behind the server
	bool        pause_on_join;                            ///< pause the game when people join
	uint16_t      server_port;                              ///< port the server listens on
	uint16_t      server_admin_port;                        ///< port the server listens on for the admin network
	bool        server_admin_chat;                        ///< allow private chat for the server to be distributed to the admin network
	ServerGameType server_game_type;                      ///< Server type: local / public / invite-only.
	std::string server_invite_code;                       ///< Invite code to use when registering as server.
	std::string server_invite_code_secret;                ///< Secret to proof we got this invite code from the Game Coordinator.
	std::string server_name;                              ///< name of the server
	std::string server_password;                          ///< password for joining this server
	NetworkAuthorizedKeys server_authorized_keys; ///< Public keys of clients that are authorized to connect to the game.
	std::string rcon_password;                            ///< password for rconsole (server side)
	NetworkAuthorizedKeys rcon_authorized_keys; ///< Public keys of clients that are authorized to use the rconsole (server side).
	bool allow_insecure_admin_login; ///< Whether to allow logging in as admin using the insecure old JOIN packet.
	std::string admin_password;                           ///< password for the admin network
	NetworkAuthorizedKeys admin_authorized_keys; ///< Public keys of clients that are authorized to use the admin network.
	std::string client_name;                              ///< name of the player (as client)
	std::string client_secret_key; ///< The secret key of the client for authorized key logins.
	std::string client_public_key; ///< The public key of the client for authorized key logins.
	std::string connect_to_ip;                            ///< default for the "Add server" query
	bool        autoclean_companies;                      ///< automatically remove companies that are not in use
	uint8_t       autoclean_protected; ///< Remove companies after this many months.
	uint8_t       autoclean_novehicles;                     ///< remove companies with no vehicles after this many months
	uint8_t       max_companies;                            ///< maximum amount of companies
	uint8_t       max_clients;                              ///< maximum amount of clients
	TimerGameCalendar::Year restart_game_year;            ///< year the server restarts
	uint16_t      restart_hours;                          ///< number of hours to run the server before automatic restart
	uint8_t       min_active_clients;                       ///< minimum amount of active clients to unpause the game
	bool        reload_cfg;                               ///< reload the config file before restarting
	std::string last_joined;                              ///< Last joined server
	UseRelayService use_relay_service;                    ///< Use relay service?
	ParticipateSurvey participate_survey;                 ///< Participate in the automated survey

	bool AdminAuthenticationConfigured() const { return !this->admin_password.empty() || !this->admin_authorized_keys.empty(); }
};

/** Default settings for vehicles. */
struct VehicleDefaultSettings {
	bool   servint_ispercent = false; ///< service intervals are in percents
	uint16_t servint_trains = 0; ///< service interval for trains
	uint16_t servint_roadveh = 0; ///< service interval for road vehicles
	uint16_t servint_aircraft = 0; ///< service interval for aircraft
	uint16_t servint_ships = 0; ///< service interval for ships
};

/** Settings that can be set per company. */
struct CompanySettings {
	bool engine_renew = false; ///< is autorenew enabled
	int16_t engine_renew_months = 0; ///< months before/after the maximum vehicle age a vehicle should be renewed
	uint32_t engine_renew_money = 0; ///< minimum amount of money before autorenew is used
	bool renew_keep_length = false; ///< sell some wagons if after autoreplace the train is longer than before
	VehicleDefaultSettings vehicle{}; ///< default settings for vehicles
};

/** All settings that are only important for the local client. */
struct ClientSettings {
	GUISettings          gui;                ///< settings related to the GUI
	NetworkSettings      network;            ///< settings related to the network
	CompanySettings      company;            ///< default values for per-company settings
	SoundSettings        sound;              ///< sound effect settings
	MusicSettings        music;              ///< settings related to music/sound
	NewsSettings         news_display;       ///< news display settings.
};

/** The current settings for this game. */
extern ClientSettings _settings_client;

/* Rust's storage, which both languages read and write in place. */
extern "C" {
/** The current settings for this game. */
extern GameSettings _settings_game;

/** The settings values that are used for new games and/or modified in config file. */
extern GameSettings _settings_newgame;

extern uint8_t _old_diff_level; ///< Old difficulty level from old savegames.
extern uint8_t _old_units; ///< Old units from old savegames.

/** Free the strings of a local GameSettings that a load filled. */
void openttd_rust_game_settings_free_strings(const GameSettings *);
}

/** Old vehicle settings, which were game settings before, and are company settings now. (Needed for savegame conversion) */
extern VehicleDefaultSettings _old_vds;

/**
 * Get the settings-object applicable for the current situation: the newgame settings
 * when we're in the main menu and otherwise the settings of the current game.
 */
inline GameSettings &GetGameSettings()
{
	return (_game_mode == GM_MENU) ? _settings_newgame : _settings_game;
}

#endif /* SETTINGS_TYPE_H */
