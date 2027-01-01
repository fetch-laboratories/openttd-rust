/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The main menu GUI (`intro_gui.cpp`): the title screen's menu, and the questions before the game
//! is left.

mod sign_language;

use crate::error_gui::{clear_error_messages, show_error_message};
use crate::help_gui::show_help_window;
use crate::network_gui::server_list::show_network_game_window;
use openttd_core::string_consumer::StringConsumer;
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::debug;
use openttd_kernels::gfx_type::{Colours, StringAlignment};
use openttd_kernels::gui_api::{
    AbstractFileType, ContentType, ErrorMessageData, GENERATE_NEW_SEED, NWidgetPart, Point,
    QueryCallback, QueryCallbackProc, Rect, RustWindowDesc, SPR_IMG_COMPANY_GENERAL,
    SPR_IMG_COMPANY_LEAGUE, SPR_IMG_LANDSCAPING, SPR_IMG_QUERY, SPR_IMG_SAVE, SPR_IMG_SETTINGS,
    SPR_IMG_SHOW_COUNTOURS, SPR_IMG_SHOW_VEHICLES, SPR_IMG_SMALLMAP, SPR_IMG_SUBSIDIES, SZSP_NONE,
    SaveLoadOperation, TextStyle, VehicleID, VehicleRef, ViewportRef, WarningLevel,
    WidgetDimensions, WidgetID, WidgetType, WindowCell, WindowClass, WindowDefaultFlag,
    WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    ctrl_pressed, current_language_missing, cursor, draw_string_multi_line, fix_title_game_zoom,
    game_mode, get_encoded_string, get_main_window, get_string, handle_exit_game_request,
    is_released_version, missing_extra_graphics, network_available, new_window, parse_integer,
    remap_coords, set_exit_game, set_is_network_server, set_switch_mode, settings_client,
    show_game_options, show_generate_landscape, show_highscore_table,
    show_network_content_list_window, show_query, show_save_load_dialog,
    start_new_game_without_gui, start_scenario_editor, std_sort, transmit_exit_survey,
    update_viewport_position,
};
use openttd_kernels::openttd::{GameMode, SwitchMode};
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::signs_base::{SignRef, iterate_signs};
use openttd_kernels::strings_type::{EncodedString, StringParameterData};
use openttd_kernels::table::strings::{
    STR_ABANDON_GAME_CAPTION, STR_ABANDON_GAME_QUERY, STR_ABANDON_SCENARIO_QUERY,
    STR_INTRO_BASESET, STR_INTRO_CAPTION, STR_INTRO_GAME_OPTIONS, STR_INTRO_HELP,
    STR_INTRO_HIGHSCORE, STR_INTRO_LOAD_GAME, STR_INTRO_MULTIPLAYER, STR_INTRO_NEW_GAME,
    STR_INTRO_ONLINE_CONTENT, STR_INTRO_PLAY_HEIGHTMAP, STR_INTRO_PLAY_SCENARIO, STR_INTRO_QUIT,
    STR_INTRO_SCENARIO_EDITOR, STR_INTRO_TOOLTIP_GAME_OPTIONS, STR_INTRO_TOOLTIP_HELP,
    STR_INTRO_TOOLTIP_HIGHSCORE, STR_INTRO_TOOLTIP_LOAD_GAME, STR_INTRO_TOOLTIP_MULTIPLAYER,
    STR_INTRO_TOOLTIP_NEW_GAME, STR_INTRO_TOOLTIP_ONLINE_CONTENT, STR_INTRO_TOOLTIP_PLAY_HEIGHTMAP,
    STR_INTRO_TOOLTIP_PLAY_SCENARIO, STR_INTRO_TOOLTIP_QUIT, STR_INTRO_TOOLTIP_SCENARIO_EDITOR,
    STR_INTRO_TRANSLATION, STR_NETWORK_ERROR_NOTAVAILABLE, STR_NULL,
    STR_QUIT_ARE_YOU_SURE_YOU_WANT_TO_EXIT_OPENTTD, STR_QUIT_CAPTION,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_alignment, set_fill, set_padding_rect,
    set_pip, set_sprite_string_tip, set_string_tip, set_toolbar_minimal_size,
};
use openttd_kernels::widgets::{
    WID_SGI_BASESET, WID_SGI_BASESET_SELECTION, WID_SGI_CONTENT_DOWNLOAD, WID_SGI_EDIT_SCENARIO,
    WID_SGI_EXIT, WID_SGI_GENERATE_GAME, WID_SGI_HELP, WID_SGI_HIGHSCORE, WID_SGI_LOAD_GAME,
    WID_SGI_OPTIONS, WID_SGI_PLAY_HEIGHTMAP, WID_SGI_PLAY_NETWORK, WID_SGI_PLAY_SCENARIO,
    WID_SGI_TRANSLATION, WID_SGI_TRANSLATION_SELECTION,
};
use sign_language::sign_groups;
use std::cell::Cell;
use std::convert::Infallible;

