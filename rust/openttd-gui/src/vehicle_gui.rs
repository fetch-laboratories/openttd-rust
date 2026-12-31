/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The base GUI for all vehicles (`vehicle_gui.cpp`): their pictures, the cursor that shows a dragged
//! one, and the window with the details of one. What the simulation calls of the original's file is
//! in `vehicle_gui.rs` of `openttd-kernels`. The plain list is in `list_window.rs`, over
//! what it shares with the group window in `vehicle_gui_base.rs`. The group window, the refit window
//! and the vehicle's own window are C++, and so are the depot and the inspect window, which show
//! pictures through the exports.

pub(crate) mod list_window;

use crate::aircraft_gui::{draw_aircraft_details, draw_aircraft_image};
use crate::dropdown::show_drop_down_menu;
use crate::roadveh_gui::{draw_road_veh_details, draw_road_veh_image};
use crate::ship_gui::{draw_ship_details, draw_ship_image};
use crate::train_gui::{
    Scrolled, draw_train_details, draw_train_image, get_train_details_wnd_vscroll,
};
use openttd_core::bitmath_func::has_at_most_one_bit;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::CargoType;
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::direction_type::Direction;
use openttd_kernels::gfx_type::{Colours, FontSize};
use openttd_kernels::gui_api::{
    AccelerationModel, AircraftSubType, ArrowWidgetValues, CalendarTime, CmdChangeServiceInt,
    CommandCallback, Dimension, EconomyTime, EngineID, EngineImageType, EngineNameContext,
    EngineRef, FrameFlag, FrameFlags, MAX_SERVINT_DAYS, NWidgetPart, PAL_NONE, PALETTE_ALL_BLACK,
    PALETTE_CRASH, PalSpriteID, Point, PostedCommand, Rect, RectPadding, RustWindowDesc,
    SPR_ROTOR_STOPPED, TextStyle, TooltipCloseCondition, VEHICLEINFO_FULL_VEHICLE_WIDTH, VehState,
    VehicleAccelerationModel, VehicleID, VehicleInvalidateWindowData, VehicleRef, VehicleSpriteSeq,
    VehicleType, WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, aircraft_range, allocate_window_desc_front,
    cargo_mask, cargo_spec_get, centre_bounds, clear_cursor_sprites, close_window_by_id,
    company_service_interval, company_service_interval_is_percent, ctrl_pressed,
    date_at_start_of_year, date_to_year, draw_frame_rect, draw_sprite, draw_string,
    draw_string_multi_line, economy_date, engine_capabilities, get_aircraft_type_text,
    get_cargo_subtype_text, get_encoded_string, get_height, get_param_max_value,
    get_service_interval_clamped, get_sprite_size, get_string, get_string_bounding_box,
    get_string_list_bounding_box, get_union_of_articulated_refit_masks, get_vehicle_palette,
    gui_show_tooltips, gui_zoom, is_valid_cargo_type, local_company, maxdim, move_cursor_sprites,
    new_window, pack_engine_name_d_param, pack_velocity, push_cursor_sprite, road, settings_game,
    shift_pressed, to_percent16, train, update_cursor_size, using_wallclock_units,
    widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::station_type::StationID;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_EMPTY, STR_ERROR_CAN_T_CHANGE_SERVICING, STR_JUST_CARGO_LIST, STR_NULL,
    STR_PURCHASE_INFO_ALL_BUT, STR_PURCHASE_INFO_ALL_TYPES, STR_PURCHASE_INFO_REFITTABLE_TO,
    STR_SERVICE_INTERVAL_DROPDOWN_TOOLTIP, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
    STR_VEHICLE_DETAIL_TAB_CAPACITIES, STR_VEHICLE_DETAIL_TAB_CARGO,
    STR_VEHICLE_DETAIL_TAB_INFORMATION, STR_VEHICLE_DETAIL_TAB_TOTAL_CARGO,
    STR_VEHICLE_DETAILS_CAPTION, STR_VEHICLE_DETAILS_CARGO_EMPTY, STR_VEHICLE_DETAILS_CARGO_FROM,
    STR_VEHICLE_DETAILS_DAYS, STR_VEHICLE_DETAILS_DECREASE_SERVICING_INTERVAL_TOOLTIP_DAYS,
    STR_VEHICLE_DETAILS_DECREASE_SERVICING_INTERVAL_TOOLTIP_MINUTES,
    STR_VEHICLE_DETAILS_DECREASE_SERVICING_INTERVAL_TOOLTIP_PERCENT, STR_VEHICLE_DETAILS_DEFAULT,
    STR_VEHICLE_DETAILS_INCREASE_SERVICING_INTERVAL_TOOLTIP_DAYS,
    STR_VEHICLE_DETAILS_INCREASE_SERVICING_INTERVAL_TOOLTIP_MINUTES,
    STR_VEHICLE_DETAILS_INCREASE_SERVICING_INTERVAL_TOOLTIP_PERCENT,
    STR_VEHICLE_DETAILS_LAST_SERVICE_DATE, STR_VEHICLE_DETAILS_LAST_SERVICE_MINUTES_AGO,
    STR_VEHICLE_DETAILS_MINUTES, STR_VEHICLE_DETAILS_PERCENT,
    STR_VEHICLE_DETAILS_SERVICING_INTERVAL_DAYS, STR_VEHICLE_DETAILS_SERVICING_INTERVAL_MINUTES,
    STR_VEHICLE_DETAILS_SERVICING_INTERVAL_PERCENT, STR_VEHICLE_DETAILS_TRAIN_CAPACITIES_TOOLTIP,
    STR_VEHICLE_DETAILS_TRAIN_CARGO_TOOLTIP, STR_VEHICLE_DETAILS_TRAIN_INFORMATION_TOOLTIP,
    STR_VEHICLE_DETAILS_TRAIN_TOTAL_CARGO_TOOLTIP, STR_VEHICLE_INFO_AGE, STR_VEHICLE_INFO_AGE_RED,
    STR_VEHICLE_INFO_AGE_RUNNING_COST_PERIOD, STR_VEHICLE_INFO_AGE_RUNNING_COST_YR,
    STR_VEHICLE_INFO_BUILT_VALUE, STR_VEHICLE_INFO_CAPACITY, STR_VEHICLE_INFO_FEEDER_CARGO_VALUE,
    STR_VEHICLE_INFO_MAX_SPEED, STR_VEHICLE_INFO_MAX_SPEED_TYPE,
    STR_VEHICLE_INFO_MAX_SPEED_TYPE_RANGE, STR_VEHICLE_INFO_PROFIT_THIS_PERIOD_LAST_PERIOD,
    STR_VEHICLE_INFO_PROFIT_THIS_PERIOD_LAST_PERIOD_MIN_PERFORMANCE,
    STR_VEHICLE_INFO_PROFIT_THIS_YEAR_LAST_YEAR,
    STR_VEHICLE_INFO_PROFIT_THIS_YEAR_LAST_YEAR_MIN_PERFORMANCE,
    STR_VEHICLE_INFO_RELIABILITY_BREAKDOWNS, STR_VEHICLE_INFO_WEIGHT_POWER_MAX_SPEED,
    STR_VEHICLE_INFO_WEIGHT_POWER_MAX_SPEED_MAX_TE,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_arrow_widget_type_tip, set_fill,
    set_matrix_data_tip, set_minimal_size, set_resize, set_scrollbar, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_VD_CAPTION, WID_VD_DECREASE_SERVICING_INTERVAL, WID_VD_DETAILS_CAPACITY_OF_EACH,
    WID_VD_DETAILS_CARGO_CARRIED, WID_VD_DETAILS_TOTAL_CARGO, WID_VD_DETAILS_TRAIN_VEHICLES,
    WID_VD_INCREASE_SERVICING_INTERVAL, WID_VD_MATRIX, WID_VD_MIDDLE_DETAILS, WID_VD_SCROLLBAR,
    WID_VD_SERVICE_INTERVAL_DROPDOWN, WID_VD_SERVICING_INTERVAL, WID_VD_TOP_DETAILS,
};
use openttd_kernels::zoom_func::{scale_gui_trad, scale_sprite_trad, un_scale_gui};
use std::cell::Cell;

