/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `NetworkGameWindow`: the list of servers, with the details of the chosen one.
//!
//! The original's list holds `NetworkGame *`, and a listing of the Game Coordinator frees servers
//! that the list, the selection and the last joined server still name until the next paint. A
//! [`NetworkGameRef`] finds nothing then, where the original reads freed memory. What a closure of
//! [`NetworkGameRef::with`] reads it takes along: adding, asking and removing a server enter this
//! window.

use super::setting_text;
use crate::misc_gui::show_query_string;
use crate::rail_gui::pip;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::{CompanyID, MAX_COMPANIES};
use openttd_kernels::gfx_type::{
    Colours, FontSize, PaletteID, StringAlignment, TextColour, WindowKeyCodes,
};
use openttd_kernels::gui_api::{
    ColourShade, CustomWidgetClass, Dimension, EventState, Fill, GUIList, GameState, GivenPlace,
    IntervalTimer, Listing, MAX_MAP_SIZE, NETWORK_CLIENT_NAME_LENGTH, NETWORK_HOSTNAME_PORT_LENGTH,
    NWidContainerFlag, NWidContainerFlags, NWidgetClass, NWidgetPart, NativeVec, NetworkGame,
    NetworkGameRef, NetworkGameStatus, PAL_NONE, PALETTE_TO_GREEN, PALETTE_TO_RED,
    PALETTE_TO_YELLOW, PC_GREY, Point, QueryString, QueryStringFlag, QueryStringFlags, Rect,
    ResizeWidgetValues, RustWindowDesc, SPR_BLOT, SPR_LOCK, SZSP_NONE, SortButtonState,
    StringFilter, TICKS_PER_SECOND, TextStyle, WidgetData, WidgetDimensions, WidgetID, WidgetRef,
    WidgetSize, WidgetType, WindowCell, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumberEnum, WindowPosition, WindowRef, close_window_by_id, convert_date_to_ymd,
    draw_sprite_ignore_padding, draw_string, draw_string_multi_line, get_colour_gradient,
    get_height, get_listing, get_param_max_value, get_scaled_sprite_size, get_string,
    get_string_bounding_box, get_string_height, get_vertical_dimension, gfx_fill_rect,
    make_custom_widget, make_leaf, maxdim, network_add_server, network_client_connect_game,
    network_game_list_remove_item, network_host_list, network_query_server,
    network_rebuild_host_list, network_udp_search_game, new_window, scale_gui_trad,
    settings_client, show_missing_content_window, show_newgrf_settings, sort_button_width,
    str_natural_compare, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::network_type::MAX_CLIENTS;
use openttd_kernels::services_assert::{native_assert, not_reached};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_CLIMATE_TEMPERATE_LANDSCAPE, STR_EMPTY, STR_JUST_INT, STR_LIST_FILTER_OSKTITLE,
    STR_LIST_FILTER_TITLE, STR_LIST_FILTER_TOOLTIP, STR_MAPGEN_NEWGRF_SETTINGS,
    STR_MAPGEN_NEWGRF_SETTINGS_TOOLTIP, STR_NETWORK_SERVER_LIST_ADD_SERVER,
    STR_NETWORK_SERVER_LIST_ADD_SERVER_TOOLTIP, STR_NETWORK_SERVER_LIST_CAPTION,
    STR_NETWORK_SERVER_LIST_CLICK_GAME_TO_SELECT,
    STR_NETWORK_SERVER_LIST_CLICK_TO_SELECT_LAST_TOOLTIP, STR_NETWORK_SERVER_LIST_CLIENTS,
    STR_NETWORK_SERVER_LIST_CLIENTS_CAPTION, STR_NETWORK_SERVER_LIST_CLIENTS_CAPTION_TOOLTIP,
    STR_NETWORK_SERVER_LIST_CURRENT_DATE, STR_NETWORK_SERVER_LIST_DATE_CAPTION,
    STR_NETWORK_SERVER_LIST_DATE_CAPTION_TOOLTIP, STR_NETWORK_SERVER_LIST_ENTER_NAME_TOOLTIP,
    STR_NETWORK_SERVER_LIST_ENTER_SERVER_ADDRESS, STR_NETWORK_SERVER_LIST_GAME_INFO,
    STR_NETWORK_SERVER_LIST_GAME_NAME, STR_NETWORK_SERVER_LIST_GAME_NAME_TOOLTIP,
    STR_NETWORK_SERVER_LIST_GAMESCRIPT, STR_NETWORK_SERVER_LIST_GENERAL_ONLINE,
    STR_NETWORK_SERVER_LIST_GRF_MISMATCH, STR_NETWORK_SERVER_LIST_INFO_ICONS_TOOLTIP,
    STR_NETWORK_SERVER_LIST_INVITE_CODE, STR_NETWORK_SERVER_LIST_JOIN_GAME,
    STR_NETWORK_SERVER_LIST_LANDSCAPE, STR_NETWORK_SERVER_LIST_LAST_JOINED_SERVER,
    STR_NETWORK_SERVER_LIST_MAP_SIZE, STR_NETWORK_SERVER_LIST_MAP_SIZE_CAPTION,
    STR_NETWORK_SERVER_LIST_MAP_SIZE_CAPTION_TOOLTIP, STR_NETWORK_SERVER_LIST_MAP_SIZE_SHORT,
    STR_NETWORK_SERVER_LIST_PASSWORD, STR_NETWORK_SERVER_LIST_PLAY_TIME,
    STR_NETWORK_SERVER_LIST_PLAY_TIME_CAPTION, STR_NETWORK_SERVER_LIST_PLAY_TIME_CAPTION_TOOLTIP,
    STR_NETWORK_SERVER_LIST_PLAY_TIME_SHORT, STR_NETWORK_SERVER_LIST_PLAYER_NAME,
    STR_NETWORK_SERVER_LIST_PLAYER_NAME_OSKTITLE, STR_NETWORK_SERVER_LIST_REFRESH,
    STR_NETWORK_SERVER_LIST_REFRESH_TOOLTIP, STR_NETWORK_SERVER_LIST_SEARCH_SERVER_INTERNET,
    STR_NETWORK_SERVER_LIST_SEARCH_SERVER_INTERNET_TOOLTIP,
    STR_NETWORK_SERVER_LIST_SEARCH_SERVER_LAN, STR_NETWORK_SERVER_LIST_SEARCH_SERVER_LAN_TOOLTIP,
    STR_NETWORK_SERVER_LIST_SERVER_ADDRESS, STR_NETWORK_SERVER_LIST_SERVER_BANNED,
    STR_NETWORK_SERVER_LIST_SERVER_FULL, STR_NETWORK_SERVER_LIST_SERVER_OFFLINE,
    STR_NETWORK_SERVER_LIST_SERVER_TOO_OLD, STR_NETWORK_SERVER_LIST_SERVER_VERSION,
    STR_NETWORK_SERVER_LIST_START_DATE, STR_NETWORK_SERVER_LIST_START_SERVER,
    STR_NETWORK_SERVER_LIST_START_SERVER_TOOLTIP, STR_NETWORK_SERVER_LIST_VERSION_MISMATCH,
    STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_BUTTON,
    STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_TOOLTIP, STR_NULL, STR_TOOLTIP_RESIZE,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_function, nwidget_id, set_fill,
    set_matrix_data_tip, set_minimal_size, set_minimal_text_lines, set_padding_rect, set_pip,
    set_resize, set_resize_widget_type_tip, set_scrollbar, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_NG_ADD, WID_NG_CLIENT, WID_NG_CLIENT_LABEL, WID_NG_CLIENTS, WID_NG_DATE, WID_NG_DETAILS,
    WID_NG_FILTER, WID_NG_FILTER_LABEL, WID_NG_INFO, WID_NG_JOIN, WID_NG_LASTJOINED,
    WID_NG_LASTJOINED_LABEL, WID_NG_LASTJOINED_SPACER, WID_NG_MAIN, WID_NG_MAPSIZE, WID_NG_MATRIX,
    WID_NG_NAME, WID_NG_NEWGRF, WID_NG_NEWGRF_MISSING, WID_NG_NEWGRF_MISSING_SEL,
    WID_NG_NEWGRF_SEL, WID_NG_REFRESH, WID_NG_SCROLLBAR, WID_NG_SEARCH_INTERNET, WID_NG_SEARCH_LAN,
    WID_NG_START, WID_NG_YEARS,
};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// `ServerListPosition`: the place of a server in the list, or [`SLP_INVALID`].
type ServerListPosition = i32;
/// `SLP_INVALID`: no server is selected.
const SLP_INVALID: ServerListPosition = -1;

