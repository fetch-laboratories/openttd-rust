/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for autoreplace handling (`autoreplace_gui.cpp`): the window that replaces the vehicles of a
//! group by others. What the simulation tells it is in the core's file of the same name, and the
//! lists of engines are those of `build_vehicle_gui.rs`.
//!
//! The lists are made in plain vectors and put into the cells at the end: whether an engine can
//! replace another, and the order of two engines, may depend on callbacks of a `NewGRF`.

use crate::build_vehicle_gui::{
    EngineList, display_vehicle_sort_drop_down, draw_engine_list, draw_vehicle_purchase_info,
    engine_sort_last_criteria, engine_sort_last_order, engine_sort_show_hidden_engines,
    engine_sort_string, fill_default_capacities, get_engine_list_height,
    gui_engine_list_add_children, set_engine_sort_last_criteria, set_engine_sort_last_order,
    set_engine_sort_show_hidden_engines, sort_function,
};
use crate::dropdown::{show_drop_down_list, show_drop_down_menu};
use crate::engine_gui::eng_list_sort;
use crate::rail_gui::get_rail_type_drop_down_list;
use crate::road_gui::get_road_type_drop_down_list;
use crate::vehicle_gui::integer;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::CargoType;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::group_type::GroupID;
use openttd_kernels::gui_api::{
    CmdChangeCompanySetting, CmdSetAutoReplace, CmdSetGroupFlag, CommandCallback, CompanyRef,
    Dimension, DropDownList, DropDownOptions, EMPTY_CARGO_ARRAY, EngineDisplayFlag,
    EngineDisplayFlags, EngineID, EngineNameContext, EngineRef, GUIBadgeClasses, GUIEngineListItem,
    GUIList, GroupFlag, GroupRef, NWidContainerFlag, NWidContainerFlags, NWidgetPart, Point,
    PostedCommand, RailVehicleTypes, Rect, RustWindowDesc, SortButtonState, TestedEngineDetails,
    TextStyle, TooltipCloseCondition, VehicleType, WidgetDimensions, WidgetID, WidgetSize,
    WidgetType, WindowCell, WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, check_autoreplace_validity, close_window_by_id,
    ctrl_pressed, draw_string, engine_capabilities, engine_has_replacement_for_company,
    engine_has_replacement_when_old_for_company, engine_replacement_for_company, flat_set_insert,
    fleet_transactions, get_encoded_string, get_group_num_engines, get_height, get_rail_type_info,
    get_road_type_info, get_string, get_string_bounding_box, get_string_id_bounding_box,
    get_string_list_bounding_box, groups, gui_show_tooltips, invalidate_window_classes_data,
    invalidate_window_data, is_inside_mm, is_variant_hidden, local_company,
    make_drop_down_list_string_item, maxdim, new_window, pack_engine_name_d_param,
    sort_button_width, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::rail_type::RailType;
use openttd_kernels::road_type::{RoadTramTypes, RoadType};
use openttd_kernels::services_assert::{native_assert, shared};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::{self, Empty};
use openttd_kernels::table::strings::{
    STR_BUTTON_SORT_BY, STR_CONFIG_SETTING_OFF, STR_CONFIG_SETTING_ON, STR_ENGINE_NAME,
    STR_GROUP_ALL_TRAINS, STR_GROUP_DEFAULT_TRAINS, STR_GROUP_NAME, STR_REPLACE_ALL_RAILTYPE,
    STR_REPLACE_ALL_ROADTYPE, STR_REPLACE_ENGINE_WAGON_SELECT_TOOLTIP, STR_REPLACE_ENGINES,
    STR_REPLACE_LEFT_ARRAY_TOOLTIP, STR_REPLACE_NOT_REPLACING,
    STR_REPLACE_NOT_REPLACING_VEHICLE_SELECTED, STR_REPLACE_RAILTYPE_TOOLTIP,
    STR_REPLACE_REMOVE_WAGON, STR_REPLACE_REMOVE_WAGON_GROUP_HELP,
    STR_REPLACE_REMOVE_WAGON_TOOLTIP, STR_REPLACE_REPLACE_INFO_TAB_TOOLTIP,
    STR_REPLACE_REPLACING_WHEN_OLD, STR_REPLACE_RIGHT_ARRAY_TOOLTIP, STR_REPLACE_ROADTYPE_TOOLTIP,
    STR_REPLACE_START_BUTTON_TOOLTIP, STR_REPLACE_STOP_BUTTON_TOOLTIP,
    STR_REPLACE_VEHICLE_AVAILABLE_VEHICLES, STR_REPLACE_VEHICLE_AVAILABLE_VEHICLES_TOOLTIP,
    STR_REPLACE_VEHICLE_TRAIN, STR_REPLACE_VEHICLE_VEHICLES_IN_USE,
    STR_REPLACE_VEHICLE_VEHICLES_IN_USE_TOOLTIP, STR_REPLACE_VEHICLES_NOW,
    STR_REPLACE_VEHICLES_START, STR_REPLACE_VEHICLES_STOP, STR_REPLACE_VEHICLES_WHEN_OLD,
    STR_REPLACE_VEHICLES_WHITE, STR_REPLACE_WAGONS, STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN,
    STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN_TOOLTIP, STR_TOOLTIP_SORT_CRITERIA,
    STR_TOOLTIP_SORT_ORDER,
};
use openttd_kernels::type_registry::{iterate_sorted_railtypes, iterate_sorted_roadtypes};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill,
    set_matrix_data_tip, set_minimal_size, set_minimal_text_lines, set_resize, set_scrollbar,
    set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_RV_CAPTION, WID_RV_INFO_TAB, WID_RV_LEFT_DETAILS, WID_RV_LEFT_MATRIX,
    WID_RV_LEFT_SCROLLBAR, WID_RV_RAIL_TYPE_DROPDOWN, WID_RV_RIGHT_DETAILS, WID_RV_RIGHT_MATRIX,
    WID_RV_RIGHT_SCROLLBAR, WID_RV_ROAD_TYPE_DROPDOWN, WID_RV_SHOW_HIDDEN_ENGINES,
    WID_RV_SORT_ASCENDING_DESCENDING, WID_RV_SORT_DROPDOWN, WID_RV_START_REPLACE,
    WID_RV_STOP_REPLACE, WID_RV_TRAIN_ENGINEWAGON_DROPDOWN, WID_RV_TRAIN_WAGONREMOVE_TOGGLE,
};
use std::cell::Cell;

/// `_start_replace_dropdown`.
const START_REPLACE_DROPDOWN: [StringID; 2] =
    [STR_REPLACE_VEHICLES_NOW, STR_REPLACE_VEHICLES_WHEN_OLD];

