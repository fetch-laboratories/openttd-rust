/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of the main viewport (`main_gui.cpp`): the window below all others, with the global
//! hotkeys, and the windows with which a game starts.

use crate::console_gui::iconsole_switch;
use crate::error_gui::hide_active_error_message;
use crate::intro_gui::ask_exit_to_game_menu;
use crate::intro_gui::show_select_game_window;
use crate::network_chat_gui::show_network_chat_query_window;
use crate::news_gui::hide_active_news_message;
use crate::statusbar_gui::show_status_bar;
use crate::toolbar_gui::allocate_toolbar;
use crate::transparency_gui::show_transparency_toolbar;
use openttd_kernels::gfx_type::{
    Colours, FontSize, SpriteID, StringAlignment, TextColour, WindowKeyCodes as Key,
};
use openttd_kernels::gui_api::{
    ClientInfoRef, EventState, Hotkey, HotkeyList, IntervalTimer, NWidgetPart, PAL_NONE, Point,
    RustWindowDesc, SPR_OTTD_D, SPR_OTTD_E, SPR_OTTD_N, SPR_OTTD_O, SPR_OTTD_P, SPR_OTTD_T,
    ScrollWheelScrollingSetting, TextStyle, TimeoutTimer, TooltipCloseCondition,
    TransparencyOption, VehicleID, ViewportFocus, WidgetID, WidgetType, WindowClass,
    WindowDefaultFlag, WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber, WindowPosition,
    WindowRef, ZoomStateChange, close_all_non_vital_windows, close_non_vital_windows,
    delete_all_messages, do_exit_save, do_zoom_in_out_window, draw_sprite, draw_string, game_mode,
    get_height, get_sprite_size, get_string, get_tile_below_cursor, gui_zoom,
    handle_exit_game_request, has_modal_progress, invalidate_window_data, mark_whole_screen_dirty,
    max_zoom_in_out, network_client_prefer_team_chat, network_server, networking,
    new_viewport_overlay, new_window, own_client_id, rebuild_viewport_overlay,
    reset_object_to_place, reset_restore_all_transparency, resize_window, scale_gui_trad,
    screen_size, scroll_main_window_to, set_switch_mode, settings_client, setup_colour_gradients,
    show_viewport_overlay_tooltip, toggle_bounding_boxes, toggle_dirty_blocks,
    toggle_invisibility_with_transparency, toggle_transparency, toggle_widget_outlines,
    zoom_in_or_out_to_cursor_window,
};
use openttd_kernels::network_type::{ClientID, DestType};
use openttd_kernels::openttd::{GameMode, SwitchMode};
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::table::strings::STR_INTRO_VERSION;
use openttd_kernels::widget::part_functions::{nwidget_id, set_resize};
use openttd_kernels::widgets::WID_M_VIEWPORT;
use openttd_kernels::zoom_func::{scale_by_zoom, scale_zoom_gui};
use openttd_kernels::zoom_type::ZoomLevel;
#[cfg(feature = "native-debug")]
use openttd_kernels::{
    gui_api::{
        CmdMoneyCheat, CommandCallback, PostedCommand, access_violation, update_all_virt_coords,
    },
    table::strings::STR_NULL,
};

const NESTED_MAIN_WINDOW_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(
        WidgetType::NWID_VIEWPORT,
        Colours::INVALID_COLOUR,
        WID_M_VIEWPORT,
    ),
    set_resize(1, 1),
];

/// `GlobalHotKeys`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct GlobalHotKeys(i32);