/// `NetworkGameWindow::last_sorting`: runtime saved values.
static LAST_SORTING: GameState<Listing> = GameState::new(Listing {
    order: false,
    criteria: 5,
});

/// `NWidgetServerListHeader`: full blown container to make it behave exactly as we want :)
struct ServerListHeader;

impl ServerListHeader {
    /// Minimum width before adding a new header
    const MINIMUM_NAME_WIDTH_BEFORE_NEW_HEADER: i32 = 150;
}

/// `MakeResizableHeader`, with the constructor of `NWidgetServerListHeader`.
fn make_resizable_header() -> Option<WidgetRef> {
    let nwid = make_custom_widget(
        NWidgetClass::Container,
        WidgetType::NWID_HORIZONTAL,
        ServerListHeader,
    );
    let leaf = |index, string, tip| {
        let tp = WidgetType::WWT_PUSHTXTBTN;
        let data = WidgetData {
            string,
            ..WidgetData::NONE
        };
        make_leaf(tp, Colours::COLOUR_WHITE, index, data, tip)
    };

    let name = leaf(
        WID_NG_NAME,
        STR_NETWORK_SERVER_LIST_GAME_NAME,
        STR_NETWORK_SERVER_LIST_GAME_NAME_TOOLTIP,
    );
    name.set_resize_x(1);
    name.set_resize_y(0);
    name.set_fill_x(1);
    name.set_fill_y(0);
    nwid.add(name);

    for (index, string, tip) in [
        (
            WID_NG_CLIENTS,
            STR_NETWORK_SERVER_LIST_CLIENTS_CAPTION,
            STR_NETWORK_SERVER_LIST_CLIENTS_CAPTION_TOOLTIP,
        ),
        (
            WID_NG_MAPSIZE,
            STR_NETWORK_SERVER_LIST_MAP_SIZE_CAPTION,
            STR_NETWORK_SERVER_LIST_MAP_SIZE_CAPTION_TOOLTIP,
        ),
        (
            WID_NG_DATE,
            STR_NETWORK_SERVER_LIST_DATE_CAPTION,
            STR_NETWORK_SERVER_LIST_DATE_CAPTION_TOOLTIP,
        ),
        (
            WID_NG_YEARS,
            STR_NETWORK_SERVER_LIST_PLAY_TIME_CAPTION,
            STR_NETWORK_SERVER_LIST_PLAY_TIME_CAPTION_TOOLTIP,
        ),
        (
            WID_NG_INFO,
            STR_EMPTY,
            STR_NETWORK_SERVER_LIST_INFO_ICONS_TOOLTIP,
        ),
    ] {
        let leaf = leaf(index, string, tip);
        if index == WID_NG_INFO {
            leaf.set_fill_x(0);
            leaf.set_fill_y(1);
        }
        nwid.add(leaf);
    }
    Some(nwid)
}

impl CustomWidgetClass for ServerListHeader {
    fn setup_smallest_size(&self, nwid: WidgetRef, w: WindowRef) {
        nwid.set_smallest_y(0); // Biggest child.
        nwid.set_fill_x(1);
        nwid.set_fill_y(0);
        nwid.set_resize_x(1); // We only resize in this direction
        nwid.set_resize_y(0); // We never resize in this direction

        // First initialise some variables...
        for child_wid in nwid.children() {
            child_wid.setup_smallest_size(w);
            let height = child_wid
                .smallest_y()
                .wrapping_add(child_wid.padding().vertical());
            nwid.set_smallest_y(nwid.smallest_y().max(height));
        }

        // ... then in a second pass make sure the 'current' sizes are set. Won't change for most widgets.
        for child_wid in nwid.children() {
            child_wid.set_current_x(child_wid.smallest_x());
            child_wid.set_current_y(nwid.smallest_y());
        }

        // First and last are always shown, rest not
        let (first, last) = ends(nwid);
        nwid.set_smallest_x(first.smallest_x().wrapping_add(last.smallest_x()));
        nwid.apply_aspect_ratio();
    }

    fn assign_size_position(&self, nwid: WidgetRef, place: GivenPlace) {
        native_assert!(
            place.given_width >= nwid.smallest_x() && place.given_height >= nwid.smallest_y()
        );

        nwid.set_pos_x(place.x);
        nwid.set_pos_y(place.y);
        nwid.set_current_x(place.given_width);
        nwid.set_current_y(place.given_height);

        let (first, last) = ends(nwid);
        let mut given_width = place.given_width.wrapping_sub(last.smallest_x());
        // The first and last widget are always visible, determine which other should be visible
        let mut previous = first;
        let between = nwid.children().count().saturating_sub(2);
        for child_wid in nwid.children().skip(1).take(between) {
            let minimum = scale_gui_trad(Self::MINIMUM_NAME_WIDTH_BEFORE_NEW_HEADER)
                .cast_unsigned()
                .wrapping_add(child_wid.smallest_x());
            if given_width > minimum && previous.current_x() != 0 {
                given_width = given_width.wrapping_sub(child_wid.smallest_x());
                child_wid.set_current_x(child_wid.smallest_x()); // Make visible.
            } else {
                child_wid.set_current_x(0); // Make invisible.
            }
            previous = child_wid;
        }

        // All remaining space goes to the first (name) widget
        first.set_current_x(given_width);

        // Now assign the widgets to their rightful place
        let mut position = 0_u32; // Place to put next child relative to origin of the container.
        let count = nwid.children().count();
        for i in 0..count {
            // From right to left the children are walked backwards.
            let slot = if place.rtl { count - 1 - i } else { i };
            let child_wid = nwid.children().nth(slot).expect("a child of the header");
            if child_wid.current_x() != 0 {
                child_wid.assign_size_position(
                    place.sizing,
                    place.x.wrapping_add_unsigned(position),
                    place.y,
                    child_wid.current_x(),
                    nwid.current_y(),
                    place.rtl,
                );
                position = position.wrapping_add(child_wid.current_x());
            }
        }
    }
}