// Texts and vectors that the files of the vehicle types share.

/// A number as a parameter of a text.
pub(crate) fn integer(value: impl Into<u64>) -> StringParameterData<'static> {
    StringParameterData::Integer(value.into())
}

/// A signed number as a parameter of a text.
pub(crate) fn signed(value: impl Into<i64>) -> StringParameterData<'static> {
    integer(value.into().cast_unsigned())
}

/// `for (; u != nullptr; u = u->Next())`: the vehicle and those after it.
pub(crate) fn parts_of_consist(v: VehicleRef) -> impl Iterator<Item = VehicleRef> {
    std::iter::successors(Some(v), |v| v.next())
}

/// `PackEngineNameDParam` of the engine of a vehicle in its details.
pub(crate) fn engine_name(v: VehicleRef) -> StringParameterData<'static> {
    let engine = v.engine_type();
    integer(pack_engine_name_d_param(
        engine,
        EngineNameContext::VehicleDetails,
        0,
    ))
}

/// `STR_VEHICLE_DETAILS_CARGO_FROM`: how much of a cargo comes from a station.
pub(crate) fn cargo_from(cargo: CargoType, amount: u32, source: StationID) -> Vec<u8> {
    get_string(
        STR_VEHICLE_DETAILS_CARGO_FROM,
        [
            integer(cargo.base()),
            integer(amount),
            integer(source.base()),
        ],
    )
}

/// What a part carries, or that it is empty.
pub(crate) fn text_of_cargo(v: VehicleRef) -> Vec<u8> {
    let amount = v.cargo_stored_count();
    if amount > 0 {
        cargo_from(v.cargo_type(), amount, v.cargo_first_station())
    } else {
        get_string(STR_VEHICLE_DETAILS_CARGO_EMPTY, [])
    }
}

/// The line with the name of the engine, the year it was built and its value.
pub(crate) fn draw_built_value(v: VehicleRef, r: Rect, y: i32) {
    let params = [
        engine_name(v),
        signed(v.build_year().base()),
        signed(v.value()),
    ];
    let text = get_string(STR_VEHICLE_INFO_BUILT_VALUE, params);
    draw_string(r.left, r.right, y, &text, TextStyle::DEFAULT);
}

/// The line with the capacity of one part and its subtype.
pub(crate) fn draw_capacity(v: VehicleRef, r: Rect, y: i32) {
    let params = [
        integer(v.cargo_type().base()),
        integer(v.cargo_cap()),
        integer(get_cargo_subtype_text(v).base()),
    ];
    let text = get_string(STR_VEHICLE_INFO_CAPACITY, params);
    draw_string(r.left, r.right, y, &text, TextStyle::DEFAULT);
}

/// The line with the transfer credits.
pub(crate) fn draw_transfer_credits(r: Rect, y: i32, feeder_share: i64) {
    let text = get_string(STR_VEHICLE_INFO_FEEDER_CARGO_VALUE, [signed(feeder_share)]);
    draw_string(r.left, r.right, y, &text, TextStyle::DEFAULT);
}

// Cargo icons over the pictures

/// `CargoIconOverlay`: helper struct for cargo icon overlays.
pub(crate) struct CargoIconOverlay {
    left: i32,
    right: i32,
    cargo_type: CargoType,
    cargo_cap: u32,
}

/// `ShowCargoIconOverlay`: test if cargo icon overlays should be drawn.
pub(crate) fn show_cargo_icon_overlay() -> bool {
    shift_pressed() && ctrl_pressed()
}

/// `AddCargoIconOverlay`: add a cargo icon to the list of overlays. `x` is the horizontal position,
/// `width` the width available, and `v` the vehicle to add.
pub(crate) fn add_cargo_icon_overlay(
    overlays: &mut Vec<CargoIconOverlay>,
    x: i32,
    width: i32,
    v: VehicleRef,
) {
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let before = v.is_articulated_part().then(|| v.previous()).flatten();
    if before.is_none_or(|before| v.cargo_type() != before.cargo_type()) {
        // Add new overlay slot.
        overlays.push(CargoIconOverlay {
            left: if rtl { x.wrapping_sub(width) } else { x },
            right: if rtl { x } else { x.wrapping_add(width) },
            cargo_type: v.cargo_type(),
            cargo_cap: v.cargo_cap().into(),
        });
    } else {
        // This is an articulated part with the same cargo type, adjust left or right of last overlay
        // slot.
        let last = overlays
            .last_mut()
            .expect("the first part of the vehicle has a slot");
        if rtl {
            last.left = last.left.wrapping_sub(width);
        } else {
            last.right = last.right.wrapping_add(width);
        }
        last.cargo_cap = last.cargo_cap.wrapping_add(v.cargo_cap().into());
    }
}

/// `DrawCargoIconOverlay`: draw a cargo icon overlaying an existing sprite, with a black contrast
/// outline. `x` is the horizontal position from left, `y` the vertical position from top, and
/// `cargo_type` the cargo type to draw icon for.
pub(crate) fn draw_cargo_icon_overlay(x: i32, y: i32, cargo_type: CargoType) {
    if !show_cargo_icon_overlay() {
        return;
    }
    if !is_valid_cargo_type(cargo_type) {
        return;
    }

    let spr = cargo_spec_get(cargo_type).get_cargo_icon();
    if spr == 0 {
        return;
    }

    let (d, _) = get_sprite_size(spr, gui_zoom());
    let x = x.wrapping_sub_unsigned(d.width / 2);
    let y = y.wrapping_sub_unsigned(d.height / 2);
    let one = scale_gui_trad(1);

    // Draw the cargo icon in black shifted 4 times to create the outline.
    for (dx, dy) in [(-one, 0), (one, 0), (0, -one), (0, one)] {
        draw_sprite(spr, PALETTE_ALL_BLACK, x + dx, y + dy, None, gui_zoom());
    }
    // Draw the cargo icon normally.
    draw_sprite(spr, PAL_NONE, x, y, None, gui_zoom());
}