/// The places of the two lists, of their selected engines and of the widgets for them.
const LEFT: usize = 0;
/// See [`LEFT`].
const RIGHT: usize = 1;
/// The scrollbar of each list.
const SCROLLBARS: [WidgetID; 2] = [WID_RV_LEFT_SCROLLBAR, WID_RV_RIGHT_SCROLLBAR];
/// The panel with the details of each selected engine.
const DETAILS: [WidgetID; 2] = [WID_RV_LEFT_DETAILS, WID_RV_RIGHT_DETAILS];

/// One of the four strings for the vehicle types, of which `trains` is the first.
fn for_type(trains: StringID, vehicle_type: VehicleType) -> StringID {
    StringID::from_base(trains.base() + u32::from(vehicle_type.to_underlying()))
}

/// Make a widget large enough for a content of the size `d`, with its padding.
fn fit(size: &mut WidgetSize, mut d: Dimension) {
    d.width += size.padding.width;
    d.height += size.padding.height;
    size.size = maxdim(size.size, d);
}

/// "On" or "off".
const fn on_or_off(on: bool) -> StringID {
    if on {
        STR_CONFIG_SETTING_ON
    } else {
        STR_CONFIG_SETTING_OFF
    }
}

/// `ReplaceVehicleWindow`: window for the autoreplacing of vehicles.
struct ReplaceVehicleWindow {
    /// Selected engine left and right.
    sel_engine: [Cell<EngineID>; 2],
    /// Left and right list of engines.
    engines: [WindowCell<GUIList<GUIEngineListItem>>; 2],
    /// If `true`, engines are replaced, if `false`, wagons are replaced (only for trains).
    replace_engines: Cell<bool>,
    /// Also reset `sel_engine` while updating left and/or right and no valid engine selected.
    reset_sel_engine: Cell<bool>,
    /// Group selected to replace.
    sel_group: Cell<GroupID>,
    /// Minimal needed height of the details panels, in text lines (found so far).
    details_height: Cell<i32>,
    /// Type of vehicle in this window.
    vehicle_type: VehicleType,
    /// Criteria of sorting vehicles.
    sort_criteria: Cell<u8>,
    /// Order of sorting vehicles.
    descending_sort_order: Cell<bool>,
    /// Whether to show the hidden engines.
    show_hidden_engines: Cell<bool>,
    /// Type of rail tracks selected. `INVALID_RAILTYPE` to show all.
    sel_railtype: Cell<RailType>,
    /// Type of road selected. `INVALID_ROADTYPE` to show all.
    sel_roadtype: Cell<RoadType>,
    /// The badge classes of the vehicle type.
    badge_classes: WindowCell<GUIBadgeClasses>,
}

impl ReplaceVehicleWindow {
    /// The constructor.
    fn open(desc: &'static RustWindowDesc, vehicletype: VehicleType, id_g: GroupID) -> WindowRef {
        let list_to_build = || {
            let mut list = GUIList::new();
            list.force_rebuild();
            WindowCell::new(list)
        };
        new_window(
            desc,
            |_| Self {
                sel_engine: [const { Cell::new(EngineID::Invalid) }; 2],
                engines: [list_to_build(), list_to_build()],
                replace_engines: Cell::new(true),
                reset_sel_engine: Cell::new(true),
                sel_group: Cell::new(GroupID::Invalid),
                details_height: Cell::new(if vehicletype == VehicleType::VEH_TRAIN {
                    10
                } else {
                    9
                }),
                vehicle_type: vehicletype,
                sort_criteria: Cell::new(0),
                descending_sort_order: Cell::new(false),
                show_hidden_engines: Cell::new(engine_sort_show_hidden_engines(vehicletype)),
                sel_railtype: Cell::new(RailType::INVALID_RAILTYPE),
                sel_roadtype: Cell::new(RoadType::INVALID_ROADTYPE),
                badge_classes: WindowCell::new(GUIBadgeClasses::EMPTY),
            },
            |this, w| {
                w.create_nested_tree();

                let widget = w.core_widget(WID_RV_SHOW_HIDDEN_ENGINES);
                widget.set_string(for_type(STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN, vehicletype));
                widget.set_tool_tip(for_type(
                    STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN_TOOLTIP,
                    vehicletype,
                ));
                widget.set_lowered(this.show_hidden_engines.get());
                w.finish_init_nested(WindowNumber::from(vehicletype));

                this.sort_criteria
                    .set(engine_sort_last_criteria(vehicletype));
                this.descending_sort_order
                    .set(engine_sort_last_order(vehicletype));
                w.set_owner(local_company(shared()));
                this.sel_group.set(id_g);
            },
        )
    }

    /// `engines[side].ForceRebuild()`.
    fn force_rebuild(&self, side: usize) {
        self.engines[side].with_mut(GUIList::force_rebuild);
    }

    /// `engines[side].NeedRebuild()`.
    fn need_rebuild(&self, side: usize) -> bool {
        self.engines[side].with(GUIList::need_rebuild)
    }

    /// `vscroll[side]->SetCount(engines[side].size())`.
    fn update_count(&self, w: WindowRef, side: usize) {
        let count = self.engines[side].with(|list| list.len());
        w.scrollbar(SCROLLBARS[side]).set_count(count);
    }

    /// `GenerateReplaceRailList`: figure out if an engine should be added to a list.
    ///
    /// If `draw_left`, the left list is drawn (the engines specific to the railtype you selected).
    /// If `show_engines`, the locomotives are drawn, else the wagons are drawn (never both).
    /// Returns whether the engine should be in the list (based on this check).
    fn generate_replace_rail_list(
        &self,
        e: EngineRef,
        draw_left: bool,
        show_engines: bool,
    ) -> bool {
        let rvi = e.rail_veh_info();

        // Ensure that the wagon/engine selection fits the engine.
        if (rvi.railveh_type() == RailVehicleTypes::RAILVEH_WAGON) == show_engines {
            return false;
        }

        if draw_left && self.sel_railtype.get() != RailType::INVALID_RAILTYPE {
            // Ensure that the railtype is specific to the selected one
            if !rvi.railtypes().test(self.sel_railtype.get()) {
                return false;
            }
        }
        true
    }

