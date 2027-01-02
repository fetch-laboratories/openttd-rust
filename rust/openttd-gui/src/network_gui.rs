/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of the Network related GUIs (`network_gui.cpp`): the windows to start a server and
//! to join one, the questions about the relay and the survey, and the window that previews the
//! survey. The list of servers is in [`server_list`], and the client list in [`client_list`].

pub(crate) mod client_list;
pub(crate) mod server_list;

use crate::dropdown::show_drop_down_list;
use crate::fios_gui::show_save_load_dialog;
use crate::genworld_gui::show_generate_landscape;
use crate::misc_gui::show_query_string;
use crate::rail_gui::pip;
use crate::textfile_gui::{TextfileSource, TextfileWindow, close_textfile_of};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::MAX_COMPANIES;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AbstractFileType, AspectFlag, AspectFlags, Dimension, DropDownList, DropDownOptions, FrameFlag,
    FrameFlags, GENERATE_NEW_SEED, JoinProgress, NETWORK_NAME_LENGTH, NETWORK_PASSWORD_LENGTH,
    NETWORK_SURVEY_DETAILS_LINK, NWidContainerFlag, NWidContainerFlags, NWidgetPart, NativeVec,
    NetworkRelayWindowCloseData, ParticipateSurvey, Point, QueryString, QueryStringFlags, Rect,
    RustWindowDesc, SPR_ARROW_DOWN, SPR_ARROW_UP, SaveLoadOperation, TextStyle, TextfileType,
    UseRelayService, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowClass,
    WindowDefaultFlag, WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber,
    WindowNumberEnum, WindowPosition, WindowRef, centre_bounds, clamp, close_window_by_class,
    close_window_by_id, connect_failure, create_payload_preview, ctrl_pressed, draw_frame_rect,
    draw_string, draw_string_multi_line, find_window_by_id, get_height, get_main_window,
    get_param_max_digits, get_param_max_value, get_string, get_string_bounding_box,
    get_string_id_bounding_box, join_progress, make_drop_down_list_string_item, maxdim,
    network_disconnect, network_validate_our_client_name, network_validate_server_name, new_window,
    open_browser, parse_signed_integer_clamped, screen_size, send_auth_response,
    set_is_network_server, set_left_button_clicked, set_string_setting, setting_span,
    settings_client, start_new_game_without_gui, start_turn_connection, switch_to_mode,
    widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::network_internal::NetworkJoinStatus;
use openttd_kernels::network_type::{MAX_CLIENTS, ServerGameType};
use openttd_kernels::openttd::SwitchMode;
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::table::strings::{
    STR_BUTTON_CANCEL, STR_INTRO_LOAD_GAME, STR_INTRO_NEW_GAME, STR_INTRO_PLAY_HEIGHTMAP,
    STR_INTRO_PLAY_SCENARIO, STR_INTRO_TOOLTIP_LOAD_GAME, STR_INTRO_TOOLTIP_NEW_GAME,
    STR_INTRO_TOOLTIP_PLAY_HEIGHTMAP, STR_INTRO_TOOLTIP_PLAY_SCENARIO, STR_JUST_INT,
    STR_NETWORK_ASK_RELAY_CAPTION, STR_NETWORK_ASK_RELAY_NO, STR_NETWORK_ASK_RELAY_TEXT,
    STR_NETWORK_ASK_RELAY_YES_ALWAYS, STR_NETWORK_ASK_RELAY_YES_ONCE,
    STR_NETWORK_ASK_SURVEY_CAPTION, STR_NETWORK_ASK_SURVEY_LINK, STR_NETWORK_ASK_SURVEY_NO,
    STR_NETWORK_ASK_SURVEY_PREVIEW, STR_NETWORK_ASK_SURVEY_TEXT, STR_NETWORK_ASK_SURVEY_YES,
    STR_NETWORK_CONNECTING_1, STR_NETWORK_CONNECTING_CAPTION, STR_NETWORK_CONNECTING_DOWNLOADING_1,
    STR_NETWORK_CONNECTING_DOWNLOADING_2, STR_NETWORK_CONNECTING_WAITING,
    STR_NETWORK_CONNECTION_DISCONNECT, STR_NETWORK_NEED_GAME_PASSWORD_CAPTION,
    STR_NETWORK_SERVER_VISIBILITY_INVITE_ONLY, STR_NETWORK_SERVER_VISIBILITY_LOCAL,
    STR_NETWORK_SERVER_VISIBILITY_PUBLIC, STR_NETWORK_START_SERVER_CAPTION,
    STR_NETWORK_START_SERVER_CLIENTS_SELECT, STR_NETWORK_START_SERVER_COMPANIES_SELECT,
    STR_NETWORK_START_SERVER_NEW_GAME_NAME, STR_NETWORK_START_SERVER_NEW_GAME_NAME_OSKTITLE,
    STR_NETWORK_START_SERVER_NEW_GAME_NAME_TOOLTIP, STR_NETWORK_START_SERVER_NUMBER_OF_CLIENTS,
    STR_NETWORK_START_SERVER_NUMBER_OF_CLIENTS_TOOLTIP,
    STR_NETWORK_START_SERVER_NUMBER_OF_COMPANIES,
    STR_NETWORK_START_SERVER_NUMBER_OF_COMPANIES_TOOLTIP,
    STR_NETWORK_START_SERVER_PASSWORD_TOOLTIP, STR_NETWORK_START_SERVER_SET_PASSWORD,
    STR_NETWORK_START_SERVER_VISIBILITY_LABEL, STR_NETWORK_START_SERVER_VISIBILITY_TOOLTIP,
    STR_NULL, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_alignment, set_aspect,
    set_fill, set_minimal_size, set_padding_rect, set_pip, set_pip_ratio, set_sprite_tip,
    set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_NAR_CAPTION, WID_NAR_NO, WID_NAR_TEXT, WID_NAR_YES_ALWAYS, WID_NAR_YES_ONCE,
    WID_NAS_CAPTION, WID_NAS_LINK, WID_NAS_NO, WID_NAS_PREVIEW, WID_NAS_TEXT, WID_NAS_YES,
    WID_NJS_CANCELOK, WID_NJS_PROGRESS_BAR, WID_NJS_PROGRESS_TEXT, WID_NSS_BACKGROUND,
    WID_NSS_CANCEL, WID_NSS_CLIENTS_BTND, WID_NSS_CLIENTS_BTNU, WID_NSS_CLIENTS_LABEL,
    WID_NSS_CLIENTS_TXT, WID_NSS_COMPANIES_BTND, WID_NSS_COMPANIES_BTNU, WID_NSS_COMPANIES_LABEL,
    WID_NSS_COMPANIES_TXT, WID_NSS_CONNTYPE_BTN, WID_NSS_CONNTYPE_LABEL, WID_NSS_GAMENAME,
    WID_NSS_GAMENAME_LABEL, WID_NSS_GENERATE_GAME, WID_NSS_LOAD_GAME, WID_NSS_PLAY_HEIGHTMAP,
    WID_NSS_PLAY_SCENARIO, WID_NSS_SETPWD,
};
use std::cell::Cell;

