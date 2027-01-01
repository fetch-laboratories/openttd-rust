/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `NewGRFInspectWindow` and `ShowNewGRFInspectWindow` (`newgrf_debug_gui.cpp`).
//!
//! Contract: every window callback runs under the game-state mutex; all GUI callbacks and the
//! `gui_scope` portion of `on_invalidate_data` run on the main thread (the window core can deliver
//! non-`gui_scope` invalidation on the command thread, which returns before touching GUI state).
//! `VAR60PARAMS` is accessed via element-sized raw loads and stores that keep no reference across
//! calls.

use super::data::{
    CallbackMaskBit, NIFeatureData, NIProperty, NIPropertySource, NIType, feature_data,
};
use crate::depot_gui::get_vehicle_image_cell_size;
use crate::misc_gui::show_query_string;
use crate::vehicle_gui::{VehicleDraw, draw_vehicle_image};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::{CargoType, is_valid_cargo_type};
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::gui_api::{
    ArrowWidgetValues, BadgeRef, EngineImageType, FrameFlag, FrameFlags, GameState, InspectFeature,
    NWidgetPart, Point, QueryStringFlags, Rect, RustWindowDesc, TextStyle, VehicleID, VehicleRef,
    VehicleType, WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, bring_window_to_front_by_id, cargo_spec_get,
    centre_bounds, draw_frame_rect, draw_string, get_feature_index, get_feature_num, get_height,
    get_inspect_window_number, get_string, inspect_badges, inspect_callback_mask, inspect_feature,
    inspect_grfid, inspect_industry_cargoes, inspect_name, inspect_parent, inspect_psa,
    inspect_psa_with_parameter, inspect_resolve, is_inside_bs, is_newgrf_inspectable, new_window,
    parse_integer_clamped, road, train, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::services_assert::{native_assert, not_reached};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_JUST_INT, STR_NEWGRF_INSPECT_CAPTION, STR_NEWGRF_INSPECT_PARENT_BUTTON,
    STR_NEWGRF_INSPECT_PARENT_TOOLTIP, STR_NEWGRF_INSPECT_QUERY_CAPTION, STR_NULL,
    STR_QUANTITY_N_A, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_arrow_widget_type_tip, set_fill,
    set_minimal_size, set_resize, set_scrollbar, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_NGRFI_CAPTION, WID_NGRFI_MAINPANEL, WID_NGRFI_PARENT, WID_NGRFI_SCROLLBAR,
    WID_NGRFI_VEH_CHAIN, WID_NGRFI_VEH_NEXT, WID_NGRFI_VEH_PREV,
};
use std::cell::Cell;
use std::io::Write;
use std::ptr;

/// Number of feature slots (`GSF_FAKE_END`).
const NUM_VAR60_FEATURES: usize = GrfSpecFeature::GSF_FAKE_END.to_underlying() as usize;

/// `NewGRFInspectWindow::var60params`: the value for the variable 60 parameters.
static VAR60PARAMS: GameState<[[u32; 0x20]; NUM_VAR60_FEATURES]> =
    GameState::new([[0; 0x20]; NUM_VAR60_FEATURES]);

/// Read `NewGRFInspectWindow::var60params[feature][offset]`.
#[expect(unsafe_code, reason = "an element-sized load of the module's static")]
fn get_var60param(feature: GrfSpecFeature, offset: usize) -> u32 {
    let f = usize::from(feature.to_underlying());
    // SAFETY: The module's contract; `f < NUM_VAR60_FEATURES` and `offset < 0x20`.
    unsafe { ptr::addr_of!((*VAR60PARAMS.get())[f][offset]).read() }
}

/// Write `NewGRFInspectWindow::var60params[feature][offset]`.
#[expect(unsafe_code, reason = "an element-sized store to the module's static")]
fn set_var60param(feature: GrfSpecFeature, offset: usize, value: u32) {
    let f = usize::from(feature.to_underlying());
    // SAFETY: The module's contract; `f < NUM_VAR60_FEATURES` and `offset < 0x20`.
    unsafe { ptr::addr_of_mut!((*VAR60PARAMS.get())[f][offset]).write(value) };
}