impl GlobalHotKeys {
    const GHK_QUIT: Self = Self(0);
    const GHK_ABANDON: Self = Self(1);
    const GHK_CONSOLE: Self = Self(2);
    const GHK_BOUNDING_BOXES: Self = Self(3);
    const GHK_DIRTY_BLOCKS: Self = Self(4);
    const GHK_WIDGET_OUTLINES: Self = Self(5);
    const GHK_CENTER: Self = Self(6);
    const GHK_CENTER_ZOOM: Self = Self(7);
    const GHK_RESET_OBJECT_TO_PLACE: Self = Self(8);
    const GHK_DELETE_WINDOWS: Self = Self(9);
    const GHK_DELETE_NONVITAL_WINDOWS: Self = Self(10);
    const GHK_DELETE_ALL_MESSAGES: Self = Self(11);
    const GHK_REFRESH_SCREEN: Self = Self(12);
    #[cfg(feature = "native-debug")]
    const GHK_CRASH: Self = Self(13);
    #[cfg(feature = "native-debug")]
    const GHK_MONEY: Self = Self(14);
    #[cfg(feature = "native-debug")]
    const GHK_UPDATE_COORDS: Self = Self(15);
    const GHK_TOGGLE_TRANSPARENCY: Self = Self(16);
    const GHK_TOGGLE_INVISIBILITY: Self = Self::GHK_TOGGLE_TRANSPARENCY.plus(9);
    const GHK_TRANSPARENCY_TOOLBAR: Self = Self::GHK_TOGGLE_INVISIBILITY.plus(8);
    const GHK_TRANSPARENCY: Self = Self::GHK_TRANSPARENCY_TOOLBAR.plus(1);
    const GHK_CHAT: Self = Self::GHK_TRANSPARENCY.plus(1);
    const GHK_CHAT_ALL: Self = Self::GHK_CHAT.plus(1);
    const GHK_CHAT_COMPANY: Self = Self::GHK_CHAT_ALL.plus(1);
    const GHK_CHAT_SERVER: Self = Self::GHK_CHAT_COMPANY.plus(1);
    const GHK_CLOSE_NEWS: Self = Self::GHK_CHAT_SERVER.plus(1);
    const GHK_CLOSE_ERROR: Self = Self::GHK_CLOSE_NEWS.plus(1);

    /// The hotkey a number of places after this one.
    const fn plus(self, places: i32) -> Self {
        Self(self.0 + places)
    }
}

/// `Hotkey(default_keycodes, name, num)` of the global hotkeys.
const fn hotkey(
    default_keycodes: &'static [u16],
    name: &'static str,
    num: GlobalHotKeys,
) -> Hotkey {
    Hotkey::new(default_keycodes, name, num.0)
}

/// `MainWindow`.
struct MainWindow {
    /// Refresh the link-graph overlay on a regular interval.
    _refresh_interval: IntervalTimer<Self>,
    /// Sometimes when something happened, force an update to the link-graph a bit sooner.
    ///
    /// We don't do it instantly on those changes, as for example when you are scrolling,
    /// constantly refreshing the link-graph would be very slow. So we delay it a bit, and only draw
    /// it once the scrolling settles down.
    refresh_timeout: TimeoutTimer<Self>,
}

impl MainWindow {
    /// The constructor.
    fn open() {
        new_window(
            &MAIN_WINDOW_DESC,
            |w| Self {
                // `RefreshLinkGraph`. It repaints the window, whose viewport covers it.
                _refresh_interval: IntervalTimer::new(w, 7650, |_, w, _| {
                    rebuild_viewport_overlay(w);
                }),
                refresh_timeout: TimeoutTimer::new(
                    w,
                    450,
                    |_, w| rebuild_viewport_overlay(w),
                    false,
                ),
            },
            |this, w| {
                w.init_nested(WindowNumber::from_base(0));
                w.reset_flag(WindowFlag::WhiteBorder);
                let (width, height) = screen_size();
                resize_window(w, width, height, true, true);

                w.viewport_widget(WID_M_VIEWPORT).initialize_viewport(
                    w,
                    ViewportFocus::Tile(shared().map().tile_xy(32, 32)),
                    scale_zoom_gui(ZoomLevel::Viewport),
                );

                new_viewport_overlay(w, WID_M_VIEWPORT, 2);
                this.refresh_timeout.reset();
            },
        );
    }
}

/// `title_sprites`.
const TITLE_SPRITES: [SpriteID; 7] = [
    SPR_OTTD_O, SPR_OTTD_P, SPR_OTTD_E, SPR_OTTD_N, SPR_OTTD_T, SPR_OTTD_T, SPR_OTTD_D,
];

/// Draw the name of the game and its version over the title screen.
fn draw_title(w: WindowRef) {
    let letter_spacing = scale_gui_trad(10);
    let width_of = |sprite| get_sprite_size(sprite, gui_zoom()).0.width.cast_signed();

    // One space less than there are letters.
    let widths: i32 = TITLE_SPRITES.into_iter().map(width_of).sum();
    let name_width = 6 * letter_spacing + widths;
    let mut off_x = (w.width() - name_width) / 2;

    for sprite in TITLE_SPRITES {
        draw_sprite(
            sprite,
            PAL_NONE,
            off_x,
            scale_gui_trad(50),
            None,
            gui_zoom(),
        );
        off_x += width_of(sprite) + letter_spacing;
    }

    let text_y = w.height() - get_height(FontSize::FS_NORMAL) * 2;
    let style = TextStyle {
        colour: TextColour::TC_WHITE,
        align: StringAlignment::SA_CENTER,
        ..TextStyle::DEFAULT
    };
    draw_string(
        0,
        w.width() - 1,
        text_y,
        &get_string(STR_INTRO_VERSION, []),
        style,
    );
}

