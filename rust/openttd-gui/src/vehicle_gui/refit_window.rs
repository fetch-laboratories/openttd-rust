/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The refit window (`RefitWindow` of `vehicle_gui.cpp`): what a vehicle, or a part of a train, can
//! carry, and what the change costs. It also chooses the cargo of a refit that is part of an order.
//!
//! The list of options is built in a local value and stored when it is ready, as the texts of the
//! subtypes and the prices run callbacks of `NewGRF`s. The selected option is a place in the stored
//! list: a cargo and a subtype do not name one option, since cycle 255 has the subtype of the
//! option that keeps the current one.

use super::{
    VehicleDraw, draw_vehicle_image, get_vehicle_height, get_vehicle_width, integer, line_height,
    parts_of_consist, signed, vehicle_of,
};
use crate::vehicle_gui_base::for_type;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::{CargoLabel, CargoType};
use openttd_kernels::command_type::{DoCommandFlag, DoCommandFlags};
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::gui_api::{
    CmdOrderRefit, CmdRefitVehicle, ColourShade, CommandCallback, EngineImageType, EngineMiscFlag,
    EngineRef, FrameFlag, FrameFlags, HighLightStyle, MAX_REFIT_CYCLE, NWidgetPart, PAL_NONE,
    Point, PostedCommand, Rect, RustWindowDesc, SPR_CIRCLE_FOLDED, SPR_CIRCLE_UNFOLDED,
    SPR_CURSOR_MOUSE, SZSP_HORIZONTAL, TextStyle, VehicleID, VehicleInvalidateWindowData,
    VehicleRef, VehicleType, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowCell,
    WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRecord, WindowRef, can_carry_cargo, cargo_spec_get,
    cargo_type_comparator, centre_bounds, clamp, close_window_by_id, ctrl_pressed, current_company,
    draw_frame_rect, draw_sprite, draw_string, draw_string_multi_line, get_cargo_subtype_text,
    get_cargo_type_by_label, get_colour_gradient, get_height, get_sprite_size, get_string,
    get_string_bounding_box, gfx_draw_line, gui_zoom, include, invalidate_newgrf_cache,
    iterate_sorted_cargo_specs, local_company, new_window, set_object_to_place_wnd, train,
    vehicle_set, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::newgrf_callbacks::VehicleCallbackMask;
use openttd_kernels::order_type::VehicleOrderID;
use openttd_kernels::services_assert::{native_assert, shared};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::table::strings::{
    STR_EMPTY, STR_ERROR_CAN_T_REFIT_TRAIN, STR_JUST_STRING_STRING, STR_NULL,
    STR_PURCHASE_INFO_AIRCRAFT_CAPACITY, STR_PURCHASE_INFO_CAPACITY, STR_REFIT_CAPTION,
    STR_REFIT_NEW_CAPACITY_COST_OF_AIRCRAFT_REFIT, STR_REFIT_NEW_CAPACITY_COST_OF_REFIT,
    STR_REFIT_NEW_CAPACITY_INCOME_FROM_AIRCRAFT_REFIT, STR_REFIT_NEW_CAPACITY_INCOME_FROM_REFIT,
    STR_REFIT_SELECT_VEHICLES_TOOLTIP, STR_REFIT_TITLE, STR_REFIT_TRAIN_LIST_TOOLTIP,
    STR_REFIT_TRAIN_REFIT_BUTTON, STR_REFIT_TRAIN_REFIT_TOOLTIP,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_matrix_data_tip,
    set_minimal_size, set_minimal_text_lines, set_resize, set_scrollbar, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_VR_CAPTION, WID_VR_HSCROLLBAR, WID_VR_INFO, WID_VR_MATRIX, WID_VR_REFIT, WID_VR_SCROLLBAR,
    WID_VR_SELECT_HEADER, WID_VR_SHOW_HSCROLLBAR, WID_VR_VEHICLE_PANEL_DISPLAY,
};
use openttd_kernels::zoom_func::{scale_gui_trad, scale_sprite_trad};
use std::cell::Cell;

/// `RefitOption`: option to refit a vehicle chain.
#[derive(Clone, Copy)]
struct RefitOption {
    /// Cargo to refit to
    cargo: CargoType,
    /// Subcargo to use
    subtype: u8,
    /// GRF-local String to display for the cargo
    string: StringID,
}

impl PartialEq for RefitOption {
    /// Two options are equal whatever their subtypes are.
    fn eq(&self, other: &Self) -> bool {
        other.cargo == self.cargo && other.string == self.string
    }
}

/// `RefitOptions`: available refit options (subtype and string) associated with each cargo type, in
/// the order of `CargoTypeComparator`.
type RefitOptions = Vec<(CargoType, Vec<RefitOption>)>;

/// The place of an option: that of its cargo, and that among the options of the cargo.
type OptionPlace = (usize, usize);

/// The options of a cargo, which are empty when it was not in the list before.
fn options_of(refit_list: &mut RefitOptions, cargo_type: CargoType) -> &mut Vec<RefitOption> {
    let place = refit_list.binary_search_by(|&(cargo, _)| cargo_type_comparator(cargo, cargo_type));
    let place = place.unwrap_or_else(|place| {
        refit_list.insert(place, (cargo_type, Vec::new()));
        place
    });
    &mut refit_list[place].1
}

/// Give a part a cargo and one subtype after the other, and pass the text of each on until `visit`
/// returns false.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`BuildRefitList` stores the cycle, which is below `MAX_REFIT_CYCLE`, in a byte"
)]
fn visit_subtypes(
    v: VehicleRef,
    cargo_type: CargoType,
    mut visit: impl FnMut(u8, StringID) -> bool,
) {
    // Make a note of the original cargo type. It has to be
    // changed to test the cargo & subtype...
    let temp_cargo = v.cargo_type();
    let temp_subtype = v.cargo_subtype();

    v.set_cargo_type(cargo_type);

    for refit_cyc in 0..MAX_REFIT_CYCLE {
        v.set_cargo_subtype(refit_cyc as u8);

        // Make sure we don't pick up anything cached.
        invalidate_newgrf_cache(v.first());
        invalidate_newgrf_cache(v);

        if !visit(refit_cyc as u8, get_cargo_subtype_text(v)) {
            break;
        }
    }

    // Reset the vehicle's cargo type
    v.set_cargo_type(temp_cargo);
    v.set_cargo_subtype(temp_subtype);

    // And make sure we haven't tainted the cache
    invalidate_newgrf_cache(v.first());
    invalidate_newgrf_cache(v);
}

