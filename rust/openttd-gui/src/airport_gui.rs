/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The GUI for airports (`airport_gui.cpp`): the toolbar and the picker of airports that it opens. The
//! callback of the command stands in `airport_gui.rs` of the core.
//!
//! # Safety
//! The static of this module is read and written on the thread that holds the game state alone, by
//! one load or store of a member each.

use crate::dropdown::show_drop_down_list;
use crate::newgrf_badge_gui::draw_badge_name_list;
use crate::picker_gui::{close_select_station_window, picker_window_base_close};
use crate::rail_gui::pip;
use crate::station_gui::{
    StationCoverageType, StationPickerCmd, check_redraw_station_coverage,
    draw_station_coverage_area_text, show_select_station_if_needed,
};
use crate::terraform_gui::{gui_place_proc_drag_xy, show_terraform_toolbar};
use openttd_kernels::direction_type::Direction;
use openttd_kernels::economy_type::Price;
use openttd_kernels::gfx_type::{Colours, FontSize, SpriteID, TextColour};
use openttd_kernels::gui_api::{
    ANIMCURSOR_DEMOLISH, AirportClassID, AirportSpecRef, AirportTypes, ArrowWidgetValues,
    CmdBuildAirport, CommandCallback, CompanyRef, Dimension, DropDownList, DropDownOptions,
    EventState, Fill, GameState, HighLightStyle, Hotkey, HotkeyList, INVALID_WIDGET,
    NWidContainerFlag, NWidContainerFlags, NWidgetPart, PC_BLACK, Point, PostedCommand, Priority,
    Rect, RustWindowDesc, SPR_CURSOR_AIRPORT, SPR_IMG_AIRPORT, SPR_IMG_DYNAMITE, THD, TPeriod,
    TextStyle, TileArea, Trigger, VehicleType, ViewportDragDropSelectionProcess,
    ViewportPlaceMethod, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowCalendarTimer,
    WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, airport_class_count, airport_class_name, airport_class_spec_count,
    align_initial_construction_toolbar, allocate_window_desc_front,
    can_build_vehicle_infrastructure, centre_bounds, clamp, close_window_by_class,
    close_window_by_id, ctrl_pressed, draw_sprite, draw_string, draw_string_multi_line, game_mode,
    get_company_palette, get_height, get_sprite_size, get_string, get_string_bounding_box,
    get_string_multi_line_bounding_box, gfx_fill_rect, gui_zoom, handle_place_push_button,
    local_company, make_drop_down_list_string_item, maxdim, new_window, place_proc_demolish_area,
    price, resize_window, set_tile_select_big_size, set_tile_select_size,
    set_viewport_catchment_station, settings_client, settings_game, snd_click_beep,
    using_wallclock_units, vp_select_tiles_with_method, widget_dimensions,
};
use openttd_kernels::newgrf_callbacks::CallbackID;
use openttd_kernels::openttd::GameMode;
use openttd_kernels::road_type::RoadTramType;
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::station_type::{CA_UNMODIFIED, StationID};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_ERROR_CAN_T_BUILD_AIRPORT_HERE, STR_NULL, STR_STATION_BUILD_AIRPORT_CAPTION,
    STR_STATION_BUILD_AIRPORT_CLASS_LABEL, STR_STATION_BUILD_AIRPORT_LAYOUT_NAME,
    STR_STATION_BUILD_AIRPORT_TOOLTIP, STR_STATION_BUILD_COVERAGE_AREA_OFF_TOOLTIP,
    STR_STATION_BUILD_COVERAGE_AREA_ON_TOOLTIP, STR_STATION_BUILD_COVERAGE_AREA_TITLE,
    STR_STATION_BUILD_COVERAGE_OFF, STR_STATION_BUILD_COVERAGE_ON,
    STR_STATION_BUILD_INFRASTRUCTURE_COST_PERIOD, STR_STATION_BUILD_INFRASTRUCTURE_COST_YEAR,
    STR_STATION_BUILD_NOISE, STR_STATION_BUILD_ORIENTATION,
    STR_TOOLBAR_AIRCRAFT_BUILD_AIRPORT_TOOLTIP, STR_TOOLBAR_AIRCRAFT_CAPTION,
    STR_TOOLBAR_DISABLED_NO_VEHICLE_AVAILABLE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS, STR_UNDEFINED,
};
use openttd_kernels::tile_type::{TILE_SIZE, TileIndex};
use openttd_kernels::transport_type::TransportType;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_arrow_widget_type_tip,
    set_fill, set_matrix_data_tip, set_minimal_size, set_minimal_text_lines, set_padding_rect,
    set_pip, set_pip_ratio, set_resize, set_scrollbar, set_sprite_tip, set_string_tip,
    set_tool_tip, set_toolbar_minimal_size, set_toolbar_spacer_minimal_size,
};
use openttd_kernels::widgets::{
    WID_AP_ACCEPTANCE, WID_AP_AIRPORT_LIST, WID_AP_AIRPORT_SPRITE, WID_AP_BTN_DOHILIGHT,
    WID_AP_BTN_DONTHILIGHT, WID_AP_CLASS_DROPDOWN, WID_AP_EXTRA_TEXT, WID_AP_LAYOUT_DECREASE,
    WID_AP_LAYOUT_INCREASE, WID_AP_LAYOUT_NUM, WID_AP_SCROLLBAR, WID_AT_AIRPORT, WID_AT_DEMOLISH,
};
use std::cell::Cell;