/// The bytes of a setting.
fn setting_text(setting: &Cell<NativeVec<u8>>) -> Vec<u8> {
    let text = setting.take();
    let copy = text.as_slice().to_vec();
    setting.set(text);
    copy
}

/// The text that is a number of places after another one.
fn string_after(first: StringID, places: u8) -> StringID {
    StringID::from_base(first.base() + u32::from(places))
}

/// `GetStringBoundingBox`, with the normal font.
fn bounding_box(str: &[u8]) -> Dimension {
    get_string_bounding_box(str, FontSize::FS_NORMAL)
}

/// `BuildVisibilityDropDownList`.
fn build_visibility_drop_down_list() -> DropDownList {
    let mut list = DropDownList::new();

    for (text, game_type) in [
        (
            STR_NETWORK_SERVER_VISIBILITY_LOCAL,
            ServerGameType::SERVER_GAME_TYPE_LOCAL,
        ),
        (
            STR_NETWORK_SERVER_VISIBILITY_INVITE_ONLY,
            ServerGameType::SERVER_GAME_TYPE_INVITE_ONLY,
        ),
        (
            STR_NETWORK_SERVER_VISIBILITY_PUBLIC,
            ServerGameType::SERVER_GAME_TYPE_PUBLIC,
        ),
    ] {
        list.push(make_drop_down_list_string_item(
            get_string(text, []),
            game_type.to_underlying().into(),
            false,
            false,
        ));
    }

    list
}

/// `NetworkStartServerWindow`.
struct NetworkStartServerWindow {
    /// The widget that has the pop-up input menu
    widget_id: Cell<WidgetID>,
    /// Server name editbox.
    name_editbox: QueryString,
}

impl NetworkStartServerWindow {
    /// The constructor.
    fn open() -> WindowRef {
        new_window(
            &NETWORK_START_SERVER_WINDOW_DESC,
            |_| Self {
                widget_id: Cell::new(0),
                name_editbox: QueryString::new(NETWORK_NAME_LENGTH, NETWORK_NAME_LENGTH),
            },
            |this, w| {
                w.init_nested(WindowNumberEnum::WN_NETWORK_WINDOW_START.into());

                w.set_query_string(WID_NSS_GAMENAME, |this: &Self| &this.name_editbox);
                this.name_editbox
                    .assign(&setting_text(&settings_client().network.server_name));

                w.set_focused_widget(WID_NSS_GAMENAME);
            },
        )
    }

    /// Ask for a text on behalf of a widget.
    fn ask(
        &self,
        w: WindowRef,
        widget: WidgetID,
        str: &[u8],
        caption: StringID,
        maxsize: u32,
        afilter: CharSetFilter,
    ) {
        self.widget_id.set(widget);
        show_query_string(str, caption, maxsize, w, afilter, QueryStringFlags::EMPTY);
    }