    /// Whether the engine `e` belongs in the left list, if `draw_left`, or else in the right one.
    fn is_listed(&self, e: EngineRef, draw_left: bool) -> bool {
        let company = local_company(shared());
        if !draw_left
            && !self.show_hidden_engines.get()
            && is_variant_hidden(engine_capabilities(), e, company)
        {
            return false;
        }
        let eid = e.index();
        match self.vehicle_type {
            VehicleType::VEH_TRAIN => {
                // special rules for trains
                if !self.generate_replace_rail_list(e, draw_left, self.replace_engines.get()) {
                    return false;
                }
            }

            VehicleType::VEH_ROAD => {
                // Ensure that the roadtype is specific to the selected one
                let selected = self.sel_roadtype.get();
                if draw_left
                    && selected != RoadType::INVALID_ROADTYPE
                    && e.road_veh_info().roadtype() != selected
                {
                    return false;
                }
            }

            _ => {}
        }

        if draw_left {
            let sel_group = self.sel_group.get();
            let num_engines = get_group_num_engines(groups(), company, sel_group, eid);

            // Skip drawing the engines we don't have any of and haven't set for replacement
            num_engines != 0
                || engine_replacement_for_company(
                    CompanyRef::from_id(company),
                    eid,
                    sel_group,
                    None,
                ) != EngineID::Invalid
        } else {
            let from = self.sel_engine[LEFT].get();
            check_autoreplace_validity(fleet_transactions(), from, eid, company)
        }
    }

    /// `GenerateReplaceVehList`: generate the left engines list, if `draw_left`, otherwise the right
    /// one.
    fn generate_replace_veh_list(&self, draw_left: bool) {
        let mut variants: Vec<EngineID> = Vec::new();
        let mut selected_engine = EngineID::Invalid;
        let vehicle_type = self.vehicle_type;
        let side = if draw_left { LEFT } else { RIGHT };

        let mut list: Vec<GUIEngineListItem> = Vec::new();

        for e in EngineRef::iterate_type(vehicle_type) {
            if !self.is_listed(e, draw_left) {
                continue;
            }

            let eid = e.index();
            let flags = if side == LEFT {
                EngineDisplayFlags::EMPTY
            } else {
                e.display_flags()
            };
            list.push(GUIEngineListItem::new(eid, e.info().variant_id(), flags, 0));

            if side == RIGHT {
                let mut parent = e.info().variant_id();
                while parent != EngineID::Invalid && flat_set_insert(&mut variants, parent) {
                    parent = EngineRef::get(parent).info().variant_id();
                }
            }
            if eid == self.sel_engine[side].get() {
                selected_engine = eid; // The selected engine is still in the list
            }
        }

        if side == RIGHT {
            // ensure primary engine of variant group is in list
            for &variant in &variants {
                if !list.iter().any(|item| item.engine_id == variant) {
                    let e = EngineRef::get(variant);
                    let flags = e.display_flags().set(EngineDisplayFlag::Shaded);
                    let item = GUIEngineListItem::new(variant, e.info().variant_id(), flags, 0);
                    list.push(item);
                }
            }
        }

        // update which engine we selected (the same or none, if it's not in the list anymore)
        self.sel_engine[side].set(selected_engine);
        if draw_left {
            // By number.
            eng_list_sort(&mut list, sort_function(vehicle_type, 0), false);
            self.engines[side].with_mut(|engines| engines.rebuild_with(|items| *items = list));
        } else {
            let compare = sort_function(vehicle_type, self.sort_criteria.get());
            eng_list_sort(&mut list, compare, self.descending_sort_order.get());
            self.engines[side].with_mut(|engines| {
                engines.rebuild_with(|items| gui_engine_list_add_children(items, &list));
            });
        }
    }

    /// `GenerateLists`: generate the lists.
    fn generate_lists(&self, w: WindowRef) {
        let e = self.sel_engine[LEFT].get();
        let reset_sel_engine = self.reset_sel_engine.get();

        if self.need_rebuild(LEFT) {
            // We need to rebuild the left engines list
            self.generate_replace_veh_list(true);
            self.update_count(w, LEFT);
            if reset_sel_engine && self.sel_engine[LEFT].get() == EngineID::Invalid {
                let first = self.engines[LEFT].with(|list| list.first().copied());
                if let Some(first) = first {
                    self.sel_engine[LEFT].set(first.engine_id);
                }
            }
        }

        if self.need_rebuild(RIGHT) || e != self.sel_engine[LEFT].get() {
            // Either we got a request to rebuild the right engines list, or the left engines list
            // selected a different engine
            if self.sel_engine[LEFT].get() == EngineID::Invalid {
                // Always empty the right engines list when nothing is selected in the left engines
                // list
                self.engines[RIGHT].with_mut(GUIList::clear);
                self.sel_engine[RIGHT].set(EngineID::Invalid);
                self.update_count(w, RIGHT);
            } else {
                if reset_sel_engine {
                    // Select the current replacement for sel_engine[0].
                    let c = CompanyRef::from_id(local_company(shared()));
                    let from = self.sel_engine[LEFT].get();
                    let to = engine_replacement_for_company(c, from, self.sel_group.get(), None);
                    self.sel_engine[RIGHT].set(to);
                }
                // Regenerate the list on the right. Note: This resets sel_engine[1] to
                // EngineID::Invalid, if it is no longer available.
                self.generate_replace_veh_list(false);
                self.update_count(w, RIGHT);
                let selected = self.sel_engine[RIGHT].get();
                if reset_sel_engine && selected != EngineID::Invalid {
                    let position = self.engines[RIGHT].with(|list| {
                        let found = list.iter().position(|item| item.engine_id == selected);
                        found.unwrap_or(list.len())
                    });
                    let vscroll = w.scrollbar(SCROLLBARS[RIGHT]);
                    vscroll.scroll_towards(int(position));
                }
            }
        }
        // Reset the flags about needed updates
        self.engines[LEFT].with_mut(GUIList::rebuild_done);
        self.engines[RIGHT].with_mut(GUIList::rebuild_done);
        self.reset_sel_engine.set(false);
    }

    /// `ReplaceClick_StartReplace`: handle click on the start replace button.
    /// `replace_when_old`: replace now or only when old?
    fn replace_click_start_replace(&self, replace_when_old: bool) {
        CmdSetAutoReplace {
            id_g: self.sel_group.get(),
            old_engine_type: self.sel_engine[LEFT].get(),
            new_engine_type: self.sel_engine[RIGHT].get(),
            when_old: replace_when_old,
        }
        .post(StringID::from_base(0), CommandCallback::NONE);
    }

    /// Stop replacing the engine `veh_from`.
    fn stop_replace(&self, veh_from: EngineID) {
        CmdSetAutoReplace {
            id_g: self.sel_group.get(),
            old_engine_type: veh_from,
            new_engine_type: EngineID::Invalid,
            when_old: false,
        }
        .post(StringID::from_base(0), CommandCallback::NONE);
    }

    /// `OnRailRoadTypeChange`: perform tasks after rail or road type is changed.
    fn on_rail_road_type_change(&self, w: WindowRef) {
        // Reset scrollbar positions
        for scrollbar in SCROLLBARS {
            let _ = w.scrollbar(scrollbar).set_position(0);
        }
        // Rebuild the lists
        self.force_rebuild(LEFT);
        self.force_rebuild(RIGHT);
        self.reset_sel_engine.set(true);
        w.set_dirty();
    }