/// Open the window to chat with the company of this client, or with all if `if_preferred` is set
/// and it has nobody to talk to.
fn chat_with_company(if_preferred: bool) {
    let Some(cio) = ClientInfoRef::get_by_client_id(own_client_id()) else {
        return;
    };
    let r#type = if !if_preferred || network_client_prefer_team_chat(cio) {
        DestType::DESTTYPE_TEAM
    } else {
        DestType::DESTTYPE_BROADCAST
    };
    show_network_chat_query_window(r#type, cio.client_playas().base().into());
}

/// The option of a hotkey, `first` being that of the first option.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original casts the difference to its `uint8_t` enumeration"
)]
const fn option_of(hotkey: GlobalHotKeys, first: GlobalHotKeys) -> TransparencyOption {
    TransparencyOption::from_underlying((hotkey.0 - first.0) as u8)
}

/// The hotkeys that work in the title menu too. Returns whether it was one of them.
fn handle_menu_hotkey(hotkey: GlobalHotKeys) -> bool {
    match hotkey {
        GlobalHotKeys::GHK_ABANDON => {
            // No point returning from the main menu to itself
            if game_mode() == GameMode::GM_MENU {
                return true;
            }
            if settings_client().gui.autosave_on_exit.get() {
                do_exit_save();
                set_switch_mode(SwitchMode::SM_MENU);
            } else {
                ask_exit_to_game_menu();
            }
        }

        GlobalHotKeys::GHK_CONSOLE => iconsole_switch(),
        GlobalHotKeys::GHK_BOUNDING_BOXES => toggle_bounding_boxes(),
        GlobalHotKeys::GHK_DIRTY_BLOCKS => toggle_dirty_blocks(),
        GlobalHotKeys::GHK_WIDGET_OUTLINES => toggle_widget_outlines(),
        _ => return false,
    }
    true
}

/// The hotkeys of a debug build. Returns whether it was one of them.
#[cfg(feature = "native-debug")]
fn handle_debug_hotkey(hotkey: GlobalHotKeys) -> bool {
    match hotkey {
        // Crash the game
        GlobalHotKeys::GHK_CRASH => access_violation(),

        // Gimme money
        GlobalHotKeys::GHK_MONEY => {
            // You can only cheat for money in singleplayer mode.
            if !networking() {
                CmdMoneyCheat { amount: 10_000_000 }.post(STR_NULL, CommandCallback::NONE);
            }
        }

        // Update the coordinates of all station signs
        GlobalHotKeys::GHK_UPDATE_COORDS => update_all_virt_coords(shared()),
        _ => return false,
    }
    true
}

/// The hotkeys of a debug build, which this is not.
#[cfg(not(feature = "native-debug"))]
const fn handle_debug_hotkey(_hotkey: GlobalHotKeys) -> bool {
    false
}

