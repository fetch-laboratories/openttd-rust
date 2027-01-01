/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types related to windows (`window_type.h`). Native assertions in `services.cpp` pin the
//! values.

use crate::company_type::CompanyID;
use crate::industry_type::IndustryID;
use crate::league_type::LeagueTableID;
use crate::network_type::DestType;
use crate::station_type::StationID;
use crate::tile_type::TileIndex;
use crate::town_type::TownID;
use crate::vehicle_type::{VehicleID, VehicleType};

/// Native `WindowNumberEnum`: window numbers.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowNumberEnum(u8);

impl WindowNumberEnum {
    /// Network game window.
    pub const WN_NETWORK_WINDOW_GAME: Self = Self(0);
    /// Network content list.
    pub const WN_NETWORK_WINDOW_CONTENT_LIST: Self = Self(1);
    /// Network join status.
    pub const WN_NETWORK_STATUS_WINDOW_JOIN: Self = Self(0);
    /// `WN_NETWORK_WINDOW_START`: network start server.
    pub const WN_NETWORK_WINDOW_START: Self = Self(2);
    /// Network content download status.
    pub const WN_NETWORK_STATUS_WINDOW_CONTENT_DOWNLOAD: Self = Self(1);
    /// Query popup confirm.
    pub const WN_CONFIRM_POPUP_QUERY: Self = Self(0);
    /// Query popup confirm for bootstrap.
    pub const WN_CONFIRM_POPUP_QUERY_BOOTSTRAP: Self = Self(1);
    /// Query string.
    pub const WN_QUERY_STRING: Self = Self(0);
    /// About window.
    pub const WN_GAME_OPTIONS_ABOUT: Self = Self(2);
    /// `NewGRF` settings.
    pub const WN_GAME_OPTIONS_NEWGRF_STATE: Self = Self(3);
    /// Game options.
    pub const WN_GAME_OPTIONS_GAME_OPTIONS: Self = Self(4);
}

/// Native `GameOptionsInvalidationData`: the data of `InvalidateData` for the game options and
/// `NewGRF` windows.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameOptionsInvalidationData(u8);
crate::enum_type::impl_underlying!(GameOptionsInvalidationData, u8; to_underlying, from_underlying);

impl GameOptionsInvalidationData {
    /// Default invalidation data.
    pub const GOID_DEFAULT: Self = Self(0);
    /// `NewGRFs` were just rescanned.
    pub const GOID_NEWGRF_RESCANNED: Self = Self(1);
    /// The current list of active `NewGRF` has been loaded.
    pub const GOID_NEWGRF_CURRENT_LOADED: Self = Self(2);
    /// List of active `NewGRFs` is being edited.
    pub const GOID_NEWGRF_LIST_EDITED: Self = Self(3);
    /// Changes have been made to a given `NewGRF` either through the palette or its parameters.
    pub const GOID_NEWGRF_CHANGES_MADE: Self = Self(4);
}

/// Native `WindowClass`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowClass(u16);
crate::enum_type::impl_underlying!(WindowClass, u16; to_underlying, from_underlying);