    /// `CheckServerName`.
    fn check_server_name(&self) -> bool {
        let mut str = self.name_editbox.text();
        if !network_validate_server_name(&mut str) {
            return false;
        }

        set_string_setting(b"network.server_name", &str);
        true
    }
}

impl WindowHandler for NetworkStartServerWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let network = &settings_client().network;
        match widget {
            WID_NSS_CONNTYPE_BTN => {
                let game_type = network.server_game_type.get().to_underlying();
                get_string(
                    string_after(STR_NETWORK_SERVER_VISIBILITY_LOCAL, game_type),
                    [],
                )
            }

            WID_NSS_CLIENTS_TXT => get_string(
                STR_NETWORK_START_SERVER_CLIENTS_SELECT,
                [Integer(network.max_clients.get().into())],
            ),

            WID_NSS_COMPANIES_TXT => get_string(
                STR_NETWORK_START_SERVER_COMPANIES_SELECT,
                [Integer(network.max_companies.get().into())],
            ),

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_NSS_CONNTYPE_BTN {
            let text = |text| bounding_box(&get_string(text, []));
            size.size = maxdim(
                maxdim(
                    text(STR_NETWORK_SERVER_VISIBILITY_LOCAL),
                    text(STR_NETWORK_SERVER_VISIBILITY_PUBLIC),
                ),
                text(STR_NETWORK_SERVER_VISIBILITY_INVITE_ONLY),
            );
            size.size.width = size.size.width.wrapping_add(size.padding.width);
            size.size.height = size.size.height.wrapping_add(size.padding.height);
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        // If password is set, draw red '*' next to 'Set password' button. The area of the button,
        // which bounds what it draws, hides the star, here as in the original.
        if widget == WID_NSS_SETPWD
            && setting_span(&settings_client().network.server_password).size != 0
        {
            let framerect = widget_dimensions().framerect;
            draw_string(
                r.right.wrapping_add(framerect.left.into()),
                w.width().wrapping_sub(framerect.right.into()),
                r.top,
                b"*",
                TextStyle {
                    colour: TextColour::TC_RED,
                    ..TextStyle::DEFAULT
                },
            );
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the clamped numbers fit the uint8_t of their settings, and the lengths a uint"
    )]
    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        let network = &settings_client().network;
        let number = |value: u8| get_string(STR_JUST_INT, [Integer(value.into())]);
        match widget {
            // Cancel button
            WID_NSS_CANCEL => server_list::show_network_game_window(),

            // Set password button
            WID_NSS_SETPWD => self.ask(
                w,
                WID_NSS_SETPWD,
                &setting_text(&network.server_password),
                STR_NETWORK_START_SERVER_SET_PASSWORD,
                NETWORK_PASSWORD_LENGTH as u32,
                CharSetFilter::CS_ALPHANUMERAL,
            ),

            // Connection type
            WID_NSS_CONNTYPE_BTN => show_drop_down_list(
                w,
                build_visibility_drop_down_list(),
                network.server_game_type.get().to_underlying().into(),
                WID_NSS_CONNTYPE_BTN,
                0,
                DropDownOptions::EMPTY,
            ),

            WID_NSS_CLIENTS_BTND | WID_NSS_CLIENTS_BTNU // Click on up/down button for number of clients
            | WID_NSS_COMPANIES_BTND | WID_NSS_COMPANIES_BTNU // Click on up/down button for number of companies
            => {
                // Don't allow too fast scrolling.
                if !w.flags().test(WindowFlag::Timeout) || w.timeout_timer() <= 1 {
                    w.handle_button_click(widget);
                    w.set_dirty();
                    match widget {
                        WID_NSS_CLIENTS_BTND | WID_NSS_CLIENTS_BTNU => {
                            let clients = i32::from(network.max_clients.get());
                            let clients = clients + (widget - WID_NSS_CLIENTS_TXT);
                            network
                                .max_clients
                                .set(clamp(clients, 2, MAX_CLIENTS.cast_signed()) as u8);
                        }
                        _ => {
                            let companies = i32::from(network.max_companies.get());
                            let companies = companies + (widget - WID_NSS_COMPANIES_TXT);
                            network
                                .max_companies
                                .set(clamp(companies, 1, MAX_COMPANIES.into()) as u8);
                        }
                    }
                }
                set_left_button_clicked(false);
            }

            // Click on number of clients
            WID_NSS_CLIENTS_TXT => self.ask(
                w,
                WID_NSS_CLIENTS_TXT,
                &number(network.max_clients.get()),
                STR_NETWORK_START_SERVER_NUMBER_OF_CLIENTS,
                4,
                CharSetFilter::CS_NUMERAL,
            ),

            // Click on number of companies
            WID_NSS_COMPANIES_TXT => self.ask(
                w,
                WID_NSS_COMPANIES_TXT,
                &number(network.max_companies.get()),
                STR_NETWORK_START_SERVER_NUMBER_OF_COMPANIES,
                3,
                CharSetFilter::CS_NUMERAL,
            ),

            // Start game
            WID_NSS_GENERATE_GAME | WID_NSS_LOAD_GAME | WID_NSS_PLAY_SCENARIO
            | WID_NSS_PLAY_HEIGHTMAP => {
                if !self.check_server_name() {
                    return;
                }
                set_is_network_server(true);
                let load = |filetype| show_save_load_dialog(filetype, SaveLoadOperation::SLO_LOAD);
                match widget {
                    WID_NSS_LOAD_GAME => load(AbstractFileType::FT_SAVEGAME),
                    WID_NSS_PLAY_SCENARIO => load(AbstractFileType::FT_SCENARIO),
                    WID_NSS_PLAY_HEIGHTMAP => load(AbstractFileType::FT_HEIGHTMAP),
                    _ if ctrl_pressed() => start_new_game_without_gui(GENERATE_NEW_SEED),
                    _ => show_generate_landscape(),
                }
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "OnDropdownSelect converts the index to its ServerGameType"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        match widget {
            WID_NSS_CONNTYPE_BTN => settings_client()
                .network
                .server_game_type
                .set(ServerGameType::from_underlying(index as u8)),
            _ => not_reached(),
        }

        w.set_dirty();
    }

    fn on_timeout(&self, w: WindowRef) {
        for widget in [
            WID_NSS_CLIENTS_BTND,
            WID_NSS_CLIENTS_BTNU,
            WID_NSS_COMPANIES_BTND,
            WID_NSS_COMPANIES_BTNU,
        ] {
            w.raise_widget_when_lowered(widget);
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the clamped numbers fit the uint8_t of their settings"
    )]
    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else { return };
        let network = &settings_client().network;

        if self.widget_id.get() == WID_NSS_SETPWD {
            network
                .server_password
                .set(NativeVec::from_vec(str.to_vec()));
        } else {
            let Some(value) = parse_signed_integer_clamped(str, 10) else {
                return;
            };
            w.set_widget_dirty(self.widget_id.get());
            match self.widget_id.get() {
                WID_NSS_CLIENTS_TXT => {
                    network
                        .max_clients
                        .set(clamp(value, 2, MAX_CLIENTS.cast_signed()) as u8);
                }
                WID_NSS_COMPANIES_TXT => {
                    network
                        .max_companies
                        .set(clamp(value, 1, MAX_COMPANIES.into()) as u8);
                }
                _ => not_reached(),
            }
        }

        w.set_dirty();
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_NETWORK_START_SERVER_WINDOW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_LIGHT_BLUE),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_LIGHT_BLUE), set_string_tip(STR_NETWORK_START_SERVER_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_LIGHT_BLUE, WID_NSS_BACKGROUND),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.sparse),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                    /* Game name widgets */
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NSS_GAMENAME_LABEL), set_fill(1, 0), set_string_tip(STR_NETWORK_START_SERVER_NEW_GAME_NAME, STR_NULL),
                    nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_LIGHT_BLUE, WID_NSS_GAMENAME), set_fill(1, 0), set_string_tip(STR_NETWORK_START_SERVER_NEW_GAME_NAME_OSKTITLE, STR_NETWORK_START_SERVER_NEW_GAME_NAME_TOOLTIP),
                end_container(),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NSS_CONNTYPE_LABEL), set_fill(1, 0), set_string_tip(STR_NETWORK_START_SERVER_VISIBILITY_LABEL, STR_NULL),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_LIGHT_BLUE, WID_NSS_CONNTYPE_BTN), set_fill(1, 0), set_tool_tip(STR_NETWORK_START_SERVER_VISIBILITY_TOOLTIP),
                    end_container(),
                    ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NSS_SETPWD), set_fill(1, 0), set_string_tip(STR_NETWORK_START_SERVER_SET_PASSWORD, STR_NETWORK_START_SERVER_PASSWORD_TOOLTIP),
                    end_container(),
                end_container(),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NSS_CLIENTS_LABEL), set_fill(1, 0), set_string_tip(STR_NETWORK_START_SERVER_NUMBER_OF_CLIENTS, STR_NULL),
                        ncontainer(WidgetType::NWID_HORIZONTAL),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_LIGHT_BLUE, WID_NSS_CLIENTS_BTND), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1), set_sprite_tip(SPR_ARROW_DOWN, STR_NETWORK_START_SERVER_NUMBER_OF_CLIENTS_TOOLTIP),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_LIGHT_BLUE, WID_NSS_CLIENTS_TXT), set_fill(1, 0), set_tool_tip(STR_NETWORK_START_SERVER_NUMBER_OF_CLIENTS_TOOLTIP),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_LIGHT_BLUE, WID_NSS_CLIENTS_BTNU), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1), set_sprite_tip(SPR_ARROW_UP, STR_NETWORK_START_SERVER_NUMBER_OF_CLIENTS_TOOLTIP),
                        end_container(),
                    end_container(),
                    ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NSS_COMPANIES_LABEL), set_fill(1, 0), set_string_tip(STR_NETWORK_START_SERVER_NUMBER_OF_COMPANIES, STR_NULL),
                        ncontainer(WidgetType::NWID_HORIZONTAL),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_LIGHT_BLUE, WID_NSS_COMPANIES_BTND), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1), set_sprite_tip(SPR_ARROW_DOWN, STR_NETWORK_START_SERVER_NUMBER_OF_COMPANIES_TOOLTIP),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_LIGHT_BLUE, WID_NSS_COMPANIES_TXT), set_fill(1, 0), set_tool_tip(STR_NETWORK_START_SERVER_NUMBER_OF_COMPANIES_TOOLTIP),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_LIGHT_BLUE, WID_NSS_COMPANIES_BTNU), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1), set_sprite_tip(SPR_ARROW_UP, STR_NETWORK_START_SERVER_NUMBER_OF_COMPANIES_TOOLTIP),
                        end_container(),
                    end_container(),
                end_container(),
            end_container(),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                /* 'generate game' and 'load game' buttons */
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NSS_GENERATE_GAME), set_string_tip(STR_INTRO_NEW_GAME, STR_INTRO_TOOLTIP_NEW_GAME), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NSS_LOAD_GAME), set_string_tip(STR_INTRO_LOAD_GAME, STR_INTRO_TOOLTIP_LOAD_GAME), set_fill(1, 0),
                end_container(),
                /* 'play scenario' and 'play heightmap' buttons */
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NSS_PLAY_SCENARIO), set_string_tip(STR_INTRO_PLAY_SCENARIO, STR_INTRO_TOOLTIP_PLAY_SCENARIO), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NSS_PLAY_HEIGHTMAP), set_string_tip(STR_INTRO_PLAY_HEIGHTMAP, STR_INTRO_TOOLTIP_PLAY_HEIGHTMAP), set_fill(1, 0),
                end_container(),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(1, 0, 1),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NSS_CANCEL), set_string_tip(STR_BUTTON_CANCEL, STR_NULL), set_minimal_size(128, 12),
            end_container(),
        end_container(),
    end_container(),
];