/// `IntroGameViewportCommand`: a viewport command for the main menu background (intro game).
#[derive(Clone, Copy)]
struct IntroGameViewportCommand {
    /// Sequence number of the command (order they are performed in).
    command_index: i32,
    /// Calculated world coordinate to position viewport top-left at.
    position: Point,
    /// Vehicle to follow, or `VehicleID::Invalid` if not following a vehicle.
    vehicle: VehicleID,
    /// Delay until next command.
    delay: u32,
    /// Adjustment to zoom level from base zoom level.
    zoom_adjust: i32,
    /// If true, do a smooth pan from this position to the next.
    pan_to_next: bool,
    /// Horizontal alignment.
    align_h: AlignmentH,
    /// Vertical alignment.
    align_v: AlignmentV,
}

/// `AlignmentH`: horizontal alignment value.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct AlignmentH(u8);

impl AlignmentH {
    const LEFT: Self = Self(0);
    const CENTRE: Self = Self(1);
    const RIGHT: Self = Self(2);
}

/// `AlignmentV`: vertical alignment value.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct AlignmentV(u8);

impl AlignmentV {
    const TOP: Self = Self(0);
    const MIDDLE: Self = Self(1);
    const BOTTOM: Self = Self(2);
}

impl IntroGameViewportCommand {
    /// `PositionForViewport`: calculate effective position in the viewport. If a vehicle is
    /// followed it is that of the vehicle.
    fn position_for_viewport(self, vp: ViewportRef) -> Point {
        let position = if self.vehicle == VehicleID::Invalid {
            self.position
        } else {
            let v = VehicleRef::get(self.vehicle);
            remap_coords(v.x_pos(), v.y_pos(), v.z_pos())
        };

        let (width, height) = (vp.virtual_width(), vp.virtual_height());
        Point {
            x: match self.align_h {
                AlignmentH::LEFT => position.x,
                AlignmentH::CENTRE => position.x.wrapping_sub(width / 2),
                AlignmentH::RIGHT => position.x.wrapping_sub(width),
                _ => not_reached(),
            },
            y: match self.align_v {
                AlignmentV::TOP => position.y,
                AlignmentV::MIDDLE => position.y.wrapping_sub(height / 2),
                AlignmentV::BOTTOM => position.y.wrapping_sub(height),
                _ => not_reached(),
            },
        }
    }

