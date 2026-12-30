/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUIs for a number of misc windows (`misc_gui.cpp`): the information about a tile, the window about
//! the game, the tooltip, the query for a text, and the question.

use crate::viewport_gui::show_extra_viewport_window;
use openttd_kernels::command_type::{DoCommandFlag, DoCommandFlags};
use openttd_kernels::company_type::Owner;
use openttd_kernels::gfx_type::{
    Colours, Fill, FontSize, StringAlignment, TextColour, WindowKeyCodes,
};
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, CalendarTime, CmdLandscapeClear, CmdMoveStationName,
    CmdMoveWaypointName, CommandCallback, Dimension, EventState, HighLightStyle, INVALID_WIDGET,
    IntervalTimer, NATIVE_DEBUG, NWidContainerFlag, NWidContainerFlags, NWidgetPart,
    NativeQueryCallback, PC_BLACK, PC_LIGHT_YELLOW, Point, PostedCommand, QueryCallbackProc,
    QueryString, QueryStringFlag, QueryStringFlags, Rect, RustWindowDesc, SPR_CURSOR_SIGN,
    SPR_GOTO_LOCATION, SZSP_NONE, TextStyle, TileDesc, TooltipCloseCondition, VehicleType,
    WidgetDimensions, WidgetID, WidgetRef, WidgetSize, WidgetType, WindowCell, WindowClass,
    WindowDefaultFlag, WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber,
    WindowNumberEnum, WindowPosition, WindowRecord, WindowRef, accepted_cargo_of_tile,
    build_cargo_acceptance_string, close_window_by_class, close_window_by_id,
    closest_town_id_from_tile, ctrl_pressed, current_company, cursor, debug, draw_string,
    draw_string_multi_line, find_window_from_pt, get_grf_spec_feature_of_tile, get_height,
    get_main_view_bottom, get_main_view_top, get_main_window, get_params_for_owned_by, get_string,
    get_string_bounding_box, get_string_height, get_string_multi_line_bounding_box, get_tile_desc,
    gfx_fill_rect, handle_place_push_button, is_newgrf_inspectable, is_pt_in_viewport, is_station,
    is_valid_company, local_company, maxdim, mouse_hovering, new_window, openttd_revision_year,
    pack_velocity, print_water_region_debug_info, right_button_down, scale_gui_trad, screen_size,
    scroll_main_window_to_tile, set_focused_window, set_viewport_station_rect,
    set_viewport_waypoint_rect, settings_game, show_newgrf_inspect_window, soft_clamp_int,
    widget_dimensions, windows_from_back, with_tile,
};
use openttd_kernels::services::ByteSpan;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::station_type::StationID;
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringParameterData::{Empty, Integer, String as Text};
use openttd_kernels::strings_type::{EncodedString, MAX_CHAR_LENGTH, StringID};
use openttd_kernels::table::strings::{
    STR_ABOUT_COPYRIGHT_OPENTTD, STR_ABOUT_OPENTTD, STR_ABOUT_ORIGINAL_COPYRIGHT,
    STR_ABOUT_VERSION, STR_BUTTON_CANCEL, STR_BUTTON_DEFAULT, STR_BUTTON_MOVE, STR_BUTTON_OK,
    STR_ERROR_CAN_T_MOVE_STATION_NAME, STR_ERROR_CAN_T_MOVE_WAYPOINT_NAME, STR_JUST_RAW_STRING,
    STR_LAND_AREA_INFORMATION_AIRPORT_CLASS, STR_LAND_AREA_INFORMATION_AIRPORT_NAME,
    STR_LAND_AREA_INFORMATION_AIRPORTTILE_NAME, STR_LAND_AREA_INFORMATION_BUILD_DATE,
    STR_LAND_AREA_INFORMATION_CAPTION, STR_LAND_AREA_INFORMATION_CARGO_ACCEPTED,
    STR_LAND_AREA_INFORMATION_COST_TO_CLEAR, STR_LAND_AREA_INFORMATION_COST_TO_CLEAR_N_A,
    STR_LAND_AREA_INFORMATION_LANDINFO_COORDS, STR_LAND_AREA_INFORMATION_LANDINFO_INDEX,
    STR_LAND_AREA_INFORMATION_LOCAL_AUTHORITY, STR_LAND_AREA_INFORMATION_LOCAL_AUTHORITY_NONE,
    STR_LAND_AREA_INFORMATION_LOCATION_TOOLTIP, STR_LAND_AREA_INFORMATION_NEWGRF_NAME,
    STR_LAND_AREA_INFORMATION_OWNER, STR_LAND_AREA_INFORMATION_OWNER_N_A,
    STR_LAND_AREA_INFORMATION_REVENUE_WHEN_CLEARED, STR_LAND_AREA_INFORMATION_STATION_CLASS,
    STR_LAND_AREA_INFORMATION_STATION_TYPE, STR_LAND_AREA_INFORMATION_TOWN_CAN_UPGRADE,
    STR_LAND_AREA_INFORMATION_TOWN_CANNOT_UPGRADE, STR_LANG_AREA_INFORMATION_RAIL_SPEED_LIMIT,
    STR_LANG_AREA_INFORMATION_RAIL_TYPE, STR_LANG_AREA_INFORMATION_ROAD_SPEED_LIMIT,
    STR_LANG_AREA_INFORMATION_ROAD_TYPE, STR_LANG_AREA_INFORMATION_TRAM_SPEED_LIMIT,
    STR_LANG_AREA_INFORMATION_TRAM_TYPE, STR_NULL, STR_QUIT_NO, STR_QUIT_YES,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS, STR_TOWN_NAME,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::town_type::TownID;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_aspect, set_fill,
    set_minimal_size, set_padding, set_padding_rect, set_pip, set_sprite_tip, set_string_tip,
    set_text_style,
};
use openttd_kernels::widgets::{
    WID_A_COPYRIGHT, WID_A_SCROLLING_TEXT, WID_A_WEBSITE, WID_LI_BACKGROUND, WID_LI_LOCATION,
    WID_Q_CAPTION, WID_Q_NO, WID_Q_TEXT, WID_Q_YES, WID_QS_CANCEL, WID_QS_CAPTION, WID_QS_DEFAULT,
    WID_QS_DEFAULT_SEL, WID_QS_MOVE, WID_QS_MOVE_SEL, WID_QS_OK, WID_QS_TEXT, WID_TT_BACKGROUND,
};
use std::cell::Cell;
use std::ffi::c_void;

