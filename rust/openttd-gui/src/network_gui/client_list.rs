/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Client list window (`network/network_gui.cpp`): server/player details, company and client
//! roster, dynamic action buttons, and admin confirmation queries.
//!
//! Contract: [`ADMIN_CLIENT_ID`] and [`ADMIN_COMPANY_ID`] follow `GameState`'s contract: every
//! load and store runs under the game-state mutex and leaves no reference.

use super::{bounding_box, build_visibility_drop_down_list, setting_text, string_after};
use crate::dropdown::{DropDownButton, show_drop_down_list, show_drop_down_list_at};
use crate::misc_gui::{gui_show_tooltips, show_query, show_query_string};
use crate::network_chat_gui::show_network_chat_query_window;
use crate::rail_gui::pip;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::{
    CompanyAllowListCtrlAction, CompanyCtrlAction, CompanyID, CompanyRemoveReason,
};
use openttd_kernels::gfx_type::{Colours, Fill, FontSize, SpriteID, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, ClientInfoRef, CmdCompanyAllowListCtrl, CmdCompanyCtrl, ColourShade,
    CommandCallback, CompanyBackup, CompanyRef, ConnectionType, DropDownList, DropDownOption,
    DropDownOptions, FrameFlags, GameState, NETWORK_CLIENT_NAME_LENGTH, NETWORK_NAME_LENGTH,
    NWidgetPart, PAL_NONE, PALETTE_TO_GREY, Point, PostedCommand, QueryCallback, QueryCallbackProc,
    QueryStringFlag, QueryStringFlags, Rect, RectPadding, RustWindowDesc, SPR_ADMIN, SPR_CHAT,
    SPR_COMPANY_ICON, SPR_JOIN, SPR_PLAYER_HOST, SPR_PLAYER_SELF, SPR_RENAME, SZSP_HORIZONTAL,
    TextStyle, TooltipCloseCondition, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowCell, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition,
    WindowRef, allocate_window_desc_front, company_num_items, draw_frame_rect,
    draw_sprite_ignore_padding, draw_string_in, get_colour_gradient, get_company_palette,
    get_encoded_string, get_height, get_scaled_sprite_size, get_string, gfx_fill_rect, grey_scale,
    is_valid_company, make_drop_down_list_string_item, mark_whole_screen_dirty, maxdim,
    network_client_request_move, network_company_has_clients, network_max_companies_allowed,
    network_max_companies_reached, network_server, network_server_connection_type,
    network_server_do_move, network_server_invite_code, network_server_kick_client,
    network_server_kick_or_ban_client_ip, network_server_name, network_update_server_game_type,
    new_window, own_client_id, scale_gui_trad, set_string_setting, settings_client,
    widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::network_type::{ClientID, ClientPoolID, DestType, ServerGameType};
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::strings_type::{EncodedString, StringID};
use openttd_kernels::table::strings::{
    STR_COMPANY_NAME, STR_JUST_RAW_STRING, STR_NETWORK_CLIENT_LIST_ADMIN_CLIENT_BAN,
    STR_NETWORK_CLIENT_LIST_ADMIN_CLIENT_KICK, STR_NETWORK_CLIENT_LIST_ADMIN_CLIENT_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_ADMIN_COMPANY_RESET, STR_NETWORK_CLIENT_LIST_ADMIN_COMPANY_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_ASK_CAPTION, STR_NETWORK_CLIENT_LIST_ASK_CLIENT_BAN,
    STR_NETWORK_CLIENT_LIST_ASK_CLIENT_KICK, STR_NETWORK_CLIENT_LIST_ASK_COMPANY_RESET,
    STR_NETWORK_CLIENT_LIST_CAPTION, STR_NETWORK_CLIENT_LIST_CHAT_CLIENT_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_CHAT_COMPANY_TOOLTIP, STR_NETWORK_CLIENT_LIST_CHAT_SPECTATOR_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_CLIENT_COMPANY_COUNT,
    STR_NETWORK_CLIENT_LIST_CLIENT_COMPANY_COUNT_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_COMPANY_AUTHORIZE_TOOLTIP, STR_NETWORK_CLIENT_LIST_JOIN_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_NEW_COMPANY, STR_NETWORK_CLIENT_LIST_NEW_COMPANY_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_PLAYER, STR_NETWORK_CLIENT_LIST_PLAYER_ICON_HOST_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_PLAYER_ICON_SELF_TOOLTIP, STR_NETWORK_CLIENT_LIST_PLAYER_NAME,
    STR_NETWORK_CLIENT_LIST_PLAYER_NAME_EDIT_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_PLAYER_NAME_QUERY_CAPTION, STR_NETWORK_CLIENT_LIST_PLAYER_NAME_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_SERVER, STR_NETWORK_CLIENT_LIST_SERVER_CONNECTION_TYPE,
    STR_NETWORK_CLIENT_LIST_SERVER_CONNECTION_TYPE_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_SERVER_CONNECTION_TYPE_UNKNOWN,
    STR_NETWORK_CLIENT_LIST_SERVER_INVITE_CODE, STR_NETWORK_CLIENT_LIST_SERVER_INVITE_CODE_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_SERVER_NAME, STR_NETWORK_CLIENT_LIST_SERVER_NAME_EDIT_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_SERVER_NAME_QUERY_CAPTION, STR_NETWORK_CLIENT_LIST_SERVER_NAME_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_SERVER_VISIBILITY, STR_NETWORK_CLIENT_LIST_SERVER_VISIBILITY_TOOLTIP,
    STR_NETWORK_CLIENT_LIST_SPECTATORS, STR_NETWORK_SERVER_VISIBILITY_INVITE_ONLY,
    STR_NETWORK_SERVER_VISIBILITY_LOCAL, STR_NETWORK_SERVER_VISIBILITY_PUBLIC, STR_NULL,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_alignment, set_aspect, set_fill,
    set_matrix_data_tip, set_minimal_size, set_padding_all, set_padding_rect, set_pip, set_resize,
    set_scrollbar, set_sprite_tip, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_CL_CLIENT_COMPANY_COUNT, WID_CL_CLIENT_NAME, WID_CL_CLIENT_NAME_EDIT, WID_CL_MATRIX,
    WID_CL_SCROLLBAR, WID_CL_SERVER_CONNECTION_TYPE, WID_CL_SERVER_INVITE_CODE, WID_CL_SERVER_NAME,
    WID_CL_SERVER_NAME_EDIT, WID_CL_SERVER_SELECTOR, WID_CL_SERVER_VISIBILITY,
};
use std::cell::Cell;

/// `_admin_client_id`: for what client a confirmation window is open.
static ADMIN_CLIENT_ID: GameState<ClientID> = GameState::new(ClientID::INVALID_CLIENT_ID);
/// `_admin_company_id`: for what company a confirmation window is open.
static ADMIN_COMPANY_ID: GameState<CompanyID> = GameState::new(CompanyID::Invalid);

/// `_admin_client_id`.
#[expect(unsafe_code, reason = "one load of the module's static")]
fn admin_client_id() -> ClientID {
    // SAFETY: The module's contract.
    unsafe { ADMIN_CLIENT_ID.get().read() }
}

/// `_admin_client_id = id`.
#[expect(unsafe_code, reason = "one store of the module's static")]
fn set_admin_client_id(id: ClientID) {
    // SAFETY: The module's contract.
    unsafe { ADMIN_CLIENT_ID.get().write(id) };
}

/// `_admin_company_id`.
#[expect(unsafe_code, reason = "one load of the module's static")]
fn admin_company_id() -> CompanyID {
    // SAFETY: The module's contract.
    unsafe { ADMIN_COMPANY_ID.get().read() }
}

/// `_admin_company_id = id`.
#[expect(unsafe_code, reason = "one store of the module's static")]
fn set_admin_company_id(id: CompanyID) {
    // SAFETY: The module's contract.
    unsafe { ADMIN_COMPANY_ID.get().write(id) };
}

/// The possible entries in a `DropDown` for an admin (`DropDownAdmin`).
/// Client and companies are mixed; they just have to be unique.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct DropDownAdmin(u8);

impl DropDownAdmin {
    const DD_CLIENT_ADMIN_KICK: Self = Self(0);
    const DD_CLIENT_ADMIN_BAN: Self = Self(1);
    const DD_COMPANY_ADMIN_RESET: Self = Self(2);

    const fn to_underlying(self) -> u8 {
        self.0
    }
}

/// `AdminClientKickCallback`: callback function for admin command to kick client.
static ADMIN_CLIENT_KICK_CALLBACK: QueryCallback = QueryCallback(|_, confirmed| {
    let client_id = admin_client_id();
    if confirmed && ClientInfoRef::get_by_client_id(client_id).is_some() {
        network_server_kick_client(client_id, b"");
    }
});

/// `AdminClientBanCallback`: callback function for admin command to ban client.
static ADMIN_CLIENT_BAN_CALLBACK: QueryCallback = QueryCallback(|_, confirmed| {
    let client_id = admin_client_id();
    if confirmed && ClientInfoRef::get_by_client_id(client_id).is_some() {
        let _ = network_server_kick_or_ban_client_ip(client_id, true, b"");
    }
});

/// `AdminCompanyResetCallback`: callback function for admin command to reset company.
static ADMIN_COMPANY_RESET_CALLBACK: QueryCallback = QueryCallback(|_, confirmed| {
    if confirmed {
        let company_id = admin_company_id();
        if network_company_has_clients(company_id) {
            return;
        }
        CmdCompanyCtrl {
            cca: CompanyCtrlAction::CCA_DELETE,
            company_id,
            reason: CompanyRemoveReason::CRR_MANUAL,
            client_id: ClientID::INVALID_CLIENT_ID,
        }
        .post(STR_NULL, CommandCallback::NONE);
    }
});

/// What clicking a dynamic button in the client list does, carrying its target ID.
#[derive(Clone, Copy)]
enum ButtonAction {
    CompanyChat(CompanyID),
    CompanyJoin(CompanyID),
    CompanyNew,
    ClientAdmin(ClientID),
    CompanyAdmin(CompanyID),
    ClientChat(ClientID),
    ClientAuthorize(ClientID),
}

/// `ButtonCommon` / `Button<T>`: button shown for either a company or client in the client-list.
struct ListButton {
    /// The sprite to use on the button.
    sprite: SpriteID,
    /// The tooltip of the button.
    tooltip: StringID,
    /// The colour of the button.
    colour: Colours,
    /// Is the button disabled?
    disabled: bool,
    /// Calculated height of the button.
    height: u32,
    /// Calculated width of the button.
    width: u32,
    /// Action and ID this button belongs to.
    action: ButtonAction,
}

impl ListButton {
    fn new(
        sprite: SpriteID,
        tooltip: StringID,
        colour: Colours,
        disabled: bool,
        action: ButtonAction,
    ) -> Self {
        let d = get_scaled_sprite_size(sprite);
        let framerect = widget_dimensions().framerect;
        Self {
            sprite,
            tooltip,
            colour,
            disabled,
            height: d.height.wrapping_add(framerect.vertical()),
            width: d.width.wrapping_add(framerect.horizontal()),
            action,
        }
    }
}

/// Whether a [`ButtonLine`] represents a company header or a client entry.
#[derive(Clone, Copy)]
enum ButtonLineKind {
    Company(CompanyID),
    Client(ClientPoolID),
}

/// `ButtonLine` (`CompanyButtonLine` and `ClientButtonLine`): a line in the client list.
struct ButtonLine {
    kind: ButtonLineKind,
    /// Buttons for this line.
    buttons: Vec<ListButton>,
}

impl ButtonLine {
    const fn new(kind: ButtonLineKind) -> Self {
        Self {
            kind,
            buttons: Vec::new(),
        }
    }

    fn add_button(
        &mut self,
        sprite: SpriteID,
        tooltip: StringID,
        colour: Colours,
        disabled: bool,
        action: ButtonAction,
    ) -> usize {
        let index = self.buttons.len();
        self.buttons
            .push(ListButton::new(sprite, tooltip, colour, disabled, action));
        index
    }

    /// `ButtonLine::GetButton`: get the button at a given point on the line.
    fn get_button(&self, mut r: Rect, pt: Point) -> Option<&ListButton> {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let hsep = widget_dimensions().hsep_normal;
        for button in &self.buttons {
            let width = button.width.cast_signed();
            if r.with_width(width, !rtl).contains(pt) {
                return Some(button);
            }
            r = r.indent(width.wrapping_add(hsep), !rtl);
        }
        None
    }

    /// `ButtonLine::GetTooltip`: get tooltip for a given point on the line.
    fn get_tooltip(&self, r: Rect, pt: Point) -> Option<EncodedString> {
        if let ButtonLineKind::Client(client_pool_id) = self.kind {
            let rtl = current_text_dir() == TextDirection::TD_RTL;
            let d = get_scaled_sprite_size(SPR_PLAYER_SELF);

            if r.with_width(d.width.cast_signed(), rtl).contains(pt)
                && let Some(ci) = ClientInfoRef::get_if_valid(client_pool_id)
            {
                if ci.client_id() == own_client_id() {
                    return Some(get_encoded_string(
                        STR_NETWORK_CLIENT_LIST_PLAYER_ICON_SELF_TOOLTIP,
                        &[],
                    ));
                } else if ci.client_id() == ClientID::CLIENT_ID_SERVER {
                    return Some(get_encoded_string(
                        STR_NETWORK_CLIENT_LIST_PLAYER_ICON_HOST_TOOLTIP,
                        &[],
                    ));
                }
            }
        }

        self.get_button(r, pt)
            .map(|button| get_encoded_string(button.tooltip, &[]))
    }

    /// `ButtonLine::DrawButtons`: draw the buttons for this line, returning the remaining space.
    fn draw_buttons(&self, mut r: Rect) -> Rect {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let dims = widget_dimensions();
        let hsep = dims.hsep_normal;
        for button in &self.buttons {
            let width = button.width.cast_signed();
            let height = button.height.cast_signed();
            let br = r.centre_to_height(height).with_width(width, !rtl);
            draw_frame_rect(br, button.colour, FrameFlags::EMPTY);
            draw_sprite_ignore_padding(button.sprite, PAL_NONE, br, StringAlignment::SA_CENTER);
            if button.disabled {
                gfx_fill_rect(
                    br.shrink(dims.bevel),
                    Fill::Checker(get_colour_gradient(
                        button.colour,
                        ColourShade::SHADE_DARKER,
                    )),
                );
            }
            r = r.indent(width.wrapping_add(hsep), !rtl);
        }
        r
    }

    /// `ButtonLine::Draw`: draw the button line within `r`.
    fn draw(&self, r: Rect) {
        match self.kind {
            ButtonLineKind::Company(company_id) => self.draw_company(r, company_id),
            ButtonLineKind::Client(client_pool_id) => self.draw_client(r, client_pool_id),
        }
    }

    /// `CompanyButtonLine::Draw`.
    fn draw_company(&self, r: Rect, company_id: CompanyID) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let r = self.draw_buttons(r);

        let d = get_scaled_sprite_size(SPR_COMPANY_ICON);
        let pal = if is_valid_company(company_id) {
            get_company_palette(company_id)
        } else {
            PALETTE_TO_GREY
        };
        draw_sprite_ignore_padding(
            SPR_COMPANY_ICON,
            pal,
            r.with_width(d.width.cast_signed(), rtl),
            StringAlignment::SA_CENTER,
        );

        let hsep = widget_dimensions().hsep_normal;
        let tr = r
            .centre_to_height(get_height(FontSize::FS_NORMAL))
            .indent(d.width.cast_signed().wrapping_add(hsep), rtl);
        let (text, colour) = if company_id == CompanyID::COMPANY_SPECTATOR {
            (
                get_string(STR_NETWORK_CLIENT_LIST_SPECTATORS, []),
                TextColour::TC_SILVER,
            )
        } else if company_id == CompanyID::COMPANY_NEW_COMPANY {
            (
                get_string(STR_NETWORK_CLIENT_LIST_NEW_COMPANY, []),
                TextColour::TC_WHITE,
            )
        } else {
            let cid = Integer(company_id.base().into());
            (
                get_string(STR_COMPANY_NAME, [cid, cid]),
                TextColour::TC_SILVER,
            )
        };
        draw_string_in(
            tr,
            &text,
            TextStyle {
                colour,
                ..TextStyle::DEFAULT
            },
        );
    }

    /// `ClientButtonLine::Draw`.
    fn draw_client(&self, r: Rect, client_pool_id: ClientPoolID) {
        let Some(ci) = ClientInfoRef::get_if_valid(client_pool_id) else {
            return;
        };

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let r = self.draw_buttons(r);

        let mut tr = r.centre_to_height(get_height(FontSize::FS_NORMAL));

        let player_icon = if ci.client_id() == own_client_id() {
            SPR_PLAYER_SELF
        } else if ci.client_id() == ClientID::CLIENT_ID_SERVER {
            SPR_PLAYER_HOST
        } else {
            0
        };

        if player_icon != 0 {
            let d = get_scaled_sprite_size(player_icon);
            draw_sprite_ignore_padding(
                player_icon,
                PALETTE_TO_GREY,
                r.with_width(d.width.cast_signed(), rtl),
                StringAlignment::SA_CENTER,
            );
            let hsep = widget_dimensions().hsep_normal;
            tr = tr.indent(d.width.cast_signed().wrapping_add(hsep), rtl);
        }

        draw_string_in(
            tr,
            &ci.format_name(STR_JUST_RAW_STRING),
            TextStyle {
                colour: TextColour::TC_BLACK,
                ..TextStyle::DEFAULT
            },
        );
    }
}