    /// The command that a sign gives, or `None` if its name is none.
    #[expect(unsafe_code, reason = "reads the live sign's name")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the parsed numbers fit the original's `int` and `uint`"
    )]
    fn of_sign(sign: SignRef) -> Option<Self> {
        // SAFETY: The sign lives, and nothing changes its name until the groups are read.
        let name = unsafe { sign.name().bytes() };
        let [command_index, flags, delay] = sign_groups(name)?;

        let mut vc = Self {
            // Sequence index from the first matching group.
            command_index: parse_integer(command_index, 10, 32, true)? as i32,
            // Sign coordinates for positioning.
            position: remap_coords(sign.x(), sign.y(), sign.z()),
            vehicle: VehicleID::Invalid,
            // Delay from the third matching group, in milliseconds.
            delay: (parse_integer(delay, 10, 32, false)? as u32).wrapping_mul(1000),
            zoom_adjust: 0,
            pan_to_next: false,
            align_h: AlignmentH::CENTRE,
            align_v: AlignmentV::MIDDLE,
        };

        // Parse flags from second matching group.
        let mut consumer = StringConsumer::new(flags);
        while consumer.any_bytes_left() {
            let c = consumer.read_utf8(|_| {});
            match u8::try_from(c).map(|c| c.to_ascii_uppercase()) {
                Ok(b'-') => vc.zoom_adjust = 1,
                Ok(b'+') => vc.zoom_adjust = -1,
                Ok(b'T') => vc.align_v = AlignmentV::TOP,
                Ok(b'M') => vc.align_v = AlignmentV::MIDDLE,
                Ok(b'B') => vc.align_v = AlignmentV::BOTTOM,
                Ok(b'L') => vc.align_h = AlignmentH::LEFT,
                Ok(b'C') => vc.align_h = AlignmentH::CENTRE,
                Ok(b'R') => vc.align_h = AlignmentH::RIGHT,
                Ok(b'P') => vc.pan_to_next = true,
                Ok(b'V') => vc.vehicle = read_vehicle(&mut consumer),
                _ => {}
            }
        }
        Some(vc)
    }
}

/// `ReadIntegerBase<uint32_t>(10, VehicleID::Invalid().base())`.
fn read_vehicle(consumer: &mut StringConsumer<'_>) -> VehicleID {
    let mut has_failed = false;
    let read = consumer.read_integer_base(10, |message| {
        has_failed = true;
        debug!(misc, 0, "{}", message.escape_ascii());
        Ok::<_, Infallible>(())
    });
    match read {
        Ok(vehicle) if !has_failed => VehicleID::from_base(vehicle),
        _ => VehicleID::Invalid,
    }
}

/// `SelectGameWindow`.
struct SelectGameWindow {
    /// Vector of viewport commands parsed.
    intro_viewport_commands: WindowCell<Vec<IntroGameViewportCommand>>,
    /// Index of currently active viewport command.
    cur_viewport_command_index: Cell<usize>,
    /// Time spent (milliseconds) on current viewport command.
    cur_viewport_command_time: Cell<u32>,
    mouse_idle_time: Cell<u32>,
    mouse_idle_pos: Cell<Point>,
}

/// `(int)value` as the original's machine code makes it: what does not fit, as the 0 / 0 of a
/// command without a delay, gives the smallest integer.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the value fits, and the original truncates"
)]
fn to_int(value: f64) -> i32 {
    if value > f64::from(i32::MIN) - 1.0 && value < f64::from(i32::MAX) + 1.0 {
        value as i32
    } else {
        i32::MIN
    }
}

impl SelectGameWindow {
    /// `ReadIntroGameViewportCommands`: find and parse all viewport command signs. Fills
    /// `intro_viewport_commands` and deletes parsed signs from the world.
    fn read_intro_game_viewport_commands(&self) {
        // Regular expression matching the commands: T, spaces, integer, spaces, flags, spaces,
        // integer. `sign_groups` does what it does.

        // List of signs successfully parsed to delete afterwards.
        let mut signs_to_delete = Vec::new();
        let mut commands = Vec::new();

        for sign in iterate_signs() {
            // Successfully parsed, store.
            if let Some(vc) = IntroGameViewportCommand::of_sign(sign) {
                commands.push(vc);
                signs_to_delete.push(sign);
            }
        }

        // Sort the commands by sequence index.
        std_sort(&mut commands, |a, b| a.command_index < b.command_index);
        self.intro_viewport_commands.with_mut(|own| *own = commands);

        // Delete all the consumed signs, from last ID to first ID.
        for sign in signs_to_delete.into_iter().rev() {
            sign.delete();
        }
    }

