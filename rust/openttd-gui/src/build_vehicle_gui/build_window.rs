/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The window for building vehicles (`BuildVehicleWindow` of `build_vehicle_gui.cpp`): what a depot
//! sells, or what is on sale at all. What it shares with the window that replaces vehicles is in
//! `build_vehicle_gui.rs`.
//!
//! The list is made in a plain vector and put into its cell at the end: the filters, the test of a
//! purchase and the order of two engines may depend on callbacks of a `NewGRF`.
//!
//! # Safety
//! The static of this module is read and written on the thread that holds the game state alone, by
//! one load or store.

use super::{
    EngineList, UNTESTED, display_vehicle_sort_drop_down, draw_engine_list,
    draw_vehicle_purchase_info, engine_sort_last_criteria, engine_sort_last_order,
    engine_sort_show_hidden_engines, engine_sort_string, feature_of, fill_default_capacities, fit,
    fold_clicked_group, get_engine_list_height, get_newgrf_additional_text,
    gui_engine_list_add_children, invalidate_engine_lists, place, set_engine_sort_last_criteria,
    set_engine_sort_last_order, set_engine_sort_show_hidden_engines, sort_function,
    sort_train_engines_then_wagons,
};
use crate::dropdown::{replace_drop_down_list, show_drop_down_list};
use crate::engine_gui::{eng_list_sort, eng_list_sort_partial};
use crate::misc_gui::show_query_string;
use crate::newgrf_badge_gui::{
    add_badge_dropdown_filters, build_badge_class_configuration_list,
    get_badge_filter_drop_down_list, get_badge_filter_string,
    handle_badge_configuration_drop_down_click, select_badge_filter,
};
use crate::vehicle_gui::integer;
use crate::vehicle_gui_base::for_type;
use openttd_kernels::cargo_type::{CargoFilterCriteria, CargoType, CargoTypes};
use openttd_kernels::cargotype::cargo_spec_get;
use openttd_kernels::command_type::{DoCommandFlag, DoCommandFlags};
use openttd_kernels::gfx_type::{Colours, FontSize, PaletteID, TextColour};
use openttd_kernels::group_type::GroupID;
use openttd_kernels::gui_api::{
    AccelerationModel, AspectFlag, AspectFlags, BadgeFilters, BadgeTextFilter, CmdBuildVehicle,
    CmdRenameEngine, CmdSetVehicleVisibility, CommandCallback, CompanyRef, DropDownList,
    DropDownOption, DropDownOptions, EngineDisplayFlag, EngineID, EngineImageType,
    EngineNameContext, EngineRef, GUIBadgeClasses, GUIEngineListItem, GUIList, GameState, Hotkey,
    HotkeyList, LiveryScheme, MAX_LENGTH_ENGINE_NAME_CHARS, MAX_LENGTH_VEHICLE_NAME_CHARS,
    NWidContainerFlag, NWidContainerFlags, NWidgetPart, PAL_NONE, Point, PostedCommand,
    QueryString, QueryStringFlag, QueryStringFlags, RailVehicleTypes, Rect, RustWindowDesc,
    SPR_2CCMAP_BASE, SPR_EXTRA_MENU, SZSP_NONE, SortButtonState, Station, StringFilter,
    TestedEngineDetails, VehicleType, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowCell, WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, World, airport_services, can_engine_use_station, close_window_by_id,
    ctrl_pressed, current_company, engine_capabilities, engines, flat_set_insert,
    get_company_recolour_offset, get_cost, get_height, get_largest_cargo_icon_size, get_power,
    get_rail_type_info, get_road_type_info, get_string, get_string_id_bounding_box,
    get_union_of_articulated_refit_masks, get_vehicle_image_cell_size, has_power_on_rail_types,
    has_power_on_road, is_engine_buildable, is_valid_cargo_type, is_variant_hidden,
    iterate_sorted_standard_cargo_specs, local_company, make_drop_down_list_icon_item,
    make_drop_down_list_string_item, maxdim, network_server, networking, new_window,
    pack_engine_name_d_param, settings_game, sort_button_width, standard_cargo_mask,
    widget_dimensions,
};
use openttd_kernels::network_type::ClientID;
use openttd_kernels::rail_type::RailType;
use openttd_kernels::road_type::RoadType;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::{MAX_CHAR_LENGTH, StringID};
use openttd_kernels::table::strings::{
    STR_BADGE_CONFIG_MENU_TOOLTIP, STR_BADGE_CONFIG_NAME, STR_BADGE_CONFIG_PREVIEW,
    STR_BUTTON_SORT_BY, STR_BUY_VEHICLE_TRAIN_ALL_CAPTION,
    STR_BUY_VEHICLE_TRAIN_BUY_REFIT_VEHICLE_BUTTON,
    STR_BUY_VEHICLE_TRAIN_BUY_REFIT_VEHICLE_TOOLTIP, STR_BUY_VEHICLE_TRAIN_BUY_VEHICLE_BUTTON,
    STR_BUY_VEHICLE_TRAIN_BUY_VEHICLE_TOOLTIP, STR_BUY_VEHICLE_TRAIN_HIDE_SHOW_TOGGLE_TOOLTIP,
    STR_BUY_VEHICLE_TRAIN_HIDE_TOGGLE_BUTTON, STR_BUY_VEHICLE_TRAIN_LIST_TOOLTIP,
    STR_BUY_VEHICLE_TRAIN_RENAME_BUTTON, STR_BUY_VEHICLE_TRAIN_RENAME_TOOLTIP,
    STR_BUY_VEHICLE_TRAIN_SHOW_TOGGLE_BUTTON, STR_ENGINE_NAME, STR_ERROR_CAN_T_BUY_TRAIN,
    STR_ERROR_CAN_T_RENAME_TRAIN_TYPE, STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP, STR_NULL,
    STR_PURCHASE_INFO_ALL_TYPES, STR_PURCHASE_INFO_ENGINES_ONLY, STR_PURCHASE_INFO_NONE,
    STR_QUERY_RENAME_TRAIN_TYPE_CAPTION, STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN,
    STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN_TOOLTIP, STR_TOOLTIP_FILTER_CRITERIA,
    STR_TOOLTIP_SORT_CRITERIA, STR_TOOLTIP_SORT_ORDER, STR_VEHICLE_LIST_AVAILABLE_TRAINS,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::vehicle_func::is_company_buildable_vehicle_type;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_id, nwidget, nwidget_id, set_aspect, set_fill,
    set_matrix_data_tip, set_minimal_size, set_padding_all, set_resize, set_scrollbar,
    set_sprite_tip, set_string_tip, set_text_style, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_BV_BADGE_FILTER, WID_BV_BUILD, WID_BV_BUILD_SEL, WID_BV_CAPTION,
    WID_BV_CARGO_FILTER_DROPDOWN, WID_BV_CONFIGURE_BADGES, WID_BV_FILTER, WID_BV_LIST,
    WID_BV_PANEL, WID_BV_RENAME, WID_BV_SCROLLBAR, WID_BV_SHOW_HIDDEN_ENGINES, WID_BV_SHOW_HIDE,
    WID_BV_SORT_ASCENDING_DESCENDING, WID_BV_SORT_DROPDOWN,
};
use std::cell::Cell;

