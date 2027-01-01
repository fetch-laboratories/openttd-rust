/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `highscore_gui.cpp`: definition of the HighScore and EndGame windows.

use openttd_kernels::company_type::CompanyID;
use openttd_kernels::economy_type::SCORE_MAX;
use openttd_kernels::gfx_type::{
    Colours, Fill, FontSize, PixelColour, SpriteID, StringAlignment, TextColour, WindowKeyCodes,
};
use openttd_kernels::gui_api::{
    CmdPause, CommandCallback, CompanyRef, EventState, NWidgetPart, PAL_NONE, PC_BLACK, Point,
    PostedCommand, Rect, RustWindowDesc, SPR_HIGHSCORE_CHART_BEGIN, SPR_TYCOON_IMG1_BEGIN,
    SPR_TYCOON_IMG2_BEGIN, SettingsProfile, TextStyle, WidgetID, WidgetType, WindowClass,
    WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    close_window_by_class, draw_sprite, draw_string, draw_string_multi_line,
    end_game_get_performance_title_from_value, exit_game, game_mode, get_height, get_highscore,
    get_sprite_size, get_string, gfx_fill_rect, gui_zoom, hide_vital_windows, local_company,
    mark_whole_screen_dirty, network_dedicated, networking, new_window, pause_mode, resize_window,
    save_high_score_value, save_high_score_value_network, screen_size,
};
use openttd_kernels::openttd::{GameMode, PauseMode, PauseModes};
use openttd_kernels::services_assert::shared;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_HIGHSCORE_COMPANY_ACHIEVES_STATUS, STR_HIGHSCORE_POSITION,
    STR_HIGHSCORE_PRESIDENT_OF_COMPANY_ACHIEVES_STATUS, STR_HIGHSCORE_STATS,
    STR_HIGHSCORE_TOP_COMPANIES, STR_JUST_BIG_RAW_STRING,
};
use openttd_kernels::widget::part_functions::{end_container, nwidget_id, set_resize};
use openttd_kernels::widgets::WID_H_BACKGROUND;
use openttd_kernels::zoom_func::scale_sprite_trad;
use std::cell::Cell;

#[rustfmt::skip]
const NESTED_HIGHSCORE_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_H_BACKGROUND), set_resize(1, 1), end_container(),
];

/// `_highscore_desc`.
pub(crate) static HIGHSCORE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_HIGHSCORE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_HIGHSCORE_WIDGETS,
);

/// `_endgame_desc`.
pub(crate) static ENDSCREEN_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_ENDSCREEN,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_HIGHSCORE_WIDGETS,
);

/// Shared state and helpers of `EndGameHighScoreBaseWindow`.
struct EndGameHighScoreBase {
    background_img: Cell<SpriteID>,
    rank: Cell<i8>,
}

impl EndGameHighScoreBase {
    /// Default-initialized base state.
    const fn new() -> Self {
        Self {
            background_img: Cell::new(0),
            rank: Cell::new(0),
        }
    }

    /// `EndGameHighScoreBaseWindow(desc)` constructor body.
    fn init(w: WindowRef) {
        w.init_nested(WindowNumber::from_base(0));
        w.reset_flag(WindowFlag::WhiteBorder);
        let (screen_width, screen_height) = screen_size();
        resize_window(
            w,
            screen_width - w.width(),
            screen_height - w.height(),
            true,
            true,
        );
    }

