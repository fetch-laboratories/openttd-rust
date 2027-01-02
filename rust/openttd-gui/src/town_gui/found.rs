/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The window to found a town (`build_town`).
//!
//! # Safety
//! The static of this module is read and written on the thread that holds the game state alone, by
//! one load or store each.

use crate::fios_gui::show_save_load_dialog;
use crate::misc_gui::show_query_string;
use crate::osk_gui::update_osk_original_text;
use crate::rail_gui::pip;
use openttd_kernels::command_type::{DoCommandFlag, DoCommandFlags};
use openttd_kernels::gfx_type::Colours;
use openttd_kernels::gui_api::{
    AbstractFileType, CmdExpandTown, CmdFoundTown, CommandCallback, CompanyRef, GameState,
    HighLightStyle, NWidContainerFlag, NWidContainerFlags, NWidgetPart, Point, PostedCommand,
    QueryString, QueryStringFlag, QueryStringFlags, RustWindowDesc, SPR_CURSOR_TOWN,
    SZSP_HORIZONTAL, SZSP_VERTICAL, SaveLoadOperation, TownNameParams, TownRef, WidgetDimensions,
    WidgetID, WidgetType, WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, allocate_window_desc_front,
    default_towns_for_map_size, game_mode, generate_many_random_towns,
    generate_town_name_interactive, get_town_name, handle_place_push_button, local_company,
    new_window, parse_integer_clamped, settings_game, shift_pressed,
};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::shared;
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::{MAX_CHAR_LENGTH, StringID};
use openttd_kernels::table::strings::{
    STR_ERROR_CAN_T_FOUND_TOWN_HERE, STR_ERROR_CAN_T_GENERATE_TOWN, STR_FOUND_TOWN_CAPTION,
    STR_FOUND_TOWN_CITY, STR_FOUND_TOWN_CITY_TOOLTIP, STR_FOUND_TOWN_EXPAND_ALL_TOWNS,
    STR_FOUND_TOWN_EXPAND_ALL_TOWNS_TOOLTIP, STR_FOUND_TOWN_EXPAND_BUILDINGS,
    STR_FOUND_TOWN_EXPAND_BUILDINGS_TOOLTIP, STR_FOUND_TOWN_EXPAND_MODE,
    STR_FOUND_TOWN_EXPAND_ROADS, STR_FOUND_TOWN_EXPAND_ROADS_TOOLTIP,
    STR_FOUND_TOWN_INITIAL_SIZE_LARGE_BUTTON, STR_FOUND_TOWN_INITIAL_SIZE_MEDIUM_BUTTON,
    STR_FOUND_TOWN_INITIAL_SIZE_SMALL_BUTTON, STR_FOUND_TOWN_INITIAL_SIZE_TITLE,
    STR_FOUND_TOWN_INITIAL_SIZE_TOOLTIP, STR_FOUND_TOWN_LOAD_FROM_FILE,
    STR_FOUND_TOWN_LOAD_FROM_FILE_TOOLTIP, STR_FOUND_TOWN_MANY_RANDOM_TOWNS,
    STR_FOUND_TOWN_NAME_EDITOR_TITLE, STR_FOUND_TOWN_NAME_EDITOR_TOOLTIP,
    STR_FOUND_TOWN_NAME_RANDOM_BUTTON, STR_FOUND_TOWN_NAME_RANDOM_TOOLTIP,
    STR_FOUND_TOWN_NAME_TITLE, STR_FOUND_TOWN_NEW_TOWN_BUTTON, STR_FOUND_TOWN_NEW_TOWN_TOOLTIP,
    STR_FOUND_TOWN_RANDOM_TOWN_BUTTON, STR_FOUND_TOWN_RANDOM_TOWN_TOOLTIP,
    STR_FOUND_TOWN_RANDOM_TOWNS_TOOLTIP, STR_FOUND_TOWN_ROAD_LAYOUT,
    STR_FOUND_TOWN_SELECT_LAYOUT_2X2_GRID, STR_FOUND_TOWN_SELECT_LAYOUT_3X3_GRID,
    STR_FOUND_TOWN_SELECT_LAYOUT_BETTER_ROADS, STR_FOUND_TOWN_SELECT_LAYOUT_ORIGINAL,
    STR_FOUND_TOWN_SELECT_LAYOUT_RANDOM, STR_FOUND_TOWN_SELECT_LAYOUT_TOOLTIP,
    STR_FOUND_TOWN_SIZE_RANDOM, STR_MAPGEN_NUMBER_OF_TOWNS, STR_NULL,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::town_type::{
    MAX_LENGTH_TOWN_NAME_CHARS, TownExpandMode, TownExpandModes, TownFounding, TownLayout, TownSize,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill, set_padding_rect,
    set_pip, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_TF_CITY, WID_TF_EXPAND_ALL_TOWNS, WID_TF_EXPAND_BUILDINGS, WID_TF_EXPAND_ROADS,
    WID_TF_LAYOUT_BETTER, WID_TF_LAYOUT_GRID2, WID_TF_LAYOUT_GRID3, WID_TF_LAYOUT_ORIGINAL,
    WID_TF_LAYOUT_RANDOM, WID_TF_LOAD_FROM_FILE, WID_TF_MANY_RANDOM_TOWNS, WID_TF_NEW_TOWN,
    WID_TF_RANDOM_TOWN, WID_TF_ROAD_LAYOUT_SEL, WID_TF_SIZE_LARGE, WID_TF_SIZE_MEDIUM,
    WID_TF_SIZE_RANDOM, WID_TF_SIZE_SEL, WID_TF_SIZE_SMALL, WID_TF_TOWN_ACTION_SEL,
    WID_TF_TOWN_EXPAND_SEL, WID_TF_TOWN_NAME_EDITBOX, WID_TF_TOWN_NAME_RANDOM,
};
use std::cell::Cell;

/// `FoundTownWindow::expand_modes`: persistent scenario-editor town expand modes.
static EXPAND_MODES: GameState<Cell<TownExpandModes>> = GameState::new(Cell::new(
    TownExpandModes::from_element(TownExpandMode::Buildings)
        .with(TownExpandModes::from_element(TownExpandMode::Roads)),
));

/// `FoundTownWindow::expand_modes`.
#[expect(unsafe_code, reason = "names the static of the module")]
fn expand_modes() -> &'static Cell<TownExpandModes> {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*EXPAND_MODES.get() }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_FOUND_TOWN_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_FOUND_TOWN_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    /* Construct new town(s) buttons. */
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0), set_padding_rect(WidgetDimensions::UNSCALED.picker),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_NEW_TOWN), set_string_tip(STR_FOUND_TOWN_NEW_TOWN_BUTTON, STR_FOUND_TOWN_NEW_TOWN_TOOLTIP), set_fill(1, 0),
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_TF_TOWN_ACTION_SEL),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_TF_RANDOM_TOWN), set_string_tip(STR_FOUND_TOWN_RANDOM_TOWN_BUTTON, STR_FOUND_TOWN_RANDOM_TOWN_TOOLTIP), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_TF_MANY_RANDOM_TOWNS), set_string_tip(STR_FOUND_TOWN_MANY_RANDOM_TOWNS, STR_FOUND_TOWN_RANDOM_TOWNS_TOOLTIP), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_TF_LOAD_FROM_FILE), set_string_tip(STR_FOUND_TOWN_LOAD_FROM_FILE, STR_FOUND_TOWN_LOAD_FROM_FILE_TOOLTIP), set_fill(1, 0),
                end_container(),
            end_container(),

            /* Town name selection. */
            nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_FOUND_TOWN_NAME_TITLE, STR_NULL),
            nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_TF_TOWN_NAME_EDITBOX), set_string_tip(STR_FOUND_TOWN_NAME_EDITOR_TITLE, STR_FOUND_TOWN_NAME_EDITOR_TOOLTIP), set_fill(1, 0),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_TF_TOWN_NAME_RANDOM), set_string_tip(STR_FOUND_TOWN_NAME_RANDOM_BUTTON, STR_FOUND_TOWN_NAME_RANDOM_TOOLTIP), set_fill(1, 0),

            /* Town size selection. */
            nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_FOUND_TOWN_INITIAL_SIZE_TITLE, STR_NULL),
            ncontainer(WidgetType::NWID_VERTICAL),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_SIZE_SMALL), set_string_tip(STR_FOUND_TOWN_INITIAL_SIZE_SMALL_BUTTON, STR_FOUND_TOWN_INITIAL_SIZE_TOOLTIP), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_SIZE_MEDIUM), set_string_tip(STR_FOUND_TOWN_INITIAL_SIZE_MEDIUM_BUTTON, STR_FOUND_TOWN_INITIAL_SIZE_TOOLTIP), set_fill(1, 0),
                end_container(),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                    nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_TF_SIZE_SEL),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_SIZE_LARGE), set_string_tip(STR_FOUND_TOWN_INITIAL_SIZE_LARGE_BUTTON, STR_FOUND_TOWN_INITIAL_SIZE_TOOLTIP), set_fill(1, 0),
                    end_container(),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_SIZE_RANDOM), set_string_tip(STR_FOUND_TOWN_SIZE_RANDOM, STR_FOUND_TOWN_INITIAL_SIZE_TOOLTIP), set_fill(1, 0),
                end_container(),
            end_container(),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_CITY), set_string_tip(STR_FOUND_TOWN_CITY, STR_FOUND_TOWN_CITY_TOOLTIP), set_fill(1, 0),

            /* Town roads selection. */
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_TF_ROAD_LAYOUT_SEL),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_FOUND_TOWN_ROAD_LAYOUT, STR_NULL),
                    ncontainer(WidgetType::NWID_VERTICAL),
                        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_LAYOUT_ORIGINAL), set_string_tip(STR_FOUND_TOWN_SELECT_LAYOUT_ORIGINAL, STR_FOUND_TOWN_SELECT_LAYOUT_TOOLTIP), set_fill(1, 0),
                            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_LAYOUT_BETTER), set_string_tip(STR_FOUND_TOWN_SELECT_LAYOUT_BETTER_ROADS, STR_FOUND_TOWN_SELECT_LAYOUT_TOOLTIP), set_fill(1, 0),
                        end_container(),
                        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_LAYOUT_GRID2), set_string_tip(STR_FOUND_TOWN_SELECT_LAYOUT_2X2_GRID, STR_FOUND_TOWN_SELECT_LAYOUT_TOOLTIP), set_fill(1, 0),
                            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_LAYOUT_GRID3), set_string_tip(STR_FOUND_TOWN_SELECT_LAYOUT_3X3_GRID, STR_FOUND_TOWN_SELECT_LAYOUT_TOOLTIP), set_fill(1, 0),
                        end_container(),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_LAYOUT_RANDOM), set_string_tip(STR_FOUND_TOWN_SELECT_LAYOUT_RANDOM, STR_FOUND_TOWN_SELECT_LAYOUT_TOOLTIP), set_fill(1, 0),
                    end_container(),
                end_container(),
            end_container(),

            /* Town expansion selection. */
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_TF_TOWN_EXPAND_SEL),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_FOUND_TOWN_EXPAND_MODE, STR_NULL),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_TF_EXPAND_ALL_TOWNS), set_string_tip(STR_FOUND_TOWN_EXPAND_ALL_TOWNS, STR_FOUND_TOWN_EXPAND_ALL_TOWNS_TOOLTIP), set_fill(1, 0),
                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_EXPAND_BUILDINGS), set_string_tip(STR_FOUND_TOWN_EXPAND_BUILDINGS, STR_FOUND_TOWN_EXPAND_BUILDINGS_TOOLTIP), set_fill(1, 0),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_TF_EXPAND_ROADS), set_string_tip(STR_FOUND_TOWN_EXPAND_ROADS, STR_FOUND_TOWN_EXPAND_ROADS_TOOLTIP), set_fill(1, 0),
                    end_container(),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
];