impl WindowClass {
    /// Main window; window number 0.
    pub const WC_MAIN_WINDOW: Self = Self(0);
    /// No window, redirects to `WC_MAIN_WINDOW`.
    pub const WC_NONE: Self = Self(0);
    /// Transparency toolbar; window number 0.
    pub const WC_TRANSPARENCY_TOOLBAR: Self = Self(6);
    /// Set date; window number is that of the vehicle whose timetable starts then.
    pub const WC_SET_DATE: Self = Self(18);
    /// Select game window; window number 0.
    pub const WC_SELECT_GAME: Self = Self(63);
    /// Screenshot window; window number 0.
    pub const WC_SCREENSHOT: Self = Self(106);
    /// Build signal toolbar.
    pub const WC_BUILD_SIGNAL: Self = Self(7);
    /// Build bridge.
    pub const WC_BUILD_BRIDGE: Self = Self(55);
    /// Build trees.
    pub const WC_BUILD_TREES: Self = Self(5);
    /// Build depot.
    pub const WC_BUILD_DEPOT: Self = Self(59);
    /// Build station.
    pub const WC_BUILD_STATION: Self = Self(56);
    /// Found a town.
    pub const WC_FOUND_TOWN: Self = Self(61);
    /// Cheats.
    pub const WC_CHEATS: Self = Self(93);
    /// `NewGRF` inspect (debug).
    pub const WC_NEWGRF_INSPECT: Self = Self(100);
    /// Sprite aligner (debug).
    pub const WC_SPRITE_ALIGNER: Self = Self(101);
    /// Build object.
    pub const WC_BUILD_OBJECT: Self = Self(52);
    /// Build house.
    pub const WC_BUILD_HOUSE: Self = Self(53);
    /// Build bus station.
    pub const WC_BUS_STATION: Self = Self(57);
    /// Build truck station.
    pub const WC_TRUCK_STATION: Self = Self(58);
    /// Build waypoint.
    pub const WC_BUILD_WAYPOINT: Self = Self(60);
    /// Main toolbar (the long bar at the top).
    pub const WC_MAIN_TOOLBAR: Self = Self(1);
    /// Statusbar (at the bottom of your screen).
    pub const WC_STATUS_BAR: Self = Self(2);
    /// Build toolbar; window numbers: `TRANSPORT_RAIL`, `TRANSPORT_AIR`, `TRANSPORT_WATER`,
    /// `TRANSPORT_ROAD`.
    pub const WC_BUILD_TOOLBAR: Self = Self(3);
    /// Scenario build toolbar; window numbers: `TRANSPORT_WATER`, `TRANSPORT_ROAD`.
    pub const WC_SCEN_BUILD_TOOLBAR: Self = Self(4);
    /// Small map.
    pub const WC_SMALLMAP: Self = Self(8);
    /// Error message.
    pub const WC_ERRMSG: Self = Self(9);
    /// Tooltip window
    pub const WC_TOOLTIPS: Self = Self(10);
    /// Query string window.
    pub const WC_QUERY_STRING: Self = Self(11);
    /// Popup with confirm question.
    pub const WC_CONFIRM_POPUP_QUERY: Self = Self(12);
    /// Popup with a set of buttons, designed to ask the user a question.
    pub const WC_GOAL_QUESTION: Self = Self(13);
    /// Saveload window.
    pub const WC_SAVELOAD: Self = Self(14);
    /// Land info window.
    pub const WC_LAND_INFO: Self = Self(15);
    /// Drop down menu.
    pub const WC_DROPDOWN_MENU: Self = Self(16);
    /// On Screen Keyboard.
    pub const WC_OSK: Self = Self(17);
    /// Script settings.
    pub const WC_SCRIPT_SETTINGS: Self = Self(19);
    /// `NewGRF` parameters.
    pub const WC_GRF_PARAMETERS: Self = Self(20);
    /// Textfile.
    pub const WC_TEXTFILE: Self = Self(21);
    /// Town authority.
    pub const WC_TOWN_AUTHORITY: Self = Self(22);
    /// Vehicle details.
    pub const WC_VEHICLE_DETAILS: Self = Self(23);
    /// Vehicle refit.
    pub const WC_VEHICLE_REFIT: Self = Self(24);
    /// Vehicle orders.
    pub const WC_VEHICLE_ORDERS: Self = Self(25);
    /// Replace vehicle window.
    pub const WC_REPLACE_VEHICLE: Self = Self(26);
    /// Vehicle timetable.
    pub const WC_VEHICLE_TIMETABLE: Self = Self(27);
    /// Company colour selection.
    pub const WC_COMPANY_COLOUR: Self = Self(28);
    /// Company manager face selection.
    pub const WC_COMPANY_MANAGER_FACE: Self = Self(29);
    /// Select station (when joining stations).
    pub const WC_SELECT_STATION: Self = Self(30);
    /// News window.
    pub const WC_NEWS_WINDOW: Self = Self(31);
    /// Town directory.
    pub const WC_TOWN_DIRECTORY: Self = Self(32);
    /// Subsidies list.
    pub const WC_SUBSIDIES_LIST: Self = Self(33);
    /// News history list.
    pub const WC_MESSAGE_HISTORY: Self = Self(35);
    /// Sign list.
    pub const WC_SIGN_LIST: Self = Self(36);
    /// Scripts list.
    pub const WC_SCRIPT_LIST: Self = Self(37);
    /// Goals list.
    pub const WC_GOALS_LIST: Self = Self(38);
    /// Story book.
    pub const WC_STORY_BOOK: Self = Self(39);
    /// Station list.
    pub const WC_STATION_LIST: Self = Self(40);
    /// Trains list.
    pub const WC_TRAINS_LIST: Self = Self(41);
    /// Road vehicle list.
    pub const WC_ROADVEH_LIST: Self = Self(42);
    /// Ships list.
    pub const WC_SHIPS_LIST: Self = Self(43);
    /// Aircraft list.
    pub const WC_AIRCRAFT_LIST: Self = Self(44);
    /// Town view.
    pub const WC_TOWN_VIEW: Self = Self(45);
    /// Vehicle view.
    pub const WC_VEHICLE_VIEW: Self = Self(46);
    /// Station view.
    pub const WC_STATION_VIEW: Self = Self(47);
    /// Depot view.
    pub const WC_VEHICLE_DEPOT: Self = Self(48);
    /// Waypoint view.
    pub const WC_WAYPOINT_VIEW: Self = Self(49);
    /// Industry directory.
    pub const WC_INDUSTRY_DIRECTORY: Self = Self(34);
    /// Industry view.
    pub const WC_INDUSTRY_VIEW: Self = Self(50);
    /// Company view.
    pub const WC_COMPANY: Self = Self(51);
    /// Build vehicle.
    pub const WC_BUILD_VEHICLE: Self = Self(54);
    /// Build industry.
    pub const WC_BUILD_INDUSTRY: Self = Self(62);
    /// Landscape generation (in Scenario Editor).
    pub const WC_SCEN_LAND_GEN: Self = Self(64);
    /// Landscape generation (in Scenario Editor).
    pub const WC_GENERATE_LANDSCAPE: Self = Self(65);
    /// Progress report of landscape generation; window numbers: 0 =
    /// `GenerationProgressWidgets`, 1 = `ScanProgressWidgets`.
    pub const WC_MODAL_PROGRESS: Self = Self(66);
    /// Network window.
    pub const WC_NETWORK_WINDOW: Self = Self(67);
    /// Client list.
    pub const WC_CLIENT_LIST: Self = Self(68);
    /// Network status window.
    pub const WC_NETWORK_STATUS_WINDOW: Self = Self(69);
    /// Network ask relay window.
    pub const WC_NETWORK_ASK_RELAY: Self = Self(70);
    /// Network ask survey window.
    pub const WC_NETWORK_ASK_SURVEY: Self = Self(71);
    /// Chatbox.
    pub const WC_SEND_NETWORK_MSG: Self = Self(72);
    /// Industry cargoes chain.
    pub const WC_INDUSTRY_CARGOES: Self = Self(73);
    /// Legend for graphs.
    pub const WC_GRAPH_LEGEND: Self = Self(74);
    /// Finances of a company.
    pub const WC_FINANCES: Self = Self(75);
    /// Income graph.
    pub const WC_INCOME_GRAPH: Self = Self(76);
    /// Operating profit graph.
    pub const WC_OPERATING_PROFIT: Self = Self(77);
    /// Delivered cargo graph.
    pub const WC_DELIVERED_CARGO: Self = Self(78);
    /// Performance history graph.
    pub const WC_PERFORMANCE_HISTORY: Self = Self(79);
    /// Company value graph.
    pub const WC_COMPANY_VALUE: Self = Self(80);
    /// Company league window.
    pub const WC_COMPANY_LEAGUE: Self = Self(81);
    /// Payment rates graph.
    pub const WC_PAYMENT_RATES: Self = Self(82);
    /// Performance detail window.
    pub const WC_PERFORMANCE_DETAIL: Self = Self(83);
    /// Industry production history graph.
    pub const WC_INDUSTRY_PRODUCTION: Self = Self(84);
    /// Town cargo history graph.
    pub const WC_TOWN_CARGO_GRAPH: Self = Self(85);
    /// Company infrastructure overview.
    pub const WC_COMPANY_INFRASTRUCTURE: Self = Self(86);
    /// Buyout company (merger).
    pub const WC_BUY_COMPANY: Self = Self(87);
    /// Engine preview window.
    pub const WC_ENGINE_PREVIEW: Self = Self(88);
    /// Music window.
    pub const WC_MUSIC_WINDOW: Self = Self(89);
    /// `WC_MUSIC_TRACK_SELECTION`: music track selection window.
    pub const WC_MUSIC_TRACK_SELECTION: Self = Self(90);
    /// Extra viewport; window numbers ascend from 0.
    pub const WC_EXTRA_VIEWPORT: Self = Self(94);
    /// Game options window.
    pub const WC_GAME_OPTIONS: Self = Self(91);
    /// Custom currency.
    pub const WC_CUSTOM_CURRENCY: Self = Self(92);
    /// Console.
    pub const WC_CONSOLE: Self = Self(95);
    /// Bootstrap.
    pub const WC_BOOTSTRAP: Self = Self(96);
    /// Highscore.
    pub const WC_HIGHSCORE: Self = Self(97);
    /// Endscreen.
    pub const WC_ENDSCREEN: Self = Self(98);
    /// Script debug window.
    pub const WC_SCRIPT_DEBUG: Self = Self(99);
    /// Linkgraph legend.
    pub const WC_LINKGRAPH_LEGEND: Self = Self(102);
    /// Save preset.
    pub const WC_SAVE_PRESET: Self = Self(103);
    /// Framerate display.
    pub const WC_FRAMERATE_DISPLAY: Self = Self(104);
    /// Frametime graph.
    pub const WC_FRAMETIME_GRAPH: Self = Self(105);
    /// Help and manuals window.
    pub const WC_HELPWIN: Self = Self(107);
    /// Invalid window.
    pub const WC_INVALID: Self = Self(0xFFFF);
}