    /// `WID_RV_CAPTION`: the title.
    fn caption(&self) -> Vec<u8> {
        let vehicle = for_type(STR_REPLACE_VEHICLE_TRAIN, self.vehicle_type);
        let sel_group = self.sel_group.get();
        let (group, id) = match sel_group {
            GroupID::ALL_GROUP => (for_type(STR_GROUP_ALL_TRAINS, self.vehicle_type), Empty),
            GroupID::DEFAULT_GROUP => {
                (for_type(STR_GROUP_DEFAULT_TRAINS, self.vehicle_type), Empty)
            }
            _ => (STR_GROUP_NAME, integer(sel_group.base())),
        };
        let params = [integer(vehicle.base()), integer(group.base()), id];
        get_string(STR_REPLACE_VEHICLES_WHITE, params)
    }

    /// `WID_RV_TRAIN_WAGONREMOVE_TOGGLE`: whether wagons are removed.
    fn wagon_removal(&self) -> Vec<u8> {
        let sel_group = self.sel_group.get();
        let (group, id, remove_wagon) = if let Some(g) = GroupRef::get_if_valid(sel_group) {
            let remove_wagon = g.flags().test(GroupFlag::ReplaceWagonRemoval);
            (STR_GROUP_NAME, integer(sel_group.base()), remove_wagon)
        } else {
            let c = CompanyRef::from_id(local_company(shared()));
            let group = for_type(STR_GROUP_DEFAULT_TRAINS, self.vehicle_type);
            (group, Empty, c.renew_keep_length())
        };
        let state = integer(on_or_off(remove_wagon).base());
        get_string(STR_REPLACE_REMOVE_WAGON, [integer(group.base()), id, state])
    }

    /// `WID_RV_INFO_TAB`: what the selected engine is replaced by.
    fn info_text(&self) -> Vec<u8> {
        let c = CompanyRef::from_id(local_company(shared()));
        let from = self.sel_engine[LEFT].get();
        let sel_group = self.sel_group.get();
        if from == EngineID::Invalid {
            return get_string(STR_REPLACE_NOT_REPLACING_VEHICLE_SELECTED, []);
        }
        if !engine_has_replacement_for_company(c, from, sel_group) {
            return get_string(STR_REPLACE_NOT_REPLACING, []);
        }
        let mut when_old = false;
        let e = engine_replacement_for_company(c, from, sel_group, Some(&mut when_old));
        let str = if when_old {
            STR_REPLACE_REPLACING_WHEN_OLD
        } else {
            STR_ENGINE_NAME
        };
        let name = pack_engine_name_d_param(e, EngineNameContext::PurchaseList, 0);
        get_string(str, [integer(name)])
    }

    /// `WID_RV_LEFT_MATRIX` and `WID_RV_RIGHT_MATRIX`: a click in the list of a `side`, whose widget
    /// is `widget`.
    fn click_list(&self, w: WindowRef, pt: Point, side: usize, widget: WidgetID) {
        let mut e = EngineID::Invalid;
        let count = self.engines[side].with(|list| list.len());
        let vscroll = w.scrollbar(SCROLLBARS[side]);
        if let Some(place) = vscroll.scrolled_item(count, pt.y, w, widget, 0, -1) {
            let item = self.engines[side].with(|list| list[place]);
            let dim = widget_dimensions();
            let r = w
                .core_widget(widget)
                .get_current_rect()
                .shrink(dim.matrix)
                .with_width(
                    dim.hsep_indent * (i32::from(item.indent) + 1),
                    current_text_dir() == TextDirection::TD_RTL,
                );
            if item.flags.test(EngineDisplayFlag::HasVariants)
                && is_inside_mm(size(r.left), size(r.right), size(pt.x))
            {
                // toggle folded flag on engine
                native_assert!(item.variant_id != EngineID::Invalid);
                let engine = EngineRef::get(item.variant_id);
                engine.set_display_flags(engine.display_flags().flip(EngineDisplayFlag::IsFolded));

                // Update the autoreplace window
                let number = WindowNumber::from(self.vehicle_type);
                invalidate_window_data(WindowClass::WC_REPLACE_VEHICLE, number, 0, false);
                // The build windows needs updating as well
                invalidate_window_classes_data(WindowClass::WC_BUILD_VEHICLE, 0, false);
                return;
            }
            if !item.flags.test(EngineDisplayFlag::Shaded) {
                e = item.engine_id;
            }
        }

        // If Ctrl is pressed on the left side and we don't have any engines of the selected type,
        // stop autoreplacing. This is most common when we have finished autoreplacing the engine
        // and want to remove it from the list.
        let company = local_company(shared());
        let has_none = |group| get_group_num_engines(groups(), company, group, e) == 0;
        if side == LEFT
            && ctrl_pressed()
            && e != EngineID::Invalid
            && (has_none(self.sel_group.get()) || has_none(GroupID::ALL_GROUP))
        {
            self.stop_replace(e);
            return;
        }

        if e == self.sel_engine[side].get() {
            return; // we clicked the one we already selected
        }
        self.sel_engine[side].set(e);
        if side == LEFT {
            self.force_rebuild(RIGHT);
            self.reset_sel_engine.set(true);
        }
        w.set_dirty();
    }

    /// `WID_RV_TRAIN_WAGONREMOVE_TOGGLE`: turn the removal of wagons on or off.
    fn toggle_wagon_removal(&self) {
        let sel_group = self.sel_group.get();
        if let Some(g) = GroupRef::get_if_valid(sel_group) {
            CmdSetGroupFlag {
                group_id: sel_group,
                flag: GroupFlag::ReplaceWagonRemoval,
                value: !g.flags().test(GroupFlag::ReplaceWagonRemoval),
                recursive: ctrl_pressed(),
            }
            .post(StringID::from_base(0), CommandCallback::NONE);
        } else {
            // toggle renew_keep_length
            let c = CompanyRef::from_id(local_company(shared()));
            CmdChangeCompanySetting {
                name: b"company.renew_keep_length".as_slice(),
                value: i32::from(!c.renew_keep_length()),
            }
            .post(StringID::from_base(0), CommandCallback::NONE);
        }
    }