/// The statics of the original's file.
struct AirportGui {
    /// `_selected_airport_class`: the currently visible airport class.
    class: Cell<AirportClassID>,
    /// `_selected_airport_index`: the index of the selected airport in the current class or -1.
    index: Cell<i32>,
    /// `_selected_airport_layout`: selected airport layout number.
    layout: Cell<u8>,
}

static AIRPORT_GUI: GameState<AirportGui> = GameState::new(AirportGui {
    class: Cell::new(AirportClassID::APC_SMALL),
    index: Cell::new(0),
    layout: Cell::new(0),
});

/// The statics, whose members are loaded and stored one by one.
#[expect(unsafe_code, reason = "names the module's static")]
fn airport_gui() -> &'static AirportGui {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*AIRPORT_GUI.get() }
}

/// `TRANSPORT_AIR`, the number of the windows of this file.
const AIR_WINDOW: WindowNumber =
    WindowNumber::from_base(TransportType::TRANSPORT_AIR.to_underlying() as i32);

/// `AirportClass::Get(_selected_airport_class)->GetSpec(_selected_airport_index)`, or none if no
/// airport is selected.
fn selected_airport_spec() -> Option<AirportSpecRef> {
    let state = airport_gui();
    if state.index.get() == -1 {
        return None;
    }
    let spec = AirportSpecRef::of_class(state.class.get(), state.index.get());
    Some(spec.expect("the selected index is one of the class"))
}

/// The command that builds an airport, with the selection of when it was placed.
#[derive(Clone, Copy)]
struct BuildAirport {
    tile: TileIndex,
    airport_type: u8,
    layout: u8,
    adjacent: bool,
}

impl StationPickerCmd for BuildAirport {
    fn call(self, test: bool, to_join: StationID) -> bool {
        let command = CmdBuildAirport {
            tile: self.tile,
            airport_type: self.airport_type,
            layout: self.layout,
            station_to_join: if test { StationID::Invalid } else { to_join },
            allow_adjacent: self.adjacent,
        };
        if test {
            command.would_succeed()
        } else {
            command.post(
                STR_ERROR_CAN_T_BUILD_AIRPORT_HERE,
                CommandCallback::CcBuildAirport,
            )
        }
    }
}

/// `PlaceAirport`: place an airport. `tile` is the position to put the new airport.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "TileArea takes the int extents as uint16_t"
)]
fn place_airport(tile: TileIndex) {
    let Some(r#as) = selected_airport_spec() else {
        return;
    };

    let proc = BuildAirport {
        tile,
        airport_type: r#as.get_index(),
        layout: airport_gui().layout.get(),
        adjacent: ctrl_pressed(),
    };

    let size = THD.size();
    let tiles = |extent: i32| (extent / TILE_SIZE.cast_signed()) as u16;
    show_select_station_if_needed(TileArea::new(tile, tiles(size.x), tiles(size.y)), proc);
}

/// `BuildAirToolbarWindow`: airport build toolbar window handler.
struct BuildAirToolbarWindow {
    /// Last started user action.
    last_user_action: Cell<WidgetID>,
}

