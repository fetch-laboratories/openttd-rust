/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The town view window, in normal games (`view_town`) and the scenario editor (`view_town_scen`).

use super::authority::show_town_authority_window;
use crate::graph_gui::show_town_cargo_graph;
use crate::misc_gui::show_query_string;
use crate::viewport_gui::show_extra_viewport_window;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::CargoTypes;
use openttd_kernels::cargotype::{TownAcceptanceEffect, TownProductionEffect};
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, CmdDeleteTown, CmdExpandTown, CmdRenameTown, CommandCallback,
    DAY_TICKS, NWidContainerFlag, NWidContainerFlags, NWidgetPart, Point, PostedCommand, Priority,
    QueryStringFlag, QueryStringFlags, Rect, RustWindowDesc, SPR_GOTO_LOCATION, SPR_RENAME,
    ScrollWheelScrollingSetting, TOWN_GROWTH_DESERT, TOWN_GROWTH_WINTER, TPeriod, TextStyle,
    TownFlag, TownRef, Trigger, ViewportFocus, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowCalendarTimer, WindowClass, WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, World, ZoomStateChange, allocate_window_desc_front, ctrl_pressed,
    current_text_dir, do_zoom_in_out_window, draw_string_in, draw_string_multi_line,
    find_first_cargo_with_town_acceptance_effect, game_mode, get_height, get_snow_line, get_string,
    get_string_height, is_viewport_catchment_town, lowest_snow_line, network_server, networking,
    new_window, round_div_su, scroll_main_window_to_tile, scroll_window_to_tile,
    set_viewport_catchment_town, settings_client, settings_game, town_production_cargoes,
    using_wallclock_units, widget_dimensions,
};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::{native_assert, shared};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_BUTTON_CATCHMENT, STR_ERROR_CAN_T_EXPAND_TOWN, STR_ERROR_CAN_T_RENAME_TOWN,
    STR_ERROR_TOWN_CAN_T_DELETE, STR_TOOLTIP_CATCHMENT, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
    STR_TOWN_NAME, STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH,
    STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_DELIVERED,
    STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_DELIVERED_GENERAL,
    STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_REQUIRED,
    STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_REQUIRED_GENERAL,
    STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_REQUIRED_WINTER, STR_TOWN_VIEW_CARGO_GRAPH,
    STR_TOWN_VIEW_CARGO_GRAPH_TOOLTIP, STR_TOWN_VIEW_CARGO_LAST_MINUTE_MAX,
    STR_TOWN_VIEW_CARGO_LAST_MONTH_MAX, STR_TOWN_VIEW_CENTER_TOOLTIP, STR_TOWN_VIEW_CITY_CAPTION,
    STR_TOWN_VIEW_DELETE_BUTTON, STR_TOWN_VIEW_DELETE_TOOLTIP,
    STR_TOWN_VIEW_EXPAND_BUILDINGS_BUTTON, STR_TOWN_VIEW_EXPAND_BUILDINGS_TOOLTIP,
    STR_TOWN_VIEW_EXPAND_BUTTON, STR_TOWN_VIEW_EXPAND_ROADS_BUTTON,
    STR_TOWN_VIEW_EXPAND_ROADS_TOOLTIP, STR_TOWN_VIEW_EXPAND_TOOLTIP,
    STR_TOWN_VIEW_LOCAL_AUTHORITY_BUTTON, STR_TOWN_VIEW_LOCAL_AUTHORITY_TOOLTIP,
    STR_TOWN_VIEW_NOISE_IN_TOWN, STR_TOWN_VIEW_POPULATION_HOUSES, STR_TOWN_VIEW_RENAME_TOOLTIP,
    STR_TOWN_VIEW_RENAME_TOWN_BUTTON, STR_TOWN_VIEW_TOWN_CAPTION, STR_TOWN_VIEW_TOWN_GROW_STOPPED,
    STR_TOWN_VIEW_TOWN_GROWS_EVERY, STR_TOWN_VIEW_TOWN_GROWS_EVERY_FUNDED,
};
use openttd_kernels::tile_type::TropicZone;
use openttd_kernels::town_type::{
    MAX_LENGTH_TOWN_NAME_CHARS, TownExpandMode, TownExpandModes, TownID,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_aspect, set_fill,
    set_minimal_size, set_padding, set_resize, set_sprite_tip, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_TV_CAPTION, WID_TV_CATCHMENT, WID_TV_CENTER_VIEW, WID_TV_CHANGE_NAME, WID_TV_DELETE,
    WID_TV_EXPAND, WID_TV_EXPAND_BUILDINGS, WID_TV_EXPAND_ROADS, WID_TV_GRAPH, WID_TV_INFO,
    WID_TV_SHOW_AUTHORITY, WID_TV_VIEWPORT,
};
use openttd_kernels::zoom_func::scale_zoom_gui;
use openttd_kernels::zoom_type::ZoomLevel;