/// Append the subtypes of the first vehicle with a cargo to its options.
fn append_subtypes(list: &mut Vec<RefitOption>, v: VehicleRef, cargo: CargoType) {
    visit_subtypes(v, cargo, |subtype, string| {
        // Append new subtype (don't add duplicates though)
        if string == STR_EMPTY {
            return false;
        }

        let option = RefitOption {
            cargo,
            subtype,
            string,
        };
        include(list, &option);
        true
    });
}

/// Intersect the subtypes of earlier vehicles with the subtypes of this vehicle.
fn intersect_subtypes(list: &mut Vec<RefitOption>, v: VehicleRef, cargo: CargoType) {
    visit_subtypes(v, cargo, |refit_cyc, string| {
        if string == STR_EMPTY {
            // No more subtypes for this vehicle, delete all subtypes >= refit_cyc
            // UINT8_MAX item is in front, other subtypes are sorted. So just truncate the list in the
            // right spot
            let end = (1..list.len()).find(|&i| list[i].subtype >= refit_cyc);
            list.truncate(end.unwrap_or(list.len()));
            return false;
        }

        // Check whether the subtype matches with the subtype of earlier vehicles.
        let pos = (1..list.len()).find(|&pos| list[pos].subtype == refit_cyc);
        if let Some(pos) = pos
            && list[pos].string != string
        {
            // String mismatch, remove item keeping the order
            list.remove(pos);
        }
        true
    });
}

/// `RefitWindow`: refit cargo window.
struct RefitWindow {
    /// Selected refit option.
    selected_refit: Cell<Option<OptionPlace>>,
    /// List of refit subtypes available for each sorted cargo.
    refit_list: WindowCell<RefitOptions>,
    /// If not `INVALID_VEH_ORDER_ID`, selection is part of a refit order (rather than execute
    /// directly).
    order: VehicleOrderID,
    /// Width required for correctly displaying all cargoes in the information panel.
    information_width: Cell<u32>,
    /// Width of the vehicle being drawn.
    vehicle_width: Cell<i32>,
    /// Left position of the vehicle sprite.
    sprite_left: Cell<i32>,
    /// Right position of the vehicle sprite.
    sprite_right: Cell<i32>,
    /// Margin to use while selecting vehicles when the vehicle image is centered.
    vehicle_margin: Cell<i32>,
    /// Position of the first click while dragging.
    click_x: Cell<i32>,
    /// First vehicle in the current selection.
    selected_vehicle: Cell<VehicleID>,
    /// Number of selected vehicles.
    num_vehicles: Cell<u8>,
    /// Select cargo for auto-refitting.
    auto_refit: bool,
    /// Whether there is a horizontal scrollbar, which is only used for long vehicles.
    has_hscrollbar: bool,
}