impl BuildAirToolbarWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &AIR_TOOLBAR_DESC,
            |_| Self {
                last_user_action: Cell::new(INVALID_WIDGET),
            },
            |this, w| {
                w.init_nested(window_number);
                this.on_invalidate_data(w, 0, true);
                if settings_client().gui.link_terraform_toolbar.get() {
                    show_terraform_toolbar(Some(w));
                }
            },
        )
    }

    /// `AirportToolbarGlobalHotkeys`: handler for global hotkeys of the window. Returns `ES_HANDLED`
    /// if hotkey was accepted.
    extern "C" fn airport_toolbar_global_hotkeys(hotkey: i32) -> EventState {
        if game_mode() != GameMode::GM_NORMAL {
            return EventState::ES_NOT_HANDLED;
        }
        show_build_air_toolbar().map_or(EventState::ES_NOT_HANDLED, |w| w.on_hotkey(hotkey))
    }
}

/// `BuildAirToolbarWindow::hotkeys`.
static AIR_TOOLBAR_HOTKEYS: HotkeyList = HotkeyList::new(
    "airtoolbar",
    &[
        Hotkey::new(&[b'1' as u16], "airport", WID_AT_AIRPORT),
        Hotkey::new(&[b'2' as u16], "demolish", WID_AT_DEMOLISH),
    ],
    Some(BuildAirToolbarWindow::airport_toolbar_global_hotkeys),
);

/// Close the picker of airports.
fn close_airport_picker() {
    close_window_by_id(WindowClass::WC_BUILD_STATION, AIR_WINDOW, true, 0);
}

impl WindowHandler for BuildAirToolbarWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        if w.is_widget_lowered(WID_AT_AIRPORT) {
            set_viewport_catchment_station(None, true);
        }
        if settings_client().gui.link_terraform_toolbar.get() {
            let landscaping = WindowClass::WC_SCEN_LAND_GEN;
            close_window_by_id(landscaping, WindowNumber::from_base(0), false, 0);
        }
        w.base_close();
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        let can_build = can_build_vehicle_infrastructure(
            VehicleType::VEH_AIRCRAFT,
            RoadTramType::RTT_ROAD,
            shared(),
        );
        w.set_widget_disabled_state(WID_AT_AIRPORT, !can_build);
        let button = w.core_widget(WID_AT_AIRPORT);
        if can_build {
            button.set_tool_tip(STR_TOOLBAR_AIRCRAFT_BUILD_AIRPORT_TOOLTIP);
        } else {
            close_airport_picker();

            /* Show in the tooltip why this button is disabled. */
            button.set_tool_tip(STR_TOOLBAR_DISABLED_NO_VEHICLE_AVAILABLE);
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_AT_AIRPORT => {
                let mode = HighLightStyle::HT_RECT;
                if handle_place_push_button(w, widget, SPR_CURSOR_AIRPORT, mode) {
                    show_build_airport_picker(w);
                    self.last_user_action.set(widget);
                }
            }

            WID_AT_DEMOLISH => {
                let area = HighLightStyle::HT_RECT.with(HighLightStyle::HT_DIAGONAL);
                handle_place_push_button(w, widget, ANIMCURSOR_DEMOLISH, area);
                self.last_user_action.set(widget);
            }

            _ => {}
        }
    }

    fn on_place_object(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        match self.last_user_action.get() {
            WID_AT_AIRPORT => place_airport(tile),

            WID_AT_DEMOLISH => place_proc_demolish_area(tile),

            _ => not_reached(),
        }
    }

    fn on_place_drag(
        &self,
        _w: WindowRef,
        select_method: ViewportPlaceMethod,
        _select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
    ) {
        vp_select_tiles_with_method(pt.x, pt.y, select_method);
    }

    fn on_initial_position(
        &self,
        _w: WindowRef,
        sm_width: i16,
        _sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        align_initial_construction_toolbar(sm_width.into())
    }

    fn on_place_mouse_up(
        &self,
        _w: WindowRef,
        _select_method: ViewportPlaceMethod,
        select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
        start_tile: TileIndex,
        end_tile: TileIndex,
    ) {
        if pt.x != -1 && select_proc == ViewportDragDropSelectionProcess::DDSP_DEMOLISH_AREA {
            gui_place_proc_drag_xy(select_proc, start_tile, end_tile);
        }
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        if w.is_widget_lowered(WID_AT_AIRPORT) {
            set_viewport_catchment_station(None, true);
        }

        w.raise_buttons(false);

        close_airport_picker();
        close_select_station_window();
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_AIR_TOOLBAR_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_TOOLBAR_AIRCRAFT_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_AT_AIRPORT), set_fill(0, 1), set_toolbar_minimal_size(2), set_sprite_tip(SPR_IMG_AIRPORT, STR_TOOLBAR_AIRCRAFT_BUILD_AIRPORT_TOOLTIP),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_toolbar_spacer_minimal_size(), set_fill(1, 1), end_container(),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_AT_DEMOLISH), set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_DYNAMITE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC),
    end_container(),
];