    /// Whether panning commands are suppressed, as the mouse has moved within the last 2 seconds.
    fn suppress_panning(&self, delta_ms: u32) -> bool {
        let pos = cursor().pos.get();
        if self.mouse_idle_pos.get() != pos {
            self.mouse_idle_pos.set(pos);
            self.mouse_idle_time.set(2000);
            true
        } else if self.mouse_idle_time.get() > delta_ms {
            self.mouse_idle_time
                .set(self.mouse_idle_time.get() - delta_ms);
            true
        } else {
            self.mouse_idle_time.set(0);
            false
        }
    }

    /// Determine whether to move to the next command or stay at current. Returns whether it is
    /// another, the current one, the next one, and how many there are.
    fn next_command(
        &self,
        delta_ms: u32,
    ) -> Option<(
        bool,
        IntroGameViewportCommand,
        IntroGameViewportCommand,
        usize,
    )> {
        self.intro_viewport_commands.with(|commands| {
            let index = self.cur_viewport_command_index.get();
            let mut changed_command = false;
            match commands.get(index) {
                // Reached last, rotate back to start of the list.
                None => {
                    self.cur_viewport_command_index.set(0);
                    changed_command = true;
                }
                Some(vc) => {
                    // Check if current command has elapsed and switch to next.
                    let time = self.cur_viewport_command_time.get().wrapping_add(delta_ms);
                    self.cur_viewport_command_time.set(time);
                    if time >= vc.delay {
                        let next = (index + 1) % commands.len();
                        self.cur_viewport_command_index.set(next);
                        self.cur_viewport_command_time.set(0);
                        changed_command = true;
                    }
                }
            }

            let index = self.cur_viewport_command_index.get();
            let vc = *commands.get(index)?;
            let nvc = commands[(index + 1) % commands.len()];
            Some((changed_command, vc, nvc, commands.len()))
        })
    }
}

/// `STR_INTRO_BASESET` with its parameter.
fn baseset_text() -> Vec<u8> {
    let missing = StringParameterData::Integer(missing_extra_graphics().into());
    get_string(STR_INTRO_BASESET, [missing])
}

/// `STR_INTRO_TRANSLATION` with its parameter.
fn translation_text() -> Vec<u8> {
    let missing = StringParameterData::Integer(current_language_missing().into());
    get_string(STR_INTRO_TRANSLATION, [missing])
}

/// Report that there is no network.
fn show_network_error() {
    let error = ErrorMessageData {
        is_critical: false,
        summary_msg: get_encoded_string(STR_NETWORK_ERROR_NOTAVAILABLE, &[]),
        detailed_msg: EncodedString::default(),
        extra_msg: EncodedString::default(),
        position: Point { x: 0, y: 0 },
        company: CompanyID::Invalid,
    };
    show_error_message(WarningLevel::WL_ERROR, error);
}

impl WindowHandler for SelectGameWindow {
    fn on_realtime_tick(&self, _w: WindowRef, delta_ms: u32) {
        // Move the main game viewport according to intro viewport commands.

        if self.intro_viewport_commands.with(Vec::is_empty) {
            return;
        }

        let suppress_panning = self.suppress_panning(delta_ms);
        let Some((changed_command, vc, nvc, count)) = self.next_command(delta_ms) else {
            return;
        };
        let mw = get_main_window();

        // Early exit if the current command hasn't elapsed and isn't animated.
        if !changed_command && !vc.pan_to_next && vc.vehicle == VehicleID::Invalid {
            return;
        }

        // Suppress panning commands, while user interacts with GUIs.
        if !changed_command && suppress_panning {
            return;
        }

        // Reset the zoom level.
        if changed_command {
            fix_title_game_zoom(vc.zoom_adjust);
        }

        // Calculate current command position (updates followed vehicle coordinates).
        let vp = mw.viewport_data();
        let mut pos = vc.position_for_viewport(vp);

        // Calculate panning (linear interpolation between current and next command position).
        if vc.pan_to_next {
            let pos2 = nvc.position_for_viewport(vp);
            let t = f64::from(self.cur_viewport_command_time.get()) / f64::from(vc.delay);
            let part = |from: i32, to: i32| to_int(t * f64::from(to.wrapping_sub(from)));
            pos.x = pos.x.wrapping_add(part(pos.x, pos2.x));
            pos.y = pos.y.wrapping_add(part(pos.y, pos2.y));
        }

        // Update the viewport position.
        vp.set_dest_scrollpos_x(pos.x);
        vp.set_scrollpos_x(pos.x);
        vp.set_dest_scrollpos_y(pos.y);
        vp.set_scrollpos_y(pos.y);
        update_viewport_position(mw, delta_ms);
        mw.set_dirty(); // Required during panning, otherwise logo graphics disappears

        // If there is only one command, we just executed it and don't need to do any more
        if count == 1 && vc.vehicle == VehicleID::Invalid {
            self.intro_viewport_commands.with_mut(Vec::clear);
        }
    }

