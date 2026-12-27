/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for trains (`train_gui.cpp`): the picture of a train, and what its details show.

use crate::vehicle_gui::{
    CargoIconOverlay, TrainDetailsWindowTabs, VehicleDraw, add_cargo_icon_overlay, cargo_from,
    direction_in_gui, draw_cargo_icon_overlays, draw_part, engine_name, give_back, integer,
    palette_in_gui, show_cargo_icon_overlay, take_out,
};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::CargoType;
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::gui_api::{
    ColourShade, EngineImageType, EngineRef, Fill, FrameFlag, FrameFlags, GameState, Point,
    RailVehicleTypes, Rect, TextStyle, VehState, VehicleID, VehicleRef, can_carry_cargo,
    centre_bounds, cursor, draw_clipped_to, draw_frame_rect, draw_string, freight_wagon_mult,
    get_cargo_subtype_text, get_colour_gradient, get_height, get_string, gfx_fill_rect,
    is_valid_cargo_type, iterate_sorted_cargo_specs, settings_game, train, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::{native_assert, not_reached};
use openttd_kernels::station_type::StationID;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::table::strings::{
    STR_EMPTY, STR_QUANTITY_N_A, STR_VEHICLE_DETAILS_CARGO_EMPTY,
    STR_VEHICLE_DETAILS_CARGO_FROM_MULT, STR_VEHICLE_DETAILS_TRAIN_ENGINE_BUILT_AND_VALUE,
    STR_VEHICLE_DETAILS_TRAIN_TOTAL_CAPACITY, STR_VEHICLE_DETAILS_TRAIN_TOTAL_CAPACITY_MULT,
    STR_VEHICLE_DETAILS_TRAIN_TOTAL_CAPACITY_TEXT, STR_VEHICLE_DETAILS_TRAIN_WAGON_VALUE,
    STR_VEHICLE_INFO_CAPACITY, STR_VEHICLE_INFO_CAPACITY_MULT, STR_VEHICLE_INFO_FEEDER_CARGO_VALUE,
    STR_VEHICLE_INFO_NO_CAPACITY,
};
use openttd_kernels::zoom_func::scale_sprite_trad;

/// `HighlightDragPosition`: highlight the position where a rail vehicle is dragged over by drawing a
/// light gray background. `px` is the current x position to draw from, `max_width` the maximum space
/// available to draw, `y` the vertical centre position to draw from, `selection` the selected
/// vehicle that is dragged, and `chain` whether a whole chain is dragged. Returns the width of the
/// highlight mark.
fn highlight_drag_position(
    px: i32,
    max_width: i32,
    y: i32,
    selection: VehicleID,
    chain: bool,
) -> i32 {
    let rtl = current_text_dir() == TextDirection::TD_RTL;

    native_assert!(selection != VehicleID::Invalid);
    let mut dragged_width = 0_i32;
    let mut t = Some(VehicleRef::get(selection));
    while let Some(part) = t {
        dragged_width = dragged_width.wrapping_add(train::get_display_image_width(part, None));
        t = if chain {
            part.next()
        } else if part.has_articulated_part() {
            part.get_next_articulated_part()
        } else {
            None
        };
    }

    let drag_hlight_left = if rtl {
        px.wrapping_sub(dragged_width).wrapping_add(1).max(0)
    } else {
        px
    };
    let drag_hlight_right = if rtl {
        px
    } else {
        px.wrapping_add(dragged_width).min(max_width) - 1
    };
    let drag_hlight_width = drag_hlight_right
        .wrapping_sub(drag_hlight_left)
        .wrapping_add(1)
        .max(0);

    if drag_hlight_width > 0 {
        let height = scale_sprite_trad(12);
        let top = y - height / 2;
        let r = Rect {
            left: drag_hlight_left,
            top,
            right: drag_hlight_right,
            bottom: top + height - 1,
        };
        // Sprite-scaling is used here as the area is from sprite size
        let edge = scale_sprite_trad(1);
        let grey = get_colour_gradient(Colours::COLOUR_GREY, ColourShade::SHADE_LIGHTEST);
        gfx_fill_rect(r.shrink_by(edge, edge), Fill::Opaque(grey));
    }

    drag_hlight_width
}

/// `overlays` of `DrawTrainImage`: list of overlays, only used if cargo icon overlays are enabled.
static OVERLAYS: GameState<Vec<CargoIconOverlay>> = GameState::new(Vec::new());

/// `DrawTrainImage`: draws an image of a whole train, whose front vehicle `picture` names.
/// `drag_dest` is the vehicle another one is dragged over, `VehicleID::Invalid` if none.
pub(crate) fn draw_train_image(picture: &VehicleDraw, drag_dest: VehicleID) {
    let r = picture.r;
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    // Position of highlight box
    let mut highlight_l = 0_i32;
    let mut highlight_r = 0_i32;
    let max_width = r.width();

    draw_clipped_to(r, || {
        let vehchain = cursor().vehchain.get();

        let do_overlays = show_cargo_icon_overlay();
        let mut overlays = take_out(&OVERLAYS);

        let mut px = if rtl {
            max_width.wrapping_add(picture.skip)
        } else {
            picture.skip.wrapping_neg()
        };
        let y = r.height() / 2;
        let mut sel_articulated = false;
        let dragging = drag_dest != VehicleID::Invalid;
        // Head index is used to mark dragging at end of train.
        let drag_at_end_of_train = drag_dest == picture.v.index();
        let mut next = Some(picture.v);
        while let Some(v) = next
            && (if rtl { px > 0 } else { px < max_width })
        {
            if dragging && !drag_at_end_of_train && drag_dest == v.index() {
                // Highlight the drag-and-drop destination inside the train.
                let width = highlight_drag_position(px, max_width, y, picture.selection, vehchain);
                px = px.wrapping_add(if rtl { -width } else { width });
            }

            let mut offset = Point::default();
            let width = train::get_display_image_width(v, Some(&mut offset));

            if if rtl {
                px.wrapping_add(width) > 0
            } else {
                px.wrapping_sub(width) < max_width
            } {
                draw_part(v, picture.image_type, px, y, offset);
            }

            if !v.is_articulated_part() {
                sel_articulated = false;
            }

            if v.index() == picture.selection {
                // Set the highlight position
                highlight_l = if rtl { px.wrapping_sub(width) } else { px };
                highlight_r = if rtl { px } else { px.wrapping_add(width) }.wrapping_sub(1);
                sel_articulated = true;
            } else if (vehchain && highlight_r != 0) || sel_articulated {
                if rtl {
                    highlight_l = highlight_l.wrapping_sub(width);
                } else {
                    highlight_r = highlight_r.wrapping_add(width);
                }
            }

            if do_overlays {
                add_cargo_icon_overlay(&mut overlays, px, width, v);
            }
            px = px.wrapping_add(if rtl { -width } else { width });
            next = v.next();
        }

        if do_overlays {
            draw_cargo_icon_overlays(&overlays, y);
            overlays.clear();
        }
        give_back(&OVERLAYS, overlays);

        if dragging && drag_at_end_of_train {
            // Highlight the drag-and-drop destination at the end of the train.
            highlight_drag_position(px, max_width, y, picture.selection, vehchain);
        }
    });

    if highlight_l != highlight_r {
        // Draw the highlight. Now done after drawing all the engines, as the next engine after the
        // highlight could overlap it.
        let height = scale_sprite_trad(12);
        let top = centre_bounds(r.top, r.bottom, height);
        let hr = Rect {
            left: highlight_l.wrapping_add(r.left),
            top,
            right: highlight_r.wrapping_add(r.left),
            bottom: top + height - 1,
        };
        draw_frame_rect(
            hr.expand(widget_dimensions().bevel),
            Colours::COLOUR_WHITE,
            FrameFlags::from_element(FrameFlag::BorderOnly),
        );
    }
}

/// `CargoSummaryItem`: helper struct for the cargo details information. Two are the same if their
/// cargo is.
struct CargoSummaryItem {
    /// The cargo that is carried
    cargo: CargoType,
    /// `STR_EMPTY` if none
    subtype: StringID,
    /// Amount that can be carried
    capacity: u32,
    /// Amount that is carried
    amount: u32,
    /// One of the source stations
    source: StationID,
}

/// Minimum indent level in the train details window
const TRAIN_DETAILS_MIN_INDENT: i32 = 32;
/// Maximum indent level in the train details window; wider than this and we start on a new line
const TRAIN_DETAILS_MAX_INDENT: i32 = 72;

/// `_cargo_summary`: reused container of cargo details
static CARGO_SUMMARY: GameState<Vec<CargoSummaryItem>> = GameState::new(Vec::new());

/// The multiplier of freight, for a text that shows it.
fn freight_trains() -> u64 {
    settings_game().vehicle.freight_trains.get().into()
}

/// `TrainDetailsCargoTab`: the details cargo tab of an item, for the given vehicle.
fn train_details_cargo_tab(item: &CargoSummaryItem) -> Vec<u8> {
    if !is_valid_cargo_type(item.cargo) {
        get_string(STR_QUANTITY_N_A, [])
    } else if item.amount == 0 {
        get_string(STR_VEHICLE_DETAILS_CARGO_EMPTY, [])
    } else if freight_wagon_mult(item.cargo) > 1 {
        get_string(
            STR_VEHICLE_DETAILS_CARGO_FROM_MULT,
            [
                integer(item.cargo.base()),
                integer(item.amount),
                integer(item.source.base()),
                integer(freight_trains()),
            ],
        )
    } else {
        cargo_from(item.cargo, item.amount, item.source)
    }
}

/// `TrainDetailsInfoTab`: the details info tab for the given vehicle.
fn train_details_info_tab(v: VehicleRef) -> Vec<u8> {
    let engine = EngineRef::get(v.engine_type());
    let value = integer(v.value().cast_unsigned());
    if engine.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_WAGON {
        get_string(
            STR_VEHICLE_DETAILS_TRAIN_WAGON_VALUE,
            [engine_name(v), value],
        )
    } else {
        get_string(
            STR_VEHICLE_DETAILS_TRAIN_ENGINE_BUILT_AND_VALUE,
            [
                engine_name(v),
                integer(i64::from(v.build_year().base()).cast_unsigned()),
                value,
            ],
        )
    }
}

/// `TrainDetailsCapacityTab`: the details capacity tab of an item, for the given vehicle.
fn train_details_capacity_tab(item: &CargoSummaryItem) -> Vec<u8> {
    let cargo = integer(item.cargo.base());
    let (capacity, subtype) = (integer(item.capacity), integer(item.subtype.base()));
    if !is_valid_cargo_type(item.cargo) {
        // Draw subtype only
        get_string(STR_VEHICLE_INFO_NO_CAPACITY, [subtype])
    } else if freight_wagon_mult(item.cargo) > 1 {
        get_string(
            STR_VEHICLE_INFO_CAPACITY_MULT,
            [cargo, capacity, subtype, integer(freight_trains())],
        )
    } else {
        get_string(STR_VEHICLE_INFO_CAPACITY, [cargo, capacity, subtype])
    }
}

/// The parts of the articulated vehicle that begins with `v`.
fn articulated_vehicle(v: VehicleRef) -> impl Iterator<Item = VehicleRef> {
    std::iter::successors(Some(v), |v| v.next().filter(|v| v.is_articulated_part()))
}

/// `GetCargoSummaryOfArticulatedVehicle`: collects the cargo transported by the vehicle `v` in
/// `summary`.
fn get_cargo_summary_of_articulated_vehicle(v: VehicleRef, summary: &mut Vec<CargoSummaryItem>) {
    summary.clear();
    for v in articulated_vehicle(v) {
        if !can_carry_cargo(EngineRef::get(v.engine_type())) {
            continue;
        }

        let cargo = if v.cargo_cap() > 0 {
            v.cargo_type()
        } else {
            CargoType::INVALID_CARGO
        };
        let subtype = get_cargo_subtype_text(v);
        if !is_valid_cargo_type(cargo) && subtype == STR_EMPTY {
            continue;
        }

        let place = summary.iter().position(|item| item.cargo == cargo);
        let place = place.unwrap_or_else(|| {
            summary.push(CargoSummaryItem {
                cargo,
                subtype,
                capacity: 0,
                amount: 0,
                source: StationID::Invalid,
            });
            summary.len() - 1
        });

        let item = &mut summary[place];
        item.capacity = item.capacity.wrapping_add(v.cargo_cap().into());
        item.amount = item.amount.wrapping_add(v.cargo_stored_count());
        if item.source == StationID::Invalid {
            item.source = v.cargo_first_station();
        }
    }
}

/// `GetLengthOfArticulatedVehicle`: get the length of an articulated vehicle in pixels.
fn get_length_of_articulated_vehicle(v: VehicleRef) -> u32 {
    articulated_vehicle(v).fold(0, |length: u32, v| {
        length.wrapping_add_signed(train::get_display_image_width(v, None))
    })
}

/// The lines that the summary of a vehicle takes, which has one also without a cargo.
fn lines_of(summary: &[CargoSummaryItem]) -> usize {
    summary.len().max(1)
}

/// `GetTrainDetailsWndVScroll`: determines the number of lines in the train details window for the
/// selected details tab `det_tab` of the train `veh_id`.
pub(crate) fn get_train_details_wnd_vscroll(
    veh_id: VehicleID,
    det_tab: TrainDetailsWindowTabs,
) -> usize {
    let front = VehicleRef::get(veh_id);
    if det_tab == TrainDetailsWindowTabs::TDW_TAB_TOTALS {
        // Total cargo tab
        let mut max_cargo = [0_u32; CargoType::NUM_CARGO.base() as usize];
        let mut u = Some(front);
        while let Some(v) = u {
            let capacity = &mut max_cargo[usize::from(v.cargo_type().base())];
            *capacity = capacity.wrapping_add(v.cargo_cap().into());
            u = v.next();
        }

        // needs two more because the first line is the description string and the last is the feeder
        // share
        return max_cargo.iter().filter(|&&amount| amount != 0).count() + 2;
    }

    let mut num = 0;
    let mut summary = take_out(&CARGO_SUMMARY);
    let mut u = Some(front);
    while let Some(v) = u {
        get_cargo_summary_of_articulated_vehicle(v, &mut summary);
        num += lines_of(&summary);

        let length = get_length_of_articulated_vehicle(v);
        if length > scale_sprite_trad(TRAIN_DETAILS_MAX_INDENT).cast_unsigned() {
            num += 1;
        }
        u = v.next_vehicle();
    }
    give_back(&CARGO_SUMMARY, summary);
    num
}

/// The lines that a train's details show: how far they are scrolled, and how many fit.
#[derive(Clone, Copy)]
pub(crate) struct Scrolled {
    /// Position of scrollbar
    pub(crate) pos: i32,
    /// Number of lines currently displayed
    pub(crate) cap: i32,
}

impl Scrolled {
    /// Whether the line at the position is displayed.
    const fn is_shown(self) -> bool {
        self.pos <= 0 && self.pos > -self.cap
    }
}

/// `DrawTrainDetails`: draw the details for the given vehicle at the given position. `r` is the
/// first line of them, `vscroll` which lines are displayed, and `det_tab` the selected details tab.
pub(crate) fn draw_train_details(
    v: VehicleRef,
    r: Rect,
    vscroll: Scrolled,
    det_tab: TrainDetailsWindowTabs,
) {
    // draw the first 3 details tabs
    if det_tab == TrainDetailsWindowTabs::TDW_TAB_TOTALS {
        draw_total_cargo_tab(v, r, vscroll);
    } else {
        draw_vehicle_lines(v, r, vscroll, det_tab);
    }
}

/// The first three tabs of [`draw_train_details`]: the lines of each vehicle beside its picture.
fn draw_vehicle_lines(
    front: VehicleRef,
    r: Rect,
    mut vscroll: Scrolled,
    det_tab: TrainDetailsWindowTabs,
) {
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let line_height = r.height();
    let text_y_offset = (line_height - get_height(FontSize::FS_NORMAL)) / 2;
    let line_top = |pos: i32| r.top.wrapping_sub(line_height.wrapping_mul(pos));

    let mut summary = take_out(&CARGO_SUMMARY);
    let mut next = Some(front);
    while let Some(v) = next
        && vscroll.pos > -vscroll.cap
    {
        get_cargo_summary_of_articulated_vehicle(v, &mut summary);

        // Draw sprites
        let mut dx = draw_vehicle_sprites(v, r, vscroll, line_top(vscroll.pos));

        let separate_sprite_row = dx > scale_sprite_trad(TRAIN_DETAILS_MAX_INDENT).cast_unsigned();
        if separate_sprite_row {
            vscroll.pos -= 1;
            dx = 0;
        }

        let dimensions = widget_dimensions();
        let sprite_width = dx
            .cast_signed()
            .max(scale_sprite_trad(TRAIN_DETAILS_MIN_INDENT))
            .wrapping_add(dimensions.hsep_normal);
        let dr = r.indent(sprite_width, rtl);
        for i in 0..lines_of(&summary) {
            if vscroll.is_shown() {
                let py = line_top(vscroll.pos).wrapping_add(text_y_offset);
                if (i > 0 || separate_sprite_row) && vscroll.pos != 0 {
                    let bottom = py.wrapping_sub(dimensions.matrix.top.into());
                    let grey = get_colour_gradient(Colours::COLOUR_GREY, ColourShade::SHADE_LIGHT);
                    let line = r.with_y(bottom.wrapping_sub(1), bottom);
                    gfx_fill_rect(line, Fill::Opaque(grey));
                }
                if let Some((text, colour)) = line_of(v, det_tab, i, summary.get(i)) {
                    let style = TextStyle {
                        colour,
                        ..TextStyle::DEFAULT
                    };
                    draw_string(dr.left, dr.right, py, &text, style);
                }
            }
            vscroll.pos -= 1;
        }
        next = v.next_vehicle();
    }
    give_back(&CARGO_SUMMARY, summary);
}

/// The sprites of the articulated vehicle `v` in a line whose top is `top`, if that is displayed.
/// Returns their width.
fn draw_vehicle_sprites(v: VehicleRef, r: Rect, vscroll: Scrolled, top: i32) -> u32 {
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let sprite_y_offset = r.height() / 2;
    let mut dx = 0_u32;
    let mut px = if rtl { r.right } else { r.left };
    for u in articulated_vehicle(v) {
        let mut offset = Point::default();
        let width = train::get_display_image_width(u, Some(&mut offset));
        if vscroll.is_shown() {
            let e = EngineRef::get(v.engine_type());
            let pitch = e.traininfo_vehicle_pitch().map_or(0, scale_sprite_trad);
            let crashed = v.vehstatus().test(VehState::Crashed);
            let pal = palette_in_gui(u, crashed);
            let seq = u.get_image(direction_in_gui(), EngineImageType::EIT_IN_DETAILS);
            seq.draw(
                px.wrapping_add(if rtl { -offset.x } else { offset.x }),
                top.wrapping_add(sprite_y_offset).wrapping_add(pitch),
                pal,
                crashed,
            );
        }
        px = px.wrapping_add(if rtl { -width } else { width });
        dx = dx.wrapping_add_signed(width);
    }
    dx
}

/// The text in the line `i` of the vehicle `v` in one of the first three tabs, whose cargo is
/// `item`, if there is any, and its colour.
fn line_of(
    v: VehicleRef,
    det_tab: TrainDetailsWindowTabs,
    i: usize,
    item: Option<&CargoSummaryItem>,
) -> Option<(Vec<u8>, TextColour)> {
    match det_tab {
        TrainDetailsWindowTabs::TDW_TAB_CARGO => {
            let text =
                item.map_or_else(|| get_string(STR_QUANTITY_N_A, []), train_details_cargo_tab);
            Some((text, TextColour::TC_LIGHT_BLUE))
        }

        TrainDetailsWindowTabs::TDW_TAB_INFO => {
            (i == 0).then(|| (train_details_info_tab(v), TextColour::TC_FROMSTRING))
        }

        TrainDetailsWindowTabs::TDW_TAB_CAPACITY => {
            let text = item.map_or_else(
                || get_string(STR_VEHICLE_INFO_NO_CAPACITY, [integer(STR_EMPTY.base())]),
                train_details_capacity_tab,
            );
            Some((text, TextColour::TC_FROMSTRING))
        }

        _ => not_reached(),
    }
}

/// The last tab of [`draw_train_details`]: the cargo of the whole train.
fn draw_total_cargo_tab(front: VehicleRef, r: Rect, mut vscroll: Scrolled) {
    const NUM_CARGO: usize = CargoType::NUM_CARGO.base() as usize;
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let line_height = r.height();
    let text_y_offset = (line_height - get_height(FontSize::FS_NORMAL)) / 2;

    let mut y = r.top;
    let mut act_cargo = [0_u32; NUM_CARGO];
    let mut max_cargo = [0_u32; NUM_CARGO];
    let mut feeder_share = 0_i64;

    let mut next = Some(front);
    while let Some(u) = next {
        let cargo = usize::from(u.cargo_type().base());
        act_cargo[cargo] = act_cargo[cargo].wrapping_add(u.cargo_stored_count());
        max_cargo[cargo] = max_cargo[cargo].wrapping_add(u.cargo_cap().into());
        feeder_share = feeder_share.saturating_add(u.cargo_feeder_share());
        next = u.next();
    }

    // draw total cargo tab
    let heading = get_string(STR_VEHICLE_DETAILS_TRAIN_TOTAL_CAPACITY_TEXT, []);
    draw_string(
        r.left,
        r.right,
        y.wrapping_add(text_y_offset),
        &heading,
        TextStyle::DEFAULT,
    );
    y = y.wrapping_add(line_height);

    // Indent the total cargo capacity details
    let ir = r.indent(widget_dimensions().hsep_indent, rtl);
    for cs in iterate_sorted_cargo_specs() {
        let cargo_type = cs.index();
        let index = usize::from(cargo_type.base());
        // Only a cargo that the train can carry counts as a line.
        if max_cargo[index] == 0 {
            continue;
        }
        vscroll.pos -= 1;
        if vscroll.pos >= 0 || vscroll.pos <= -vscroll.cap {
            continue;
        }

        let cargo = integer(cargo_type.base());
        let (amount, capacity) = (integer(act_cargo[index]), integer(max_cargo[index]));
        let str = if freight_wagon_mult(cargo_type) > 1 {
            get_string(
                STR_VEHICLE_DETAILS_TRAIN_TOTAL_CAPACITY_MULT,
                [cargo, amount, cargo, capacity, integer(freight_trains())],
            )
        } else {
            get_string(
                STR_VEHICLE_DETAILS_TRAIN_TOTAL_CAPACITY,
                [cargo, amount, cargo, capacity],
            )
        };
        draw_string(
            ir.left,
            ir.right,
            y.wrapping_add(text_y_offset),
            &str,
            TextStyle::DEFAULT,
        );
        y = y.wrapping_add(line_height);
    }
    let share = get_string(
        STR_VEHICLE_INFO_FEEDER_CARGO_VALUE,
        [integer(feeder_share.cast_unsigned())],
    );
    draw_string(
        r.left,
        r.right,
        y.wrapping_add(text_y_offset),
        &share,
        TextStyle::DEFAULT,
    );
}