/// `TownViewWindow::WID_TV_HEIGHT_NORMAL`.
const WID_TV_HEIGHT_NORMAL: i16 = 150;

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TOWN_GAME_VIEW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_BROWN, WID_TV_CHANGE_NAME), set_aspect(WidgetDimensions::ASPECT_RENAME, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_RENAME, STR_TOWN_VIEW_RENAME_TOOLTIP),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_TV_CAPTION),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_BROWN, WID_TV_CENTER_VIEW), set_aspect(WidgetDimensions::ASPECT_LOCATION, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_GOTO_LOCATION, STR_TOWN_VIEW_CENTER_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_INSET, Colours::COLOUR_BROWN), set_padding(2, 2, 2, 2),
            nwidget_id(WidgetType::NWID_VIEWPORT, Colours::INVALID_COLOUR, WID_TV_VIEWPORT), set_minimal_size(254, 86), set_fill(1, 0), set_resize(1, 1),
        end_container(),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_TV_INFO), set_minimal_size(260, 32), set_resize(1, 0), set_fill(1, 0), end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_TV_SHOW_AUTHORITY), set_minimal_size(80, 12), set_fill(1, 1), set_resize(1, 0), set_string_tip(STR_TOWN_VIEW_LOCAL_AUTHORITY_BUTTON, STR_TOWN_VIEW_LOCAL_AUTHORITY_TOOLTIP),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_TV_CATCHMENT), set_minimal_size(40, 12), set_fill(1, 1), set_resize(1, 0), set_string_tip(STR_BUTTON_CATCHMENT, STR_TOOLTIP_CATCHMENT),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_TV_GRAPH), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TOWN_VIEW_CARGO_GRAPH, STR_TOWN_VIEW_CARGO_GRAPH_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
    end_container(),
];

/// `_town_game_view_desc`.
pub(crate) static TOWN_GAME_VIEW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_town",
    (260, WID_TV_HEIGHT_NORMAL),
    WindowClass::WC_TOWN_VIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_TOWN_GAME_VIEW_WIDGETS,
);

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TOWN_EDITOR_VIEW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_BROWN, WID_TV_CHANGE_NAME), set_aspect(WidgetDimensions::ASPECT_RENAME, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_RENAME, STR_TOWN_VIEW_RENAME_TOOLTIP),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_TV_CAPTION), set_tool_tip(STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_BROWN, WID_TV_CENTER_VIEW), set_aspect(WidgetDimensions::ASPECT_LOCATION, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_GOTO_LOCATION, STR_TOWN_VIEW_CENTER_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_INSET, Colours::COLOUR_BROWN), set_padding(2, 2, 2, 2),
            nwidget_id(WidgetType::NWID_VIEWPORT, Colours::INVALID_COLOUR, WID_TV_VIEWPORT), set_minimal_size(254, 86), set_fill(1, 1), set_resize(1, 1),
        end_container(),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_TV_INFO), set_minimal_size(260, 32), set_resize(1, 0), set_fill(1, 0), end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_TV_EXPAND), set_fill(1, 1), set_resize(1, 0), set_string_tip(STR_TOWN_VIEW_EXPAND_BUTTON, STR_TOWN_VIEW_EXPAND_TOOLTIP),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_TV_EXPAND_BUILDINGS), set_fill(1, 1), set_resize(1, 0), set_string_tip(STR_TOWN_VIEW_EXPAND_BUILDINGS_BUTTON, STR_TOWN_VIEW_EXPAND_BUILDINGS_TOOLTIP),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_TV_EXPAND_ROADS), set_fill(1, 1), set_resize(1, 0), set_string_tip(STR_TOWN_VIEW_EXPAND_ROADS_BUTTON, STR_TOWN_VIEW_EXPAND_ROADS_TOOLTIP),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_TV_DELETE), set_fill(1, 1), set_resize(1, 0), set_string_tip(STR_TOWN_VIEW_DELETE_BUTTON, STR_TOWN_VIEW_DELETE_TOOLTIP),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_TV_CATCHMENT), set_fill(1, 1), set_resize(1, 0), set_string_tip(STR_BUTTON_CATCHMENT, STR_TOOLTIP_CATCHMENT),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
    end_container(),
];