/// `NewGRFInspectWindow`: window used for inspecting `NewGRFs`.
struct NewGRFInspectWindow {
    /// GRFID of the caller of this window, 0 if it has no caller.
    caller_grfid: Cell<u32>,
    /// For ground vehicles: index in vehicle chain.
    chain_index: Cell<u32>,
    /// The currently edited parameter, to update the right one.
    current_edit_param: Cell<u8>,
}

impl NewGRFInspectWindow {
    /// Check whether the given variable has a parameter.
    fn has_variable_parameter(variable: u8) -> bool {
        is_inside_bs(usize::from(variable), 0x60, 0x20)
    }

    /// Look up the populated [`InspectFeature`] of `w`.
    fn feature(w: WindowRef) -> InspectFeature {
        inspect_feature(get_feature_num(w.window_number().base().cast_unsigned()))
            .expect("an open inspect window has a valid feature")
    }

    /// Set the GRFID of the item opening this window.
    fn set_caller_grfid(&self, w: WindowRef, grfid: u32) {
        self.caller_grfid.set(grfid);
        w.set_dirty();
    }

    /// Check whether this feature has chain index, i.e. refers to ground vehicles.
    fn has_chain_index(w: WindowRef) -> bool {
        let f = get_feature_num(w.window_number().base().cast_unsigned());
        f == GrfSpecFeature::GSF_TRAINS || f == GrfSpecFeature::GSF_ROADVEHICLES
    }

    /// Get the feature index, following `chain_index` for ground vehicles.
    fn get_feature_index(&self, w: WindowRef) -> u32 {
        let mut index = get_feature_index(w.window_number().base().cast_unsigned());
        let chain_index = self.chain_index.get();
        if chain_index > 0 {
            native_assert!(Self::has_chain_index(w));
            let v = VehicleRef::get(VehicleID::from_base(index));
            if let Some(moved) = v.move_in_chain(chain_index.cast_signed()) {
                index = moved.index().base();
            }
        }
        index
    }

    /// Ensure that `this->chain_index` is in range.
    fn validate_chain_index(&self, w: WindowRef) {
        let chain_index = self.chain_index.get();
        if chain_index == 0 {
            return;
        }

        native_assert!(Self::has_chain_index(w));

        let v = VehicleRef::get(VehicleID::from_base(get_feature_index(
            w.window_number().base().cast_unsigned(),
        )));
        if v.move_in_chain(chain_index.cast_signed()).is_none() {
            self.chain_index.set(0);
        }
    }

    /// `NewGRFInspectWindow::NewGRFInspectWindow`.
    fn open(desc: &'static RustWindowDesc, wno: WindowNumber) -> WindowRef {
        new_window(
            desc,
            |_w| Self {
                caller_grfid: Cell::new(0),
                chain_index: Cell::new(0),
                current_edit_param: Cell::new(0),
            },
            |this, w| {
                w.create_nested_tree();
                w.finish_init_nested(wno);

                w.scrollbar(WID_NGRFI_SCROLLBAR).set_count(0);
                let feature = Self::feature(w);
                w.set_widget_disabled_state(
                    WID_NGRFI_PARENT,
                    inspect_parent(feature, this.get_feature_index(w)).is_none(),
                );

                this.on_invalidate_data(w, 0, true);
            },
        )
    }

    /// Helper function to draw a string (line) in the window.
    fn draw_line(w: WindowRef, r: Rect, offset: u32, text: &[u8]) {
        let vscroll = w.scrollbar(WID_NGRFI_SCROLLBAR);
        let offset = offset.cast_signed().wrapping_sub(vscroll.pos());
        if offset < 0 || offset >= vscroll.cap() {
            return;
        }

        let mut line_r = r.shrink(widget_dimensions().frametext);
        line_r.top = line_r
            .top
            .wrapping_add(offset.wrapping_mul(w.resize().step_height.cast_signed()));
        draw_string(
            line_r.left,
            line_r.right,
            line_r.top,
            text,
            TextStyle {
                colour: TextColour::TC_BLACK,
                ..TextStyle::DEFAULT
            },
        );
    }