    /// Draw the details of the selected engines. Returns the height that the panels need, in text
    /// lines.
    fn draw_details(&self, w: WindowRef) -> i32 {
        let mut needed_height = self.details_height.get();
        for (selected, panel) in self.sel_engine.iter().zip(DETAILS) {
            let selected = selected.get();
            if selected == EngineID::Invalid {
                continue;
            }
            // Use default engine details without refitting
            let mut ted = TestedEngineDetails {
                cost: 0,
                cargo: CargoType::INVALID_CARGO,
                capacity: 0,
                mail_capacity: 0,
                all_capacities: EMPTY_CARGO_ARRAY,
            };
            fill_default_capacities(&mut ted, EngineRef::get(selected));

            let dim = widget_dimensions();
            let r = w.core_widget(panel).get_current_rect();
            let r = r.shrink_across(dim.frametext, dim.framerect);
            let text_end = draw_vehicle_purchase_info(r.left, r.right, r.top, selected, &ted);
            let lines = (text_end - r.top) / get_height(FontSize::FS_NORMAL);
            needed_height = needed_height.max(lines);
        }
        needed_height
    }
}

/// A place in a list as the `int` of the original.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original counts the places in an `int`"
)]
const fn int(place: usize) -> i32 {
    place as i32
}

/// A coordinate as `IsInsideMM` takes it.
#[expect(
    clippy::cast_sign_loss,
    reason = "`IsInsideMM` takes a `size_t` for an `int`, below 0 too"
)]
const fn size(coordinate: i32) -> usize {
    coordinate as usize
}