/// `_network_start_server_window_desc`.
pub(crate) static NETWORK_START_SERVER_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_NETWORK_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_NETWORK_START_SERVER_WINDOW_WIDGETS,
);

/// `ShowNetworkStartServerWindow`.
fn show_network_start_server_window() {
    if !network_validate_our_client_name() {
        return;
    }

    close_window_by_id(
        WindowClass::WC_NETWORK_WINDOW,
        WindowNumberEnum::WN_NETWORK_WINDOW_GAME.into(),
        true,
        0,
    );

    NetworkStartServerWindow::open();
}

/// `NetworkJoinStatusWindow`.
///
/// Its Disconnect button frees the window while the click is handled, so it holds nothing but this
/// flag: see [`on_click`](WindowHandler::on_click).
#[derive(Default)]
struct NetworkJoinStatusWindow {
    /// `request != nullptr`: whether the server asked for its password. It stays set once the player
    /// has answered, as the original's pointer does.
    request: Cell<bool>,
}

impl WindowHandler for NetworkJoinStatusWindow {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "DrawWidget keeps the progress in a uint8_t"
    )]
    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        let JoinProgress {
            status,
            waiting,
            bytes,
            bytes_total,
        } = join_progress();
        match widget {
            WID_NJS_PROGRESS_BAR => {
                // Draw the % complete with a bar and a text
                let border =
                    FrameFlags::from_element(FrameFlag::BorderOnly).set(FrameFlag::Lowered);
                draw_frame_rect(r, Colours::COLOUR_GREY, border);
                let ir = r.shrink(widget_dimensions().bevel);
                // used for progress bar
                let progress = match status {
                    NetworkJoinStatus::NETWORK_JOIN_STATUS_CONNECTING
                    | NetworkJoinStatus::NETWORK_JOIN_STATUS_AUTHORIZING
                    | NetworkJoinStatus::NETWORK_JOIN_STATUS_GETTING_COMPANY_INFO => 10, // first two stages 10%
                    NetworkJoinStatus::NETWORK_JOIN_STATUS_WAITING => 15, // third stage is 15%
                    // We don't have the final size yet; the server is still compressing!
                    NetworkJoinStatus::NETWORK_JOIN_STATUS_DOWNLOADING if bytes_total == 0 => 15,
                    // Waiting is 15%, so the remaining downloading of the map is maximum 70%
                    _ => (bytes.wrapping_mul(100 - 15) / bytes_total).wrapping_add(15) as u8,
                };
                let width = ir.width().wrapping_mul(progress.into()) / 100;
                let rtl = current_text_dir() == TextDirection::TD_RTL;
                draw_frame_rect(
                    ir.with_width(width, rtl),
                    Colours::COLOUR_MAUVE,
                    FrameFlags::EMPTY,
                );
                let height = get_height(FontSize::FS_NORMAL);
                draw_string(
                    ir.left,
                    ir.right,
                    centre_bounds(ir.top, ir.bottom, height),
                    &status_text(status.to_underlying()),
                    TextStyle {
                        align: StringAlignment::SA_HOR_CENTER,
                        ..TextStyle::DEFAULT
                    },
                );
            }

            WID_NJS_PROGRESS_TEXT => {
                let text = match status {
                    NetworkJoinStatus::NETWORK_JOIN_STATUS_WAITING => {
                        get_string(STR_NETWORK_CONNECTING_WAITING, [Integer(waiting.into())])
                    }
                    NetworkJoinStatus::NETWORK_JOIN_STATUS_DOWNLOADING if bytes_total == 0 => {
                        get_string(
                            STR_NETWORK_CONNECTING_DOWNLOADING_1,
                            [Integer(bytes.into())],
                        )
                    }
                    NetworkJoinStatus::NETWORK_JOIN_STATUS_DOWNLOADING => get_string(
                        STR_NETWORK_CONNECTING_DOWNLOADING_2,
                        [Integer(bytes.into()), Integer(bytes_total.into())],
                    ),
                    _ => return,
                };
                let style = TextStyle {
                    align: StringAlignment::SA_CENTER,
                    ..TextStyle::DEFAULT
                };
                draw_string_multi_line(r, &text, style);
            }

            _ => {}
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let mut widest = |text: &[u8]| size.size = maxdim(size.size, bounding_box(text));
        match widget {
            WID_NJS_PROGRESS_BAR => {
                // Account for the statuses
                for i in 0..NetworkJoinStatus::NETWORK_JOIN_STATUS_END.to_underlying() {
                    widest(&status_text(i));
                }
                // For the number of waiting (other) players
                let clients = get_param_max_value(MAX_CLIENTS.into(), 0, FontSize::FS_NORMAL);
                widest(&get_string(
                    STR_NETWORK_CONNECTING_WAITING,
                    [Integer(clients)],
                ));
                // We need some spacing for the 'border'. The original exchanges the two directions.
                let frametext = widget_dimensions().frametext;
                size.size.height = size.size.height.wrapping_add(frametext.horizontal());
                size.size.width = size.size.width.wrapping_add(frametext.vertical());
            }

            WID_NJS_PROGRESS_TEXT => {
                // Account for downloading ~ 10 MiB. The original measures this text twice, and not
                // the one with the size of the map.
                let max_digits = get_param_max_digits(8, FontSize::FS_NORMAL);
                for _ in 0..2 {
                    widest(&get_string(
                        STR_NETWORK_CONNECTING_DOWNLOADING_1,
                        [Integer(max_digits), Integer(max_digits)],
                    ));
                }
            }

            _ => {}
        }
    }

    /// The Disconnect button. Loading the title game frees all windows, this one with its data too,
    /// and the list has to open after that. So nothing here uses the window once it has switched, and
    /// no caller up to the handler's table does, as in the original (`WindowRef` is an address).
    fn on_click(&self, _w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if widget == WID_NJS_CANCELOK {
            network_disconnect();
            switch_to_mode(SwitchMode::SM_MENU);
            server_list::show_network_game_window();
        }
    }

    fn on_query_text_finished(&self, _w: WindowRef, str: Option<&[u8]>) {
        match str {
            Some(str) if !str.is_empty() && self.request.get() => send_auth_response(str),
            _ => network_disconnect(),
        }
    }
}