/// `NWidContainerFlag{}`: the original means none, but gives the first flag.
const FIRST_FLAG: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);

/// `_nested_build_vehicle_widgets`.
#[rustfmt::skip]
const NESTED_BUILD_VEHICLE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_BV_CAPTION), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_VERTICAL),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_BV_SORT_ASCENDING_DESCENDING), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER),
            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_BV_SORT_DROPDOWN), set_resize(1, 0), set_fill(1, 0), set_tool_tip(STR_TOOLTIP_SORT_CRITERIA),
        end_container(),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BV_SHOW_HIDDEN_ENGINES),
            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_BV_CARGO_FILTER_DROPDOWN), set_resize(1, 0), set_fill(1, 0), set_tool_tip(STR_TOOLTIP_FILTER_CRITERIA),
            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_BV_CONFIGURE_BADGES), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, AspectFlags::from_element(AspectFlag::ResizeX)), set_resize(0, 0), set_fill(0, 1), set_sprite_tip(SPR_EXTRA_MENU, STR_BADGE_CONFIG_MENU_TOOLTIP),
        end_container(),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_BV_FILTER), set_resize(1, 0), set_fill(1, 0), set_padding_all(2), set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
        end_container(),
        ncontainer_id(WidgetType::NWID_VERTICAL, FIRST_FLAG, WID_BV_BADGE_FILTER),
        end_container(),
    end_container(),
    // Vehicle list.
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_BV_LIST), set_resize(1, 1), set_fill(1, 0), set_matrix_data_tip(1, 0, STR_NULL), set_scrollbar(WID_BV_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_BV_SCROLLBAR),
    end_container(),
    // Panel with details.
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BV_PANEL), set_minimal_size(240, 122), set_resize(1, 0), end_container(),
    // Build/rename buttons, resize button.
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_BV_BUILD_SEL),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_BV_BUILD), set_resize(1, 0), set_fill(1, 0),
        end_container(),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_BV_SHOW_HIDE), set_resize(1, 0), set_fill(1, 0),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_BV_RENAME), set_resize(1, 0), set_fill(1, 0),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_engine_sort_last_cargo_criteria`: last set filter criteria, for each vehicle type.
static ENGINE_SORT_LAST_CARGO_CRITERIA: GameState<[CargoType; 4]> =
    GameState::new([CargoFilterCriteria::CF_ANY; 4]);

/// `_engine_sort_last_cargo_criteria[type]`.
#[expect(unsafe_code, reason = "one load of the module's static")]
fn engine_sort_last_cargo_criteria(r#type: VehicleType) -> CargoType {
    // SAFETY: The module's contract.
    unsafe { (*ENGINE_SORT_LAST_CARGO_CRITERIA.get())[place(r#type)] }
}

/// `_engine_sort_last_cargo_criteria[type] = criteria`.
#[expect(unsafe_code, reason = "one store of the module's static")]
fn set_engine_sort_last_cargo_criteria(r#type: VehicleType, criteria: CargoType) {
    // SAFETY: The module's contract.
    unsafe { (*ENGINE_SORT_LAST_CARGO_CRITERIA.get())[place(r#type)] = criteria };
}

/// `CargoAndEngineFilter`: filters vehicles by cargo and engine (in case of rail vehicle).
fn cargo_and_engine_filter(engine: EngineID, cargo_type: CargoType) -> bool {
    let s = engine_capabilities();
    match cargo_type {
        CargoFilterCriteria::CF_ANY => true,
        CargoFilterCriteria::CF_ENGINES => get_power(s, EngineRef::get(engine)) != 0,
        _ => {
            let refit_mask =
                get_union_of_articulated_refit_masks(s, engine, true) & standard_cargo_mask();
            if cargo_type == CargoFilterCriteria::CF_NONE {
                refit_mask == CargoTypes::from_base(0)
            } else {
                refit_mask.has_bit(cargo_type)
            }
        }
    }
}

/// `GetCargoFilterLabel`.
fn get_cargo_filter_label(cargo_type: CargoType) -> StringID {
    match cargo_type {
        CargoFilterCriteria::CF_ANY => STR_PURCHASE_INFO_ALL_TYPES,
        CargoFilterCriteria::CF_ENGINES => STR_PURCHASE_INFO_ENGINES_ONLY,
        CargoFilterCriteria::CF_NONE => STR_PURCHASE_INFO_NONE,
        _ => cargo_spec_get(cargo_type).name(),
    }
}

/// `BADGE_COLUMNS`: number of columns available for badges (0 = left of image, 1 = between image and
/// name, 2 = after name)
const BADGE_COLUMNS: u32 = 3;
/// `BADGE_COLUMN_SEPARATORS`: what the badge configuration shows below the first two columns.
const BADGE_COLUMN_SEPARATORS: [StringID; 2] = [STR_BADGE_CONFIG_PREVIEW, STR_BADGE_CONFIG_NAME];

/// `BuildVehicleWindow::hotkeys`.
static HOTKEYS: HotkeyList = HotkeyList::new(
    "buildvehicle",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        WID_BV_FILTER,
    )],
    None,
);

/// `BuildVehicleWindow`: GUI for building vehicles.
struct BuildVehicleWindow {
    /// Type of vehicles shown in the window.
    vehicle_type: VehicleType,
    /// The depot, or `INVALID_TILE`: then `listview_mode` is set, to only display the available
    /// vehicles and not show a 'build' button.
    tile: TileIndex,
    /// `filter.railtype`: rail type to show, or `INVALID_RAILTYPE`.
    railtype: Cell<RailType>,
    /// `filter.roadtype`: road type to show, or `INVALID_ROADTYPE`.
    roadtype: Cell<RoadType>,
    /// Sort direction, see `EngList_Sort`.
    descending_sort_order: Cell<bool>,
    /// Current sort criterium.
    sort_criteria: Cell<u8>,
    /// State of the 'show hidden engines' button.
    show_hidden_engines: Cell<bool>,
    /// Currently selected engine, or `EngineID::Invalid`.
    sel_engine: Cell<EngineID>,
    /// Engine being renamed.
    rename_engine: Cell<EngineID>,
    eng_list: WindowCell<GUIList<GUIEngineListItem>>,
    /// Selected cargo filter
    cargo_filter_criteria: Cell<CargoType>,
    /// Minimal needed height of the details panels, in text lines (found so far).
    details_height: Cell<i32>,
    /// Tested cost and capacity after refit.
    te: Cell<TestedEngineDetails>,
    badge_classes: WindowCell<GUIBadgeClasses>,
    /// Filter for vehicle name
    string_filter: WindowCell<StringFilter>,
    /// Filter editbox
    vehicle_editbox: QueryString,
    /// The badge filters and their choices.
    badge_filters: WindowCell<BadgeFilters>,
}

impl BuildVehicleWindow {
    /// The constructor.
    fn open(tile: TileIndex, r#type: VehicleType, window_number: WindowNumber) -> WindowRef {
        new_window(
            &BUILD_VEHICLE_DESC,
            |_| Self {
                vehicle_type: r#type,
                tile,
                railtype: Cell::new(RailType::INVALID_RAILTYPE),
                roadtype: Cell::new(RoadType::INVALID_ROADTYPE),
                descending_sort_order: Cell::new(engine_sort_last_order(r#type)),
                sort_criteria: Cell::new(engine_sort_last_criteria(r#type)),
                show_hidden_engines: Cell::new(engine_sort_show_hidden_engines(r#type)),
                sel_engine: Cell::new(EngineID::Invalid),
                rename_engine: Cell::new(EngineID::Invalid),
                eng_list: WindowCell::new(GUIList::new()),
                cargo_filter_criteria: Cell::new(CargoType::from_base(0)),
                details_height: Cell::new(0),
                te: Cell::new(UNTESTED),
                badge_classes: WindowCell::new(GUIBadgeClasses::EMPTY),
                string_filter: WindowCell::new(StringFilter::new(None, true)),
                vehicle_editbox: QueryString::new(
                    MAX_LENGTH_VEHICLE_NAME_CHARS * MAX_CHAR_LENGTH,
                    MAX_LENGTH_VEHICLE_NAME_CHARS,
                ),
                badge_filters: WindowCell::new(BadgeFilters::EMPTY),
            },
            |this, w| {
                this.update_filter_by_tile();

                w.create_nested_tree();

                // If we are just viewing the list of vehicles, we do not need the Build button.
                // So we just hide it, and enlarge the Rename button by the now vacant place.
                if this.listview_mode() {
                    w.set_displayed_plane(WID_BV_BUILD_SEL, SZSP_NONE);
                }

                let text = |str| for_type(str, r#type);
                w.core_widget(WID_BV_LIST)
                    .set_tool_tip(text(STR_BUY_VEHICLE_TRAIN_LIST_TOOLTIP));

                w.core_widget(WID_BV_SHOW_HIDE)
                    .set_tool_tip(text(STR_BUY_VEHICLE_TRAIN_HIDE_SHOW_TOGGLE_TOOLTIP));

                let widget = w.core_widget(WID_BV_RENAME);
                widget.set_string(text(STR_BUY_VEHICLE_TRAIN_RENAME_BUTTON));
                widget.set_tool_tip(text(STR_BUY_VEHICLE_TRAIN_RENAME_TOOLTIP));

                let widget = w.core_widget(WID_BV_SHOW_HIDDEN_ENGINES);
                widget.set_string(text(STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN));
                widget.set_tool_tip(text(STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN_TOOLTIP));
                widget.set_lowered(this.show_hidden_engines.get());

                let is_train = r#type == VehicleType::VEH_TRAIN;
                this.details_height.set(if is_train { 10 } else { 9 });

                w.finish_init_nested(window_number);

                w.set_query_string(WID_BV_FILTER, |this: &Self| &this.vehicle_editbox);
                this.vehicle_editbox
                    .set_cancel_button(QueryString::ACTION_CLEAR);

                w.set_owner(if this.listview_mode() {
                    local_company(shared())
                } else {
                    World::new(shared()).owner(tile)
                });

                this.force_rebuild();
                this.generate_build_list(w); // generate the list, since we need it in the next line

                // Select the first unshaded engine in the list as default when opening the window
                let engine = this.eng_list.with(|list| {
                    let mut items = list.iter();
                    let first = items.find(|item| !item.flags.test(EngineDisplayFlag::Shaded));
                    first.map_or(EngineID::Invalid, |item| item.engine_id)
                });
                this.select_engine(w, engine);
            },
        )
    }

    /// `listview_mode`: whether the window only displays the available vehicles.
    fn listview_mode(&self) -> bool {
        self.tile == TileIndex::INVALID_TILE
    }

    /// `eng_list.ForceRebuild()`.
    fn force_rebuild(&self) {
        self.eng_list.with_mut(GUIList::force_rebuild);
    }

    /// The cargo to refit to, or `INVALID_CARGO` if the filter names none.
    fn refit_cargo(&self) -> CargoType {
        match self.cargo_filter_criteria.get() {
            CargoFilterCriteria::CF_ANY
            | CargoFilterCriteria::CF_ENGINES
            | CargoFilterCriteria::CF_NONE => CargoType::INVALID_CARGO,
            cargo => cargo,
        }
    }

    /// `SetBuyVehicleText`.
    fn set_buy_vehicle_text(&self, w: WindowRef) {
        let widget = w.core_widget(WID_BV_BUILD);

        let sel_engine = self.sel_engine.get();
        let cargo = self.refit_cargo();
        let refit = sel_engine != EngineID::Invalid
            && is_valid_cargo_type(cargo)
            && EngineRef::get(sel_engine).get_default_cargo_type() != cargo;

        let (string, tip) = if refit {
            (
                STR_BUY_VEHICLE_TRAIN_BUY_REFIT_VEHICLE_BUTTON,
                STR_BUY_VEHICLE_TRAIN_BUY_REFIT_VEHICLE_TOOLTIP,
            )
        } else {
            (
                STR_BUY_VEHICLE_TRAIN_BUY_VEHICLE_BUTTON,
                STR_BUY_VEHICLE_TRAIN_BUY_VEHICLE_TOOLTIP,
            )
        };
        widget.set_string(for_type(string, self.vehicle_type));
        widget.set_tool_tip(for_type(tip, self.vehicle_type));
    }

    /// `UpdateFilterByTile`: set the filter type according to the depot type
    fn update_filter_by_tile(&self) {
        match self.vehicle_type {
            VehicleType::VEH_TRAIN => {
                self.railtype.set(if self.listview_mode() {
                    RailType::INVALID_RAILTYPE
                } else {
                    World::new(shared()).get_rail_type(self.tile)
                });
            }

            VehicleType::VEH_ROAD => {
                let mut roadtype = RoadType::INVALID_ROADTYPE;
                if !self.listview_mode() {
                    let world = World::new(shared());
                    roadtype = world.get_road_type_road(self.tile);
                    if roadtype == RoadType::INVALID_ROADTYPE {
                        roadtype = world.get_road_type_tram(self.tile);
                    }
                }
                self.roadtype.set(roadtype);
            }

            VehicleType::VEH_SHIP | VehicleType::VEH_AIRCRAFT => {}

            _ => not_reached(),
        }
    }

    /// `SetCargoFilterArray`.
    fn set_cargo_filter_array(&self) {
        // Set the last cargo filter criteria.
        let mut criteria = engine_sort_last_cargo_criteria(self.vehicle_type);
        if criteria < CargoType::NUM_CARGO && !standard_cargo_mask().has_bit(criteria) {
            criteria = CargoFilterCriteria::CF_ANY;
        }
        self.cargo_filter_criteria.set(criteria);
    }

    /// `SelectEngine`.
    fn select_engine(&self, w: WindowRef, engine: EngineID) {
        let cargo = self.refit_cargo();

        self.sel_engine.set(engine);
        self.set_buy_vehicle_text(w);

        if engine == EngineID::Invalid {
            return;
        }

        let e = EngineRef::get(engine);

        if !self.listview_mode() {
            // Query for cost and refitted capacity
            let query = DoCommandFlags::from_element(DoCommandFlag::QueryCost);
            let purchase = self.purchase(engine, cargo);
            let tested = purchase.run(query, |ret, (_, refit_capacity, refit_mail, capacities)| {
                let cost = ret.succeeded().then(|| ret.get_cost());
                cost.map(|cost| (cost, refit_capacity, refit_mail, capacities))
            });
            if let Some((cost, capacity, mail_capacity, all_capacities)) = tested {
                self.te.set(TestedEngineDetails {
                    cost: cost.saturating_sub(get_cost(engine_capabilities(), e)),
                    cargo: if is_valid_cargo_type(cargo) {
                        cargo
                    } else {
                        e.get_default_cargo_type()
                    },
                    capacity,
                    mail_capacity,
                    all_capacities,
                });
                return;
            }
        }

        // Purchase test was not possible or failed, fill in the defaults instead.
        let mut te = self.te.get();
        te.cost = 0;
        fill_default_capacities(&mut te, e);
        self.te.set(te);
    }

    /// The purchase of an engine in this depot, refitted to `cargo` if that is valid.
    const fn purchase(&self, eid: EngineID, cargo: CargoType) -> CmdBuildVehicle {
        CmdBuildVehicle {
            tile: self.tile,
            eid,
            use_free_vehicles: true,
            cargo,
            client_id: ClientID::INVALID_CLIENT_ID,
        }
    }

    /// `FilterEngineList`: filter the engine list against the currently selected cargo filter
    fn filter_engine_list(&self, w: WindowRef, list: &mut Vec<GUIEngineListItem>) {
        let criteria = self.cargo_filter_criteria.get();
        list.retain(|item| cargo_and_engine_filter(item.engine_id, criteria));
        let Some(first) = list.first() else {
            // no engine passed through the filter, invalidate the previously selected engine
            self.select_engine(w, EngineID::Invalid);
            return;
        };
        let sel_engine = self.sel_engine.get();
        if !list.iter().any(|item| item.engine_id == sel_engine) {
            // previously selected engine didn't pass the filter, select the first engine of the list
            self.select_engine(w, first.engine_id);
        }
    }

    /// `FilterByText`: filter by name and `NewGRF` extra text
    fn filter_by_text(&self, e: EngineRef) -> bool {
        // Do not filter if the filter text box is empty
        if self.string_filter.with(StringFilter::is_empty) {
            return true;
        }

        let engine = e.index();
        let name = pack_engine_name_d_param(engine, EngineNameContext::PurchaseList, 0);
        let name = get_string(STR_ENGINE_NAME, [integer(name)]);
        let text = get_newgrf_additional_text(engine);

        self.string_filter.with_mut(|filter| {
            // Filter engine name
            filter.reset_state();
            filter.add_line(&name);

            // Filter NewGRF extra text
            if let Some(text) = text {
                filter.add_line(&text);
            }

            filter.get_state()
        })
    }

    /// `BadgeTextFilter btf(this->string_filter, ..)`.
    fn badge_text_filter(&self) -> BadgeTextFilter {
        let feature = feature_of(self.vehicle_type);
        self.string_filter
            .with_mut(|filter| BadgeTextFilter::new(filter, feature))
    }

    /// Whether the choices of the badge filters and the text let an engine pass.
    fn filter_by_badges_and_text(&self, e: EngineRef, btf: &BadgeTextFilter) -> bool {
        let badges = e.badges();
        if !self.badge_filters.with(|filters| filters.filter(badges)) {
            return false;
        }

        // Filter by name or NewGRF extra text
        self.filter_by_text(e) || btf.filter(badges)
    }

    /// Whether the engine is hidden, and the window does not show those.
    fn is_left_out(&self, e: EngineRef) -> bool {
        !self.show_hidden_engines.get()
            && is_variant_hidden(engine_capabilities(), e, local_company(shared()))
    }

    /// `IsEngineBuildable` for the company at this client.
    fn is_buildable(&self, eid: EngineID) -> bool {
        is_engine_buildable(engines(), eid, self.vehicle_type, local_company(shared()))
    }

    /// `GenerateBuildTrainList`: figure out what train `EngineID`s to put in the list
    fn generate_build_train_list(&self, w: WindowRef) -> Vec<GUIEngineListItem> {
        let mut variants = Vec::new();
        let mut sel_id = EngineID::Invalid;
        let mut num_engines = 0;
        let mut list = Vec::new();

        let btf = self.badge_text_filter();
        let railtype = self.railtype.get();
        let is_engine =
            |e: EngineRef| e.rail_veh_info().railveh_type() != RailVehicleTypes::RAILVEH_WAGON;

        // Make list of all available train engines and wagons.
        // Also check to see if the previously selected engine is still available,
        // and if not, reset selection to EngineID::Invalid. This could be the case
        // when engines become obsolete and are removed
        for e in EngineRef::iterate_type(VehicleType::VEH_TRAIN) {
            if self.is_left_out(e) {
                continue;
            }
            let eid = e.index();

            if railtype != RailType::INVALID_RAILTYPE
                && !has_power_on_rail_types(e.rail_veh_info().railtypes(), railtype)
            {
                continue;
            }
            if !self.is_buildable(eid) {
                continue;
            }

            // Filter now! So num_engines and num_wagons is valid
            if !cargo_and_engine_filter(eid, self.cargo_filter_criteria.get()) {
                continue;
            }

            if !self.filter_by_badges_and_text(e, &btf) {
                continue;
            }

            list.push(list_item(e));

            if is_engine(e) {
                num_engines += 1;
            }

            // Add all parent variants of this engine to the variant list
            add_parents(&mut variants, e.info().variant_id());

            if eid == self.sel_engine.get() {
                sel_id = eid;
            }
        }

        // ensure primary engine of variant group is in list
        for &variant in &variants {
            if let Some(item) = missing_parent(&list, variant) {
                list.push(item);
                if is_engine(EngineRef::get(variant)) {
                    num_engines += 1;
                }
            }
        }

        self.select_engine(w, sel_id);

        // make engines first, and then wagons, sorted by selected sort_criteria
        sort_train_engines_then_wagons(&mut list);

        let compare = sort_function(VehicleType::VEH_TRAIN, self.sort_criteria.get());
        let descending = self.descending_sort_order.get();
        // and then sort engines
        eng_list_sort_partial(&mut list, compare, descending, 0, num_engines);

        // and finally sort wagons
        let num_wagons = list.len() - num_engines;
        eng_list_sort_partial(&mut list, compare, descending, num_engines, num_wagons);

        list
    }

    /// `GenerateBuildRoadVehList`, `GenerateBuildShipList` and `GenerateBuildAircraftList`: figure out
    /// what road vehicle, ship or aircraft `EngineID`s to put in the list
    fn generate_build_other_list(&self, w: WindowRef) -> Vec<GUIEngineListItem> {
        let mut sel_id = EngineID::Invalid;
        let mut list = Vec::new();

        let is_aircraft = self.vehicle_type == VehicleType::VEH_AIRCRAFT;
        let st = (is_aircraft && !self.listview_mode())
            .then(|| Station::get_by_tile(&World::new(shared()), self.tile));
        let roadtype = self.roadtype.get();

        let btf = self.badge_text_filter();

        // Make list of all available vehicles.
        // Also check to see if the previously selected one is still available,
        // and if not, reset selection to EngineID::Invalid. This could be the case
        // when they become obsolete and are removed
        for e in EngineRef::iterate_type(self.vehicle_type) {
            if self.is_left_out(e) {
                continue;
            }
            let eid = e.index();
            if !self.is_buildable(eid) {
                continue;
            }
            if self.vehicle_type == VehicleType::VEH_ROAD
                && roadtype != RoadType::INVALID_ROADTYPE
                && !has_power_on_road(e.road_veh_info().roadtype(), roadtype)
            {
                continue;
            }
            if let Some(st) = st
                && !can_engine_use_station(eid, st, airport_services())
            {
                continue;
            }
            if !self.filter_by_badges_and_text(e, &btf) {
                continue;
            }

            list.push(list_item(e));

            if eid == self.sel_engine.get() {
                sel_id = eid;
            }
        }

        self.select_engine(w, sel_id);

        self.filter_engine_list(w, &mut list);

        // ensure primary engine of variant group is in list after filtering
        let mut variants = Vec::new();
        for item in &list {
            add_parents(&mut variants, item.variant_id);
        }

        for &variant in &variants {
            if let Some(item) = missing_parent(&list, variant) {
                list.push(item);
            }
        }

        let compare = sort_function(self.vehicle_type, self.sort_criteria.get());
        eng_list_sort(&mut list, compare, self.descending_sort_order.get());

        list
    }

    /// `GenerateBuildList`: generate the list of vehicles
    fn generate_build_list(&self, w: WindowRef) {
        if !self.eng_list.with(GUIList::need_rebuild) {
            return;
        }

        // Update filter type in case the road/railtype of the depot got converted
        self.update_filter_by_tile();

        self.eng_list.with_mut(GUIList::clear);

        let list = if self.vehicle_type == VehicleType::VEH_TRAIN {
            self.generate_build_train_list(w)
        } else {
            self.generate_build_other_list(w)
        };

        self.eng_list.with_mut(|eng_list| {
            eng_list.rebuild_with(|items| gui_engine_list_add_children(items, &list));
        });
    }

    /// `BuildCargoDropDownList`.
    fn build_cargo_drop_down_list(&self) -> DropDownList {
        let mut list = DropDownList::new();
        let mut criterion = |criteria: CargoType| {
            let label = get_string(get_cargo_filter_label(criteria), []);
            let value = criteria.base().into();
            list.push(make_drop_down_list_string_item(label, value, false, false));
        };

        // Add item for disabling filtering.
        criterion(CargoFilterCriteria::CF_ANY);
        // Specific filters for trains.
        if self.vehicle_type == VehicleType::VEH_TRAIN {
            // Add item for locomotives only in case of trains.
            criterion(CargoFilterCriteria::CF_ENGINES);
            // Add item for vehicles not carrying anything, e.g. train engines.
            // This could also be useful for eyecandy vehicles of other types, but is likely too confusing for joe,
            criterion(CargoFilterCriteria::CF_NONE);
        }

        // Add cargos
        let d = get_largest_cargo_icon_size();
        for cs in iterate_sorted_standard_cargo_specs() {
            list.push(make_drop_down_list_icon_item(
                Some(d),
                (cs.get_cargo_icon(), PAL_NONE),
                get_string(cs.name(), []),
                cs.index().base().into(),
                false,
                false,
            ));
        }

        list
    }

    /// `BuildVehicle`.
    fn build_vehicle(&self) {
        let sel_eng = self.sel_engine.get();
        if sel_eng == EngineID::Invalid {
            return;
        }

        let is_wagon = self.vehicle_type == VehicleType::VEH_TRAIN
            && EngineRef::get(sel_eng).rail_veh_info().railveh_type()
                == RailVehicleTypes::RAILVEH_WAGON;
        let callback = if is_wagon {
            CommandCallback::CcBuildWagon
        } else {
            CommandCallback::CcBuildPrimaryVehicle
        };
        // `GetCmdBuildVehMsg`.
        let message = for_type(STR_ERROR_CAN_T_BUY_TRAIN, self.vehicle_type);
        self.purchase(sel_eng, self.refit_cargo())
            .post(message, callback);

        // Update last used variant in hierarchy and refresh if necessary.
        let mut refresh = false;
        let mut parent = sel_eng;
        while parent != EngineID::Invalid {
            let e = EngineRef::get(parent);
            refresh |= e.display_last_variant() != sel_eng;
            e.set_display_last_variant(sel_eng);
            parent = e.info().variant_id();
        }

        if refresh {
            invalidate_engine_lists(self.vehicle_type);
        }
    }

    /// `WID_BV_LIST`: a click in the list.
    fn click_list(&self, w: WindowRef, pt: Point, click_count: i32) {
        let mut e = EngineID::Invalid;
        let count = self.eng_list.with(|list| list.len());
        let vscroll = w.scrollbar(WID_BV_SCROLLBAR);
        if let Some(place) = vscroll.scrolled_item(count, pt.y, w, WID_BV_LIST, 0, -1) {
            let item = self.eng_list.with(|list| list[place]);
            if fold_clicked_group(w, WID_BV_LIST, pt, item, self.vehicle_type) {
                return;
            }
            if !item.flags.test(EngineDisplayFlag::Shaded) {
                e = item.engine_id;
            }
        }
        self.select_engine(w, e);
        w.set_dirty();
        if ctrl_pressed() {
            self.toggle_visibility();
        } else if click_count > 1 && !self.listview_mode() {
            self.build_vehicle();
        }
    }

    /// The selected engine, if there is one.
    fn selected(&self) -> Option<EngineRef> {
        let sel_engine = self.sel_engine.get();
        (sel_engine != EngineID::Invalid).then(|| EngineRef::get(sel_engine))
    }

    /// `WID_BV_SHOW_HIDE`: hide the selected engine or show it.
    fn toggle_visibility(&self) {
        if let Some(e) = self.selected() {
            CmdSetVehicleVisibility {
                engine_id: self.sel_engine.get(),
                hide: !e.is_hidden(current_company()),
            }
            .post(StringID::from_base(0), CommandCallback::NONE);
        }
    }

    /// `WID_BV_RENAME`: ask for a name of the selected engine.
    fn rename(&self, w: WindowRef) {
        let sel_eng = self.sel_engine.get();
        if sel_eng == EngineID::Invalid {
            return;
        }
        self.rename_engine.set(sel_eng);
        let name = pack_engine_name_d_param(sel_eng, EngineNameContext::Generic, 0);
        show_query_string(
            &get_string(STR_ENGINE_NAME, [integer(name)]),
            for_type(STR_QUERY_RENAME_TRAIN_TYPE_CAPTION, self.vehicle_type),
            MAX_LENGTH_ENGINE_NAME_CHARS,
            w,
            CharSetFilter::CS_ALPHANUMERAL,
            QueryStringFlags::EMPTY
                .set(QueryStringFlag::EnableDefault)
                .set(QueryStringFlag::LengthIsInChars),
        );
    }

    /// `badge_classes.GetClasses().empty()`.
    fn has_no_badge_classes(&self) -> bool {
        self.badge_classes
            .with(|classes| classes.gui_classes.is_empty())
    }

    /// The items of the configuration of the badges.
    fn badge_configuration(&self) -> DropDownList {
        self.badge_classes.with(|classes| {
            build_badge_class_configuration_list(
                classes,
                BADGE_COLUMNS,
                &BADGE_COLUMN_SEPARATORS,
                Colours::COLOUR_GREY,
            )
        })
    }

    /// `badge_filters.IsFilter(widget)`.
    fn is_badge_filter(&self, widget: WidgetID) -> bool {
        self.badge_filters
            .with(|filters| filters.class_of(widget).is_some())
    }

    /// `WID_BV_CAPTION`: the title.
    fn caption(&self) -> StringID {
        if self.listview_mode() {
            return for_type(STR_VEHICLE_LIST_AVAILABLE_TRAINS, self.vehicle_type);
        }
        match self.vehicle_type {
            VehicleType::VEH_TRAIN => get_rail_type_info(self.railtype.get()).build_caption(),
            VehicleType::VEH_ROAD => get_road_type_info(self.roadtype.get()).build_caption(),
            _ => for_type(STR_BUY_VEHICLE_TRAIN_ALL_CAPTION, self.vehicle_type),
        }
    }
}

/// An engine as an item of the list before the hierarchy is built.
fn list_item(e: EngineRef) -> GUIEngineListItem {
    GUIEngineListItem::new(e.index(), e.info().variant_id(), e.display_flags(), 0)
}

/// Add the engine `parent` and all its parents to the sorted set `variants`.
fn add_parents(variants: &mut Vec<EngineID>, mut parent: EngineID) {
    while parent != EngineID::Invalid && flat_set_insert(variants, parent) {
        parent = EngineRef::get(parent).info().variant_id();
    }
}

/// The shaded item for the primary engine `variant` of a group, unless the list has it.
fn missing_parent(list: &[GUIEngineListItem], variant: EngineID) -> Option<GUIEngineListItem> {
    if list.iter().any(|item| item.engine_id == variant) {
        return None;
    }
    let mut item = list_item(EngineRef::get(variant));
    item.flags = item.flags.set(EngineDisplayFlag::Shaded);
    Some(item)
}

impl WindowHandler for BuildVehicleWindow {
    fn on_init(&self, w: WindowRef) {
        let feature = feature_of(self.vehicle_type);
        let classes = GUIBadgeClasses::new(feature);
        self.badge_classes.with_mut(|kept| *kept = classes);
        self.set_cargo_filter_array();

        let row = add_badge_dropdown_filters(
            w,
            WID_BV_BADGE_FILTER,
            WID_BV_BADGE_FILTER,
            Colours::COLOUR_GREY,
            feature,
        );
        self.badge_filters.with_mut(|filters| filters.set_row(row));

        w.refill_widget_lookup();
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        match widget {
            WID_BV_SORT_ASCENDING_DESCENDING => {
                let descending = !self.descending_sort_order.get();
                self.descending_sort_order.set(descending);
                set_engine_sort_last_order(self.vehicle_type, descending);
                self.force_rebuild();
                w.set_dirty();
            }

            WID_BV_SHOW_HIDDEN_ENGINES => {
                let show = !self.show_hidden_engines.get();
                self.show_hidden_engines.set(show);
                set_engine_sort_show_hidden_engines(self.vehicle_type, show);
                self.force_rebuild();
                w.set_widget_lowered_state(widget, show);
                w.set_dirty();
            }

            WID_BV_LIST => self.click_list(w, pt, click_count),

            // Select sorting criteria dropdown menu
            WID_BV_SORT_DROPDOWN => {
                let selected = self.sort_criteria.get().into();
                display_vehicle_sort_drop_down(w, self.vehicle_type, selected, widget);
            }

            // Select cargo filtering criteria dropdown menu
            WID_BV_CARGO_FILTER_DROPDOWN => {
                let list = self.build_cargo_drop_down_list();
                let selected = self.cargo_filter_criteria.get().base().into();
                show_drop_down_list(w, list, selected, widget, 0, DropDownOptions::EMPTY);
            }

            WID_BV_CONFIGURE_BADGES => {
                if self.has_no_badge_classes() {
                    return;
                }
                let options = DropDownOptions::from_element(DropDownOption::Persist);
                show_drop_down_list(w, self.badge_configuration(), -1, widget, 0, options);
            }

            WID_BV_SHOW_HIDE => self.toggle_visibility(),

            WID_BV_BUILD => self.build_vehicle(),

            WID_BV_RENAME => self.rename(w),

            _ => {
                if self.is_badge_filter(widget) {
                    let company = CompanyRef::from_id(local_company(shared()));
                    let offset =
                        get_company_recolour_offset(company, LiveryScheme::LS_DEFAULT, true);
                    let palette: PaletteID = SPR_2CCMAP_BASE + PaletteID::from(offset);
                    let list = self
                        .badge_filters
                        .with(|filters| get_badge_filter_drop_down_list(filters, widget, palette));
                    show_drop_down_list(w, list, -1, widget, 0, DropDownOptions::EMPTY);
                }
            }
        }
    }

    /// `data` is information about the changed data. `gui_scope` is whether the call is done from GUI
    /// scope: you may not do everything when not in GUI scope.
    fn on_invalidate_data(&self, _w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        // When switching to original acceleration model for road vehicles, clear the selected sort criteria if it is not available now.
        let model = settings_game().vehicle.roadveh_acceleration_model.get();
        if self.vehicle_type == VehicleType::VEH_ROAD
            && model == AccelerationModel::AM_ORIGINAL
            && self.sort_criteria.get() > 7
        {
            self.sort_criteria.set(0);
            set_engine_sort_last_criteria(VehicleType::VEH_ROAD, 0);
        }
        self.force_rebuild();
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let str = match widget {
            WID_BV_CAPTION => self.caption(),

            WID_BV_SORT_DROPDOWN => engine_sort_string(self.vehicle_type, self.sort_criteria.get()),

            WID_BV_CARGO_FILTER_DROPDOWN => {
                get_cargo_filter_label(self.cargo_filter_criteria.get())
            }

            WID_BV_SHOW_HIDE => {
                let company = local_company(shared());
                let hidden = self.selected().is_some_and(|e| e.is_hidden(company));
                let str = if hidden {
                    STR_BUY_VEHICLE_TRAIN_SHOW_TOGGLE_BUTTON
                } else {
                    STR_BUY_VEHICLE_TRAIN_HIDE_TOGGLE_BUTTON
                };
                for_type(str, self.vehicle_type)
            }

            _ => {
                if self.is_badge_filter(widget) {
                    return self
                        .badge_filters
                        .with(|filters| get_badge_filter_string(filters, widget));
                }

                return WindowRef::base_get_widget_string(stringid);
            }
        };
        get_string(str, [])
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let text_size = |str| get_string_id_bounding_box(str, FontSize::FS_NORMAL);
        // The size of a button that shows one of two texts, which replaces the given one.
        let button_size = |size: &mut WidgetSize, one, other| {
            let one = text_size(for_type(one, self.vehicle_type));
            size.size = maxdim(one, text_size(for_type(other, self.vehicle_type)));
            size.size.width += size.padding.width;
            size.size.height += size.padding.height;
        };
        match widget {
            WID_BV_LIST => {
                size.resize.height = get_engine_list_height(self.vehicle_type);
                size.fill.height = size.resize.height;
                size.size.height = 3 * size.resize.height;
                let columns = self.badge_classes.with(|classes| {
                    let widths = classes.column_widths.iter();
                    widths.fold(0_u32, |total, width| total.wrapping_add(*width))
                });
                let cell =
                    get_vehicle_image_cell_size(self.vehicle_type, EngineImageType::EIT_PURCHASE);
                let row = columns + cell.extend_left + cell.extend_right + 165;
                size.size.width = size.size.width.max(row) + size.padding.width;
            }

            WID_BV_PANEL => {
                let text = get_height(FontSize::FS_NORMAL) * self.details_height.get();
                size.size.height = text.cast_unsigned() + size.padding.height;
            }

            WID_BV_SORT_ASCENDING_DESCENDING => {
                let mut d = text_size(w.core_widget(widget).string());
                // Doubled since the string is centred and it also looks better.
                d.width += sort_button_width() * 2;
                fit(size, d);
            }

            WID_BV_CARGO_FILTER_DROPDOWN => {
                let width = self.build_cargo_drop_down_list().get_dimension().width;
                size.size.width = size.size.width.max(width + size.padding.width);
            }

            // Hide the configuration button if no configurable badges are present.
            WID_BV_CONFIGURE_BADGES if self.has_no_badge_classes() => {
                size.size.width = 0;
                size.size.height = 0;
            }

            WID_BV_BUILD => button_size(
                size,
                STR_BUY_VEHICLE_TRAIN_BUY_VEHICLE_BUTTON,
                STR_BUY_VEHICLE_TRAIN_BUY_REFIT_VEHICLE_BUTTON,
            ),

            WID_BV_SHOW_HIDE => button_size(
                size,
                STR_BUY_VEHICLE_TRAIN_HIDE_TOGGLE_BUTTON,
                STR_BUY_VEHICLE_TRAIN_SHOW_TOGGLE_BUTTON,
            ),

            _ => {}
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_BV_LIST => self.eng_list.with(|eng_list| {
                self.badge_classes.with(|badge_classes| {
                    draw_engine_list(&EngineList {
                        r#type: self.vehicle_type,
                        r,
                        eng_list,
                        sb: w.scrollbar(WID_BV_SCROLLBAR),
                        selected_id: self.sel_engine.get(),
                        show_count: false,
                        selected_group: GroupID::DEFAULT_GROUP,
                        badge_classes,
                    });
                });
            }),

            WID_BV_SORT_ASCENDING_DESCENDING => {
                let state = if self.descending_sort_order.get() {
                    SortButtonState::SBS_DOWN
                } else {
                    SortButtonState::SBS_UP
                };
                w.draw_sort_button_state(widget, state);
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        self.generate_build_list(w);
        let count = self.eng_list.with(|list| list.len());
        w.scrollbar(WID_BV_SCROLLBAR).set_count(count);

        let none = self.sel_engine.get() == EngineID::Invalid;
        w.set_widgets_disabled_state(none, &[WID_BV_SHOW_HIDE, WID_BV_BUILD]);

        // Disable renaming engines in network games if you are not the server.
        w.set_widget_disabled_state(WID_BV_RENAME, none || (networking() && !network_server()));

        w.draw_widgets();

        if !w.is_shaded() {
            let mut needed_height = self.details_height.get();
            // Draw details panels.
            let sel_engine = self.sel_engine.get();
            if sel_engine != EngineID::Invalid {
                let r = w.core_widget(WID_BV_PANEL).get_current_rect();
                let r = r.shrink(widget_dimensions().framerect);
                let te = self.te.get();
                let text_end = draw_vehicle_purchase_info(r.left, r.right, r.top, sel_engine, &te);
                let lines = (text_end - r.top) / get_height(FontSize::FS_NORMAL);
                needed_height = needed_height.max(lines);
            }
            if needed_height != self.details_height.get() {
                // Details window are not high enough, enlarge them.
                let resize = needed_height - self.details_height.get();
                self.details_height.set(needed_height);
                w.re_init(0, resize * get_height(FontSize::FS_NORMAL), false);
            }
        }
    }

    fn on_query_text_finished(&self, _w: WindowRef, str: Option<&[u8]>) {
        let Some(text) = str else {
            return;
        };

        CmdRenameEngine {
            engine_id: self.rename_engine.get(),
            text,
        }
        .post(
            for_type(STR_ERROR_CAN_T_RENAME_TRAIN_TYPE, self.vehicle_type),
            CommandCallback::NONE,
        );
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original keeps the criterion in a uint8_t and the cargo in a CargoType"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, click_result: i32) {
        match widget {
            WID_BV_SORT_DROPDOWN => {
                if i32::from(self.sort_criteria.get()) != index {
                    self.sort_criteria.set(index as u8);
                    set_engine_sort_last_criteria(self.vehicle_type, index as u8);
                    self.force_rebuild();
                }
            }

            // Select a cargo filter criteria
            WID_BV_CARGO_FILTER_DROPDOWN => {
                if i32::from(self.cargo_filter_criteria.get().base()) != index {
                    let criteria = CargoType::from_base(index as u8);
                    self.cargo_filter_criteria.set(criteria);
                    set_engine_sort_last_cargo_criteria(self.vehicle_type, criteria);
                    // deactivate filter if criteria is 'Show All', activate it otherwise: `CF_ANY`
                    // lets every engine pass
                    self.force_rebuild();
                    self.select_engine(w, self.sel_engine.get());
                }
            }

            WID_BV_CONFIGURE_BADGES => {
                let feature = feature_of(self.vehicle_type);
                let reopen = self.badge_filters.with_mut(|filters| {
                    handle_badge_configuration_drop_down_click(
                        feature,
                        BADGE_COLUMNS,
                        index,
                        click_result,
                        filters,
                    )
                });

                w.re_init(0, 0, false);

                if reopen {
                    replace_drop_down_list(w, self.badge_configuration(), Some(-1));
                } else {
                    w.close_child_windows(WindowClass::WC_DROPDOWN_MENU);
                }

                // We need to refresh if a filter is removed.
                self.force_rebuild();
            }

            _ => {
                if self.is_badge_filter(widget) {
                    self.badge_filters
                        .with_mut(|filters| select_badge_filter(filters, widget, index));
                    self.force_rebuild();
                }
            }
        }
        w.set_dirty();
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_BV_SCROLLBAR)
            .set_capacity_from_widget(w, WID_BV_LIST, 0);
    }

    fn on_editbox_changed(&self, w: WindowRef, wid: WidgetID) {
        if wid == WID_BV_FILTER {
            self.string_filter
                .with_mut(|filter| self.vehicle_editbox.set_filter_term_of(filter));
            w.invalidate_data(0, true);
        }
    }
}

/// `_build_vehicle_desc`.
pub(crate) static BUILD_VEHICLE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_vehicle",
    (240, 268),
    WindowClass::WC_BUILD_VEHICLE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_VEHICLE_WIDGETS,
)
.with_hotkeys(&HOTKEYS);

/// `ShowBuildVehicleWindow`: open the window to buy vehicles of a type in the depot at `tile`, or to
/// see those that are for sale if it is `INVALID_TILE`.
pub(crate) fn show_build_vehicle_window(tile: TileIndex, r#type: VehicleType) {
    // We want to be able to open both Available Train as Available Ships,
    //  so if tile == INVALID_TILE (Available XXX Window), use 'type' as unique number.
    //  As it always is a low value, it won't collide with any real tile
    //  number.
    let num = if tile == TileIndex::INVALID_TILE {
        WindowNumber::from(r#type)
    } else {
        WindowNumber::from(tile)
    };

    native_assert!(is_company_buildable_vehicle_type(r#type));

    close_window_by_id(WindowClass::WC_BUILD_VEHICLE, num, true, 0);

    BuildVehicleWindow::open(tile, r#type, num);
}

/// `ShowBuildVehicleWindow`, for `depot_gui.cpp`. It goes with #1511.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_build_vehicle_window(tile: TileIndex, r#type: VehicleType) {
    show_build_vehicle_window(tile, r#type);
}