impl WindowHandler for ReplaceVehicleWindow {
    fn on_init(&self, _w: WindowRef) {
        let trains = GrfSpecFeature::GSF_TRAINS.to_underlying();
        let feature = trains + self.vehicle_type.to_underlying();
        let classes = GUIBadgeClasses::new(GrfSpecFeature::from_underlying(feature));
        self.badge_classes.with_mut(|kept| *kept = classes);
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let text_size = |str| get_string_id_bounding_box(str, FontSize::FS_NORMAL);
        match widget {
            WID_RV_SORT_ASCENDING_DESCENDING => {
                let mut d = text_size(w.core_widget(widget).string());
                // Doubled since the string is centred and it also looks better.
                d.width += sort_button_width() * 2;
                fit(size, d);
            }

            WID_RV_LEFT_MATRIX | WID_RV_RIGHT_MATRIX => {
                size.resize.height = get_engine_list_height(self.vehicle_type);
                size.fill.height = size.resize.height;
                let ground = matches!(
                    self.vehicle_type,
                    VehicleType::VEH_TRAIN | VehicleType::VEH_ROAD
                );
                size.size.height = (if ground { 8 } else { 4 }) * size.resize.height;
            }

            WID_RV_LEFT_DETAILS | WID_RV_RIGHT_DETAILS => {
                let text = get_height(FontSize::FS_NORMAL) * self.details_height.get();
                size.size.height = text.cast_unsigned() + size.padding.height;
            }

            WID_RV_TRAIN_WAGONREMOVE_TOGGLE => {
                // The string of the widget, which has none, and not the text that it shows.
                let str = w.core_widget(widget).string();
                let sel_group = self.sel_group.get();
                let group_str = if GroupRef::is_valid_id(sel_group) {
                    STR_GROUP_NAME
                } else {
                    for_type(STR_GROUP_DEFAULT_TRAINS, self.vehicle_type)
                };
                let measure = |on| {
                    let group = integer(group_str.base());
                    let params = [
                        group,
                        integer(sel_group.base()),
                        integer(on_or_off(on).base()),
                    ];
                    get_string_bounding_box(&get_string(str, params), FontSize::FS_NORMAL)
                };
                fit(size, maxdim(measure(true), measure(false)));
            }

            WID_RV_TRAIN_ENGINEWAGON_DROPDOWN => {
                let d = text_size(STR_REPLACE_ENGINES);
                fit(size, maxdim(d, text_size(STR_REPLACE_WAGONS)));
            }

            WID_RV_INFO_TAB => {
                let d = text_size(STR_REPLACE_NOT_REPLACING);
                let other = text_size(STR_REPLACE_NOT_REPLACING_VEHICLE_SELECTED);
                fit(size, maxdim(d, other));
            }

            WID_RV_RAIL_TYPE_DROPDOWN => {
                let texts =
                    iterate_sorted_railtypes().map(|rt| get_rail_type_info(rt).replace_text());
                fit(
                    size,
                    texts.map(text_size).fold(Dimension::default(), maxdim),
                );
            }

            WID_RV_ROAD_TYPE_DROPDOWN => {
                let texts =
                    iterate_sorted_roadtypes().map(|rt| get_road_type_info(rt).replace_text());
                fit(
                    size,
                    texts.map(text_size).fold(Dimension::default(), maxdim),
                );
            }

            WID_RV_START_REPLACE => {
                let d = text_size(STR_REPLACE_VEHICLES_START);
                let list =
                    get_string_list_bounding_box(&START_REPLACE_DROPDOWN, FontSize::FS_NORMAL);
                fit(size, maxdim(d, list));
            }

            _ => {}
        }
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let str = match widget {
            WID_RV_CAPTION => return self.caption(),

            WID_RV_SORT_DROPDOWN => engine_sort_string(self.vehicle_type, self.sort_criteria.get()),

            WID_RV_TRAIN_WAGONREMOVE_TOGGLE => return self.wagon_removal(),

            WID_RV_TRAIN_ENGINEWAGON_DROPDOWN => {
                if self.replace_engines.get() {
                    STR_REPLACE_ENGINES
                } else {
                    STR_REPLACE_WAGONS
                }
            }

            WID_RV_RAIL_TYPE_DROPDOWN => match self.sel_railtype.get() {
                RailType::INVALID_RAILTYPE => STR_REPLACE_ALL_RAILTYPE,
                rt => get_rail_type_info(rt).replace_text(),
            },

            WID_RV_ROAD_TYPE_DROPDOWN => match self.sel_roadtype.get() {
                RoadType::INVALID_ROADTYPE => STR_REPLACE_ALL_ROADTYPE,
                rt => get_road_type_info(rt).replace_text(),
            },

            _ => return WindowRef::base_get_widget_string(stringid),
        };
        get_string(str, [])
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_RV_SORT_ASCENDING_DESCENDING => {
                let state = if self.descending_sort_order.get() {
                    SortButtonState::SBS_DOWN
                } else {
                    SortButtonState::SBS_UP
                };
                w.draw_sort_button_state(widget, state);
            }

            WID_RV_INFO_TAB => {
                let dim = widget_dimensions();
                let r = r.shrink_across(dim.frametext, dim.framerect);
                let style = TextStyle {
                    colour: TextColour::TC_BLACK,
                    align: StringAlignment::SA_HOR_CENTER,
                    ..TextStyle::DEFAULT
                };
                draw_string(r.left, r.right, r.top, &self.info_text(), style);
            }

            WID_RV_LEFT_MATRIX | WID_RV_RIGHT_MATRIX => {
                let side = if widget == WID_RV_LEFT_MATRIX {
                    LEFT
                } else {
                    RIGHT
                };

                // Do the actual drawing
                self.engines[side].with(|eng_list| {
                    self.badge_classes.with(|badge_classes| {
                        draw_engine_list(&EngineList {
                            r#type: self.vehicle_type,
                            r,
                            eng_list,
                            sb: w.scrollbar(SCROLLBARS[side]),
                            selected_id: self.sel_engine[side].get(),
                            show_count: side == LEFT,
                            selected_group: self.sel_group.get(),
                            badge_classes,
                        });
                    });
                });
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        if self.need_rebuild(LEFT) || self.need_rebuild(RIGHT) {
            self.generate_lists(w);
        }

        let c = CompanyRef::from_id(local_company(shared()));
        let sel_group = self.sel_group.get();
        let [from, to] = [self.sel_engine[LEFT].get(), self.sel_engine[RIGHT].get()];

        // Disable the "Start Replacing" button if:
        //    Either engines list is empty
        // or The selected replacement engine has a replacement (to prevent loops).
        let no_start = from == EngineID::Invalid
            || to == EngineID::Invalid
            || engine_replacement_for_company(c, to, sel_group, None) != EngineID::Invalid;
        w.set_widget_disabled_state(WID_RV_START_REPLACE, no_start);

        // Disable the "Stop Replacing" button if:
        //   The left engines list (existing vehicle) is empty
        //   or The selected vehicle has no replacement set up
        let no_stop =
            from == EngineID::Invalid || !engine_has_replacement_for_company(c, from, sel_group);
        w.set_widget_disabled_state(WID_RV_STOP_REPLACE, no_stop);

        w.draw_widgets();

        if !w.is_shaded() {
            // Draw details panels.
            let needed_height = self.draw_details(w);
            if needed_height != self.details_height.get() {
                // Details window are not high enough, enlarge them.
                self.details_height.set(needed_height);
                w.re_init(0, 0, false);
            }
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_RV_SORT_ASCENDING_DESCENDING => {
                let descending = !self.descending_sort_order.get();
                self.descending_sort_order.set(descending);
                set_engine_sort_last_order(self.vehicle_type, descending);
                self.force_rebuild(RIGHT);
                w.set_dirty();
            }

            WID_RV_SHOW_HIDDEN_ENGINES => {
                let show = !self.show_hidden_engines.get();
                self.show_hidden_engines.set(show);
                set_engine_sort_show_hidden_engines(self.vehicle_type, show);
                self.force_rebuild(RIGHT);
                w.set_widget_lowered_state(widget, show);
                w.set_dirty();
            }

            WID_RV_SORT_DROPDOWN => {
                let selected = self.sort_criteria.get().into();
                display_vehicle_sort_drop_down(w, self.vehicle_type, selected, widget);
            }

            WID_RV_TRAIN_ENGINEWAGON_DROPDOWN => {
                let mut list = DropDownList::new();
                for (string, result) in [(STR_REPLACE_ENGINES, 1), (STR_REPLACE_WAGONS, 0)] {
                    let text = get_string(string, []);
                    list.push(make_drop_down_list_string_item(text, result, false, false));
                }
                let selected = self.replace_engines.get().into();
                show_drop_down_list(w, list, selected, widget, 0, DropDownOptions::EMPTY);
            }

            // Railtype selection dropdown menu
            WID_RV_RAIL_TYPE_DROPDOWN => {
                let list = get_rail_type_drop_down_list(true, true);
                let selected = self.sel_railtype.get().to_underlying().into();
                show_drop_down_list(w, list, selected, widget, 0, DropDownOptions::EMPTY);
            }

            // Roadtype selection dropdown menu
            WID_RV_ROAD_TYPE_DROPDOWN => {
                let rtts = RoadTramTypes::RTTB_ROAD | RoadTramTypes::RTTB_TRAM;
                let list = get_road_type_drop_down_list(rtts, true, true);
                let selected = self.sel_roadtype.get().to_underlying().into();
                show_drop_down_list(w, list, selected, widget, 0, DropDownOptions::EMPTY);
            }

            WID_RV_TRAIN_WAGONREMOVE_TOGGLE => self.toggle_wagon_removal(),

            // Start replacing
            WID_RV_START_REPLACE => {
                if w.core_widget(widget).button_hit(pt) {
                    w.handle_button_click(widget);
                    self.replace_click_start_replace(false);
                } else {
                    let replacement_when_old = engine_has_replacement_when_old_for_company(
                        CompanyRef::from_id(local_company(shared())),
                        self.sel_engine[LEFT].get(),
                        self.sel_group.get(),
                    );
                    let selected = replacement_when_old.into();
                    let disabled_mask = if self.replace_engines.get() {
                        0
                    } else {
                        1 << 1
                    };
                    let strings = &START_REPLACE_DROPDOWN;
                    show_drop_down_menu(w, strings, selected, widget, disabled_mask, 0, 0);
                }
            }

            // Stop replacing
            WID_RV_STOP_REPLACE => self.stop_replace(self.sel_engine[LEFT].get()),

            WID_RV_LEFT_MATRIX => self.click_list(w, pt, LEFT, widget),
            WID_RV_RIGHT_MATRIX => self.click_list(w, pt, RIGHT, widget),

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original keeps the criterion in a uint8_t and casts the types to theirs"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        match widget {
            WID_RV_SORT_DROPDOWN => {
                if i32::from(self.sort_criteria.get()) != index {
                    self.sort_criteria.set(index as u8);
                    set_engine_sort_last_criteria(self.vehicle_type, index as u8);
                    self.force_rebuild(RIGHT);
                    w.set_dirty();
                }
            }

            WID_RV_RAIL_TYPE_DROPDOWN => {
                let temp = RailType::from_underlying(index as u8);
                if temp == self.sel_railtype.get() {
                    return; // we didn't select a new one. No need to change anything
                }
                self.sel_railtype.set(temp);
                self.on_rail_road_type_change(w);
            }

            WID_RV_ROAD_TYPE_DROPDOWN => {
                let temp = RoadType::from_underlying(index as u8);
                if temp == self.sel_roadtype.get() {
                    return; // we didn't select a new one. No need to change anything
                }
                self.sel_roadtype.set(temp);
                self.on_rail_road_type_change(w);
            }

            WID_RV_TRAIN_ENGINEWAGON_DROPDOWN => {
                self.replace_engines.set(index != 0);
                self.force_rebuild(LEFT);
                self.reset_sel_engine.set(true);
                w.set_dirty();
            }

            WID_RV_START_REPLACE => self.replace_click_start_replace(index != 0),

            _ => {}
        }
    }

    fn on_tooltip(
        &self,
        w: WindowRef,
        _pt: Point,
        widget: WidgetID,
        close_cond: TooltipCloseCondition,
    ) -> bool {
        if widget != WID_RV_TRAIN_WAGONREMOVE_TOGGLE {
            return false;
        }

        let tip = STR_REPLACE_REMOVE_WAGON_TOOLTIP;
        let text = if GroupRef::is_valid_id(self.sel_group.get()) {
            let params = [StringParameterData::Integer(tip.base().into())];
            get_encoded_string(STR_REPLACE_REMOVE_WAGON_GROUP_HELP, &params)
        } else {
            get_encoded_string(tip, &[])
        };
        gui_show_tooltips(Some(w), &text, close_cond);
        true
    }

    fn on_resize(&self, w: WindowRef) {
        let matrices = [WID_RV_LEFT_MATRIX, WID_RV_RIGHT_MATRIX];
        for (scrollbar, matrix) in SCROLLBARS.into_iter().zip(matrices) {
            let vscroll = w.scrollbar(scrollbar);
            vscroll.set_capacity_from_widget(w, matrix, 0);
        }
    }

    /// `data` is information about the changed data. This does its work in both scopes: the lists
    /// have to be rebuilt before invalid data is sorted again.
    fn on_invalidate_data(&self, _w: WindowRef, data: i32, _gui_scope: bool) {
        if data != 0 {
            // This needs to be done in command-scope to enforce rebuilding before resorting invalid
            // data
            self.force_rebuild(LEFT);
        } else {
            self.force_rebuild(RIGHT);
        }
    }
}

/// The parts of a row are equally large.
const EQUAL_SIZE: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);