    /// Helper function to draw the vehicle chain widget.
    fn draw_vehicle_chain_widget(&self, w: WindowRef, r: Rect) {
        let v = VehicleRef::get(VehicleID::from_base(self.get_feature_index(w)));
        let mut total_width = 0_i32;
        let mut sel_start = 0_i32;
        let mut sel_end = 0_i32;
        let mut cur = Some(v.first());
        while let Some(u) = cur {
            if u == v {
                sel_start = total_width;
            }
            match u.r#type() {
                VehicleType::VEH_TRAIN => {
                    total_width = total_width.wrapping_add(train::get_display_image_width(u, None));
                }
                VehicleType::VEH_ROAD => {
                    total_width = total_width.wrapping_add(road::get_display_image_width(u, None));
                }
                _ => not_reached(),
            }
            if u == v {
                sel_end = total_width;
            }
            cur = u.next();
        }

        let br = r.shrink(widget_dimensions().bevel);
        let width = br.width();
        let mut skip = 0_i32;
        if total_width > width {
            let sel_center = sel_start.wrapping_add(sel_end) / 2;
            if sel_center > width / 2 {
                skip = total_width
                    .wrapping_sub(width)
                    .min(sel_center.wrapping_sub(width / 2));
            }
        }

        let feature_num = get_feature_num(w.window_number().base().cast_unsigned());
        let vt = VehicleType::from_underlying(
            VehicleType::VEH_TRAIN.to_underlying()
                + (feature_num.to_underlying() - GrfSpecFeature::GSF_TRAINS.to_underlying()),
        );
        let height = get_vehicle_image_cell_size(vt, EngineImageType::EIT_IN_DEPOT)
            .height
            .cast_signed();
        let y = centre_bounds(br.top, br.bottom, height);
        let picture = VehicleDraw {
            v: v.first(),
            r: br,
            selection: VehicleID::Invalid,
            image_type: EngineImageType::EIT_IN_DETAILS,
            skip,
        };
        draw_vehicle_image(&picture, VehicleID::Invalid);