/// `DrawCargoIconOverlays`: draw a list of cargo icon overlays at the vertical position `y`.
pub(crate) fn draw_cargo_icon_overlays(overlays: &[CargoIconOverlay], y: i32) {
    for cio in overlays {
        if cio.cargo_cap == 0 {
            continue;
        }
        draw_cargo_icon_overlay(cio.left.wrapping_add(cio.right) / 2, y, cio.cargo_type);
    }
}

// The pictures

/// The picture of a vehicle chain to draw.
pub(crate) struct VehicleDraw {
    /// Front vehicle
    pub(crate) v: VehicleRef,
    /// Rect to draw at
    pub(crate) r: Rect,
    /// Selected vehicle to draw a frame around
    pub(crate) selection: VehicleID,
    /// Type of vehicle image to use
    pub(crate) image_type: EngineImageType,
    /// Number of pixels to skip at the front (for scrolling)
    pub(crate) skip: i32,
}

/// The direction that vehicles face in windows.
pub(crate) fn direction_in_gui() -> Direction {
    if current_text_dir() == TextDirection::TD_RTL {
        Direction::DIR_E
    } else {
        Direction::DIR_W
    }
}

/// The colour map of a vehicle in windows, which a crashed one ignores.
pub(crate) fn palette_in_gui(v: VehicleRef, crashed: bool) -> u32 {
    if crashed {
        PALETTE_CRASH
    } else {
        get_vehicle_palette(v)
    }
}

/// Draw one part of a train or a road vehicle, which begins at `px`.
pub(crate) fn draw_part(
    v: VehicleRef,
    image_type: EngineImageType,
    px: i32,
    y: i32,
    offset: Point,
) {
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let crashed = v.vehstatus().test(VehState::Crashed);
    let pal = palette_in_gui(v, crashed);
    let seq = v.get_image(direction_in_gui(), image_type);
    let x = px.wrapping_add(if rtl { -offset.x } else { offset.x });
    seq.draw(x, y.wrapping_add(offset.y), pal, crashed);
}

/// Where the picture of a ship or an aircraft goes, which has one part to show.
pub(crate) struct SingleSprite {
    pub(crate) seq: VehicleSpriteSeq,
    bounds: Rect,
    /// Its place in the window.
    pub(crate) x: i32,
    pub(crate) y: i32,
}

impl SingleSprite {
    /// The sprites of the picture, and their place.
    pub(crate) fn of(picture: &VehicleDraw) -> Self {
        let r = picture.r;
        let seq = picture.v.get_image(direction_in_gui(), picture.image_type);
        let bounds = seq.get_bounds();

        let width = un_scale_gui(bounds.width());
        let x_offs = un_scale_gui(bounds.left);
        let x = if current_text_dir() == TextDirection::TD_RTL {
            r.right - width - x_offs
        } else {
            r.left - x_offs
        };
        // This magic -1 offset is related to the sprite_y_offsets in build_vehicle_gui.cpp
        let y = scale_sprite_trad(-1) + centre_bounds(r.top, r.bottom, 0);
        Self { seq, bounds, x, y }
    }

    /// The frame around the selected vehicle, which grows up by the height of a rotor.
    pub(crate) fn draw_frame(&self, heli_offs: i32) {
        let left = self.x + un_scale_gui(self.bounds.left);
        let top = self.y + un_scale_gui(self.bounds.top) - heli_offs;
        let hr = Rect {
            left,
            top,
            right: left + un_scale_gui(self.bounds.width()) - 1,
            bottom: top + un_scale_gui(self.bounds.height()) + heli_offs - 1,
        };
        draw_frame_rect(
            hr.expand(widget_dimensions().bevel),
            Colours::COLOUR_WHITE,
            FrameFlags::from_element(FrameFlag::BorderOnly),
        );
    }
}

/// The sprites of the rotor of a helicopter, that of the original if its `NewGRF` has none.
pub(crate) fn rotor_image(v: VehicleRef, image_type: EngineImageType) -> VehicleSpriteSeq {
    let mut seq = v.get_custom_rotor_sprite(image_type);
    if !seq.is_valid() {
        seq.set(SPR_ROTOR_STOPPED);
    }
    seq
}

/// `DrawVehicleImage`: draws an image of a vehicle chain. `drag_dest` is the vehicle of a train that
/// another one is dragged over, `VehicleID::Invalid` if none.
pub(crate) fn draw_vehicle_image(picture: &VehicleDraw, drag_dest: VehicleID) {
    match picture.v.r#type() {
        VehicleType::VEH_TRAIN => draw_train_image(picture, drag_dest),
        VehicleType::VEH_ROAD => draw_road_veh_image(picture),
        VehicleType::VEH_SHIP => draw_ship_image(picture),
        VehicleType::VEH_AIRCRAFT => draw_aircraft_image(picture),
        _ => not_reached(),
    }
}

/// `GetVehicleHeight`: get the height of a single vehicle in the GUIs.
pub(crate) fn get_vehicle_height(r#type: VehicleType) -> i32 {
    if r#type == VehicleType::VEH_TRAIN || r#type == VehicleType::VEH_ROAD {
        14
    } else {
        24
    }
}

/// `GetSingleVehicleWidth`: get the width of a vehicle (part) in pixels.
fn get_single_vehicle_width(v: VehicleRef, image_type: EngineImageType) -> i32 {
    match v.r#type() {
        VehicleType::VEH_TRAIN => train::get_display_image_width(v, None),

        VehicleType::VEH_ROAD => road::get_display_image_width(v, None),

        _ => {
            let seq = v.get_image(direction_in_gui(), image_type);
            un_scale_gui(seq.get_bounds().width())
        }
    }
}

/// `GetVehicleWidth`: get the width of a vehicle (including all parts of the consist) in pixels.
fn get_vehicle_width(v: VehicleRef, image_type: EngineImageType) -> i32 {
    if v.r#type() == VehicleType::VEH_TRAIN || v.r#type() == VehicleType::VEH_ROAD {
        parts_of_consist(v).fold(0, |vehicle_width: i32, u| {
            vehicle_width.wrapping_add(get_single_vehicle_width(u, image_type))
        })
    } else {
        get_single_vehicle_width(v, image_type)
    }
}