/// `_found_town_desc`.
pub(crate) static FOUND_TOWN_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_town",
    (160, 162),
    WindowClass::WC_FOUND_TOWN,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_FOUND_TOWN_WIDGETS,
);

/// `FoundTownWindow`: found a town window class.
struct FoundTownWindow {
    /// Selected town size.
    town_size: Cell<TownSize>,
    /// Selected town layout.
    town_layout: Cell<TownLayout>,
    /// Are we building a city?
    city: Cell<bool>,
    /// Townname editbox.
    townname_editbox: QueryString,
    /// Is generated town name valid?
    townnamevalid: Cell<bool>,
    /// Generated town name.
    townnameparts: Cell<u32>,
    /// Town name parameters.
    params: TownNameParams,
}

impl FoundTownWindow {
    /// `FoundTownWindow(desc, window_number)`.
    fn open(window_number: WindowNumber) -> WindowRef {
        let max_chars = MAX_LENGTH_TOWN_NAME_CHARS as usize;
        let max_bytes = max_chars * MAX_CHAR_LENGTH;
        let town_layout = settings_game().economy.town_layout.get();
        let params = TownNameParams::new(settings_game().game_creation.town_name.get());

        new_window(
            &FOUND_TOWN_DESC,
            |_| Self {
                town_size: Cell::new(TownSize::TSZ_MEDIUM),
                town_layout: Cell::new(town_layout),
                city: Cell::new(false),
                townname_editbox: QueryString::new(max_bytes, max_chars),
                townnamevalid: Cell::new(false),
                townnameparts: Cell::new(0),
                params,
            },
            |this, w| {
                w.init_nested(window_number);
                w.set_query_string(WID_TF_TOWN_NAME_EDITBOX, |this: &Self| {
                    &this.townname_editbox
                });
                this.random_town_name(w);
                this.update_buttons(w, true);
            },
        )
    }