impl RefitWindow {
    /// The constructor.
    fn open(v: VehicleRef, order: VehicleOrderID, auto_refit: bool) -> WindowRef {
        new_window(
            &VEHICLE_REFIT_DESC,
            |_| Self {
                selected_refit: Cell::new(None),
                refit_list: WindowCell::new(Vec::new()),
                order,
                information_width: Cell::new(0),
                vehicle_width: Cell::new(0),
                sprite_left: Cell::new(0),
                sprite_right: Cell::new(0),
                vehicle_margin: Cell::new(0),
                click_x: Cell::new(0),
                selected_vehicle: Cell::new(VehicleID::from_base(0)),
                num_vehicles: Cell::new(0),
                auto_refit,
                has_hscrollbar: v.is_ground_vehicle(),
            },
            |this, w| {
                w.create_nested_tree();

                let vtype = v.r#type();
                let list_tooltip = for_type(STR_REFIT_TRAIN_LIST_TOOLTIP, vtype);
                w.core_widget(WID_VR_SELECT_HEADER)
                    .set_tool_tip(list_tooltip);
                w.core_widget(WID_VR_MATRIX).set_tool_tip(list_tooltip);
                let refit = w.core_widget(WID_VR_REFIT);
                refit.set_string(for_type(STR_REFIT_TRAIN_REFIT_BUTTON, vtype));
                refit.set_tool_tip(for_type(STR_REFIT_TRAIN_REFIT_TOOLTIP, vtype));
                let plane = if this.has_hscrollbar {
                    0
                } else {
                    SZSP_HORIZONTAL
                };
                w.set_displayed_plane(WID_VR_SHOW_HSCROLLBAR, plane);
                w.core_widget(WID_VR_VEHICLE_PANEL_DISPLAY).set_tool_tip(
                    if vtype == VehicleType::VEH_TRAIN {
                        STR_REFIT_SELECT_VEHICLES_TOOLTIP
                    } else {
                        STR_NULL
                    },
                );

                w.finish_init_nested(v.index().into());
                w.set_owner(v.owner());

                this.disable_refit_without_selection(w);
            },
        )
    }

    /// `SetWidgetDisabledState(WID_VR_REFIT, this->selected_refit == nullptr)`.
    fn disable_refit_without_selection(&self, w: WindowRef) {
        w.set_widget_disabled_state(WID_VR_REFIT, self.selected_refit.get().is_none());
    }

    /// `*this->selected_refit`.
    fn selected_option(&self) -> Option<RefitOption> {
        let (cargo, option) = self.selected_refit.get()?;
        Some(self.refit_list.with(|refits| refits[cargo].1[option]))
    }

    /// The position of the horizontal scrollbar, or 0 without one.
    fn hscroll_pos(&self, w: WindowRef) -> i32 {
        if self.has_hscrollbar {
            w.scrollbar(WID_VR_HSCROLLBAR).pos()
        } else {
            0
        }
    }

    /// `GetVehicleSet` of the selection.
    fn selected_vehicles(&self) -> Vec<VehicleID> {
        let mut vehicles = Vec::new();
        let first = VehicleRef::get(self.selected_vehicle.get());
        vehicle_set(first, self.num_vehicles.get(), |v| {
            include(&mut vehicles, &v);
        });
        vehicles
    }