    /// Always draw a maximized window and within it the centered background (`SetupHighScoreEndWindow`).
    fn setup_high_score_end_window(&self, w: WindowRef) {
        let (screen_width, screen_height) = screen_size();
        // Resize window to "full-screen".
        if w.width() != screen_width || w.height() != screen_height {
            resize_window(
                w,
                screen_width - w.width(),
                screen_height - w.height(),
                true,
                true,
            );
        }

        w.draw_widgets();

        // Fill with the appropriate background colour instead of leaving default window colour
        gfx_fill_rect(
            Rect {
                left: 0,
                top: 0,
                right: w.width(),
                bottom: w.height(),
            },
            Fill::Opaque(PixelColour { p: 105 }),
        );

        // Standard background slices are 50 pixels high, but it's designed
        // for 480 pixels total. 96% of 500 is 480.
        let zoom = gui_zoom();
        let background_img = self.background_img.get();
        let (dim, _) = get_sprite_size(background_img, zoom);
        let total_height = dim.height * 96 / 10;
        let pt = Self::get_top_left(dim.width.cast_signed(), total_height.cast_signed());

        // Original graphics contain some transparency, which assumes a black background.
        gfx_fill_rect(
            Rect {
                left: pt.x,
                top: pt.y,
                right: pt.x + dim.width.cast_signed() - 1,
                bottom: pt.y + total_height.cast_signed() - 1,
            },
            Fill::Opaque(PC_BLACK),
        );

        // Center Highscore/Endscreen background
        for i in 0..10_u32 {
            // the image is split into 10 50px high parts
            draw_sprite(
                background_img + i,
                PAL_NONE,
                pt.x,
                pt.y + (i * dim.height).cast_signed(),
                None,
                zoom,
            );
        }
    }

    /// Return the coordinate of the screen such that a window of 640x480 is centered at the screen (`GetTopLeft`).
    fn get_top_left(x: i32, y: i32) -> Point {
        let (screen_width, screen_height) = screen_size();
        Point {
            x: 0.max((screen_width / 2) - (x / 2)),
            y: 0.max((screen_height / 2) - (y / 2)),
        }
    }

    /// `EndGameHighScoreBaseWindow::OnKeyPress`.
    fn on_key_press(w: WindowRef, keycode: u16) -> EventState {
        // All keys are 'handled' by this window but we want to make
        // sure that 'quit' still works correctly. Not handling the
        // quit key is enough so the main toolbar can handle it.
        if crate::main_gui::is_quit_key(keycode) {
            return EventState::ES_NOT_HANDLED;
        }

        if keycode == WindowKeyCodes::WKC_RETURN.to_underlying()
            || keycode == WindowKeyCodes::WKC_ESC.to_underlying()
            || keycode == WindowKeyCodes::WKC_SPACE.to_underlying()
        {
            // Keys for telling we want to go on
            w.close(0);
            EventState::ES_HANDLED
        } else {
            // We want to handle all keys; we don't want windows in
            // the background to open. Especially the ones that do
            // locate themselves based on the status-/toolbars.
            EventState::ES_HANDLED
        }
    }
}

/// End game window shown at the end of the game (`EndGameWindow`).
struct EndGameWindow {
    base: EndGameHighScoreBase,
}

impl EndGameWindow {
    /// Open `EndGameWindow` (`new EndGameWindow(_endgame_desc)`).
    fn open() -> WindowRef {
        new_window(
            &ENDSCREEN_DESC,
            |_| Self {
                base: EndGameHighScoreBase::new(),
            },
            |this, w| {
                EndGameHighScoreBase::init(w);

                // Pause in single-player to have a look at the highscore at your own leisure
                if !networking() {
                    let _ = CmdPause {
                        mode: PauseMode::Normal,
                        pause: true,
                    }
                    .post(StringID::from_base(0), CommandCallback::NONE);
                }

                this.base.background_img.set(SPR_TYCOON_IMG1_BEGIN);

                if local_company(shared()) != CompanyID::COMPANY_SPECTATOR {
                    let c = CompanyRef::from_valid_id(local_company(shared()))
                        .expect("non-spectator local company is valid");
                    if c.old_economy(0).performance_history() == i32::from(SCORE_MAX) {
                        this.base.background_img.set(SPR_TYCOON_IMG2_BEGIN);
                    }
                }

                // In a network game show the endscores of the custom difficulty 'network' which is
                // a TOP5 of that game, and not an all-time TOP5.
                if networking() {
                    w.set_window_number(WindowNumber::from_base(i32::from(
                        SettingsProfile::SP_MULTIPLAYER.to_underlying(),
                    )));
                    this.base.rank.set(save_high_score_value_network());
                } else {
                    // in singleplayer mode _local_company is always valid
                    let c = CompanyRef::from_valid_id(local_company(shared()))
                        .expect("local company is valid in singleplayer");
                    w.set_window_number(WindowNumber::from_base(i32::from(
                        SettingsProfile::SP_CUSTOM.to_underlying(),
                    )));
                    this.base.rank.set(save_high_score_value(c));
                }

                mark_whole_screen_dirty();
            },
        )
    }
}

