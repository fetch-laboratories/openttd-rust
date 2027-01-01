/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for the music playback (`music_gui.cpp`): `MusicTrackSelectionWindow` and `MusicWindow`.

use crate::rail_gui::pip;
use crate::settings_gui::game_options::show_music_set_drop_down_list;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, Fill, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    BaseSetKind, Dimension, NUM_SONGS_AVAILABLE, NUM_SONGS_PLAYLIST, NWidContainerFlag,
    NWidContainerFlags, NWidgetPart, PC_BLACK, PlaylistChoices, Point, Rect, RustWindowDesc,
    SPR_IMG_PLAY_MUSIC, SPR_IMG_PLAY_MUSIC_RTL, SPR_IMG_SKIP_TO_NEXT, SPR_IMG_SKIP_TO_PREV,
    SPR_IMG_STOP_MUSIC, Slider, TextStyle, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    allocate_window_desc_front, change_music_set, change_playlist, click_slider_widget,
    current_song, current_text_dir, draw_slider_widget, draw_string_in, game_mode, get_height,
    get_param_max_digits, get_string, get_string_bounding_box, gfx_fill_rect, is_playing,
    is_shuffle, maxdim, music_driver, music_next, music_play, music_prev, music_shuffle,
    music_stop, music_unshuffle, new_window, playlist_add, playlist_clear, playlist_remove,
    set_effect_volume, set_window_classes_dirty, settings_client, used_base_set,
    used_music_set_num_available, widget_dimensions, with_active_playlist, with_music_set,
};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_MUSIC_EFFECTS_VOLUME, STR_MUSIC_JAZZ_JUKEBOX_CAPTION, STR_MUSIC_MUSIC_VOLUME,
    STR_MUSIC_PLAYLIST_ALL, STR_MUSIC_PLAYLIST_CUSTOM_1, STR_MUSIC_PLAYLIST_CUSTOM_2,
    STR_MUSIC_PLAYLIST_EZY_STREET, STR_MUSIC_PLAYLIST_NEW_STYLE, STR_MUSIC_PLAYLIST_OLD_STYLE,
    STR_MUSIC_PROGRAM, STR_MUSIC_SHUFFLE, STR_MUSIC_TITLE_NAME, STR_MUSIC_TITLE_NOMUSIC,
    STR_MUSIC_TITLE_NONE, STR_MUSIC_TOOLTIP_DRAG_SLIDERS_TO_SET_MUSIC,
    STR_MUSIC_TOOLTIP_SELECT_ALL_TRACKS_PROGRAM, STR_MUSIC_TOOLTIP_SELECT_CUSTOM_1_USER_DEFINED,
    STR_MUSIC_TOOLTIP_SELECT_CUSTOM_2_USER_DEFINED, STR_MUSIC_TOOLTIP_SELECT_EZY_STREET_STYLE,
    STR_MUSIC_TOOLTIP_SELECT_NEW_STYLE_MUSIC, STR_MUSIC_TOOLTIP_SELECT_OLD_STYLE_MUSIC,
    STR_MUSIC_TOOLTIP_SHOW_MUSIC_TRACK_SELECTION,
    STR_MUSIC_TOOLTIP_SKIP_TO_NEXT_TRACK_IN_SELECTION, STR_MUSIC_TOOLTIP_SKIP_TO_PREVIOUS_TRACK,
    STR_MUSIC_TOOLTIP_START_PLAYING_MUSIC, STR_MUSIC_TOOLTIP_STOP_PLAYING_MUSIC,
    STR_MUSIC_TOOLTIP_TOGGLE_PROGRAM_SHUFFLE, STR_MUSIC_TRACK, STR_MUSIC_TRACK_DIGIT,
    STR_MUSIC_TRACK_NONE, STR_MUSIC_XTITLE, STR_NULL, STR_PLAYLIST_CHANGE_SET, STR_PLAYLIST_CLEAR,
    STR_PLAYLIST_MUSIC_SELECTION_SETNAME, STR_PLAYLIST_PROGRAM, STR_PLAYLIST_TOOLTIP_CHANGE_SET,
    STR_PLAYLIST_TOOLTIP_CLEAR_CURRENT_PROGRAM_CUSTOM1, STR_PLAYLIST_TOOLTIP_CLICK_TO_ADD_TRACK,
    STR_PLAYLIST_TOOLTIP_CLICK_TO_REMOVE_TRACK, STR_PLAYLIST_TRACK_INDEX, STR_PLAYLIST_TRACK_NAME,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill, set_minimal_size,
    set_minimal_text_lines, set_padding_rect, set_pip, set_pip_ratio, set_sprite_tip,
    set_string_tip, set_tool_tip, set_toolbar_minimal_size,
};
use openttd_kernels::widgets::{
    WID_M_ALL, WID_M_BACKGROUND, WID_M_CUSTOM1, WID_M_CUSTOM2, WID_M_EFFECT_VOL, WID_M_EZY,
    WID_M_MUSIC_VOL, WID_M_NEW, WID_M_NEXT, WID_M_OLD, WID_M_PLAY, WID_M_PREV, WID_M_PROGRAMME,
    WID_M_SHUFFLE, WID_M_SLIDERS, WID_M_STOP, WID_M_TRACK, WID_M_TRACK_NAME, WID_M_TRACK_NR,
    WID_M_TRACK_TITLE, WID_MTS_ALL, WID_MTS_CAPTION, WID_MTS_CLEAR, WID_MTS_CUSTOM1,
    WID_MTS_CUSTOM2, WID_MTS_EZY, WID_MTS_LIST_LEFT, WID_MTS_LIST_RIGHT, WID_MTS_MUSICSET,
    WID_MTS_NEW, WID_MTS_OLD, WID_MTS_PLAYLIST,
};