/// `_nested_land_info_widgets`.
#[rustfmt::skip]
const NESTED_LAND_INFO_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_LAND_AREA_INFORMATION_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_LI_LOCATION), set_aspect(WidgetDimensions::ASPECT_LOCATION, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_GOTO_LOCATION, STR_LAND_AREA_INFORMATION_LOCATION_TOOLTIP),
        nwidget(WidgetType::WWT_DEBUGBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_LI_BACKGROUND), end_container(),
];

/// `_land_info_desc`.
pub(crate) static LAND_INFO_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_LAND_INFO,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_LAND_INFO_WIDGETS,
);

/// A text in the centre, in its own colours.
const CENTRED: TextStyle = TextStyle {
    align: StringAlignment::SA_CENTER,
    ..TextStyle::DEFAULT
};

/// A string as the parameter of another.
fn string_param(string: StringID) -> openttd_kernels::strings_type::StringParameterData<'static> {
    Integer(string.base().into())
}

/// A signed number as a parameter.
fn signed_param(value: i32) -> openttd_kernels::strings_type::StringParameterData<'static> {
    Integer(i64::from(value).cast_unsigned())
}

/// What the land information window shows.
#[derive(Default)]
struct LandInfo {
    /// Info lines to show.
    landinfo_data: Vec<Vec<u8>>,
    /// Centered multi-line string for cargo acceptance.
    cargo_acceptance: Vec<u8>,
}

/// `LandInfoWindow`.
struct LandInfoWindow {
    info: WindowCell<LandInfo>,
    tile: TileIndex,
}

/// The height of a line of the land information, with the space below it. The first line is the title.
fn landinfo_line_height(i: usize) -> i32 {
    let dimensions = widget_dimensions();
    let vsep = if i == 0 {
        dimensions.vsep_wide
    } else {
        dimensions.vsep_normal
    };
    get_height(FontSize::FS_NORMAL) + vsep
}

impl LandInfoWindow {
    /// The constructor.
    fn open(tile: TileIndex) {
        new_window(
            &LAND_INFO_DESC,
            |_| Self {
                info: WindowCell::new(LandInfo::default()),
                tile,
            },
            |_, w| {
                w.init_nested(WindowNumber::from_base(0));

                let landinfod_level = i32::from(!NATIVE_DEBUG);
                with_tile(tile, |t| {
                    let index = tile.base();
                    debug!(
                        misc,
                        landinfod_level,
                        "TILE: {0} (0x{0:x}) ({1},{2})",
                        index,
                        t.x(),
                        t.y()
                    );
                    debug!(misc, landinfod_level, "type   = 0x{:x}", t.r#type());
                    debug!(misc, landinfod_level, "height = 0x{:x}", t.height());
                    debug!(misc, landinfod_level, "m1     = 0x{:x}", t.m1());
                    debug!(misc, landinfod_level, "m2     = 0x{:x}", t.m2());
                    debug!(misc, landinfod_level, "m3     = 0x{:x}", t.m3());
                    debug!(misc, landinfod_level, "m4     = 0x{:x}", t.m4());
                    debug!(misc, landinfod_level, "m5     = 0x{:x}", t.m5());
                    debug!(misc, landinfod_level, "m6     = 0x{:x}", t.m6());
                    debug!(misc, landinfod_level, "m7     = 0x{:x}", t.m7());
                    debug!(misc, landinfod_level, "m8     = 0x{:x}", t.m8());
                });

                print_water_region_debug_info(tile);
            },
        );
    }

    /// The line with the cost to clear the tile, or the revenue when it is cleared.
    fn cost_to_clear(&self) -> Vec<u8> {
        let local_company = local_company(shared());
        let cost = is_valid_company(local_company).then(|| {
            native_assert!(current_company() == local_company);
            let query = DoCommandFlags::from_element(DoCommandFlag::QueryCost);
            CmdLandscapeClear { tile: self.tile }.run(query, |costclear, ()| {
                costclear.succeeded().then(|| costclear.get_cost())
            })
        });
        let Some(cost) = cost.flatten() else {
            return get_string(STR_LAND_AREA_INFORMATION_COST_TO_CLEAR_N_A, []);
        };
        let (str, cost) = if cost < 0 {
            // Negate negative cost to a positive revenue, as `Money` does: it saturates.
            let revenue = cost.saturating_neg();
            (STR_LAND_AREA_INFORMATION_REVENUE_WHEN_CLEARED, revenue)
        } else {
            (STR_LAND_AREA_INFORMATION_COST_TO_CLEAR, cost)
        };
        get_string(str, [Integer(cost.cast_unsigned())])
    }

    /// The lines about the place of the tile: coordinates, index and local authority.
    fn describe_place(&self, lines: &mut Vec<Vec<u8>>, town: Option<TownID>) {
        // Location
        let (x, y, z) = with_tile(self.tile, |tile| (tile.x(), tile.y(), tile.z()));
        lines.push(get_string(
            STR_LAND_AREA_INFORMATION_LANDINFO_COORDS,
            [Integer(x.into()), Integer(y.into()), signed_param(z)],
        ));

        // Tile index
        let index = Integer(self.tile.base().into());
        lines.push(get_string(
            STR_LAND_AREA_INFORMATION_LANDINFO_INDEX,
            [index, index],
        ));

        // Local authority
        let authority = match town {
            None => [
                string_param(STR_LAND_AREA_INFORMATION_LOCAL_AUTHORITY_NONE),
                Empty,
            ],
            Some(town) => [string_param(STR_TOWN_NAME), Integer(town.base().into())],
        };
        lines.push(get_string(
            STR_LAND_AREA_INFORMATION_LOCAL_AUTHORITY,
            authority,
        ));
    }
}

/// The lines about what stands on the tile, as far as its description has them.
fn describe_contents(lines: &mut Vec<Vec<u8>>, td: &TileDesc) {
    // Build date
    if td.build_date != CalendarTime::INVALID_DATE {
        lines.push(get_string(
            STR_LAND_AREA_INFORMATION_BUILD_DATE,
            [signed_param(td.build_date.base())],
        ));
    }

    let name = |lines: &mut Vec<Vec<u8>>, string, name: StringID| {
        if name != STR_NULL {
            lines.push(get_string(string, [string_param(name)]));
        }
    };
    let speed_limit = |lines: &mut Vec<Vec<u8>>, string, speed: u16, r#type| {
        if speed != 0 {
            let velocity = pack_velocity(speed.into(), r#type);
            lines.push(get_string(string, [Integer(velocity)]));
        }
    };

    // Station class
    name(
        lines,
        STR_LAND_AREA_INFORMATION_STATION_CLASS,
        td.station_class,
    );
    // Station type name
    name(
        lines,
        STR_LAND_AREA_INFORMATION_STATION_TYPE,
        td.station_name,
    );
    // Airport class
    name(
        lines,
        STR_LAND_AREA_INFORMATION_AIRPORT_CLASS,
        td.airport_class,
    );
    // Airport name
    name(
        lines,
        STR_LAND_AREA_INFORMATION_AIRPORT_NAME,
        td.airport_name,
    );
    // Airport tile name
    name(
        lines,
        STR_LAND_AREA_INFORMATION_AIRPORTTILE_NAME,
        td.airport_tile_name,
    );
    // Rail type name
    name(lines, STR_LANG_AREA_INFORMATION_RAIL_TYPE, td.railtype);
    // Rail speed limit
    speed_limit(
        lines,
        STR_LANG_AREA_INFORMATION_RAIL_SPEED_LIMIT,
        td.rail_speed,
        VehicleType::VEH_TRAIN,
    );
    // Road type name
    name(lines, STR_LANG_AREA_INFORMATION_ROAD_TYPE, td.roadtype);
    // Road speed limit
    speed_limit(
        lines,
        STR_LANG_AREA_INFORMATION_ROAD_SPEED_LIMIT,
        td.road_speed,
        VehicleType::VEH_ROAD,
    );
    // Tram type name
    name(lines, STR_LANG_AREA_INFORMATION_TRAM_TYPE, td.tramtype);
    // Tram speed limit
    speed_limit(
        lines,
        STR_LANG_AREA_INFORMATION_TRAM_SPEED_LIMIT,
        td.tram_speed,
        VehicleType::VEH_ROAD,
    );

    // Tile protection status
    if let Some(town_can_upgrade) = td.town_can_upgrade {
        let string = if town_can_upgrade {
            STR_LAND_AREA_INFORMATION_TOWN_CAN_UPGRADE
        } else {
            STR_LAND_AREA_INFORMATION_TOWN_CANNOT_UPGRADE
        };
        lines.push(get_string(string, []));
    }

    // NewGRF name
    if let Some(grf) = &td.grf {
        lines.push(get_string(
            STR_LAND_AREA_INFORMATION_NEWGRF_NAME,
            [Text(grf)],
        ));
    }
}

impl WindowHandler for LandInfoWindow {
    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_LI_BACKGROUND {
            return;
        }

