/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI to show engine related information (`engine_gui.cpp`): the offer of an exclusive preview,
//! and the text that describes an engine there and in the news. What the core needs of the file is
//! in its own `engine_gui.rs`.

use openttd_kernels::cargo_type::{CargoLabel, CargoType, get_sum_u32};
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AccelerationModel, CmdWantEnginePreview, CommandCallback, EngineID, EngineImageType,
    EngineNameContext, EnginePicture, EngineRef, GUIEngineListItem, NWidContainerFlag,
    NWidContainerFlags, NWidgetPart, Point, PostedCommand, Rect, RustWindowDesc, TextStyle,
    VehicleAccelerationModel, VehicleType, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, allocate_window_desc_front, append_list_separator,
    append_string_in_place, draw_string, draw_string_multi_line, draw_vehicle_engine,
    engine_capabilities, get_aircraft_type_text, get_capacity_of_articulated_parts,
    get_cargo_type_by_label, get_cost, get_display_default_capacity, get_display_max_speed,
    get_display_max_tractive_effort, get_display_weight, get_engine_category_name,
    get_engine_palette, get_engine_sprite_size, get_height, get_power, get_rail_type_info,
    get_range, get_running_cost, get_string, get_string_height, local_company, new_window,
    pack_engine_name_d_param, pack_velocity, settings_game, shift_pressed, std_sort,
    using_wallclock_units, widget_dimensions,
};
use openttd_kernels::rail_type::RailTypes;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::{self, Integer, String};
use openttd_kernels::table::strings::{
    STR_ENGINE_NAME, STR_ENGINE_PREVIEW_CAPACITY, STR_ENGINE_PREVIEW_CAPACITY_2,
    STR_ENGINE_PREVIEW_CAPTION, STR_ENGINE_PREVIEW_COST_MAX_SPEED, STR_ENGINE_PREVIEW_COST_WEIGHT,
    STR_ENGINE_PREVIEW_MESSAGE, STR_ENGINE_PREVIEW_RAILTYPES, STR_ENGINE_PREVIEW_RUNCOST_PERIOD,
    STR_ENGINE_PREVIEW_RUNCOST_YEAR, STR_ENGINE_PREVIEW_SPEED_POWER,
    STR_ENGINE_PREVIEW_SPEED_POWER_MAX_TE, STR_ENGINE_PREVIEW_TYPE, STR_ENGINE_PREVIEW_TYPE_RANGE,
    STR_NULL, STR_QUIT_NO, STR_QUIT_YES, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::type_registry::iterate_sorted_railtypes;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill, set_minimal_size,
    set_padding_rect, set_pip, set_string_tip,
};
use openttd_kernels::widgets::{WID_EP_NO, WID_EP_QUESTION, WID_EP_YES};
use openttd_kernels::zoom_func::scale_sprite_trad;
use std::cell::Cell;
use std::ffi::c_void;

/// `WidgetDimensions::unscaled.vsep_wide` and `hsep_wide`, as `SetPIP` takes them.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's conversion of the distances to uint8_t"
)]
const WIDE: (u8, u8) = (
    WidgetDimensions::UNSCALED.vsep_wide as u8,
    WidgetDimensions::UNSCALED.hsep_wide as u8,
);

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_ENGINE_PREVIEW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_LIGHT_BLUE),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_LIGHT_BLUE), set_string_tip(STR_ENGINE_PREVIEW_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_LIGHT_BLUE),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, WIDE.0, 0), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_EP_QUESTION), set_minimal_size(300, 0), set_fill(1, 0),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(85, WIDE.1, 85),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_LIGHT_BLUE, WID_EP_NO), set_string_tip(STR_QUIT_NO, STR_NULL), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_LIGHT_BLUE, WID_EP_YES), set_string_tip(STR_QUIT_YES, STR_NULL), set_fill(1, 0),
            end_container(),
        end_container(),
    end_container(),
];

/// `_engine_preview_desc`.
pub(crate) static ENGINE_PREVIEW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_ENGINE_PREVIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_ENGINE_PREVIEW_WIDGETS,
);

/// `EnginePreviewWindow`.
struct EnginePreviewWindow {
    /// The space to show the vehicle image
    vehicle_space: Cell<i32>,
}

impl EnginePreviewWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &ENGINE_PREVIEW_DESC,
            |_| Self {
                vehicle_space: Cell::new(0),
            },
            |_, w| {
                w.init_nested(window_number);

                // There is no way to recover the window; so disallow closure via DEL; unless SHIFT+DEL
                w.set_flag(WindowFlag::Sticky);
            },
        )
    }
}

