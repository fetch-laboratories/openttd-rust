/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The GUI for depots (`depot_gui.cpp`): depot window, vehicle block-size initialization and
//! queries, drag-and-drop train rearrangement, cloning, and selling.
//!
//! # Safety
//! The statics of this module (`BASE_BLOCK_SIZES_DEPOT`, `BASE_BLOCK_SIZES_PURCHASE`,
//! `CONSISTENT_TRAIN_WIDTH`, `DETAILS`) are read and written under the game-state mutex alone, by
//! one load, store, or take/put that ends before any call that can reenter this module.

use crate::build_vehicle_gui::build_window::show_build_vehicle_window;
use crate::error_gui::show_error_message;
use crate::misc_gui::{gui_show_tooltips, show_query, show_query_string};
use crate::vehicle_gui::list_window::show_vehicle_list_window_of_depot;
use crate::vehicle_gui::view_window::show_vehicle_view_window;
use crate::vehicle_gui::{
    VehicleDraw, draw_vehicle_image, get_vehicle_height, integer, set_mouse_cursor_vehicle,
    show_cargo_icon_overlay,
};
use crate::vehicle_gui_base::{count_digits_for_allocating_space, for_type, vehicle_number_sorter};
use crate::viewport_gui::show_extra_viewport_window;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::{CargoType, EMPTY_CARGO_ARRAY};
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gfx_type::{Colours, CursorID, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, CalendarTime, CmdCloneVehicle, CmdDepotMassAutoReplace,
    CmdDepotSellAllVehicles, CmdMassStartStopVehicle, CmdMoveRailVehicle, CmdRenameDepot,
    CmdReverseTrainDirection, CmdSellVehicle, ColourShade, CommandCallback, DepotRef, Dimension,
    EngineImageType, EngineRef, ErrorMessageData, EventState, GameState, HighLightStyle,
    INVALID_WIDGET, MAX_LENGTH_DEPOT_NAME_CHARS, NWidContainerFlag, NWidContainerFlags,
    NWidgetPart, PAL_NONE, Point, PostedCommand, QueryCallback, QueryCallbackProc, QueryStringFlag,
    QueryStringFlags, Rect, RectPadding, RustWindowDesc, SPR_CURSOR_CLONE_AIRPLANE,
    SPR_CURSOR_CLONE_ROADVEH, SPR_CURSOR_CLONE_SHIP, SPR_CURSOR_CLONE_TRAIN, SPR_CURSOR_MOUSE,
    SPR_FLAG_VEH_RUNNING, SPR_FLAG_VEH_STOPPED, SPR_GOTO_LOCATION, SPR_RENAME,
    SPR_REPLACE_AIRCRAFT, SPR_REPLACE_ROADVEH, SPR_REPLACE_SHIP, SPR_REPLACE_TRAIN,
    SPR_SELL_AIRCRAFT, SPR_SELL_ALL_AIRCRAFT, SPR_SELL_ALL_ROADVEH, SPR_SELL_ALL_SHIP,
    SPR_SELL_ALL_TRAIN, SPR_SELL_CHAIN_TRAIN, SPR_SELL_ROADVEH, SPR_SELL_SHIP, SPR_SELL_TRAIN,
    SZSP_HORIZONTAL, SZSP_NONE, SpecialMouseMode, TRAININFO_DEFAULT_VEHICLE_WIDTH, TextStyle,
    TooltipCloseCondition, VEHICLEINFO_FULL_VEHICLE_WIDTH, VehState, VehicleCellSize, VehicleID,
    VehicleRef, VehicleType, WarningLevel, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowCell, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition,
    WindowRef, World, append_get_string, bring_window_to_front_by_id, build_depot_vehicle_list,
    ceil_div, close_window_by_id, ctrl_pressed, cursor, draw_sprite_ignore_padding, draw_string,
    draw_string_in, find_window_by_id, first_shared, get_cmd_autoreplace_veh_msg,
    get_cmd_sell_all_veh_msg, get_cmd_sell_veh_msg, get_colour_gradient, get_encoded_string,
    get_engine_sprite_size_for_type, get_height, get_param_max_digits, get_param_max_value,
    get_scaled_sprite_size, get_string, get_string_bounding_box, get_window_class_for_vehicle_type,
    gfx_draw_line, is_custom_vehicle_sprite_num, is_enabled, is_free_wagon,
    iterate_sorted_cargo_specs, local_company, maxdim, new_window, order_backup_reset,
    reset_object_to_place, scale_gui_trad, scroll_main_window_to_tile, set_object_to_place_wnd,
    snd_click_beep, special_mouse_mode, start_stop_vehicle, std_sort, train, vehicle_clicked,
    vehicles_have_same_engine_list, vehicles_have_same_order_list, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::network_type::ClientID;
use openttd_kernels::order_type::DestinationID;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::{EncodedString, StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_DEPOT_AUTOREPLACE_TRAIN_TOOLTIP, STR_DEPOT_CAPTION, STR_DEPOT_CLONE_TRAIN,
    STR_DEPOT_CLONE_TRAIN_DEPOT_TOOLTIP, STR_DEPOT_DRAG_WHOLE_TRAIN_TO_SELL_TOOLTIP,
    STR_DEPOT_MASS_START_DEPOT_TRAIN_TOOLTIP, STR_DEPOT_MASS_STOP_DEPOT_TRAIN_TOOLTIP,
    STR_DEPOT_NAME, STR_DEPOT_NO_ENGINE, STR_DEPOT_RENAME_DEPOT_CAPTION, STR_DEPOT_RENAME_TOOLTIP,
    STR_DEPOT_SELL_ALL_BUTTON_TRAIN_TOOLTIP, STR_DEPOT_SELL_CONFIRMATION_TEXT,
    STR_DEPOT_TRAIN_LIST_TOOLTIP, STR_DEPOT_TRAIN_LOCATION_TOOLTIP,
    STR_DEPOT_TRAIN_NEW_VEHICLES_BUTTON, STR_DEPOT_TRAIN_NEW_VEHICLES_TOOLTIP,
    STR_DEPOT_TRAIN_SELL_TOOLTIP, STR_DEPOT_VEHICLE_ORDER_LIST_TRAIN_TOOLTIP,
    STR_DEPOT_VEHICLE_TOOLTIP, STR_DEPOT_VEHICLE_TOOLTIP_CARGO, STR_DEPOT_VEHICLE_TOOLTIP_CHAIN,
    STR_ERROR_CAN_T_BUY_TRAIN, STR_ERROR_CAN_T_CLONE_VEHICLE_LIST,
    STR_ERROR_CAN_T_COPY_ORDER_VEHICLE_LIST, STR_ERROR_CAN_T_MOVE_VEHICLE,
    STR_ERROR_CAN_T_RENAME_DEPOT, STR_ERROR_CAN_T_REVERSE_DIRECTION_RAIL_VEHICLE,
    STR_ERROR_CAN_T_SHARE_ORDER_VEHICLE_LIST, STR_JUST_COMMA, STR_JUST_DECIMAL, STR_LORRY,
    STR_NULL, STR_PLANE, STR_SHIP, STR_TRAIN,
};
use openttd_kernels::tile_type::{TILE_SIZE, TileIndex};
use openttd_kernels::vehicle_func::is_company_buildable_vehicle_type;
use openttd_kernels::vehiclelist::{VehicleListIdentifier, VehicleListType};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_aspect, set_fill,
    set_resize, set_scrollbar, set_sprite_tip,
};
use openttd_kernels::widgets::{
    WID_D_AUTOREPLACE, WID_D_BUILD, WID_D_CAPTION, WID_D_CLONE, WID_D_H_SCROLL, WID_D_LOCATION,
    WID_D_MATRIX, WID_D_RENAME, WID_D_SELL, WID_D_SELL_ALL, WID_D_SELL_CHAIN, WID_D_SHOW_H_SCROLL,
    WID_D_SHOW_RENAME, WID_D_SHOW_SELL_CHAIN, WID_D_START_ALL, WID_D_STOP_ALL, WID_D_V_SCROLL,
    WID_D_VEHICLE_LIST,
};
use openttd_kernels::zoom_func::scale_sprite_trad;
use std::cell::Cell;

/*
 * Since all depot window sizes aren't the same, we need to modify sizes a little.
 * It's done with the following arrays of widget indexes. Each of them tells if a widget side should be moved and in what direction.
 * How long they should be moved and for what window types are controlled in ShowDepotWindow()
 */