/// `STR_NETWORK_CONNECTING_1 + status`.
fn status_text(status: u8) -> Vec<u8> {
    get_string(string_after(STR_NETWORK_CONNECTING_1, status), [])
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_NETWORK_JOIN_STATUS_WINDOW_WIDGETS: &[NWidgetPart] = &[
    nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_NETWORK_CONNECTING_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_NJS_PROGRESS_BAR), set_fill(1, 0),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_NJS_PROGRESS_TEXT), set_fill(1, 0), set_minimal_size(350, 0),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NJS_CANCELOK), set_minimal_size(101, 12), set_string_tip(STR_NETWORK_CONNECTION_DISCONNECT, STR_NULL), set_fill(1, 0),
        end_container(),
    end_container(),
];

/// `_network_join_status_window_desc`.
pub(crate) static NETWORK_JOIN_STATUS_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_NETWORK_STATUS_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Modal),
    NESTED_NETWORK_JOIN_STATUS_WINDOW_WIDGETS,
);

/// `ShowJoinStatusWindow` (`network_gui.h`): show the progress of joining a server.
pub(crate) fn show_join_status_window() {
    let number = WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN.into();
    close_window_by_id(WindowClass::WC_NETWORK_STATUS_WINDOW, number, true, 0);
    new_window(
        &NETWORK_JOIN_STATUS_WINDOW_DESC,
        |_| NetworkJoinStatusWindow::default(),
        |_, w| {
            w.set_parent(find_window_by_id(
                WindowClass::WC_NETWORK_WINDOW,
                WindowNumberEnum::WN_NETWORK_WINDOW_GAME.into(),
            ));
            w.init_nested(number);
        },
    );
}