/// `static_cast<EngineID>(this->window_number)`: the engine that a window offers.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of WindowNumber to EngineID"
)]
fn offered_engine(w: WindowRef) -> EngineID {
    EngineID::from_base(w.window_number().base() as u16)
}

/// The sentence above the name of an engine.
fn preview_message(engine: EngineID) -> Vec<u8> {
    let category = get_engine_category_name(engine);
    get_string(
        STR_ENGINE_PREVIEW_MESSAGE,
        [Integer(u64::from(category.base()))],
    )
}

impl WindowHandler for EnginePreviewWindow {
    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_EP_QUESTION {
            return;
        }

        // Get size of engine sprite, on loan from depot_gui.cpp
        let engine = offered_engine(w);
        let sprite = get_engine_sprite_size(engine, EngineImageType::EIT_PREVIEW);
        let above = sprite.height.wrapping_sub(sprite.yoffs.cast_unsigned());
        self.vehicle_space
            .set(scale_sprite_trad(40).max(above.cast_signed()));

        let size = &mut size.size;
        size.width = size
            .width
            .max(sprite.width.wrapping_add(sprite.xoffs.unsigned_abs()));
        let height = |text: &[u8]| {
            get_string_height(text, size.width.cast_signed(), FontSize::FS_NORMAL).cast_unsigned()
        };
        size.height = height(&preview_message(engine))
            .wrapping_add(widget_dimensions().vsep_wide.cast_unsigned())
            .wrapping_add(get_height(FontSize::FS_NORMAL).cast_unsigned())
            .wrapping_add(self.vehicle_space.get().cast_unsigned())
            .wrapping_add(height(&get_engine_info_string(engine)));
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_EP_QUESTION {
            return;
        }

        let engine = offered_engine(w);
        let style = TextStyle {
            align: StringAlignment::SA_HOR_CENTER,
            ..TextStyle::DEFAULT
        };
        let mut y = draw_string_multi_line(r, &preview_message(engine), style)
            .wrapping_add(widget_dimensions().vsep_wide);

        let name = pack_engine_name_d_param(engine, EngineNameContext::PreviewNews, 0);
        let style = TextStyle {
            colour: TextColour::TC_BLACK,
            ..style
        };
        let name = get_string(STR_ENGINE_NAME, [Integer(name)]);
        draw_string(r.left, r.right, y, &name, style);
        y = y.wrapping_add(get_height(FontSize::FS_NORMAL));

        draw_vehicle_engine(&EnginePicture {
            left: r.left,
            right: r.right,
            preferred_x: w.width() >> 1,
            y: y.wrapping_add(self.vehicle_space.get() / 2),
            engine,
            pal: get_engine_palette(engine, local_company(shared())),
            image_type: EngineImageType::EIT_PREVIEW,
        });

        y = y.wrapping_add(self.vehicle_space.get());
        let style = TextStyle {
            align: StringAlignment::SA_CENTER,
            ..style
        };
        let _ =
            draw_string_multi_line(Rect { top: y, ..r }, &get_engine_info_string(engine), style);
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if widget == WID_EP_YES {
            CmdWantEnginePreview {
                engine_id: offered_engine(w),
            }
            .post(StringID::from_base(0), CommandCallback::NONE);
        }
        if (widget == WID_EP_YES || widget == WID_EP_NO) && !shift_pressed() {
            w.close(0);
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        let e = EngineRef::get(offered_engine(w));
        if e.preview_company() != local_company(shared()) {
            w.close(0);
        }
    }
}

/// `ShowEnginePreviewWindow`.
pub(crate) fn show_engine_preview_window(engine: EngineID) {
    let window_number = WindowNumber::from_base(i32::from(engine.base()));
    allocate_window_desc_front(
        &ENGINE_PREVIEW_DESC,
        window_number,
        EnginePreviewWindow::open,
    );
}

/// `EngList_SortTypeFunction`: determines the order of two engines. The last argument is
/// `_engine_sort_direction`: `false` = descending, `true` = ascending.
///
/// For descending order: returns true if a < b. Vice versa for ascending order.
pub(crate) type EngListSortTypeFunction = fn(GUIEngineListItem, GUIEngineListItem, bool) -> bool;