/// The first and the last child of the header.
fn ends(nwid: WidgetRef) -> (WidgetRef, WidgetRef) {
    let mut children = nwid.children();
    let first = children.next().expect("the header has the name");
    (first, children.last().expect("the header has the icons"))
}

/// How a sort function orders two servers: whether the first comes before the second.
type Sorter = fn(&NetworkGame, &NetworkGame) -> bool;

/// `NetworkGameWindow::sorter_funcs`, by the place of the column.
static SORTER_FUNCS: [Sorter; 6] = [
    game_name_sorter,
    game_client_sorter,
    game_map_size_sorter,
    game_calendar_date_sorter,
    game_ticks_playing_sorter,
    game_allowed_sorter,
];

/// `NGameNameSorter`: sort servers by name.
fn game_name_sorter(a: &NetworkGame, b: &NetworkGame) -> bool {
    let (a_name, b_name) = (a.info.server_name.as_slice(), b.info.server_name.as_slice());
    let r = str_natural_compare(a_name, b_name, true); // Sort by name (natural sorting).
    if r != 0 {
        return r < 0;
    }
    a.connection_string.as_slice() < b.connection_string.as_slice()
}

/// `NGameClientSorter`: sort servers by the amount of clients online on a server. If the two servers
/// have the same amount, the one with the higher maximum is preferred.
fn game_client_sorter(a: &NetworkGame, b: &NetworkGame) -> bool {
    // Reverse as per default we are interested in most-clients first
    let clients = |game: &NetworkGame| (game.info.clients_on, game.info.clients_max);

    if clients(a) == clients(b) {
        return game_name_sorter(a, b);
    }
    clients(a) < clients(b)
}

/// `NGameMapSizeSorter`: sort servers by map size.
fn game_map_size_sorter(a: &NetworkGame, b: &NetworkGame) -> bool {
    let area = |game: &NetworkGame| {
        i32::from(game.info.map_height).wrapping_mul(i32::from(game.info.map_width))
    };
    // Sort by the area of the map.
    let mut r = area(a).wrapping_sub(area(b));

    if r == 0 {
        r = i32::from(a.info.map_width) - i32::from(b.info.map_width);
    }
    if r != 0 {
        r < 0
    } else {
        game_client_sorter(a, b)
    }
}

/// `NGameCalendarDateSorter`: sort servers by calendar date.
fn game_calendar_date_sorter(a: &NetworkGame, b: &NetworkGame) -> bool {
    let (a_date, b_date) = (a.info.calendar_date.base(), b.info.calendar_date.base());
    let r = a_date.wrapping_sub(b_date);
    if r != 0 {
        r < 0
    } else {
        game_client_sorter(a, b)
    }
}

/// `NGameTicksPlayingSorter`: sort servers by the number of ticks the game is running.
fn game_ticks_playing_sorter(a: &NetworkGame, b: &NetworkGame) -> bool {
    if a.info.ticks_playing == b.info.ticks_playing {
        return game_client_sorter(a, b);
    }
    a.info.ticks_playing < b.info.ticks_playing
}

/// `NGameAllowedSorter`: sort servers by joinability. If both servers are the same, prefer the
/// non-passworded server first.
fn game_allowed_sorter(a: &NetworkGame, b: &NetworkGame) -> bool {
    // What comes first, each `false` before `true`.
    let key = |game: &NetworkGame| {
        (
            // The servers we do not know anything about (the ones that did not reply) should be at the bottom)
            game.info.server_revision.is_empty(),
            // Reverse default as we are interested in version-compatible clients first
            !game.info.version_compatible,
            // The version-compatible ones are then sorted with NewGRF compatible first, incompatible last
            !game.info.compatible,
            // Passworded servers should be below unpassworded servers
            game.info.use_password,
        )
    };

    // Finally sort on the number of clients of the server in reverse order.
    if key(a) == key(b) {
        game_client_sorter(b, a)
    } else {
        key(a) < key(b)
    }
}

/// `NetworkGameWindow`.
pub(super) struct NetworkGameWindow {
    /// Selected server.
    server: Cell<Option<NetworkGameRef>>,
    /// The last joined server.
    last_joined: Cell<Option<NetworkGameRef>>,
    /// List with game servers.
    servers: WindowCell<GUIList<NetworkGameRef>>,
    /// Position of the selected server.
    list_pos: Cell<ServerListPosition>,
    /// Client name editbox.
    name_editbox: QueryString,
    /// Editbox for filter on servers.
    filter_editbox: QueryString,
    /// Did we ever press "Search Internet" button?
    searched_internet: Cell<bool>,
    /// Dimension of lock icon.
    lock: Cell<Dimension>,
    /// Dimension of compatibility icon.
    blot: Cell<Dimension>,
    /// Refresh the online servers on a regular interval.
    _refresh_interval: IntervalTimer<Self>,
}

impl NetworkGameWindow {
    /// The constructor.
    fn open() -> WindowRef {
        new_window(
            &NETWORK_GAME_WINDOW_DESC,
            |w| Self {
                server: Cell::new(None),
                last_joined: Cell::new(None),
                servers: WindowCell::new(GUIList::new()),
                list_pos: Cell::new(SLP_INVALID),
                name_editbox: QueryString::new(
                    NETWORK_CLIENT_NAME_LENGTH,
                    NETWORK_CLIENT_NAME_LENGTH,
                ),
                filter_editbox: QueryString::new(120, 120),
                searched_internet: Cell::new(false),
                lock: Cell::new(Dimension::default()),
                blot: Cell::new(Dimension::default()),
                _refresh_interval: IntervalTimer::new(w, 30_000, |this: &Self, _, _| {
                    if this.searched_internet.get() {
                        get_listing();
                    }
                }),
            },
            |this, w| {
                w.create_nested_tree();
                w.finish_init_nested(WindowNumberEnum::WN_NETWORK_WINDOW_GAME.into());

                let network = &settings_client().network;
                w.set_query_string(WID_NG_CLIENT, |this: &Self| &this.name_editbox);
                this.name_editbox
                    .assign(&setting_text(&network.client_name));

                w.set_query_string(WID_NG_FILTER, |this: &Self| &this.filter_editbox);
                this.filter_editbox
                    .set_cancel_button(QueryString::ACTION_CLEAR);
                w.set_focused_widget(WID_NG_FILTER);

                let last_joined = setting_text(&network.last_joined);
                this.last_joined
                    .set(network_add_server(&last_joined, false, false));
                this.server.set(this.last_joined.get());

                this.servers.with_mut(|servers| {
                    servers.set_listing(last_sorting());
                    servers.force_rebuild();
                });
            },
        )
    }