        let mut ir = r.shrink(widget_dimensions().frametext);
        self.info.with(|info| {
            for (i, line) in info.landinfo_data.iter().enumerate() {
                let style = TextStyle {
                    colour: if i == 0 {
                        TextColour::TC_LIGHT_BLUE
                    } else {
                        TextColour::TC_FROMSTRING
                    },
                    align: StringAlignment::SA_HOR_CENTER,
                    ..TextStyle::DEFAULT
                };
                draw_string(ir.left, ir.right, ir.top, line, style);
                ir.top += landinfo_line_height(i);
            }

            if !info.cargo_acceptance.is_empty() {
                let text = get_string(STR_JUST_RAW_STRING, [Text(&info.cargo_acceptance)]);
                draw_string_multi_line(ir, &text, CENTRED);
            }
        });
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_LI_BACKGROUND {
            return;
        }

        let frametext = widget_dimensions().frametext;
        let horizontal = frametext.horizontal();
        let width_of = |text: &[u8]| {
            let text = get_string_bounding_box(text, FontSize::FS_NORMAL);
            text.width.wrapping_add(horizontal)
        };
        let size = &mut size.size;
        size.height = frametext.vertical();
        self.info.with(|info| {
            for (i, line) in info.landinfo_data.iter().enumerate() {
                size.width = size.width.max(width_of(line));

                size.height = size.height.wrapping_add_signed(landinfo_line_height(i));
            }

            if !info.cargo_acceptance.is_empty() {
                let widest = scale_gui_trad(300).cast_unsigned();
                let width = width_of(&info.cargo_acceptance);
                size.width = size.width.max(widest.min(width));
                let text = get_string(STR_JUST_RAW_STRING, [Text(&info.cargo_acceptance)]);
                let maxw = size.width.wrapping_sub(horizontal).cast_signed();
                let height = get_string_height(&text, maxw, FontSize::FS_NORMAL);
                size.height = size.height.wrapping_add_signed(height);
            }
        });
    }

    fn on_init(&self, _w: WindowRef) {
        let threshold = settings_game().economy.dist_local_authority.get();
        let town = closest_town_id_from_tile(self.tile, threshold.into());

        let mut td = TileDesc::default();
        // At least one owner is displayed, though it might be "N/A".
        td.owner_type[0] = STR_LAND_AREA_INFORMATION_OWNER;

        let acceptance = accepted_cargo_of_tile(self.tile);
        get_tile_desc(self.tile, &mut td);

        // Tiletype
        let mut landinfo_data = vec![get_string(td.str, [Integer(td.dparam)])];

        // Up to four owners
        for (owner_type, owner) in td.owner_type.into_iter().zip(td.owner) {
            if owner_type == STR_NULL {
                continue;
            }

            let params = if owner == Owner::OWNER_NONE || owner == Owner::OWNER_WATER {
                [string_param(STR_LAND_AREA_INFORMATION_OWNER_N_A), Empty]
            } else {
                get_params_for_owned_by(shared(), owner, self.tile)
            };
            landinfo_data.push(get_string(owner_type, params));
        }

        // Cost to clear/revenue when cleared
        landinfo_data.push(self.cost_to_clear());

        self.describe_place(&mut landinfo_data, town);
        describe_contents(&mut landinfo_data, &td);

        // Cargo acceptance is displayed in a extra multiline
        let line =
            build_cargo_acceptance_string(&acceptance, STR_LAND_AREA_INFORMATION_CARGO_ACCEPTED);
        self.info.with_mut(|info| {
            *info = LandInfo {
                landinfo_data,
                cargo_acceptance: line.unwrap_or_default(),
            };
        });
    }

    fn is_newgrf_inspectable(&self, _w: WindowRef) -> bool {
        is_newgrf_inspectable(get_grf_spec_feature_of_tile(self.tile), self.tile.base())
    }

    fn show_newgrf_inspect_window(&self, _w: WindowRef) {
        show_newgrf_inspect_window(get_grf_spec_feature_of_tile(self.tile), self.tile.base());
    }