/// `WidgetDimensions::unscaled.framerect.Vertical()`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`SetMinimalTextLines` takes the uint as a uint8_t"
)]
const FRAME_HEIGHT: u8 = WidgetDimensions::UNSCALED.framerect.vertical() as u8;

/// `_nested_replace_rail_vehicle_widgets`.
#[rustfmt::skip]
const NESTED_REPLACE_RAIL_VEHICLE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_RV_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_REPLACE_VEHICLE_VEHICLES_IN_USE, STR_REPLACE_VEHICLE_VEHICLES_IN_USE_TOOLTIP), set_fill(1, 1), set_minimal_text_lines(1, FRAME_HEIGHT, FontSize::FS_NORMAL), set_resize(1, 0),
        end_container(),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_REPLACE_VEHICLE_AVAILABLE_VEHICLES, STR_REPLACE_VEHICLE_AVAILABLE_VEHICLES_TOOLTIP), set_fill(1, 1), set_minimal_text_lines(1, FRAME_HEIGHT, FontSize::FS_NORMAL), set_resize(1, 0),
        end_container(),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        ncontainer(WidgetType::NWID_VERTICAL),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_RV_RAIL_TYPE_DROPDOWN), set_minimal_size(136, 12), set_tool_tip(STR_REPLACE_RAILTYPE_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_RV_TRAIN_ENGINEWAGON_DROPDOWN), set_tool_tip(STR_REPLACE_ENGINE_WAGON_SELECT_TOOLTIP),
            end_container(),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_resize(1, 0), end_container(),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_RV_SORT_ASCENDING_DESCENDING), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER), set_fill(1, 1),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_RV_SORT_DROPDOWN), set_resize(1, 0), set_fill(1, 1), set_tool_tip(STR_TOOLTIP_SORT_CRITERIA),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_RV_SHOW_HIDDEN_ENGINES), set_string_tip(STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN, STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN_TOOLTIP),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_resize(1, 0), set_fill(1, 1), end_container(),
            end_container(),
        end_container(),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_RV_LEFT_MATRIX), set_minimal_size(216, 0), set_fill(1, 1), set_matrix_data_tip(1, 0, STR_REPLACE_LEFT_ARRAY_TOOLTIP), set_resize(1, 1), set_scrollbar(WID_RV_LEFT_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_RV_LEFT_SCROLLBAR),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_RV_RIGHT_MATRIX), set_minimal_size(216, 0), set_fill(1, 1), set_matrix_data_tip(1, 0, STR_REPLACE_RIGHT_ARRAY_TOOLTIP), set_resize(1, 1), set_scrollbar(WID_RV_RIGHT_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_RV_RIGHT_SCROLLBAR),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_RV_LEFT_DETAILS), set_minimal_size(240, 122), set_resize(1, 0), end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_RV_RIGHT_DETAILS), set_minimal_size(240, 122), set_resize(1, 0), end_container(),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_RV_TRAIN_WAGONREMOVE_TOGGLE), set_minimal_size(138, 12), set_tool_tip(STR_REPLACE_REMOVE_WAGON_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::NWID_PUSHBUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_RV_START_REPLACE), set_minimal_size(139, 12), set_string_tip(STR_REPLACE_VEHICLES_START, STR_REPLACE_START_BUTTON_TOOLTIP),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_RV_INFO_TAB), set_minimal_size(167, 12), set_tool_tip(STR_REPLACE_REPLACE_INFO_TAB_TOOLTIP), set_resize(1, 0),
        end_container(),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_RV_STOP_REPLACE), set_minimal_size(150, 12), set_string_tip(STR_REPLACE_VEHICLES_STOP, STR_REPLACE_STOP_BUTTON_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_nested_replace_road_vehicle_widgets`.
#[rustfmt::skip]
const NESTED_REPLACE_ROAD_VEHICLE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_RV_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_REPLACE_VEHICLE_VEHICLES_IN_USE, STR_REPLACE_VEHICLE_VEHICLES_IN_USE_TOOLTIP), set_fill(1, 1), set_minimal_text_lines(1, FRAME_HEIGHT, FontSize::FS_NORMAL), set_resize(1, 0),
        end_container(),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_REPLACE_VEHICLE_AVAILABLE_VEHICLES, STR_REPLACE_VEHICLE_AVAILABLE_VEHICLES_TOOLTIP), set_fill(1, 1), set_minimal_text_lines(1, FRAME_HEIGHT, FontSize::FS_NORMAL), set_resize(1, 0),
        end_container(),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_RV_ROAD_TYPE_DROPDOWN), set_minimal_size(136, 12), set_tool_tip(STR_REPLACE_ROADTYPE_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_resize(1, 0), end_container(),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_RV_SORT_ASCENDING_DESCENDING), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER), set_fill(1, 1),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_RV_SORT_DROPDOWN), set_resize(1, 0), set_fill(1, 1), set_tool_tip(STR_TOOLTIP_SORT_CRITERIA),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_RV_SHOW_HIDDEN_ENGINES), set_string_tip(STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN, STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN_TOOLTIP),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_resize(1, 0), set_fill(1, 1), end_container(),
            end_container(),
        end_container(),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_RV_LEFT_MATRIX), set_minimal_size(216, 0), set_fill(1, 1), set_matrix_data_tip(1, 0, STR_REPLACE_LEFT_ARRAY_TOOLTIP), set_resize(1, 1), set_scrollbar(WID_RV_LEFT_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_RV_LEFT_SCROLLBAR),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_RV_RIGHT_MATRIX), set_minimal_size(216, 0), set_fill(1, 1), set_matrix_data_tip(1, 0, STR_REPLACE_RIGHT_ARRAY_TOOLTIP), set_resize(1, 1), set_scrollbar(WID_RV_RIGHT_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_RV_RIGHT_SCROLLBAR),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_RV_LEFT_DETAILS), set_minimal_size(240, 122), set_resize(1, 0), end_container(),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_RV_RIGHT_DETAILS), set_minimal_size(240, 122), set_resize(1, 0), end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::NWID_PUSHBUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_RV_START_REPLACE), set_minimal_size(139, 12), set_string_tip(STR_REPLACE_VEHICLES_START, STR_REPLACE_START_BUTTON_TOOLTIP),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_RV_INFO_TAB), set_minimal_size(167, 12), set_tool_tip(STR_REPLACE_REPLACE_INFO_TAB_TOOLTIP), set_resize(1, 0),
        end_container(),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_RV_STOP_REPLACE), set_minimal_size(150, 12), set_string_tip(STR_REPLACE_VEHICLES_STOP, STR_REPLACE_STOP_BUTTON_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_nested_replace_vehicle_widgets`.
#[rustfmt::skip]
const NESTED_REPLACE_VEHICLE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_RV_CAPTION), set_minimal_size(433, 14),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_REPLACE_VEHICLE_VEHICLES_IN_USE, STR_REPLACE_VEHICLE_VEHICLES_IN_USE_TOOLTIP), set_fill(1, 1), set_minimal_text_lines(1, FRAME_HEIGHT, FontSize::FS_NORMAL), set_resize(1, 0),
        end_container(),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_REPLACE_VEHICLE_AVAILABLE_VEHICLES, STR_REPLACE_VEHICLE_AVAILABLE_VEHICLES_TOOLTIP), set_fill(1, 1), set_minimal_text_lines(1, FRAME_HEIGHT, FontSize::FS_NORMAL), set_resize(1, 0),
        end_container(),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_resize(1, 0), end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_RV_SORT_ASCENDING_DESCENDING), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_RV_SORT_DROPDOWN), set_resize(1, 0), set_fill(1, 1), set_tool_tip(STR_TOOLTIP_SORT_CRITERIA),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_RV_SHOW_HIDDEN_ENGINES), set_string_tip(STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN, STR_SHOW_HIDDEN_ENGINES_VEHICLE_TRAIN_TOOLTIP),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_resize(1, 0), set_fill(1, 1), end_container(),
            end_container(),
        end_container(),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_RV_LEFT_MATRIX), set_minimal_size(216, 0), set_fill(1, 1), set_matrix_data_tip(1, 0, STR_REPLACE_LEFT_ARRAY_TOOLTIP), set_resize(1, 1), set_scrollbar(WID_RV_LEFT_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_RV_LEFT_SCROLLBAR),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_RV_RIGHT_MATRIX), set_minimal_size(216, 0), set_fill(1, 1), set_matrix_data_tip(1, 0, STR_REPLACE_RIGHT_ARRAY_TOOLTIP), set_resize(1, 1), set_scrollbar(WID_RV_RIGHT_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_RV_RIGHT_SCROLLBAR),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_RV_LEFT_DETAILS), set_minimal_size(228, 92), set_resize(1, 0), end_container(),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_RV_RIGHT_DETAILS), set_minimal_size(228, 92), set_resize(1, 0), end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::NWID_PUSHBUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_RV_START_REPLACE), set_minimal_size(139, 12), set_string_tip(STR_REPLACE_VEHICLES_START, STR_REPLACE_START_BUTTON_TOOLTIP),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_RV_INFO_TAB), set_minimal_size(167, 12), set_tool_tip(STR_REPLACE_REPLACE_INFO_TAB_TOOLTIP), set_resize(1, 0), end_container(),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_RV_STOP_REPLACE), set_minimal_size(138, 12), set_string_tip(STR_REPLACE_VEHICLES_STOP, STR_REPLACE_STOP_BUTTON_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// The description of the window for a vehicle type.
const fn replace_desc(
    ini_key: &'static str,
    size: (i16, i16),
    parts: &'static [NWidgetPart],
) -> RustWindowDesc {
    RustWindowDesc::new(
        WindowPosition::WDP_AUTO,
        ini_key,
        size,
        WindowClass::WC_REPLACE_VEHICLE,
        WindowClass::WC_NONE,
        WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
        parts,
    )
}

/// `_replace_rail_vehicle_desc`.
pub(crate) static REPLACE_RAIL_VEHICLE_DESC: RustWindowDesc = replace_desc(
    "replace_vehicle_train",
    (500, 140),
    NESTED_REPLACE_RAIL_VEHICLE_WIDGETS,
);

/// `_replace_road_vehicle_desc`.
pub(crate) static REPLACE_ROAD_VEHICLE_DESC: RustWindowDesc = replace_desc(
    "replace_vehicle_road",
    (500, 140),
    NESTED_REPLACE_ROAD_VEHICLE_WIDGETS,
);

/// `_replace_vehicle_desc`.
pub(crate) static REPLACE_VEHICLE_DESC: RustWindowDesc = replace_desc(
    "replace_vehicle",
    (456, 118),
    NESTED_REPLACE_VEHICLE_WIDGETS,
);

/// `ShowReplaceGroupVehicleWindow`: show the autoreplace configuration window for a particular
/// group. `id_g` is the group to replace the vehicles for, and `vehicletype` the type of vehicles in
/// the group.
pub(crate) fn show_replace_group_vehicle_window(id_g: GroupID, vehicletype: VehicleType) {
    let number = WindowNumber::from(vehicletype);
    close_window_by_id(WindowClass::WC_REPLACE_VEHICLE, number, true, 0);
    let desc = match vehicletype {
        VehicleType::VEH_TRAIN => &REPLACE_RAIL_VEHICLE_DESC,
        VehicleType::VEH_ROAD => &REPLACE_ROAD_VEHICLE_DESC,
        _ => &REPLACE_VEHICLE_DESC,
    };
    ReplaceVehicleWindow::open(desc, vehicletype, id_g);
}

/// `ShowReplaceGroupVehicleWindow`, for the group window, which is C++ until #1511 PR 2b.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_replace_group_vehicle_window(
    id_g: u16,
    vehicletype: VehicleType,
) {
    show_replace_group_vehicle_window(GroupID::from_base(id_g), vehicletype);
}