    /// `BuildGUINetworkGameList`: (re)build the GUI network game list (a.k.a. `servers`) as some
    /// major change has occurred. It ensures appropriate filtering and sorting, if both or either
    /// one is enabled.
    fn build_gui_network_game_list(&self, w: WindowRef) {
        self.servers.with_mut(|servers| {
            if !servers.need_rebuild() {
                return;
            }

            // Create temporary array of games to use for listing
            servers.rebuild(NetworkGameRef::iterate());

            let found = |server: Option<NetworkGameRef>| {
                server.is_some_and(|server| servers.contains(&server))
            };
            // A refresh can cause the current server to be delete; so unselect.
            if !found(self.last_joined.get()) {
                self.last_joined.set(None);
            }
            if !found(self.server.get()) {
                self.server.set(None);
                self.list_pos.set(SLP_INVALID);
            }

            // Apply the filter condition immediately, if a search string has been provided.
            let mut sf = StringFilter::new(None, false);
            self.filter_editbox.set_filter_term_of(&mut sf);

            if !sf.is_empty() {
                servers.filter(|item| Self::game_search_filter(*item, &mut sf));
            }

            w.scrollbar(WID_NG_SCROLLBAR).set_count(servers.len());

            // Sort the list of network games as requested.
            Self::sort(servers);
            self.update_list_pos(servers);
        });
    }

    /// `servers.Sort()`: whether the list was sorted. All its servers have to exist, which the
    /// original takes for granted: the rebuild that is due after a removal sorts the list too.
    fn sort(servers: &mut GUIList<NetworkGameRef>) -> bool {
        if !servers.iter().all(|server| server.with(|_| ()).is_some()) {
            return false;
        }
        let sorter = SORTER_FUNCS[usize::from(servers.sort_type())];
        servers.sort(|a, b| {
            let before = a.with(|a| b.with(|b| sorter(a, b)));
            before.flatten().expect("the servers were just found")
        })
    }

    /// `SortNetworkGameList`: sort the server list.
    fn sort_network_game_list(&self) {
        self.servers.with_mut(|servers| {
            if Self::sort(servers) {
                self.update_list_pos(servers);
            }
        });
    }

    /// `UpdateListPos`: set `list_pos` to match `server`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "UpdateListPos converts the std::distance to its ServerListPosition, an int"
    )]
    fn update_list_pos(&self, servers: &[NetworkGameRef]) {
        let place = servers
            .iter()
            .position(|server| Some(*server) == self.server.get());
        self.list_pos
            .set(place.map_or(SLP_INVALID, |place| place as ServerListPosition));
    }

    /// `NGameSearchFilter`.
    fn game_search_filter(item: NetworkGameRef, sf: &mut StringFilter) -> bool {
        sf.reset_state();
        item.with(|item| sf.add_line(item.info.server_name.as_slice()));
        sf.get_state()
    }

    /// `DrawServerLine`: draw a single server line.
    /// - `cur_item`: the server to draw.
    /// - `y`: from where to draw?
    /// - `highlight`: does the line need to be highlighted?
    fn draw_server_line(&self, w: WindowRef, cur_item: &NetworkGame, y: i32, highlight: bool) {
        let dimensions = widget_dimensions();
        let step_height = w.resize().step_height;
        let column = |widget| {
            let nwid = w.widget(widget).expect("the header has the column");
            (nwid.current_x() != 0).then(|| nwid.get_current_rect())
        };
        let shown =
            |widget| column(widget).expect("the first and the last column are always there");
        let (mut name, mut info) = (shown(WID_NG_NAME), shown(WID_NG_INFO));

        // show highlighted item with a different colour
        if highlight {
            let r = Rect {
                left: name.left.min(info.left),
                top: y,
                right: name.right.max(info.right),
                bottom: y.wrapping_add_unsigned(step_height).wrapping_sub(1),
            };
            gfx_fill_rect(r.shrink(dimensions.bevel), Fill::Opaque(PC_GREY));
        }

        // Offset to vertically position text.
        let height = get_height(FontSize::FS_NORMAL).cast_unsigned();
        let space = step_height
            .wrapping_sub(dimensions.matrix.vertical())
            .wrapping_sub(height)
            / 2;
        let text_y = y.wrapping_add_unsigned(u32::from(dimensions.matrix.top).wrapping_add(space));

        info = info.shrink(dimensions.framerect);
        name = name.shrink(dimensions.framerect);
        let draw = |r: Rect, text: &[u8], colour, align| {
            let style = TextStyle {
                colour,
                align,
                ..TextStyle::DEFAULT
            };
            draw_string(r.left, r.right, text_y, text, style);
        };
        let server = &cur_item.info;
        draw(
            name,
            server.server_name.as_slice(),
            TextColour::TC_BLACK,
            StringAlignment::SA_LEFT,
        );

        // only draw details if the server is online
        if cur_item.status != NetworkGameStatus::NGLS_ONLINE {
            return;
        }
        let centred =
            |r, text: &[u8], colour| draw(r, text, colour, StringAlignment::SA_HOR_CENTER);

        if let Some(clients) = column(WID_NG_CLIENTS) {
            let text = get_string(
                STR_NETWORK_SERVER_LIST_GENERAL_ONLINE,
                clients_and_companies(cur_item),
            );
            centred(clients, &text, TextColour::TC_FROMSTRING);
        }

        if let Some(mapsize) = column(WID_NG_MAPSIZE) {
            // map size
            let text = get_string(
                STR_NETWORK_SERVER_LIST_MAP_SIZE_SHORT,
                [
                    Integer(server.map_width.into()),
                    Integer(server.map_height.into()),
                ],
            );
            centred(mapsize, &text, TextColour::TC_FROMSTRING);
        }

        if let Some(date) = column(WID_NG_DATE) {
            // current date
            let ymd = convert_date_to_ymd(server.calendar_date);
            let year = i64::from(ymd.year.base()).cast_unsigned();
            let text = get_string(STR_JUST_INT, [Integer(year)]);
            centred(date, &text, TextColour::TC_BLACK);
        }

        if let Some(years) = column(WID_NG_YEARS) {
            // play time
            let text = get_string(STR_NETWORK_SERVER_LIST_PLAY_TIME_SHORT, play_time(cur_item));
            centred(years, &text, TextColour::TC_BLACK);
        }

        // Set top and bottom of info rect to current row.
        info.top = y;
        info.bottom = y.wrapping_add_unsigned(step_height).wrapping_sub(1);

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let icon = |sprite, pal: PaletteID, width: u32, end| {
            let r = info.with_width(width.cast_signed(), end);
            draw_sprite_ignore_padding(sprite, pal, r, StringAlignment::SA_CENTER);
        };

        // draw a lock if the server is password protected
        if server.use_password {
            icon(SPR_LOCK, PAL_NONE, self.lock.get().width, rtl);
        }

        // draw red or green icon, depending on compatibility with server
        let pal = if server.compatible {
            PALETTE_TO_GREEN
        } else if server.version_compatible {
            PALETTE_TO_YELLOW
        } else {
            PALETTE_TO_RED
        };
        icon(SPR_BLOT, pal, self.blot.get().width, !rtl);
    }

    /// `ScrollToSelectedServer`: scroll the list up or down to the currently selected server. If the
    /// server is below the currently displayed servers, it will scroll down an amount so that the
    /// server appears at the bottom. If the server is above the currently displayed servers, it will
    /// scroll up so that the server appears at the top.
    fn scroll_to_selected_server(&self, w: WindowRef) {
        if self.list_pos.get() == SLP_INVALID {
            return; // no server selected
        }
        w.scrollbar(WID_NG_SCROLLBAR)
            .scroll_towards(self.list_pos.get());
    }

    /// Read the selected server, if there is one.
    fn with_server<R>(&self, read: impl FnOnce(&NetworkGame) -> R) -> Option<R> {
        self.server.get().and_then(|server| server.with(read))
    }

    /// The address of the selected server, for a function that may change the list.
    fn selected_address(&self) -> Option<Vec<u8>> {
        self.with_server(|server| server.connection_string.as_slice().to_vec())
    }
}