/// An integer as a parameter of a string.
fn int_param(value: i64) -> StringParameterData<'static> {
    StringParameterData::Integer(value.cast_unsigned())
}

/// A `StringID` as a parameter of a string.
fn str_param(id: StringID) -> StringParameterData<'static> {
    StringParameterData::Integer(id.base().into())
}

/// `MusicTrackSelectionWindow`.
struct MusicTrackSelectionWindow;

impl WindowHandler for MusicTrackSelectionWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_MTS_PLAYLIST => {
                let playlist = u32::from(settings_client().music.playlist.get());
                get_string(
                    STR_PLAYLIST_PROGRAM,
                    [str_param(StringID::from_base(
                        STR_MUSIC_PLAYLIST_ALL.base().wrapping_add(playlist),
                    ))],
                )
            }

            WID_MTS_CAPTION => {
                let name = used_base_set(BaseSetKind::MUSIC)
                    .expect("used music set exists")
                    .name();
                get_string(
                    STR_PLAYLIST_MUSIC_SELECTION_SETNAME,
                    [StringParameterData::String(name)],
                )
            }

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    /// Some data on this window has become invalid.
    ///
    /// `gui_scope` tells whether the call is done from GUI scope; GUI-only work may not run when
    /// not in GUI scope (see `InvalidateWindowData`).
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        // You may not do everything when not in GUI scope; wait for the GUI-scope pass.
        if !gui_scope {
            return;
        }
        let playlist = settings_client().music.playlist.get();
        for i in 0..6_u8 {
            w.set_widget_lowered_state(WID_MTS_ALL + WidgetID::from(i), i == playlist);
        }
        w.set_widget_disabled_state(WID_MTS_CLEAR, playlist <= 3);

        if data == 1 {
            w.re_init(0, 0, false);
        } else {
            w.set_dirty();
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "NUM_SONGS_AVAILABLE.max(NUM_SONGS_PLAYLIST) is 32, which fits in u32"
    )]
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        match widget {
            WID_MTS_PLAYLIST => {
                let mut d = Dimension {
                    width: 0,
                    height: 0,
                };

                for i in 0..6_u32 {
                    let s = get_string(
                        STR_PLAYLIST_PROGRAM,
                        [str_param(StringID::from_base(
                            STR_MUSIC_PLAYLIST_ALL.base().wrapping_add(i),
                        ))],
                    );
                    d = maxdim(d, get_string_bounding_box(&s, FontSize::FS_NORMAL));
                }
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_MTS_LIST_LEFT | WID_MTS_LIST_RIGHT => {
                let mut d = Dimension {
                    width: 0,
                    height: 0,
                };

                with_music_set(|songs| {
                    for song in songs {
                        let s = get_string(
                            STR_PLAYLIST_TRACK_NAME,
                            [
                                int_param(i64::from(song.song.tracknr)),
                                int_param(2),
                                StringParameterData::String(song.song.songname.as_slice()),
                            ],
                        );
                        d = maxdim(d, get_string_bounding_box(&s, FontSize::FS_NORMAL));
                    }
                });
                d.height = d
                    .height
                    .wrapping_mul(NUM_SONGS_AVAILABLE.max(NUM_SONGS_PLAYLIST) as u32);

                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            _ => {}
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        let scaled = widget_dimensions();
        match widget {
            WID_MTS_LIST_LEFT => {
                gfx_fill_rect(r.shrink(scaled.bevel), Fill::Opaque(PC_BLACK));

                let mut tr = r.shrink(scaled.framerect);
                let step = get_height(FontSize::FS_SMALL);
                with_music_set(|songs| {
                    for song in songs {
                        let s = get_string(
                            STR_PLAYLIST_TRACK_NAME,
                            [
                                int_param(i64::from(song.song.tracknr)),
                                int_param(2),
                                StringParameterData::String(song.song.songname.as_slice()),
                            ],
                        );
                        draw_string_in(tr, &s, TextStyle::DEFAULT);
                        tr.top = tr.top.wrapping_add(step);
                    }
                });
            }

            WID_MTS_LIST_RIGHT => {
                gfx_fill_rect(r.shrink(scaled.bevel), Fill::Opaque(PC_BLACK));

                let mut tr = r.shrink(scaled.framerect);
                let step = get_height(FontSize::FS_SMALL);
                with_active_playlist(|songs| {
                    for song in songs {
                        let s = get_string(
                            STR_PLAYLIST_TRACK_NAME,
                            [
                                int_param(i64::from(song.song.tracknr)),
                                int_param(2),
                                StringParameterData::String(song.song.songname.as_slice()),
                            ],
                        );
                        draw_string_in(tr, &s, TextStyle::DEFAULT);
                        tr.top = tr.top.wrapping_add(step);
                    }
                });
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "widget - WID_MTS_ALL is in 0..=5; negative or INT_MAX row fails the bounds check in playlist_{add,remove}"
    )]
    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_MTS_LIST_LEFT => {
                // add to playlist
                let y = w.get_row_from_widget(
                    pt.y,
                    widget,
                    i32::from(widget_dimensions().framerect.top),
                    get_height(FontSize::FS_SMALL),
                );
                playlist_add(y as isize as usize);
            }

            WID_MTS_LIST_RIGHT => {
                // remove from playlist
                let y = w.get_row_from_widget(
                    pt.y,
                    widget,
                    i32::from(widget_dimensions().framerect.top),
                    get_height(FontSize::FS_SMALL),
                );
                playlist_remove(y as isize as usize);
            }

            WID_MTS_MUSICSET => {
                show_music_set_drop_down_list(w, widget);
            }

            WID_MTS_CLEAR => {
                // clear
                playlist_clear();
            }

            WID_MTS_ALL | WID_MTS_OLD | WID_MTS_NEW | WID_MTS_EZY | WID_MTS_CUSTOM1
            | WID_MTS_CUSTOM2 => {
                // set playlist
                change_playlist(PlaylistChoices::from_underlying(
                    (widget - WID_MTS_ALL) as u8,
                ));
            }

            _ => {}
        }
    }

    fn on_dropdown_select(&self, _w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        match widget {
            WID_MTS_MUSICSET => change_music_set(index),
            _ => not_reached(),
        }
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_MUSIC_TRACK_SELECTION_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_MTS_CAPTION),
        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_MTS_MUSICSET), set_string_tip(STR_PLAYLIST_CHANGE_SET, STR_PLAYLIST_TOOLTIP_CHANGE_SET),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(2, 4, 2),
            // Left panel.
            ncontainer(WidgetType::NWID_VERTICAL),
                nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_fill(1, 0), set_string_tip(STR_PLAYLIST_TRACK_INDEX, STR_NULL),
                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_MTS_LIST_LEFT), set_fill(1, 1), set_minimal_size(180, 194), set_tool_tip(STR_PLAYLIST_TOOLTIP_CLICK_TO_ADD_TRACK), end_container(),
                ncontainer(WidgetType::NWID_SPACER), set_fill(1, 0), set_minimal_size(0, 2),
            end_container(),
            // Middle buttons.
            ncontainer(WidgetType::NWID_VERTICAL),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(60, 30), // Space above the first button from the title bar.
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_MTS_ALL), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_ALL, STR_MUSIC_TOOLTIP_SELECT_ALL_TRACKS_PROGRAM),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_MTS_OLD), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_OLD_STYLE, STR_MUSIC_TOOLTIP_SELECT_OLD_STYLE_MUSIC),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_MTS_NEW), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_NEW_STYLE, STR_MUSIC_TOOLTIP_SELECT_NEW_STYLE_MUSIC),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_MTS_EZY), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_EZY_STREET, STR_MUSIC_TOOLTIP_SELECT_EZY_STREET_STYLE),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_MTS_CUSTOM1), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_CUSTOM_1, STR_MUSIC_TOOLTIP_SELECT_CUSTOM_1_USER_DEFINED),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_MTS_CUSTOM2), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_CUSTOM_2, STR_MUSIC_TOOLTIP_SELECT_CUSTOM_2_USER_DEFINED),
                ncontainer(WidgetType::NWID_SPACER), set_minimal_size(0, 16), // Space above 'clear' button
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_MTS_CLEAR), set_fill(1, 0), set_string_tip(STR_PLAYLIST_CLEAR, STR_PLAYLIST_TOOLTIP_CLEAR_CURRENT_PROGRAM_CUSTOM1),
                ncontainer(WidgetType::NWID_SPACER), set_fill(0, 1),
            end_container(),
            // Right panel.
            ncontainer(WidgetType::NWID_VERTICAL),
                nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_MTS_PLAYLIST), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_MTS_LIST_RIGHT), set_fill(1, 1), set_minimal_size(180, 194), set_tool_tip(STR_PLAYLIST_TOOLTIP_CLICK_TO_REMOVE_TRACK), end_container(),
                ncontainer(WidgetType::NWID_SPACER), set_fill(1, 0), set_minimal_size(0, 2),
            end_container(),
        end_container(),
    end_container(),
];