/// `_nested_train_depot_widgets`: nested widget definition for train depots (shared by all four
/// depot window descriptions).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TRAIN_DEPOT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_D_SHOW_RENAME), set_aspect(WidgetDimensions::ASPECT_RENAME, AspectFlags::from_element(AspectFlag::ResizeX)), // rename button
            nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_D_RENAME), set_aspect(WidgetDimensions::ASPECT_RENAME, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_RENAME, STR_DEPOT_RENAME_TOOLTIP),
        end_container(),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_D_CAPTION),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_D_LOCATION), set_aspect(WidgetDimensions::ASPECT_LOCATION, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_GOTO_LOCATION, STR_NULL),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_D_MATRIX), set_resize(1, 1), set_scrollbar(WID_D_V_SCROLL),
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_D_SHOW_H_SCROLL),
                nwidget_id(WidgetType::NWID_HSCROLLBAR, Colours::COLOUR_GREY, WID_D_H_SCROLL),
            end_container(),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_D_SELL), set_resize(0, 1), set_fill(0, 1),
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_D_SHOW_SELL_CHAIN),
                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_D_SELL_CHAIN), set_sprite_tip(SPR_SELL_CHAIN_TRAIN, STR_DEPOT_DRAG_WHOLE_TRAIN_TO_SELL_TOOLTIP), set_resize(0, 1), set_fill(0, 1),
            end_container(),
            nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_D_SELL_ALL),
            nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_D_AUTOREPLACE),
        end_container(),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_D_V_SCROLL),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_D_BUILD), set_fill(1, 1), set_resize(1, 0),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_D_CLONE), set_fill(1, 1), set_resize(1, 0),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_D_VEHICLE_LIST), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_D_STOP_ALL), set_sprite_tip(SPR_FLAG_VEH_STOPPED, STR_NULL), set_aspect(WidgetDimensions::ASPECT_VEHICLE_FLAG, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_D_START_ALL), set_sprite_tip(SPR_FLAG_VEH_RUNNING, STR_NULL), set_aspect(WidgetDimensions::ASPECT_VEHICLE_FLAG, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_train_depot_desc`.
pub(crate) static TRAIN_DEPOT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "depot_train",
    (362, 123),
    WindowClass::WC_VEHICLE_DEPOT,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_TRAIN_DEPOT_WIDGETS,
);

/// `_road_depot_desc`.
pub(crate) static ROAD_DEPOT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "depot_roadveh",
    (316, 97),
    WindowClass::WC_VEHICLE_DEPOT,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_TRAIN_DEPOT_WIDGETS,
);

/// `_ship_depot_desc`.
pub(crate) static SHIP_DEPOT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "depot_ship",
    (306, 99),
    WindowClass::WC_VEHICLE_DEPOT,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_TRAIN_DEPOT_WIDGETS,
);

/// `_aircraft_depot_desc`.
pub(crate) static AIRCRAFT_DEPOT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "depot_aircraft",
    (332, 99),
    WindowClass::WC_VEHICLE_DEPOT,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_TRAIN_DEPOT_WIDGETS,
);

/// Number of company-buildable vehicle types (`VEH_COMPANY_END`).
const VEHICLE_TYPES: usize = VehicleType::VEH_COMPANY_END.to_underlying() as usize;

/// Zero-initialized `VehicleCellSize`.
const ZERO_CELL_SIZE: VehicleCellSize = VehicleCellSize {
    height: 0,
    extend_left: 0,
    extend_right: 0,
};

/// `_base_block_sizes_depot`: cell size for vehicle images in the depot view.
static BASE_BLOCK_SIZES_DEPOT: GameState<[VehicleCellSize; VEHICLE_TYPES]> =
    GameState::new([ZERO_CELL_SIZE; VEHICLE_TYPES]);

/// `_base_block_sizes_purchase`: cell size for vehicle images in the purchase list.
static BASE_BLOCK_SIZES_PURCHASE: GameState<[VehicleCellSize; VEHICLE_TYPES]> =
    GameState::new([ZERO_CELL_SIZE; VEHICLE_TYPES]);

/// `_consistent_train_width`: whether trains of all lengths are consistently scaled. Either
/// `TRAININFO_DEFAULT_VEHICLE_WIDTH`, `VEHICLEINFO_FULL_VEHICLE_WIDTH`, or `0`.
static CONSISTENT_TRAIN_WIDTH: GameState<u32> = GameState::new(0);

/// `details` in `DepotWindow::OnRightClick`: reused buffer for cargo tooltip lines.
static DETAILS: GameState<Vec<u8>> = GameState::new(Vec::new());

/// Read `_consistent_train_width`.
#[expect(unsafe_code, reason = "reads the module's static")]
fn consistent_train_width() -> u32 {
    // SAFETY: The module's contract.
    unsafe { CONSISTENT_TRAIN_WIDTH.get().read() }
}

/// Take the reused buffer `DETAILS` for `DepotWindow::on_right_click`.
#[expect(unsafe_code, reason = "takes the module's static buffer")]
fn take_details() -> Vec<u8> {
    // SAFETY: The module's contract; `put_details` returns it before any window entry.
    unsafe { std::mem::take(&mut *DETAILS.get()) }
}

/// Return the reused buffer `DETAILS` after `DepotWindow::on_right_click` finishes filling it.
#[expect(unsafe_code, reason = "returns the module's static buffer")]
fn put_details(details: Vec<u8>) {
    // SAFETY: The module's contract.
    unsafe { *DETAILS.get() = details };
}

/// Depot tile stored in `w.window_number()`.
fn tile_of(w: WindowRef) -> TileIndex {
    TileIndex::from_base(w.window_number().base().cast_unsigned())
}

/// `GetUnitNumberDigits` (`vehicle_gui.cpp`): get the number of digits the biggest unit number of a
/// set of vehicles has.
fn get_unit_number_digits(vehicles: &[VehicleID]) -> u32 {
    let mut unitnumber = 0_usize;
    for &vid in vehicles {
        unitnumber = unitnumber.max(usize::from(VehicleRef::get(vid).unitnumber()));
    }

    count_digits_for_allocating_space(unitnumber)
}

/// `DepotSortList` (`vehicle_gui.cpp`): sort depot vehicles by unit number.
fn depot_sort_list(list: &mut [VehicleID]) {
    if list.len() < 2 {
        return;
    }
    std_sort(list, |&a, &b| {
        vehicle_number_sorter(VehicleRef::get(a), VehicleRef::get(b))
    });
}

/// `TrainDepotMoveVehicle`: post `CMD_MOVE_RAIL_VEHICLE` for dropping `sel` onto `wagon` (or the
/// end of `head` when `wagon` is `None`).
fn train_depot_move_vehicle(wagon: Option<VehicleRef>, sel: VehicleID, head: Option<VehicleRef>) {
    let v = VehicleRef::get(sel);

    if Some(v) == wagon {
        return;
    }

    let wagon = if let Some(w) = wagon {
        let Some(prev) = w.previous() else {
            return;
        };
        Some(prev)
    } else {
        head.map(VehicleRef::last)
    };

    if wagon == Some(v) {
        return;
    }

    CmdMoveRailVehicle {
        src_veh: v.index(),
        dest_veh: wagon.map_or(VehicleID::Invalid, VehicleRef::index),
        move_chain: ctrl_pressed(),
    }
    .post_at(
        v.tile(),
        STR_ERROR_CAN_T_MOVE_VEHICLE,
        CommandCallback::NONE,
    );
}

/// `GetVehicleImageCellSize`: get the GUI cell size for a vehicle image.
///
/// Precondition: `image_type` is `EIT_IN_DEPOT` or `EIT_PURCHASE`.
#[expect(unsafe_code, reason = "reads the module's static cell-size tables")]
pub(crate) fn get_vehicle_image_cell_size(
    r#type: VehicleType,
    image_type: EngineImageType,
) -> VehicleCellSize {
    let idx = usize::from(r#type.to_underlying());
    match image_type {
        // SAFETY: The module's contract; `type` is a company-buildable vehicle type.
        EngineImageType::EIT_IN_DEPOT => unsafe { (*BASE_BLOCK_SIZES_DEPOT.get())[idx] },
        // SAFETY: As above.
        EngineImageType::EIT_PURCHASE => unsafe { (*BASE_BLOCK_SIZES_PURCHASE.get())[idx] },
        _ => not_reached(),
    }
}

/// `GetVehicleImageCellSize`, for `newgrf_debug_gui.cpp` (#1518).
///
/// # Safety
/// `out` is aligned and valid for writes.
#[expect(unsafe_code, reason = "a C ABI export that stores its result")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_vehicle_image_cell_size(
    r#type: VehicleType,
    image_type: EngineImageType,
    out: *mut VehicleCellSize,
) {
    let size = get_vehicle_image_cell_size(r#type, image_type);
    // SAFETY: The caller's contract.
    unsafe { out.write(size) };
}

/// `InitBlocksizeForVehicles`: compute the bounding box for all enabled engines of `type` and
/// `image_type`.
#[expect(
    unsafe_code,
    reason = "stores into the module's static cell-size tables"
)]
fn init_blocksize_for_vehicles(r#type: VehicleType, image_type: EngineImageType) {
    let mut max_extend_left = 0_i32;
    let mut max_extend_right = 0_i32;
    let mut max_height = 0_u32;

    for e in EngineRef::iterate_type(r#type) {
        if !is_enabled(e) {
            continue;
        }

        let sprite_size = get_engine_sprite_size_for_type(r#type, e.index(), image_type);
        if sprite_size.height > max_height {
            max_height = sprite_size.height;
        }
        if -sprite_size.xoffs > max_extend_left {
            max_extend_left = -sprite_size.xoffs;
        }
        let extend_right = sprite_size
            .width
            .cast_signed()
            .wrapping_add(sprite_size.xoffs);
        if extend_right > max_extend_right {
            max_extend_right = extend_right;
        }
    }

    let min_extend = scale_sprite_trad(16);
    let max_extend = scale_sprite_trad(98);
    let cell = VehicleCellSize {
        height: scale_sprite_trad(get_vehicle_height(r#type))
            .cast_unsigned()
            .max(max_height),
        extend_left: max_extend_left
            .clamp(min_extend, max_extend)
            .cast_unsigned(),
        extend_right: max_extend_right
            .clamp(min_extend, max_extend)
            .cast_unsigned(),
    };
    let idx = usize::from(r#type.to_underlying());

    match image_type {
        // SAFETY: The module's contract; `type` is below `VEH_COMPANY_END`.
        EngineImageType::EIT_IN_DEPOT => unsafe { (*BASE_BLOCK_SIZES_DEPOT.get())[idx] = cell },
        // SAFETY: As above.
        EngineImageType::EIT_PURCHASE => unsafe { (*BASE_BLOCK_SIZES_PURCHASE.get())[idx] = cell },
        _ => not_reached(),
    }
}

/// `InitDepotWindowBlockSizes`: set the size of the blocks in the window so we can be sure that
/// they are big enough for the vehicle sprites in the current game.
#[expect(unsafe_code, reason = "stores into the module's static")]
pub(crate) fn init_depot_window_block_sizes() {
    for raw in VehicleType::VEH_BEGIN.to_underlying()..VehicleType::VEH_COMPANY_END.to_underlying()
    {
        let vt = VehicleType::from_underlying(raw);
        init_blocksize_for_vehicles(vt, EngineImageType::EIT_IN_DEPOT);
        init_blocksize_for_vehicles(vt, EngineImageType::EIT_PURCHASE);
    }

    let mut consistent = TRAININFO_DEFAULT_VEHICLE_WIDTH;
    let mut first = true;
    for e in EngineRef::iterate_type(VehicleType::VEH_TRAIN) {
        if !is_enabled(e) {
            continue;
        }

        let mut w = TRAININFO_DEFAULT_VEHICLE_WIDTH;
        if let Some(grf_width) = e.traininfo_vehicle_width()
            && is_custom_vehicle_sprite_num(e.rail_veh_info().image_index())
        {
            w = grf_width;
            if w != VEHICLEINFO_FULL_VEHICLE_WIDTH {
                // Hopeless.
                // This is a NewGRF vehicle that uses TRAININFO_DEFAULT_VEHICLE_WIDTH.
                // If the vehicles are shorter than 8/8 we have fractional lengths, which are not
                // consistent after rounding.
                consistent = 0;
                break;
            }
        }

        if first {
            consistent = w;
            first = false;
        } else if w != consistent {
            consistent = 0;
            break;
        }
    }

    // SAFETY: The module's contract.
    unsafe { CONSISTENT_TRAIN_WIDTH.get().write(consistent) };
}

/// `DepotWindow`'s two vehicle lists, held in one [`WindowCell`].
#[derive(Default)]
struct DepotLists {
    vehicle_list: Vec<VehicleID>,
    wagon_list: Vec<VehicleID>,
}

/// `DepotWindow::GetDepotVehiclePtData`.
#[derive(Clone, Copy, Default)]
struct DepotVehiclePtData {
    head: Option<VehicleRef>,
    wagon: Option<VehicleRef>,
}

/// `DepotWindow::DepotGUIAction`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct DepotGUIAction(u8);

impl DepotGUIAction {
    const MODE_ERROR: Self = Self(0);
    const MODE_DRAG_VEHICLE: Self = Self(1);
    const MODE_SHOW_VEHICLE: Self = Self(2);
    const MODE_START_STOP: Self = Self(3);
}

/// `AllEqual`: checks if all elements of `vehicles` are equal with respect to `pred`,
/// testing adjacent pairs as `std::adjacent_find(..., std::not_fn(pred)) == end` does.
fn all_equal(vehicles: &[VehicleID], pred: impl Fn(VehicleRef, VehicleRef) -> bool) -> bool {
    vehicles
        .windows(2)
        .all(|pair| pred(VehicleRef::get(pair[0]), VehicleRef::get(pair[1])))
}

/// `DepotSellAllConfirmationCallback`: sell all vehicles in the depot if confirmed.
static DEPOT_SELL_ALL_CONFIRMATION_CALLBACK: QueryCallback = QueryCallback(|w, confirmed| {
    if confirmed {
        let tile = tile_of(w);
        let vehtype = w
            .with_state(|this: &DepotWindow| this.r#type)
            .expect("sell-all confirmation belongs to a DepotWindow");
        CmdDepotSellAllVehicles {
            tile,
            vehicle_type: vehtype,
        }
        .post(get_cmd_sell_all_veh_msg(vehtype), CommandCallback::NONE);
    }
});

/// `DepotWindow`: the window of a rail, road, or ship depot, or an aircraft hangar.
struct DepotWindow {
    sel: Cell<VehicleID>,
    /// Rail vehicle over which another one is dragged, `VehicleID::Invalid` if none.
    vehicle_over: Cell<VehicleID>,
    r#type: VehicleType,
    generate_list: Cell<bool>,
    check_unitnumber_digits: Cell<bool>,
    /// Index of the widget being hovered during drag/drop. `INVALID_WIDGET` if no drag is in
    /// progress.
    hovered_widget: Cell<WidgetID>,
    lists: WindowCell<DepotLists>,
    unitnumber_digits: Cell<u32>,
    /// Number of columns.
    num_columns: Cell<u32>,
    /// Width of length count, including separator.
    count_width: Cell<u32>,
    /// Width of unit number and flag, including separator.
    header_width: Cell<u32>,
    /// Size of start/stop flag.
    flag_size: Cell<Dimension>,
    /// Vehicle sprite cell size.
    cell_size: Cell<VehicleCellSize>,
    last_overlay_state: Cell<bool>,
}

impl DepotWindow {
    /// `new DepotWindow(desc, tile, type)`.
    fn open(desc: &'static RustWindowDesc, tile: TileIndex, r#type: VehicleType) -> WindowRef {
        native_assert!(is_company_buildable_vehicle_type(r#type)); // ensure that we make the call with a valid type

        new_window(
            desc,
            |_| Self {
                sel: Cell::new(VehicleID::Invalid),
                vehicle_over: Cell::new(VehicleID::Invalid),
                r#type,
                generate_list: Cell::new(true),
                check_unitnumber_digits: Cell::new(true),
                hovered_widget: Cell::new(INVALID_WIDGET),
                lists: WindowCell::new(DepotLists::default()),
                unitnumber_digits: Cell::new(2),
                num_columns: Cell::new(1),
                count_width: Cell::new(0),
                header_width: Cell::new(0),
                flag_size: Cell::new(Dimension::default()),
                cell_size: Cell::new(ZERO_CELL_SIZE),
                last_overlay_state: Cell::new(false),
            },
            |this, w| {
                w.create_nested_tree();
                // Don't show 'rename button' of aircraft hangar
                w.set_displayed_plane(
                    WID_D_SHOW_RENAME,
                    if r#type == VehicleType::VEH_AIRCRAFT {
                        SZSP_NONE
                    } else {
                        0
                    },
                );
                // Only train depots have a horizontal scrollbar and a 'sell chain' button
                if r#type == VehicleType::VEH_TRAIN {
                    w.core_widget(WID_D_MATRIX).set_matrix_dimension(Dimension {
                        width: 1,
                        height: 0, // auto-scale
                    });
                }
                w.set_displayed_plane(
                    WID_D_SHOW_H_SCROLL,
                    if r#type == VehicleType::VEH_TRAIN {
                        0
                    } else {
                        SZSP_HORIZONTAL
                    },
                );
                w.set_displayed_plane(
                    WID_D_SHOW_SELL_CHAIN,
                    if r#type == VehicleType::VEH_TRAIN {
                        0
                    } else {
                        SZSP_NONE
                    },
                );
                this.setup_widget_data(w, r#type);
                w.finish_init_nested(WindowNumber::from(tile));

                w.set_owner(World::new(shared()).owner(tile));
                order_backup_reset(TileIndex::INVALID_TILE, true);
            },
        )
    }

    /// `GetDestinationIndex`: gets the `DepotID` of the current window. In the case of airports,
    /// this is the station ID.
    fn get_destination_index(w: WindowRef) -> DestinationID {
        World::new(shared()).get_depot_destination_index(tile_of(w))
    }

    /// `CountDraggedLength`: count the dragged selection length if appropriate for the provided
    /// train. This ignores potential changes in length due to callback returning different results.
    fn count_dragged_length(&self, t: VehicleRef) -> u32 {
        let sel = self.sel.get();
        // Nothing is selected to add.
        if sel == VehicleID::Invalid {
            return 0;
        }

        // Test if the dragged selection applies to this train.
        let vehicle_over = self.vehicle_over.get();
        let mut add_dragged = false;
        let mut u = Some(t);
        while let Some(v) = u {
            if v.index() == sel {
                return 0; // Selection is part of this train, so doesn't increase its length.
            }
            if v.index() == vehicle_over {
                add_dragged = true;
            }
            u = v.next();
        }

        if !add_dragged {
            return 0;
        }

        // Sum the length of the dragged selection.
        let vehchain = cursor().vehchain.get();
        let mut length = 0_u32;
        let mut u = Some(VehicleRef::get(sel));
        while let Some(v) = u {
            length =
                length.wrapping_add(u32::from(v.get_ground_vehicle_cache().cached_veh_length()));
            u = if vehchain {
                v.next()
            } else if v.has_articulated_part() {
                v.get_next_articulated_part()
            } else {
                None
            };
        }

        length
    }

    /// `DrawVehicleInDepot`: draw a vehicle in the depot window in the box `r`.
    fn draw_vehicle_in_depot(&self, w: WindowRef, v: VehicleRef, r: Rect) {
        let mut free_wagon = false;

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let dims = widget_dimensions();
        // Rect for text elements, horizontal is already applied.
        let text = r.shrink_across(RectPadding::ZERO, dims.matrix);
        // Rect for vehicle images
        let image = r
            .indent(self.header_width.get().cast_signed(), rtl)
            .indent(self.count_width.get().cast_signed(), !rtl);

        match v.r#type() {
            VehicleType::VEH_TRAIN => {
                free_wagon = is_free_wagon(v.subtype());

                let consistent = consistent_train_width();
                let x_space = if free_wagon {
                    let width = if consistent != 0 {
                        consistent
                    } else {
                        TRAININFO_DEFAULT_VEHICLE_WIDTH
                    };
                    scale_sprite_trad(width.cast_signed())
                } else {
                    0
                };

                let skip = if free_wagon {
                    0
                } else {
                    w.scrollbar(WID_D_H_SCROLL).pos()
                };
                draw_vehicle_image(
                    &VehicleDraw {
                        v,
                        r: image.indent(x_space, rtl),
                        selection: self.sel.get(),
                        image_type: EngineImageType::EIT_IN_DEPOT,
                        skip,
                    },
                    self.vehicle_over.get(),
                );

                // Length of consist in tiles with 1 fractional digit (rounded up)
                let length = u32::from(v.get_ground_vehicle_cache().cached_total_length())
                    .wrapping_add(self.count_dragged_length(v));
                let count = text.with_width(
                    self.count_width
                        .get()
                        .cast_signed()
                        .wrapping_sub(dims.hsep_normal),
                    !rtl,
                );
                let count_text = get_string(
                    STR_JUST_DECIMAL,
                    [
                        integer(ceil_div(length.wrapping_mul(10), TILE_SIZE)),
                        integer(1_u32),
                    ],
                );
                draw_string(
                    count.left,
                    count.right,
                    count.bottom - get_height(FontSize::FS_SMALL) + 1,
                    &count_text,
                    TextStyle {
                        colour: TextColour::TC_BLACK,
                        align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
                        underline: false,
                        fontsize: FontSize::FS_SMALL,
                    },
                ); // Draw the counter
            }

            VehicleType::VEH_ROAD | VehicleType::VEH_SHIP | VehicleType::VEH_AIRCRAFT => {
                draw_vehicle_image(
                    &VehicleDraw {
                        v,
                        r: image,
                        selection: self.sel.get(),
                        image_type: EngineImageType::EIT_IN_DEPOT,
                        skip: 0,
                    },
                    VehicleID::Invalid,
                );
            }
            _ => not_reached(),
        }

        // Arrange unitnumber and flag horizontally for ground vehicles,
        // and vertically for ships and aircraft.
        self.draw_vehicle_header(v, r, text, rtl, free_wagon);
    }

    /// Draw the flag and unit number (or "No engine" label) beside a vehicle in the depot box.
    fn draw_vehicle_header(&self, v: VehicleRef, r: Rect, text: Rect, rtl: bool, free_wagon: bool) {
        let dims = widget_dimensions();
        let (diff_x, diff_y) = if v.is_ground_vehicle() {
            // Arrange unitnumber and flag horizontally
            (
                self.flag_size
                    .get()
                    .width
                    .cast_signed()
                    .wrapping_add(dims.hsep_normal),
                i32::from(dims.matrix.top),
            )
        } else {
            // Arrange unitnumber and flag vertically
            (
                0,
                i32::from(dims.matrix.top)
                    .wrapping_add(get_height(FontSize::FS_NORMAL))
                    .wrapping_add(dims.vsep_normal),
            )
        };

        let text = text
            .with_width(
                self.header_width
                    .get()
                    .cast_signed()
                    .wrapping_sub(dims.hsep_normal),
                rtl,
            )
            .with_height(get_height(FontSize::FS_NORMAL), false)
            .indent(diff_x, rtl);
        if free_wagon {
            draw_string_in(
                text,
                &get_string(STR_DEPOT_NO_ENGINE, []),
                TextStyle {
                    colour: TextColour::TC_FROMSTRING,
                    ..TextStyle::DEFAULT
                },
            );
        } else {
            let flag = r
                .with_width(self.flag_size.get().width.cast_signed(), rtl)
                .with_height(self.flag_size.get().height.cast_signed(), false)
                .translate(0, diff_y);
            let sprite = if v.vehstatus().test(VehState::Stopped) {
                SPR_FLAG_VEH_STOPPED
            } else {
                SPR_FLAG_VEH_RUNNING
            };
            draw_sprite_ignore_padding(sprite, PAL_NONE, flag, StringAlignment::SA_CENTER);

            let colour = if v
                .max_age()
                .base()
                .wrapping_sub(CalendarTime::DAYS_IN_LEAP_YEAR)
                >= v.age().base()
            {
                TextColour::TC_BLACK
            } else {
                TextColour::TC_RED
            };
            draw_string_in(
                text,
                &get_string(STR_JUST_COMMA, [integer(v.unitnumber())]),
                TextStyle {
                    colour,
                    ..TextStyle::DEFAULT
                },
            );
        }
    }

    /// Classify a click inside the header area (`xm <= self.header_width`) of a depot cell.
    fn hit_test_header(&self, wagon: bool, xm: u32, ym: u32) -> DepotGUIAction {
        match self.r#type {
            VehicleType::VEH_TRAIN => {
                if wagon {
                    return DepotGUIAction::MODE_ERROR;
                }
                if xm <= self.flag_size.get().width {
                    return DepotGUIAction::MODE_START_STOP;
                }
            }
            VehicleType::VEH_ROAD => {
                if xm <= self.flag_size.get().width {
                    return DepotGUIAction::MODE_START_STOP;
                }
            }
            VehicleType::VEH_SHIP | VehicleType::VEH_AIRCRAFT => {
                let threshold = get_height(FontSize::FS_NORMAL)
                    .wrapping_add(widget_dimensions().vsep_normal)
                    .cast_unsigned();
                if xm <= self.flag_size.get().width && ym >= threshold {
                    return DepotGUIAction::MODE_START_STOP;
                }
            }
            _ => not_reached(),
        }
        DepotGUIAction::MODE_SHOW_VEHICLE
    }

    /// `GetVehicleFromDepotWndPt`: hit-test a point inside the depot matrix.
    fn get_vehicle_from_depot_wnd_pt(
        &self,
        w: WindowRef,
        mut x: i32,
        y: i32,
    ) -> (DepotGUIAction, Option<VehicleRef>, DepotVehiclePtData) {
        self.refresh_vehicle_list(w);

        let matrix_widget = w.core_widget(WID_D_MATRIX);
        // Make X relative to widget. Y is left alone for GetScrolledRowFromWidget().
        x = x.wrapping_sub(matrix_widget.pos_x());
        // In case of RTL the widgets are swapped as a whole
        if current_text_dir() == TextDirection::TD_RTL {
            x = matrix_widget.current_x().cast_signed().wrapping_sub(x);
        }

        let none = (
            DepotGUIAction::MODE_ERROR,
            None,
            DepotVehiclePtData::default(),
        );
        let resize = w.resize();
        let (xt, xm) = if self.r#type == VehicleType::VEH_TRAIN {
            (0_u32, x.cast_unsigned())
        } else {
            let xt = x.cast_unsigned() / resize.step_width;
            let xm = x.cast_unsigned() % resize.step_width;
            if xt >= self.num_columns.get() {
                return none;
            }
            (xt, xm)
        };
        let ym = y.wrapping_sub(matrix_widget.pos_y()).cast_unsigned() % resize.step_height;

        let row =
            w.scrollbar(WID_D_V_SCROLL)
                .get_scrolled_row_from_widget(y, w, WID_D_MATRIX, 0, -1);
        let pos = row
            .cast_unsigned()
            .wrapping_mul(self.num_columns.get())
            .wrapping_add(xt);

        let lookup = self.lists.with(|lists| {
            let total = lists.vehicle_list.len() + lists.wagon_list.len();
            if row == i32::MAX || total <= pos as usize {
                None
            } else if (pos as usize) < lists.vehicle_list.len() {
                Some((lists.vehicle_list[pos as usize], false))
            } else {
                Some((
                    lists.wagon_list[pos as usize - lists.vehicle_list.len()],
                    true,
                ))
            }
        });

        let Some((veh_id, wagon)) = lookup else {
            // Clicking on 'line' / 'block' without a vehicle
            if self.r#type == VehicleType::VEH_TRAIN {
                // End the dragging
                return (
                    DepotGUIAction::MODE_DRAG_VEHICLE,
                    None,
                    DepotVehiclePtData::default(),
                );
            }
            return none; // empty block, so no vehicle is selected
        };

        let veh = VehicleRef::get(veh_id);
        if wagon {
            // free wagons don't have an initial loco.
            x = x.wrapping_sub(scale_sprite_trad(
                VEHICLEINFO_FULL_VEHICLE_WIDTH.cast_signed(),
            ));
        } else if self.r#type == VehicleType::VEH_TRAIN {
            // Skip vehicles that are scrolled off the list
            x = x.wrapping_add(w.scrollbar(WID_D_H_SCROLL).pos());
        }

        let mut d = DepotVehiclePtData::default();
        if self.r#type == VehicleType::VEH_TRAIN {
            train::Handle::assert_from(|| veh.r#type());
            d.head = Some(veh);
            d.wagon = Some(veh);
        }

        if xm <= self.header_width.get() {
            return (self.hit_test_header(wagon, xm, ym), Some(veh), d);
        }

        if self.r#type != VehicleType::VEH_TRAIN {
            return (DepotGUIAction::MODE_DRAG_VEHICLE, Some(veh), d);
        }

        // Clicking on the counter
        if xm
            >= matrix_widget
                .current_x()
                .wrapping_sub(self.count_width.get())
        {
            let mode = if wagon {
                DepotGUIAction::MODE_ERROR
            } else {
                DepotGUIAction::MODE_SHOW_VEHICLE
            };
            return (mode, Some(veh), d);
        }

        // Account for the header
        x = x.wrapping_sub(self.header_width.get().cast_signed());

        // find the vehicle in this row that was clicked
        let mut cur = Some(veh);
        while let Some(u) = cur {
            x = x.wrapping_sub(train::get_display_image_width(u, None));
            if x < 0 {
                break;
            }
            cur = u.next();
        }

        d.wagon = cur.map(VehicleRef::first_engine_part);

        (DepotGUIAction::MODE_DRAG_VEHICLE, Some(veh), d)
    }

    /// `DepotClick`: handle click in the depot matrix.
    fn depot_click(&self, w: WindowRef, x: i32, y: i32) {
        let (mode, mut v, gdvp) = self.get_vehicle_from_depot_wnd_pt(w, x, y);

        if self.r#type == VehicleType::VEH_TRAIN {
            v = gdvp.wagon;
        }

        match mode {
            DepotGUIAction::MODE_ERROR => {} // invalid

            DepotGUIAction::MODE_DRAG_VEHICLE => {
                // start dragging of vehicle
                if let Some(veh) = v
                    && vehicle_clicked(veh)
                {
                    return;
                }

                let sel = self.sel.get();

                if self.r#type == VehicleType::VEH_TRAIN && sel != VehicleID::Invalid {
                    self.sel.set(VehicleID::Invalid);
                    train_depot_move_vehicle(v, sel, gdvp.head);
                } else if let Some(veh) = v {
                    set_object_to_place_wnd(SPR_CURSOR_MOUSE, PAL_NONE, HighLightStyle::HT_DRAG, w);
                    set_mouse_cursor_vehicle(veh, EngineImageType::EIT_IN_DEPOT);
                    cursor().vehchain.set(ctrl_pressed());

                    self.sel.set(veh.index());
                    w.set_dirty();
                }
            }

            DepotGUIAction::MODE_SHOW_VEHICLE => {
                // show info window
                show_vehicle_view_window(v.expect("MODE_SHOW_VEHICLE always yields a vehicle"));
            }

            DepotGUIAction::MODE_START_STOP => {
                // click start/stop flag
                start_stop_vehicle(v.expect("MODE_START_STOP always yields a vehicle"), false);
            }

            _ => not_reached(),
        }
    }

    /// `SetupWidgetData`: set up vehicle-specific widgets (mainly sprites and strings).
    ///
    /// Only use this function if the widget is used for several vehicle types and each has
    /// different text/sprites. If the widget is only used for a single vehicle type, or the same
    /// text/sprites are used every time, use the nested widget array to initialize the widget.
    fn setup_widget_data(&self, w: WindowRef, r#type: VehicleType) {
        w.core_widget(WID_D_STOP_ALL)
            .set_tool_tip(for_type(STR_DEPOT_MASS_STOP_DEPOT_TRAIN_TOOLTIP, r#type));
        w.core_widget(WID_D_START_ALL)
            .set_tool_tip(for_type(STR_DEPOT_MASS_START_DEPOT_TRAIN_TOOLTIP, r#type));
        w.core_widget(WID_D_SELL)
            .set_tool_tip(for_type(STR_DEPOT_TRAIN_SELL_TOOLTIP, r#type));
        w.core_widget(WID_D_SELL_ALL)
            .set_tool_tip(for_type(STR_DEPOT_SELL_ALL_BUTTON_TRAIN_TOOLTIP, r#type));

        let build = w.core_widget(WID_D_BUILD);
        build.set_string(for_type(STR_DEPOT_TRAIN_NEW_VEHICLES_BUTTON, r#type));
        build.set_tool_tip(for_type(STR_DEPOT_TRAIN_NEW_VEHICLES_TOOLTIP, r#type));
        let clone = w.core_widget(WID_D_CLONE);
        clone.set_string(for_type(STR_DEPOT_CLONE_TRAIN, r#type));
        clone.set_tool_tip(for_type(STR_DEPOT_CLONE_TRAIN_DEPOT_TOOLTIP, r#type));

        w.core_widget(WID_D_LOCATION)
            .set_tool_tip(for_type(STR_DEPOT_TRAIN_LOCATION_TOOLTIP, r#type));
        w.core_widget(WID_D_VEHICLE_LIST)
            .set_tool_tip(for_type(STR_DEPOT_VEHICLE_ORDER_LIST_TRAIN_TOOLTIP, r#type));
        w.core_widget(WID_D_AUTOREPLACE)
            .set_tool_tip(for_type(STR_DEPOT_AUTOREPLACE_TRAIN_TOOLTIP, r#type));
        w.core_widget(WID_D_MATRIX)
            .set_tool_tip(for_type(STR_DEPOT_TRAIN_LIST_TOOLTIP, self.r#type));

        let (list_str, sell_spr, sell_all_spr, replace_spr) = match r#type {
            VehicleType::VEH_TRAIN => (
                STR_TRAIN,
                SPR_SELL_TRAIN,
                SPR_SELL_ALL_TRAIN,
                SPR_REPLACE_TRAIN,
            ),
            VehicleType::VEH_ROAD => (
                STR_LORRY,
                SPR_SELL_ROADVEH,
                SPR_SELL_ALL_ROADVEH,
                SPR_REPLACE_ROADVEH,
            ),
            VehicleType::VEH_SHIP => (STR_SHIP, SPR_SELL_SHIP, SPR_SELL_ALL_SHIP, SPR_REPLACE_SHIP),
            VehicleType::VEH_AIRCRAFT => (
                STR_PLANE,
                SPR_SELL_AIRCRAFT,
                SPR_SELL_ALL_AIRCRAFT,
                SPR_REPLACE_AIRCRAFT,
            ),
            _ => not_reached(),
        };

        w.core_widget(WID_D_VEHICLE_LIST).set_string(list_str);
        // Sprites
        w.core_widget(WID_D_SELL).set_sprite(sell_spr);
        w.core_widget(WID_D_SELL_ALL).set_sprite(sell_all_spr);
        w.core_widget(WID_D_AUTOREPLACE).set_sprite(replace_spr);
    }

    /// `RefreshVehicleList`: rebuild and sort the depot's vehicle and wagon lists if invalidated.
    fn refresh_vehicle_list(&self, w: WindowRef) {
        if self.generate_list.get() {
            let tile = tile_of(w);
            self.lists.with_mut(|lists| {
                // Generate the vehicle list
                // It's ok to use the wagon pointers for non-trains as they will be ignored
                build_depot_vehicle_list(
                    self.r#type,
                    tile,
                    &mut lists.vehicle_list,
                    Some(&mut lists.wagon_list),
                    false,
                );
                depot_sort_list(&mut lists.vehicle_list);
            });
            self.generate_list.set(false);
            self.check_unitnumber_digits.set(true);
        }
    }

    /// Toggle the clone-vehicle mouse tool on `WID_D_CLONE`.
    fn toggle_clone_tool(&self, w: WindowRef) {
        w.set_widget_dirty(WID_D_CLONE);
        w.toggle_widget_lowered_state(WID_D_CLONE);

        if w.is_widget_lowered(WID_D_CLONE) {
            const CLONE_ICONS: [CursorID; VEHICLE_TYPES] = [
                SPR_CURSOR_CLONE_TRAIN,
                SPR_CURSOR_CLONE_ROADVEH,
                SPR_CURSOR_CLONE_SHIP,
                SPR_CURSOR_CLONE_AIRPLANE,
            ];

            set_object_to_place_wnd(
                CLONE_ICONS[usize::from(self.r#type.to_underlying())],
                PAL_NONE,
                HighLightStyle::HT_VEHICLE,
                w,
            );
        } else {
            reset_object_to_place();
        }
        snd_click_beep();
    }

    /// Open the depot-rename query string window for `tile`.
    fn open_rename_query(&self, w: WindowRef, tile: TileIndex) {
        let depot_id = DepotRef::get_by_tile(shared(), tile).index();
        let name = get_string(
            STR_DEPOT_NAME,
            [
                integer(self.r#type.to_underlying()),
                integer(depot_id.base()),
            ],
        );
        let max_chars =
            u32::try_from(MAX_LENGTH_DEPOT_NAME_CHARS).expect("depot name limit fits in u32");
        show_query_string(
            &name,
            STR_DEPOT_RENAME_DEPOT_CAPTION,
            max_chars,
            w,
            CharSetFilter::CS_ALPHANUMERAL,
            QueryStringFlags::EMPTY
                .set(QueryStringFlag::EnableDefault)
                .set(QueryStringFlag::LengthIsInChars),
        );
    }

    /// Show an informational cloning error for a vehicle list click.
    fn show_list_clone_error(vehicle_type: VehicleType, detail: StringID) {
        show_error_message(
            WarningLevel::WL_INFO,
            ErrorMessageData {
                is_critical: false,
                summary_msg: get_encoded_string(
                    for_type(STR_ERROR_CAN_T_BUY_TRAIN, vehicle_type),
                    &[],
                ),
                detailed_msg: get_encoded_string(detail, &[]),
                extra_msg: EncodedString::default(),
                position: Point { x: 0, y: 0 },
                company: CompanyID::Invalid,
            },
        );
    }
}

impl WindowHandler for DepotWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        close_window_by_id(WindowClass::WC_BUILD_VEHICLE, w.window_number(), true, 0);
        close_window_by_id(
            get_window_class_for_vehicle_type(self.r#type),
            VehicleListIdentifier {
                r#type: VehicleListType::VL_DEPOT_LIST,
                vtype: self.r#type,
                company: w.owner(),
                index: u32::from(Self::get_destination_index(w).base()),
            }
            .to_window_number(),
            false,
            0,
        );
        order_backup_reset(tile_of(w), true);
        w.base_close();
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_D_MATRIX {
            return;
        }

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let dims = widget_dimensions();

        // Set the row and number of boxes in each row based on the number of boxes drawn in the matrix
        let wid = w.core_widget(WID_D_MATRIX);
        let resize = w.resize();
        let num_columns = self.num_columns.get();

        // Set up rect for each cell
        let mut ir = r.with_height(resize.step_height.cast_signed(), false);
        if num_columns != 1 {
            ir = ir.with_width(resize.step_width.cast_signed(), rtl);
        }
        ir = ir.shrink_across(dims.framerect, RectPadding::ZERO);

        // Draw vertical separators at whole tiles.
        // This only works in two cases:
        //  - All vehicles use VEHICLEINFO_FULL_VEHICLE_WIDTH as reference width.
        //  - All vehicles are 8/8. This cannot be checked for NewGRF, so instead we check for "all vehicles are original vehicles".
        let consistent = consistent_train_width();
        if self.r#type == VehicleType::VEH_TRAIN && consistent != 0 {
            let line_w = scale_sprite_trad(2_i32.wrapping_mul(consistent.cast_signed()));
            let col = get_colour_gradient(wid.colour(), ColourShade::SHADE_NORMAL);
            let image = ir
                .indent(self.header_width.get().cast_signed(), rtl)
                .indent(self.count_width.get().cast_signed(), !rtl);
            let first_line = line_w.wrapping_add((-w.scrollbar(WID_D_H_SCROLL).pos()) % line_w);
            if rtl {
                let mut x = image.right.wrapping_sub(first_line);
                while x >= image.left {
                    gfx_draw_line(
                        x,
                        r.top,
                        x,
                        r.bottom,
                        col,
                        scale_gui_trad(1),
                        scale_gui_trad(3),
                    );
                    x = x.wrapping_sub(line_w);
                }
            } else {
                let mut x = image.left.wrapping_add(first_line);
                while x <= image.right {
                    gfx_draw_line(
                        x,
                        r.top,
                        x,
                        r.bottom,
                        col,
                        scale_gui_trad(1),
                        scale_gui_trad(3),
                    );
                    x = x.wrapping_add(line_w);
                }
            }
        }

        let rows_in_display = wid.current_y() / wid.resize_y();
        let vpos = w.scrollbar(WID_D_V_SCROLL).pos().cast_unsigned();
        let start = vpos.wrapping_mul(num_columns);
        let page = rows_in_display.wrapping_mul(num_columns);

        self.lists.with(|lists| {
            let mut num = start;
            let maxval = lists
                .vehicle_list
                .len()
                .min(start.wrapping_add(page) as usize);
            while (num as usize) < maxval {
                // Draw the rows
                let mut cell = ir; // Keep track of horizontal cells
                let mut i = 0_u32;
                while i < num_columns && (num as usize) < maxval {
                    // Draw all vehicles in the current row
                    let v = VehicleRef::get(lists.vehicle_list[num as usize]);
                    self.draw_vehicle_in_depot(w, v, cell);
                    let dx = if rtl {
                        resize.step_width.cast_signed().wrapping_neg()
                    } else {
                        resize.step_width.cast_signed()
                    };
                    cell = cell.translate(dx, 0);
                    i += 1;
                    num += 1;
                }
                ir = ir.translate(0, resize.step_height.cast_signed());
            }

            let maxval = (lists.vehicle_list.len() + lists.wagon_list.len())
                .min(start.wrapping_add(page) as usize);

            // Draw the train wagons without an engine in front.
            while (num as usize) < maxval {
                let v = VehicleRef::get(lists.wagon_list[num as usize - lists.vehicle_list.len()]);
                self.draw_vehicle_in_depot(w, v, ir);
                num += 1;
                ir = ir.translate(0, resize.step_height.cast_signed());
            }
        });
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_D_CAPTION {
            return get_string(
                STR_DEPOT_CAPTION,
                [
                    integer(self.r#type.to_underlying()),
                    integer(Self::get_destination_index(w).base()),
                ],
            );
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn on_init(&self, _w: WindowRef) {
        self.cell_size.set(get_vehicle_image_cell_size(
            self.r#type,
            EngineImageType::EIT_IN_DEPOT,
        ));
        self.flag_size.set(maxdim(
            get_scaled_sprite_size(SPR_FLAG_VEH_STOPPED),
            get_scaled_sprite_size(SPR_FLAG_VEH_RUNNING),
        ));
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_D_MATRIX {
            return;
        }

        let dims = widget_dimensions();
        let hsep = dims.hsep_normal.cast_unsigned();
        let vsep = dims.vsep_normal.cast_unsigned();

        if self.r#type == VehicleType::VEH_TRAIN {
            let max_text = get_string(
                STR_JUST_DECIMAL,
                [
                    integer(get_param_max_value(1000, 0, FontSize::FS_SMALL)),
                    integer(1_u32),
                ],
            );
            self.count_width.set(
                get_string_bounding_box(&max_text, FontSize::FS_SMALL)
                    .width
                    .wrapping_add(hsep),
            );
        } else {
            self.count_width.set(0);
        }

        let unumber_text = get_string(
            STR_JUST_COMMA,
            [integer(get_param_max_digits(
                self.unitnumber_digits.get(),
                FontSize::FS_NORMAL,
            ))],
        );
        let unumber = get_string_bounding_box(&unumber_text, FontSize::FS_NORMAL);

        let flag_size = self.flag_size.get();
        let min_height =
            if self.r#type == VehicleType::VEH_TRAIN || self.r#type == VehicleType::VEH_ROAD {
                self.header_width.set(
                    unumber
                        .width
                        .wrapping_add(hsep)
                        .wrapping_add(flag_size.width)
                        .wrapping_add(hsep),
                );
                unumber.height.max(flag_size.height)
            } else {
                self.header_width
                    .set(unumber.width.max(flag_size.width).wrapping_add(hsep));
                unumber
                    .height
                    .wrapping_add(vsep)
                    .wrapping_add(flag_size.height)
            };
        let base_width = self
            .count_width
            .get()
            .wrapping_add(self.header_width.get())
            .wrapping_add(size.padding.width);

        let cell_size = self.cell_size.get();
        size.resize.height = cell_size
            .height
            .max(min_height.wrapping_add(size.padding.height));
        if self.r#type == VehicleType::VEH_TRAIN {
            size.resize.width = 1;
            size.size.width =
                base_width.wrapping_add(2_u32.wrapping_mul(scale_sprite_trad(29).cast_unsigned())); // about 2 parts
            size.size.height = size.resize.height.wrapping_mul(6);
        } else {
            size.resize.width = base_width
                .wrapping_add(cell_size.extend_left)
                .wrapping_add(cell_size.extend_right);
            let factor = if self.r#type == VehicleType::VEH_ROAD {
                5
            } else {
                3
            };
            size.size.width = size.resize.width.wrapping_mul(factor);
            size.size.height = size.resize.height.wrapping_mul(factor);
        }
        size.fill.width = size.resize.width;
        size.fill.height = size.resize.height;
    }

    fn on_invalidate_data(&self, _w: WindowRef, _data: i32, _gui_scope: bool) {
        self.generate_list.set(true);
    }

    fn on_paint(&self, w: WindowRef) {
        self.refresh_vehicle_list(w);

        if self.check_unitnumber_digits.get() {
            self.check_unitnumber_digits.set(false);
            let new_unitnumber_digits = self
                .lists
                .with(|lists| get_unit_number_digits(&lists.vehicle_list));
            // Only increase the size; do not decrease to prevent constant changes
            if self.unitnumber_digits.get() < new_unitnumber_digits {
                self.unitnumber_digits.set(new_unitnumber_digits);
                w.re_init(0, 0, false);
            }
        }

        // determine amount of items for scroller
        self.lists.with(|lists| {
            if self.r#type == VehicleType::VEH_TRAIN {
                let mut max_width =
                    scale_sprite_trad(VEHICLEINFO_FULL_VEHICLE_WIDTH.cast_signed()).cast_unsigned();
                for &vid in &lists.vehicle_list {
                    let mut width = 0_u32;
                    let head = VehicleRef::get(vid);
                    train::Handle::assert_from(|| head.r#type());
                    let mut v = Some(head);
                    while let Some(u) = v {
                        width = width
                            .wrapping_add(train::get_display_image_width(u, None).cast_unsigned());
                        v = u.next();
                    }
                    max_width = max_width.max(width);
                }
                // Always have 1 empty row, so people can change the setting of the train
                w.scrollbar(WID_D_V_SCROLL)
                    .set_count(lists.vehicle_list.len() + lists.wagon_list.len() + 1);
                // Always make it longer than the longest train, so you can attach vehicles at the
                // end, and also see the next vertical tile separator line
                let extra = scale_sprite_trad(
                    2_i32
                        .wrapping_mul(VEHICLEINFO_FULL_VEHICLE_WIDTH.cast_signed())
                        .wrapping_add(1),
                )
                .cast_unsigned();
                w.scrollbar(WID_D_H_SCROLL)
                    .set_count(max_width.wrapping_add(extra) as usize);
            } else {
                let count =
                    u32::try_from(lists.vehicle_list.len()).expect("vehicle count fits in u32");
                let rows = ceil_div(count, self.num_columns.get());
                w.scrollbar(WID_D_V_SCROLL).set_count(rows as usize);
            }
        });

        // Setup disabled buttons.
        let tile = tile_of(w);
        w.set_widgets_disabled_state(
            !World::new(shared()).is_tile_owner(tile, local_company(shared())),
            &[
                WID_D_STOP_ALL,
                WID_D_START_ALL,
                WID_D_SELL,
                WID_D_SELL_CHAIN,
                WID_D_SELL_ALL,
                WID_D_BUILD,
                WID_D_CLONE,
                WID_D_RENAME,
                WID_D_AUTOREPLACE,
            ],
        );

        w.draw_widgets();
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        let tile = tile_of(w);
        match widget {
            WID_D_MATRIX => {
                // List
                self.depot_click(w, pt.x, pt.y);
            }

            WID_D_BUILD => {
                // Build vehicle
                reset_object_to_place();
                show_build_vehicle_window(tile, self.r#type);
            }

            WID_D_CLONE => {
                // Clone button
                self.toggle_clone_tool(w);
            }

            WID_D_LOCATION => {
                if ctrl_pressed() {
                    show_extra_viewport_window(tile);
                } else {
                    scroll_main_window_to_tile(tile, false);
                }
            }

            WID_D_RENAME => {
                // Rename button
                self.open_rename_query(w, tile);
            }

            WID_D_STOP_ALL | WID_D_START_ALL => {
                let vli = VehicleListIdentifier {
                    r#type: VehicleListType::VL_DEPOT_LIST,
                    vtype: self.r#type,
                    company: w.owner(),
                    index: 0,
                };
                CmdMassStartStopVehicle {
                    tile,
                    do_start: widget == WID_D_START_ALL,
                    vehicle_list_window: false,
                    vli,
                }
                .post(StringID::from_base(0), CommandCallback::NONE);
            }

            WID_D_SELL_ALL => {
                // Only open the confirmation window if there are anything to sell
                let has_vehicles = self
                    .lists
                    .with(|lists| !lists.vehicle_list.is_empty() || !lists.wagon_list.is_empty());
                if has_vehicles {
                    show_query(
                        get_encoded_string(
                            STR_DEPOT_CAPTION,
                            &[
                                integer(self.r#type.to_underlying()),
                                integer(Self::get_destination_index(w).base()),
                            ],
                        ),
                        get_encoded_string(STR_DEPOT_SELL_CONFIRMATION_TEXT, &[]),
                        Some(w),
                        Some(QueryCallbackProc::Rust(
                            &DEPOT_SELL_ALL_CONFIRMATION_CALLBACK,
                        )),
                        false,
                    );
                }
            }

            WID_D_VEHICLE_LIST => {
                show_vehicle_list_window_of_depot(
                    World::new(shared()).owner(tile),
                    self.r#type,
                    tile,
                );
            }

            WID_D_AUTOREPLACE => {
                CmdDepotMassAutoReplace {
                    tile,
                    vehicle_type: self.r#type,
                }
                .post(
                    get_cmd_autoreplace_veh_msg(self.r#type),
                    CommandCallback::NONE,
                );
            }

            _ => {}
        }
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(text) = str else {
            return;
        };

        // Do depot renaming
        CmdRenameDepot {
            depot_id: Self::get_destination_index(w).to_depot_id(),
            text,
        }
        .post(STR_ERROR_CAN_T_RENAME_DEPOT, CommandCallback::NONE);
    }

    fn on_right_click(&self, w: WindowRef, pt: Point, widget: WidgetID) -> bool {
        if widget != WID_D_MATRIX {
            return false;
        }

        let (mode, mut v, gdvp) = self.get_vehicle_from_depot_wnd_pt(w, pt.x, pt.y);

        if self.r#type == VehicleType::VEH_TRAIN {
            v = gdvp.wagon;
        }

        let Some(v) = v else {
            return false;
        };
        if mode != DepotGUIAction::MODE_DRAG_VEHICLE {
            return false;
        }

        let mut capacity = EMPTY_CARGO_ARRAY;
        let mut loaded = EMPTY_CARGO_ARRAY;

        // Display info for single (articulated) vehicle, or for whole chain starting with selected vehicle
        let whole_chain = self.r#type == VehicleType::VEH_TRAIN && ctrl_pressed();

        // loop through vehicle chain and collect cargoes
        let mut num = 0_u32;
        let mut cur = Some(v);
        while let Some(u) = cur {
            if u.cargo_cap() > 0 && u.cargo_type() < CargoType::NUM_CARGO {
                let idx = usize::from(u.cargo_type().base());
                capacity[idx] = capacity[idx].wrapping_add(u32::from(u.cargo_cap()));
                loaded[idx] = loaded[idx].wrapping_add(u.cargo_stored_count());
            }

            if u.r#type() == VehicleType::VEH_TRAIN && !u.has_articulated_part() {
                num += 1;
                if !whole_chain {
                    break;
                }
            }

            cur = u.next();
        }

        // Build tooltipstring
        let mut details = take_details();
        details.clear();

        for cs in iterate_sorted_cargo_specs() {
            let cargo_type = cs.index();
            let idx = usize::from(cargo_type.base());
            if capacity[idx] == 0 {
                continue;
            }

            append_get_string(
                &mut details,
                STR_DEPOT_VEHICLE_TOOLTIP_CARGO,
                [
                    integer(cargo_type.base()),
                    integer(loaded[idx]),
                    integer(cargo_type.base()),
                    integer(capacity[idx]),
                ],
            );
        }

        let tip = if whole_chain {
            get_encoded_string(
                STR_DEPOT_VEHICLE_TOOLTIP_CHAIN,
                &[integer(num), StringParameterData::String(&details)],
            )
        } else {
            get_encoded_string(
                STR_DEPOT_VEHICLE_TOOLTIP,
                &[
                    integer(v.engine_type().base()),
                    StringParameterData::String(&details),
                ],
            )
        };
        put_details(details);

        // Show tooltip window
        gui_show_tooltips(Some(w), &tip, TooltipCloseCondition::TCC_RIGHT_CLICK);

        true
    }

    fn on_vehicle_select(&self, w: WindowRef, veh_id: VehicleID) -> bool {
        let v = VehicleRef::get(veh_id);
        let tile = tile_of(w);
        let err = for_type(STR_ERROR_CAN_T_BUY_TRAIN, v.r#type());
        if ctrl_pressed() {
            // Share-clone, do not open new viewport, and keep tool active
            CmdCloneVehicle {
                tile,
                veh_id: v.index(),
                share_orders: true,
            }
            .post(err, CommandCallback::NONE);
        } else {
            // Copy-clone, open viewport for new vehicle, and deselect the tool (assume player wants to change things on new vehicle)
            let posted = CmdCloneVehicle {
                tile,
                veh_id: v.index(),
                share_orders: false,
            }
            .post(err, CommandCallback::CcCloneVehicle);
            if posted {
                reset_object_to_place();
            }
        }

        true
    }

    /// `OnVehicleSelect(begin, end)`: clones a vehicle from a vehicle list. If this doesn't make
    /// sense (because not all vehicles in the list have the same orders), then it displays an
    /// error.
    ///
    /// This always returns true, which indicates that the contextual action handled the mouse
    /// click. It is correct behaviour to always handle the click even though an error is
    /// displayed, because users aren't going to expect the default action to be performed just
    /// because they overlooked that cloning doesn't make sense.
    fn on_vehicles_select(&self, w: WindowRef, vehicles: &[VehicleID]) -> bool {
        let Some(&first_id) = vehicles.first() else {
            return true;
        };
        let same_engines = all_equal(vehicles, vehicles_have_same_engine_list);

        if ctrl_pressed() {
            // If CTRL is pressed: If all the vehicles in this list share orders, then copy orders
            if same_engines {
                if all_equal(vehicles, |v1, v2| first_shared(v1) == first_shared(v2)) {
                    self.on_vehicle_select(w, first_id);
                } else {
                    Self::show_list_clone_error(
                        VehicleRef::get(first_id).r#type(),
                        STR_ERROR_CAN_T_SHARE_ORDER_VEHICLE_LIST,
                    );
                }
            } else {
                Self::show_list_clone_error(
                    VehicleRef::get(first_id).r#type(),
                    STR_ERROR_CAN_T_CLONE_VEHICLE_LIST,
                );
            }
        } else {
            // If CTRL is not pressed: If all the vehicles in this list have the same orders, then copy orders
            if same_engines {
                if all_equal(vehicles, vehicles_have_same_order_list) {
                    self.on_vehicle_select(w, first_id);
                } else {
                    Self::show_list_clone_error(
                        VehicleRef::get(first_id).r#type(),
                        STR_ERROR_CAN_T_COPY_ORDER_VEHICLE_LIST,
                    );
                }
            } else {
                Self::show_list_clone_error(
                    VehicleRef::get(first_id).r#type(),
                    STR_ERROR_CAN_T_CLONE_VEHICLE_LIST,
                );
            }
        }

        true
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        // abort clone
        w.raise_widget(WID_D_CLONE);
        w.set_widget_dirty(WID_D_CLONE);

        // abort drag & drop
        self.sel.set(VehicleID::Invalid);
        self.vehicle_over.set(VehicleID::Invalid);
        w.set_widget_dirty(WID_D_MATRIX);

        let hovered = self.hovered_widget.get();
        if hovered != INVALID_WIDGET {
            w.set_widget_lowered_state(hovered, false);
            w.set_widget_dirty(hovered);
            self.hovered_widget.set(INVALID_WIDGET);
        }
    }

    fn on_mouse_loop(&self, w: WindowRef) {
        let overlay = show_cargo_icon_overlay();
        if self.last_overlay_state.get() != overlay {
            self.last_overlay_state.set(overlay);
            w.set_dirty();
        }
    }

    fn on_mouse_drag(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        let sel = self.sel.get();
        if sel == VehicleID::Invalid {
            return;
        }
        let hovered = self.hovered_widget.get();
        if widget != hovered {
            if hovered == WID_D_SELL || hovered == WID_D_SELL_CHAIN {
                w.set_widget_lowered_state(hovered, false);
                w.set_widget_dirty(hovered);
            }
            self.hovered_widget.set(widget);
            if widget == WID_D_SELL || widget == WID_D_SELL_CHAIN {
                w.set_widget_lowered_state(widget, true);
                w.set_widget_dirty(widget);
            }
        }
        if self.r#type != VehicleType::VEH_TRAIN {
            return;
        }

        // A rail vehicle is dragged..
        if widget != WID_D_MATRIX {
            // ..outside of the depot matrix.
            if self.vehicle_over.get() != VehicleID::Invalid {
                self.vehicle_over.set(VehicleID::Invalid);
                w.set_widget_dirty(WID_D_MATRIX);
            }
            return;
        }

        let (mode, _, gdvp) = self.get_vehicle_from_depot_wnd_pt(w, pt.x, pt.y);
        if mode != DepotGUIAction::MODE_DRAG_VEHICLE {
            return;
        }

        let mut new_vehicle_over = VehicleID::Invalid;
        if let Some(head) = gdvp.head {
            if gdvp.wagon.is_none() && head.last().index() != sel {
                // ..at the end of the train.
                // NOTE: As a wagon can't be moved at the begin of a train, head index isn't used
                // to mark a drag-and-drop destination inside a train. This head index is then used
                // to indicate that a wagon is inserted at the end of the train.
                new_vehicle_over = head.index();
            } else if let Some(wagon) = gdvp.wagon
                && head != wagon
                && wagon.index() != sel
                && wagon.previous().is_some_and(|prev| prev.index() != sel)
            {
                // ..over an existing wagon.
                new_vehicle_over = wagon.index();
            }
        }

        if self.vehicle_over.get() == new_vehicle_over {
            return;
        }

        self.vehicle_over.set(new_vehicle_over);
        w.set_widget_dirty(widget);
    }

    fn on_drag_drop(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        match widget {
            WID_D_MATRIX => {
                let sel = self.sel.get();

                self.sel.set(VehicleID::Invalid);
                w.set_dirty();

                if self.r#type == VehicleType::VEH_TRAIN {
                    let (mode, _, gdvp) = self.get_vehicle_from_depot_wnd_pt(w, pt.x, pt.y);
                    if mode == DepotGUIAction::MODE_DRAG_VEHICLE && sel != VehicleID::Invalid {
                        if gdvp.wagon.is_some_and(|wagon| wagon.index() == sel) && ctrl_pressed() {
                            let v = VehicleRef::get(sel);
                            CmdReverseTrainDirection {
                                veh_id: v.index(),
                                reverse_single_veh: true,
                            }
                            .post_at(
                                v.tile(),
                                STR_ERROR_CAN_T_REVERSE_DIRECTION_RAIL_VEHICLE,
                                CommandCallback::NONE,
                            );
                        } else if gdvp.wagon.is_none_or(|wagon| wagon.index() != sel) {
                            self.vehicle_over.set(VehicleID::Invalid);
                            train_depot_move_vehicle(gdvp.wagon, sel, gdvp.head);
                        } else if let Some(head) = gdvp.head
                            && head.is_front_engine()
                        {
                            show_vehicle_view_window(head);
                        }
                    }
                } else {
                    let (mode, v, _) = self.get_vehicle_from_depot_wnd_pt(w, pt.x, pt.y);
                    if mode == DepotGUIAction::MODE_DRAG_VEHICLE
                        && let Some(veh) = v
                        && sel == veh.index()
                    {
                        show_vehicle_view_window(veh);
                    }
                }
            }

            WID_D_SELL | WID_D_SELL_CHAIN => {
                if w.is_widget_disabled(widget) {
                    return;
                }
                let sel = self.sel.get();
                if sel == VehicleID::Invalid {
                    return;
                }

                w.handle_button_click(widget);

                let v = VehicleRef::get(sel);
                self.sel.set(VehicleID::Invalid);
                w.set_dirty();

                let sell_cmd = v.r#type() == VehicleType::VEH_TRAIN
                    && (widget == WID_D_SELL_CHAIN || ctrl_pressed());
                CmdSellVehicle {
                    v_id: v.index(),
                    sell_chain: sell_cmd,
                    backup_order: true,
                    client_id: ClientID::INVALID_CLIENT_ID,
                }
                .post_at(
                    v.tile(),
                    get_cmd_sell_veh_msg(v.r#type()),
                    CommandCallback::NONE,
                );
            }

            _ => {
                self.sel.set(VehicleID::Invalid);
                w.set_dirty();
            }
        }
        self.hovered_widget.set(INVALID_WIDGET);
        cursor().vehchain.set(false);
    }

    fn on_timeout(&self, w: WindowRef) {
        if !w.is_widget_disabled(WID_D_SELL) {
            w.raise_widget(WID_D_SELL);
            w.set_widget_dirty(WID_D_SELL);
        }
        if w.widget(WID_D_SELL).is_some() && !w.is_widget_disabled(WID_D_SELL_CHAIN) {
            w.raise_widget(WID_D_SELL_CHAIN);
            w.set_widget_dirty(WID_D_SELL_CHAIN);
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_D_V_SCROLL)
            .set_capacity_from_widget(w, WID_D_MATRIX, 0);
        let nwi = w.core_widget(WID_D_MATRIX);
        if self.r#type == VehicleType::VEH_TRAIN {
            w.scrollbar(WID_D_H_SCROLL).set_capacity(
                nwi.current_x()
                    .wrapping_sub(self.header_width.get())
                    .wrapping_sub(self.count_width.get()) as usize,
            );
        } else {
            self.num_columns.set(nwi.current_x() / nwi.resize_x());
        }
    }

    fn on_ctrl_state_change(&self, w: WindowRef) -> EventState {
        if self.sel.get() != VehicleID::Invalid {
            cursor().vehchain.set(ctrl_pressed());
            w.set_widget_dirty(WID_D_MATRIX);
            return EventState::ES_HANDLED;
        }

        EventState::ES_NOT_HANDLED
    }
}

/// `ShowDepotWindow`: opens a depot window at `tile` for vehicles of `type`.
pub(crate) fn show_depot_window(tile: TileIndex, r#type: VehicleType) {
    if bring_window_to_front_by_id(WindowClass::WC_VEHICLE_DEPOT, WindowNumber::from(tile))
        .is_some()
    {
        return;
    }

    let desc = match r#type {
        VehicleType::VEH_TRAIN => &TRAIN_DEPOT_DESC,
        VehicleType::VEH_ROAD => &ROAD_DEPOT_DESC,
        VehicleType::VEH_SHIP => &SHIP_DEPOT_DESC,
        VehicleType::VEH_AIRCRAFT => &AIRCRAFT_DEPOT_DESC,
        _ => not_reached(),
    };
    DepotWindow::open(desc, tile, r#type);
}

/// `DeleteDepotHighlightOfVehicle`: removes the highlight of a vehicle in a depot window.
pub(crate) fn delete_depot_highlight_of_vehicle(v: VehicleRef) {
    // If we haven't got any vehicles on the mouse pointer, we haven't got any highlighted in any
    // depots either. If that is the case, we can skip looping though the windows and save time
    if special_mouse_mode() != SpecialMouseMode::WSM_DRAGDROP {
        return;
    }

    if let Some(w) = find_window_by_id(WindowClass::WC_VEHICLE_DEPOT, WindowNumber::from(v.tile()))
    {
        let matches = w
            .with_state(|this: &DepotWindow| this.sel.get() == v.index())
            .unwrap_or(false);
        if matches {
            reset_object_to_place();
        }
    }
}