/// `ShowNetworkNeedPassword` (`network_gui.h`): ask for the password of the server, over the window
/// of the join.
#[expect(
    clippy::cast_possible_truncation,
    reason = "NETWORK_PASSWORD_LENGTH is a uint"
)]
pub(crate) fn show_network_need_password() {
    let number = WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN.into();
    let Some(w) = find_window_by_id(WindowClass::WC_NETWORK_STATUS_WINDOW, number) else {
        return;
    };
    if w.with_state(|this: &NetworkJoinStatusWindow| this.request.set(true))
        .is_none()
    {
        return;
    }

    show_query_string(
        b"",
        STR_NETWORK_NEED_GAME_PASSWORD_CAPTION,
        NETWORK_PASSWORD_LENGTH as u32,
        w,
        CharSetFilter::CS_ALPHANUMERAL,
        QueryStringFlags::EMPTY,
    );
}

/// `NetworkAskRelayWindow`: window used for asking the user if he is okay using a relay server.
struct NetworkAskRelayWindow {
    /// The game server we want to connect to.
    server_connection_string: Vec<u8>,
    /// The relay server we want to connect to.
    relay_connection_string: Vec<u8>,
    /// The token for this connection.
    token: Vec<u8>,
}

impl NetworkAskRelayWindow {
    /// The question.
    fn text(&self) -> Vec<u8> {
        get_string(
            STR_NETWORK_ASK_RELAY_TEXT,
            [
                String(&self.server_connection_string),
                String(&self.relay_connection_string),
            ],
        )
    }
}