/// `_town_editor_view_desc`.
pub(crate) static TOWN_EDITOR_VIEW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_town_scen",
    (260, WID_TV_HEIGHT_NORMAL),
    WindowClass::WC_TOWN_VIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_TOWN_EDITOR_VIEW_WIDGETS,
);

/// `TownViewWindow`: town view window.
struct TownViewWindow {
    /// Town displayed by the window.
    town_id: TownID,
    /// Refresh after possible snowline change.
    _daily_interval: WindowCalendarTimer<Self>,
}

impl TownViewWindow {
    /// `TownViewWindow(desc, window_number)`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the window number holds a TownID"
    )]
    fn open(desc: &'static RustWindowDesc, window_number: WindowNumber) -> WindowRef {
        let town_id = TownID::from_base(window_number.base() as u16);
        new_window(
            desc,
            |w| Self {
                town_id,
                _daily_interval: WindowCalendarTimer::new(
                    w,
                    TPeriod {
                        trigger: Trigger::DAY,
                        priority: Priority::NONE,
                    },
                    |_, w| w.set_dirty(),
                ),
            },
            |_, w| {
                w.create_nested_tree();

                let town = TownRef::get(town_id);

                w.finish_init_nested(window_number);

                w.set_flags(w.flags().set(WindowFlag::DisableVpScroll));
                w.viewport_widget(WID_TV_VIEWPORT).initialize_viewport(
                    w,
                    ViewportFocus::Tile(town.xy()),
                    scale_zoom_gui(ZoomLevel::Town),
                );

                /* disable renaming town in network games if you are not the server */
                w.set_widget_disabled_state(WID_TV_CHANGE_NAME, networking() && !network_server());
            },
        )
    }

    /// `GetDesiredInfoHeight`: gets the desired height for the information panel in pixels.
    fn get_desired_info_height(&self, width: i32) -> u32 {
        let town = TownRef::get(self.town_id);
        let line_height = get_height(FontSize::FS_NORMAL).cast_unsigned();
        let cargo_rows = 1
            + town_production_cargoes(TownProductionEffect::TPE_PASSENGERS).len()
            + town_production_cargoes(TownProductionEffect::TPE_MAIL).len();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "at most 1 + 2 * NUM_CARGO rows fit in uint"
        )]
        let mut aimed_height = (cargo_rows as u32).wrapping_mul(line_height);

        let xy = town.xy();
        let population = town.population();
        let (tile_height, tropic_zone) = {
            let world = World::new(shared());
            (world.tile_height(xy), world.get_tropic_zone(xy))
        };

        let mut first = true;
        for raw in TownAcceptanceEffect::TAE_BEGIN.to_underlying()
            ..TownAcceptanceEffect::TAE_END.to_underlying()
        {
            let tae = TownAcceptanceEffect::from_underlying(raw);
            let goal = town.goal(tae);
            if goal == 0 {
                continue;
            }
            if goal == TOWN_GROWTH_WINTER
                && (tile_height < i32::from(lowest_snow_line()) || population <= 90)
            {
                continue;
            }
            if goal == TOWN_GROWTH_DESERT
                && (tropic_zone != TropicZone::TROPICZONE_DESERT || population <= 60)
            {
                continue;
            }

            if first {
                aimed_height = aimed_height.wrapping_add(line_height);
                first = false;
            }
            aimed_height = aimed_height.wrapping_add(line_height);
        }
        aimed_height = aimed_height.wrapping_add(line_height);

        if settings_game().economy.station_noise_level.get() {
            aimed_height = aimed_height.wrapping_add(line_height);
        }

        if let Some(text) = town.decoded_text() {
            let maxw = width - widget_dimensions().framerect.horizontal().cast_signed();
            aimed_height = aimed_height
                .wrapping_add(get_string_height(&text, maxw, FontSize::FS_NORMAL).cast_unsigned());
        }

        aimed_height
    }

    /// `ResizeWindowAsNeeded`.
    fn resize_window_as_needed(&self, w: WindowRef) {
        let nwid_info = w.widget(WID_TV_INFO).expect("WID_TV_INFO");
        let aimed_height = self.get_desired_info_height(nwid_info.current_x().cast_signed());
        let current_y = nwid_info.current_y();
        if aimed_height > current_y
            || (aimed_height < current_y && current_y > nwid_info.smallest_y())
        {
            w.re_init(0, 0, false);
        }
    }

    /// Draw the required town-growth cargo lines inside `WID_TV_INFO`.
    fn draw_required_cargoes(town: TownRef, tr: &mut Rect, line_height: i32) {
        let xy = town.xy();
        let population = town.population();
        let (tile_height, tropic_zone) = {
            let world = World::new(shared());
            (world.tile_height(xy), world.get_tropic_zone(xy))
        };

        let mut first = true;
        for raw in TownAcceptanceEffect::TAE_BEGIN.to_underlying()
            ..TownAcceptanceEffect::TAE_END.to_underlying()
        {
            let tae = TownAcceptanceEffect::from_underlying(raw);
            let goal = town.goal(tae);
            if goal == 0 {
                continue;
            }
            if goal == TOWN_GROWTH_WINTER
                && (tile_height < i32::from(lowest_snow_line()) || population <= 90)
            {
                continue;
            }
            if goal == TOWN_GROWTH_DESERT
                && (tropic_zone != TropicZone::TROPICZONE_DESERT || population <= 60)
            {
                continue;
            }

            if first {
                let heading = get_string(STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH, []);
                draw_string_in(*tr, &heading, TextStyle::DEFAULT);
                tr.top += line_height;
                first = false;
            }

            let rtl = current_text_dir() == TextDirection::TD_RTL;

            let cargo = find_first_cargo_with_town_acceptance_effect(tae);
            native_assert!(cargo.is_some());
            let cargo = cargo.expect("required town acceptance effect has an active cargo");

            let old_act = town.received_old_act(tae);
            let line = if goal == TOWN_GROWTH_DESERT || goal == TOWN_GROWTH_WINTER {
                /* For 'original' gameplay, don't show the amount required (you need 1 or more ..) */
                let mut string = STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_DELIVERED_GENERAL;
                if old_act == 0 {
                    string = STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_REQUIRED_GENERAL;

                    if goal == TOWN_GROWTH_WINTER && tile_height < i32::from(get_snow_line()) {
                        string = STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_REQUIRED_WINTER;
                    }
                }

                get_string(string, [Integer(cargo.name().base().into())])
            } else {
                let string = if u32::from(old_act) < goal {
                    STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_REQUIRED
                } else {
                    STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_DELIVERED
                };
                get_string(
                    string,
                    [
                        Integer(cargo.index().base().into()),
                        Integer(old_act.into()),
                        Integer(cargo.index().base().into()),
                        Integer(goal.into()),
                    ],
                )
            };
            draw_string_in(tr.indent(20, rtl), &line, TextStyle::DEFAULT);
            tr.top += line_height;
        }
    }
}