/// `EngList_Sort`: sort all items using quick sort and given 'compare' function
pub(crate) fn eng_list_sort(
    el: &mut [GUIEngineListItem],
    compare: EngListSortTypeFunction,
    direction: bool,
) {
    if el.len() < 2 {
        return;
    }
    std_sort(el, |a, b| compare(*a, *b, direction));
}

/// `EngList_SortPartial`: sort selected range of items (on indices @
/// <begin, `begin+num_items-1`>)
pub(crate) fn eng_list_sort_partial(
    el: &mut [GUIEngineListItem],
    compare: EngListSortTypeFunction,
    direction: bool,
    begin: usize,
    num_items: usize,
) {
    if num_items < 2 {
        return;
    }
    native_assert!(begin < el.len());
    native_assert!(begin + num_items <= el.len());
    std_sort(&mut el[begin..begin + num_items], |a, b| {
        compare(*a, *b, direction)
    });
}

/// `GetTotalCapacityOfArticulatedParts`: get the capacity of an engine with articulated parts.
pub(crate) fn get_total_capacity_of_articulated_parts(engine: EngineID) -> u32 {
    let cap = get_capacity_of_articulated_parts(engine_capabilities(), engine);
    get_sum_u32(&cap)
}

/// An amount of money as a parameter of a string.
pub(crate) const fn money(amount: i64) -> StringParameterData<'static> {
    Integer(amount.cast_unsigned())
}

/// A number as a parameter of a string.
pub(crate) const fn number(value: u32) -> StringParameterData<'static> {
    Integer(value as u64)
}