    fn on_init(&self, w: WindowRef) {
        let plane = |shown| if shown { 0 } else { SZSP_NONE };

        let missing_sprites = missing_extra_graphics() > 0 && !is_released_version();
        w.set_displayed_plane(WID_SGI_BASESET_SELECTION, plane(missing_sprites));

        let threshold = settings_client().gui.missing_strings_threshold.get();
        let missing_lang =
            current_language_missing() >= u16::from(threshold) && !is_released_version();
        w.set_displayed_plane(WID_SGI_TRANSLATION_SELECTION, plane(missing_lang));
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        let text = match widget {
            WID_SGI_BASESET => baseset_text(),
            WID_SGI_TRANSLATION => translation_text(),
            _ => return,
        };
        let style = TextStyle {
            align: StringAlignment::SA_CENTER,
            ..TextStyle::DEFAULT
        };
        draw_string_multi_line(r, &text, style);
    }

    fn on_resize(&self, w: WindowRef) {
        let mut changed = false;

        for (widget, text) in [
            (WID_SGI_BASESET, baseset_text as fn() -> Vec<u8>),
            (WID_SGI_TRANSLATION, translation_text),
        ] {
            if let Some(wid) = w.widget(widget)
                && wid.current_x() > 0
            {
                changed |= wid.update_multiline_widget_size(&text(), 3);
            }
        }

        if changed {
            w.re_init(0, 0, w.flags().test(WindowFlag::Centred));
        }
    }

    fn on_click(&self, _w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_SGI_GENERATE_GAME => {
                set_is_network_server(false);
                if ctrl_pressed() {
                    start_new_game_without_gui(GENERATE_NEW_SEED);
                } else {
                    show_generate_landscape();
                }
            }
            WID_SGI_LOAD_GAME => {
                set_is_network_server(false);
                show_save_load_dialog(AbstractFileType::FT_SAVEGAME, SaveLoadOperation::SLO_LOAD);
            }
            WID_SGI_PLAY_SCENARIO => {
                set_is_network_server(false);
                show_save_load_dialog(AbstractFileType::FT_SCENARIO, SaveLoadOperation::SLO_LOAD);
            }
            WID_SGI_PLAY_HEIGHTMAP => {
                set_is_network_server(false);
                show_save_load_dialog(AbstractFileType::FT_HEIGHTMAP, SaveLoadOperation::SLO_LOAD);
            }
            WID_SGI_EDIT_SCENARIO => {
                set_is_network_server(false);
                start_scenario_editor();
            }

            WID_SGI_PLAY_NETWORK | WID_SGI_CONTENT_DOWNLOAD if !network_available() => {
                show_network_error();
            }
            WID_SGI_PLAY_NETWORK => show_network_game_window(),

            WID_SGI_OPTIONS => show_game_options(),
            WID_SGI_HIGHSCORE => show_highscore_table(),
            WID_SGI_HELP => show_help_window(),
            WID_SGI_CONTENT_DOWNLOAD => show_network_content_list_window(
                Vec::new(),
                ContentType::CONTENT_TYPE_END,
                ContentType::CONTENT_TYPE_END,
            ),
            WID_SGI_EXIT => handle_exit_game_request(),
            _ => {}
        }
    }
}