/// The data of `Close` for one of [`NetworkRelayWindowCloseData`].
fn close_data(data: NetworkRelayWindowCloseData) -> i32 {
    data.to_underlying().into()
}

impl WindowHandler for NetworkAskRelayWindow {
    fn close(&self, w: WindowRef, data: i32) {
        if data == close_data(NetworkRelayWindowCloseData::NRWCD_UNHANDLED) {
            connect_failure(&self.token, 0);
        }
        w.base_close();
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_NAR_TEXT {
            size.size = bounding_box(&self.text());
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget == WID_NAR_TEXT {
            let style = TextStyle {
                align: StringAlignment::SA_CENTER,
                ..TextStyle::DEFAULT
            };
            draw_string_multi_line(r, &self.text(), style);
        }
    }

    fn find_window_placement_and_resize(
        &self,
        w: WindowRef,
        _def_width: i32,
        _def_height: i32,
        _allow_resize: bool,
    ) {
        // Position query window over the calling window, ensuring it's within screen bounds.
        let parent = w
            .parent()
            .expect("the question has the main window as its parent");
        let (screen_width, screen_height) = screen_size();
        let left = parent.left() + (parent.width() / 2) - (w.width() / 2);
        w.set_left(clamp(left, 0, screen_width - w.width()));
        let top = parent.top() + (parent.height() / 2) - (w.height() / 2);
        w.set_top(clamp(top, 0, screen_height - w.height()));
        w.set_dirty();
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_NAR_NO => connect_failure(&self.token, 0),

            WID_NAR_YES_ONCE => start_turn_connection(&self.token),

            WID_NAR_YES_ALWAYS => {
                settings_client()
                    .network
                    .use_relay_service
                    .set(UseRelayService::URS_ALLOW.to_underlying());
                start_turn_connection(&self.token);
            }

            _ => return,
        }
        w.close(close_data(NetworkRelayWindowCloseData::NRWCD_HANDLED));
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_NETWORK_ASK_RELAY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_RED),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_RED, WID_NAR_CAPTION), set_string_tip(STR_NETWORK_ASK_RELAY_CAPTION, STR_NULL),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_RED),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NAR_TEXT), set_alignment(StringAlignment::SA_HOR_CENTER), set_fill(1, 1),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NAR_NO), set_minimal_size(71, 12), set_fill(1, 1), set_string_tip(STR_NETWORK_ASK_RELAY_NO, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NAR_YES_ONCE), set_minimal_size(71, 12), set_fill(1, 1), set_string_tip(STR_NETWORK_ASK_RELAY_YES_ONCE, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NAR_YES_ALWAYS), set_minimal_size(71, 12), set_fill(1, 1), set_string_tip(STR_NETWORK_ASK_RELAY_YES_ALWAYS, STR_NULL),
            end_container(),
        end_container(),
    end_container(),
];

/// `_network_ask_relay_desc`.
pub(crate) static NETWORK_ASK_RELAY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_NETWORK_ASK_RELAY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Modal),
    NESTED_NETWORK_ASK_RELAY_WIDGETS,
);

/// `ShowNetworkAskRelay` (`network_gui.h`): show a modal confirmation window with "no" / "yes, once"
/// / "yes, always" buttons.
pub(crate) fn show_network_ask_relay(
    server_connection_string: Vec<u8>,
    relay_connection_string: Vec<u8>,
    token: Vec<u8>,
) {
    close_window_by_class(
        WindowClass::WC_NETWORK_ASK_RELAY,
        close_data(NetworkRelayWindowCloseData::NRWCD_HANDLED),
    );

    let parent = get_main_window();
    new_window(
        &NETWORK_ASK_RELAY_DESC,
        |_| NetworkAskRelayWindow {
            server_connection_string,
            relay_connection_string,
            token,
        },
        |_, w| {
            w.set_parent(Some(parent));
            w.init_nested(WindowNumber::from_base(0));
        },
    );
}