    fn on_click(&self, _w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if widget == WID_LI_LOCATION {
            if ctrl_pressed() {
                show_extra_viewport_window(self.tile);
            } else {
                scroll_main_window_to_tile(self.tile, false);
            }
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        // ReInit, "debug" sprite might have changed
        if data == 1 {
            w.re_init(0, 0, false);
        }
    }
}

/// `ShowLandInfo`: show land information window. `tile` is the tile to show information about.
pub(crate) fn show_land_info(tile: TileIndex) {
    let number = WindowNumber::from_base(0);
    close_window_by_id(WindowClass::WC_LAND_INFO, number, false, 0);
    LandInfoWindow::open(tile);
}

/// `_nested_about_widgets`.
#[rustfmt::skip]
const NESTED_ABOUT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_ABOUT_OPENTTD, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_pip(4, 2, 4),
        nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_ABOUT_ORIGINAL_COPYRIGHT, STR_NULL),
        nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_ABOUT_VERSION, STR_NULL),
        nwidget(WidgetType::WWT_FRAME, Colours::COLOUR_GREY), set_padding(0, 5, 1, 5),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_A_SCROLLING_TEXT),
        end_container(),
        nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_A_WEBSITE),
        nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_A_COPYRIGHT),
    end_container(),
];

/// `_about_desc`.
pub(crate) static ABOUT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_GAME_OPTIONS,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_ABOUT_WIDGETS,
);

/// `_credits`.
static CREDITS: [&str; NUM_CREDITS as usize] = [
    "Original design by Chris Sawyer",
    "Original graphics by Simon Foster",
    "",
    "The OpenTTD team (in alphabetical order):",
    "  Matthijs Kooijman (blathijs) - Pathfinder-guru, Debian port (since 0.3)",
    "  Christoph Elsenhans (frosch) - General coding (since 0.6)",
    "  Loïc Guilloux (glx) - General / Windows Expert (since 0.4.5)",
    "  Koen Bussemaker (Kuhnovic) - General / Ship pathfinder (since 14)",
    "  Charles Pigott (LordAro) - General / Correctness police (since 1.9)",
    "  Michael Lutz (michi_cc) - Path based signals (since 0.7)",
    "  Niels Martin Hansen (nielsm) - Music system, general coding (since 1.9)",
    "  Owen Rudge (orudge) - Forum host, OS/2 port (since 0.1)",
    "  Peter Nelson (peter1138) - Spiritual descendant from NewGRF gods (since 0.4.5)",
    "  Remko Bijker (Rubidium) - Coder and way more (since 0.4.5)",
    "  Patric Stout (TrueBrain) - NoProgrammer (since 0.3), sys op",
    "  Tyler Trahan (2TallTyler) - General / Time Lord (since 13)",
    "  Richard Wheeler (zephyris) - Precision pixel production (since 15)",
    "",
    "Inactive Developers:",
    "  Grzegorz Duczyński (adf88) - General coding (1.7 - 1.8)",
    "  Albert Hofkamp (Alberth) - GUI expert (0.7 - 1.9)",
    "  Jean-François Claeys (Belugas) - GUI, NewGRF and more (0.4.5 - 1.0)",
    "  Bjarni Corfitzen (Bjarni) - MacOSX port, coder and vehicles (0.3 - 0.7)",
    "  Victor Fischer (Celestar) - Programming everywhere you need him to (0.3 - 0.6)",
    "  Ulf Hermann (fonsinchen) - Cargo Distribution (1.3 - 1.6)",
    "  Jaroslav Mazanec (KUDr) - YAPG (Yet Another Pathfinder God) ;) (0.4.5 - 0.6)",
    "  Jonathan Coome (Maedhros) - High priest of the NewGRF Temple (0.5 - 0.6)",
    "  Attila Bán (MiHaMiX) - Developer WebTranslator 1 and 2 (0.3 - 0.5)",
    "  Ingo von Borstel (planetmaker) - General coding, Support (1.1 - 1.9)",
    "  Zdeněk Sojka (SmatZ) - Bug finder and fixer (0.6 - 1.3)",
    "  José Soler (Terkhen) - General coding (1.0 - 1.4)",
    "  Christoph Mallon (Tron) - Programmer, code correctness police (0.3 - 0.5)",
    "  Thijs Marinussen (Yexo) - AI Framework, General (0.6 - 1.3)",
    "  Leif Linse (Zuu) - AI/Game Script (1.2 - 1.6)",
    "",
    "Retired Developers:",
    "  Tamás Faragó (Darkvater) - Ex-Lead coder (0.3 - 0.5)",
    "  Dominik Scherer (dominik81) - Lead programmer, GUI expert (0.3 - 0.3)",
    "  Emil Djupfeld (egladil) - MacOSX (0.4.5 - 0.6)",
    "  Simon Sasburg (HackyKid) - Many bugfixes (0.4 - 0.4.5)",
    "  Ludvig Strigeus (ludde) - Original author of OpenTTD, main coder (0.1 - 0.3)",
    "  Cian Duffy (MYOB) - BeOS port / manual writing (0.1 - 0.3)",
    "  Petr Baudiš (pasky) - Many patches, NewGRF support (0.3 - 0.3)",
    "  Benedikt Brüggemeier (skidd13) - Bug fixer and code reworker (0.6 - 0.7)",
    "  Serge Paquet (vurlix) - 2nd contributor after ludde (0.1 - 0.3)",
    "",
    "Special thanks go out to:",
    "  Josef Drexler - For his great work on TTDPatch",
    "  Marcin Grzegorczyk - Track foundations and for describing TTD internals",
    "  Stefan Meißner (sign_de) - For his work on the console",
    "  Mike Ragsdale - OpenTTD installer",
    "  Christian Rosentreter (tokai) - MorphOS / AmigaOS port",
    "  Richard Kempton (richK) - additional airports, initial TGP implementation",
    "  Alberto Demichelis - Squirrel scripting language © 2003-2008",
    "  L. Peter Deutsch - MD5 implementation © 1999, 2000, 2002",
    "  Michael Blunck - Pre-signals and semaphores © 2003",
    "  George - Canal/Lock graphics © 2003-2004",
    "  Andrew Parkhouse (andythenorth) - River graphics",
    "  David Dallaston (Pikka) - Tram tracks",
    "  All Translators - Who made OpenTTD a truly international game",
    "  Bug Reporters - Without whom OpenTTD would still be full of bugs!",
    "",
    "",
    "And last but not least:",
    "  Chris Sawyer - For an amazing game!",
];

