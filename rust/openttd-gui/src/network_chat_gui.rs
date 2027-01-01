/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for handling chat message input (`network/network_chat_gui.cpp`): [`NetworkChatWindow`],
//! tab completion of player and town names, and sending chat messages. The on-screen chat box
//! itself is in the core (`openttd-kernels/src/network_chat_gui.rs`).

use openttd_kernels::gfx_type::{Colours, StringAlignment, WindowKeyCodes};
use openttd_kernels::gui_api::{
    AutoCompletion, ClientInfoRef, EventState, NETWORK_CHAT_LENGTH, NWidgetPart, Point,
    QueryString, RustWindowDesc, Suggestions, Textbuf, TownRef, WidgetID, WidgetType, WindowCell,
    WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    close_window_by_class, find_window_by_id, get_string, invalidate_window_data,
    network_client_send_chat, network_server, network_server_send_chat, new_window,
    position_network_chat_window, screen_size, toolbar_width,
};
use openttd_kernels::network_type::{ClientID, DestType, NetworkAction};
use openttd_kernels::services_assert::native_assert;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::table::strings::{
    STR_NETWORK_CHAT_ALL_CAPTION, STR_NETWORK_CHAT_CLIENT_CAPTION,
    STR_NETWORK_CHAT_COMPANY_CAPTION, STR_NETWORK_CHAT_OSKTITLE, STR_NETWORK_CHAT_SEND, STR_NULL,
    STR_TOWN_NAME,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget_id, set_alignment, set_minimal_size, set_padding,
    set_resize, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_NC_BACKGROUND, WID_NC_CLOSE, WID_NC_DESTINATION, WID_NC_SENDBUTTON, WID_NC_TEXTBOX,
};