/// `SetMouseCursorVehicle`: set the mouse cursor to look like a vehicle.
pub(crate) fn set_mouse_cursor_vehicle(front: VehicleRef, image_type: EngineImageType) {
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let full_width = VEHICLEINFO_FULL_VEHICLE_WIDTH.cast_signed();

    clear_cursor_sprites();
    let mut total_width = 0_i32;
    let mut y_offset = 0;
    let mut rotor_seq = false; // Whether to draw the rotor of the vehicle in this step.

    let mut next = Some(front);
    while let Some(v) = next {
        if total_width >= scale_sprite_trad(2 * full_width) {
            break;
        }

        let crashed = v.vehstatus().test(VehState::Crashed);
        let pal = palette_in_gui(v, crashed);

        let seq = if rotor_seq {
            y_offset = -scale_sprite_trad(5);
            rotor_image(v, image_type)
        } else {
            v.get_image(direction_in_gui(), image_type)
        };

        let x_offs = if v.r#type() == VehicleType::VEH_TRAIN {
            train::get_cursor_image_offset(v)
        } else {
            0
        };

        for image in &seq.seq[..seq.count as usize] {
            let pal2 = if crashed || image.pal == 0 {
                pal
            } else {
                image.pal
            };
            let start = if rtl { -total_width } else { total_width };
            push_cursor_sprite(
                PalSpriteID {
                    sprite: image.sprite,
                    pal: pal2,
                },
                Point {
                    x: start.wrapping_add(x_offs),
                    y: y_offset,
                },
            );
        }

        if v.r#type() == VehicleType::VEH_AIRCRAFT
            && v.subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying()
            && !rotor_seq
        {
            // Draw rotor part in the next step.
            rotor_seq = true;
        } else {
            total_width = total_width.wrapping_add(get_single_vehicle_width(v, image_type));
            next = v
                .has_articulated_part()
                .then(|| v.get_next_articulated_part())
                .flatten();
        }
    }

    if front.is_ground_vehicle() {
        // Center trains and road vehicles on the front vehicle
        let offs = scale_sprite_trad(full_width).wrapping_sub(total_width) / 2;
        move_cursor_sprites(if rtl { -offs } else { offs });
    }

    update_cursor_size();
}

// Unified vehicle GUI - Vehicle Details Window

/// `TrainDetailsWindowTabs`: the tabs in the train details window
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TrainDetailsWindowTabs(u8);

impl TrainDetailsWindowTabs {
    /// Tab with cargo carried by the vehicles
    pub(crate) const TDW_TAB_CARGO: Self = Self(0);
    /// Tab with name and value of the vehicles
    pub(crate) const TDW_TAB_INFO: Self = Self(1);
    /// Tab with cargo capacity of the vehicles
    pub(crate) const TDW_TAB_CAPACITY: Self = Self(2);
    /// Tab with sum of total cargo transported
    pub(crate) const TDW_TAB_TOTALS: Self = Self(3);

    /// The button of the tab.
    const fn widget(self) -> WidgetID {
        TABS[self.0 as usize].0
    }
}

/// The buttons of the tabs, in the order of the tabs.
const TABS: [(WidgetID, TrainDetailsWindowTabs); 4] = [
    (
        WID_VD_DETAILS_CARGO_CARRIED,
        TrainDetailsWindowTabs::TDW_TAB_CARGO,
    ),
    (
        WID_VD_DETAILS_TRAIN_VEHICLES,
        TrainDetailsWindowTabs::TDW_TAB_INFO,
    ),
    (
        WID_VD_DETAILS_CAPACITY_OF_EACH,
        TrainDetailsWindowTabs::TDW_TAB_CAPACITY,
    ),
    (
        WID_VD_DETAILS_TOTAL_CARGO,
        TrainDetailsWindowTabs::TDW_TAB_TOTALS,
    ),
];
/// `_nested_nontrain_vehicle_details_widgets`: vehicle details widgets (other than train).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_NONTRAIN_VEHICLE_DETAILS_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_VD_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_VD_TOP_DETAILS), set_minimal_size(405, 42), set_resize(1, 0), end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_VD_MIDDLE_DETAILS), set_minimal_size(405, 45), set_resize(1, 0), end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_VD_DECREASE_SERVICING_INTERVAL), set_fill(0, 1),
                set_arrow_widget_type_tip(ArrowWidgetValues::AWV_DECREASE, STR_NULL),
        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_VD_INCREASE_SERVICING_INTERVAL), set_fill(0, 1),
                set_arrow_widget_type_tip(ArrowWidgetValues::AWV_INCREASE, STR_NULL),
        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_VD_SERVICE_INTERVAL_DROPDOWN), set_fill(0, 1),
                set_string_tip(STR_EMPTY, STR_SERVICE_INTERVAL_DROPDOWN_TOOLTIP),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_VD_SERVICING_INTERVAL), set_fill(1, 1), set_resize(1, 0), end_container(),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_nested_train_vehicle_details_widgets`: train details widgets.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TRAIN_VEHICLE_DETAILS_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_VD_CAPTION), set_string_tip(STR_VEHICLE_DETAILS_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_VD_TOP_DETAILS), set_resize(1, 0), set_minimal_size(405, 42), end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_VD_MATRIX), set_resize(1, 1), set_minimal_size(393, 45), set_matrix_data_tip(1, 0, STR_NULL), set_fill(1, 0), set_scrollbar(WID_VD_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_VD_SCROLLBAR),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_VD_DECREASE_SERVICING_INTERVAL), set_fill(0, 1),
                set_arrow_widget_type_tip(ArrowWidgetValues::AWV_DECREASE, STR_NULL),
        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_VD_INCREASE_SERVICING_INTERVAL), set_fill(0, 1),
                set_arrow_widget_type_tip(ArrowWidgetValues::AWV_INCREASE, STR_NULL),
        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_VD_SERVICE_INTERVAL_DROPDOWN), set_fill(0, 1),
                set_string_tip(STR_EMPTY, STR_SERVICE_INTERVAL_DROPDOWN_TOOLTIP),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_VD_SERVICING_INTERVAL), set_fill(1, 1), set_resize(1, 0), end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VD_DETAILS_CARGO_CARRIED), set_minimal_size(96, 12),
                set_string_tip(STR_VEHICLE_DETAIL_TAB_CARGO, STR_VEHICLE_DETAILS_TRAIN_CARGO_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VD_DETAILS_TRAIN_VEHICLES), set_minimal_size(99, 12),
                set_string_tip(STR_VEHICLE_DETAIL_TAB_INFORMATION, STR_VEHICLE_DETAILS_TRAIN_INFORMATION_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VD_DETAILS_CAPACITY_OF_EACH), set_minimal_size(99, 12),
                set_string_tip(STR_VEHICLE_DETAIL_TAB_CAPACITIES, STR_VEHICLE_DETAILS_TRAIN_CAPACITIES_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VD_DETAILS_TOTAL_CARGO), set_minimal_size(99, 12),
                set_string_tip(STR_VEHICLE_DETAIL_TAB_TOTAL_CARGO, STR_VEHICLE_DETAILS_TRAIN_TOTAL_CARGO_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_service_interval_dropdown_calendar`.
const SERVICE_INTERVAL_DROPDOWN_CALENDAR: [StringID; 3] = [
    STR_VEHICLE_DETAILS_DEFAULT,
    STR_VEHICLE_DETAILS_DAYS,
    STR_VEHICLE_DETAILS_PERCENT,
];