/// The number of [`CREDITS`].
const NUM_CREDITS: i32 = 65;

/// `AboutWindow`.
struct AboutWindow {
    /// The top of the scrolling text
    text_position: Cell<i32>,
    /// The height of a single line
    line_height: Cell<i32>,
    /// Scroll the text in the about window slow.
    ///
    /// The interval of 2100ms is chosen to maintain parity:
    /// `2100 / GetCharacterHeight(FS_NORMAL)` = 150ms.
    _scroll_interval: IntervalTimer<Self>,
}

/// The number of lines visible simultaneously.
const NUM_VISIBLE_LINES: i32 = 19;

/// The widget of the credits.
fn scrolling_text(w: WindowRef) -> WidgetRef {
    let widget = w.widget(WID_A_SCROLLING_TEXT);
    widget.expect("the window has the credits")
}

/// Where the credits start: just below their widget.
fn credits_start(w: WindowRef) -> i32 {
    let widget = scrolling_text(w);
    widget.pos_y().wrapping_add_unsigned(widget.current_y())
}

impl AboutWindow {
    /// The constructor.
    fn open() {
        new_window(
            &ABOUT_DESC,
            |w| Self {
                text_position: Cell::new(0),
                line_height: Cell::new(0),
                _scroll_interval: IntervalTimer::new(
                    w,
                    2100 / i64::from(get_height(FontSize::FS_NORMAL)),
                    Self::scroll,
                ),
            },
            |this, w| {
                w.init_nested(WindowNumberEnum::WN_GAME_OPTIONS_ABOUT.into());

                this.text_position.set(credits_start(w));
            },
        );
    }

    /// Scroll the text by as many pixels as intervals passed.
    fn scroll(&self, w: WindowRef, count: u32) {
        let top = scrolling_text(w).pos_y();
        let position = self.text_position.get();
        let line_height = self.line_height.get();
        let position = scrolled_credits(position, count, line_height, top, credits_start(w));
        self.text_position.set(position);
        w.set_widget_dirty(WID_A_SCROLLING_TEXT);
    }
}

/// Where the credits are when they were at `position` and `count` intervals passed. Their widget is at
/// `top`, and they start at `start`.
fn scrolled_credits(position: i32, count: u32, line_height: i32, top: i32, start: i32) -> i32 {
    let position = position.wrapping_sub_unsigned(count);
    // If the last text has scrolled start a new from the start
    if position < top - NUM_CREDITS * line_height {
        start
    } else {
        position
    }
}

impl WindowHandler for AboutWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_A_WEBSITE => b"Website: https://www.openttd.org".to_vec(),
            WID_A_COPYRIGHT => {
                let year = Text(openttd_revision_year());
                get_string(STR_ABOUT_COPYRIGHT_OPENTTD, [year])
            }
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_A_SCROLLING_TEXT {
            return;
        }

        self.line_height.set(get_height(FontSize::FS_NORMAL));

        let widths = CREDITS
            .iter()
            .map(|str| get_string_bounding_box(str.as_bytes(), FontSize::FS_NORMAL).width);
        let d = Dimension {
            width: widths.fold(0, u32::max),
            height: (self.line_height.get() * NUM_VISIBLE_LINES).cast_unsigned(),
        };
        size.size = maxdim(size.size, d);
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_A_SCROLLING_TEXT {
            return;
        }

        let line_height = self.line_height.get();
        let style = TextStyle {
            colour: TextColour::TC_BLACK,
            align: StringAlignment::SA_LEFT.with(StringAlignment::SA_FORCE),
            ..TextStyle::DEFAULT
        };
        // Show all scrolling credits
        for (y, str) in visible_credits(self.text_position.get(), line_height, r) {
            draw_string(r.left, r.right, y, str.as_bytes(), style);
        }
    }
}

/// The lines of the credits that are drawn in `r`, each with its place, if the first is at `y`.
fn visible_credits(y: i32, line_height: i32, r: Rect) -> impl Iterator<Item = (i32, &'static str)> {
    let places = std::iter::successors(Some(y), move |y| Some(y + line_height));
    places
        .zip(CREDITS.iter().copied())
        .filter(move |&(y, _)| y >= r.top + 7 && y < r.bottom - line_height)
}

/// `ShowAboutWindow`.
pub(crate) fn show_about_window() {
    close_window_by_class(WindowClass::WC_GAME_OPTIONS, 0);
    AboutWindow::open();
}

/// `_nested_tooltips_widgets`.
#[rustfmt::skip]
const NESTED_TOOLTIPS_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_TT_BACKGROUND),
];

/// `_tool_tips_desc`.
pub(crate) static TOOL_TIPS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0), // Coordinates and sizes are not used,
    WindowClass::WC_TOOLTIPS,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::NoFocus).set(WindowDefaultFlag::NoClose),
    NESTED_TOOLTIPS_WIDGETS,
);

/// `TooltipsWindow`: window for displaying a tooltip.
struct TooltipsWindow {
    /// String to display as tooltip.
    text: EncodedString,
    /// Condition for closing the window.
    close_cond: TooltipCloseCondition,
}

impl TooltipsWindow {
    /// The constructor.
    fn open(parent: Option<WindowRef>, text: EncodedString, close_tooltip: TooltipCloseCondition) {
        new_window(
            &TOOL_TIPS_DESC,
            |_| Self {
                text,
                close_cond: close_tooltip,
            },
            |_, w| {
                w.set_parent(parent);

                w.init_nested(WindowNumber::from_base(0));

                w.set_flags(w.flags().reset(WindowFlag::WhiteBorder));
            },
        );
    }
}