/// Native `WindowNumber`: the number of a window within its class, constructed from an
/// `int32_t` or from the base of a type convertible through its base.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowNumber(i32);
crate::strong_typedef_type::impl_base!(WindowNumber, i32);

/// `WN_GAME_OPTIONS_GAME_SETTINGS`: game settings.
pub const WN_GAME_OPTIONS_GAME_SETTINGS: WindowNumber = WindowNumber(5);

/// `WN_QUERY_STRING_SIGN`: query string for signs.
pub const WN_QUERY_STRING_SIGN: WindowNumber = WindowNumber(1);

impl From<CompanyID> for WindowNumber {
    fn from(value: CompanyID) -> Self {
        Self(i32::from(value.base()))
    }
}

impl From<DestType> for WindowNumber {
    fn from(value: DestType) -> Self {
        Self(i32::from(value.to_underlying()))
    }
}

impl From<IndustryID> for WindowNumber {
    fn from(value: IndustryID) -> Self {
        Self(i32::from(value.base()))
    }
}

impl From<LeagueTableID> for WindowNumber {
    fn from(value: LeagueTableID) -> Self {
        Self(i32::from(value.base()))
    }
}

impl From<StationID> for WindowNumber {
    fn from(value: StationID) -> Self {
        Self(i32::from(value.base()))
    }
}

impl From<TileIndex> for WindowNumber {
    fn from(value: TileIndex) -> Self {
        Self(value.base().cast_signed())
    }
}

impl From<WindowNumberEnum> for WindowNumber {
    fn from(value: WindowNumberEnum) -> Self {
        Self(i32::from(value.0))
    }
}

impl From<TownID> for WindowNumber {
    fn from(value: TownID) -> Self {
        Self(i32::from(value.base()))
    }
}

impl From<VehicleID> for WindowNumber {
    fn from(value: VehicleID) -> Self {
        Self(value.base().cast_signed())
    }
}

impl From<VehicleType> for WindowNumber {
    fn from(value: VehicleType) -> Self {
        Self(i32::from(value.to_underlying()))
    }
}

/// Native `WidgetID`.
pub type WidgetID = i32;

/// `INVALID_WIDGET`: an invalid widget index.
pub const INVALID_WIDGET: WidgetID = -1;

/// `EventState`: state of handling an event.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventState(u8);

impl EventState {
    /// The passed event is handled.
    pub const ES_HANDLED: Self = Self(0);
    /// The passed event is not handled.
    pub const ES_NOT_HANDLED: Self = Self(1);
}