/// `_service_interval_dropdown_wallclock`.
const SERVICE_INTERVAL_DROPDOWN_WALLCLOCK: [StringID; 3] = [
    STR_VEHICLE_DETAILS_DEFAULT,
    STR_VEHICLE_DETAILS_MINUTES,
    STR_VEHICLE_DETAILS_PERCENT,
];

/// `_train_vehicle_details_desc`: vehicle details window descriptor.
pub(crate) static TRAIN_VEHICLE_DETAILS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_vehicle_details_train",
    (405, 178),
    WindowClass::WC_VEHICLE_DETAILS,
    WindowClass::WC_VEHICLE_VIEW,
    WindowDefaultFlags::EMPTY,
    NESTED_TRAIN_VEHICLE_DETAILS_WIDGETS,
);

/// `_nontrain_vehicle_details_desc`: vehicle details window descriptor for other vehicles than a
/// train.
pub(crate) static NONTRAIN_VEHICLE_DETAILS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_vehicle_details",
    (405, 113),
    WindowClass::WC_VEHICLE_DETAILS,
    WindowClass::WC_VEHICLE_VIEW,
    WindowDefaultFlags::EMPTY,
    NESTED_NONTRAIN_VEHICLE_DETAILS_WIDGETS,
);

/// `VehicleDetailsWindow`: class for managing the vehicle details window.
struct VehicleDetailsWindow {
    /// For train vehicles: which tab is displayed.
    tab: Cell<TrainDetailsWindowTabs>,
}

/// `Vehicle::Get(this->window_number)`.
fn vehicle_of(w: WindowRef) -> VehicleRef {
    VehicleRef::get(VehicleID::from_base(
        w.window_number().base().cast_unsigned(),
    ))
}

/// The height of a line of normal text, as a size.
fn line_height() -> u32 {
    get_height(FontSize::FS_NORMAL).cast_unsigned()
}

/// Draw a text over the whole width of `r`, from its top.
fn draw_line(r: Rect, text: &[u8]) {
    draw_string(r.left, r.right, r.top, text, TextStyle::DEFAULT);
}

impl VehicleDetailsWindow {
    /// The constructor: initialize a newly created vehicle details window
    fn open(desc: &'static RustWindowDesc, window_number: WindowNumber) -> WindowRef {
        new_window(
            desc,
            |_| Self {
                tab: Cell::new(TrainDetailsWindowTabs::TDW_TAB_CARGO),
            },
            |_, w| {
                let id = VehicleID::from_base(window_number.base().cast_unsigned());
                let v = VehicleRef::get(id);

                w.create_nested_tree();
                w.finish_init_nested(window_number);

                w.set_owner(v.owner());
            },
        )
    }

    /// `GetRoadVehDetailsHeight`: gets the desired height for the road vehicle details panel, in
    /// pixels.
    fn get_road_veh_details_height(v: VehicleRef) -> u32 {
        let vsep = widget_dimensions().vsep_normal.cast_unsigned() * 2;
        if v.has_articulated_part() {
            // An articulated RV has its text drawn under the sprite instead of after it, hence 15
            // pixels extra.
            let desired_height = scale_gui_trad(15).cast_unsigned() + 3 * line_height() + vsep;
            // Add space for the cargo amount for each part.
            parts_of_consist(v)
                .filter(|u| u.cargo_cap() != 0)
                .fold(desired_height, |height, _| height + line_height())
        } else {
            4 * line_height() + vsep
        }
    }

    /// `IsVehicleServiceIntervalEnabled`: checks whether service interval is enabled for the
    /// vehicle.
    fn is_vehicle_service_interval_enabled(
        vehicle_type: VehicleType,
        company_id: CompanyID,
    ) -> bool {
        if local_company(shared()) != company_id {
            return false;
        }

        company_service_interval(company_id, vehicle_type) != 0
    }