    /// The first half of `BuildRefitList`: collects all (cargo, subcargo) refit options of a vehicle
    /// chain.
    fn collect_refit_options(&self, w: WindowRef) -> RefitOptions {
        let front = vehicle_of(w);

        // Check only the selected vehicles.
        let vehicles_to_refit = self.selected_vehicles();

        let mut refit_list = RefitOptions::new();
        let mut part = Some(front);
        while let Some(v) = part {
            if v.r#type() != VehicleType::VEH_TRAIN || vehicles_to_refit.contains(&v.index()) {
                self.collect_part_options(v, &mut refit_list);
            }
            // The callbacks for the part come before the look at the next one.
            part = v.is_ground_vehicle().then(|| v.next()).flatten();
        }
        refit_list
    }

    /// The body of the loop of `BuildRefitList`: the options of one part.
    fn collect_part_options(&self, v: VehicleRef, refit_list: &mut RefitOptions) {
        let e = EngineRef::get(v.engine_type());
        let info = e.info();
        let cmask = info.refit_mask();
        let callback_mask = info.callback_mask();

        // Skip this engine if it does not carry anything
        if !can_carry_cargo(e) {
            return;
        }
        // Skip this engine if we build the list for auto-refitting and engine doesn't allow it.
        if self.auto_refit && !info.misc_flags().test(EngineMiscFlag::AutoRefit) {
            return;
        }

        // Loop through all cargoes in the refit mask
        for cs in iterate_sorted_cargo_specs() {
            let cargo_type = cs.index();
            // Skip cargo type if it's not listed
            if !cmask.has_bit(cargo_type) {
                continue;
            }

            let list = options_of(refit_list, cargo_type);
            let first_vehicle = list.is_empty();
            if first_vehicle {
                // Keeping the current subtype is always an option. It also serves as the option in
                // case of no subtypes
                list.push(RefitOption {
                    cargo: cargo_type,
                    subtype: u8::MAX,
                    string: STR_EMPTY,
                });
            }

            // Check the vehicle's callback mask for cargo suffixes.
            // This is not supported for ordered refits, since subtypes only have a meaning
            // for a specific vehicle at a specific point in time, which conflicts with shared
            // orders, autoreplace, autorenew, clone, order restoration, ...
            if self.order != VehicleOrderID::INVALID_VEH_ORDER_ID
                || !callback_mask.test(VehicleCallbackMask::CargoSuffix)
            {
                continue;
            }
            if first_vehicle {
                append_subtypes(list, v, cargo_type);
            } else {
                intersect_subtypes(list, v, cargo_type);
            }
        }
    }

    /// `BuildRefitList`: collects all (cargo, subcargo) refit options of a vehicle chain, and selects
    /// the option again that was selected before.
    fn build_refit_list(&self, w: WindowRef) {
        // Store the currently selected RefitOption.
        let current_refit_option = self.selected_option();
        self.selected_refit.set(None);
        self.refit_list.with_mut(Vec::clear);

        let refit_list = self.collect_refit_options(w);

        // Restore the previously selected RefitOption.
        if let Some(current) = current_refit_option {
            let place = refit_list
                .iter()
                .enumerate()
                .find_map(|(cargo, (_, list))| {
                    let option = list.iter().position(|refit| {
                        refit.cargo == current.cargo && refit.subtype == current.subtype
                    })?;
                    Some((cargo, option))
                });
            self.selected_refit.set(place);
        }
        self.refit_list.with_mut(|list| *list = refit_list);

        self.disable_refit_without_selection(w);
    }

    /// The width of the longest text about a capacity. Each is asked with no cell lent, as the
    /// command runs callbacks.
    fn capacity_width(&self) -> u32 {
        let mut max_width = 0;
        let mut place = (0, 0);
        while let Some(options) = self.refit_list.with(|refits| {
            refits
                .get(place.0)
                .map(|(_, list)| list.get(place.1).copied())
        }) {
            let Some(refit) = options else {
                place = (place.0 + 1, 0);
                continue;
            };
            place.1 += 1;
            if let Some(string) = self.get_capacity_string(refit) {
                let dim = get_string_bounding_box(&string, FontSize::FS_NORMAL);
                max_width = dim.width.max(max_width);
            }
        }
        max_width
    }

    /// `RefreshScrollbar`: refresh scrollbar after selection changed.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "the original's static_cast<int> of the row"
    )]
    fn refresh_scrollbar(&self, w: WindowRef) {
        let selected = self.selected_refit.get();
        let (rows, scroll_row) = self.refit_list.with(|refits| {
            let mut scroll_row = 0;
            let mut rows = 0;
            for (cargo, (_, list)) in refits.iter().enumerate() {
                match selected {
                    Some((selected_cargo, option)) if selected_cargo == cargo => {
                        // selected_refit holds the place of the option in the list so no need to search for it.
                        scroll_row = rows + option;
                        rows += list.len();
                    }
                    // Unselected cargo type is collapsed into one row.
                    _ => rows += 1,
                }
            }
            (rows, scroll_row)
        });

        let vscroll = w.scrollbar(WID_VR_SCROLLBAR);
        vscroll.set_count(rows);
        vscroll.scroll_towards(scroll_row as i32);
    }

    /// `SetSelection`: select the row that was clicked.
    fn set_selection(&self, click_row: u32) {
        let selected = self.selected_refit.get();
        let found = self.refit_list.with(|refits| {
            let mut row = 0;
            for (cargo, (_, list)) in refits.iter().enumerate() {
                for option in 0..list.len() {
                    if row == click_row {
                        return Some((cargo, option));
                    }
                    row += 1;
                    // If this cargo type is not already selected then its subtypes are not visible, so
                    // skip the rest.
                    if selected.is_none_or(|(selected_cargo, _)| selected_cargo != cargo) {
                        break;
                    }
                }
            }

            // No selection made
            None
        });
        self.selected_refit.set(found);
    }

    /// `GetCapacityString`: the text about the capacity and the cost of an option, or `None` if the
    /// vehicle cannot be refitted to it.
    fn get_capacity_string(&self, option: RefitOption) -> Option<Vec<u8>> {
        native_assert!(current_company() == local_company(shared()));
        let query = CmdRefitVehicle {
            veh_id: self.selected_vehicle.get(),
            new_cargo_type: option.cargo,
            new_subtype: option.subtype,
            auto_refit: self.auto_refit,
            only_this: false,
            num_vehicles: self.num_vehicles.get(),
        };
        let flags = DoCommandFlags::from_element(DoCommandFlag::QueryCost);
        let (money, refit_capacity, mail_capacity) =
            query.run(flags, |cost, (refit_capacity, mail_capacity, _)| {
                cost.succeeded()
                    .then(|| (cost.get_cost(), refit_capacity, mail_capacity))
            })?;

        let cargo = integer(option.cargo.base());
        let capacity = integer(refit_capacity);
        // No predictable cost
        let ordered = self.order != VehicleOrderID::INVALID_VEH_ORDER_ID;
        Some(if mail_capacity > 0 {
            let mail = integer(get_cargo_type_by_label(CargoLabel::CT_MAIL).base());
            let mail_capacity = integer(mail_capacity);
            if ordered {
                let params = [cargo, capacity, mail, mail_capacity];
                get_string(STR_PURCHASE_INFO_AIRCRAFT_CAPACITY, params)
            } else if money <= 0 {
                let income = signed(money.saturating_neg());
                let params = [cargo, capacity, mail, mail_capacity, income];
                get_string(STR_REFIT_NEW_CAPACITY_INCOME_FROM_AIRCRAFT_REFIT, params)
            } else {
                let params = [cargo, capacity, mail, mail_capacity, signed(money)];
                get_string(STR_REFIT_NEW_CAPACITY_COST_OF_AIRCRAFT_REFIT, params)
            }
        } else if ordered {
            let params = [cargo, capacity, integer(STR_EMPTY.base())];
            get_string(STR_PURCHASE_INFO_CAPACITY, params)
        } else if money <= 0 {
            let params = [cargo, capacity, signed(money.saturating_neg())];
            get_string(STR_REFIT_NEW_CAPACITY_INCOME_FROM_REFIT, params)
        } else {
            let params = [cargo, capacity, signed(money)];
            get_string(STR_REFIT_NEW_CAPACITY_COST_OF_REFIT, params)
        })
    }

    /// `DrawVehicleRefitWindow`: draw the list of available refit options for a consist and highlight
    /// the selected refit option (if any). `r` is the rectangle of the matrix widget.
    fn draw_vehicle_refit_window(&self, w: WindowRef, r: Rect) {
        let sel = self.selected_option();
        let vscroll = w.scrollbar(WID_VR_SCROLLBAR);
        let (pos, rows) = (vscroll.pos(), vscroll.cap());
        let delta = w.resize().step_height.cast_signed();

        let matrix = widget_dimensions().matrix;
        let ir = r.shrink(matrix);
        let mut current = 0;

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let (folded, _) = get_sprite_size(SPR_CIRCLE_FOLDED, gui_zoom());
        let (unfolded, _) = get_sprite_size(SPR_CIRCLE_UNFOLDED, gui_zoom());
        let iconwidth = folded.width.max(unfolded.width).cast_signed();
        let iconheight = folded.height.cast_signed();
        let linecolour = get_colour_gradient(Colours::COLOUR_ORANGE, ColourShade::SHADE_NORMAL);
        let text_height = get_height(FontSize::FS_NORMAL);

        let (iconleft, iconcenter, iconinner) = if rtl {
            let left = ir.right - iconwidth;
            (left, ir.right - iconwidth / 2, left)
        } else {
            (ir.left, ir.left + iconwidth / 2, ir.left + iconwidth)
        };

        let mut tr = ir.indent(iconwidth + widget_dimensions().hsep_wide, rtl);
        let line = |x, y, x2, y2| gfx_draw_line(x, y, x2, y2, linecolour, 1, 0);

        // Draw the list of subtypes for each cargo, and find the selected refit option (by its
        // position).
        self.refit_list.with(|refits| {
            for (_, list) in refits {
                let has_subtypes = list.len() > 1;
                for (option, refit) in list.iter().enumerate() {
                    if current >= pos + rows {
                        break;
                    }

                    // Hide subtypes if selected cargo type does not match
                    let is_open = sel.is_some_and(|sel| sel.cargo == refit.cargo);
                    let is_subtype = refit.subtype != u8::MAX;
                    if !is_open && is_subtype {
                        continue;
                    }

                    // Refit options with a position smaller than pos don't have to be drawn.
                    if current < pos {
                        current += 1;
                        continue;
                    }

                    if has_subtypes {
                        if is_subtype {
                            // Draw tree lines
                            let top = tr.top - i32::from(matrix.top);
                            let ycenter = tr.top + text_height / 2;
                            let is_last = option == list.len() - 1;
                            let bottom = if is_last { ycenter } else { top + delta - 1 };
                            line(iconcenter, top, iconcenter, bottom);
                            line(iconcenter, ycenter, iconinner, ycenter);
                        } else {
                            // Draw expand/collapse icon
                            let icon = if is_open {
                                SPR_CIRCLE_UNFOLDED
                            } else {
                                SPR_CIRCLE_FOLDED
                            };
                            let y = tr.top + (text_height - iconheight) / 2;
                            draw_sprite(icon, PAL_NONE, iconleft, y, None, gui_zoom());
                        }
                    }

                    let is_selected = sel.is_some_and(|sel| {
                        sel.cargo == refit.cargo && sel.subtype == refit.subtype
                    });
                    let colour = if is_selected {
                        TextColour::TC_WHITE
                    } else {
                        TextColour::TC_BLACK
                    };
                    // Get the cargo name.
                    let params = [
                        integer(cargo_spec_get(refit.cargo).name().base()),
                        integer(refit.string.base()),
                    ];
                    let text = get_string(STR_JUST_STRING_STRING, params);
                    let style = TextStyle {
                        colour,
                        ..TextStyle::DEFAULT
                    };
                    draw_string(tr.left, tr.right, tr.top, &text, style);

                    tr.top += delta;
                    current += 1;
                }
            }
        });
    }

    /// `WID_VR_VEHICLE_PANEL_DISPLAY`: the picture of the vehicle, with frames around its selected
    /// parts.
    fn draw_vehicle_panel(&self, w: WindowRef, r: Rect) {
        let v = vehicle_of(w);
        let skip = self.hscroll_pos(w);
        let picture = VehicleDraw {
            v,
            r: Rect {
                left: self.sprite_left.get(),
                right: self.sprite_right.get(),
                ..r
            },
            selection: VehicleID::Invalid,
            image_type: EngineImageType::EIT_IN_DETAILS,
            skip,
        };
        draw_vehicle_image(&picture, VehicleID::Invalid);

        // Highlight selected vehicles.
        if self.order != VehicleOrderID::INVALID_VEH_ORDER_ID
            || v.r#type() != VehicleType::VEH_TRAIN
        {
            return;
        }
        let vehicles_to_refit = self.selected_vehicles();

        let mut x = 0;
        let mut start = None;
        let mut width = 0;

        // Determine top & bottom position of the highlight.
        let height = scale_sprite_trad(12);
        let highlight_top = centre_bounds(r.top, r.bottom, height);
        let highlight_bottom = highlight_top + height - 1;

        for u in parts_of_consist(v) {
            // Start checking.
            let contained = vehicles_to_refit.contains(&u.index());
            let is_last = u.next().is_none();
            if contained && start.is_none() {
                start = Some(x - skip + r.left + self.vehicle_margin.get());
                width = 0;
            }

            // Draw a selection.
            if (!contained || is_last)
                && let Some(left) = start.take()
            {
                if is_last && contained {
                    let current_width = train::get_display_image_width(u, None);
                    width += current_width;
                    x += current_width;
                }

                let mut right = clamp(left + width, 0, r.right);
                let mut left = left.max(0);

                if current_text_dir() == TextDirection::TD_RTL {
                    right = r.width() - left;
                    left = right - width;
                }

                if left != right {
                    let hr = Rect {
                        left,
                        top: highlight_top,
                        right,
                        bottom: highlight_bottom,
                    };
                    draw_frame_rect(
                        hr.expand(widget_dimensions().bevel),
                        Colours::COLOUR_WHITE,
                        FrameFlags::from_element(FrameFlag::BorderOnly),
                    );
                }
            }

            let current_width = train::get_display_image_width(u, None);
            width += current_width;
            x += current_width;
        }
    }

    /// `GetClickPosition`: the place in the picture of a position in its widget.
    fn get_click_position(&self, w: WindowRef, mut click_x: i32) -> i32 {
        if current_text_dir() == TextDirection::TD_RTL {
            let matrix_widget = w.core_widget(WID_VR_VEHICLE_PANEL_DISPLAY);
            click_x = matrix_widget.current_x().cast_signed() - click_x;
        }
        click_x - self.vehicle_margin.get() + self.hscroll_pos(w)
    }

    /// `SetSelectedVehicles`: select the parts between the first click and a position.
    fn set_selected_vehicles(&self, w: WindowRef, drag_x: i32) {
        let drag_x = self.get_click_position(w, drag_x);

        let mut left_x = self.click_x.get().min(drag_x);
        let mut right_x = self.click_x.get().max(drag_x);
        self.num_vehicles.set(0);

        let v = vehicle_of(w);
        // Find the vehicle part that was clicked.
        if v.r#type() == VehicleType::VEH_TRAIN {
            // Don't select anything if we are not clicking in the vehicle.
            if left_x >= 0 {
                let mut start_counting = false;
                for u in parts_of_consist(v) {
                    let current_width = train::get_display_image_width(u, None);
                    left_x -= current_width;
                    right_x -= current_width;

                    if left_x < 0 && !start_counting {
                        self.selected_vehicle.set(u.index());
                        start_counting = true;

                        // Count the first vehicle, even if articulated part
                        self.count_vehicle();
                    } else if start_counting && !u.is_articulated_part() {
                        // Do not count articulated parts
                        self.count_vehicle();
                    }

                    if right_x < 0 {
                        break;
                    }
                }
            }

            // If the selection is not correct, clear it.
            if self.num_vehicles.get() != 0 {
                if ctrl_pressed() {
                    self.num_vehicles.set(u8::MAX);
                }
                return;
            }
        }

        // Clear the selection.
        self.select_all(v);
    }

    /// `this->num_vehicles++`, which wraps.
    fn count_vehicle(&self) {
        self.num_vehicles
            .set(self.num_vehicles.get().wrapping_add(1));
    }

    /// Select the whole vehicle.
    fn select_all(&self, v: VehicleRef) {
        self.selected_vehicle.set(v.index());
        self.num_vehicles.set(u8::MAX);
    }

    /// The position of the mouse in the widget with the picture.
    fn position_in_panel(w: WindowRef, pt: Point) -> i32 {
        pt.x - w.core_widget(WID_VR_VEHICLE_PANEL_DISPLAY).pos_x()
    }

    /// `WID_VR_REFIT`: refit the selection, or change the order.
    fn refit(&self, w: WindowRef) {
        let Some(RefitOption { cargo, subtype, .. }) = self.selected_option() else {
            return;
        };
        let v = vehicle_of(w);

        if self.order == VehicleOrderID::INVALID_VEH_ORDER_ID {
            let veh_id = self.selected_vehicle.get();
            let num_vehicles = self.num_vehicles.get();
            let delete_window = veh_id == v.index() && num_vehicles == u8::MAX;
            let command = CmdRefitVehicle {
                veh_id,
                new_cargo_type: cargo,
                new_subtype: subtype,
                auto_refit: false,
                only_this: false,
                num_vehicles,
            };
            let message = for_type(STR_ERROR_CAN_T_REFIT_TRAIN, v.r#type());
            if command.post_at(v.tile(), message, CommandCallback::NONE) && delete_window {
                w.close(0);
            }
        } else {
            let command = CmdOrderRefit {
                veh: v.index(),
                order_number: self.order,
                cargo,
            };
            if command.post_at(v.tile(), STR_NULL, CommandCallback::NONE) {
                w.close(0);
            }
        }
    }
}