/// `NetworkAskSurveyWindow`: window used for asking if the user wants to participate in the
/// automated survey.
#[derive(Debug)]
struct NetworkAskSurveyWindow;

impl WindowHandler for NetworkAskSurveyWindow {
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_NAS_TEXT {
            size.size =
                get_string_id_bounding_box(STR_NETWORK_ASK_SURVEY_TEXT, FontSize::FS_NORMAL);
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget == WID_NAS_TEXT {
            let style = TextStyle {
                colour: TextColour::TC_BLACK,
                align: StringAlignment::SA_CENTER,
                ..TextStyle::DEFAULT
            };
            draw_string_multi_line(r, &get_string(STR_NETWORK_ASK_SURVEY_TEXT, []), style);
        }
    }

    fn find_window_placement_and_resize(
        &self,
        w: WindowRef,
        _def_width: i32,
        _def_height: i32,
        _allow_resize: bool,
    ) {
        // Position query window over the calling window, ensuring it's within screen bounds.
        let parent = w
            .parent()
            .expect("the survey question has the main window as its parent");
        let (screen_width, screen_height) = screen_size();
        let left = parent.left() + (parent.width() / 2) - (w.width() / 2);
        w.set_left(clamp(left, 0, screen_width - w.width()));
        let top = parent.top() + (parent.height() / 2) - (w.height() / 2);
        w.set_top(clamp(top, 0, screen_height - w.height()));
        w.set_dirty();
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_NAS_PREVIEW => show_survey_result_textfile_window(w),

            WID_NAS_LINK => open_browser(NETWORK_SURVEY_DETAILS_LINK),

            WID_NAS_NO => {
                settings_client()
                    .network
                    .participate_survey
                    .set(ParticipateSurvey::PS_NO);
                w.close(0);
            }

            WID_NAS_YES => {
                settings_client()
                    .network
                    .participate_survey
                    .set(ParticipateSurvey::PS_YES);
                w.close(0);
            }

            _ => {}
        }
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_NETWORK_ASK_SURVEY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_NAS_CAPTION), set_string_tip(STR_NETWORK_ASK_SURVEY_CAPTION, STR_NULL),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NAS_TEXT), set_alignment(StringAlignment::SA_HOR_CENTER), set_fill(1, 1),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NAS_PREVIEW), set_minimal_size(71, 12), set_fill(1, 1), set_string_tip(STR_NETWORK_ASK_SURVEY_PREVIEW, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NAS_LINK), set_minimal_size(71, 12), set_fill(1, 1), set_string_tip(STR_NETWORK_ASK_SURVEY_LINK, STR_NULL),
            end_container(),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_NAS_NO), set_minimal_size(71, 12), set_fill(1, 1), set_string_tip(STR_NETWORK_ASK_SURVEY_NO, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_NAS_YES), set_minimal_size(71, 12), set_fill(1, 1), set_string_tip(STR_NETWORK_ASK_SURVEY_YES, STR_NULL),
            end_container(),
        end_container(),
    end_container(),
];

/// `_network_ask_survey_desc`.
pub(crate) static NETWORK_ASK_SURVEY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_NETWORK_ASK_SURVEY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Modal),
    NESTED_NETWORK_ASK_SURVEY_WIDGETS,
);

/// `ShowNetworkAskSurvey` (`network_gui.h`): show a modal confirmation window with "no" /
/// "preview" / "yes" buttons.
pub(crate) fn show_network_ask_survey() {
    close_window_by_class(WindowClass::WC_NETWORK_ASK_SURVEY, 0);

    let parent = get_main_window();
    new_window(
        &NETWORK_ASK_SURVEY_DESC,
        |_| NetworkAskSurveyWindow,
        |_, w| {
            w.set_parent(Some(parent));
            w.init_nested(WindowNumber::from_base(0));
        },
    );
}

/// `SurveyResultTextfileWindow`: window for displaying the textfile of a survey result.
#[derive(Debug)]
struct SurveyResultTextfile;

impl TextfileSource for SurveyResultTextfile {}

/// `ShowSurveyResultTextfileWindow`: show what the survey would send. The window is opened before
/// creating the payload so the UTC timestamp is captured after opening.
pub(crate) fn show_survey_result_textfile_window(parent: WindowRef) {
    let file_type = TextfileType::TFT_SURVEY_RESULT;
    close_textfile_of(parent, file_type);
    let w = TextfileWindow::open(Some(parent), file_type, SurveyResultTextfile, |_, _| {});
    let result = create_payload_preview();
    w.with_state(|this: &TextfileWindow<SurveyResultTextfile>| this.load_text(w, &result))
        .expect("the window of a survey");
    w.invalidate_data(0, true);
}