/// `SA_LEFT | SA_VERT_CENTER`.
const LEFT_CENTRED: StringAlignment =
    StringAlignment::SA_LEFT.with(StringAlignment::SA_VERT_CENTER);

/// A space of `WidgetDimensions::unscaled`, as the part takes it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "SetPIP takes the original's constants as uint8_t"
)]
const fn pip(space: i32) -> u8 {
    space as u8
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_SELECT_GAME_WIDGETS: &[NWidgetPart] = &[
    nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_INTRO_CAPTION, STR_NULL),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.sparse),

            // Single player
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                nwidget_id(WidgetType::WWT_PUSHIMGTEXTBTN, Colours::COLOUR_ORANGE, WID_SGI_GENERATE_GAME), set_toolbar_minimal_size(1), set_sprite_string_tip(SPR_IMG_LANDSCAPING, STR_INTRO_NEW_GAME, STR_INTRO_TOOLTIP_NEW_GAME), set_alignment(LEFT_CENTRED), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHIMGTEXTBTN, Colours::COLOUR_ORANGE, WID_SGI_PLAY_HEIGHTMAP), set_toolbar_minimal_size(1), set_sprite_string_tip(SPR_IMG_SHOW_COUNTOURS, STR_INTRO_PLAY_HEIGHTMAP, STR_INTRO_TOOLTIP_PLAY_HEIGHTMAP), set_alignment(LEFT_CENTRED), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHIMGTEXTBTN, Colours::COLOUR_ORANGE, WID_SGI_PLAY_SCENARIO), set_toolbar_minimal_size(1), set_sprite_string_tip(SPR_IMG_SUBSIDIES, STR_INTRO_PLAY_SCENARIO, STR_INTRO_TOOLTIP_PLAY_SCENARIO), set_alignment(LEFT_CENTRED), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHIMGTEXTBTN, Colours::COLOUR_ORANGE, WID_SGI_LOAD_GAME), set_toolbar_minimal_size(1), set_sprite_string_tip(SPR_IMG_SAVE, STR_INTRO_LOAD_GAME, STR_INTRO_TOOLTIP_LOAD_GAME), set_alignment(LEFT_CENTRED), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHIMGTEXTBTN, Colours::COLOUR_ORANGE, WID_SGI_HIGHSCORE), set_toolbar_minimal_size(1), set_sprite_string_tip(SPR_IMG_COMPANY_LEAGUE, STR_INTRO_HIGHSCORE, STR_INTRO_TOOLTIP_HIGHSCORE), set_alignment(LEFT_CENTRED), set_fill(1, 0),
            end_container(),

            // Multi player
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                nwidget_id(WidgetType::WWT_PUSHIMGTEXTBTN, Colours::COLOUR_ORANGE, WID_SGI_PLAY_NETWORK), set_toolbar_minimal_size(1), set_sprite_string_tip(SPR_IMG_COMPANY_GENERAL, STR_INTRO_MULTIPLAYER, STR_INTRO_TOOLTIP_MULTIPLAYER), set_alignment(LEFT_CENTRED), set_fill(1, 0),
            end_container(),

            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_SGI_BASESET_SELECTION),
                ncontainer(WidgetType::NWID_VERTICAL),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_SGI_BASESET), set_fill(1, 0),
                end_container(),
            end_container(),

            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_SGI_TRANSLATION_SELECTION),
                ncontainer(WidgetType::NWID_VERTICAL),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_SGI_TRANSLATION), set_fill(1, 0),
                end_container(),
            end_container(),

            // Other
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                nwidget_id(WidgetType::WWT_PUSHIMGTEXTBTN, Colours::COLOUR_ORANGE, WID_SGI_OPTIONS), set_toolbar_minimal_size(1), set_sprite_string_tip(SPR_IMG_SETTINGS, STR_INTRO_GAME_OPTIONS, STR_INTRO_TOOLTIP_GAME_OPTIONS), set_alignment(LEFT_CENTRED), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHIMGTEXTBTN, Colours::COLOUR_ORANGE, WID_SGI_CONTENT_DOWNLOAD), set_toolbar_minimal_size(1), set_sprite_string_tip(SPR_IMG_SHOW_VEHICLES, STR_INTRO_ONLINE_CONTENT, STR_INTRO_TOOLTIP_ONLINE_CONTENT), set_alignment(LEFT_CENTRED), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHIMGTEXTBTN, Colours::COLOUR_ORANGE, WID_SGI_EDIT_SCENARIO), set_toolbar_minimal_size(1), set_sprite_string_tip(SPR_IMG_SMALLMAP, STR_INTRO_SCENARIO_EDITOR, STR_INTRO_TOOLTIP_SCENARIO_EDITOR), set_alignment(LEFT_CENTRED), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHIMGTEXTBTN, Colours::COLOUR_ORANGE, WID_SGI_HELP), set_toolbar_minimal_size(1), set_sprite_string_tip(SPR_IMG_QUERY, STR_INTRO_HELP, STR_INTRO_TOOLTIP_HELP), set_alignment(LEFT_CENTRED), set_fill(1, 0),
            end_container(),

            ncontainer(WidgetType::NWID_VERTICAL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_SGI_EXIT), set_toolbar_minimal_size(1), set_string_tip(STR_INTRO_QUIT, STR_INTRO_TOOLTIP_QUIT),
            end_container(),
        end_container(),
    end_container(),
];