impl WindowHandler for TooltipsWindow {
    fn on_initial_position(
        &self,
        _w: WindowRef,
        sm_width: i16,
        sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        let (sm_width, sm_height) = (i32::from(sm_width), i32::from(sm_height));
        let (screen_width, _) = screen_size();
        let cursor = cursor();
        let (pos, offs) = (cursor.pos.get(), cursor.total_offs.get());

        // Find the free screen space between the main toolbar at the top, and the statusbar at the
        // bottom. Add a fixed distance 2 so the tooltip floats free from both bars.
        let scr_top = get_main_view_top() + 2;
        let scr_bot = get_main_view_bottom() - 2;

        // Correctly position the tooltip position, watch out for window and cursor size
        // Clamp value to below main toolbar and above statusbar. If tooltip would
        // go below window, flip it so it is shown above the cursor
        let below = pos.y + cursor.total_size.get().y + offs.y + 5;
        let mut y = soft_clamp_int(below, scr_top, scr_bot);
        if y + sm_height > scr_bot {
            y = (pos.y + offs.y - 5).min(scr_bot) - sm_height;
        }
        let x = if sm_width >= screen_width {
            0
        } else {
            soft_clamp_int(pos.x - (sm_width >> 1), 0, screen_width - sm_width)
        };

        Point { x, y }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_TT_BACKGROUND {
            return;
        }

        let str = self.text.get_decoded_string();
        let width = get_string_bounding_box(&str, FontSize::FS_NORMAL).width;
        let width = width.min(scale_gui_trad(194).cast_unsigned());
        let height = get_string_height(&str, width.cast_signed(), FontSize::FS_NORMAL);

        // Increase slightly to have some space around the box.
        let (framerect, fullbevel) = (widget_dimensions().framerect, widget_dimensions().fullbevel);
        size.size = Dimension {
            width: width + framerect.horizontal() + fullbevel.horizontal(),
            height: height.cast_unsigned() + framerect.vertical() + fullbevel.vertical(),
        };
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_TT_BACKGROUND {
            return;
        }
        let dimensions = widget_dimensions();
        gfx_fill_rect(r, Fill::Opaque(PC_BLACK));
        gfx_fill_rect(r.shrink(dimensions.bevel), Fill::Opaque(PC_LIGHT_YELLOW));

        draw_string_multi_line(
            r.shrink(dimensions.framerect).shrink(dimensions.fullbevel),
            &self.text.get_decoded_string(),
            TextStyle {
                colour: TextColour::TC_BLACK,
                ..CENTRED
            },
        );
    }

    fn on_mouse_loop(&self, w: WindowRef) {
        // Always close tooltips when the cursor is not in our window.
        if !cursor().in_window.get() {
            w.close(0);
            return;
        }

        // We can show tooltips while dragging tools. These are shown as long as
        // we are dragging the tool. Normal tooltips work with hover or rmb.
        let is_over = match self.close_cond {
            TooltipCloseCondition::TCC_RIGHT_CLICK => !right_button_down(),
            TooltipCloseCondition::TCC_HOVER => !mouse_hovering(),
            TooltipCloseCondition::TCC_EXIT_VIEWPORT => {
                let Point { x, y } = cursor().pos.get();
                let viewport = find_window_from_pt(x, y).and_then(WindowRef::viewport);
                !viewport.is_some_and(|vp| is_pt_in_viewport(vp, x, y))
            }
            // `TCC_NONE`
            _ => false,
        };
        if is_over {
            w.close(0);
        }
    }
}

/// `GuiShowTooltips`: shows a tooltip.
///
/// `parent` is the window this tooltip is related to, `text` the string to be displayed, which may
/// include encoded parameters, and `close_tooltip` the condition under which the tooltip closes.
pub(crate) fn gui_show_tooltips(
    parent: Option<WindowRef>,
    text: &EncodedString,
    close_tooltip: TooltipCloseCondition,
) {
    show_tooltips(parent, text.is_empty(), || text.clone(), close_tooltip);
}

/// [`gui_show_tooltips`], which copies the string only for a window.
fn show_tooltips(
    parent: Option<WindowRef>,
    is_empty: bool,
    text: impl FnOnce() -> EncodedString,
    close_tooltip: TooltipCloseCondition,
) {
    let number = WindowNumber::from_base(0);
    close_window_by_id(WindowClass::WC_TOOLTIPS, number, false, 0);

    if is_empty || !cursor().in_window.get() {
        return;
    }

    TooltipsWindow::open(parent, text(), close_tooltip);
}

/// `QueryStringWindow`: class for the string query window.
struct QueryStringWindow {
    /// Editbox.
    editbox: QueryString,
    /// `QueryString::handled`: whether the parent has its answer.
    handled: Cell<bool>,
    /// Last started user action.
    last_user_action: Cell<WidgetID>,
}

/// The number of the parent's window, which is the ID of its station or waypoint.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original converts the WindowNumber to a StationID"
)]
fn station_of(parent: WindowRef) -> StationID {
    StationID::from_base(parent.window_number().base() as u16)
}

/// The parent, which gets the text.
fn parent_of(w: WindowRef) -> WindowRef {
    w.parent().expect("the window has a parent")
}

/// Highlight the rectangle of the parent's station or waypoint, or no longer.
fn set_viewport_rect(w: WindowRef, sel: bool) {
    let index = station_of(parent_of(w));
    if is_station(index) {
        // this is a station
        set_viewport_station_rect(index, sel);
    } else {
        // this is a waypoint
        set_viewport_waypoint_rect(index, sel);
    }
}

impl QueryStringWindow {
    /// The constructor.
    fn open(
        str: &[u8],
        caption: StringID,
        (max_bytes, max_chars): (u32, u32),
        parent: WindowRef,
        afilter: CharSetFilter,
        flags: QueryStringFlags,
    ) {
        new_window(
            &QUERY_STRING_DESC,
            |_| Self {
                editbox: QueryString::new(max_bytes as usize, max_chars as usize),
                handled: Cell::new(false),
                last_user_action: Cell::new(INVALID_WIDGET),
            },
            |this, w| {
                this.editbox.assign(str);

                if !flags.test(QueryStringFlag::AcceptUnchanged) {
                    this.editbox.keep_original();
                }

                w.set_query_string(WID_QS_TEXT, |this: &Self| &this.editbox);
                this.editbox.set_caption(caption);
                this.editbox.set_cancel_button(WID_QS_CANCEL);
                this.editbox.set_ok_button(WID_QS_OK);
                this.editbox.with_text(|text| text.afilter = afilter);

                w.create_nested_tree();
                let plane = |flag| if flags.test(flag) { 0 } else { SZSP_NONE };
                w.set_displayed_plane(WID_QS_DEFAULT_SEL, plane(QueryStringFlag::EnableDefault));
                w.set_displayed_plane(WID_QS_MOVE_SEL, plane(QueryStringFlag::EnableMove));
                w.finish_init_nested(WindowNumberEnum::WN_QUERY_STRING.into());

                w.set_parent(Some(parent));

                w.set_focused_widget(WID_QS_TEXT);
            },
        );
    }

    /// `OnOk`.
    fn on_ok(&self, w: WindowRef) {
        if self.editbox.is_changed() {
            native_assert!(w.parent().is_some());

            let text = self.editbox.text();
            parent_of(w).on_query_text_finished(Some(&text));
            self.handled.set(true);
        }
    }
}