impl WindowHandler for EndGameWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        if !networking() {
            let _ = CmdPause {
                mode: PauseMode::Normal,
                pause: false,
            }
            .post(StringID::from_base(0), CommandCallback::NONE); // unpause
        }
        if game_mode() != GameMode::GM_MENU && !exit_game() {
            show_highscore_table(w.window_number().base(), self.base.rank.get());
        }
        w.base_close();
    }

    fn on_paint(&self, w: WindowRef) {
        self.base.setup_high_score_end_window(w);
        let pt = EndGameHighScoreBase::get_top_left(scale_sprite_trad(640), scale_sprite_trad(480));

        let Some(c) = CompanyRef::from_valid_id(local_company(shared())) else {
            return;
        };

        let title = end_game_get_performance_title_from_value(
            c.old_economy(0).performance_history().cast_unsigned(),
        );
        let style = TextStyle {
            align: StringAlignment::SA_CENTER,
            ..TextStyle::DEFAULT
        };

        // We need to get performance from last year because the image is shown
        // at the start of the new year when these things have already been copied
        if self.base.background_img.get() == SPR_TYCOON_IMG2_BEGIN {
            // Tycoon of the century \o/
            draw_string_multi_line(
                Rect {
                    left: pt.x + scale_sprite_trad(15),
                    right: pt.x + scale_sprite_trad(640) - scale_sprite_trad(25),
                    top: pt.y + scale_sprite_trad(90),
                    bottom: pt.y + scale_sprite_trad(160),
                },
                &get_string(
                    STR_HIGHSCORE_PRESIDENT_OF_COMPANY_ACHIEVES_STATUS,
                    [
                        StringParameterData::Integer(u64::from(c.index().base())),
                        StringParameterData::Integer(u64::from(c.index().base())),
                        StringParameterData::Integer(u64::from(title.base())),
                    ],
                ),
                style,
            );
        } else {
            draw_string_multi_line(
                Rect {
                    left: pt.x + scale_sprite_trad(36),
                    right: pt.x + scale_sprite_trad(640),
                    top: pt.y + scale_sprite_trad(140),
                    bottom: pt.y + scale_sprite_trad(206),
                },
                &get_string(
                    STR_HIGHSCORE_COMPANY_ACHIEVES_STATUS,
                    [
                        StringParameterData::Integer(u64::from(c.index().base())),
                        StringParameterData::Integer(u64::from(title.base())),
                    ],
                ),
                style,
            );
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, _widget: WidgetID, _click_count: i32) {
        w.close(0);
    }

    fn on_key_press(&self, w: WindowRef, _key: u32, keycode: u16) -> EventState {
        EndGameHighScoreBase::on_key_press(w, keycode)
    }
}

/// `HighScoreWindow`.
struct HighScoreWindow {
    base: EndGameHighScoreBase,
    /// True if the game was paused by the player when the highscore window was opened.
    game_paused_by_player: Cell<bool>,
}

impl HighScoreWindow {
    /// Open `HighScoreWindow` (`new HighScoreWindow(_highscore_desc, difficulty, ranking)`).
    fn open(difficulty: i32, ranking: i8) -> WindowRef {
        new_window(
            &HIGHSCORE_DESC,
            |_| Self {
                base: EndGameHighScoreBase::new(),
                game_paused_by_player: Cell::new(false),
            },
            |this, w| {
                EndGameHighScoreBase::init(w);

                // pause game to show the chart
                let paused_by_player = pause_mode() == PauseModes::from_element(PauseMode::Normal);
                this.game_paused_by_player.set(paused_by_player);
                if !networking() && !paused_by_player {
                    let _ = CmdPause {
                        mode: PauseMode::Normal,
                        pause: true,
                    }
                    .post(StringID::from_base(0), CommandCallback::NONE);
                }

                // Close all always on-top windows to get a clean screen
                if game_mode() != GameMode::GM_MENU {
                    hide_vital_windows();
                }

                mark_whole_screen_dirty();
                w.set_window_number(WindowNumber::from_base(difficulty)); // show highscore chart for difficulty...
                this.base.background_img.set(SPR_HIGHSCORE_CHART_BEGIN); // which background to show
                this.base.rank.set(ranking);
            },
        )
    }
}