        // Highlight the articulated part (this is different to the whole-vehicle highlighting of
        // DrawVehicleImage)
        let highlight = if current_text_dir() == TextDirection::TD_RTL {
            Rect {
                left: r.right.wrapping_sub(sel_end).wrapping_add(skip),
                top: y,
                right: r.right.wrapping_sub(sel_start).wrapping_add(skip),
                bottom: y.wrapping_add(height),
            }
        } else {
            Rect {
                left: r.left.wrapping_add(sel_start).wrapping_sub(skip),
                top: y,
                right: r.left.wrapping_add(sel_end).wrapping_sub(skip),
                bottom: y.wrapping_add(height),
            }
        };
        draw_frame_rect(
            highlight,
            Colours::COLOUR_WHITE,
            FrameFlags::from_element(FrameFlag::BorderOnly),
        );
    }

    /// Format a property value according to its [`NIType`].
    fn get_property_string(nip: &NIProperty, value: u32) -> Vec<u8> {
        match nip.r#type {
            NIType::NIT_INT => get_string(STR_JUST_INT, [Integer(u64::from(value))]),
            NIType::NIT_CARGO => {
                let sid = match u8::try_from(value).map(CargoType::from_base) {
                    Ok(cargo) if is_valid_cargo_type(cargo) => cargo_spec_get(cargo).name(),
                    _ => STR_QUANTITY_N_A,
                };
                get_string(sid, [])
            }
            _ => not_reached(),
        }
    }

    /// Helper function to draw the badges, properties, and callbacks sections of the main panel.
    fn draw_main_panel_details(
        w: WindowRef,
        r: Rect,
        feature: InspectFeature,
        index: u32,
        nif: &NIFeatureData,
        i: &mut u32,
    ) {
        let badges = inspect_badges(feature, index);
        if badges.len > 0 {
            Self::draw_line(w, r, *i, b"Badges:");
            *i += 1;
            for badge_id in badges.iter() {
                let badge = BadgeRef::get(badge_id).expect("a listed badge ID is valid");
                let label = badge.valid_label();
                let name = get_string(badge.name(), []);
                let mut line = Vec::with_capacity(4 + label.len() + name.len());
                line.extend_from_slice(b"  ");
                line.extend_from_slice(&label);
                line.extend_from_slice(b": ");
                line.extend_from_slice(&name);
                Self::draw_line(w, r, *i, &line);
                *i += 1;
            }
        }

        if !nif.properties.is_empty() {
            Self::draw_line(w, r, *i, b"Properties:");
            *i += 1;
            let (produced, accepted) = inspect_industry_cargoes(index);
            for nip in nif.properties {
                let value = match nip.source {
                    NIPropertySource::IndustryProducedCargo(slot) => {
                        u32::from(produced[slot].base())
                    }
                    NIPropertySource::IndustryAcceptedCargo(slot) => {
                        u32::from(accepted[slot].base())
                    }
                };
                let prop_str = Self::get_property_string(nip, value);
                let mut line = Vec::with_capacity(12 + prop_str.len() + nip.name.len());
                let _ = write!(&mut line, "  {:02x}: ", nip.prop);
                line.extend_from_slice(&prop_str);
                let _ = write!(&mut line, " ({})", nip.name);
                Self::draw_line(w, r, *i, &line);
                *i += 1;
            }
        }

        if !nif.callbacks.is_empty() {
            Self::draw_line(w, r, *i, b"Callbacks:");
            *i += 1;
            let mask = inspect_callback_mask(feature, index);
            for nic in nif.callbacks {
                if nic.cb_bit == CallbackMaskBit::Unmasked {
                    let line = format!(
                        "  {:03x}: {} (unmasked)",
                        nic.cb_id.to_underlying(),
                        nic.name
                    );
                    Self::draw_line(w, r, *i, line.as_bytes());
                } else {
                    if !nic.cb_bit.test(mask) {
                        continue;
                    }
                    let line = format!("  {:03x}: {}", nic.cb_id.to_underlying(), nic.name);
                    Self::draw_line(w, r, *i, line.as_bytes());
                }
                *i += 1;
            }
        }
    }

    /// Helper function to draw the main panel widget.
    fn draw_main_panel_widget(&self, w: WindowRef, r: Rect) {
        let index = self.get_feature_index(w);
        let feature_num = get_feature_num(w.window_number().base().cast_unsigned());
        let feature = Self::feature(w);
        let nif = feature_data(feature);

        let mut i = 0_u32;
        if !nif.variables.is_empty() {
            Self::draw_line(w, r, i, b"Variables:");
            i += 1;
            for niv in nif.variables {
                let param = if Self::has_variable_parameter(niv.var) {
                    get_var60param(feature_num, usize::from(niv.var - 0x60))
                } else {
                    0
                };
                let (value, avail) = inspect_resolve(feature, index, niv.var, param);
                if !avail {
                    continue;
                }

                let text = if Self::has_variable_parameter(niv.var) {
                    format!(
                        "  {:02x}[{:02x}]: {:08x} ({})",
                        niv.var, param, value, niv.name
                    )
                } else {
                    format!("  {:02x}: {:08x} ({})", niv.var, value, niv.name)
                };
                Self::draw_line(w, r, i, text.as_bytes());
                i += 1;
            }
        }

        let caller_grfid = self.caller_grfid.get();
        if let Some(psa) = inspect_psa(feature, index, caller_grfid) {
            if inspect_psa_with_parameter(feature) {
                let header = format!("Persistent storage [{:08X}]:", caller_grfid.swap_bytes());
                Self::draw_line(w, r, i, header.as_bytes());
            } else {
                Self::draw_line(w, r, i, b"Persistent storage:");
            }
            i += 1;
            native_assert!(psa.len().is_multiple_of(4));
            for (chunk_idx, row) in psa.as_chunks::<4>().0.iter().enumerate() {
                let j = chunk_idx * 4;
                let line = format!("  {j}: {} {} {} {}", row[0], row[1], row[2], row[3]);
                Self::draw_line(w, r, i, line.as_bytes());
                i += 1;
            }
        }

        Self::draw_main_panel_details(w, r, feature, index, &nif, &mut i);

        // Not nice and certainly a hack, but it beats duplicating this whole function just to
        // count the actual number of elements. Especially because they need to be redrawn.
        w.scrollbar(WID_NGRFI_SCROLLBAR).set_count(i as usize);
    }
}