impl WindowHandler for TownViewWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        set_viewport_catchment_town(Some(TownRef::get(self.town_id)), false);
        w.base_close();
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_TV_CAPTION {
            let town = TownRef::get(self.town_id);
            let caption = if town.larger_town() {
                STR_TOWN_VIEW_CITY_CAPTION
            } else {
                STR_TOWN_VIEW_TOWN_CAPTION
            };
            return get_string(caption, [Integer(town.index().base().into())]);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn on_paint(&self, w: WindowRef) {
        w.set_widget_lowered_state(
            WID_TV_CATCHMENT,
            is_viewport_catchment_town(TownRef::get(self.town_id)),
        );

        w.draw_widgets();
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_TV_INFO {
            return;
        }

        let town = TownRef::get(self.town_id);
        let mut tr = r.shrink(widget_dimensions().framerect);
        let line_height = get_height(FontSize::FS_NORMAL);

        let pop_text = get_string(
            STR_TOWN_VIEW_POPULATION_HOUSES,
            [
                Integer(town.population().into()),
                Integer(town.num_houses().into()),
            ],
        );
        draw_string_in(tr, &pop_text, TextStyle::DEFAULT);
        tr.top += line_height;

        let str_last_period = if using_wallclock_units(false) {
            STR_TOWN_VIEW_CARGO_LAST_MINUTE_MAX
        } else {
            STR_TOWN_VIEW_CARGO_LAST_MONTH_MAX
        };

        for tpe in [
            TownProductionEffect::TPE_PASSENGERS,
            TownProductionEffect::TPE_MAIL,
        ] {
            for cs in town_production_cargoes(tpe).iter() {
                let cargo_type = cs.index();
                let (transported, production) = town
                    .supplied_last_month(cargo_type)
                    .map_or((0, 0), |h| (h.transported, h.production));
                let mut cargo_mask = CargoTypes::default();
                cargo_mask.set_bit(cargo_type);
                let line = get_string(
                    str_last_period,
                    [
                        Integer(cargo_mask.base()),
                        Integer(transported.into()),
                        Integer(production.into()),
                    ],
                );
                draw_string_in(tr, &line, TextStyle::DEFAULT);
                tr.top += line_height;
            }
        }

        Self::draw_required_cargoes(town, &mut tr, line_height);

        if town.flags().test(TownFlag::IsGrowing) {
            let growth_str = if town.fund_buildings_months() == 0 {
                STR_TOWN_VIEW_TOWN_GROWS_EVERY
            } else {
                STR_TOWN_VIEW_TOWN_GROWS_EVERY_FUNDED
            };
            let days = round_div_su(i32::from(town.growth_rate()) + 1, DAY_TICKS.cast_unsigned());
            let line = get_string(growth_str, [Integer(i64::from(days).cast_unsigned())]);
            draw_string_in(tr, &line, TextStyle::DEFAULT);
            tr.top += line_height;
        } else {
            let stopped = get_string(STR_TOWN_VIEW_TOWN_GROW_STOPPED, []);
            draw_string_in(tr, &stopped, TextStyle::DEFAULT);
            tr.top += line_height;
        }

        /* only show the town noise, if the noise option is activated. */
        if settings_game().economy.station_noise_level.get() {
            let noise = get_string(
                STR_TOWN_VIEW_NOISE_IN_TOWN,
                [
                    Integer(town.noise_reached().into()),
                    Integer(town.max_town_noise().into()),
                ],
            );
            draw_string_in(tr, &noise, TextStyle::DEFAULT);
            tr.top += line_height;
        }

        if let Some(text) = town.decoded_text() {
            let _ = draw_string_multi_line(
                tr,
                &text,
                TextStyle {
                    colour: TextColour::TC_BLACK,
                    ..TextStyle::DEFAULT
                },
            );
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_TV_CENTER_VIEW => {
                // scroll to location
                let xy = TownRef::get(self.town_id).xy();
                if ctrl_pressed() {
                    show_extra_viewport_window(xy);
                } else {
                    scroll_main_window_to_tile(xy, false);
                }
            }

            WID_TV_SHOW_AUTHORITY => {
                // town authority
                show_town_authority_window(w.window_number());
            }

            WID_TV_CHANGE_NAME => {
                // rename
                let name = get_string(
                    STR_TOWN_NAME,
                    [Integer(i64::from(w.window_number().base()).cast_unsigned())],
                );
                show_query_string(
                    &name,
                    STR_TOWN_VIEW_RENAME_TOWN_BUTTON,
                    MAX_LENGTH_TOWN_NAME_CHARS,
                    w,
                    CharSetFilter::CS_ALPHANUMERAL,
                    QueryStringFlags::EMPTY
                        .set(QueryStringFlag::EnableDefault)
                        .set(QueryStringFlag::LengthIsInChars),
                );
            }

            WID_TV_CATCHMENT => {
                set_viewport_catchment_town(
                    Some(TownRef::get(self.town_id)),
                    !w.is_widget_lowered(WID_TV_CATCHMENT),
                );
            }

            WID_TV_EXPAND => {
                // expand town - only available on Scenario editor
                CmdExpandTown {
                    town_id: self.town_id,
                    grow_amount: 0,
                    modes: TownExpandMode::Buildings | TownExpandMode::Roads,
                }
                .post(STR_ERROR_CAN_T_EXPAND_TOWN, CommandCallback::NONE);
            }

            WID_TV_EXPAND_BUILDINGS => {
                // expand buildings of town - only available on Scenario editor
                CmdExpandTown {
                    town_id: self.town_id,
                    grow_amount: 0,
                    modes: TownExpandModes::from_element(TownExpandMode::Buildings),
                }
                .post(STR_ERROR_CAN_T_EXPAND_TOWN, CommandCallback::NONE);
            }

            WID_TV_EXPAND_ROADS => {
                // expand roads of town - only available on Scenario editor
                CmdExpandTown {
                    town_id: self.town_id,
                    grow_amount: 0,
                    modes: TownExpandModes::from_element(TownExpandMode::Roads),
                }
                .post(STR_ERROR_CAN_T_EXPAND_TOWN, CommandCallback::NONE);
            }

            WID_TV_DELETE => {
                // delete town - only available on Scenario editor
                CmdDeleteTown {
                    town_id: self.town_id,
                }
                .post(STR_ERROR_TOWN_CAN_T_DELETE, CommandCallback::NONE);
            }

            WID_TV_GRAPH => {
                show_town_cargo_graph(w.window_number());
            }

            _ => {}
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_TV_INFO {
            size.size.height = self
                .get_desired_info_height(size.size.width.cast_signed())
                .wrapping_add(size.padding.height);
        }
    }

    fn on_resize(&self, w: WindowRef) {
        if w.viewport().is_some() {
            w.viewport_widget(WID_TV_VIEWPORT)
                .update_viewport_coordinates(w);

            let _ = scroll_window_to_tile(TownRef::get(self.town_id).xy(), w, true); // Re-center viewport.
        }
    }

    fn on_mouse_wheel(&self, w: WindowRef, wheel: i32, widget: WidgetID) {
        if widget != WID_TV_VIEWPORT {
            return;
        }
        if settings_client().gui.scrollwheel_scrolling.get()
            != ScrollWheelScrollingSetting::SWS_OFF.to_underlying()
        {
            do_zoom_in_out_window(
                if wheel < 0 {
                    ZoomStateChange::ZOOM_IN
                } else {
                    ZoomStateChange::ZOOM_OUT
                },
                w,
            );
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        /* Called when setting station noise or required cargoes have changed, in order to resize the window */
        w.set_dirty(); // refresh display for current size. This will allow to avoid glitches when downgrading
        self.resize_window_as_needed(w);
    }

    fn on_query_text_finished(&self, _w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else {
            return;
        };

        CmdRenameTown {
            town_id: self.town_id,
            text: str,
        }
        .post(STR_ERROR_CAN_T_RENAME_TOWN, CommandCallback::NONE);
    }
}

/// `ShowTownViewWindow`.
pub(crate) fn show_town_view_window(town: TownID) {
    let desc = if game_mode() == GameMode::GM_EDITOR {
        &TOWN_EDITOR_VIEW_DESC
    } else {
        &TOWN_GAME_VIEW_DESC
    };
    allocate_window_desc_front(desc, WindowNumber::from(town), |number| {
        TownViewWindow::open(desc, number)
    });
}