/// `_music_track_selection_desc`.
pub(crate) static MUSIC_TRACK_SELECTION_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_MUSIC_TRACK_SELECTION,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_MUSIC_TRACK_SELECTION_WIDGETS,
);

/// `ShowMusicTrackSelection`: open the music track selection window.
fn show_music_track_selection() {
    allocate_window_desc_front(
        &MUSIC_TRACK_SELECTION_DESC,
        WindowNumber::from_base(0),
        |number| {
            new_window(
                &MUSIC_TRACK_SELECTION_DESC,
                |_| MusicTrackSelectionWindow,
                |_, w| {
                    w.init_nested(number);
                    w.lower_widget(WID_MTS_LIST_LEFT);
                    w.lower_widget(WID_MTS_LIST_RIGHT);
                    let playlist = settings_client().music.playlist.get();
                    w.set_widget_disabled_state(WID_MTS_CLEAR, playlist <= 3);
                    w.lower_widget(WID_MTS_ALL + WidgetID::from(playlist));
                },
            )
        },
    );
}

/// `MusicWindow`.
struct MusicWindow;

impl MusicWindow {
    /// `MusicWindow::UpdateDisabledButtons`: update disabled states for transport and playlist
    /// buttons.
    fn update_disabled_buttons(w: WindowRef) {
        let no_music = used_music_set_num_available() == 0;
        let in_menu = game_mode() == GameMode::GM_MENU;

        // Disable stop and play if there is no music.
        for wid in [WID_M_STOP, WID_M_PLAY] {
            w.set_widget_disabled_state(wid, no_music);
        }
        // Disable most music control widgets if there is no music, or we are in the intro menu.
        for wid in [
            WID_M_PREV,
            WID_M_NEXT,
            WID_M_SHUFFLE,
            WID_M_ALL,
            WID_M_OLD,
            WID_M_NEW,
            WID_M_EZY,
            WID_M_CUSTOM1,
            WID_M_CUSTOM2,
        ] {
            w.set_widget_disabled_state(wid, no_music || in_menu);
        }
        // Also disable programme button in the intro menu (not in game; it is desirable to allow change of music set.)
        w.set_widget_disabled_state(WID_M_PROGRAMME, in_menu);
    }
}