impl WindowHandler for NewGRFInspectWindow {
    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget != WID_NGRFI_CAPTION {
            return WindowRef::base_get_widget_string(stringid);
        }

        inspect_name(Self::feature(w), self.get_feature_index(w))
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_NGRFI_VEH_CHAIN => {
                native_assert!(Self::has_chain_index(w));
                let f = get_feature_num(w.window_number().base().cast_unsigned());
                let vt = VehicleType::from_underlying(
                    VehicleType::VEH_TRAIN.to_underlying()
                        + (f.to_underlying() - GrfSpecFeature::GSF_TRAINS.to_underlying()),
                );
                let cell_h = get_vehicle_image_cell_size(vt, EngineImageType::EIT_IN_DEPOT).height;
                size.size.height = size.size.height.max(
                    cell_h
                        .wrapping_add(2)
                        .wrapping_add(widget_dimensions().bevel.vertical()),
                );
            }

            WID_NGRFI_MAINPANEL => {
                let step = 11_u32.max(
                    get_height(FontSize::FS_NORMAL)
                        .wrapping_add(widget_dimensions().vsep_normal)
                        .cast_unsigned(),
                );
                size.fill.height = step;
                size.resize.height = step;
                size.resize.width = 1;

                size.size.height = 5_u32
                    .wrapping_mul(step)
                    .wrapping_add(widget_dimensions().frametext.vertical());
            }

            _ => {}
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_NGRFI_VEH_CHAIN => self.draw_vehicle_chain_widget(w, r),
            WID_NGRFI_MAINPANEL => self.draw_main_panel_widget(w, r),
            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_NGRFI_PARENT => {
                let feature = Self::feature(w);
                let feat_idx = self.get_feature_index(w);
                if let Some(parent) = inspect_parent(feature, feat_idx) {
                    let grfid = inspect_grfid(feature, feat_idx);
                    show_newgrf_inspect_window(
                        get_feature_num(parent),
                        get_feature_index(parent),
                        grfid,
                    );
                }
            }

            WID_NGRFI_VEH_PREV => {
                let chain_index = self.chain_index.get();
                if chain_index > 0 {
                    self.chain_index.set(chain_index - 1);
                    w.invalidate_data(0, true);
                }
            }

            WID_NGRFI_VEH_NEXT => {
                if Self::has_chain_index(w) {
                    let v = VehicleRef::get(VehicleID::from_base(self.get_feature_index(w)));
                    if v.next().is_some() {
                        self.chain_index.set(self.chain_index.get() + 1);
                        w.invalidate_data(0, true);
                    }
                }
            }

            WID_NGRFI_MAINPANEL => {
                // Does this feature have variables?
                let nif = feature_data(Self::feature(w));
                if nif.variables.is_empty() {
                    return;
                }

                // Get the line, make sure it's within the boundaries.
                let mut line = w
                    .scrollbar(WID_NGRFI_SCROLLBAR)
                    .get_scrolled_row_from_widget(
                        pt.y,
                        w,
                        WID_NGRFI_MAINPANEL,
                        i32::from(widget_dimensions().frametext.top),
                        -1,
                    );
                if line == i32::MAX {
                    return;
                }

                // Find the variable related to the line
                for niv in nif.variables {
                    line -= 1;
                    if line != 0 {
                        continue; // 0 because of the "Variables:" line
                    }

                    if !Self::has_variable_parameter(niv.var) {
                        break;
                    }

                    self.current_edit_param.set(niv.var);
                    show_query_string(
                        b"",
                        STR_NEWGRF_INSPECT_QUERY_CAPTION,
                        9,
                        w,
                        CharSetFilter::CS_HEXADECIMAL,
                        QueryStringFlags::EMPTY,
                    );
                }
            }