/// `_select_game_desc`.
pub(crate) static SELECT_GAME_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_SELECT_GAME,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::NoClose),
    NESTED_SELECT_GAME_WIDGETS,
);

/// `ShowSelectGameWindow`.
pub(crate) fn show_select_game_window() {
    new_window(
        &SELECT_GAME_DESC,
        |_| SelectGameWindow {
            intro_viewport_commands: WindowCell::new(Vec::new()),
            cur_viewport_command_index: Cell::new(usize::MAX),
            cur_viewport_command_time: Cell::new(0),
            mouse_idle_time: Cell::new(0),
            mouse_idle_pos: Cell::new(cursor().pos.get()),
        },
        |this, w| {
            w.create_nested_tree();
            w.finish_init_nested(WindowNumber::from_base(0));

            this.read_intro_game_viewport_commands();
        },
    );
}

/// `AskExitGameCallback`.
static ASK_EXIT_GAME: QueryCallback = QueryCallback(|_, confirmed| {
    if confirmed {
        transmit_exit_survey();
        set_exit_game(true);
    }
});

/// `AskExitGame`.
pub(crate) fn ask_exit_game() {
    show_query(
        get_encoded_string(STR_QUIT_CAPTION, &[]),
        get_encoded_string(STR_QUIT_ARE_YOU_SURE_YOU_WANT_TO_EXIT_OPENTTD, &[]),
        None,
        Some(QueryCallbackProc::Rust(&ASK_EXIT_GAME)),
        true,
    );
}

/// `AskExitToGameMenuCallback`.
static ASK_EXIT_TO_GAME_MENU: QueryCallback = QueryCallback(|_, confirmed| {
    if confirmed {
        set_switch_mode(SwitchMode::SM_MENU);
        clear_error_messages();
    }
});

/// `AskExitToGameMenu`.
pub(crate) fn ask_exit_to_game_menu() {
    let question = if game_mode() == GameMode::GM_EDITOR {
        STR_ABANDON_SCENARIO_QUERY
    } else {
        STR_ABANDON_GAME_QUERY
    };
    show_query(
        get_encoded_string(STR_ABANDON_GAME_CAPTION, &[]),
        get_encoded_string(question, &[]),
        None,
        Some(QueryCallbackProc::Rust(&ASK_EXIT_TO_GAME_MENU)),
        true,
    );
}