impl WindowHandler for HighScoreWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        if game_mode() != GameMode::GM_MENU && !exit_game() {
            crate::main_gui::show_vital_windows();
        }

        if !networking() && !self.game_paused_by_player.get() {
            let _ = CmdPause {
                mode: PauseMode::Normal,
                pause: false,
            }
            .post(StringID::from_base(0), CommandCallback::NONE); // unpause
        }

        w.base_close();
    }

    fn on_paint(&self, w: WindowRef) {
        self.base.setup_high_score_end_window(w);
        let pt = EndGameHighScoreBase::get_top_left(scale_sprite_trad(640), scale_sprite_trad(480));

        // Draw the title.
        draw_string_multi_line(
            Rect {
                left: pt.x + scale_sprite_trad(70),
                right: pt.x + scale_sprite_trad(570),
                top: pt.y,
                bottom: pt.y + scale_sprite_trad(140),
            },
            &get_string(STR_HIGHSCORE_TOP_COMPANIES, []),
            TextStyle {
                align: StringAlignment::SA_CENTER,
                ..TextStyle::DEFAULT
            },
        );

        let difficulty = w.window_number().base().cast_unsigned() as usize;

        // Draw Highscore peepz
        for i in 0..5_u8 {
            let hs = get_highscore(difficulty, usize::from(i));

            draw_string(
                pt.x + scale_sprite_trad(40),
                pt.x + scale_sprite_trad(600),
                pt.y + scale_sprite_trad(140 + i32::from(i) * 55),
                &get_string(
                    STR_HIGHSCORE_POSITION,
                    [StringParameterData::Integer(u64::from(i) + 1)],
                ),
                TextStyle::DEFAULT,
            );

            if !hs.name.is_empty() {
                let colour = if self.base.rank.get() == i.cast_signed() {
                    TextColour::TC_RED
                } else {
                    TextColour::TC_BLACK
                }; // draw new highscore in red
                let style = TextStyle {
                    colour,
                    ..TextStyle::DEFAULT
                };

                draw_string(
                    pt.x + scale_sprite_trad(71),
                    pt.x + scale_sprite_trad(569),
                    pt.y + scale_sprite_trad(140 + i32::from(i) * 55),
                    &get_string(
                        STR_JUST_BIG_RAW_STRING,
                        [StringParameterData::String(&hs.name)],
                    ),
                    style,
                );
                draw_string(
                    pt.x + scale_sprite_trad(71),
                    pt.x + scale_sprite_trad(569),
                    pt.y + scale_sprite_trad(140)
                        + get_height(FontSize::FS_LARGE)
                        + scale_sprite_trad(i32::from(i) * 55),
                    &get_string(
                        STR_HIGHSCORE_STATS,
                        [
                            StringParameterData::Integer(u64::from(hs.title.base())),
                            StringParameterData::Integer(u64::from(hs.score)),
                        ],
                    ),
                    style,
                );
            }
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, _widget: WidgetID, _click_count: i32) {
        w.close(0);
    }

    fn on_key_press(&self, w: WindowRef, _key: u32, keycode: u16) -> EventState {
        EndGameHighScoreBase::on_key_press(w, keycode)
    }
}

/// `ShowHighscoreTable`: show the highscore table for a given difficulty. When called from
/// endgame, `ranking` is set to the top-5 element that was newly added and is thus highlighted.
pub(crate) fn show_highscore_table(difficulty: i32, ranking: i8) {
    close_window_by_class(WindowClass::WC_HIGHSCORE, 0);
    HighScoreWindow::open(difficulty, ranking);
}

/// `ShowEndGameChart`: show the endgame victory screen in 2050. Update the new highscore
/// if it was high enough.
pub(crate) fn show_end_game_chart() {
    // Dedicated server doesn't need the highscore window and neither does -v null.
    if network_dedicated() || (!networking() && !CompanyRef::is_valid_id(local_company(shared()))) {
        return;
    }

    hide_vital_windows();
    close_window_by_class(WindowClass::WC_ENDSCREEN, 0);
    EndGameWindow::open();
}