impl WindowHandler for QueryStringWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_QS_CAPTION {
            return get_string(self.editbox.caption(), []);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_QS_DEFAULT | WID_QS_OK | WID_QS_CANCEL => {
                if widget == WID_QS_DEFAULT {
                    self.editbox.delete_all();
                }
                if widget != WID_QS_CANCEL {
                    self.on_ok(w);
                }
                w.close(0);
            }

            WID_QS_MOVE => {
                self.last_user_action.set(widget);

                set_viewport_rect(w, !w.is_widget_lowered(WID_QS_MOVE));

                handle_place_push_button(w, WID_QS_MOVE, SPR_CURSOR_SIGN, HighLightStyle::HT_RECT);
            }

            _ => {}
        }
    }

    fn on_place_object(&self, w: WindowRef, _pt: Point, tile: TileIndex) {
        match self.last_user_action.get() {
            // Move name button
            WID_QS_MOVE => {
                let index = station_of(parent_of(w));
                if is_station(index) {
                    // this is a station
                    CmdMoveStationName {
                        station_id: index,
                        tile,
                    }
                    .post(
                        STR_ERROR_CAN_T_MOVE_STATION_NAME,
                        CommandCallback::CcMoveStationName,
                    );
                } else {
                    // this is a waypoint
                    CmdMoveWaypointName {
                        waypoint_id: index,
                        tile,
                    }
                    .post(
                        STR_ERROR_CAN_T_MOVE_WAYPOINT_NAME,
                        CommandCallback::CcMoveWaypointName,
                    );
                }
            }

            _ => not_reached(),
        }
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        set_viewport_rect(w, false);

        w.raise_buttons(false);
    }

    fn close(&self, w: WindowRef, _data: i32) {
        if let Some(parent) = w.parent() {
            match parent.window_class() {
                WindowClass::WC_STATION_VIEW => {
                    set_viewport_station_rect(station_of(parent), false);
                }
                WindowClass::WC_WAYPOINT_VIEW => {
                    set_viewport_waypoint_rect(station_of(parent), false);
                }
                _ => {}
            }

            if !self.handled.get() {
                w.set_parent(None); // so parent doesn't try to close us again
                parent.on_query_text_finished(None);
            }
        }

        w.base_close();
    }
}

/// `_nested_query_string_widgets`.
#[rustfmt::skip]
const NESTED_QUERY_STRING_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_QS_CAPTION), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_QS_TEXT), set_minimal_size(256, 0), set_fill(1, 0), set_padding(2, 2, 2, 2),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_QS_DEFAULT_SEL),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_QS_DEFAULT), set_minimal_size(65, 12), set_fill(1, 1), set_string_tip(STR_BUTTON_DEFAULT, STR_NULL),
        end_container(),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_QS_CANCEL), set_minimal_size(65, 12), set_fill(1, 1), set_string_tip(STR_BUTTON_CANCEL, STR_NULL),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_QS_OK), set_minimal_size(65, 12), set_fill(1, 1), set_string_tip(STR_BUTTON_OK, STR_NULL),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_QS_MOVE_SEL),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_QS_MOVE), set_minimal_size(65, 12), set_fill(1, 1), set_string_tip(STR_BUTTON_MOVE, STR_NULL),
        end_container(),
    end_container(),
];

/// `_query_string_desc`.
pub(crate) static QUERY_STRING_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_QUERY_STRING,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_QUERY_STRING_WIDGETS,
);

/// `ShowQueryString`: show a query popup window with a textbox in it. `parent` gets the text as
/// `on_query_text_finished(Some(text))`, or `None` if the player cancels.
///
/// `str` is the text shown in the textbox, `caption` the text shown in the caption of the window,
/// `maxsize` the maximum size in bytes or characters (including terminating '\0') depending on the
/// flags, and `afilter` filters out unwanted character input.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's MAX_CHAR_LENGTH is an int"
)]
pub(crate) fn show_query_string(
    str: &[u8],
    caption: StringID,
    maxsize: u32,
    parent: WindowRef,
    afilter: CharSetFilter,
    flags: QueryStringFlags,
) {
    close_window_by_class(WindowClass::WC_QUERY_STRING, 0);
    let char_length = if flags.test(QueryStringFlag::LengthIsInChars) {
        MAX_CHAR_LENGTH as u32
    } else {
        1
    };
    let max_bytes = char_length.wrapping_mul(maxsize);
    QueryStringWindow::open(str, caption, (max_bytes, maxsize), parent, afilter, flags);
}

/// `QueryWindow`: window used for asking the user a YES/NO question.
struct QueryWindow {
    /// Callback function executed on closing of popup. It gets the parent, and true if 'yes'
    /// clicked, false otherwise
    proc: Cell<Option<QueryCallbackProc>>,
    /// Caption for query window.
    caption: EncodedString,
    /// Message for query window.
    message: EncodedString,
}

impl QueryWindow {
    /// The constructor.
    fn open(
        caption: EncodedString,
        message: EncodedString,
        parent: WindowRef,
        callback: Option<QueryCallbackProc>,
    ) -> WindowRef {
        new_window(
            &QUERY_DESC,
            |_| Self {
                proc: Cell::new(callback),
                caption,
                message,
            },
            |_, w| {
                w.set_parent(Some(parent));

                w.create_nested_tree();
                w.finish_init_nested(WindowNumberEnum::WN_CONFIRM_POPUP_QUERY.into());
            },
        )
    }
}