    /// `RandomTownName`.
    fn random_town_name(&self, w: WindowRef) {
        if let Some(parts) = generate_town_name_interactive() {
            self.townnamevalid.set(true);
            self.townnameparts.set(parts);
            let name = get_town_name(&self.params, parts);
            self.townname_editbox.assign(&name);
        } else {
            self.townnamevalid.set(false);
            self.townname_editbox.delete_all();
        }
        update_osk_original_text(w, WID_TF_TOWN_NAME_EDITBOX);

        w.set_widget_dirty(WID_TF_TOWN_NAME_EDITBOX);
    }

    /// `UpdateButtons`.
    fn update_buttons(&self, w: WindowRef, check_availability: bool) {
        if check_availability && game_mode() != GameMode::GM_EDITOR {
            let economy = &settings_game().economy;
            if economy.found_town.get() != TownFounding::TF_CUSTOM_LAYOUT {
                self.town_layout.set(economy.town_layout.get());
            }
            w.re_init(0, 0, false);
        }

        let size_widget = WID_TF_SIZE_SMALL + i32::from(self.town_size.get().to_underlying());
        for i in WID_TF_SIZE_SMALL..=WID_TF_SIZE_RANDOM {
            w.set_widget_lowered_state(i, i == size_widget);
        }

        w.set_widget_lowered_state(WID_TF_CITY, self.city.get());

        let layout_widget =
            WID_TF_LAYOUT_ORIGINAL + i32::from(self.town_layout.get().to_underlying());
        for i in WID_TF_LAYOUT_ORIGINAL..=WID_TF_LAYOUT_RANDOM {
            w.set_widget_lowered_state(i, i == layout_widget);
        }

        let modes = expand_modes().get();
        w.set_widget_lowered_state(
            WID_TF_EXPAND_BUILDINGS,
            modes.test(TownExpandMode::Buildings),
        );
        w.set_widget_lowered_state(WID_TF_EXPAND_ROADS, modes.test(TownExpandMode::Roads));

        w.set_dirty();
    }