impl WindowHandler for MusicWindow {
    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        match widget {
            // Make sure that WID_M_SHUFFLE and WID_M_PROGRAMME have the same size.
            // This can't be done by using NWidContainerFlag::EqualSize as the WID_M_INFO is
            // between those widgets and of different size.
            WID_M_SHUFFLE | WID_M_PROGRAMME => {
                let mut d = maxdim(
                    get_string_bounding_box(
                        &get_string(STR_MUSIC_PROGRAM, []),
                        FontSize::FS_NORMAL,
                    ),
                    get_string_bounding_box(
                        &get_string(STR_MUSIC_SHUFFLE, []),
                        FontSize::FS_NORMAL,
                    ),
                );
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_M_TRACK_NR => {
                let mut d = get_string_bounding_box(
                    &get_string(STR_MUSIC_TRACK_NONE, []),
                    FontSize::FS_NORMAL,
                );
                let max_digit = get_string(
                    STR_MUSIC_TRACK_DIGIT,
                    [
                        StringParameterData::Integer(get_param_max_digits(2, FontSize::FS_SMALL)),
                        int_param(2),
                    ],
                );
                d = maxdim(d, get_string_bounding_box(&max_digit, FontSize::FS_NORMAL));
                d.width = d.width.wrapping_add(padding.width);
                d.height = d
                    .height
                    .wrapping_add(padding.height)
                    .wrapping_add(u32::from(widget_dimensions().fullbevel.bottom));
                size.size = maxdim(size.size, d);
            }

            WID_M_TRACK_NAME => {
                let mut d = get_string_bounding_box(
                    &get_string(STR_MUSIC_TITLE_NONE, []),
                    FontSize::FS_NORMAL,
                );
                with_music_set(|songs| {
                    for song in songs {
                        let s = get_string(
                            STR_MUSIC_TITLE_NAME,
                            [StringParameterData::String(song.song.songname.as_slice())],
                        );
                        d = maxdim(d, get_string_bounding_box(&s, FontSize::FS_NORMAL));
                    }
                });
                d.width = d.width.wrapping_add(padding.width);
                d.height = d
                    .height
                    .wrapping_add(padding.height)
                    .wrapping_add(u32::from(widget_dimensions().fullbevel.bottom));
                size.size = maxdim(size.size, d);
            }

            // Hack-ish: set the proper widget data; only needs to be done once
            // per (Re)Init as that's the only time the language changes.
            WID_M_PREV => w.core_widget(WID_M_PREV).set_sprite(
                if current_text_dir() == TextDirection::TD_RTL {
                    SPR_IMG_SKIP_TO_NEXT
                } else {
                    SPR_IMG_SKIP_TO_PREV
                },
            ),
            WID_M_NEXT => w.core_widget(WID_M_NEXT).set_sprite(
                if current_text_dir() == TextDirection::TD_RTL {
                    SPR_IMG_SKIP_TO_PREV
                } else {
                    SPR_IMG_SKIP_TO_NEXT
                },
            ),
            WID_M_PLAY => w.core_widget(WID_M_PLAY).set_sprite(
                if current_text_dir() == TextDirection::TD_RTL {
                    SPR_IMG_PLAY_MUSIC_RTL
                } else {
                    SPR_IMG_PLAY_MUSIC
                },
            ),

            _ => {}
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        let scaled = widget_dimensions();
        match widget {
            WID_M_TRACK_NR => {
                gfx_fill_rect(r.shrink(scaled.bevel), Fill::Opaque(PC_BLACK));
                if used_music_set_num_available() == 0 {
                    return;
                }
                let ir = r.shrink(scaled.framerect);
                let text = if is_playing() {
                    get_string(
                        STR_MUSIC_TRACK_DIGIT,
                        [
                            int_param(i64::from(current_song().song.tracknr)),
                            int_param(2),
                        ],
                    )
                } else {
                    get_string(STR_MUSIC_TRACK_NONE, [])
                };
                draw_string_in(
                    ir,
                    &text,
                    TextStyle {
                        colour: TextColour::TC_FROMSTRING,
                        align: StringAlignment::SA_HOR_CENTER,
                        underline: false,
                        fontsize: FontSize::FS_NORMAL,
                    },
                );
            }

            WID_M_TRACK_NAME => {
                gfx_fill_rect(r.shrink(scaled.bevel), Fill::Opaque(PC_BLACK));
                let ir = r.shrink(scaled.framerect);

                let entry = current_song();
                let text = if used_music_set_num_available() == 0 {
                    get_string(STR_MUSIC_TITLE_NOMUSIC, [])
                } else if is_playing() {
                    get_string(
                        STR_MUSIC_TITLE_NAME,
                        [StringParameterData::String(entry.song.songname.as_slice())],
                    )
                } else {
                    get_string(STR_MUSIC_TITLE_NONE, [])
                };
                draw_string_in(
                    ir,
                    &text,
                    TextStyle {
                        colour: TextColour::TC_FROMSTRING,
                        align: StringAlignment::SA_HOR_CENTER,
                        underline: false,
                        fontsize: FontSize::FS_NORMAL,
                    },
                );
            }

            WID_M_MUSIC_VOL => {
                draw_slider_widget(
                    &Slider {
                        r,
                        min_value: 0,
                        max_value: i32::from(i8::MAX),
                        nmarks: 0,
                        value: i32::from(settings_client().music.music_vol.get()),
                        text_colour: TextColour::TC_BLACK,
                        wedge_colour: Colours::COLOUR_GREY,
                        handle_colour: Colours::COLOUR_GREY,
                    },
                    None,
                );
            }

            WID_M_EFFECT_VOL => {
                draw_slider_widget(
                    &Slider {
                        r,
                        min_value: 0,
                        max_value: i32::from(i8::MAX),
                        nmarks: 0,
                        value: i32::from(settings_client().music.effect_vol.get()),
                        text_colour: TextColour::TC_BLACK,
                        wedge_colour: Colours::COLOUR_GREY,
                        handle_colour: Colours::COLOUR_GREY,
                    },
                    None,
                );
            }

            _ => {}
        }
    }

    /// Some data on this window has become invalid.
    ///
    /// `gui_scope` tells whether the call is done from GUI scope; GUI-only work may not run when
    /// not in GUI scope (see `InvalidateWindowData`).
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        // You may not do everything when not in GUI scope; wait for the GUI-scope pass.
        if !gui_scope {
            return;
        }
        let playlist = settings_client().music.playlist.get();
        for i in 0..6_u8 {
            w.set_widget_lowered_state(WID_M_ALL + WidgetID::from(i), i == playlist);
        }

        Self::update_disabled_buttons(w);

        if data == 1 {
            w.re_init(0, 0, false);
        } else {
            w.set_dirty();
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "slider volume is clamped to 0..=127; widget - WID_M_ALL is in 0..=5"
    )]
    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        match widget {
            WID_M_PREV => music_prev(), // skip to prev
            WID_M_NEXT => music_next(), // skip to next
            WID_M_STOP => music_stop(), // stop playing
            WID_M_PLAY => music_play(), // start playing

            WID_M_MUSIC_VOL | WID_M_EFFECT_VOL => {
                // volume sliders
                let cell = if widget == WID_M_MUSIC_VOL {
                    &settings_client().music.music_vol
                } else {
                    &settings_client().music.effect_vol
                };
                let rect = w
                    .widget(widget)
                    .expect("volume slider exists")
                    .get_current_rect();
                let new_vol = click_slider_widget(rect, pt, 0, i32::from(i8::MAX), 0) as u8;
                if new_vol != cell.get() {
                    cell.set(new_vol);
                    if widget == WID_M_MUSIC_VOL {
                        music_driver().set_volume(new_vol);
                    } else {
                        set_effect_volume(new_vol);
                    }
                    w.set_widget_dirty(widget);
                    set_window_classes_dirty(WindowClass::WC_GAME_OPTIONS);
                }

                if click_count > 0 {
                    w.set_mouse_capture_widget(widget);
                }
            }

            WID_M_SHUFFLE => {
                // toggle shuffle
                if is_shuffle() {
                    music_unshuffle();
                } else {
                    music_shuffle();
                }
                w.set_widget_lowered_state(WID_M_SHUFFLE, is_shuffle());
                w.set_widget_dirty(WID_M_SHUFFLE);
            }

            WID_M_PROGRAMME => {
                // show track selection
                show_music_track_selection();
            }

            WID_M_ALL | WID_M_OLD | WID_M_NEW | WID_M_EZY | WID_M_CUSTOM1 | WID_M_CUSTOM2 => {
                // playlist
                change_playlist(PlaylistChoices::from_underlying((widget - WID_M_ALL) as u8));
            }

            _ => {}
        }
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_MUSIC_WINDOW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_MUSIC_JAZZ_JUKEBOX_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),

    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_fill(1, 1), end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_M_PREV), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_SKIP_TO_PREV, STR_MUSIC_TOOLTIP_SKIP_TO_PREVIOUS_TRACK),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_M_NEXT), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_SKIP_TO_NEXT, STR_MUSIC_TOOLTIP_SKIP_TO_NEXT_TRACK_IN_SELECTION),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_M_STOP), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_STOP_MUSIC, STR_MUSIC_TOOLTIP_STOP_PLAYING_MUSIC),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_M_PLAY), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_PLAY_MUSIC, STR_MUSIC_TOOLTIP_START_PLAYING_MUSIC),
            end_container(),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_fill(1, 1), end_container(),
        end_container(),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_M_SLIDERS),
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(pip(WidgetDimensions::UNSCALED.hsep_wide), pip(WidgetDimensions::UNSCALED.hsep_wide), pip(WidgetDimensions::UNSCALED.hsep_wide)),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), pip(WidgetDimensions::UNSCALED.vsep_normal)), set_pip_ratio(1, 0, 1),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_fill(1, 0), set_string_tip(STR_MUSIC_MUSIC_VOLUME, STR_NULL),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_M_MUSIC_VOL), set_minimal_size(67, 0), set_minimal_text_lines(1, 0, FontSize::FS_NORMAL), set_fill(1, 0), set_tool_tip(STR_MUSIC_TOOLTIP_DRAG_SLIDERS_TO_SET_MUSIC),
                end_container(),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), pip(WidgetDimensions::UNSCALED.vsep_normal)), set_pip_ratio(1, 0, 1),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_fill(1, 0), set_string_tip(STR_MUSIC_EFFECTS_VOLUME, STR_NULL),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_M_EFFECT_VOL), set_minimal_size(67, 0), set_minimal_text_lines(1, 0, FontSize::FS_NORMAL), set_fill(1, 0), set_tool_tip(STR_MUSIC_TOOLTIP_DRAG_SLIDERS_TO_SET_MUSIC),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_M_BACKGROUND),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip_ratio(1, 0, 1), set_padding_rect(WidgetDimensions::UNSCALED.frametext),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_M_SHUFFLE), set_minimal_size(50, 0), set_string_tip(STR_MUSIC_SHUFFLE, STR_MUSIC_TOOLTIP_TOGGLE_PROGRAM_SHUFFLE),
            end_container(),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(pip(WidgetDimensions::UNSCALED.vsep_normal), pip(WidgetDimensions::UNSCALED.vsep_normal), pip(WidgetDimensions::UNSCALED.vsep_normal)), set_pip_ratio(1, 0, 1),
                nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_M_TRACK), set_fill(0, 0), set_string_tip(STR_MUSIC_TRACK, STR_NULL),
                nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_GREY, WID_M_TRACK_NR), set_fill(0, 0), end_container(),
            end_container(),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(pip(WidgetDimensions::UNSCALED.vsep_normal), pip(WidgetDimensions::UNSCALED.vsep_normal), pip(WidgetDimensions::UNSCALED.vsep_normal)), set_pip_ratio(1, 0, 1),
                nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_M_TRACK_TITLE), set_fill(1, 0), set_string_tip(STR_MUSIC_XTITLE, STR_NULL),
                nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_GREY, WID_M_TRACK_NAME), set_fill(1, 0), end_container(),
            end_container(),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip_ratio(1, 0, 1), set_padding_rect(WidgetDimensions::UNSCALED.frametext),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_M_PROGRAMME), set_minimal_size(50, 0), set_string_tip(STR_MUSIC_PROGRAM, STR_MUSIC_TOOLTIP_SHOW_MUSIC_TRACK_SELECTION),
            end_container(),
        end_container(),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_M_ALL), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_ALL, STR_MUSIC_TOOLTIP_SELECT_ALL_TRACKS_PROGRAM),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_M_OLD), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_OLD_STYLE, STR_MUSIC_TOOLTIP_SELECT_OLD_STYLE_MUSIC),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_M_NEW), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_NEW_STYLE, STR_MUSIC_TOOLTIP_SELECT_NEW_STYLE_MUSIC),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_M_EZY), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_EZY_STREET, STR_MUSIC_TOOLTIP_SELECT_EZY_STREET_STYLE),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_M_CUSTOM1), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_CUSTOM_1, STR_MUSIC_TOOLTIP_SELECT_CUSTOM_1_USER_DEFINED),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_M_CUSTOM2), set_fill(1, 0), set_string_tip(STR_MUSIC_PLAYLIST_CUSTOM_2, STR_MUSIC_TOOLTIP_SELECT_CUSTOM_2_USER_DEFINED),
    end_container(),
];

/// `_music_window_desc`.
pub(crate) static MUSIC_WINDOW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "music",
    (0, 0),
    WindowClass::WC_MUSIC_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_MUSIC_WINDOW_WIDGETS,
);

/// `ShowMusicWindow`: open the music jukebox window.
pub(crate) fn show_music_window() {
    allocate_window_desc_front(&MUSIC_WINDOW_DESC, WindowNumber::from_base(0), |number| {
        new_window(
            &MUSIC_WINDOW_DESC,
            |_| MusicWindow,
            |_, w| {
                w.init_nested(number);
                let music = &settings_client().music;
                w.lower_widget(WidgetID::from(music.playlist.get()) + WID_M_ALL);
                w.set_widget_lowered_state(WID_M_SHUFFLE, music.shuffle.get());

                MusicWindow::update_disabled_buttons(w);
            },
        )
    });
}