    /// `DrawVehicleDetails`: draw the details for the given vehicle at the position of the Details
    /// windows. `vscroll` and `det_tab` are for a train only.
    fn draw_vehicle_details(
        v: VehicleRef,
        r: Rect,
        vscroll: Scrolled,
        det_tab: TrainDetailsWindowTabs,
    ) {
        match v.r#type() {
            VehicleType::VEH_TRAIN => draw_train_details(v, r, vscroll, det_tab),
            VehicleType::VEH_ROAD => draw_road_veh_details(v, r),
            VehicleType::VEH_SHIP => draw_ship_details(v, r),
            VehicleType::VEH_AIRCRAFT => draw_aircraft_details(v, r),
            _ => not_reached(),
        }
    }

    /// The smallest size of the panel with the general details.
    fn top_details_size(padding: Dimension) -> Dimension {
        let max_value = get_param_max_value(i16::MAX.unsigned_abs().into(), 0, FontSize::FS_NORMAL);
        let max = integer(max_value);
        let running_cost = if using_wallclock_units(false) {
            STR_VEHICLE_INFO_AGE_RUNNING_COST_PERIOD
        } else {
            STR_VEHICLE_INFO_AGE_RUNNING_COST_YR
        };
        let age = integer(STR_VEHICLE_INFO_AGE.base());
        let with_performance = [
            STR_VEHICLE_INFO_PROFIT_THIS_YEAR_LAST_YEAR_MIN_PERFORMANCE,
            STR_VEHICLE_INFO_PROFIT_THIS_PERIOD_LAST_PERIOD_MIN_PERFORMANCE,
        ]
        .map(|text| get_string(text, [max; 3]));
        let texts = [
            get_string(STR_VEHICLE_INFO_MAX_SPEED, [max]),
            get_string(STR_VEHICLE_INFO_WEIGHT_POWER_MAX_SPEED, [max; 3]),
            get_string(STR_VEHICLE_INFO_WEIGHT_POWER_MAX_SPEED_MAX_TE, [max; 4]),
            get_string(STR_VEHICLE_INFO_RELIABILITY_BREAKDOWNS, [max; 2]),
            get_string(running_cost, [age, max, max, max]),
        ];
        let dim = texts
            .iter()
            .chain(&with_performance)
            .fold(Dimension::default(), |dim, text| {
                maxdim(dim, get_string_bounding_box(text, FontSize::FS_NORMAL))
            });
        Dimension {
            width: dim.width + padding.width,
            height: 4 * line_height() + padding.height,
        }
    }

    /// The width of the longest text about the service interval.
    fn servicing_interval_width() -> u32 {
        let max_interval = get_param_max_value(MAX_SERVINT_DAYS.into(), 0, FontSize::FS_NORMAL);
        // Do we show the last serviced value as a date or minutes since service?
        let (last_service, date) = if using_wallclock_units(false) {
            let text = STR_VEHICLE_DETAILS_LAST_SERVICE_MINUTES_AGO;
            (text, EconomyTime::MAX_DATE)
        } else {
            let date = date_at_start_of_year(EconomyTime::MAX_YEAR);
            (STR_VEHICLE_DETAILS_LAST_SERVICE_DATE, date)
        };
        let params = [
            integer(max_interval),
            integer(last_service.base()),
            signed(date.base()),
        ];

        [
            STR_VEHICLE_DETAILS_SERVICING_INTERVAL_PERCENT,
            STR_VEHICLE_DETAILS_SERVICING_INTERVAL_DAYS,
        ]
        .map(|text| get_string_bounding_box(&get_string(text, params), FontSize::FS_NORMAL).width)
        .into_iter()
        .fold(0, u32::max)
    }

    /// The line about the speed, and what goes with it for the type of the vehicle.
    fn max_speed_text(v: VehicleRef) -> Vec<u8> {
        let kind = v.r#type();
        let vehicle = &settings_game().vehicle;
        let max_speed = integer(pack_velocity(
            v.get_display_max_speed().cast_unsigned(),
            kind,
        ));
        if kind == VehicleType::VEH_TRAIN
            || (kind == VehicleType::VEH_ROAD
                && vehicle.roadveh_acceleration_model.get() != AccelerationModel::AM_ORIGINAL)
        {
            let gcache = v.get_ground_vehicle_cache();
            let weight = integer(gcache.cached_weight());
            let power = integer(gcache.cached_power());
            if kind == VehicleType::VEH_TRAIN
                && (vehicle.train_acceleration_model.get() == AccelerationModel::AM_ORIGINAL
                    || train::get_acceleration_type(v) == VehicleAccelerationModel::Maglev)
            {
                get_string(
                    STR_VEHICLE_INFO_WEIGHT_POWER_MAX_SPEED,
                    [weight, power, max_speed],
                )
            } else {
                get_string(
                    STR_VEHICLE_INFO_WEIGHT_POWER_MAX_SPEED_MAX_TE,
                    [weight, power, max_speed, integer(gcache.cached_max_te())],
                )
            }
        } else if kind == VehicleType::VEH_AIRCRAFT {
            let r#type = get_aircraft_type_text(EngineRef::get(v.engine_type()));
            let r#type = integer(r#type.base());
            let range = aircraft_range(v);
            if range > 0 {
                get_string(
                    STR_VEHICLE_INFO_MAX_SPEED_TYPE_RANGE,
                    [max_speed, r#type, integer(range)],
                )
            } else {
                get_string(STR_VEHICLE_INFO_MAX_SPEED_TYPE, [max_speed, r#type])
            }
        } else {
            get_string(STR_VEHICLE_INFO_MAX_SPEED, [max_speed])
        }
    }

    /// The line about the profit.
    fn profit_text(v: VehicleRef) -> Vec<u8> {
        let this_year = signed(v.get_display_profit_this_year());
        let last_year = signed(v.get_display_profit_last_year());
        let wallclock = using_wallclock_units(false);
        if v.is_ground_vehicle() {
            let performance = integer(v.get_display_min_power_to_weight());
            let text = if wallclock {
                STR_VEHICLE_INFO_PROFIT_THIS_PERIOD_LAST_PERIOD_MIN_PERFORMANCE
            } else {
                STR_VEHICLE_INFO_PROFIT_THIS_YEAR_LAST_YEAR_MIN_PERFORMANCE
            };
            get_string(text, [this_year, last_year, performance])
        } else {
            let text = if wallclock {
                STR_VEHICLE_INFO_PROFIT_THIS_PERIOD_LAST_PERIOD
            } else {
                STR_VEHICLE_INFO_PROFIT_THIS_YEAR_LAST_YEAR
            };
            get_string(text, [this_year, last_year])
        }
    }

    /// `WID_VD_TOP_DETAILS`: the general details.
    fn draw_top_details(v: VehicleRef, r: Rect) {
        let mut tr = r.shrink(widget_dimensions().framerect);
        let line_height = get_height(FontSize::FS_NORMAL);

        // Draw running cost
        let text = if using_wallclock_units(false) {
            STR_VEHICLE_INFO_AGE_RUNNING_COST_PERIOD
        } else {
            STR_VEHICLE_INFO_AGE_RUNNING_COST_YR
        };
        let age = if v.age().base() + CalendarTime::DAYS_IN_YEAR < v.max_age().base() {
            STR_VEHICLE_INFO_AGE
        } else {
            STR_VEHICLE_INFO_AGE_RED
        };
        let params = [
            integer(age.base()),
            signed(date_to_year(v.age()).base()),
            signed(date_to_year(v.max_age()).base()),
            signed(v.get_display_running_cost()),
        ];
        draw_line(tr, &get_string(text, params));
        tr.top += line_height;

        // Draw max speed
        draw_line(tr, &Self::max_speed_text(v));
        tr.top += line_height;

        // Draw profit
        draw_line(tr, &Self::profit_text(v));
        tr.top += line_height;

        // Draw breakdown & reliability
        let params = [
            integer(to_percent16(v.reliability().into())),
            integer(v.breakdowns_since_last_service()),
        ];
        draw_line(
            tr,
            &get_string(STR_VEHICLE_INFO_RELIABILITY_BREAKDOWNS, params),
        );
    }

    /// `WID_VD_MIDDLE_DETAILS`: the picture and the details of other vehicles, at the place of the
    /// matrix.
    fn draw_middle_details(&self, v: VehicleRef, r: Rect) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let framerect = widget_dimensions().framerect;
        let sprite_width = get_single_vehicle_width(v, EngineImageType::EIT_IN_DETAILS)
            .wrapping_add_unsigned(framerect.horizontal());
        let tr = r.shrink(framerect);

        // Articulated road vehicles use a complete line.
        let sr = if v.r#type() == VehicleType::VEH_ROAD && v.has_articulated_part() {
            tr
        } else {
            tr.with_width(sprite_width, rtl)
        };
        let picture = VehicleDraw {
            v,
            r: sr.with_height(scale_gui_trad(get_vehicle_height(v.r#type())), false),
            selection: VehicleID::Invalid,
            image_type: EngineImageType::EIT_IN_DETAILS,
            skip: 0,
        };
        draw_vehicle_image(&picture, VehicleID::Invalid);

        let vscroll = Scrolled { pos: 0, cap: 0 };
        Self::draw_vehicle_details(v, tr.indent(sprite_width, rtl), vscroll, self.tab.get());
    }

    /// `WID_VD_SERVICING_INTERVAL`: draw service interval text
    fn draw_servicing_interval(v: VehicleRef, r: Rect) {
        let tr = r.shrink(widget_dimensions().framerect);
        let top = centre_bounds(r.top, r.bottom, get_height(FontSize::FS_NORMAL));
        let last = v.date_of_last_service().base();

        let (interval, last_service, value) = if using_wallclock_units(false) {
            // We're using wallclock units. Show minutes since last serviced.
            let days_since_serviced = economy_date().base() - last;
            (
                STR_VEHICLE_DETAILS_SERVICING_INTERVAL_MINUTES,
                STR_VEHICLE_DETAILS_LAST_SERVICE_MINUTES_AGO,
                days_since_serviced / EconomyTime::DAYS_IN_ECONOMY_MONTH,
            )
        } else {
            // We're using calendar dates. Show the date of last service.
            (
                STR_VEHICLE_DETAILS_SERVICING_INTERVAL_DAYS,
                STR_VEHICLE_DETAILS_LAST_SERVICE_DATE,
                last,
            )
        };
        let text = if v.service_interval_is_percent() {
            STR_VEHICLE_DETAILS_SERVICING_INTERVAL_PERCENT
        } else {
            interval
        };
        let params = [
            integer(v.get_service_interval()),
            integer(last_service.base()),
            signed(value),
        ];
        let text = get_string(text, params);
        draw_string(tr.left, tr.right, top, &text, TextStyle::DEFAULT);
    }
}

impl WindowHandler for VehicleDetailsWindow {
    /// Some data on this window has become invalid.
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if data == VehicleInvalidateWindowData::VIWD_AUTOREPLACE.to_underlying() {
            // Autoreplace replaced the vehicle.
            // Nothing to do for this window.
            return;
        }
        if !gui_scope {
            return;
        }
        let v = vehicle_of(w);
        if v.r#type() == VehicleType::VEH_ROAD {
            let nwid_info = w
                .widget(WID_VD_MIDDLE_DETAILS)
                .expect("the window of a road vehicle has the widget");
            let aimed_height = Self::get_road_veh_details_height(v);
            // If the number of articulated parts changes, the size of the window must change too.
            if aimed_height != nwid_info.current_y() {
                w.re_init(0, 0, false);
            }
        }
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        match widget {
            WID_VD_TOP_DETAILS => size.size = Self::top_details_size(padding),

            WID_VD_MIDDLE_DETAILS => {
                let v = vehicle_of(w);
                let vsep = widget_dimensions().vsep_normal.cast_unsigned() * 2;
                size.size.height = padding.height
                    + match v.r#type() {
                        VehicleType::VEH_ROAD => Self::get_road_veh_details_height(v),
                        VehicleType::VEH_SHIP => 4 * line_height() + vsep,
                        VehicleType::VEH_AIRCRAFT => 5 * line_height() + vsep,
                        _ => not_reached(), // Train uses WID_VD_MATRIX instead.
                    };
            }

            WID_VD_MATRIX => {
                let line = scale_gui_trad(14).cast_unsigned();
                size.resize.height = line.max(line_height() + padding.height);
                size.fill.height = size.resize.height;
                size.size.height = 4 * size.resize.height;
            }

            WID_VD_SERVICE_INTERVAL_DROPDOWN => {
                let mut d = maxdim(
                    get_string_list_bounding_box(
                        &SERVICE_INTERVAL_DROPDOWN_CALENDAR,
                        FontSize::FS_NORMAL,
                    ),
                    get_string_list_bounding_box(
                        &SERVICE_INTERVAL_DROPDOWN_WALLCLOCK,
                        FontSize::FS_NORMAL,
                    ),
                );
                d.width += padding.width;
                d.height += padding.height;
                size.size = maxdim(size.size, d);
            }

            WID_VD_SERVICING_INTERVAL => {
                let width = size.size.width.max(Self::servicing_interval_width());
                size.size.width = width + padding.width;
                size.size.height = line_height() + padding.height;
            }

            _ => {}
        }
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_VD_CAPTION {
            let index = integer(vehicle_of(w).index().base());
            return get_string(STR_VEHICLE_DETAILS_CAPTION, [index]);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        let v = vehicle_of(w);

        match widget {
            WID_VD_TOP_DETAILS => Self::draw_top_details(v, r),

            WID_VD_MATRIX => {
                // For trains only.
                let first = r
                    .shrink_across(widget_dimensions().matrix, RectPadding::ZERO)
                    .with_height(w.resize().step_height.cast_signed(), false);
                let scrollbar = w.scrollbar(WID_VD_SCROLLBAR);
                let vscroll = Scrolled {
                    pos: scrollbar.pos(),
                    cap: scrollbar.cap(),
                };
                Self::draw_vehicle_details(v, first, vscroll, self.tab.get());
            }

            // For other vehicles, at the place of the matrix.
            WID_VD_MIDDLE_DETAILS => self.draw_middle_details(v, r),

            WID_VD_SERVICING_INTERVAL => Self::draw_servicing_interval(v, r),

            _ => {}
        }
    }

    /// Repaint vehicle details window.
    fn on_paint(&self, w: WindowRef) {
        let v = vehicle_of(w);

        if v.r#type() == VehicleType::VEH_TRAIN {
            w.lower_widget(self.tab.get().widget());
            let lines = get_train_details_wnd_vscroll(v.index(), self.tab.get());
            w.scrollbar(WID_VD_SCROLLBAR).set_count(lines);
        }

        // Disable service-scroller when interval is set to disabled
        let disabled = !Self::is_vehicle_service_interval_enabled(v.r#type(), v.owner());
        w.set_widget_disabled_state(WID_VD_INCREASE_SERVICING_INTERVAL, disabled);
        w.set_widget_disabled_state(WID_VD_DECREASE_SERVICING_INTERVAL, disabled);

        let str = if !v.service_interval_is_custom() {
            STR_VEHICLE_DETAILS_DEFAULT
        } else if v.service_interval_is_percent() {
            STR_VEHICLE_DETAILS_PERCENT
        } else if using_wallclock_units(false) {
            STR_VEHICLE_DETAILS_MINUTES
        } else {
            STR_VEHICLE_DETAILS_DAYS
        };
        w.widget(WID_VD_SERVICE_INTERVAL_DROPDOWN)
            .expect("both windows have the menu")
            .set_string(str);
        let foreign = v.owner() != local_company(shared());
        w.set_widget_disabled_state(WID_VD_SERVICE_INTERVAL_DROPDOWN, foreign);

        w.draw_widgets();
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            // increase int, decrease int
            WID_VD_INCREASE_SERVICING_INTERVAL | WID_VD_DECREASE_SERVICING_INTERVAL => {
                let v = vehicle_of(w);
                let ispercent = v.service_interval_is_percent();
                let step = if !ispercent && using_wallclock_units(false) {
                    if ctrl_pressed() { 1 } else { 5 }
                } else if ctrl_pressed() {
                    5
                } else {
                    10
                };

                let step = if widget == WID_VD_DECREASE_SERVICING_INTERVAL {
                    -step
                } else {
                    step
                };
                let interval = step + i32::from(v.get_service_interval());
                let interval = get_service_interval_clamped(interval, ispercent);
                if interval == v.get_service_interval() {
                    return;
                }

                CmdChangeServiceInt {
                    veh_id: v.index(),
                    serv_int: interval,
                    is_custom: true,
                    is_percent: ispercent,
                }
                .post(STR_ERROR_CAN_T_CHANGE_SERVICING, CommandCallback::NONE);
            }

            WID_VD_SERVICE_INTERVAL_DROPDOWN => {
                let v = vehicle_of(w);
                let strings = if using_wallclock_units(false) {
                    &SERVICE_INTERVAL_DROPDOWN_WALLCLOCK
                } else {
                    &SERVICE_INTERVAL_DROPDOWN_CALENDAR
                };
                let selected = if !v.service_interval_is_custom() {
                    0
                } else if v.service_interval_is_percent() {
                    2
                } else {
                    1
                };
                show_drop_down_menu(w, strings, selected, widget, 0, 0, 0);
            }

            WID_VD_DETAILS_CARGO_CARRIED
            | WID_VD_DETAILS_TRAIN_VEHICLES
            | WID_VD_DETAILS_CAPACITY_OF_EACH
            | WID_VD_DETAILS_TOTAL_CARGO => {
                for (button, tab) in TABS {
                    w.set_widget_lowered_state(button, false);
                    if button == widget {
                        self.tab.set(tab);
                    }
                }
                w.set_dirty();
            }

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
        let increase = widget == WID_VD_INCREASE_SERVICING_INTERVAL;
        if !increase && widget != WID_VD_DECREASE_SERVICING_INTERVAL {
            return false;
        }

        let v = vehicle_of(w);
        let (more, less) = if v.service_interval_is_percent() {
            (
                STR_VEHICLE_DETAILS_INCREASE_SERVICING_INTERVAL_TOOLTIP_PERCENT,
                STR_VEHICLE_DETAILS_DECREASE_SERVICING_INTERVAL_TOOLTIP_PERCENT,
            )
        } else if using_wallclock_units(false) {
            (
                STR_VEHICLE_DETAILS_INCREASE_SERVICING_INTERVAL_TOOLTIP_MINUTES,
                STR_VEHICLE_DETAILS_DECREASE_SERVICING_INTERVAL_TOOLTIP_MINUTES,
            )
        } else {
            (
                STR_VEHICLE_DETAILS_INCREASE_SERVICING_INTERVAL_TOOLTIP_DAYS,
                STR_VEHICLE_DETAILS_DECREASE_SERVICING_INTERVAL_TOOLTIP_DAYS,
            )
        };
        let tool_tip = get_encoded_string(if increase { more } else { less }, &[]);
        gui_show_tooltips(Some(w), &tool_tip, close_cond);
        true
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if widget == WID_VD_SERVICE_INTERVAL_DROPDOWN {
            let v = vehicle_of(w);
            let iscustom = index != 0;
            let ispercent = if iscustom {
                index == 2
            } else {
                company_service_interval_is_percent(v.owner())
            };
            let interval = get_service_interval_clamped(v.get_service_interval().into(), ispercent);
            CmdChangeServiceInt {
                veh_id: v.index(),
                serv_int: interval,
                is_custom: iscustom,
                is_percent: ispercent,
            }
            .post(STR_ERROR_CAN_T_CHANGE_SERVICING, CommandCallback::NONE);
        }
    }

    fn on_resize(&self, w: WindowRef) {
        if w.widget(WID_VD_MATRIX).is_some() {
            w.scrollbar(WID_VD_SCROLLBAR)
                .set_capacity_from_widget(w, WID_VD_MATRIX, 0);
        }
    }
}

/// `ShowVehicleDetailsWindow`: shows the vehicle details window of the given vehicle.
fn show_vehicle_details_window(v: VehicleRef) {
    let number = WindowNumber::from(v.index());
    close_window_by_id(WindowClass::WC_VEHICLE_ORDERS, number, false, 0);
    close_window_by_id(WindowClass::WC_VEHICLE_TIMETABLE, number, false, 0);
    let desc = if v.r#type() == VehicleType::VEH_TRAIN {
        &TRAIN_VEHICLE_DETAILS_DESC
    } else {
        &NONTRAIN_VEHICLE_DETAILS_DESC
    };
    allocate_window_desc_front(desc, number, |number| {
        VehicleDetailsWindow::open(desc, number)
    });
}