impl WindowHandler for MainWindow {
    fn on_paint(&self, w: WindowRef) {
        w.draw_widgets();
        if game_mode() == GameMode::GM_MENU {
            draw_title(w);
        }
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        let hotkey = GlobalHotKeys(hotkey);
        if hotkey == GlobalHotKeys::GHK_QUIT {
            handle_exit_game_request();
            return EventState::ES_HANDLED;
        }

        // Disable all key shortcuts, except quit shortcuts when generating the world, otherwise
        // they create threading problem during the generating, resulting in random assertions that
        // are hard to trigger and debug
        if has_modal_progress() {
            return EventState::ES_NOT_HANDLED;
        }

        if handle_menu_hotkey(hotkey) {
            return EventState::ES_HANDLED;
        }

        if game_mode() == GameMode::GM_MENU {
            return EventState::ES_NOT_HANDLED;
        }

        match hotkey {
            GlobalHotKeys::GHK_CENTER | GlobalHotKeys::GHK_CENTER_ZOOM => {
                if let Some(pt) = get_tile_below_cursor() {
                    let instant = hotkey == GlobalHotKeys::GHK_CENTER_ZOOM
                        && w.viewport_data().zoom() != settings_client().gui.zoom_min.get();
                    if hotkey == GlobalHotKeys::GHK_CENTER_ZOOM {
                        max_zoom_in_out(ZoomStateChange::ZOOM_IN, w);
                    }
                    scroll_main_window_to(pt.x, pt.y, -1, instant);
                }
            }

            GlobalHotKeys::GHK_RESET_OBJECT_TO_PLACE => reset_object_to_place(),
            GlobalHotKeys::GHK_DELETE_WINDOWS => close_non_vital_windows(),
            GlobalHotKeys::GHK_DELETE_NONVITAL_WINDOWS => close_all_non_vital_windows(),
            GlobalHotKeys::GHK_DELETE_ALL_MESSAGES => delete_all_messages(),
            GlobalHotKeys::GHK_REFRESH_SCREEN => mark_whole_screen_dirty(),

            // Transparency toggle hot keys
            _ if (GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY
                ..GlobalHotKeys::GHK_TOGGLE_INVISIBILITY)
                .contains(&hotkey) =>
            {
                toggle_transparency(option_of(hotkey, GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY));
                mark_whole_screen_dirty();
            }

            // Invisibility toggle hot keys
            _ if (GlobalHotKeys::GHK_TOGGLE_INVISIBILITY
                ..GlobalHotKeys::GHK_TRANSPARENCY_TOOLBAR)
                .contains(&hotkey) =>
            {
                let option = option_of(hotkey, GlobalHotKeys::GHK_TOGGLE_INVISIBILITY);
                toggle_invisibility_with_transparency(option);
                mark_whole_screen_dirty();
            }

            GlobalHotKeys::GHK_TRANSPARENCY_TOOLBAR => show_transparency_toolbar(),
            GlobalHotKeys::GHK_TRANSPARENCY => reset_restore_all_transparency(),

            // smart chat; send to team if any, otherwise to all
            GlobalHotKeys::GHK_CHAT => {
                if networking() {
                    chat_with_company(true);
                }
            }

            // send text message to all clients
            GlobalHotKeys::GHK_CHAT_ALL => {
                if networking() {
                    show_network_chat_query_window(DestType::DESTTYPE_BROADCAST, 0);
                }
            }

            // send text to all team mates
            GlobalHotKeys::GHK_CHAT_COMPANY => {
                if networking() {
                    chat_with_company(false);
                }
            }

            // send text to the server
            GlobalHotKeys::GHK_CHAT_SERVER => {
                if networking() && !network_server() {
                    let server = ClientID::CLIENT_ID_SERVER.to_underlying().cast_signed();
                    show_network_chat_query_window(DestType::DESTTYPE_CLIENT, server);
                }
            }

            // close active news window
            GlobalHotKeys::GHK_CLOSE_NEWS => {
                if !hide_active_news_message() {
                    return EventState::ES_NOT_HANDLED;
                }
            }

            // close active error window
            GlobalHotKeys::GHK_CLOSE_ERROR => {
                if !hide_active_error_message() {
                    return EventState::ES_NOT_HANDLED;
                }
            }

            _ => {
                if !handle_debug_hotkey(hotkey) {
                    return EventState::ES_NOT_HANDLED;
                }
            }
        }
        EventState::ES_HANDLED
    }

    fn on_scroll(&self, w: WindowRef, delta: Point) {
        let vp = w.viewport_data();
        let zoom = vp.zoom();
        vp.set_scrollpos_x(vp.scrollpos_x().wrapping_add(scale_by_zoom(delta.x, zoom)));
        vp.set_scrollpos_y(vp.scrollpos_y().wrapping_add(scale_by_zoom(delta.y, zoom)));
        vp.set_dest_scrollpos_x(vp.scrollpos_x());
        vp.set_dest_scrollpos_y(vp.scrollpos_y());
        self.refresh_timeout.reset();
    }

    fn on_mouse_wheel(&self, w: WindowRef, wheel: i32, widget: WidgetID) {
        if widget != WID_M_VIEWPORT {
            return;
        }
        if settings_client().gui.scrollwheel_scrolling.get()
            != ScrollWheelScrollingSetting::SWS_OFF.to_underlying()
        {
            let r#in = wheel < 0;

            // When following, only change zoom - otherwise zoom to the cursor.
            if w.viewport_data().follow_vehicle() == VehicleID::Invalid {
                zoom_in_or_out_to_cursor_window(r#in, w);
            } else {
                let how = if r#in {
                    ZoomStateChange::ZOOM_IN
                } else {
                    ZoomStateChange::ZOOM_OUT
                };
                do_zoom_in_out_window(how, w);
            }
        }
    }