/// The vehicle selection has changed; rebuild the entire list.
const SELECTION_CHANGED: i32 = 2;
/// A new cargo has been selected.
const CARGO_SELECTED: i32 = 1;

impl WindowHandler for RefitWindow {
    fn on_init(&self, w: WindowRef) {
        // (Re)build the refit list
        let changed = VehicleInvalidateWindowData::VIWD_CONSIST_CHANGED;
        self.on_invalidate_data(w, changed.to_underlying(), true);
    }

    fn on_paint(&self, w: WindowRef) {
        // Determine amount of items for scroller.
        let vehicle_width = self.vehicle_width.get();
        if self.has_hscrollbar {
            let count = usize::try_from(vehicle_width).expect("widths of pictures add up");
            w.scrollbar(WID_VR_HSCROLLBAR).set_count(count);
        }

        // Calculate sprite position.
        let vehicle_panel_display = w.core_widget(WID_VR_VEHICLE_PANEL_DISPLAY);
        let (left, width) = (
            vehicle_panel_display.pos_x(),
            vehicle_panel_display.current_x().cast_signed(),
        );
        let sprite_width = ((width - vehicle_width) / 2).max(0);
        self.sprite_left.set(left);
        self.sprite_right.set(left + width - 1);
        if current_text_dir() == TextDirection::TD_RTL {
            let sprite_right = self.sprite_right.get() - sprite_width;
            self.sprite_right.set(sprite_right);
            self.vehicle_margin.set(width - sprite_right);
        } else {
            let sprite_left = left + sprite_width;
            self.sprite_left.set(sprite_left);
            self.vehicle_margin.set(sprite_left);
        }

        w.draw_widgets();
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_VR_MATRIX => {
                size.resize.height = line_height() + size.padding.height;
                size.fill.height = size.resize.height;
                size.size.height = size.resize.height * 8;
            }

            WID_VR_VEHICLE_PANEL_DISPLAY => {
                let height = get_vehicle_height(vehicle_of(w).r#type());
                size.size.height = scale_gui_trad(height).cast_unsigned();
            }

            WID_VR_INFO => size.size.width = self.information_width.get() + size.padding.height,

            _ => {}
        }
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_VR_CAPTION {
            let index = integer(vehicle_of(w).index().base());
            return get_string(STR_REFIT_CAPTION, [index]);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_VR_VEHICLE_PANEL_DISPLAY => self.draw_vehicle_panel(w, r),

            WID_VR_MATRIX => self.draw_vehicle_refit_window(w, r),

            WID_VR_INFO => {
                if let Some(refit) = self.selected_option()
                    && let Some(string) = self.get_capacity_string(refit)
                {
                    let r = r.shrink(widget_dimensions().framerect);
                    draw_string_multi_line(r, &string, TextStyle::DEFAULT);
                }
            }

            _ => {}
        }
    }