/// `_air_toolbar_desc`.
pub(crate) static AIR_TOOLBAR_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "toolbar_air",
    (0, 0),
    WindowClass::WC_BUILD_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_AIR_TOOLBAR_WIDGETS,
)
.with_hotkeys(&AIR_TOOLBAR_HOTKEYS);

/// `ShowBuildAirToolbar`: open the build airport toolbar window.
///
/// If the terraform toolbar is linked to the toolbar, that window is also opened. Returns the newly
/// opened airport toolbar, or none if the toolbar could not be opened.
pub(crate) fn show_build_air_toolbar() -> Option<WindowRef> {
    if !CompanyRef::is_valid_id(local_company(shared())) {
        return None;
    }

    close_window_by_class(WindowClass::WC_BUILD_TOOLBAR, 0);
    allocate_window_desc_front(&AIR_TOOLBAR_DESC, AIR_WINDOW, BuildAirToolbarWindow::open)
}

/// The classes of airports, each by its number.
fn iterate_airport_classes() -> impl Iterator<Item = AirportClassID> {
    (0..airport_class_count()).map(airport_class_id)
}

/// The class of a number, which is one of a class.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's conversion to AirportClassID, a uint8_t"
)]
const fn airport_class_id(number: u32) -> AirportClassID {
    AirportClassID::from_underlying(number as u8)
}

/// `AirportSpec::Get(i)` of each number from `first` on that is enabled.
fn iterate_enabled_airports(first: AirportTypes) -> impl Iterator<Item = AirportSpecRef> {
    let types = first.to_underlying()..AirportTypes::NUM_AIRPORTS.to_underlying();
    types.map(AirportSpecRef::get).filter(|r#as| r#as.enabled())
}

/// The numbers of the layouts of an airport.
#[expect(
    clippy::cast_possible_truncation,
    reason = "static_cast<uint8_t>(as->layouts.size())"
)]
fn layouts_of(r#as: AirportSpecRef) -> std::ops::Range<u8> {
    0..r#as.layout_count() as u8
}

/// The radius of the area that an airport serves.
fn catchment_radius(r#as: AirportSpecRef) -> i32 {
    if settings_game().station.modified_catchment.get() {
        r#as.catchment().into()
    } else {
        CA_UNMODIFIED.cast_signed()
    }
}

/// `BuildAirportWindow`.
struct BuildAirportWindow {
    /// Cached airport preview sprite.
    preview_sprite: Cell<SpriteID>,
    line_height: Cell<i32>,
    _yearly_interval: WindowCalendarTimer<Self>,
}

impl BuildAirportWindow {
    /// `BuildAirportClassDropDown`: build a dropdown list of available airport classes.
    fn build_airport_class_drop_down() -> DropDownList {
        let mut list = DropDownList::new();

        for cls in iterate_airport_classes() {
            let name = get_string(airport_class_name(cls), []);
            let value = cls.to_underlying().into();
            list.push(make_drop_down_list_string_item(name, value, false, false));
        }

        list
    }

    /// The constructor.
    fn open(parent: WindowRef) -> WindowRef {
        new_window(
            &BUILD_AIRPORT_DESC,
            |w| Self {
                preview_sprite: Cell::new(0),
                line_height: Cell::new(0),
                _yearly_interval: WindowCalendarTimer::new(
                    w,
                    TPeriod {
                        trigger: Trigger::YEAR,
                        priority: Priority::NONE,
                    },
                    |_, w| w.invalidate_data(0, true),
                ),
            },
            |this, w| {
                w.set_parent(Some(parent));
                w.create_nested_tree();

                let vscroll = w.scrollbar(WID_AP_SCROLLBAR);
                vscroll.set_capacity(5);
                let _ = vscroll.set_position(0);

                w.finish_init_nested(AIR_WINDOW);

                Self::show_coverage_buttons(w);
                this.on_invalidate_data(w, 0, true);

                this.correct_selection(w);
            },
        )
    }