    fn on_resize(&self, w: WindowRef) {
        if w.viewport().is_some() {
            w.viewport_widget(WID_M_VIEWPORT)
                .update_viewport_coordinates(w);
            self.refresh_timeout.reset();
        }
    }

    fn on_tooltip(
        &self,
        w: WindowRef,
        pt: Point,
        widget: WidgetID,
        close_cond: TooltipCloseCondition,
    ) -> bool {
        widget == WID_M_VIEWPORT && show_viewport_overlay_tooltip(w, pt, close_cond)
    }

    fn on_invalidate_data(&self, _w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        // Forward the message to the appropriate toolbar (ingame or scenario editor)
        let number = WindowNumber::from_base(0);
        invalidate_window_data(WindowClass::WC_MAIN_TOOLBAR, number, data, true);
    }
}

const SHIFT: u16 = Key::WKC_SHIFT.to_underlying();
const CTRL: u16 = Key::WKC_CTRL.to_underlying();
const META: u16 = Key::WKC_META.to_underlying();
#[cfg(feature = "native-debug")]
const ALT: u16 = Key::WKC_ALT.to_underlying();
const RETURN: u16 = Key::WKC_RETURN.to_underlying();
const DELETE: u16 = Key::WKC_DELETE.to_underlying();
const SPACE: u16 = Key::WKC_SPACE.to_underlying();

/// `MainWindow::hotkeys`.
#[rustfmt::skip] // One line for each hotkey, as in the original.
static MAIN_WINDOW_HOTKEYS: HotkeyList = HotkeyList::new(
    "global",
    &[
        hotkey(&[b'Q' as u16 | CTRL, b'Q' as u16 | META], "quit", GlobalHotKeys::GHK_QUIT),
        hotkey(&[b'W' as u16 | CTRL, b'W' as u16 | META], "abandon", GlobalHotKeys::GHK_ABANDON),
        hotkey(&[Key::WKC_BACKQUOTE.to_underlying()], "console", GlobalHotKeys::GHK_CONSOLE),
        hotkey(&[b'B' as u16 | CTRL], "bounding_boxes", GlobalHotKeys::GHK_BOUNDING_BOXES),
        hotkey(&[b'I' as u16 | CTRL], "dirty_blocks", GlobalHotKeys::GHK_DIRTY_BLOCKS),
        hotkey(&[b'O' as u16 | CTRL], "widget_outlines", GlobalHotKeys::GHK_WIDGET_OUTLINES),
        hotkey(&[b'C' as u16], "center", GlobalHotKeys::GHK_CENTER),
        hotkey(&[b'Z' as u16], "center_zoom", GlobalHotKeys::GHK_CENTER_ZOOM),
        hotkey(&[Key::WKC_ESC.to_underlying()], "reset_object_to_place", GlobalHotKeys::GHK_RESET_OBJECT_TO_PLACE),
        hotkey(&[DELETE], "delete_windows", GlobalHotKeys::GHK_DELETE_WINDOWS),
        hotkey(&[DELETE | SHIFT], "delete_all_windows", GlobalHotKeys::GHK_DELETE_NONVITAL_WINDOWS),
        hotkey(&[DELETE | CTRL], "delete_all_messages", GlobalHotKeys::GHK_DELETE_ALL_MESSAGES),
        hotkey(&[b'R' as u16 | CTRL], "refresh_screen", GlobalHotKeys::GHK_REFRESH_SCREEN),
        #[cfg(feature = "native-debug")]
        hotkey(&[b'0' as u16 | ALT], "crash_game", GlobalHotKeys::GHK_CRASH),
        #[cfg(feature = "native-debug")]
        hotkey(&[b'1' as u16 | ALT], "money", GlobalHotKeys::GHK_MONEY),
        #[cfg(feature = "native-debug")]
        hotkey(&[b'2' as u16 | ALT], "update_coordinates", GlobalHotKeys::GHK_UPDATE_COORDS),
        hotkey(&[b'1' as u16 | CTRL], "transparency_signs", GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY),
        hotkey(&[b'2' as u16 | CTRL], "transparency_trees", GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY.plus(1)),
        hotkey(&[b'3' as u16 | CTRL], "transparency_houses", GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY.plus(2)),
        hotkey(&[b'4' as u16 | CTRL], "transparency_industries", GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY.plus(3)),
        hotkey(&[b'5' as u16 | CTRL], "transparency_buildings", GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY.plus(4)),
        hotkey(&[b'6' as u16 | CTRL], "transparency_bridges", GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY.plus(5)),
        hotkey(&[b'7' as u16 | CTRL], "transparency_structures", GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY.plus(6)),
        hotkey(&[b'8' as u16 | CTRL], "transparency_catenary", GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY.plus(7)),
        hotkey(&[b'9' as u16 | CTRL], "transparency_loading", GlobalHotKeys::GHK_TOGGLE_TRANSPARENCY.plus(8)),
        hotkey(&[b'1' as u16 | CTRL | SHIFT], "invisibility_signs", GlobalHotKeys::GHK_TOGGLE_INVISIBILITY),
        hotkey(&[b'2' as u16 | CTRL | SHIFT], "invisibility_trees", GlobalHotKeys::GHK_TOGGLE_INVISIBILITY.plus(1)),
        hotkey(&[b'3' as u16 | CTRL | SHIFT], "invisibility_houses", GlobalHotKeys::GHK_TOGGLE_INVISIBILITY.plus(2)),
        hotkey(&[b'4' as u16 | CTRL | SHIFT], "invisibility_industries", GlobalHotKeys::GHK_TOGGLE_INVISIBILITY.plus(3)),
        hotkey(&[b'5' as u16 | CTRL | SHIFT], "invisibility_buildings", GlobalHotKeys::GHK_TOGGLE_INVISIBILITY.plus(4)),
        hotkey(&[b'6' as u16 | CTRL | SHIFT], "invisibility_bridges", GlobalHotKeys::GHK_TOGGLE_INVISIBILITY.plus(5)),
        hotkey(&[b'7' as u16 | CTRL | SHIFT], "invisibility_structures", GlobalHotKeys::GHK_TOGGLE_INVISIBILITY.plus(6)),
        hotkey(&[b'8' as u16 | CTRL | SHIFT], "invisibility_catenary", GlobalHotKeys::GHK_TOGGLE_INVISIBILITY.plus(7)),
        hotkey(&[b'X' as u16 | CTRL], "transparency_toolbar", GlobalHotKeys::GHK_TRANSPARENCY_TOOLBAR),
        hotkey(&[b'X' as u16], "toggle_transparency", GlobalHotKeys::GHK_TRANSPARENCY),
        hotkey(&[RETURN, b'T' as u16], "chat", GlobalHotKeys::GHK_CHAT),
        hotkey(&[SHIFT | RETURN, SHIFT | b'T' as u16], "chat_all", GlobalHotKeys::GHK_CHAT_ALL),
        hotkey(&[CTRL | RETURN, CTRL | b'T' as u16], "chat_company", GlobalHotKeys::GHK_CHAT_COMPANY),
        hotkey(&[CTRL | SHIFT | RETURN, CTRL | SHIFT | b'T' as u16], "chat_server", GlobalHotKeys::GHK_CHAT_SERVER),
        hotkey(&[SPACE], "close_news", GlobalHotKeys::GHK_CLOSE_NEWS),
        hotkey(&[SPACE], "close_error", GlobalHotKeys::GHK_CLOSE_ERROR),
    ],
    None,
);