impl Drop for NetworkGameWindow {
    #[expect(unsafe_code, reason = "stores to the module's static")]
    fn drop(&mut self) {
        let listing = self.servers.with(|servers| servers.get_listing());
        // SAFETY: The contract of `GameState`; one store.
        unsafe { LAST_SORTING.get().write(listing) };
    }
}

/// [`LAST_SORTING`].
#[expect(unsafe_code, reason = "loads the module's static")]
fn last_sorting() -> Listing {
    // SAFETY: The contract of `GameState`; one load.
    unsafe { LAST_SORTING.get().read() }
}

/// The parameters of a text with the clients and the companies of a server.
fn clients_and_companies(game: &NetworkGame) -> [StringParameterData<'static>; 4] {
    let info = &game.info;
    [
        info.clients_on,
        info.clients_max,
        info.companies_on,
        info.companies_max,
    ]
    .map(|count| Integer(count.into()))
}

/// The parameters of a text with the hours and minutes that a server has played.
fn play_time(game: &NetworkGame) -> [StringParameterData<'static>; 2] {
    let play_time = game.info.ticks_playing / u64::from(TICKS_PER_SECOND.unsigned_abs());
    [Integer(play_time / 60 / 60), Integer((play_time / 60) % 60)]
}

/// `GetHeaderString`, of the selected server.
fn get_header_string(server: Option<&NetworkGame>) -> StringID {
    let Some(server) = server else {
        return STR_NETWORK_SERVER_LIST_GAME_INFO;
    };
    match server.status {
        NetworkGameStatus::NGLS_OFFLINE => STR_NETWORK_SERVER_LIST_SERVER_OFFLINE,
        NetworkGameStatus::NGLS_ONLINE => STR_NETWORK_SERVER_LIST_GAME_INFO,
        NetworkGameStatus::NGLS_FULL => STR_NETWORK_SERVER_LIST_SERVER_FULL,
        NetworkGameStatus::NGLS_BANNED => STR_NETWORK_SERVER_LIST_SERVER_BANNED,
        NetworkGameStatus::NGLS_TOO_OLD => STR_NETWORK_SERVER_LIST_SERVER_TOO_OLD,
        _ => not_reached(),
    }
}

/// `DrawDetails`, of the selected server.
fn draw_details(sel: Option<&NetworkGame>, r: Rect) {
    const CENTRED: TextStyle = TextStyle {
        align: StringAlignment::SA_HOR_CENTER,
        ..TextStyle::DEFAULT
    };
    let dimensions = widget_dimensions();

    let mut tr = r.shrink(dimensions.frametext);
    let header_msg = get_string(get_header_string(sel), []);
    let height_of = |str: &[u8]| get_string_height(str, tr.width(), FontSize::FS_NORMAL);
    let name_height = sel.map_or(0, |sel| height_of(sel.info.server_name.as_slice()));
    let header_height = height_of(&header_msg)
        .wrapping_add(name_height)
        .wrapping_add_unsigned(dimensions.frametext.vertical());

    // Height for the title banner
    let banner = r.with_height(header_height, false);
    let mut hr = banner.shrink(dimensions.frametext);
    tr.top = tr.top.wrapping_add(header_height);

    // Draw the right menu
    // Create the nice darker rectangle at the details top
    gfx_fill_rect(
        banner.shrink(dimensions.bevel),
        Fill::Opaque(get_colour_gradient(
            Colours::COLOUR_LIGHT_BLUE,
            ColourShade::SHADE_NORMAL,
        )),
    );
    hr.top = draw_string_multi_line(hr, &header_msg, CENTRED);
    let Some(sel) = sel else { return };
    let info = &sel.info;

    let name_style = TextStyle {
        colour: TextColour::TC_ORANGE,
        ..CENTRED
    };
    draw_string_multi_line(hr, info.server_name.as_slice(), name_style); // game name
    if sel.status != NetworkGameStatus::NGLS_ONLINE {
        draw_string_multi_line(tr, &header_msg, CENTRED);
        return;
    }

    // show game info
    let mut line = |text: Vec<u8>| tr.top = draw_string_multi_line(tr, &text, TextStyle::DEFAULT);
    line(get_string(
        STR_NETWORK_SERVER_LIST_CLIENTS,
        clients_and_companies(sel),
    ));

    let climate =
        STR_CLIMATE_TEMPERATE_LANDSCAPE.base() + u32::from(info.landscape.to_underlying());
    line(get_string(
        STR_NETWORK_SERVER_LIST_LANDSCAPE,
        [Integer(climate.into())],
    )); // landscape

    line(get_string(
        STR_NETWORK_SERVER_LIST_MAP_SIZE,
        [
            Integer(info.map_width.into()),
            Integer(info.map_height.into()),
        ],
    )); // map size

    line(get_string(
        STR_NETWORK_SERVER_LIST_SERVER_VERSION,
        [String(info.server_revision.as_slice())],
    )); // server version

    let connection_string = sel.connection_string.as_slice();
    let invite_or_address = if connection_string.starts_with(b"+") {
        STR_NETWORK_SERVER_LIST_INVITE_CODE
    } else {
        STR_NETWORK_SERVER_LIST_SERVER_ADDRESS
    };
    line(get_string(invite_or_address, [String(connection_string)])); // server address / invite code

    for (text, date) in [
        (STR_NETWORK_SERVER_LIST_START_DATE, info.calendar_start), // start date
        (STR_NETWORK_SERVER_LIST_CURRENT_DATE, info.calendar_date), // current date
    ] {
        let date = i64::from(date.base()).cast_unsigned();
        line(get_string(text, [Integer(date)]));
    }

    line(get_string(
        STR_NETWORK_SERVER_LIST_PLAY_TIME,
        play_time(sel),
    )); // play time

    if info.gamescript_version != -1 {
        let version = i64::from(info.gamescript_version).cast_unsigned();
        line(get_string(
            STR_NETWORK_SERVER_LIST_GAMESCRIPT,
            [String(info.gamescript_name.as_slice()), Integer(version)],
        )); // gamescript name and version
    }

    tr.top = tr.top.wrapping_add(dimensions.vsep_wide);

    let remark = if !info.compatible {
        // server mismatch
        if info.version_compatible {
            STR_NETWORK_SERVER_LIST_GRF_MISMATCH
        } else {
            STR_NETWORK_SERVER_LIST_VERSION_MISMATCH
        }
    } else if info.clients_on == info.clients_max {
        // Show: server full, when clients_on == max_clients
        STR_NETWORK_SERVER_LIST_SERVER_FULL
    } else if info.use_password {
        STR_NETWORK_SERVER_LIST_PASSWORD // password warning
    } else {
        return;
    };
    draw_string_multi_line(tr, &get_string(remark, []), CENTRED);
}