    /// The end of the constructor: choose an airport that there is, by the last choice.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "static_cast<uint8_t>(as->layouts.size() - 1)"
    )]
    fn correct_selection(&self, w: WindowRef) {
        let state = airport_gui();

        /* Ensure airport class is valid (changing NewGRFs). */
        let last = airport_class_id(airport_class_count().wrapping_sub(1));
        let class = state.class.get().to_underlying();
        let first = AirportClassID::APC_BEGIN.to_underlying();
        let class = AirportClassID::from_underlying(clamp(class, first, last.to_underlying()));
        state.class.set(class);
        let spec_count = airport_class_spec_count(class);
        w.scrollbar(WID_AP_SCROLLBAR).set_count(spec_count as usize);

        /* Ensure the airport index is valid for this class (changing NewGRFs). */
        let last_index = spec_count.wrapping_sub(1).cast_signed();
        state.index.set(clamp(state.index.get(), -1, last_index));

        /* Only when no valid airport was selected, we want to select the first airport. */
        if let Some(r#as) = selected_airport_spec()
            && r#as.is_available()
        {
            /* Ensure the airport layout is valid. */
            let last_layout = r#as.layout_count().wrapping_sub(1) as u8;
            state.layout.set(clamp(state.layout.get(), 0, last_layout));
            self.update_select_size(w);
            return;
        }

        self.select_first_available_airport(w, true);
    }

    /// Lower the button for whether to show the coverage.
    fn show_coverage_buttons(w: WindowRef) {
        let show = settings_client().gui.station_show_coverage.get();
        w.set_widget_lowered_state(WID_AP_BTN_DONTHILIGHT, !show);
        w.set_widget_lowered_state(WID_AP_BTN_DOHILIGHT, show);
    }

    /// `SelectOtherAirport`.
    fn select_other_airport(&self, w: WindowRef, airport_index: i32) {
        airport_gui().index.set(airport_index);
        airport_gui().layout.set(0);

        self.update_select_size(w);
        w.set_dirty();
    }

    /// `UpdateSelectSize`.
    fn update_select_size(&self, w: WindowRef) {
        let Some(r#as) = selected_airport_spec() else {
            set_tile_select_size(1, 1);
            w.disable_widget(WID_AP_LAYOUT_DECREASE);
            w.disable_widget(WID_AP_LAYOUT_INCREASE);
            return;
        };

        let layout = airport_gui().layout.get();
        let mut size = (r#as.size_x().into(), r#as.size_y().into());
        let rotation = r#as.layout_rotation(layout);
        if rotation == Direction::DIR_E || rotation == Direction::DIR_W {
            size = (size.1, size.0);
        }
        set_tile_select_size(size.0, size.1);

        self.preview_sprite
            .set(r#as.get_custom_airport_sprite(layout));

        w.set_widget_disabled_state(WID_AP_LAYOUT_DECREASE, layout == 0);
        let is_last = usize::from(layout) + 1 >= r#as.layout_count();
        w.set_widget_disabled_state(WID_AP_LAYOUT_INCREASE, is_last);

        let rad = catchment_radius(r#as);
        if settings_client().gui.station_show_coverage.get() {
            show_coverage_area(rad);
        }
    }

    /// `SelectFirstAvailableAirport`: select the first available airport. If `change_class`, change
    /// the class if no airport in the current class is available.
    fn select_first_available_airport(&self, w: WindowRef, change_class: bool) {
        let first_available = |cls| {
            let mut specs = AirportSpecRef::iterate_class(cls, |spec_count| 0..spec_count);
            specs.find(|r#as| r#as.is_available())
        };

        /* First try to select an airport in the selected class. */
        if let Some(r#as) = first_available(airport_gui().class.get()) {
            self.select_other_airport(w, r#as.index().into());
            return;
        }
        if change_class {
            /* If that fails, select the first available airport
             * from the first class where airports are available. */
            for cls in iterate_airport_classes() {
                if let Some(r#as) = first_available(cls) {
                    airport_gui().class.set(cls);
                    let spec_count = airport_class_spec_count(cls);
                    w.scrollbar(WID_AP_SCROLLBAR).set_count(spec_count as usize);
                    self.select_other_airport(w, r#as.index().into());
                    return;
                }
            }
        }
        /* If all airports are unavailable, select nothing. */
        self.select_other_airport(w, -1);
    }

    /// Choose the layout `layout` of the selected airport.
    fn select_layout(&self, w: WindowRef, layout: u8) {
        airport_gui().layout.set(layout);
        self.update_select_size(w);
        w.set_dirty();
    }

    /// The name of the selected layout, of an airport that has more than one or names it.
    fn layout_name() -> Vec<u8> {
        let Some(r#as) = selected_airport_spec() else {
            return Vec::new();
        };
        let layout = airport_gui().layout.get();
        let string = r#as.get_airport_text_callback(layout, CallbackID::CBID_AIRPORT_LAYOUT_NAME);
        if string != STR_UNDEFINED {
            return get_string(string, []);
        }
        if r#as.layout_count() > 1 {
            let number = Integer(u64::from(layout) + 1);
            return get_string(STR_STATION_BUILD_AIRPORT_LAYOUT_NAME, [number]);
        }
        Vec::new()
    }

    /// The list of the airports of a class.
    fn draw_airport_list(&self, w: WindowRef, r: Rect) {
        let line_height = self.line_height.get();
        let first_row = r.with_height(line_height, false);
        let mut row = first_row.shrink(widget_dimensions().bevel);
        let mut text = first_row.shrink(widget_dimensions().matrix);
        let state = airport_gui();
        let vscroll = w.scrollbar(WID_AP_SCROLLBAR);
        let visible = |spec_count| vscroll.visible_range(spec_count);
        for r#as in AirportSpecRef::iterate_class(state.class.get(), visible) {
            if !r#as.is_available() {
                gfx_fill_rect(row, Fill::Checker(PC_BLACK));
            }
            let is_selected = i32::from(r#as.index()) == state.index.get();
            let style = TextStyle {
                colour: if is_selected {
                    TextColour::TC_WHITE
                } else {
                    TextColour::TC_BLACK
                },
                ..TextStyle::DEFAULT
            };
            let name = get_string(r#as.name(), []);
            draw_string(text.left, text.right, text.top, &name, style);
            row = row.translate(0, line_height);
            text = text.translate(0, line_height);
        }
    }

    /// The picture of the selected airport.
    fn draw_preview(&self, r: Rect) {
        let sprite = self.preview_sprite.get();
        if sprite != 0 {
            let (size, _) = get_sprite_size(sprite, gui_zoom());
            let palette = get_company_palette(local_company(shared()));
            let x = centre_bounds(r.left, r.right, size.width.cast_signed());
            let y = centre_bounds(r.top, r.bottom, size.height.cast_signed());
            draw_sprite(sprite, palette, x, y, None, gui_zoom());
        }
    }

    /// The noise, the upkeep, the badges and the coverage of an airport, from the top of `r` on.
    /// Returns the bottom of the texts.
    fn draw_texts(mut r: Rect, r#as: AirportSpecRef) -> i32 {
        let rad = catchment_radius(r#as);
        let vsep_normal = widget_dimensions().vsep_normal;
        let line = |r: &mut Rect, str: &[u8]| {
            draw_string(r.left, r.right, r.top, str, TextStyle::DEFAULT);
            r.top += get_height(FontSize::FS_NORMAL) + vsep_normal;
        };

        /* only show the station (airport) noise, if the noise option is activated */
        if settings_game().economy.station_noise_level.get() {
            /* show the noise of the selected airport */
            let noise = Integer(r#as.noise_level().into());
            line(&mut r, &get_string(STR_STATION_BUILD_NOISE, [noise]));
        }

        if settings_game().economy.infrastructure_maintenance.get() {
            let price = price(Price::PR_INFRASTRUCTURE_AIRPORT);
            let monthly = price.saturating_mul(r#as.maintenance_cost().into()) >> 3;
            let string = if using_wallclock_units(false) {
                STR_STATION_BUILD_INFRASTRUCTURE_COST_PERIOD
            } else {
                STR_STATION_BUILD_INFRASTRUCTURE_COST_YEAR
            };
            let yearly = Integer(monthly.saturating_mul(12).cast_unsigned());
            line(&mut r, &get_string(string, [yearly]));
        }

        /* strings such as 'Size' and 'Coverage Area' */
        r.top = draw_badge_name_list(r, r#as.badges()) + vsep_normal;
        let all = StationCoverageType::SCT_ALL;
        r.top = draw_station_coverage_area_text(r, all, rad, false) + vsep_normal;
        draw_station_coverage_area_text(r, all, rad, true)
    }
}

/// `SetTileSelectBigSize(-rad, -rad, 2 * rad, 2 * rad)`: highlight the area that is served too.
pub(crate) fn show_coverage_area(rad: i32) {
    let offs = Point { x: -rad, y: -rad };
    let size = Point {
        x: 2 * rad,
        y: 2 * rad,
    };
    set_tile_select_big_size(offs, size);
}

impl WindowHandler for BuildAirportWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        close_select_station_window();
        picker_window_base_close(w);
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_AP_CLASS_DROPDOWN => get_string(airport_class_name(airport_gui().class.get()), []),

            WID_AP_LAYOUT_NUM => Self::layout_name(),

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let normal = FontSize::FS_NORMAL;
        match widget {
            WID_AP_CLASS_DROPDOWN => {
                let mut d = Dimension::default();
                for cls in iterate_airport_classes() {
                    let name = get_string(airport_class_name(cls), []);
                    d = maxdim(d, get_string_bounding_box(&name, normal));
                }
                d.width = d.width.wrapping_add(size.padding.width);
                d.height = d.height.wrapping_add(size.padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_AP_AIRPORT_LIST => {
                for r#as in iterate_enabled_airports(AirportTypes::AT_SMALL) {
                    let name = get_string(r#as.name(), []);
                    let width = get_string_bounding_box(&name, normal).width;
                    let width = width.wrapping_add(size.padding.width);
                    size.size.width = size.size.width.max(width);
                }

                let line_height: i32 = get_height(normal) + size.padding.height.cast_signed();
                self.line_height.set(line_height);
                size.size.height = (5 * line_height).cast_unsigned();
            }

            WID_AP_AIRPORT_SPRITE => {
                let framerect = widget_dimensions().framerect;
                for r#as in iterate_enabled_airports(AirportTypes::AT_SMALL) {
                    for layout in layouts_of(r#as) {
                        let sprite = r#as.get_custom_airport_sprite(layout);
                        if sprite != 0 {
                            let (mut d, _) = get_sprite_size(sprite, gui_zoom());
                            d.width = d.width.wrapping_add(framerect.horizontal());
                            d.height = d.height.wrapping_add(framerect.vertical());
                            size.size = maxdim(d, size.size);
                        }
                    }
                }
            }

            WID_AP_EXTRA_TEXT => {
                let callback = CallbackID::CBID_AIRPORT_ADDITIONAL_TEXT;
                for r#as in iterate_enabled_airports(AirportTypes::NEW_AIRPORT_OFFSET) {
                    for layout in layouts_of(r#as) {
                        let string = r#as.get_airport_text_callback(layout, callback);
                        if string == STR_UNDEFINED {
                            continue;
                        }

                        let text = get_string(string, []);
                        let d = get_string_multi_line_bounding_box(
                            &text,
                            size.size,
                            FontSize::FS_NORMAL,
                        );
                        size.size = maxdim(d, size.size);
                    }
                }
            }

            _ => {}
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_AP_AIRPORT_LIST => self.draw_airport_list(w, r),

            WID_AP_AIRPORT_SPRITE => self.draw_preview(r),

            WID_AP_EXTRA_TEXT => {
                if let Some(r#as) = selected_airport_spec() {
                    let string = r#as.get_airport_text_callback(
                        airport_gui().layout.get(),
                        CallbackID::CBID_AIRPORT_ADDITIONAL_TEXT,
                    );
                    if string != STR_UNDEFINED {
                        let style = TextStyle {
                            colour: TextColour::TC_BLACK,
                            ..TextStyle::DEFAULT
                        };
                        draw_string_multi_line(r, &get_string(string, []), style);
                    }
                }
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        w.draw_widgets();

        let acceptance = w.widget(WID_AP_ACCEPTANCE);
        let mut r = acceptance
            .expect("the window has the box of texts")
            .get_current_rect();
        let bottom = r.bottom;
        r.bottom = i32::MAX; // Allow overflow as we want to know the required height.

        if let Some(r#as) = selected_airport_spec() {
            r.top = Self::draw_texts(r, r#as);
        }

        /* Resize background if the window is too small.
         * Never make the window smaller to avoid oscillating if the size change affects the acceptance.
         * (This is the case, if making the window bigger moves the mouse into the window.) */
        if r.top > bottom {
            resize_window(w, 0, r.top - bottom, false, true);
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        let state = airport_gui();
        match widget {
            WID_AP_CLASS_DROPDOWN => {
                let list = Self::build_airport_class_drop_down();
                let selected = state.class.get().to_underlying().into();
                show_drop_down_list(w, list, selected, widget, 0, DropDownOptions::EMPTY);
            }

            WID_AP_AIRPORT_LIST => {
                let line_height = self.line_height.get();
                let vscroll = w.scrollbar(WID_AP_SCROLLBAR);
                let num_clicked =
                    vscroll.get_scrolled_row_from_widget(pt.y, w, widget, 0, line_height);
                if num_clicked == i32::MAX {
                    return;
                }
                let r#as = AirportSpecRef::of_class(state.class.get(), num_clicked)
                    .expect("the list has as many rows as the class");
                if r#as.is_available() {
                    self.select_other_airport(w, num_clicked);
                }
            }

            WID_AP_BTN_DONTHILIGHT | WID_AP_BTN_DOHILIGHT => {
                let show = widget != WID_AP_BTN_DONTHILIGHT;
                settings_client().gui.station_show_coverage.set(show);
                Self::show_coverage_buttons(w);
                w.set_dirty();
                snd_click_beep();
                self.update_select_size(w);
                set_viewport_catchment_station(None, true);
            }

            WID_AP_LAYOUT_DECREASE => self.select_layout(w, state.layout.get().wrapping_sub(1)),

            WID_AP_LAYOUT_INCREASE => self.select_layout(w, state.layout.get().wrapping_add(1)),

            _ => {}
        }
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if widget == WID_AP_CLASS_DROPDOWN {
            let class = airport_class_id(index.cast_unsigned());
            airport_gui().class.set(class);
            let spec_count = airport_class_spec_count(class);
            w.scrollbar(WID_AP_SCROLLBAR).set_count(spec_count as usize);
            self.select_first_available_airport(w, false);
        }
    }

    fn on_realtime_tick(&self, w: WindowRef, _delta_ms: u32) {
        check_redraw_station_coverage(w);
    }
}

/// `NWidContainerFlag::EqualSize`.
const EQUAL_SIZE: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_AIRPORT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_STATION_BUILD_AIRPORT_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0), set_padding_rect(WidgetDimensions::UNSCALED.picker),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_picker), 0),
                nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_STATION_BUILD_AIRPORT_CLASS_LABEL, STR_NULL), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_AP_CLASS_DROPDOWN), set_fill(1, 0), set_tool_tip(STR_STATION_BUILD_AIRPORT_TOOLTIP),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_AP_AIRPORT_SPRITE), set_fill(1, 0),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_AP_AIRPORT_LIST), set_fill(1, 0), set_matrix_data_tip(1, 5, STR_STATION_BUILD_AIRPORT_TOOLTIP), set_scrollbar(WID_AP_SCROLLBAR),
                    nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_AP_SCROLLBAR),
                end_container(),
                nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_STATION_BUILD_ORIENTATION, STR_NULL), set_fill(1, 0),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_AP_LAYOUT_DECREASE), set_minimal_size(12, 0), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_DECREASE, STR_NULL),
                    nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_AP_LAYOUT_NUM), set_resize(1, 0), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_AP_LAYOUT_INCREASE), set_minimal_size(12, 0), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_INCREASE, STR_NULL),
                end_container(),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_AP_EXTRA_TEXT), set_fill(1, 0), set_minimal_size(150, 0),
                nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_STATION_BUILD_COVERAGE_AREA_TITLE, STR_NULL), set_fill(1, 0),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(14, 0, 14), set_pip_ratio(1, 0, 1),
                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_AP_BTN_DONTHILIGHT), set_minimal_size(60, 12), set_fill(1, 0),
                                                    set_string_tip(STR_STATION_BUILD_COVERAGE_OFF, STR_STATION_BUILD_COVERAGE_AREA_OFF_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_AP_BTN_DOHILIGHT), set_minimal_size(60, 12), set_fill(1, 0),
                                                    set_string_tip(STR_STATION_BUILD_COVERAGE_ON, STR_STATION_BUILD_COVERAGE_AREA_ON_TOOLTIP),
                    end_container(),
                end_container(),
            end_container(),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_AP_ACCEPTANCE), set_resize(0, 1), set_fill(1, 0), set_minimal_text_lines(2, pip(WidgetDimensions::UNSCALED.vsep_normal), FontSize::FS_NORMAL),
        end_container(),
    end_container(),
];

/// `_build_airport_desc`.
pub(crate) static BUILD_AIRPORT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_BUILD_STATION,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_AIRPORT_WIDGETS,
);

/// `ShowBuildAirportPicker`.
fn show_build_airport_picker(parent: WindowRef) {
    BuildAirportWindow::open(parent);
}

/// `InitializeAirportGui`: forget the airport that was chosen.
pub(crate) fn initialize_airport_gui() {
    airport_gui().class.set(AirportClassID::APC_BEGIN);
    airport_gui().index.set(-1);
}