/// `_main_window_desc`.
pub(crate) static MAIN_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_MAIN_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::NoClose),
    NESTED_MAIN_WINDOW_WIDGETS,
)
.with_hotkeys(&MAIN_WINDOW_HOTKEYS);

/// `SetupColoursAndInitialWindow`: initialise the default colours (remaps and the likes), and load
/// the main windows.
pub(crate) fn setup_colours_and_initial_window() {
    setup_colour_gradients();

    MainWindow::open();

    // XXX: these are not done
    match game_mode() {
        GameMode::GM_MENU => show_select_game_window(),
        GameMode::GM_NORMAL | GameMode::GM_EDITOR => show_vital_windows(),
        _ => not_reached(),
    }
}

/// `ShowVitalWindows`: show the vital in-game windows.
pub(crate) fn show_vital_windows() {
    allocate_toolbar();

    // Status bad only for normal games
    if game_mode() == GameMode::GM_EDITOR {
        return;
    }

    show_status_bar();
}

/// `IsQuitKey`: does the given keycode match one of the keycodes bound to 'quit game'? It goes with
/// #1510.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_is_quit_key(keycode: u16) -> u8 {
    u8::from(MAIN_WINDOW_HOTKEYS.check_match(keycode) == GlobalHotKeys::GHK_QUIT.0)
}

/// `ShowVitalWindows`. It goes with #1510.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_vital_windows() {
    show_vital_windows();
}