/// A speed that the type of the vehicle converts, as a parameter of a string.
pub(crate) fn velocity(speed: u32, e: EngineRef) -> StringParameterData<'static> {
    Integer(pack_velocity(speed, e.r#type()))
}

/// The names of the rail types in a set, in their sorted order.
pub(crate) fn rail_type_names(railtypes: RailTypes) -> Vec<u8> {
    let mut names = Vec::new();

    for rt in iterate_sorted_railtypes().filter(|rt| railtypes.test(*rt)) {
        if !names.is_empty() {
            append_list_separator(&mut names);
        }
        append_string_in_place(&mut names, get_rail_type_info(rt).name());
    }
    names
}

/// Whether every rail type of a set has the acceleration of a maglev, which knows no tractive
/// effort.
pub(crate) fn is_maglev(railtypes: RailTypes) -> bool {
    railtypes
        .iter()
        .all(|rt| get_rail_type_info(rt).acceleration_type() == VehicleAccelerationModel::Maglev)
}

/// `GetPreviewRunningCostString`: get preview running cost string for an engine.
fn get_preview_running_cost_string(e: EngineRef) -> Vec<u8> {
    let string = if using_wallclock_units(false) {
        STR_ENGINE_PREVIEW_RUNCOST_PERIOD
    } else {
        STR_ENGINE_PREVIEW_RUNCOST_YEAR
    };
    get_string(string, [money(get_running_cost(engine_capabilities(), e))])
}

/// The line about the capacity of a ground vehicle with all its parts.
fn get_articulated_capacity_string(e: EngineRef) -> Vec<u8> {
    let capacity = get_total_capacity_of_articulated_parts(e.index());
    let cargo = if capacity == 0 {
        CargoType::INVALID_CARGO
    } else {
        e.get_default_cargo_type()
    };
    get_string(
        STR_ENGINE_PREVIEW_CAPACITY,
        [number(cargo.base().into()), number(capacity)],
    )
}

/// `GetTrainEngineInfoString`.
fn get_train_engine_info_string(e: EngineRef) -> Vec<Vec<u8>> {
    let s = engine_capabilities();
    let railtypes = e.rail_veh_info().railtypes();
    let mut lines = vec![get_string(
        STR_ENGINE_PREVIEW_COST_WEIGHT,
        [money(get_cost(s, e)), number(get_display_weight(s, e))],
    )];

    if railtypes.iter().count() > 1 {
        let names = rail_type_names(railtypes);
        lines.push(get_string(STR_ENGINE_PREVIEW_RAILTYPES, [String(&names)]));
    }

    let realistic =
        settings_game().vehicle.train_acceleration_model.get() != AccelerationModel::AM_ORIGINAL;
    let speed = velocity(get_display_max_speed(s, e), e);
    let power = number(get_power(s, e));
    lines.push(if realistic && !is_maglev(railtypes) {
        let max_te = number(get_display_max_tractive_effort(s, e));
        get_string(
            STR_ENGINE_PREVIEW_SPEED_POWER_MAX_TE,
            [speed, power, max_te],
        )
    } else {
        get_string(STR_ENGINE_PREVIEW_SPEED_POWER, [speed, power])
    });

    lines.push(get_preview_running_cost_string(e));
    lines.push(get_articulated_capacity_string(e));
    lines
}

/// The line about the cost and the speed of an engine.
fn get_cost_max_speed_string(e: EngineRef) -> Vec<u8> {
    let s = engine_capabilities();
    get_string(
        STR_ENGINE_PREVIEW_COST_MAX_SPEED,
        [
            money(get_cost(s, e)),
            velocity(get_display_max_speed(s, e), e),
        ],
    )
}

/// `GetAircraftEngineInfoString`.
fn get_aircraft_engine_info_string(e: EngineRef) -> Vec<Vec<u8>> {
    let s = engine_capabilities();
    let mut lines = vec![get_cost_max_speed_string(e)];

    let range = get_range(s, e);
    let aircraft_type = number(get_aircraft_type_text(e).base());
    lines.push(if range > 0 {
        get_string(
            STR_ENGINE_PREVIEW_TYPE_RANGE,
            [aircraft_type, number(range.into())],
        )
    } else {
        get_string(STR_ENGINE_PREVIEW_TYPE, [aircraft_type])
    });

    lines.push(get_preview_running_cost_string(e));

    let cargo = number(e.get_default_cargo_type().base().into());
    let mut mail_capacity = 0_u16;
    let capacity = get_display_default_capacity(s, e, Some(&mut mail_capacity));
    lines.push(if mail_capacity > 0 {
        let mail = get_cargo_type_by_label(CargoLabel::CT_MAIL);
        get_string(
            STR_ENGINE_PREVIEW_CAPACITY_2,
            [
                cargo,
                number(capacity),
                number(mail.base().into()),
                number(mail_capacity.into()),
            ],
        )
    } else {
        get_string(STR_ENGINE_PREVIEW_CAPACITY, [cargo, number(capacity)])
    });
    lines
}

/// `GetRoadVehEngineInfoString`.
fn get_road_veh_engine_info_string(e: EngineRef) -> Vec<Vec<u8>> {
    let s = engine_capabilities();
    let mut lines = Vec::new();

    if settings_game().vehicle.roadveh_acceleration_model.get() == AccelerationModel::AM_ORIGINAL {
        lines.push(get_cost_max_speed_string(e));
    } else {
        lines.push(get_string(
            STR_ENGINE_PREVIEW_COST_WEIGHT,
            [money(get_cost(s, e)), number(get_display_weight(s, e))],
        ));
        lines.push(get_string(
            STR_ENGINE_PREVIEW_SPEED_POWER_MAX_TE,
            [
                velocity(get_display_max_speed(s, e), e),
                number(get_power(s, e)),
                number(get_display_max_tractive_effort(s, e)),
            ],
        ));
    }

    lines.push(get_preview_running_cost_string(e));
    lines.push(get_articulated_capacity_string(e));
    lines
}

/// `GetShipEngineInfoString`.
fn get_ship_engine_info_string(e: EngineRef) -> Vec<Vec<u8>> {
    let cargo = number(e.get_default_cargo_type().base().into());
    vec![
        get_cost_max_speed_string(e),
        get_preview_running_cost_string(e),
        get_string(
            STR_ENGINE_PREVIEW_CAPACITY,
            [
                cargo,
                number(get_display_default_capacity(engine_capabilities(), e, None)),
            ],
        ),
    ]
}

/// `GetEngineInfoString`: get a multi-line string with some technical data, describing the engine.
pub(crate) fn get_engine_info_string(engine: EngineID) -> Vec<u8> {
    let e = EngineRef::get(engine);

    let lines = match e.r#type() {
        VehicleType::VEH_TRAIN => get_train_engine_info_string(e),
        VehicleType::VEH_ROAD => get_road_veh_engine_info_string(e),
        VehicleType::VEH_SHIP => get_ship_engine_info_string(e),
        VehicleType::VEH_AIRCRAFT => get_aircraft_engine_info_string(e),
        _ => not_reached(),
    };
    lines.join(&b'\n')
}

/// `GetEngineInfoString`, for `news_gui.cpp`: give the text to `sink`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_engine_info_string(
    engine: u16,
    sink: extern "C" fn(*mut c_void, *const u8, usize),
    target: *mut c_void,
) {
    let text = get_engine_info_string(EngineID::from_base(engine));
    sink(target, text.as_ptr(), text.len());
}

#[cfg(test)]
mod tests;