            _ => {}
        }
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else {
            return;
        };

        let Some(val) = parse_integer_clamped(str, 16) else {
            return;
        };
        let feature = get_feature_num(w.window_number().base().cast_unsigned());
        set_var60param(
            feature,
            usize::from(self.current_edit_param.get() - 0x60),
            val,
        );
        w.set_dirty();
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_NGRFI_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_NGRFI_MAINPANEL,
            widget_dimensions().frametext.vertical().cast_signed(),
        );
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        if Self::has_chain_index(w) {
            self.validate_chain_index(w);
            w.set_widget_disabled_state(WID_NGRFI_VEH_PREV, self.chain_index.get() == 0);
            let v = VehicleRef::get(VehicleID::from_base(self.get_feature_index(w)));
            w.set_widget_disabled_state(WID_NGRFI_VEH_NEXT, v.next().is_none());
        }
    }
}

/// `_nested_newgrf_inspect_chain_widgets`.
#[rustfmt::skip]
const NESTED_NEWGRF_INSPECT_CHAIN_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_NGRFI_CAPTION), set_string_tip(STR_NEWGRF_INSPECT_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_NGRFI_VEH_PREV), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_DECREASE, STR_NULL),
            nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_NGRFI_VEH_NEXT), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_INCREASE, STR_NULL),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_NGRFI_VEH_CHAIN), set_fill(1, 0), set_resize(1, 0),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_NGRFI_MAINPANEL), set_minimal_size(300, 0), set_scrollbar(WID_NGRFI_SCROLLBAR), end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_NGRFI_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
        end_container(),
    end_container(),
];

/// `_nested_newgrf_inspect_widgets`.
#[rustfmt::skip]
const NESTED_NEWGRF_INSPECT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_NGRFI_CAPTION), set_string_tip(STR_NEWGRF_INSPECT_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_NGRFI_PARENT), set_string_tip(STR_NEWGRF_INSPECT_PARENT_BUTTON, STR_NEWGRF_INSPECT_PARENT_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_NGRFI_MAINPANEL), set_minimal_size(300, 0), set_scrollbar(WID_NGRFI_SCROLLBAR), end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_NGRFI_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
        end_container(),
    end_container(),
];

/// `_newgrf_inspect_chain_desc`.
pub(crate) static NEWGRF_INSPECT_CHAIN_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "newgrf_inspect_chain",
    (400, 300),
    WindowClass::WC_NEWGRF_INSPECT,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_NEWGRF_INSPECT_CHAIN_WIDGETS,
);

/// `_newgrf_inspect_desc`.
pub(crate) static NEWGRF_INSPECT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "newgrf_inspect",
    (400, 300),
    WindowClass::WC_NEWGRF_INSPECT,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_NEWGRF_INSPECT_WIDGETS,
);

/// `ShowNewGRFInspectWindow`: show the inspect window for a given feature and index.
///
/// The index is normally an in-game location/identifier, such as a `TileIndex` or an `IndustryID`
/// depending on the feature we want to inspect. `grfid` is the GRFID of the item opening this
/// window, or 0 if not opened by another window.
pub(crate) fn show_newgrf_inspect_window(feature: GrfSpecFeature, index: u32, grfid: u32) {
    if !is_newgrf_inspectable(feature, index) {
        return;
    }

    let wno = WindowNumber::from_base(get_inspect_window_number(feature, index).cast_signed());
    let desc =
        if feature == GrfSpecFeature::GSF_TRAINS || feature == GrfSpecFeature::GSF_ROADVEHICLES {
            &NEWGRF_INSPECT_CHAIN_DESC
        } else {
            &NEWGRF_INSPECT_DESC
        };
    let w = bring_window_to_front_by_id(WindowClass::WC_NEWGRF_INSPECT, wno)
        .unwrap_or_else(|| NewGRFInspectWindow::open(desc, wno));
    let _ = w.with_state::<NewGRFInspectWindow, _>(|this| this.set_caller_grfid(w, grfid));
}