/// `DrawVehicleImage`, and `DrawTrainImage` with its `drag_dest`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_vehicle_image(
    v: VehicleRef,
    r: &Rect,
    selection: u32,
    image_type: EngineImageType,
    skip: i32,
    drag_dest: u32,
) {
    let picture = VehicleDraw {
        v,
        r: *r,
        selection: VehicleID::from_base(selection),
        image_type,
        skip,
    };
    draw_vehicle_image(&picture, VehicleID::from_base(drag_dest));
}

/// `GetVehicleWidth`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vehicle_width(v: VehicleRef, image_type: EngineImageType) -> i32 {
    get_vehicle_width(v, image_type)
}

/// `SetMouseCursorVehicle`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_mouse_cursor_vehicle(
    v: VehicleRef,
    image_type: EngineImageType,
) {
    set_mouse_cursor_vehicle(v, image_type);
}

/// `ShowCargoIconOverlay`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_cargo_icon_overlay() -> u8 {
    show_cargo_icon_overlay().into()
}

/// `GetCargoSubtypeText`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_subtype_text(v: VehicleRef) -> u32 {
    get_cargo_subtype_text(v).base()
}

/// `ShowVehicleDetailsWindow`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_vehicle_details_window(v: VehicleRef) {
    show_vehicle_details_window(v);
}