/// `_nested_client_list_widgets`.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_CLIENT_LIST_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_NETWORK_CLIENT_LIST_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0), set_padding_all(4),
            nwidget(WidgetType::WWT_FRAME, Colours::COLOUR_GREY), set_string_tip(STR_NETWORK_CLIENT_LIST_SERVER, STR_NULL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_NETWORK_CLIENT_LIST_SERVER_NAME, STR_NULL),
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CL_SERVER_NAME), set_fill(1, 0), set_resize(1, 0), set_tool_tip(STR_NETWORK_CLIENT_LIST_SERVER_NAME_TOOLTIP), set_alignment(StringAlignment::SA_VERT_CENTER.with(StringAlignment::SA_RIGHT)),
                    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_CL_SERVER_NAME_EDIT), set_aspect(WidgetDimensions::ASPECT_RENAME, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_RENAME, STR_NETWORK_CLIENT_LIST_SERVER_NAME_EDIT_TOOLTIP),
                end_container(),
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_CL_SERVER_SELECTOR),
                    ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_NETWORK_CLIENT_LIST_SERVER_VISIBILITY, STR_NULL),
                            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_CL_SERVER_VISIBILITY), set_tool_tip(STR_NETWORK_CLIENT_LIST_SERVER_VISIBILITY_TOOLTIP),
                        end_container(),
                        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_NETWORK_CLIENT_LIST_SERVER_INVITE_CODE, STR_NULL),
                            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CL_SERVER_INVITE_CODE), set_fill(1, 0), set_resize(1, 0), set_tool_tip(STR_NETWORK_CLIENT_LIST_SERVER_INVITE_CODE_TOOLTIP), set_alignment(StringAlignment::SA_VERT_CENTER.with(StringAlignment::SA_RIGHT)),
                        end_container(),
                        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_NETWORK_CLIENT_LIST_SERVER_CONNECTION_TYPE, STR_NULL),
                            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CL_SERVER_CONNECTION_TYPE), set_fill(1, 0), set_resize(1, 0), set_tool_tip(STR_NETWORK_CLIENT_LIST_SERVER_CONNECTION_TYPE_TOOLTIP), set_alignment(StringAlignment::SA_VERT_CENTER.with(StringAlignment::SA_RIGHT)),
                        end_container(),
                    end_container(),
                end_container(),
            end_container(),
            nwidget(WidgetType::WWT_FRAME, Colours::COLOUR_GREY), set_string_tip(STR_NETWORK_CLIENT_LIST_PLAYER, STR_NULL),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_NETWORK_CLIENT_LIST_PLAYER_NAME, STR_NULL),
                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CL_CLIENT_NAME), set_fill(1, 0), set_resize(1, 0), set_tool_tip(STR_NETWORK_CLIENT_LIST_PLAYER_NAME_TOOLTIP), set_alignment(StringAlignment::SA_VERT_CENTER.with(StringAlignment::SA_RIGHT)),
                    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_CL_CLIENT_NAME_EDIT), set_aspect(WidgetDimensions::ASPECT_RENAME, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_RENAME, STR_NETWORK_CLIENT_LIST_PLAYER_NAME_EDIT_TOOLTIP),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_CL_MATRIX), set_minimal_size(180, 0), set_resize(1, 1), set_fill(1, 1), set_matrix_data_tip(1, 0, STR_NULL), set_scrollbar(WID_CL_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_CL_SCROLLBAR),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_CL_CLIENT_COMPANY_COUNT), set_fill(1, 0), set_resize(1, 0), set_padding_rect(WidgetDimensions::UNSCALED.framerect), set_alignment(StringAlignment::SA_CENTER), set_tool_tip(STR_NETWORK_CLIENT_LIST_CLIENT_COMPANY_COUNT_TOOLTIP),
        end_container(),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_client_list_desc`.
pub(crate) static CLIENT_LIST_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "list_clients",
    (220, 300),
    WindowClass::WC_CLIENT_LIST,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_CLIENT_LIST_WIDGETS,
);

/// `NetworkClientListWindow`: main handle for clientlist.
struct NetworkClientListWindow {
    /// During a query this tracks what widget caused the query.
    query_widget: Cell<WidgetID>,
    /// During admin dropdown, track which client this was for.
    dd_client_id: Cell<ClientID>,
    /// During admin dropdown, track which company this was for.
    dd_company_id: Cell<CompanyID>,
    /// Current lineheight of each entry in the matrix.
    line_height: Cell<u32>,
    /// Index of the current line we are hovering over, or -1 if none.
    hover_index: Cell<i32>,
    /// Per line which buttons are available.
    buttons: WindowCell<Vec<ButtonLine>>,
}

impl NetworkClientListWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &CLIENT_LIST_DESC,
            |_| Self {
                query_widget: Cell::new(0),
                dd_client_id: Cell::new(ClientID::INVALID_CLIENT_ID),
                dd_company_id: Cell::new(CompanyID::Invalid),
                line_height: Cell::new(0),
                hover_index: Cell::new(-1),
                buttons: WindowCell::new(Vec::new()),
            },
            |this, w| {
                w.create_nested_tree();
                this.on_invalidate_data(w, 0, true);
                w.finish_init_nested(window_number);
            },
        )
    }

    /// Show an admin dropdown anchored at `pt` over the matrix.
    fn show_admin_dropdown(w: WindowRef, pt: Point, list: DropDownList) {
        show_drop_down_list_at(
            w,
            list,
            -1,
            DropDownButton {
                widget: WID_CL_MATRIX,
                rect: Rect {
                    left: pt.x,
                    top: pt.y,
                    right: pt.x,
                    bottom: pt.y,
                },
                colour: Colours::COLOUR_GREY,
            },
            DropDownOptions::from_element(DropDownOption::InstantClose),
        );
    }

    /// Execute the action of a clicked button, after ending the borrow of `buttons`.
    fn click_button(&self, w: WindowRef, pt: Point, action: ButtonAction) {
        match action {
            ButtonAction::CompanyChat(company_id) => {
                show_network_chat_query_window(DestType::DESTTYPE_TEAM, company_id.base().into());
            }
            ButtonAction::CompanyJoin(company_id) => {
                if network_server() {
                    network_server_do_move(ClientID::CLIENT_ID_SERVER, company_id);
                    mark_whole_screen_dirty();
                } else {
                    network_client_request_move(company_id);
                }
            }
            ButtonAction::CompanyNew => {
                CmdCompanyCtrl {
                    cca: CompanyCtrlAction::CCA_NEW,
                    company_id: CompanyID::Invalid,
                    reason: CompanyRemoveReason::CRR_NONE,
                    client_id: own_client_id(),
                }
                .post(STR_NULL, CommandCallback::NONE);
            }
            ButtonAction::ClientAdmin(client_id) => {
                let mut list = DropDownList::new();
                list.push(make_drop_down_list_string_item(
                    get_string(STR_NETWORK_CLIENT_LIST_ADMIN_CLIENT_KICK, []),
                    DropDownAdmin::DD_CLIENT_ADMIN_KICK.to_underlying().into(),
                    false,
                    false,
                ));
                list.push(make_drop_down_list_string_item(
                    get_string(STR_NETWORK_CLIENT_LIST_ADMIN_CLIENT_BAN, []),
                    DropDownAdmin::DD_CLIENT_ADMIN_BAN.to_underlying().into(),
                    false,
                    false,
                ));
                self.dd_client_id.set(client_id);
                Self::show_admin_dropdown(w, pt, list);
            }
            ButtonAction::CompanyAdmin(company_id) => {
                let mut list = DropDownList::new();
                list.push(make_drop_down_list_string_item(
                    get_string(STR_NETWORK_CLIENT_LIST_ADMIN_COMPANY_RESET, []),
                    DropDownAdmin::DD_COMPANY_ADMIN_RESET.to_underlying().into(),
                    network_company_has_clients(company_id),
                    false,
                ));
                self.dd_company_id.set(company_id);
                Self::show_admin_dropdown(w, pt, list);
            }
            ButtonAction::ClientChat(client_id) => {
                show_network_chat_query_window(
                    DestType::DESTTYPE_CLIENT,
                    client_id.to_underlying().cast_signed(),
                );
            }
            ButtonAction::ClientAuthorize(client_id) => {
                let Some(own_ci) = ClientInfoRef::get_by_client_id(own_client_id()) else {
                    return;
                };
                let Some(ci) = ClientInfoRef::get_by_client_id(client_id) else {
                    return;
                };
                let public_key = ci.copy_public_key();
                let backup = CompanyBackup::with(own_ci.client_playas());
                CmdCompanyAllowListCtrl {
                    action: CompanyAllowListCtrlAction::CALCA_ADD,
                    public_key: public_key.as_slice(),
                }
                .post(STR_NULL, CommandCallback::NONE);
                backup.restore();
            }
        }
    }

    /// `RebuildListCompany`: part of [`rebuild_list`](Self::rebuild_list) to create the
    /// information for a single company.
    fn rebuild_list_company(
        buttons: &mut Vec<ButtonLine>,
        company_id: CompanyID,
        client_playas: CompanyID,
        can_join_company: bool,
    ) {
        let server = network_server();
        let own_id = own_client_id();

        let company_line_index = buttons.len();
        let mut company_line = ButtonLine::new(ButtonLineKind::Company(company_id));
        if server {
            company_line.add_button(
                SPR_ADMIN,
                STR_NETWORK_CLIENT_LIST_ADMIN_COMPANY_TOOLTIP,
                Colours::COLOUR_RED,
                company_id == CompanyID::COMPANY_SPECTATOR,
                ButtonAction::CompanyAdmin(company_id),
            );
        }
        let chat_button_index = company_line.add_button(
            SPR_CHAT,
            if company_id == CompanyID::COMPANY_SPECTATOR {
                STR_NETWORK_CLIENT_LIST_CHAT_SPECTATOR_TOOLTIP
            } else {
                STR_NETWORK_CLIENT_LIST_CHAT_COMPANY_TOOLTIP
            },
            Colours::COLOUR_ORANGE,
            false,
            ButtonAction::CompanyChat(company_id),
        );
        if can_join_company {
            let is_ai =
                company_id != CompanyID::COMPANY_SPECTATOR && CompanyRef::get(company_id).is_ai();
            company_line.add_button(
                SPR_JOIN,
                STR_NETWORK_CLIENT_LIST_JOIN_TOOLTIP,
                Colours::COLOUR_ORANGE,
                is_ai,
                ButtonAction::CompanyJoin(company_id),
            );
        }
        buttons.push(company_line);

        let mut has_players = false;
        for ci in ClientInfoRef::iterate() {
            if ci.client_playas() != company_id {
                continue;
            }
            has_players = true;

            let client_id = ci.client_id();
            let mut line = ButtonLine::new(ButtonLineKind::Client(ci.index()));
            if server {
                line.add_button(
                    SPR_ADMIN,
                    STR_NETWORK_CLIENT_LIST_ADMIN_CLIENT_TOOLTIP,
                    Colours::COLOUR_RED,
                    own_id == client_id,
                    ButtonAction::ClientAdmin(client_id),
                );
            }
            if own_id != client_id {
                line.add_button(
                    SPR_CHAT,
                    STR_NETWORK_CLIENT_LIST_CHAT_CLIENT_TOOLTIP,
                    Colours::COLOUR_ORANGE,
                    false,
                    ButtonAction::ClientChat(client_id),
                );
            }
            if own_id != client_id
                && client_playas != CompanyID::COMPANY_SPECTATOR
                && !ci.can_join_company(client_playas)
            {
                line.add_button(
                    SPR_JOIN,
                    STR_NETWORK_CLIENT_LIST_COMPANY_AUTHORIZE_TOOLTIP,
                    Colours::COLOUR_GREEN,
                    false,
                    ButtonAction::ClientAuthorize(client_id),
                );
            }
            buttons.push(line);
        }

        // Disable the chat button when there are no players in this company.
        buttons[company_line_index].buttons[chat_button_index].disabled = !has_players;
    }

    /// `RebuildList`: calculate the lines needed and what buttons go on which line.
    fn rebuild_list(&self, w: WindowRef) {
        let own_ci = ClientInfoRef::get_by_client_id(own_client_id());
        let client_playas =
            own_ci.map_or(CompanyID::COMPANY_SPECTATOR, ClientInfoRef::client_playas);
        let server = network_server();

        let count = self.buttons.with_mut(|buttons| {
            buttons.clear();

            // As spectator, show a line to create a new company.
            if client_playas == CompanyID::COMPANY_SPECTATOR && !network_max_companies_reached() {
                let mut line =
                    ButtonLine::new(ButtonLineKind::Company(CompanyID::COMPANY_NEW_COMPANY));
                line.add_button(
                    SPR_JOIN,
                    STR_NETWORK_CLIENT_LIST_NEW_COMPANY_TOOLTIP,
                    Colours::COLOUR_ORANGE,
                    false,
                    ButtonAction::CompanyNew,
                );
                buttons.push(line);
            }

            if client_playas != CompanyID::COMPANY_SPECTATOR {
                Self::rebuild_list_company(buttons, client_playas, client_playas, false);
            }

            // Companies
            for c in CompanyRef::iterate() {
                if c.index() == client_playas {
                    continue;
                }

                let can_join = own_ci.is_some_and(|ci| ci.allowed_in(c)) || server;
                Self::rebuild_list_company(buttons, c.index(), client_playas, can_join);
            }

            // Spectators
            Self::rebuild_list_company(
                buttons,
                CompanyID::COMPANY_SPECTATOR,
                client_playas,
                client_playas != CompanyID::COMPANY_SPECTATOR,
            );

            buttons.len()
        });

        w.scrollbar(WID_CL_SCROLLBAR).set_count(count);
    }
}

impl WindowHandler for NetworkClientListWindow {
    fn on_init(&self, w: WindowRef) {
        self.rebuild_list(w);
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, _gui_scope: bool) {
        self.rebuild_list(w);

        // Currently server information is not synced to clients, so we cannot show it on clients.
        let server = network_server();
        let _ = w.set_displayed_plane(
            WID_CL_SERVER_SELECTOR,
            if server { 0 } else { SZSP_HORIZONTAL },
        );
        w.set_widget_disabled_state(WID_CL_SERVER_NAME_EDIT, !server);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_CL_SERVER_NAME | WID_CL_CLIENT_NAME => {
                let str = if widget == WID_CL_SERVER_NAME {
                    let name = if network_server() {
                        setting_text(&settings_client().network.server_name)
                    } else {
                        network_server_name()
                    };
                    get_string(STR_JUST_RAW_STRING, [String(&name)])
                } else if let Some(own_ci) = ClientInfoRef::get_by_client_id(own_client_id()) {
                    own_ci.format_name(STR_JUST_RAW_STRING)
                } else {
                    let name = setting_text(&settings_client().network.client_name);
                    get_string(STR_JUST_RAW_STRING, [String(&name)])
                };
                size.size = bounding_box(&str);
                // By default, don't open the window too wide.
                size.size.width = size.size.width.min(scale_gui_trad(200).cast_unsigned());
            }

            WID_CL_SERVER_VISIBILITY => {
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

            WID_CL_MATRIX => {
                let height = [SPR_COMPANY_ICON, SPR_JOIN, SPR_ADMIN, SPR_CHAT]
                    .into_iter()
                    .map(|sprite| get_scaled_sprite_size(sprite).height)
                    .max()
                    .unwrap_or(0)
                    .wrapping_add(widget_dimensions().framerect.vertical());
                let line_height = height
                    .max(get_height(FontSize::FS_NORMAL).cast_unsigned())
                    .wrapping_add(size.padding.height);
                self.line_height.set(line_height);

                size.resize.width = 1;
                size.fill.height = line_height;
                size.resize.height = line_height;
                size.size.height = size.size.height.max(5_u32.wrapping_mul(line_height));
            }

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_CL_SCROLLBAR)
            .set_capacity_from_widget(w, WID_CL_MATRIX, 0);
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_CL_SERVER_NAME => {
                if network_server() {
                    setting_text(&settings_client().network.server_name)
                } else {
                    network_server_name()
                }
            }

            WID_CL_SERVER_VISIBILITY => get_string(
                string_after(
                    STR_NETWORK_SERVER_VISIBILITY_LOCAL,
                    settings_client()
                        .network
                        .server_game_type
                        .get()
                        .to_underlying(),
                ),
                [],
            ),

            WID_CL_SERVER_INVITE_CODE => {
                if network_server_connection_type() == ConnectionType::CONNECTION_TYPE_UNKNOWN {
                    Vec::new()
                } else {
                    network_server_invite_code()
                }
            }

            WID_CL_SERVER_CONNECTION_TYPE => get_string(
                string_after(
                    STR_NETWORK_CLIENT_LIST_SERVER_CONNECTION_TYPE_UNKNOWN,
                    network_server_connection_type().to_underlying(),
                ),
                [],
            ),

            WID_CL_CLIENT_NAME => ClientInfoRef::get_by_client_id(own_client_id()).map_or_else(
                || setting_text(&settings_client().network.client_name),
                ClientInfoRef::copy_name,
            ),

            WID_CL_CLIENT_COMPANY_COUNT => get_string(
                STR_NETWORK_CLIENT_LIST_CLIENT_COMPANY_COUNT,
                [
                    Integer(ClientInfoRef::get_num_items() as u64),
                    Integer(company_num_items() as u64),
                    Integer(u64::from(network_max_companies_allowed())),
                ],
            ),

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the lengths fit uint32_t, as in the original"
    )]
    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_CL_SERVER_NAME_EDIT => {
                if !network_server() {
                    return;
                }

                self.query_widget.set(WID_CL_SERVER_NAME_EDIT);
                show_query_string(
                    &setting_text(&settings_client().network.server_name),
                    STR_NETWORK_CLIENT_LIST_SERVER_NAME_QUERY_CAPTION,
                    NETWORK_NAME_LENGTH as u32,
                    w,
                    CharSetFilter::CS_ALPHANUMERAL,
                    QueryStringFlags::EMPTY.set(QueryStringFlag::LengthIsInChars),
                );
            }

            WID_CL_CLIENT_NAME_EDIT => {
                let name = ClientInfoRef::get_by_client_id(own_client_id()).map_or_else(
                    || setting_text(&settings_client().network.client_name),
                    ClientInfoRef::copy_name,
                );
                self.query_widget.set(WID_CL_CLIENT_NAME_EDIT);
                show_query_string(
                    &name,
                    STR_NETWORK_CLIENT_LIST_PLAYER_NAME_QUERY_CAPTION,
                    NETWORK_CLIENT_NAME_LENGTH as u32,
                    w,
                    CharSetFilter::CS_ALPHANUMERAL,
                    QueryStringFlags::EMPTY.set(QueryStringFlag::LengthIsInChars),
                );
            }

            WID_CL_SERVER_VISIBILITY => {
                if !network_server() {
                    return;
                }

                show_drop_down_list(
                    w,
                    build_visibility_drop_down_list(),
                    settings_client()
                        .network
                        .server_game_type
                        .get()
                        .to_underlying()
                        .into(),
                    WID_CL_SERVER_VISIBILITY,
                    0,
                    DropDownOptions::EMPTY,
                );
            }

            WID_CL_MATRIX => {
                let r = w
                    .widget(WID_CL_MATRIX)
                    .expect("WID_CL_MATRIX is in the tree")
                    .get_current_rect()
                    .shrink(widget_dimensions().framerect);
                let action = self.buttons.with(|buttons| {
                    let place = w.scrollbar(WID_CL_SCROLLBAR).scrolled_item(
                        buttons.len(),
                        pt.y,
                        w,
                        WID_CL_MATRIX,
                        0,
                        -1,
                    )?;
                    let button = buttons[place].get_button(r, pt)?;
                    (!button.disabled).then_some(button.action)
                });
                if let Some(action) = action {
                    self.click_button(w, pt, action);
                }
            }

            _ => {}
        }
    }

    fn on_tooltip(
        &self,
        w: WindowRef,
        pt: Point,
        widget: WidgetID,
        close_cond: TooltipCloseCondition,
    ) -> bool {
        if widget == WID_CL_MATRIX {
            let r = w
                .widget(WID_CL_MATRIX)
                .expect("WID_CL_MATRIX is in the tree")
                .get_current_rect()
                .shrink(widget_dimensions().framerect);
            let tooltip = self.buttons.with(|buttons| {
                let place = w.scrollbar(WID_CL_SCROLLBAR).scrolled_item(
                    buttons.len(),
                    pt.y,
                    w,
                    WID_CL_MATRIX,
                    0,
                    -1,
                )?;
                buttons[place].get_tooltip(r, pt)
            });
            if let Some(tooltip) = tooltip {
                gui_show_tooltips(Some(w), &tooltip, close_cond);
                return true;
            }
        }

        false
    }

    fn on_dropdown_close(
        &self,
        w: WindowRef,
        pt: Point,
        widget: WidgetID,
        index: i32,
        click_result: i32,
        instant_close: bool,
    ) {
        // If you close the dropdown outside the list, don't take any action.
        if widget == WID_CL_MATRIX {
            return;
        }

        w.base_on_dropdown_close(pt, widget, index, click_result, instant_close);
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the dropdown item index is a ServerGameType value"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        match widget {
            WID_CL_SERVER_VISIBILITY => {
                if network_server() {
                    settings_client()
                        .network
                        .server_game_type
                        .set(ServerGameType::from_underlying(index as u8));
                    network_update_server_game_type();
                }
            }

            WID_CL_MATRIX => {
                let query = match u8::try_from(index).map(DropDownAdmin) {
                    Ok(DropDownAdmin::DD_CLIENT_ADMIN_KICK) => {
                        let client_id = self.dd_client_id.get();
                        set_admin_client_id(client_id);
                        ClientInfoRef::get_by_client_id(client_id).map(|ci| {
                            (
                                &ADMIN_CLIENT_KICK_CALLBACK,
                                ci.encode_name(STR_NETWORK_CLIENT_LIST_ASK_CLIENT_KICK),
                            )
                        })
                    }

                    Ok(DropDownAdmin::DD_CLIENT_ADMIN_BAN) => {
                        let client_id = self.dd_client_id.get();
                        set_admin_client_id(client_id);
                        ClientInfoRef::get_by_client_id(client_id).map(|ci| {
                            (
                                &ADMIN_CLIENT_BAN_CALLBACK,
                                ci.encode_name(STR_NETWORK_CLIENT_LIST_ASK_CLIENT_BAN),
                            )
                        })
                    }

                    Ok(DropDownAdmin::DD_COMPANY_ADMIN_RESET) => {
                        let company_id = self.dd_company_id.get();
                        set_admin_company_id(company_id);
                        Some((
                            &ADMIN_COMPANY_RESET_CALLBACK,
                            get_encoded_string(
                                STR_NETWORK_CLIENT_LIST_ASK_COMPANY_RESET,
                                &[Integer(company_id.base().into())],
                            ),
                        ))
                    }

                    _ => not_reached(),
                };

                // Always ask confirmation for all admin actions.
                if let Some((callback, text)) = query {
                    show_query(
                        get_encoded_string(STR_NETWORK_CLIENT_LIST_ASK_CAPTION, &[]),
                        text,
                        Some(w),
                        Some(QueryCallbackProc::Rust(callback)),
                        false,
                    );
                }
            }

            _ => not_reached(),
        }

        w.set_dirty();
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else {
            return;
        };

        match self.query_widget.get() {
            WID_CL_SERVER_NAME_EDIT => {
                if !network_server() {
                    return;
                }

                set_string_setting(b"network.server_name", str);
                w.invalidate_data(0, true);
            }

            WID_CL_CLIENT_NAME_EDIT => {
                set_string_setting(b"network.client_name", str);
                w.invalidate_data(0, true);
            }

            _ => not_reached(),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget == WID_CL_MATRIX {
            let line_height = self.line_height.get().cast_signed();
            let dims = widget_dimensions();
            let mut ir = r
                .with_height(line_height, false)
                .shrink_across(dims.framerect, RectPadding::ZERO);

            let hover_index = self.hover_index.get();
            if hover_index >= 0 {
                let br = r
                    .with_height(line_height, false)
                    .translate(0, hover_index.wrapping_mul(line_height));
                gfx_fill_rect(br.shrink(dims.bevel), Fill::Opaque(grey_scale(9)));
            }

            self.buttons.with(|buttons| {
                let range = w.scrollbar(WID_CL_SCROLLBAR).visible_range(buttons.len());
                for line in &buttons[range] {
                    line.draw(ir);
                    ir = ir.translate(0, line_height);
                }
            });
        }
    }

    fn on_mouse_over(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        if widget == WID_CL_MATRIX {
            let index = w.get_row_from_widget(pt.y, widget, 0, -1);
            if index != self.hover_index.get() {
                self.hover_index.set(index);
                w.set_widget_dirty(WID_CL_MATRIX);
            }
        } else if self.hover_index.get() != -1 {
            self.hover_index.set(-1);
            w.set_widget_dirty(WID_CL_MATRIX);
        }
    }
}

/// `ShowClientList` (`network/network_gui.h`): open the list of clients and companies.
pub(crate) fn show_client_list() {
    let _ = allocate_window_desc_front(
        &CLIENT_LIST_DESC,
        WindowNumber::from_base(0),
        NetworkClientListWindow::open,
    );
}