    /// Some data on this window has become invalid.
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        // Autoreplace replaced the vehicle; selected_vehicle became invalid.
        // Or the consist has changed; rebuild the entire list.
        let consist_changed = [
            VehicleInvalidateWindowData::VIWD_AUTOREPLACE,
            VehicleInvalidateWindowData::VIWD_CONSIST_CHANGED,
        ]
        .iter()
        .any(|change| change.to_underlying() == data);
        if consist_changed {
            // Clear the selection.
            self.select_all(vehicle_of(w));
        } else if data != SELECTION_CHANGED && data != CARGO_SELECTED {
            return;
        }
        if !gui_scope {
            return;
        }

        if data != CARGO_SELECTED {
            self.build_refit_list(w);

            // The vehicle width has changed too.
            let width = get_vehicle_width(vehicle_of(w), EngineImageType::EIT_IN_DETAILS);
            self.vehicle_width.set(width);

            // Check the width of all cargo information strings.
            let max_width = self.capacity_width();
            if self.information_width.get() < max_width {
                self.information_width.set(max_width);
                w.re_init(0, 0, false);
            }
        }

        self.refresh_scrollbar(w);
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        match widget {
            // Vehicle image.
            WID_VR_VEHICLE_PANEL_DISPLAY => {
                if self.order != VehicleOrderID::INVALID_VEH_ORDER_ID {
                    return;
                }
                let x = Self::position_in_panel(w, pt);
                self.click_x.set(self.get_click_position(w, x));
                self.set_selected_vehicles(w, x);
                w.set_widget_dirty(WID_VR_VEHICLE_PANEL_DISPLAY);
                if ctrl_pressed() {
                    // The vehicle selection has changed.
                    w.invalidate_data(SELECTION_CHANGED, true);
                } else {
                    set_object_to_place_wnd(SPR_CURSOR_MOUSE, PAL_NONE, HighLightStyle::HT_DRAG, w);
                }
            }

            // listbox
            WID_VR_MATRIX => {
                let vscroll = w.scrollbar(WID_VR_SCROLLBAR);
                let row = vscroll.get_scrolled_row_from_widget(pt.y, w, WID_VR_MATRIX, 0, -1);
                self.set_selection(row.cast_unsigned());
                self.disable_refit_without_selection(w);
                w.invalidate_data(CARGO_SELECTED, true);

                if click_count != 1 {
                    self.refit(w);
                }
            }

            // refit button
            WID_VR_REFIT => self.refit(w),

            _ => {}
        }
    }

    fn on_mouse_drag(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        // Vehicle image.
        if widget == WID_VR_VEHICLE_PANEL_DISPLAY
            && self.order == VehicleOrderID::INVALID_VEH_ORDER_ID
        {
            self.set_selected_vehicles(w, Self::position_in_panel(w, pt));
            w.set_widget_dirty(WID_VR_VEHICLE_PANEL_DISPLAY);
        }
    }

    fn on_drag_drop(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        // Vehicle image.
        if widget == WID_VR_VEHICLE_PANEL_DISPLAY
            && self.order == VehicleOrderID::INVALID_VEH_ORDER_ID
        {
            self.set_selected_vehicles(w, Self::position_in_panel(w, pt));
            w.invalidate_data(SELECTION_CHANGED, true);
        }
    }

    fn on_resize(&self, w: WindowRef) {
        let width = get_vehicle_width(vehicle_of(w), EngineImageType::EIT_IN_DETAILS);
        self.vehicle_width.set(width);
        w.scrollbar(WID_VR_SCROLLBAR)
            .set_capacity_from_widget(w, WID_VR_MATRIX, 0);
        if self.has_hscrollbar {
            w.scrollbar(WID_VR_HSCROLLBAR).set_capacity_from_widget(
                w,
                WID_VR_VEHICLE_PANEL_DISPLAY,
                0,
            );
        }
    }
}