/// `ShowRefitOptionsList`: display list of cargo types of the engine, for the purchase information
/// window. Returns the vertical position below it.
pub(crate) fn show_refit_options_list(left: i32, right: i32, y: i32, engine: EngineID) -> i32 {
    // List of cargo types of this engine
    let cmask = get_union_of_articulated_refit_masks(engine_capabilities(), engine, false).base();
    // List of cargo types available in this climate
    let lmask = cargo_mask().base();

    // Draw nothing if the engine is not refittable
    if has_at_most_one_bit(cmask) {
        return y;
    }

    let refittable_to = |what: StringID, cargoes| {
        let what = StringParameterData::Integer(u64::from(what.base()));
        get_string(STR_PURCHASE_INFO_REFITTABLE_TO, [what, cargoes])
    };
    let str = if cmask == lmask {
        // Engine can be refitted to all types in this climate
        refittable_to(STR_PURCHASE_INFO_ALL_TYPES, StringParameterData::Empty)
    } else {
        // Check if we are able to refit to more cargo types and unable to. If
        // so, invert the cargo types to list those that we can't refit to.
        let others = cmask ^ lmask;
        if others.count_ones() < cmask.count_ones() && others.count_ones() <= 7 {
            refittable_to(
                STR_PURCHASE_INFO_ALL_BUT,
                StringParameterData::Integer(others),
            )
        } else {
            refittable_to(STR_JUST_CARGO_LIST, StringParameterData::Integer(cmask))
        }
    };

    let r = Rect {
        left,
        top: y,
        right,
        bottom: i32::MAX,
    };
    draw_string_multi_line(r, &str, TextStyle::DEFAULT)
}