impl WindowHandler for QueryWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        if let Some(proc) = self.proc.get() {
            proc.call(parent_of(w), false);
        }
        w.base_close();
    }

    fn find_window_placement_and_resize(
        &self,
        w: WindowRef,
        _def_width: i32,
        _def_height: i32,
        _allow_resize: bool,
    ) {
        // Position query window over the calling window, ensuring it's within screen bounds.
        let parent = parent_of(w);
        let (screen_width, screen_height) = screen_size();
        let left = parent.left() + (parent.width() / 2) - (w.width() / 2);
        w.set_left(soft_clamp_int(left, 0, screen_width - w.width()));
        let top = parent.top() + (parent.height() / 2) - (w.height() / 2);
        w.set_top(soft_clamp_int(top, 0, screen_height - w.height()));
        w.set_dirty();
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_Q_CAPTION {
            return self.caption.get_decoded_string();
        }
        WindowRef::base_get_widget_string(stringid)
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_Q_TEXT {
            return;
        }

        let message = self.message.get_decoded_string();
        size.size = get_string_multi_line_bounding_box(&message, size.size);
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_Q_TEXT {
            return;
        }

        draw_string_multi_line(r, &self.message.get_decoded_string(), CENTRED);
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_Q_YES => {
                // in the Generate New World window, clicking 'Yes' causes
                // CloseNonVitalWindows() to be called - we shouldn't be in a window then
                // Prevent the destructor calling the callback function
                let proc = self.proc.take();
                let parent = parent_of(w);
                w.close(0);
                if let Some(proc) = proc {
                    proc.call(parent, true);
                }
            }
            WID_Q_NO => w.close(0),
            _ => {}
        }
    }

    fn on_key_press(&self, w: WindowRef, _key: u32, keycode: u16) -> EventState {
        // ESC closes the window, Enter confirms the action
        let keycode = WindowKeyCodes::from_underlying(keycode);
        match keycode {
            WindowKeyCodes::WKC_RETURN
            | WindowKeyCodes::WKC_NUM_ENTER
            | WindowKeyCodes::WKC_ESC => {
                if keycode != WindowKeyCodes::WKC_ESC
                    && let Some(proc) = self.proc.get()
                {
                    // The callback is still set meanwhile: one that closes this window is called
                    // again.
                    proc.call(parent_of(w), true);
                    self.proc.set(None);
                }
                w.close(0);
                EventState::ES_HANDLED
            }
            _ => EventState::ES_NOT_HANDLED,
        }
    }
}

/// The spaces of the question, unscaled.
const UNSCALED: WidgetDimensions = WidgetDimensions::UNSCALED;
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's SetPIP takes uint8_t"
)]
const VSEP_WIDE: u8 = UNSCALED.vsep_wide as u8;
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's SetPIP takes uint8_t"
)]
const HSEP_INDENT: u8 = UNSCALED.hsep_indent as u8;

/// `_nested_query_widgets`.
#[rustfmt::skip]
const NESTED_QUERY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_RED),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_RED, WID_Q_CAPTION),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_RED),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, VSEP_WIDE, 0), set_padding_rect(UNSCALED.modalpopup),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_Q_TEXT), set_minimal_size(200, 12),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(HSEP_INDENT, HSEP_INDENT, HSEP_INDENT),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_Q_NO), set_minimal_size(71, 12), set_fill(1, 1), set_string_tip(STR_QUIT_NO, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_Q_YES), set_minimal_size(71, 12), set_fill(1, 1), set_string_tip(STR_QUIT_YES, STR_NULL),
            end_container(),
        end_container(),
    end_container(),
];

/// `_query_desc`.
pub(crate) static QUERY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_CONFIRM_POPUP_QUERY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Modal),
    NESTED_QUERY_WIDGETS,
);

/// `ShowQuery`: show a confirmation window with standard 'yes' and 'no' buttons. The window is
/// aligned to the centre of its parent.
///
/// `caption` is the string shown as window caption, and `message` the one that will be shown for the
/// window. `parent` is the parent window; if there is none the parent becomes the main window.
/// `callback` gets the answer, and `focus` is whether the window should be focussed.
pub(crate) fn show_query(
    caption: EncodedString,
    message: EncodedString,
    parent: Option<WindowRef>,
    callback: Option<QueryCallbackProc>,
    focus: bool,
) {
    let parent = parent.unwrap_or_else(get_main_window);

    for w in windows_from_back() {
        if w.window_class() != WindowClass::WC_CONFIRM_POPUP_QUERY {
            continue;
        }

        let proc = w.with_state(|this: &QueryWindow| this.proc.get());
        native_assert!(proc.is_some());
        if w.parent() != Some(parent) || proc != Some(callback) {
            continue;
        }

        w.close(0);
        break;
    }

    let q = QueryWindow::open(caption, message, parent, callback);
    if focus {
        set_focused_window(Some(q));
    }
}

/* Exports for the C++ faces of textbuf_gui.h and window_gui.h. */

/// The `EncodedString` whose bytes C++ passes.
///
/// # Safety
/// The span views live bytes of an `EncodedString`.
#[expect(unsafe_code, reason = "copies the caller's string")]
unsafe fn encoded(span: ByteSpan) -> EncodedString {
    // SAFETY: This function's contract; the borrow ends with the copy.
    EncodedString::from_native(unsafe { span.bytes() })
}

/// `GuiShowTooltips`.
///
/// # Safety
/// `parent` is a live window or null, and `text` views the bytes of an `EncodedString`.
#[expect(unsafe_code, reason = "a C ABI export over the caller's string")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_gui_show_tooltips(
    parent: *mut WindowRecord,
    text: ByteSpan,
    close_tooltip: TooltipCloseCondition,
) {
    let parent = WindowRef::from_ptr(parent);
    // SAFETY: This function's contract: the caller's string outlives the call.
    let copy = || unsafe { encoded(text) };
    show_tooltips(parent, text.size == 0, copy, close_tooltip);
}

/// `ShowQueryString`.
///
/// # Safety
/// `str` views live bytes, and `parent` is a live window.
#[expect(unsafe_code, reason = "a C ABI export over the caller's string")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_query_string(
    str: ByteSpan,
    caption: StringID,
    maxsize: u32,
    parent: *mut WindowRecord,
    afilter: CharSetFilter,
    flags: QueryStringFlags,
) {
    // SAFETY: This function's contract. The copy outlives the windows that close meanwhile, one of
    // which may own the bytes.
    let str = unsafe { str.bytes() }.to_vec();
    show_query_string(
        &str,
        caption,
        maxsize,
        WindowRef::new(parent),
        afilter,
        flags,
    );
}

/// `ShowQuery`. `callback` is the address of a `QueryCallbackProc`, or null.
///
/// # Safety
/// The spans view the bytes of `EncodedString`s, and `parent` is a live window or null.
#[expect(unsafe_code, reason = "a C ABI export over the caller's strings")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_query(
    caption: ByteSpan,
    message: ByteSpan,
    parent: *mut WindowRecord,
    callback: *mut c_void,
    focus: bool,
) {
    // SAFETY: This function's contract.
    let (caption, message) = unsafe { (encoded(caption), encoded(message)) };
    // SAFETY: As above.
    let callback = unsafe { NativeQueryCallback::from_ptr(callback) };
    show_query(
        caption,
        message,
        WindowRef::from_ptr(parent),
        callback.map(QueryCallbackProc::Native),
        focus,
    );
}

#[cfg(test)]
mod tests;