    /// `ExecuteFoundTownCommand`.
    fn execute_found_town_command(
        &self,
        w: WindowRef,
        tile: TileIndex,
        random: bool,
        errstr: StringID,
        cc: CommandCallback,
    ) {
        let name = if self.townnamevalid.get() {
            /* If user changed the name, send it */
            let original_name = get_town_name(&self.params, self.townnameparts.get());
            self.townname_editbox.with_text(|tb| {
                let current = tb.text();
                if original_name.as_slice() == current {
                    Vec::new()
                } else {
                    current.to_vec()
                }
            })
        } else {
            self.townname_editbox.text()
        };

        let success = CmdFoundTown {
            tile,
            size: self.town_size.get(),
            city: self.city.get(),
            layout: self.town_layout.get(),
            random_location: random,
            townnameparts: self.townnameparts.get(),
            text: name.as_slice(),
        }
        .post(errstr, cc);

        /* Rerandomise name, if success and no cost-estimation. */
        if success && !shift_pressed() {
            self.random_town_name(w);
        }
    }
}

impl WindowHandler for FoundTownWindow {
    fn on_init(&self, w: WindowRef) {
        if game_mode() == GameMode::GM_EDITOR {
            return;
        }

        w.set_displayed_plane(WID_TF_TOWN_ACTION_SEL, SZSP_HORIZONTAL);
        w.set_displayed_plane(WID_TF_TOWN_EXPAND_SEL, SZSP_HORIZONTAL);
        w.set_displayed_plane(WID_TF_SIZE_SEL, SZSP_VERTICAL);
        if settings_game().economy.found_town.get() == TownFounding::TF_CUSTOM_LAYOUT {
            w.set_displayed_plane(WID_TF_ROAD_LAYOUT_SEL, 0);
        } else {
            w.set_displayed_plane(WID_TF_ROAD_LAYOUT_SEL, SZSP_HORIZONTAL);
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "widget offsets are small non-negative enum discriminants"
    )]
    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_TF_NEW_TOWN => {
                handle_place_push_button(
                    w,
                    WID_TF_NEW_TOWN,
                    SPR_CURSOR_TOWN,
                    HighLightStyle::HT_RECT,
                );
            }