impl WindowHandler for NetworkGameWindow {
    fn on_init(&self, _w: WindowRef) {
        self.lock.set(get_scaled_sprite_size(SPR_LOCK));
        self.blot.set(get_scaled_sprite_size(SPR_BLOT));
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let (lock, blot) = (self.lock.get(), self.blot.get());
        let dimensions = widget_dimensions();
        let text_height = get_height(FontSize::FS_NORMAL).cast_unsigned();
        let row_height = blot.height.max(text_height);
        let max_value = |value: u64| Integer(get_param_max_value(value, 0, FontSize::FS_NORMAL));
        let widest = |size: &mut WidgetSize, text: Vec<u8>| {
            // Make space for the arrow
            size.size.width = size.size.width.wrapping_add(2 * sort_button_width());
            size.size = maxdim(
                size.size,
                get_string_bounding_box(&text, FontSize::FS_NORMAL),
            );
        };
        match widget {
            WID_NG_MATRIX => {
                let height = row_height.wrapping_add(size.padding.height);
                size.resize.height = height;
                size.fill.height = height;
                size.size.height = height.wrapping_mul(12);
            }

            WID_NG_LASTJOINED => {
                size.size.height = row_height.wrapping_add(dimensions.matrix.vertical());
            }

            WID_NG_LASTJOINED_SPACER => size.size.width = get_vertical_dimension().width,

            WID_NG_NAME => {
                // Make space for the arrow
                size.size.width = size.size.width.wrapping_add(2 * sort_button_width());
            }

            WID_NG_CLIENTS => {
                let max_clients = max_value(MAX_CLIENTS.into());
                let max_companies = max_value(MAX_COMPANIES.into());
                let parameters = [max_clients, max_clients, max_companies, max_companies];
                widest(
                    size,
                    get_string(STR_NETWORK_SERVER_LIST_GENERAL_ONLINE, parameters),
                );
            }

            WID_NG_MAPSIZE => {
                let max_map_size = max_value(MAX_MAP_SIZE.into());
                let parameters = [max_map_size, max_map_size];
                widest(
                    size,
                    get_string(STR_NETWORK_SERVER_LIST_MAP_SIZE_SHORT, parameters),
                );
            }

            WID_NG_DATE | WID_NG_YEARS => {
                widest(size, get_string(STR_JUST_INT, [max_value(5)]));
            }

            WID_NG_INFO => {
                size.size.width = lock
                    .width
                    .wrapping_add_signed(dimensions.hsep_normal)
                    .wrapping_add(blot.width)
                    .wrapping_add(size.padding.width);
                size.size.height = lock
                    .height
                    .max(blot.height)
                    .wrapping_add(size.padding.height);
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "DrawWidget keeps the place of a line in a uint16_t"
    )]
    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_NG_MATRIX => {
                let mut y = r.top as u16;

                self.servers.with(|servers| {
                    let shown = w.scrollbar(WID_NG_SCROLLBAR).visible_range(servers.len());
                    for &ngl in &servers[shown] {
                        let highlight = Some(ngl) == self.server.get();
                        ngl.with(|ngl| self.draw_server_line(w, ngl, y.into(), highlight));
                        y = y.wrapping_add(w.resize().step_height as u16);
                    }
                });
            }

            WID_NG_LASTJOINED => {
                // Draw the last joined server, if any
                if let Some(last_joined) = self.last_joined.get() {
                    let highlight = Some(last_joined) == self.server.get();
                    last_joined.with(|ngl| self.draw_server_line(w, ngl, r.top, highlight));
                }
            }

            WID_NG_DETAILS => {
                if self.with_server(|sel| draw_details(Some(sel), r)).is_none() {
                    draw_details(None, r);
                }
            }

            WID_NG_NAME | WID_NG_CLIENTS | WID_NG_MAPSIZE | WID_NG_DATE | WID_NG_YEARS
            | WID_NG_INFO => {
                let listing = self.servers.with(|servers| servers.get_listing());
                if widget - WID_NG_NAME == WidgetID::from(listing.criteria) {
                    let state = if listing.order {
                        SortButtonState::SBS_DOWN
                    } else {
                        SortButtonState::SBS_UP
                    };
                    w.draw_sort_button_state(widget, state);
                }
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        if self.servers.with(|servers| servers.need_rebuild()) {
            self.build_gui_network_game_list(w);
        }
        if self.servers.with_mut(|servers| servers.need_resort()) {
            self.sort_network_game_list();
        }

        /// What the buttons follow of the selected server.
        struct Selected {
            online: bool,
            refreshing: bool,
            joinable: bool,
            has_newgrfs: bool,
            misses_newgrfs: bool,
        }
        let sel = self.with_server(|sel| Selected {
            online: sel.status == NetworkGameStatus::NGLS_ONLINE,
            refreshing: sel.refreshing,
            joinable: sel.info.clients_on < sel.info.clients_max // Server full
                && sel.info.compatible, // Revision mismatch
            has_newgrfs: !sel.info.grfconfig.is_empty(),
            misses_newgrfs: sel.info.version_compatible && !sel.info.compatible,
        });
        let sel = sel.as_ref();
        // 'Refresh' button invisible if no server selected
        w.set_widget_disabled_state(WID_NG_REFRESH, sel.is_none());
        // 'Join' button disabling conditions
        let can_join = sel.is_some_and(|sel| sel.online && sel.joinable);
        w.set_widget_disabled_state(WID_NG_JOIN, !can_join);

        w.set_widget_lowered_state(WID_NG_REFRESH, sel.is_some_and(|sel| sel.refreshing));

        // 'NewGRF Settings' button invisible if no NewGRF is used
        let newgrfs = sel.filter(|sel| sel.online && sel.has_newgrfs);
        let plane = |shown| if shown { 0 } else { SZSP_NONE };
        let mut changed = false;
        changed |= w.set_displayed_plane(WID_NG_NEWGRF_SEL, plane(newgrfs.is_some()));
        changed |= w.set_displayed_plane(
            WID_NG_NEWGRF_MISSING_SEL,
            plane(newgrfs.is_some_and(|sel| sel.misses_newgrfs)),
        );
        if changed {
            w.re_init(0, 0, false);
            return;
        }

        w.draw_widgets();
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "OnClick keeps a place in the list as an int and a column as uint8_t"
    )]
    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        match widget {
            WID_NG_NAME // Sort by name
            | WID_NG_CLIENTS // Sort by connected clients
            | WID_NG_MAPSIZE // Sort by map size
            | WID_NG_DATE // Sort by date
            | WID_NG_YEARS // Sort by years
            | WID_NG_INFO // Connectivity (green dot)
            => {
                let sort_type = (widget - WID_NG_NAME) as u8;
                let toggled = self.servers.with_mut(|servers| {
                    if servers.sort_type() == sort_type {
                        servers.toggle_sort_order();
                        return Some(servers.len() as ServerListPosition);
                    }
                    servers.set_sort_type(sort_type, SORTER_FUNCS.len());
                    servers.force_resort();
                    None
                });
                if let Some(count) = toggled {
                    let list_pos = self.list_pos.get();
                    if list_pos != SLP_INVALID {
                        self.list_pos
                            .set(count.wrapping_sub(list_pos).wrapping_sub(1));
                    }
                } else {
                    self.sort_network_game_list();
                }
                self.scroll_to_selected_server(w);
                w.set_dirty();
            }

            WID_NG_MATRIX => {
                // Show available network games
                let clicked = self.servers.with(|servers| {
                    let place = w.scrollbar(WID_NG_SCROLLBAR).scrolled_item(
                        servers.len(),
                        pt.y,
                        w,
                        WID_NG_MATRIX,
                        0,
                        -1,
                    );
                    place.map(|place| (place, servers[place]))
                });
                self.server.set(clicked.map(|(_, server)| server));
                self.list_pos
                    .set(clicked.map_or(SLP_INVALID, |(place, _)| place as ServerListPosition));
                w.set_dirty();

                if click_count > 1 && !w.is_widget_disabled(WID_NG_JOIN) {
                    self.on_click(w, pt, WID_NG_JOIN, 1);
                }
            }

            WID_NG_LASTJOINED => {
                if let Some(last_joined) = self.last_joined.get() {
                    self.server.set(Some(last_joined));

                    // search the position of the newly selected server
                    self.servers.with(|servers| self.update_list_pos(servers));
                    self.scroll_to_selected_server(w);
                    w.set_dirty();

                    if click_count > 1 && !w.is_widget_disabled(WID_NG_JOIN) {
                        self.on_click(w, pt, WID_NG_JOIN, 1);
                    }
                }
            }

            WID_NG_SEARCH_INTERNET => {
                get_listing();
                self.searched_internet.set(true);
            }

            WID_NG_SEARCH_LAN => network_udp_search_game(),

            // Add a server
            WID_NG_ADD => show_query_string(
                &setting_text(&settings_client().network.connect_to_ip),
                STR_NETWORK_SERVER_LIST_ENTER_SERVER_ADDRESS,
                NETWORK_HOSTNAME_PORT_LENGTH as u32, // maximum number of characters including '\0'
                w,
                CharSetFilter::CS_ALPHANUMERAL,
                QueryStringFlags::EMPTY.set(QueryStringFlag::AcceptUnchanged),
            ),

            WID_NG_START => super::show_network_start_server_window(), // Start server

            // Join Game
            WID_NG_JOIN => {
                if let Some(connection_string) = self.selected_address() {
                    network_client_connect_game(
                        &connection_string,
                        CompanyID::COMPANY_SPECTATOR,
                    );
                }
            }

            // Refresh
            WID_NG_REFRESH => {
                if self.with_server(|server| server.refreshing) == Some(false)
                    && let Some(connection_string) = self.selected_address()
                {
                    network_query_server(&connection_string);
                }
            }

            // NewGRF Settings
            WID_NG_NEWGRF => {
                if let Some(grfconfig) = self.server.get().and_then(NetworkGameRef::grfconfig) {
                    show_newgrf_settings(false, false, false, grfconfig);
                }
            }

            // Find missing content online
            WID_NG_NEWGRF_MISSING => {
                if let Some(grfconfig) = self.server.get().and_then(NetworkGameRef::grfconfig) {
                    show_missing_content_window(grfconfig);
                }
            }

            _ => {}
        }
    }

    /// Some data on this window has become invalid.
    fn on_invalidate_data(&self, w: WindowRef, _data: i32, _gui_scope: bool) {
        self.servers.with_mut(GUIList::force_rebuild);
        w.set_dirty();
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "OnKeyPress indexes the list with its int"
    )]
    fn on_key_press(&self, w: WindowRef, _key: u32, keycode: u16) -> EventState {
        let state = EventState::ES_NOT_HANDLED;
        let keycode = WindowKeyCodes::from_underlying(keycode);

        // handle up, down, pageup, pagedown, home and end
        let mut list_pos = self.list_pos.get();
        let handled = w
            .scrollbar(WID_NG_SCROLLBAR)
            .update_list_position_on_key_press(&mut list_pos, keycode);
        self.list_pos.set(list_pos);
        if handled == EventState::ES_HANDLED {
            if list_pos == SLP_INVALID {
                return EventState::ES_HANDLED;
            }

            let server = self.servers.with(|servers| servers[list_pos as usize]);
            self.server.set(Some(server));

            // Scroll to the new server if it is outside the current range.
            self.scroll_to_selected_server(w);

            // redraw window
            w.set_dirty();
            return EventState::ES_HANDLED;
        }

        if let Some(server) = self.server.get()
            && keycode == WindowKeyCodes::WKC_DELETE
        {
            // Press 'delete' to remove servers
            network_game_list_remove_item(server);
            if self.last_joined.get() == Some(server) {
                self.last_joined.set(None);
            }
            self.server.set(None);
            self.list_pos.set(SLP_INVALID);
        }

        state
    }

    fn on_editbox_changed(&self, w: WindowRef, wid: WidgetID) {
        match wid {
            WID_NG_FILTER => {
                self.servers.with_mut(GUIList::force_rebuild);
                self.build_gui_network_game_list(w);
                self.scroll_to_selected_server(w);
                w.set_dirty();
            }

            // Validation of the name will happen once the user tries to join or start a game, as getting
            // error messages while typing (e.g. when you clear the name) defeats the purpose of the check.
            WID_NG_CLIENT => settings_client()
                .network
                .client_name
                .set(NativeVec::from_vec(self.name_editbox.text())),

            _ => {}
        }
    }

    fn on_query_text_finished(&self, _w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str.filter(|str| !str.is_empty()) else {
            return;
        };

        settings_client()
            .network
            .connect_to_ip
            .set(NativeVec::from_vec(str.to_vec()));
        network_add_server(str, true, false);
        network_rebuild_host_list();
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_NG_SCROLLBAR)
            .set_capacity_from_widget(w, WID_NG_MATRIX, 0);
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_NETWORK_GAME_WIDGETS: &[NWidgetPart] = &[
    /* TOP */
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_LIGHT_BLUE),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_LIGHT_BLUE), set_string_tip(STR_NETWORK_SERVER_LIST_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_LIGHT_BLUE),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_LIGHT_BLUE, WID_NG_MAIN),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.sparse_resize),
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                /* LEFT SIDE */
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NG_FILTER_LABEL), set_string_tip(STR_LIST_FILTER_TITLE, STR_NULL),
                        nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_LIGHT_BLUE, WID_NG_FILTER), set_minimal_size(251, 0), set_fill(1, 0), set_resize(1, 0),
                                            set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
                    end_container(),
                    ncontainer(WidgetType::NWID_HORIZONTAL),
                        ncontainer(WidgetType::NWID_VERTICAL),
                            nwidget_function(make_resizable_header),
                            nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_LIGHT_BLUE, WID_NG_MATRIX), set_resize(1, 1), set_fill(1, 0),
                                                set_matrix_data_tip(1, 0, STR_NETWORK_SERVER_LIST_CLICK_GAME_TO_SELECT), set_scrollbar(WID_NG_SCROLLBAR),
                        end_container(),
                        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_LIGHT_BLUE, WID_NG_SCROLLBAR),
                    end_container(),
                    ncontainer(WidgetType::NWID_VERTICAL),
                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NG_LASTJOINED_LABEL), set_fill(1, 0),
                                            set_string_tip(STR_NETWORK_SERVER_LIST_LAST_JOINED_SERVER, STR_NULL), set_resize(1, 0),
                        ncontainer(WidgetType::NWID_HORIZONTAL),
                            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_LIGHT_BLUE, WID_NG_LASTJOINED), set_fill(1, 0), set_resize(1, 0),
                                                set_tool_tip(STR_NETWORK_SERVER_LIST_CLICK_TO_SELECT_LAST_TOOLTIP),
                            end_container(),
                            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_NG_LASTJOINED_SPACER), set_fill(0, 0),
                        end_container(),
                    end_container(),
                end_container(),
                /* RIGHT SIDE */
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NG_CLIENT_LABEL), set_string_tip(STR_NETWORK_SERVER_LIST_PLAYER_NAME, STR_NULL),
                        nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_LIGHT_BLUE, WID_NG_CLIENT), set_minimal_size(151, 0), set_fill(1, 0), set_resize(1, 0),
                                            set_string_tip(STR_NETWORK_SERVER_LIST_PLAYER_NAME_OSKTITLE, STR_NETWORK_SERVER_LIST_ENTER_NAME_TOOLTIP),
                    end_container(),
                    ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_LIGHT_BLUE, WID_NG_DETAILS), set_minimal_size(140, 0), set_minimal_text_lines(15, 0, FontSize::FS_NORMAL), set_resize(0, 1),
                        end_container(),
                        ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_NG_NEWGRF_MISSING_SEL),
                                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NG_NEWGRF_MISSING), set_fill(1, 0), set_string_tip(STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_BUTTON, STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_TOOLTIP),
                            end_container(),
                            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_NG_NEWGRF_SEL),
                                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NG_NEWGRF), set_fill(1, 0), set_string_tip(STR_MAPGEN_NEWGRF_SETTINGS, STR_MAPGEN_NEWGRF_SETTINGS_TOOLTIP),
                            end_container(),
                            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NG_JOIN), set_fill(1, 0), set_string_tip(STR_NETWORK_SERVER_LIST_JOIN_GAME, STR_NULL),
                                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NG_REFRESH), set_fill(1, 0), set_string_tip(STR_NETWORK_SERVER_LIST_REFRESH, STR_NETWORK_SERVER_LIST_REFRESH_TOOLTIP),
                            end_container(),
                        end_container(),
                    end_container(),
                end_container(),
            end_container(),
            /* BOTTOM */
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NG_SEARCH_INTERNET), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_NETWORK_SERVER_LIST_SEARCH_SERVER_INTERNET, STR_NETWORK_SERVER_LIST_SEARCH_SERVER_INTERNET_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NG_SEARCH_LAN), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_NETWORK_SERVER_LIST_SEARCH_SERVER_LAN, STR_NETWORK_SERVER_LIST_SEARCH_SERVER_LAN_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NG_ADD), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_NETWORK_SERVER_LIST_ADD_SERVER, STR_NETWORK_SERVER_LIST_ADD_SERVER_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NG_START), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_NETWORK_SERVER_LIST_START_SERVER, STR_NETWORK_SERVER_LIST_START_SERVER_TOOLTIP),
            end_container(),
        end_container(),
        /* Resize button. */
        ncontainer(WidgetType::NWID_HORIZONTAL),
            ncontainer(WidgetType::NWID_SPACER), set_fill(1, 0), set_resize(1, 0),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_LIGHT_BLUE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_network_game_window_desc`.
pub(crate) static NETWORK_GAME_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "list_servers",
    (1000, 730),
    WindowClass::WC_NETWORK_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_NETWORK_GAME_WIDGETS,
);

/// `ShowNetworkGameWindow` (`network_gui.h`): open the list of servers.
pub(crate) fn show_network_game_window() {
    /// `first`.
    static FIRST: AtomicBool = AtomicBool::new(true);
    close_window_by_id(
        WindowClass::WC_NETWORK_WINDOW,
        WindowNumberEnum::WN_NETWORK_WINDOW_START.into(),
        true,
        0,
    );

    // Only show once
    if FIRST.swap(false, Relaxed) {
        // Add all servers from the config file to our list.
        for iter in network_host_list() {
            network_add_server(&iter, true, false);
        }
    }

    NetworkGameWindow::open();
}

/// `ShowNetworkGameWindow` for C++.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_network_game_window() {
    show_network_game_window();
}