/// `WidgetDimensions::unscaled.framerect.Vertical()`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's conversion of the constant to the uint8_t of SetMinimalTextLines"
)]
const FRAME_HEIGHT: u8 = WidgetDimensions::UNSCALED.framerect.vertical() as u8;

/// `_nested_vehicle_refit_widgets`.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_VEHICLE_REFIT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_VR_CAPTION),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
    end_container(),
    // Vehicle display + scrollbar.
    ncontainer(WidgetType::NWID_VERTICAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_VR_VEHICLE_PANEL_DISPLAY), set_minimal_size(228, 14), set_resize(1, 0), set_scrollbar(WID_VR_HSCROLLBAR), end_container(),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_VR_SHOW_HSCROLLBAR),
            nwidget_id(WidgetType::NWID_HSCROLLBAR, Colours::COLOUR_GREY, WID_VR_HSCROLLBAR),
        end_container(),
    end_container(),
    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_VR_SELECT_HEADER), set_string_tip(STR_REFIT_TITLE, STR_NULL), set_resize(1, 0),
    // Matrix + scrollbar.
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_VR_MATRIX), set_minimal_size(228, 112), set_resize(1, 14), set_fill(1, 1), set_matrix_data_tip(1, 0, STR_NULL), set_scrollbar(WID_VR_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_VR_SCROLLBAR),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_VR_INFO), set_minimal_text_lines(2, FRAME_HEIGHT, FontSize::FS_NORMAL), set_resize(1, 0), end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VR_REFIT), set_fill(1, 0), set_resize(1, 0),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_vehicle_refit_desc`.
pub(crate) static VEHICLE_REFIT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_vehicle_refit",
    (240, 174),
    WindowClass::WC_VEHICLE_REFIT,
    WindowClass::WC_VEHICLE_VIEW,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_VEHICLE_REFIT_WIDGETS,
);

/// `ShowVehicleRefitWindow`: show the refit window for a vehicle. `order` is the order of the
/// vehicle to assign refit to, or `INVALID_VEH_ORDER_ID` to refit the vehicle now, `parent` the
/// parent window of the refit window, and `auto_refit` whether to choose cargo for auto-refitting.
pub(crate) fn show_vehicle_refit_window(
    v: VehicleRef,
    order: VehicleOrderID,
    parent: Option<WindowRef>,
    auto_refit: bool,
) {
    close_window_by_id(
        WindowClass::WC_VEHICLE_REFIT,
        WindowNumber::from(v.index()),
        true,
        0,
    );
    let w = RefitWindow::open(v, order, auto_refit);
    w.set_parent(parent);
}

/// `ShowVehicleRefitWindow`, for the orders window. It goes with #1512.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_vehicle_refit_window(
    v: VehicleRef,
    order: u8,
    parent: *mut WindowRecord,
    auto_refit: bool,
) {
    let parent = WindowRef::from_ptr(parent);
    show_vehicle_refit_window(v, VehicleOrderID::from_base(order), parent, auto_refit);
}