            WID_TF_RANDOM_TOWN => {
                self.execute_found_town_command(
                    w,
                    TileIndex::from_base(0),
                    true,
                    STR_ERROR_CAN_T_GENERATE_TOWN,
                    CommandCallback::CcFoundRandomTown,
                );
            }

            WID_TF_TOWN_NAME_RANDOM => {
                self.random_town_name(w);
                w.set_focused_widget(WID_TF_TOWN_NAME_EDITBOX);
            }

            WID_TF_MANY_RANDOM_TOWNS => {
                let default_town_number = default_towns_for_map_size().to_string();
                show_query_string(
                    default_town_number.as_bytes(),
                    STR_MAPGEN_NUMBER_OF_TOWNS,
                    5,
                    w,
                    CharSetFilter::CS_NUMERAL,
                    QueryStringFlags::EMPTY.set(QueryStringFlag::AcceptUnchanged),
                );
            }

            WID_TF_LOAD_FROM_FILE => {
                show_save_load_dialog(AbstractFileType::FT_TOWN_DATA, SaveLoadOperation::SLO_LOAD);
            }

            WID_TF_EXPAND_ALL_TOWNS => {
                let modes = expand_modes().get();
                let flags = DoCommandFlags::from_element(DoCommandFlag::Execute);
                for t in TownRef::iterate_all() {
                    CmdExpandTown {
                        town_id: t.index(),
                        grow_amount: 0,
                        modes,
                    }
                    .run(flags, |_, ()| {});
                }
            }

            WID_TF_SIZE_SMALL | WID_TF_SIZE_MEDIUM | WID_TF_SIZE_LARGE | WID_TF_SIZE_RANDOM => {
                self.town_size.set(TownSize::from_underlying(
                    (widget - WID_TF_SIZE_SMALL) as u8,
                ));
                self.update_buttons(w, false);
            }

            WID_TF_CITY => {
                let city = !self.city.get();
                self.city.set(city);
                w.set_widget_lowered_state(WID_TF_CITY, city);
                w.set_dirty();
            }

            WID_TF_EXPAND_BUILDINGS => {
                expand_modes().set(expand_modes().get().flip(TownExpandMode::Buildings));
                self.update_buttons(w, false);
            }

            WID_TF_EXPAND_ROADS => {
                expand_modes().set(expand_modes().get().flip(TownExpandMode::Roads));
                self.update_buttons(w, false);
            }

            WID_TF_LAYOUT_ORIGINAL
            | WID_TF_LAYOUT_BETTER
            | WID_TF_LAYOUT_GRID2
            | WID_TF_LAYOUT_GRID3
            | WID_TF_LAYOUT_RANDOM => {
                let layout = TownLayout::from_underlying((widget - WID_TF_LAYOUT_ORIGINAL) as u8);
                self.town_layout.set(layout);

                /* If we are in the editor, sync the settings of the current game to the chosen layout,
                 * so that importing towns from file uses the selected layout. */
                if game_mode() == GameMode::GM_EDITOR {
                    settings_game().economy.town_layout.set(layout);
                }

                self.update_buttons(w, false);
            }

            _ => {}
        }
    }

    fn on_query_text_finished(&self, _w: WindowRef, str: Option<&[u8]>) {
        /* Was 'cancel' pressed? */
        let Some(str) = str else {
            return;
        };

        let Some(value) = parse_integer_clamped(str, 10) else {
            return;
        };

        generate_many_random_towns(self.town_layout.get(), value);
    }

    fn on_place_object(&self, w: WindowRef, _pt: Point, tile: TileIndex) {
        self.execute_found_town_command(
            w,
            tile,
            false,
            STR_ERROR_CAN_T_FOUND_TOWN_HERE,
            CommandCallback::CcFoundTown,
        );
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        w.raise_buttons(false);
        self.update_buttons(w, false);
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        self.update_buttons(w, true);
    }
}

/// `ShowFoundTownWindow`.
pub(crate) fn show_found_town_window() {
    if game_mode() != GameMode::GM_EDITOR && !CompanyRef::is_valid_id(local_company(shared())) {
        return;
    }
    allocate_window_desc_front(
        &FOUND_TOWN_DESC,
        WindowNumber::from_base(0),
        FoundTownWindow::open,
    );
}