/// `SendChat`: send an actual chat message.
/// - `buf`: the message to send.
/// - `type`: the type of destination.
/// - `dest`: the actual destination index.
fn send_chat(buf: &[u8], r#type: DestType, dest: i32) {
    if buf.is_empty() {
        return;
    }
    let action = NetworkAction::from_underlying(
        NetworkAction::NETWORK_ACTION_CHAT
            .to_underlying()
            .wrapping_add(r#type.to_underlying()),
    );
    if network_server() {
        network_server_send_chat(
            action,
            r#type,
            dest,
            buf,
            ClientID::CLIENT_ID_SERVER,
            0,
            false,
        );
    } else {
        let _ = network_client_send_chat(action, r#type, dest, buf, 0);
    }
}

/// `NetworkChatAutoCompletion`: player names and towns for Tab completion in chat.
struct NetworkChatSuggestions;

impl Suggestions for NetworkChatSuggestions {
    fn get_suggestions(&self, _prefix: &[u8], query: &[u8]) -> Vec<Vec<u8>> {
        let mut suggestions = Vec::new();
        for ci in ClientInfoRef::iterate() {
            if let Some(name) = ci.name_starting_with(query) {
                suggestions.push(name);
            }
        }
        for t in TownRef::iterate_all() {
            // Get the town-name via the string-system
            let town_name = get_string(STR_TOWN_NAME, [Integer(t.index().base().into())]);
            if town_name.starts_with(query) {
                suggestions.push(town_name);
            }
        }
        suggestions
    }

    fn apply_suggestion(&self, textbuf: &mut Textbuf, prefix: &[u8], suggestion: &[u8]) {
        // Add ': ' if we are at the start of the line (pretty)
        if prefix.is_empty() {
            textbuf.assign(&[suggestion, b": "].concat());
        } else {
            textbuf.assign(&[prefix, suggestion, b" "].concat());
        }
    }
}

/// `NetworkChatWindow`: window to enter the chat message in.
struct NetworkChatWindow {
    /// The type of destination.
    dtype: DestType,
    /// The identifier of the destination.
    dest: i32,
    /// Message editbox.
    message_editbox: QueryString,
    /// Holds the state and logic of auto-completion of player names and towns on Tab press.
    chat_tab_completion: WindowCell<AutoCompletion>,
}

impl NetworkChatWindow {
    /// The constructor: create a chat input window.
    fn open(r#type: DestType, dest: i32) {
        new_window(
            &CHAT_WINDOW_DESC,
            |_| Self {
                dtype: r#type,
                dest,
                message_editbox: QueryString::new(NETWORK_CHAT_LENGTH, u16::MAX.into()),
                chat_tab_completion: WindowCell::new(AutoCompletion::default()),
            },
            |this, w| {
                w.set_query_string(WID_NC_TEXTBOX, |this: &Self| &this.message_editbox);
                this.message_editbox.set_cancel_button(WID_NC_CLOSE);
                this.message_editbox.set_ok_button(WID_NC_SENDBUTTON);

                w.create_nested_tree();
                w.finish_init_nested(WindowNumber::from(r#type));

                w.set_focused_widget(WID_NC_TEXTBOX);
                invalidate_window_data(
                    WindowClass::WC_NEWS_WINDOW,
                    WindowNumber::from_base(0),
                    w.height(),
                    false,
                );

                let _ = position_network_chat_window(Some(w));
            },
        );
    }

    /// `ChatTabCompletion`: see if we can auto-complete the current text of the user.
    fn chat_tab_completion(&self, w: WindowRef) {
        let updated = self.chat_tab_completion.with_mut(|completion| {
            self.message_editbox
                .with_text(|textbuf| completion.auto_complete(textbuf, &NetworkChatSuggestions))
        });
        if updated {
            w.set_dirty();
        }
    }
}

impl WindowHandler for NetworkChatWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        invalidate_window_data(
            WindowClass::WC_NEWS_WINDOW,
            WindowNumber::from_base(0),
            0,
            false,
        );
        w.base_close();
    }

    fn find_window_placement_and_resize(
        &self,
        w: WindowRef,
        _def_width: i32,
        def_height: i32,
        allow_resize: bool,
    ) {
        w.base_find_window_placement_and_resize(
            toolbar_width().cast_signed(),
            def_height,
            allow_resize,
        );
    }

    fn on_initial_position(
        &self,
        _w: WindowRef,
        _sm_width: i16,
        sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        let statusbar = find_window_by_id(WindowClass::WC_STATUS_BAR, WindowNumber::from_base(0))
            .expect("status bar exists when opening chat window");
        Point {
            x: 0,
            y: screen_size()
                .1
                .wrapping_sub(i32::from(sm_height))
                .wrapping_sub(statusbar.height()),
        }
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        const CHAT_CAPTIONS: [StringID; 3] = [
            STR_NETWORK_CHAT_ALL_CAPTION,
            STR_NETWORK_CHAT_COMPANY_CAPTION,
            STR_NETWORK_CHAT_CLIENT_CAPTION,
        ];
        if widget != WID_NC_DESTINATION {
            return WindowRef::base_get_widget_string(stringid);
        }

        let dtype = usize::from(self.dtype.to_underlying());
        native_assert!(dtype < CHAT_CAPTIONS.len());

        if self.dtype == DestType::DESTTYPE_CLIENT {
            let ci = ClientInfoRef::get_by_client_id(ClientID::from_underlying(
                self.dest.cast_unsigned(),
            ))
            .expect("client exists while chat window is open");
            let name = ci.copy_name();
            return get_string(STR_NETWORK_CHAT_CLIENT_CAPTION, [String(&name)]);
        }

        get_string(CHAT_CAPTIONS[dtype], [])
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_NC_SENDBUTTON => {
                // Send
                send_chat(&self.message_editbox.text(), self.dtype, self.dest);
                w.close(0);
            }
            WID_NC_CLOSE => {
                // Cancel
                w.close(0);
            }
            _ => {}
        }
    }

    fn on_key_press(&self, w: WindowRef, _key: u32, keycode: u16) -> EventState {
        let mut state = EventState::ES_NOT_HANDLED;
        if WindowKeyCodes::from_underlying(keycode) == WindowKeyCodes::WKC_TAB {
            self.chat_tab_completion(w);
            state = EventState::ES_HANDLED;
        }
        state
    }

    fn on_editbox_changed(&self, _w: WindowRef, widget: WidgetID) {
        if widget == WID_NC_TEXTBOX {
            self.chat_tab_completion.with_mut(AutoCompletion::reset);
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, _gui_scope: bool) {
        if data == self.dest {
            w.close(0);
        }
    }
}

/// `_nested_chat_window_widgets`: the widgets of the chat window.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_CHAT_WINDOW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY, WID_NC_CLOSE),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_NC_BACKGROUND),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NC_DESTINATION), set_minimal_size(62, 12), set_padding(1, 0, 1, 0), set_alignment(StringAlignment::SA_VERT_CENTER.with(StringAlignment::SA_RIGHT)),
                nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_NC_TEXTBOX), set_minimal_size(100, 0), set_padding(1, 0, 1, 0), set_resize(1, 0),
                                                                    set_string_tip(STR_NETWORK_CHAT_OSKTITLE, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_NC_SENDBUTTON), set_minimal_size(62, 12), set_padding(1, 0, 1, 0), set_string_tip(STR_NETWORK_CHAT_SEND, STR_NULL),
            end_container(),
        end_container(),
    end_container(),
];

/// `_chat_window_desc`: the description of the chat window.
pub(crate) static CHAT_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_SEND_NETWORK_MSG,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_CHAT_WINDOW_WIDGETS,
);

/// `ShowNetworkChatQueryWindow` (`network/network_gui.h`): show the chat window. `type` is the
/// type of destination and `dest` the actual destination index.
pub(crate) fn show_network_chat_query_window(r#type: DestType, dest: i32) {
    close_window_by_class(WindowClass::WC_SEND_NETWORK_MSG, 0);
    NetworkChatWindow::open(r#type, dest);
}
