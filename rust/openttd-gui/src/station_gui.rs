/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The GUI for stations (`station_gui.cpp`): the list of a company's stations, the window of a
//! station, station coverage area texts and highlight redraw checks, and the station/waypoint join
//! window (`SelectStationWindow`).
//!
//! Both list and view windows name stations by their IDs, where the original's hold
//! `const Station *`. The list can name a deleted station from a command until the next paint, so a
//! click looks it up.

mod cargo_data;
mod join;

pub(crate) use join::{
    SELECT_STATION_DESC, StationCoverageType, StationPickerCmd,
    check_redraw_rail_waypoint_coverage, check_redraw_road_waypoint_coverage,
    check_redraw_station_coverage, draw_station_coverage_area_text,
    show_select_rail_waypoint_if_needed, show_select_road_waypoint_if_needed,
    show_select_station_if_needed,
};

use crate::dropdown::{replace_drop_down_list, show_drop_down_list, show_drop_down_menu};
use crate::misc_gui::show_query_string;
use crate::vehicle_gui::list_window::show_vehicle_list_window_of_station;
use crate::viewport_gui::show_extra_viewport_window;
use cargo_data::{CargoDataEntry, CargoSortType, EntryID, NUM_COLUMNS, RowPath, SortOrder};
use openttd_core::bitmath_func::find_first_bit;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::{CargoFilterCriteria, CargoType, CargoTypes};
use openttd_kernels::company_type::{CompanyID, Owner};
use openttd_kernels::gfx_type::{Colours, FontSize, PixelColour, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, CONTRAST_THRESHOLD, CargoSpecRef, CmdOpenCloseAirport,
    CmdRenameStation, CommandCallback, Dimension, DropDownCheck, DropDownList,
    DropDownListIconItem, DropDownOption, DropDownOptions, DropDownString, Fill, FlowStatMap,
    GUIList, GameState, Listing, NWidContainerFlag, NWidContainerFlags, NWidgetPart, PAL_NONE,
    PC_GREEN, PC_RED, Point, PostedCommand, QueryStringFlag, QueryStringFlags, Rect,
    RustWindowDesc, SPR_GOTO_LOCATION, SPR_RENAME, SZSP_NONE, SetCargoBitIterator, SortButtonState,
    StationRef, TextStyle, VehicleType, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowCell, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition,
    WindowRef, allocate_window_desc_front, cargo_mask, cargo_spec_get, ceil_div, centre_bounds,
    close_window_by_id, ctrl_pressed, debug, divide_approx, draw_sprite, draw_string,
    draw_string_in, draw_string_multi_line, find_window_by_class, get_character_width,
    get_contrast_colour, get_height, get_largest_cargo_icon_size, get_string,
    get_string_bounding_box, get_string_id_bounding_box, get_string_list_bounding_box,
    get_window_class_for_vehicle_type, gfx_fill_rect, gui_zoom, is_valid_company,
    is_viewport_catchment_station, iterate_sorted_cargo_specs, iterate_sorted_standard_cargo_specs,
    local_company, make_drop_down_list_checked_item, make_drop_down_list_divider_item,
    make_drop_down_list_icon_item, make_drop_down_list_string_item, maxdim, new_window,
    scale_gui_trad, scroll_main_window_to_tile, set_viewport_catchment_station,
    set_viewport_station_rect, set_viewport_waypoint_rect, settings_client, settings_game,
    sort_button_width, to_percent8, using_wallclock_units, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::linkgraph_type::DistributionType;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::station_type::{
    MAX_LENGTH_STATION_NAME_CHARS, StationFacilities, StationFacility, StationID,
};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_ABBREV_ALL, STR_BUS, STR_BUTTON_CATCHMENT, STR_BUTTON_SORT_BY, STR_CARGO_RATING_APPALLING,
    STR_CARGO_TYPE_FILTER_ALL, STR_ERROR_CAN_T_RENAME_STATION, STR_LORRY, STR_NULL, STR_PLANE,
    STR_SHIP, STR_SORT_BY_FACILITY, STR_SORT_BY_NAME, STR_SORT_BY_RATING_MAX,
    STR_SORT_BY_RATING_MIN, STR_SORT_BY_WAITING_AVAILABLE, STR_SORT_BY_WAITING_TOTAL,
    STR_STATION_LIST_CAPTION, STR_STATION_LIST_CARGO_FILTER_ALL_AND_NO_RATING,
    STR_STATION_LIST_CARGO_FILTER_EXPAND, STR_STATION_LIST_CARGO_FILTER_MULTIPLE,
    STR_STATION_LIST_CARGO_FILTER_NO_CARGO_TYPES, STR_STATION_LIST_CARGO_FILTER_NO_RATING,
    STR_STATION_LIST_CARGO_FILTER_ONLY_NO_RATING, STR_STATION_LIST_CARGO_FILTER_SELECT_ALL,
    STR_STATION_LIST_NONE, STR_STATION_LIST_SELECT_ALL_FACILITIES_TOOLTIP,
    STR_STATION_LIST_STATION, STR_STATION_LIST_TOOLTIP,
    STR_STATION_LIST_USE_CTRL_TO_SELECT_MORE_TOOLTIP, STR_STATION_NAME,
    STR_STATION_VIEW_ACCEPTS_BUTTON, STR_STATION_VIEW_ACCEPTS_CARGO,
    STR_STATION_VIEW_ACCEPTS_TOOLTIP, STR_STATION_VIEW_CAPTION,
    STR_STATION_VIEW_CARGO_SUPPLY_RATING, STR_STATION_VIEW_CENTER_TOOLTIP,
    STR_STATION_VIEW_CLOSE_AIRPORT, STR_STATION_VIEW_CLOSE_AIRPORT_TOOLTIP,
    STR_STATION_VIEW_EDIT_STATION_SIGN, STR_STATION_VIEW_EDIT_TOOLTIP,
    STR_STATION_VIEW_EXCLUSIVE_RIGHTS_COMPANY, STR_STATION_VIEW_EXCLUSIVE_RIGHTS_SELF,
    STR_STATION_VIEW_FROM, STR_STATION_VIEW_FROM_ANY, STR_STATION_VIEW_FROM_HERE,
    STR_STATION_VIEW_GROUP, STR_STATION_VIEW_GROUP_D_S_V, STR_STATION_VIEW_GROUP_D_V_S,
    STR_STATION_VIEW_GROUP_S_D_V, STR_STATION_VIEW_GROUP_S_V_D, STR_STATION_VIEW_GROUP_V_D_S,
    STR_STATION_VIEW_GROUP_V_S_D, STR_STATION_VIEW_NONSTOP, STR_STATION_VIEW_PLANNED_AMOUNT,
    STR_STATION_VIEW_PLANNED_STATION, STR_STATION_VIEW_RATINGS_BUTTON,
    STR_STATION_VIEW_RATINGS_TOOLTIP, STR_STATION_VIEW_RESERVED,
    STR_STATION_VIEW_SCHEDULED_AIRCRAFT_TOOLTIP, STR_STATION_VIEW_SCHEDULED_ROAD_VEHICLES_TOOLTIP,
    STR_STATION_VIEW_SCHEDULED_SHIPS_TOOLTIP, STR_STATION_VIEW_SCHEDULED_TRAINS_TOOLTIP,
    STR_STATION_VIEW_SUPPLY_RATINGS_TITLE_MINUTE, STR_STATION_VIEW_SUPPLY_RATINGS_TITLE_MONTH,
    STR_STATION_VIEW_TO, STR_STATION_VIEW_TO_ANY, STR_STATION_VIEW_TO_HERE, STR_STATION_VIEW_VIA,
    STR_STATION_VIEW_VIA_ANY, STR_STATION_VIEW_VIA_HERE, STR_STATION_VIEW_WAITING_AMOUNT,
    STR_STATION_VIEW_WAITING_CARGO, STR_STATION_VIEW_WAITING_STATION, STR_TOOLTIP_CATCHMENT,
    STR_TOOLTIP_GROUP_ORDER, STR_TOOLTIP_SORT_CRITERIA, STR_TOOLTIP_SORT_ORDER, STR_TRAIN,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::vehiclelist::{VehicleListIdentifier, VehicleListType};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_aspect, set_fill,
    set_minimal_size, set_resize, set_scrollbar, set_sprite_tip, set_string_tip, set_text_style,
    set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_QS_MOVE, WID_STL_AIRPLANE, WID_STL_BUS, WID_STL_CAPTION, WID_STL_CARGODROPDOWN,
    WID_STL_FACILALL, WID_STL_LIST, WID_STL_SCROLLBAR, WID_STL_SHIP, WID_STL_SORTBY,
    WID_STL_SORTDROPBTN, WID_STL_TRAIN, WID_STL_TRUCK, WID_SV_ACCEPT_RATING_LIST,
    WID_SV_ACCEPTS_RATINGS, WID_SV_CAPTION, WID_SV_CATCHMENT, WID_SV_CLOSE_AIRPORT,
    WID_SV_CLOSE_AIRPORT_SEL, WID_SV_GROUP, WID_SV_GROUP_BY, WID_SV_LOCATION, WID_SV_PLANES,
    WID_SV_RENAME, WID_SV_ROADVEHS, WID_SV_SCROLLBAR, WID_SV_SHIPS, WID_SV_SORT_BY,
    WID_SV_SORT_ORDER, WID_SV_TRAINS, WID_SV_WAITING,
};
use openttd_kernels::zoom_func::scale_sprite_trad;
use std::cell::Cell;

/// `MAX_LENGTH_STATION_NAME_CHARS`, as the `uint` that `ShowQueryString` takes.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's conversion of the constant 32"
)]
pub(crate) const MAX_NAME_CHARS: u32 = MAX_LENGTH_STATION_NAME_CHARS as u32;

/// Draw small boxes of cargo amount and ratings data at the given coordinates
/// (`StationsWndShowStationRating`). If amount exceeds 576 units, it is shown 'full', same goes for
/// the rating: at above 90% orso (224) it is also 'full'.
///
/// The box is between `left` and `right`, with its top at `y`.
fn stations_wnd_show_station_rating(
    (left, right): (i32, i32),
    mut y: i32,
    cs: CargoSpecRef,
    amount: u32,
    rating: u8,
) {
    /// number of units to show station as 'full'
    const UNITS_FULL: u32 = 576;
    /// rating needed so it is shown as 'full'
    const RATING_FULL: u32 = 224;

    if !cs.is_valid() {
        return;
    }

    let padding = scale_gui_trad(1);
    let width = right.wrapping_sub(left);
    let colour = PixelColour {
        p: cs.rating_colour(),
    };
    let tc = get_contrast_colour(colour, CONTRAST_THRESHOLD);
    let share = |part: u32, width: i32, full: u32| {
        (part.wrapping_mul(width.cast_unsigned()) / full).cast_signed()
    };
    let w = share(amount.wrapping_add(5).min(UNITS_FULL), width, UNITS_FULL);

    let height = get_height(FontSize::FS_SMALL) + padding - 1;
    let fill = |left: i32, top: i32, right: i32, bottom: i32, colour: PixelColour| {
        let area = Rect {
            left,
            top,
            right,
            bottom,
        };
        gfx_fill_rect(area, Fill::Opaque(colour));
    };

    if amount > 30 {
        // Draw total cargo (limited) on station
        fill(left, y, left + w - 1, y + height, colour);
    } else {
        // Draw a (scaled) one pixel-wide bar of additional cargo meter, useful for stations with
        // only a small amount (<=30)
        let rest = scale_gui_trad(amount.cast_signed()) / 5;
        if rest != 0 {
            fill(
                left,
                y + height - rest,
                left + padding - 1,
                y + height,
                colour,
            );
        }
    }

    draw_string(
        left + padding,
        right,
        y,
        &get_string(cs.abbrev(), []),
        TextStyle {
            colour: tc,
            align: StringAlignment::SA_CENTER,
            underline: false,
            fontsize: FontSize::FS_SMALL,
        },
    );

    // Draw green/red ratings bar (fits under the waiting bar)
    y += height + padding + 1;
    fill(
        left + padding,
        y,
        right - padding - 1,
        y + padding - 1,
        PC_RED,
    );
    let w = share(
        u32::from(rating).min(RATING_FULL),
        width - padding - padding,
        RATING_FULL,
    );
    if w != 0 {
        fill(left + padding, y, left + w - 1, y + padding - 1, PC_GREEN);
    }
}

/// `CompanyStationsWindow::FilterState`: runtime saved values.
#[derive(Clone, Copy, Debug)]
struct FilterState {
    last_sorting: Listing,
    /// types of stations of interest
    facilities: StationFacilities,
    /// Whether we should include stations with no cargo rating.
    include_no_rating: bool,
    /// bitmap of cargo types to include
    cargoes: CargoTypes,
}

/// Every facility that has a button in the list of stations.
const ALL_FACILITIES: StationFacilities = StationFacilities::EMPTY
    .with(StationFacilities::from_element(StationFacility::Train))
    .with(StationFacilities::from_element(StationFacility::TruckStop))
    .with(StationFacilities::from_element(StationFacility::BusStop))
    .with(StationFacilities::from_element(StationFacility::Airport))
    .with(StationFacilities::from_element(StationFacility::Dock));

/// `CompanyStationsWindow::initial_state`: the filter of the list that closed last.
static INITIAL_STATE: GameState<FilterState> = GameState::new(FilterState {
    last_sorting: Listing {
        order: false,
        criteria: 0,
    },
    facilities: ALL_FACILITIES,
    include_no_rating: true,
    cargoes: CargoTypes::ALL_CARGOTYPES,
});

/// `CompanyStationsWindow::sorter_names`: constants for sorting stations.
const SORTER_NAMES: [StringID; 6] = [
    STR_SORT_BY_NAME,
    STR_SORT_BY_FACILITY,
    STR_SORT_BY_WAITING_TOTAL,
    STR_SORT_BY_WAITING_AVAILABLE,
    STR_SORT_BY_RATING_MAX,
    STR_SORT_BY_RATING_MIN,
];

/// `GUIStationList::SortFunction`: whether the first station stands before the second.
type SortFunction = fn(StationRef, StationRef, CargoTypes) -> bool;

/// `CompanyStationsWindow::sorter_funcs`: available station sorting functions.
const SORTER_FUNCS: [SortFunction; 6] = [
    station_name_sorter,
    station_type_sorter,
    station_waiting_total_sorter,
    station_waiting_available_sorter,
    station_rating_max_sorter,
    station_rating_min_sorter,
];

/// Every cargo slot.
fn all_cargoes() -> impl Iterator<Item = CargoType> {
    (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base)
}

/// `StationNameSorter`: sort stations by their name.
fn station_name_sorter(a: StationRef, b: StationRef, _: CargoTypes) -> bool {
    // Sort by name (natural sorting).
    let r = a.compare_names(b);
    if r == 0 {
        return a.index() < b.index();
    }
    r < 0
}

/// `StationTypeSorter`: sort stations by their type.
fn station_type_sorter(a: StationRef, b: StationRef, _: CargoTypes) -> bool {
    a.facilities() < b.facilities()
}

/// The difference of the cargo of two stations, summed as the original's `int`.
fn difference(cargo_filter: CargoTypes, difference_of: impl Fn(CargoType) -> u32) -> i32 {
    SetCargoBitIterator::new(cargo_filter)
        .fold(0_u32, |diff, cargo| diff.wrapping_add(difference_of(cargo)))
        .cast_signed()
}

/// `StationWaitingTotalSorter`: sort stations by their waiting cargo.
fn station_waiting_total_sorter(a: StationRef, b: StationRef, cargo_filter: CargoTypes) -> bool {
    difference(cargo_filter, |cargo| {
        a.total_count(cargo).wrapping_sub(b.total_count(cargo))
    }) < 0
}

/// `StationWaitingAvailableSorter`: sort stations by their available waiting cargo.
fn station_waiting_available_sorter(
    a: StationRef,
    b: StationRef,
    cargo_filter: CargoTypes,
) -> bool {
    difference(cargo_filter, |cargo| {
        a.available_count(cargo)
            .wrapping_sub(b.available_count(cargo))
    }) < 0
}

/// The ratings of a station for the cargoes of a filter.
fn ratings(st: StationRef, cargo_filter: CargoTypes) -> impl Iterator<Item = u8> {
    SetCargoBitIterator::new(cargo_filter)
        .filter(move |&cargo| st.has_rating(cargo))
        .map(move |cargo| st.rating(cargo))
}

/// `StationRatingMaxSorter`: sort stations by their rating.
fn station_rating_max_sorter(a: StationRef, b: StationRef, cargo_filter: CargoTypes) -> bool {
    let maxr = |st| ratings(st, cargo_filter).fold(0, u8::max);
    maxr(a) < maxr(b)
}

/// `StationRatingMinSorter`: sort stations by their rating.
fn station_rating_min_sorter(a: StationRef, b: StationRef, cargo_filter: CargoTypes) -> bool {
    let minr = |st| ratings(st, cargo_filter).fold(255, u8::min);
    minr(a) > minr(b)
}

/// `CompanyStationsWindow`: the list of stations per company.
struct CompanyStationsWindow {
    /// The filter; its `last_sorting` counts only where the window opens and closes.
    filter: Cell<FilterState>,
    stations: WindowCell<GUIList<StationID>>,
    rating_width: Cell<u32>,
    filter_expanded: Cell<bool>,
    /// Number of stations with a rating for each cargo type.
    stations_per_cargo_type: Cell<[u16; CargoType::NUM_CARGO.base() as usize]>,
    /// Number of stations without a rating.
    stations_per_cargo_type_no_rating: Cell<u16>,
}

impl CompanyStationsWindow {
    /// The constructor.
    #[expect(unsafe_code, reason = "loads the module's static")]
    fn open(window_number: WindowNumber) -> WindowRef {
        // Load initial filter state.
        // SAFETY: The contract of `GameState`; the load takes no reference.
        let filter = with_valid_cargoes(unsafe { INITIAL_STATE.get().read() });
        new_window(
            &COMPANY_STATIONS_DESC,
            |_| {
                let mut stations = GUIList::new();
                stations.set_listing(filter.last_sorting);
                stations.force_rebuild();
                stations.need_resort();
                Self {
                    filter: Cell::new(filter),
                    stations: WindowCell::new(stations),
                    rating_width: Cell::new(0),
                    filter_expanded: Cell::new(false),
                    stations_per_cargo_type: Cell::new([0; _]),
                    stations_per_cargo_type_no_rating: Cell::new(0),
                }
            },
            |this, w| {
                this.sort_stations_list(w);

                w.create_nested_tree();
                w.finish_init_nested(window_number);
                w.set_owner(company_of(window_number));

                let filter = with_valid_cargoes(this.filter.get());
                this.filter.set(filter);

                for (widget, facility) in FACILITY_BUTTONS {
                    if filter.facilities.test(facility) {
                        w.lower_widget(widget);
                    }
                }

                this.show_sorter_name(w);
            },
        )
    }

    /// Write the name of the order on the button that opens the orders.
    fn show_sorter_name(&self, w: WindowRef) {
        let sort_type = self.stations.with(GUIList::sort_type);
        w.core_widget(WID_STL_SORTDROPBTN)
            .set_string(SORTER_NAMES[usize::from(sort_type)]);
    }

    /// `BuildStationsList`: (re)build station list of the company `owner`.
    fn build_stations_list(&self, w: WindowRef, owner: Owner) {
        if !self.stations.with(GUIList::need_rebuild) {
            return;
        }

        debug!(
            misc,
            3,
            "Building station list for company {}",
            owner.base()
        );

        let filter = self.filter.get();
        let mut per_cargo_type = [0_u16; _];
        let mut no_rating = 0_u16;

        self.stations.with_mut(|stations| {
            stations.clear();

            for st in StationRef::iterate() {
                // only stations with selected facilities
                if !filter.facilities.any(st.facilities()) {
                    continue;
                }
                if st.owner() != owner
                    && !(st.owner() == Owner::OWNER_NONE && st.is_in_use_by(owner))
                {
                    continue;
                }

                // Add to the station/cargo counts.
                let mut has_rating = false;
                let mut is_shown = false;
                for cargo in all_cargoes().filter(|&cargo| st.has_rating(cargo)) {
                    per_cargo_type[usize::from(cargo.base())] += 1;
                    has_rating = true;
                    is_shown |= filter.cargoes.has_bit(cargo);
                }
                // Stations with no cargo rating.
                if !has_rating {
                    is_shown = filter.include_no_rating;
                    no_rating += 1;
                }
                if is_shown {
                    stations.push(st.index());
                }
            }

            stations.rebuild_done();

            // Update the scrollbar
            w.scrollbar(WID_STL_SCROLLBAR).set_count(stations.len());
        });

        self.stations_per_cargo_type.set(per_cargo_type);
        self.stations_per_cargo_type_no_rating.set(no_rating);
    }

    /// `SortStationsList`: sort the stations list.
    fn sort_stations_list(&self, w: WindowRef) {
        let cargoes = self.filter.get().cargoes;
        let is_sorted = self.stations.with_mut(|stations| {
            let sorter = SORTER_FUNCS[usize::from(stations.sort_type())];
            stations.sort(|&a, &b| sorter(StationRef::get(a), StationRef::get(b), cargoes))
        });
        if !is_sorted {
            return;
        }

        // Set the modified widget dirty
        w.set_widget_dirty(WID_STL_LIST);
    }

    /// `BuildCargoDropDownList`.
    fn build_cargo_drop_down_list(&self) -> DropDownList {
        /// Define a custom item consisting of check mark, count string, icon and name string.
        type DropDownListCargoItem = DropDownCheck<DropDownString<DropDownListIconItem, true>>;

        let filter = self.filter.get();
        let expanded = self.filter_expanded.get();
        let small_number = |count: u16| (FontSize::FS_SMALL, count.to_string().into_bytes());

        let mut list = DropDownList::new();
        list.push(make_drop_down_list_string_item(
            get_string(STR_STATION_LIST_CARGO_FILTER_SELECT_ALL, []),
            CargoFilterCriteria::CF_SELECT_ALL.base().into(),
            false,
            false,
        ));
        list.push(make_drop_down_list_divider_item());

        let mut any_hidden = false;

        let count = self.stations_per_cargo_type_no_rating.get();
        if count == 0 && !expanded {
            any_hidden = true;
        } else {
            let (fontsize, number) = small_number(count);
            list.push(DropDownString::<_, true>::with_font_size(
                fontsize,
                number,
                make_drop_down_list_checked_item(
                    filter.include_no_rating,
                    get_string(STR_STATION_LIST_CARGO_FILTER_NO_RATING, []),
                    CargoFilterCriteria::CF_NO_RATING.base().into(),
                    false,
                    count == 0,
                    0,
                ),
            ));
        }

        let d = get_largest_cargo_icon_size();
        let per_cargo_type = self.stations_per_cargo_type.get();
        for cs in iterate_sorted_cargo_specs() {
            let cargo = cs.index();
            let count = per_cargo_type[usize::from(cargo.base())];
            if count == 0 && !expanded {
                any_hidden = true;
            } else {
                let (fontsize, number) = small_number(count);
                let item: DropDownListCargoItem = DropDownCheck::new(
                    filter.cargoes.has_bit(cargo),
                    DropDownString::with_font_size(
                        fontsize,
                        number,
                        make_drop_down_list_icon_item(
                            Some(d),
                            (cs.get_cargo_icon(), PAL_NONE),
                            get_string(cs.name(), []),
                            cargo.base().into(),
                            false,
                            count == 0,
                        ),
                    ),
                );
                list.push(item);
            }
        }

        if !expanded && any_hidden {
            if list.len() > 2 {
                list.push(make_drop_down_list_divider_item());
            }
            list.push(make_drop_down_list_string_item(
                get_string(STR_STATION_LIST_CARGO_FILTER_EXPAND, []),
                CargoFilterCriteria::CF_EXPAND_LIST.base().into(),
                false,
                false,
            ));
        }

        list
    }

    /// Change the facilities of the filter, and rebuild the list.
    fn filter_facilities(&self, w: WindowRef, facilities: StationFacilities) {
        self.filter.set(FilterState {
            facilities,
            ..self.filter.get()
        });
        self.stations.with_mut(GUIList::force_rebuild);
        w.set_dirty();
    }

    /// A choice in the list of cargoes.
    fn select_cargo(&self, w: WindowRef, index: i32) {
        const NUM_CARGO: i32 = CargoType::NUM_CARGO.base() as i32;
        const CF_NO_RATING: i32 = CargoFilterCriteria::CF_NO_RATING.base() as i32;
        const CF_SELECT_ALL: i32 = CargoFilterCriteria::CF_SELECT_ALL.base() as i32;
        const CF_EXPAND_LIST: i32 = CargoFilterCriteria::CF_EXPAND_LIST.base() as i32;

        let oldstate = self.filter.get();
        let mut filter = oldstate;

        match index {
            0..NUM_CARGO => {
                let cargo = CargoType::from_base(chosen(index));
                if ctrl_pressed() {
                    filter.cargoes.toggle_bit(cargo);
                } else {
                    filter.cargoes = CargoTypes::from_base(0);
                    filter.cargoes.set_bit(cargo);
                    filter.include_no_rating = false;
                }
            }
            CF_NO_RATING => {
                if ctrl_pressed() {
                    filter.include_no_rating = !filter.include_no_rating;
                } else {
                    filter.include_no_rating = true;
                    filter.cargoes = CargoTypes::from_base(0);
                }
            }
            CF_SELECT_ALL => {
                filter.cargoes = cargo_mask();
                filter.include_no_rating = true;
            }
            CF_EXPAND_LIST => {
                self.filter_expanded.set(true);
                replace_drop_down_list(w, self.build_cargo_drop_down_list(), None);
                return;
            }
            _ => {}
        }
        self.filter.set(filter);

        if oldstate.cargoes != filter.cargoes
            || oldstate.include_no_rating != filter.include_no_rating
        {
            self.stations.with_mut(GUIList::force_rebuild);
            w.set_dirty();

            // Only refresh the list if it's changed.
            if ctrl_pressed() {
                replace_drop_down_list(w, self.build_cargo_drop_down_list(), None);
            }
        }

        // Always close the list if ctrl is not pressed.
        if !ctrl_pressed() {
            w.close_child_windows(WindowClass::WC_DROPDOWN_MENU);
        }
    }

    /// Draw the stations that the scrollbar shows.
    fn draw_stations(&self, w: WindowRef, r: Rect) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let dimensions = widget_dimensions();
        let mut tr = r.shrink(dimensions.framerect);
        let line_height = w.core_widget(WID_STL_LIST).resize_y().cast_signed();
        // Spacing between station name and first rating graph.
        let text_spacing = dimensions.hsep_wide;
        // The width of a rating graph, and the spacing between additional ones.
        let rating_width = self.rating_width.get().cast_signed();
        let rating_step = rating_width + dimensions.hsep_normal;
        let text_offset = (line_height - get_height(FontSize::FS_NORMAL)) / 2;

        let vscroll = w.scrollbar(WID_STL_SCROLLBAR);
        self.stations.with(|stations| {
            for &index in &stations[vscroll.visible_range(stations.len())] {
                let st = StationRef::get(index);
                native_assert!(st.xy() != TileIndex::INVALID_TILE);

                // Do not do the complex check HasStationInUse here, it may be even false when the
                // order had been removed and the station list hasn't been removed yet
                native_assert!(st.owner() == w.owner() || st.owner() == Owner::OWNER_NONE);

                let name = get_string(
                    STR_STATION_LIST_STATION,
                    [
                        Integer(index.base().into()),
                        Integer(st.facilities().base().into()),
                    ],
                );
                let mut x = draw_string(
                    tr.left,
                    tr.right,
                    tr.top + text_offset,
                    &name,
                    TextStyle::DEFAULT,
                );
                x += if rtl { -text_spacing } else { text_spacing };

                // show cargo waiting and station ratings
                for cs in iterate_sorted_standard_cargo_specs() {
                    let cargo = cs.index();
                    if !st.has_rating(cargo) {
                        continue;
                    }
                    // For RTL we work in exactly the opposite direction. So decrement the space
                    // needed first, then draw to the left instead of drawing to the left and then
                    // incrementing the space.
                    if rtl {
                        x -= rating_step;
                        if x < tr.left {
                            break;
                        }
                    }
                    stations_wnd_show_station_rating(
                        (x, x + rating_width),
                        tr.top,
                        cs,
                        st.total_count(cargo),
                        st.rating(cargo),
                    );
                    if !rtl {
                        x += rating_step;
                        if x > tr.right {
                            break;
                        }
                    }
                }
                tr.top += line_height;
            }
        });

        // company has no stations
        if vscroll.count() == 0 {
            draw_string(
                tr.left,
                tr.right,
                tr.top + text_offset,
                &get_string(STR_STATION_LIST_NONE, []),
                TextStyle::DEFAULT,
            );
        }
    }
}

/// The filter, with the cargoes that exist in place of every slot.
fn with_valid_cargoes(filter: FilterState) -> FilterState {
    if filter.cargoes != CargoTypes::ALL_CARGOTYPES {
        return filter;
    }
    FilterState {
        cargoes: cargo_mask(),
        ..filter
    }
}

/// The company whose stations a window of this number lists.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of the WindowNumber to Owner, a uint8_t"
)]
const fn company_of(window_number: WindowNumber) -> Owner {
    Owner::from_base(window_number.base() as u8)
}

/// The button of each facility.
const FACILITY_BUTTONS: [(WidgetID, StationFacility); 5] = [
    (WID_STL_TRAIN, StationFacility::Train),
    (WID_STL_TRUCK, StationFacility::TruckStop),
    (WID_STL_BUS, StationFacility::BusStop),
    (WID_STL_AIRPLANE, StationFacility::Airport),
    (WID_STL_SHIP, StationFacility::Dock),
];

impl Drop for CompanyStationsWindow {
    /// The destructor.
    #[expect(unsafe_code, reason = "stores to the module's static")]
    fn drop(&mut self) {
        // Save filter state.
        let filter = FilterState {
            last_sorting: self.stations.with(GUIList::get_listing),
            ..self.filter.get()
        };
        // SAFETY: The contract of `GameState`; one store.
        unsafe { INITIAL_STATE.get().write(filter) };
    }
}

impl WindowHandler for CompanyStationsWindow {
    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_STL_SORTBY => {
                let text = get_string(w.core_widget(widget).string(), []);
                let mut d = get_string_bounding_box(&text, FontSize::FS_NORMAL);
                // Doubled since the string is centred and it also looks better.
                d.width += size.padding.width + sort_button_width() * 2;
                d.height += size.padding.height;
                size.size = maxdim(size.size, d);
            }

            WID_STL_SORTDROPBTN => {
                let mut d = get_string_list_bounding_box(&SORTER_NAMES, FontSize::FS_NORMAL);
                d.width += size.padding.width;
                d.height += size.padding.height;
                size.size = maxdim(size.size, d);
            }

            WID_STL_LIST => {
                let height = get_height(FontSize::FS_NORMAL)
                    .max(get_height(FontSize::FS_SMALL) + scale_gui_trad(3))
                    .cast_unsigned();
                size.fill.height = height;
                size.resize.height = height;
                size.size.height = size.padding.height + 5 * height;

                // Determine appropriate width for mini station rating graph
                let rating_width = iterate_sorted_standard_cargo_specs().fold(0, |width, cs| {
                    width.max(get_string_id_bounding_box(cs.abbrev(), FontSize::FS_SMALL).width)
                });
                // Approximately match original 16 pixel wide rating bars by multiplying string
                // width by 1.6
                self.rating_width.set(rating_width * 16 / 10);
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        self.build_stations_list(w, company_of(w.window_number()));
        self.sort_stations_list(w);

        w.draw_widgets();
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_STL_SORTBY => {
                // draw arrow pointing up/down for ascending/descending sorting
                let state = if self.stations.with(GUIList::is_desc_sort_order) {
                    SortButtonState::SBS_DOWN
                } else {
                    SortButtonState::SBS_UP
                };
                w.draw_sort_button_state(WID_STL_SORTBY, state);
            }

            WID_STL_LIST => self.draw_stations(w, r),

            _ => {}
        }
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_STL_CAPTION {
            let count = i64::from(w.scrollbar(WID_STL_SCROLLBAR).count());
            let company = company_of(w.window_number());
            return get_string(
                STR_STATION_LIST_CAPTION,
                [
                    Integer(company.base().into()),
                    Integer(count.cast_unsigned()),
                ],
            );
        }

        if widget == WID_STL_CARGODROPDOWN {
            let FilterState {
                cargoes,
                include_no_rating,
                ..
            } = self.filter.get();
            let string = if cargoes == CargoTypes::from_base(0) {
                if include_no_rating {
                    STR_STATION_LIST_CARGO_FILTER_ONLY_NO_RATING
                } else {
                    STR_STATION_LIST_CARGO_FILTER_NO_CARGO_TYPES
                }
            } else if cargoes == cargo_mask() {
                if include_no_rating {
                    STR_STATION_LIST_CARGO_FILTER_ALL_AND_NO_RATING
                } else {
                    STR_CARGO_TYPE_FILTER_ALL
                }
            } else if cargoes.base().is_power_of_two() && !include_no_rating {
                let cargo = CargoType::from_base(find_first_bit(cargoes.base()));
                cargo_spec_get(cargo).name()
            } else {
                STR_STATION_LIST_CARGO_FILTER_MULTIPLE
            };
            return get_string(string, []);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_STL_LIST => {
                let clicked = self.stations.with(|stations| {
                    let place = w.scrollbar(WID_STL_SCROLLBAR).scrolled_item(
                        stations.len(),
                        pt.y,
                        w,
                        WID_STL_LIST,
                        widget_dimensions().framerect.top.into(),
                        -1,
                    );
                    place.map(|place| stations[place])
                });
                // The station may be deleted since the list was painted. The original reads it still.
                let Some(st) = clicked.and_then(StationRef::get_if_valid) else {
                    return; // click out of list bound
                };

                // do not check HasStationInUse - it is slow and may be invalid
                native_assert!(
                    st.owner() == company_of(w.window_number()) || st.owner() == Owner::OWNER_NONE
                );

                if ctrl_pressed() {
                    show_extra_viewport_window(st.xy());
                } else {
                    scroll_main_window_to_tile(st.xy(), false);
                }
            }

            WID_STL_TRAIN | WID_STL_TRUCK | WID_STL_BUS | WID_STL_AIRPLANE | WID_STL_SHIP => {
                let Some(&(_, facility)) = FACILITY_BUTTONS.iter().find(|row| row.0 == widget)
                else {
                    return;
                };
                let facilities = self.filter.get().facilities;
                if ctrl_pressed() {
                    w.toggle_widget_lowered_state(widget);
                    self.filter_facilities(w, facilities.flip(facility));
                } else {
                    for (button, facility) in FACILITY_BUTTONS {
                        if facilities.test(facility) {
                            w.raise_widget(button);
                        }
                    }
                    w.lower_widget(widget);
                    self.filter_facilities(w, StationFacilities::from_element(facility));
                }
            }

            WID_STL_FACILALL => {
                for (button, _) in FACILITY_BUTTONS {
                    w.lower_widget(button);
                }

                self.filter_facilities(w, ALL_FACILITIES);
            }

            // flip sorting method asc/desc
            WID_STL_SORTBY => {
                self.stations.with_mut(GUIList::toggle_sort_order);
                w.set_dirty();
            }

            // select sorting criteria dropdown menu
            WID_STL_SORTDROPBTN => {
                let selected = self.stations.with(GUIList::sort_type).into();
                show_drop_down_menu(w, &SORTER_NAMES, selected, WID_STL_SORTDROPBTN, 0, 0, 0);
            }

            WID_STL_CARGODROPDOWN => {
                self.filter_expanded.set(false);
                let list = self.build_cargo_drop_down_list();
                let options = DropDownOptions::from_element(DropDownOption::Persist);
                show_drop_down_list(w, list, -1, widget, 0, options);
            }

            _ => {}
        }
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if widget == WID_STL_SORTDROPBTN
            && i32::from(self.stations.with(GUIList::sort_type)) != index
        {
            let n_type = chosen(index);
            self.stations
                .with_mut(|stations| stations.set_sort_type(n_type, SORTER_FUNCS.len()));

            // Display the current sort variant
            self.show_sorter_name(w);

            w.set_dirty();
        }

        if widget == WID_STL_CARGODROPDOWN {
            self.select_cargo(w, index);
        }
    }

    fn on_game_tick(&self, w: WindowRef) {
        if self.stations.with_mut(GUIList::need_resort) {
            debug!(
                misc,
                3,
                "Periodic rebuild station list company {}",
                w.window_number().base()
            );
            w.set_dirty();
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_STL_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_STL_LIST,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }

    fn on_invalidate_data(&self, _w: WindowRef, data: i32, _gui_scope: bool) {
        self.stations.with_mut(|stations| {
            if data == 0 {
                // This needs to be done in command-scope to enforce rebuilding before resorting
                // invalid data
                stations.force_rebuild();
            } else {
                stations.force_resort();
            }
        });
    }
}

/// The widgets of the list of stations.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_COMPANY_STATIONS_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_STL_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_STL_TRAIN), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_TRAIN, STR_STATION_LIST_USE_CTRL_TO_SELECT_MORE_TOOLTIP), set_fill(0, 1),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_STL_TRUCK), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_LORRY, STR_STATION_LIST_USE_CTRL_TO_SELECT_MORE_TOOLTIP), set_fill(0, 1),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_STL_BUS), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BUS, STR_STATION_LIST_USE_CTRL_TO_SELECT_MORE_TOOLTIP), set_fill(0, 1),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_STL_SHIP), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_SHIP, STR_STATION_LIST_USE_CTRL_TO_SELECT_MORE_TOOLTIP), set_fill(0, 1),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_STL_AIRPLANE), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_PLANE, STR_STATION_LIST_USE_CTRL_TO_SELECT_MORE_TOOLTIP), set_fill(0, 1),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_STL_FACILALL), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_ABBREV_ALL, STR_STATION_LIST_SELECT_ALL_FACILITIES_TOOLTIP), set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL), set_fill(0, 1),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_minimal_size(5, 0), set_fill(0, 1), end_container(),
        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_STL_CARGODROPDOWN), set_fill(1, 0), set_tool_tip(STR_STATION_LIST_USE_CTRL_TO_SELECT_MORE_TOOLTIP),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_resize(1, 0), set_fill(1, 1), end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_STL_SORTBY), set_minimal_size(81, 12), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER),
        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_STL_SORTDROPBTN), set_minimal_size(163, 12), set_string_tip(STR_SORT_BY_NAME, STR_TOOLTIP_SORT_CRITERIA), // widget_data gets overwritten.
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_resize(1, 0), set_fill(1, 1), end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_STL_LIST), set_minimal_size(346, 125), set_resize(1, 10), set_tool_tip(STR_STATION_LIST_TOOLTIP), set_scrollbar(WID_STL_SCROLLBAR), end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_STL_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
        end_container(),
    end_container(),
];

/// `_company_stations_desc`: the description of the list of stations.
pub(crate) static COMPANY_STATIONS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "list_stations",
    (358, 162),
    WindowClass::WC_STATION_LIST,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_COMPANY_STATIONS_WIDGETS,
);

/// `ShowCompanyStations`: opens window with list of company's stations.
pub(crate) fn show_company_stations(company: CompanyID) {
    if !is_valid_company(company) {
        return;
    }

    allocate_window_desc_front(
        &COMPANY_STATIONS_DESC,
        WindowNumber::from_base(company.base().into()),
        CompanyStationsWindow::open,
    );
}

/// `StationViewWindow::Grouping`: type of grouping used in each of the "columns".
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Grouping(u8);

impl Grouping {
    /// Group by source of cargo ("from").
    const GR_SOURCE: Self = Self(0);
    /// Group by next station ("via").
    const GR_NEXT: Self = Self(1);
    /// Group by estimated final destination ("to").
    const GR_DESTINATION: Self = Self(2);
    /// Group by cargo type.
    const GR_CARGO: Self = Self(3);
}

/// `StationViewWindow::Mode`: display mode of the cargo view.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mode(u8);

impl Mode {
    /// Show cargo waiting at the station.
    const MODE_WAITING: Self = Self(0);
    /// Show cargo planned to pass through the station.
    const MODE_PLANNED: Self = Self(1);
}

/// `StationViewWindow::sort_names`: names of the sorting options in the dropdown, and what each
/// selects.
const SORTINGS: [(StringID, Mode, CargoSortType); 4] = [
    (
        STR_STATION_VIEW_WAITING_STATION,
        Mode::MODE_WAITING,
        CargoSortType::AsGrouping,
    ),
    (
        STR_STATION_VIEW_WAITING_AMOUNT,
        Mode::MODE_WAITING,
        CargoSortType::Count,
    ),
    (
        STR_STATION_VIEW_PLANNED_STATION,
        Mode::MODE_PLANNED,
        CargoSortType::AsGrouping,
    ),
    (
        STR_STATION_VIEW_PLANNED_AMOUNT,
        Mode::MODE_PLANNED,
        CargoSortType::Count,
    ),
];

/// `StationViewWindow::group_names`: names of the grouping options in the dropdown, and the grouping
/// of the columns behind the first for each.
const GROUPINGS: [(StringID, [Grouping; NUM_COLUMNS - 1]); 6] = {
    const S: Grouping = Grouping::GR_SOURCE;
    const V: Grouping = Grouping::GR_NEXT;
    const D: Grouping = Grouping::GR_DESTINATION;
    [
        (STR_STATION_VIEW_GROUP_S_V_D, [S, V, D]),
        (STR_STATION_VIEW_GROUP_S_D_V, [S, D, V]),
        (STR_STATION_VIEW_GROUP_V_S_D, [V, S, D]),
        (STR_STATION_VIEW_GROUP_V_D_S, [V, D, S]),
        (STR_STATION_VIEW_GROUP_D_S_V, [D, S, V]),
        (STR_STATION_VIEW_GROUP_D_V_S, [D, V, S]),
    ]
};

/// `StationViewWindow::RATING_LINES`: height in lines of the cargo ratings view.
const RATING_LINES: i32 = 13;
/// `StationViewWindow::ACCEPTS_LINES`: height in lines of the accepted cargo view.
const ACCEPTS_LINES: i32 = 3;

/// An amount of cargo to show, and what characterizes it.
#[derive(Clone, Copy, Debug)]
struct CargoAmount {
    cargo: CargoType,
    /// Source station of the cargo.
    source: StationID,
    /// Next station the cargo will visit.
    next: StationID,
    /// Final destination of the cargo.
    dest: StationID,
    count: u32,
}

/// Where the rows of cargo are drawn.
#[derive(Clone, Copy, Debug)]
struct RowArea {
    w: WindowRef,
    /// Screen rectangle to draw into.
    r: Rect,
    /// Maximum row to be drawn.
    maxrows: i32,
}

/// `StationViewWindow`: the window of a station.
struct StationViewWindow {
    /// The width allocated to the expand/shrink 'button'
    expand_shrink_width: Cell<i32>,
    /// Number of lines in the cargo ratings view.
    rating_lines: Cell<i32>,
    /// Number of lines in the accepted cargo view.
    accepts_lines: Cell<i32>,
    /// Height of a cargo line.
    line_height: Cell<i32>,
    /// Size of largest cargo icon.
    cargo_icon_size: Cell<Dimension>,
    /// Sort type of the 'columns' behind the first, which is always sorted as it is grouped. You can
    /// only sort all the columns in the same way.
    sorting: Cell<CargoSortType>,
    /// Sort order of the 'columns' behind the first, which is always ascending.
    sort_order: Cell<SortOrder>,
    /// If set, scroll the main viewport to the station pointed to by this row.
    scroll_to_row: Cell<i32>,
    /// Currently selected entry in the grouping drop down.
    grouping_index: Cell<u8>,
    /// Currently selected display mode of cargo view.
    current_mode: Cell<Mode>,
    /// Grouping modes for the different columns.
    groupings: Cell<[Grouping; NUM_COLUMNS]>,
    /// Parent entry of currently expanded rows.
    expanded_rows: WindowCell<CargoDataEntry>,
    /// Cache for the flows passing through this station.
    cached_destinations: WindowCell<CargoDataEntry>,
    /// The currently displayed rows (including collapsed ones).
    displayed_rows: WindowCell<Vec<RowPath>>,
}

impl StationViewWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &STATION_VIEW_DESC,
            |_| Self {
                expand_shrink_width: Cell::new(0),
                rating_lines: Cell::new(RATING_LINES),
                accepts_lines: Cell::new(ACCEPTS_LINES),
                line_height: Cell::new(0),
                cargo_icon_size: Cell::new(Dimension::default()),
                sorting: Cell::new(CargoSortType::AsGrouping),
                sort_order: Cell::new(SortOrder::SO_DESCENDING),
                scroll_to_row: Cell::new(i32::MAX),
                grouping_index: Cell::new(0),
                current_mode: Cell::new(Mode::MODE_WAITING),
                groupings: Cell::new([Grouping::GR_CARGO; NUM_COLUMNS]),
                expanded_rows: WindowCell::new(CargoDataEntry::root()),
                cached_destinations: WindowCell::new(CargoDataEntry::root()),
                displayed_rows: WindowCell::new(Vec::new()),
            },
            |this, w| {
                let st = StationRef::get(station_of(window_number));
                w.create_nested_tree();
                let plane = if st.facilities().test(StationFacility::Airport) {
                    0
                } else {
                    SZSP_NONE
                };
                w.set_displayed_plane(WID_SV_CLOSE_AIRPORT_SEL, plane);
                // Nested widget tree creation is done in two steps to ensure that
                // w.core_widget(WID_SV_ACCEPTS_RATINGS) exists in update_widget_size().
                w.finish_init_nested(window_number);

                let gui = &settings_client().gui;
                this.select_group_by(w, gui.station_gui_group_order.get());
                this.select_sort_by(w, gui.station_gui_sort_by.get());
                this.select_sort_order(w, SortOrder(gui.station_gui_sort_order.get()));
                w.set_owner(st.owner());
            },
        )
    }

    /// `ShowCargo`: show a certain cargo entry characterized by source/next/dest station, cargo type
    /// and amount of cargo at the right place in the cargo view. I.e. update as many rows as are
    /// expanded following that characterization.
    ///
    /// `data` is the root entry of the tree, and `expanded_rows` that of the expanded rows of the
    /// window of the station `here`.
    fn show_cargo(
        &self,
        here: StationID,
        expanded_rows: &CargoDataEntry,
        data: &mut CargoDataEntry,
        amount: CargoAmount,
    ) {
        if amount.count == 0 {
            return;
        }
        let auto_distributed = is_auto_distributed(amount.cargo);
        let mut path = RowPath::ROOT;
        let mut expand = Some(expanded_rows);
        for (i, grouping) in self.groupings.get().into_iter().enumerate() {
            let Some(expanded) = expand else {
                break;
            };
            let (is_shown, id) = match grouping {
                Grouping::GR_CARGO => {
                    native_assert!(i == 0);
                    (true, EntryID::from(amount.cargo))
                }
                Grouping::GR_SOURCE => (
                    auto_distributed || amount.source != here,
                    EntryID::from(amount.source),
                ),
                Grouping::GR_NEXT => (auto_distributed, EntryID::from(amount.next)),
                _ => (auto_distributed, EntryID::from(amount.dest)),
            };
            if is_shown {
                path = path.child(id);
                expand = expanded.retrieve(id);
            }
        }
        data.add(path.ids(), amount.count);
        data.set_transfers_of(EntryID::from(amount.cargo), amount.source != here);
    }

    /// `RecalcDestinations`: rebuild the cache for estimated destinations which is used to quickly
    /// show the "destination" entries even if we actually don't know the destination of a certain
    /// packet from just looking at it. Returns the entry of the cargo.
    ///
    /// The counts of the entry and of its sources stay 0, as nothing reads them.
    #[expect(
        unsafe_code,
        reason = "borrows the flows of a live station for arithmetic"
    )]
    fn recalc_destinations(st: StationRef, cargo: CargoType) -> CargoDataEntry {
        let here = st.index();
        let mut entry = CargoDataEntry::new(EntryID::from(cargo));

        // SAFETY: The closure changes no flow: it builds entries, and reads the flows of other stations.
        unsafe {
            st.with_flows(cargo, |flows| {
                for (from, flow) in flows.into_iter().flat_map(FlowStatMap::iter) {
                    let mut source_entry = CargoDataEntry::new(EntryID::from(from));
                    let mut prev_count = 0;
                    for (&share, &via) in flow.get_shares() {
                        let count = share.wrapping_sub(prev_count);
                        // A station can have a restricted share beside its other one.
                        let mut found = CargoDataEntry::new(EntryID::from(via));
                        if via == here {
                            found.add(&[EntryID::from(via)], count);
                        } else {
                            estimate_destinations(cargo, from, via, count, &mut found);
                        }
                        source_entry.merge(found);
                        prev_count = share;
                    }
                    entry.insert(source_entry);
                }
            });
        }
        entry
    }

    /// `BuildFlowList`: build up the cargo view for PLANNED mode and a specific cargo, in
    /// `data`.
    #[expect(
        unsafe_code,
        reason = "borrows the flows of a live station for arithmetic"
    )]
    fn build_flow_list(
        &self,
        st: StationRef,
        cargo: CargoType,
        source_dest: &CargoDataEntry,
        expanded_rows: &CargoDataEntry,
        data: &mut CargoDataEntry,
    ) {
        let here = st.index();
        let mut show = |amount| self.show_cargo(here, expanded_rows, data, amount);
        // SAFETY: The closure changes no flow: `show_cargo` only adds rows to `data`.
        unsafe {
            st.with_flows(cargo, |flows| {
                for (from, flow) in flows.into_iter().flat_map(FlowStatMap::iter) {
                    let source_entry = source_dest.retrieve(from.into());
                    for &via in flow.get_shares().values() {
                        let via_entry = source_entry.and_then(|entry| entry.retrieve(via.into()));
                        for dest_entry in via_entry.map_or(&[][..], CargoDataEntry::children) {
                            show(CargoAmount {
                                cargo,
                                source: from,
                                next: via,
                                dest: dest_entry.id().station(),
                                count: dest_entry.count(),
                            });
                        }
                    }
                }
            });
        }
    }

    /// `BuildCargoList`: build up the cargo view for WAITING mode and a specific cargo, in
    /// `data`.
    #[expect(
        unsafe_code,
        reason = "visits the packets of a live station for arithmetic"
    )]
    fn build_waiting_list(
        &self,
        st: StationRef,
        cargo: CargoType,
        source_dest: &CargoDataEntry,
        expanded_rows: &CargoDataEntry,
        data: &mut CargoDataEntry,
    ) {
        let here = st.index();
        let mut show = |amount| self.show_cargo(here, expanded_rows, data, amount);
        // SAFETY: The closure changes no packet: `show_cargo` only adds rows to `data`.
        unsafe {
            st.for_each_packet(cargo, |next, source, packet_count| {
                let packet_count = u32::from(packet_count);
                let amount = |dest: StationID, count: u32| CargoAmount {
                    cargo,
                    source,
                    next,
                    dest,
                    count,
                };

                let via_entry = source_dest
                    .retrieve(source.into())
                    .and_then(|source_entry| source_entry.retrieve(next.into()));
                let Some(via_entry) = via_entry else {
                    show(amount(StationID::Invalid, packet_count));
                    return;
                };

                let mut remaining = packet_count;
                let Some((last, others)) = via_entry.children().split_last() else {
                    return;
                };
                for dest_entry in others {
                    let val = divide_approx(
                        packet_count.wrapping_mul(dest_entry.count()).cast_signed(),
                        via_entry.count().cast_signed(),
                    );
                    let val = remaining.min(val.cast_unsigned());
                    remaining -= val;
                    show(amount(dest_entry.id().station(), val));
                }
                // Allocate all remaining waiting cargo to the last destination to avoid waiting cargo
                // being "lost", and the displayed total waiting cargo not matching
                // GoodsEntry::TotalCount()
                show(amount(last.id().station(), remaining));
            });
        }
        show(CargoAmount {
            cargo,
            source: StationID::NEW_STATION,
            next: StationID::NEW_STATION,
            dest: StationID::NEW_STATION,
            count: st.reserved_count(cargo),
        });
    }

    /// `BuildCargoList`: build up the cargo view for all cargoes, calculated from the station.
    fn build_cargo_list(&self, st: StationRef) -> CargoDataEntry {
        let mut data = CargoDataEntry::root();
        for cargo in all_cargoes() {
            let id = EntryID::from(cargo);
            self.cached_destinations.with_mut(|cache| {
                if cache.retrieve(id).is_none() {
                    cache.insert(Self::recalc_destinations(st, cargo));
                }
            });

            if !st.has_data(cargo) {
                continue;
            }

            self.expanded_rows.with(|expanded_rows| {
                self.cached_destinations.with(|cache| {
                    let Some(source_dest) = cache.retrieve(id) else {
                        return;
                    };
                    if self.current_mode.get() == Mode::MODE_WAITING {
                        self.build_waiting_list(st, cargo, source_dest, expanded_rows, &mut data);
                    } else {
                        self.build_flow_list(st, cargo, source_dest, expanded_rows, &mut data);
                    }
                });
            });
        }
        data
    }

    /// `GetGroupingString`: select the correct string for an entry referring to the specified
    /// station.
    fn get_grouping_string(grouping: Grouping, here: StationID, station: StationID) -> StringID {
        // Strings to be shown if the entry refers to the same station as this station GUI belongs
        // to, to a specific other station and to "any station".
        let (string_here, other_station, any) = match grouping {
            Grouping::GR_SOURCE => (
                STR_STATION_VIEW_FROM_HERE,
                STR_STATION_VIEW_FROM,
                STR_STATION_VIEW_FROM_ANY,
            ),
            Grouping::GR_NEXT => (
                STR_STATION_VIEW_VIA_HERE,
                STR_STATION_VIEW_VIA,
                STR_STATION_VIEW_VIA_ANY,
            ),
            Grouping::GR_DESTINATION => (
                STR_STATION_VIEW_TO_HERE,
                STR_STATION_VIEW_TO,
                STR_STATION_VIEW_TO_ANY,
            ),
            _ => not_reached(),
        };
        if station == here {
            string_here
        } else if station == StationID::Invalid {
            any
        } else if station == StationID::NEW_STATION {
            STR_STATION_VIEW_RESERVED
        } else {
            other_station
        }
    }

    /// `SearchNonStop`: determine if we need to show the special "non-stop" string, for the entry
    /// `cd` with the path `path`, which refers to `station` and is shown in the column `column`.
    fn search_non_stop(
        &self,
        cd: &CargoDataEntry,
        path: &RowPath,
        station: StationID,
        column: usize,
    ) -> StringID {
        native_assert!(column < NUM_COLUMNS);
        let groupings = self.groupings.get();
        let is_non_stop =
            if let Some(i) = (1..column).rfind(|&i| groupings[i] == Grouping::GR_DESTINATION) {
                path.ids()[i].station() == station
            } else if groupings.get(column + 1) == Some(&Grouping::GR_DESTINATION) {
                matches!(cd.children(), [only] if only.id().station() == station)
            } else {
                false
            };
        if is_non_stop {
            STR_STATION_VIEW_NONSTOP
        } else {
            STR_STATION_VIEW_VIA
        }
    }

    /// `DrawCargoIcons`: draw icons of waiting cargo.
    ///
    /// `waiting` is the number of waiting units of the cargo, and `r` the rect to draw within.
    fn draw_cargo_icons(&self, cargo: CargoType, waiting: u32, r: Rect) {
        let width = scale_sprite_trad(10);
        let num = (waiting.wrapping_add((width / 2).cast_unsigned()) / width.cast_unsigned())
            .min((r.width() / width).cast_unsigned())
            .cast_signed(); // maximum is width / 10 icons so it won't overflow
        if num == 0 {
            return;
        }

        let sprite = cargo_spec_get(cargo).get_cargo_icon();

        let x = if current_text_dir() == TextDirection::TD_RTL {
            r.left
        } else {
            r.right - num * width
        };
        let y = centre_bounds(
            r.top,
            r.bottom,
            self.cargo_icon_size.get().height.cast_signed(),
        );
        for icon in 0..num {
            draw_sprite(sprite, PAL_NONE, x + icon * width, y, None, gui_zoom());
        }
    }

    /// `DrawEntries`: draw the given cargo entries in the station GUI.
    ///
    /// `entry` is the root entry for all cargo to be drawn, and `path` its path. `pos` is the current
    /// row to be drawn to (counted down from 0 to -maxrows, same as the position of the scrollbar),
    /// and `column` the current "column" being drawn. Returns the row (in "pos" counting) after the
    /// one we have last drawn to.
    fn draw_entries(
        &self,
        area: RowArea,
        entry: &CargoDataEntry,
        path: RowPath,
        mut pos: i32,
        column: usize,
    ) -> i32 {
        native_assert!(column < NUM_COLUMNS);
        let mut draw = |cd: &CargoDataEntry| {
            let path = path.child(cd.id());
            let auto_distributed = is_auto_distributed(path.ids()[0].cargo());

            if pos > -area.maxrows && pos <= 0 {
                self.draw_entry(area, cd, path, pos, column);
            }
            pos -= 1;
            if (auto_distributed || column == 0) && column < NUM_COLUMNS - 1 {
                pos = self.draw_entries(area, cd, path, pos, column + 1);
            }
        };
        if self.groupings.get()[column] == Grouping::GR_CARGO {
            entry.children().iter().for_each(draw);
        } else {
            entry
                .sorted(self.sorting.get(), self.sort_order.get())
                .into_iter()
                .for_each(&mut draw);
        }
        pos
    }

    /// Draw one row of cargo, and note what it shows: the part of `DrawEntries` for a row that the
    /// scrollbar shows.
    fn draw_entry(
        &self,
        area: RowArea,
        cd: &CargoDataEntry,
        path: RowPath,
        pos: i32,
        column: usize,
    ) {
        let RowArea { w, r, .. } = area;
        let here = station_of(w.window_number());
        let cargo = path.ids()[0].cargo();
        let auto_distributed = is_auto_distributed(cargo);
        let expand_shrink_width = self.expand_shrink_width.get();
        let line_height = self.line_height.get();

        let mut grouping = self.groupings.get()[column];
        let mut station = StationID::Invalid;
        let y = r.top - pos * line_height;
        let str = if grouping == Grouping::GR_CARGO {
            let icons = Rect {
                left: r.left + expand_shrink_width,
                top: y,
                right: r.right - expand_shrink_width,
                bottom: y + line_height - 1,
            };
            self.draw_cargo_icons(cargo, cd.count(), icons);
            STR_STATION_VIEW_WAITING_CARGO
        } else {
            if !auto_distributed {
                grouping = Grouping::GR_SOURCE;
            }
            station = cd.id().station();
            let mut str = Self::get_grouping_string(grouping, here, station);
            if grouping == Grouping::GR_NEXT && str == STR_STATION_VIEW_VIA {
                str = self.search_non_stop(cd, &path, station, column);
            }

            if pos == -self.scroll_to_row.get()
                && let Some(st) = StationRef::get_if_valid(station)
            {
                scroll_main_window_to_tile(st.xy(), false);
            }
            str
        };

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let indent = (0..column).map(|_| widget_dimensions().hsep_indent).sum();
        let text = r.indent(indent, rtl).indent(expand_shrink_width, !rtl);
        let shrink = r.with_width(expand_shrink_width, !rtl);
        let text_y = y + (line_height - get_height(FontSize::FS_NORMAL)) / 2;

        let line = get_string(
            str,
            [
                Integer(cargo.base().into()),
                Integer(cd.count().into()),
                Integer(station.base().into()),
            ],
        );
        draw_string(text.left, text.right, text_y, &line, TextStyle::DEFAULT);

        if column < NUM_COLUMNS - 1 {
            // Only draw '+' if there is something to be shown.
            let has_more = || {
                let st = StationRef::get(here);
                grouping == Grouping::GR_CARGO
                    && st.has_data(cargo)
                    && (st.reserved_count(cargo) > 0 || cd.has_transfers())
            };
            let sym: &[u8] = if cd.num_children() > 0 {
                b"-"
            } else if (auto_distributed && str != STR_STATION_VIEW_RESERVED) || has_more() {
                b"+"
            } else {
                b""
            };
            if !sym.is_empty() {
                let style = TextStyle {
                    colour: TextColour::TC_YELLOW,
                    ..TextStyle::DEFAULT
                };
                draw_string(shrink.left, shrink.right, text_y, sym, style);
            }
        }
        self.displayed_rows.with_mut(|rows| rows.push(path));
    }

    /// `DrawAcceptedCargo`: draw accepted cargo in the `WID_SV_ACCEPT_RATING_LIST` widget, which has
    /// the rectangle `r`. Returns the number of lines needed for drawing the accepted cargo.
    fn draw_accepted_cargo(st: StationRef, r: Rect) -> i32 {
        let framerect = widget_dimensions().framerect;
        let tr = Rect {
            bottom: i32::MAX,
            ..r.shrink(framerect)
        };

        let accepts = get_string(
            STR_STATION_VIEW_ACCEPTS_CARGO,
            [Integer(st.acceptance_mask().base())],
        );
        let bottom = draw_string_multi_line(tr, &accepts, TextStyle::DEFAULT);
        lines_to(r, bottom)
    }

    /// `DrawCargoRatings`: draw cargo ratings in the `WID_SV_ACCEPT_RATING_LIST` widget, which has
    /// the rectangle `r`. Returns the number of lines needed for drawing the cargo ratings.
    fn draw_cargo_ratings(st: StationRef, r: Rect) -> i32 {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let dimensions = widget_dimensions();
        let mut tr = r.shrink(dimensions.framerect);
        let line_height = get_height(FontSize::FS_NORMAL);

        let town = st.town();
        if town.exclusive_counter() > 0 {
            let string = if town.exclusivity() == st.owner() {
                STR_STATION_VIEW_EXCLUSIVE_RIGHTS_SELF
            } else {
                STR_STATION_VIEW_EXCLUSIVE_RIGHTS_COMPANY
            };
            let rights = get_string(string, [Integer(town.exclusivity().base().into())]);
            tr.top = draw_string_multi_line(tr, &rights, TextStyle::DEFAULT);
            tr.top += dimensions.vsep_wide;
        }

        let title = if using_wallclock_units(false) {
            STR_STATION_VIEW_SUPPLY_RATINGS_TITLE_MINUTE
        } else {
            STR_STATION_VIEW_SUPPLY_RATINGS_TITLE_MONTH
        };
        draw_string_in(tr, &get_string(title, []), TextStyle::DEFAULT);
        tr.top += line_height;

        for cs in iterate_sorted_standard_cargo_specs() {
            let cargo = cs.index();
            if !st.has_rating(cargo) {
                continue;
            }

            let rating = st.rating(cargo);
            let line = get_string(
                STR_STATION_VIEW_CARGO_SUPPLY_RATING,
                [
                    Integer(cs.name().base().into()),
                    Integer(st.monthly_supply(cargo).into()),
                    Integer((STR_CARGO_RATING_APPALLING.base() + u32::from(rating >> 5)).into()),
                    Integer(to_percent8(rating.into()).into()),
                ],
            );
            draw_string_in(
                tr.indent(dimensions.hsep_indent, rtl),
                &line,
                TextStyle::DEFAULT,
            );
            tr.top += line_height;
        }
        lines_to(r, tr.top)
    }

    /// Whether the window shows what the station accepts, and not its ratings: the button then offers
    /// the ratings.
    fn shows_accepted_cargo(w: WindowRef) -> bool {
        w.core_widget(WID_SV_ACCEPTS_RATINGS).string() == STR_STATION_VIEW_RATINGS_BUTTON
    }

    /// `HandleCargoWaitingClick`: handle a click on a specific row in the cargo view.
    fn handle_cargo_waiting_click(&self, w: WindowRef, row: i32) {
        let display = usize::try_from(row)
            .ok()
            .and_then(|place| self.displayed_rows.with(|rows| rows.get(place).copied()));
        let Some(display) = display else {
            return;
        };
        if ctrl_pressed() {
            self.scroll_to_row.set(row);
        } else {
            self.expanded_rows
                .with_mut(|expanded_rows| expanded_rows.toggle(display.ids()));
        }
        w.set_widget_dirty(WID_SV_WAITING);
    }

    /// `SelectSortOrder`: select a new sort order for the cargo view.
    fn select_sort_order(&self, w: WindowRef, order: SortOrder) {
        self.sort_order.set(order);
        settings_client().gui.station_gui_sort_order.set(order.0);
        w.set_dirty();
    }

    /// `SelectSortBy`: select a new sort criterium for the cargo view, by its row in the sort
    /// criteria drop down.
    fn select_sort_by(&self, w: WindowRef, index: u8) {
        settings_client().gui.station_gui_sort_by.set(index);
        let (name, mode, sorting) = SORTINGS[usize::from(index)];
        self.current_mode.set(mode);
        self.sorting.set(sorting);
        // Display the current sort variant
        w.core_widget(WID_SV_SORT_BY).set_string(name);
        w.set_dirty();
    }

    /// `SelectGroupBy`: select a new grouping mode for the cargo view, by its row in the grouping
    /// drop down.
    fn select_group_by(&self, w: WindowRef, index: u8) {
        self.grouping_index.set(index);
        settings_client().gui.station_gui_group_order.set(index);
        let (name, [first, second, third]) = GROUPINGS[usize::from(index)];
        w.core_widget(WID_SV_GROUP_BY).set_string(name);
        self.groupings
            .set([Grouping::GR_CARGO, first, second, third]);
        w.set_dirty();
    }

    /// Swap between 'accepts' and 'ratings' view.
    fn swap_accepts_ratings(&self, w: WindowRef) {
        let nwi = w.core_widget(WID_SV_ACCEPTS_RATINGS);
        let (accepts_lines, rating_lines) = (self.accepts_lines.get(), self.rating_lines.get());
        let height_change = if Self::shows_accepted_cargo(w) {
            // Switch to accepts view.
            nwi.set_string(STR_STATION_VIEW_ACCEPTS_BUTTON);
            nwi.set_tool_tip(STR_STATION_VIEW_ACCEPTS_TOOLTIP);
            rating_lines - accepts_lines
        } else {
            // Switch to ratings view.
            nwi.set_string(STR_STATION_VIEW_RATINGS_BUTTON);
            nwi.set_tool_tip(STR_STATION_VIEW_RATINGS_TOOLTIP);
            accepts_lines - rating_lines
        };
        w.re_init(0, height_change * get_height(FontSize::FS_NORMAL), false);
    }
}

/// The number of text lines from the top of the text in the rectangle `r` to `bottom`.
fn lines_to(r: Rect, bottom: i32) -> i32 {
    let height = bottom - r.top - i32::from(widget_dimensions().framerect.top);
    ceil_div(
        height.cast_unsigned(),
        get_height(FontSize::FS_NORMAL).cast_unsigned(),
    )
    .cast_signed()
}

/// `_settings_game.linkgraph.GetDistributionType(cargo) != DT_MANUAL`.
fn is_auto_distributed(cargo: CargoType) -> bool {
    settings_game().distribution_type(cargo) != DistributionType::DT_MANUAL
}

/// The amount for each station that cargo goes on to, and their sum, from the cumulative `shares` of
/// a flow. The original sorts these entries as cargoes, so it finds and orders them by the lowest
/// byte of the station's ID alone: the first of two stations with the same one takes the amounts of
/// both.
fn amounts_per_next_hop<'a>(
    shares: impl IntoIterator<Item = (&'a u32, &'a StationID)>,
) -> (Vec<(StationID, u32)>, u32) {
    let as_cargo = |station: StationID| EntryID::from(station).cargo();
    let mut amounts: Vec<(StationID, u32)> = Vec::new();
    let mut sum = 0_u32;
    let mut prev_count = 0;
    for (&share, &via) in shares {
        let amount = share.wrapping_sub(prev_count);
        match amounts.binary_search_by_key(&as_cargo(via), |child| as_cargo(child.0)) {
            Ok(place) => amounts[place].1 = amounts[place].1.wrapping_add(amount),
            Err(place) => amounts.insert(place, (via, amount)),
        }
        sum = sum.wrapping_add(amount);
        prev_count = share;
    }
    (amounts, sum)
}

/// `EstimateDestinations`: estimate the amounts of cargo per final destination for a given cargo,
/// source station and next hop and save the result as children of the entry `dest`.
///
/// `next` is the intermediate hop to start the calculation at ("next hop"), and `count` the size of
/// the batch of cargo.
#[expect(
    unsafe_code,
    reason = "borrows the flows of a live station for arithmetic"
)]
fn estimate_destinations(
    cargo: CargoType,
    source: StationID,
    next: StationID,
    count: u32,
    dest: &mut CargoDataEntry,
) {
    let (Some(next_station), Some(_)) = (
        StationRef::get_if_valid(next),
        StationRef::get_if_valid(source),
    ) else {
        dest.add(&[StationID::Invalid.into()], count);
        return;
    };
    if !next_station.has_data(cargo) {
        return;
    }

    // SAFETY: The closure changes no flow: it only sums shares.
    let (tmp, tmp_count) = unsafe {
        next_station.with_flows(cargo, |flows| {
            flows
                .and_then(|flows| flows.find(source))
                .map(|flow| amounts_per_next_hop(flow.get_shares()))
                .unwrap_or_default()
        })
    };

    if tmp_count == 0 {
        dest.add(&[StationID::Invalid.into()], count);
        return;
    }

    let mut sum_estimated = 0_u32;
    while sum_estimated < count {
        for &(station, child_count) in &tmp {
            if sum_estimated >= count {
                break;
            }
            let mut estimate = divide_approx(
                child_count.wrapping_mul(count).cast_signed(),
                tmp_count.cast_signed(),
            )
            .cast_unsigned();
            if estimate == 0 {
                estimate = 1;
            }

            sum_estimated = sum_estimated.wrapping_add(estimate);
            if sum_estimated > count {
                estimate = estimate.wrapping_sub(sum_estimated.wrapping_sub(count));
                sum_estimated = count;
            }

            if estimate > 0 {
                if station == next {
                    dest.add(&[next.into()], estimate);
                } else {
                    estimate_destinations(cargo, source, station, estimate, dest);
                }
            }
        }
    }
}

/// Show again what the player is moving with `query`, a station or a waypoint, if the coverage of the
/// station or waypoint of another window took its place. Both windows with a button for the coverage
/// call it while the button stands lowered.
pub(crate) fn show_moved_rect_again(query: WindowRef) {
    let parent = query
        .parent()
        .expect("a query has the window that asked it");
    let number = || station_of(parent.window_number());
    if parent.window_class() == WindowClass::WC_STATION_VIEW && query.is_widget_lowered(WID_QS_MOVE)
    {
        set_viewport_station_rect(number(), true);
    }
    if parent.window_class() == WindowClass::WC_WAYPOINT_VIEW
        && query.is_widget_lowered(WID_QS_MOVE)
    {
        set_viewport_waypoint_rect(number(), true);
    }
}

/// The station or waypoint that a window of this number shows.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of the WindowNumber to StationID, a uint16_t"
)]
pub(crate) const fn station_of(window_number: WindowNumber) -> StationID {
    StationID::from_base(window_number.base() as u16)
}

/// The place of a choice in a menu of a few entries.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of the index to a uint8_t"
)]
const fn chosen(index: i32) -> u8 {
    index as u8
}

/// The type of vehicles whose list a button of the station's window opens.
fn vehicle_type_of(widget: WidgetID) -> VehicleType {
    match widget {
        WID_SV_TRAINS => VehicleType::VEH_TRAIN,
        WID_SV_ROADVEHS => VehicleType::VEH_ROAD,
        WID_SV_SHIPS => VehicleType::VEH_SHIP,
        _ => VehicleType::VEH_AIRCRAFT,
    }
}

impl WindowHandler for StationViewWindow {
    fn on_init(&self, _w: WindowRef) {
        let icon_size = get_largest_cargo_icon_size();
        self.cargo_icon_size.set(icon_size);
        let height = icon_size.height.cast_signed();
        self.line_height
            .set(get_height(FontSize::FS_NORMAL).max(height));
        let width = |symbol: u8| i32::from(get_character_width(FontSize::FS_NORMAL, symbol.into()));
        self.expand_shrink_width.set(width(b'-').max(width(b'+')));
    }

    fn close(&self, w: WindowRef, _data: i32) {
        let here = station_of(w.window_number());
        for vtype in [
            VehicleType::VEH_TRAIN,
            VehicleType::VEH_ROAD,
            VehicleType::VEH_SHIP,
            VehicleType::VEH_AIRCRAFT,
        ] {
            let vehicles = VehicleListIdentifier {
                r#type: VehicleListType::VL_STATION_LIST,
                vtype,
                company: w.owner(),
                index: here.base().into(),
            };
            let list = get_window_class_for_vehicle_type(vtype);
            close_window_by_id(list, vehicles.to_window_number(), false, 0);
        }

        set_viewport_catchment_station(Some(StationRef::get(here)), false);
        w.base_close();
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_SV_WAITING => {
                let height = self.line_height.get().cast_unsigned();
                size.fill.height = height;
                size.resize.height = height;
                size.size.height = 4 * height + size.padding.height;
            }

            WID_SV_ACCEPT_RATING_LIST => {
                let lines = if Self::shows_accepted_cargo(w) {
                    self.accepts_lines.get()
                } else {
                    self.rating_lines.get()
                };
                let height = (lines * get_height(FontSize::FS_NORMAL)).cast_unsigned();
                size.size.height = height + size.padding.height;
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        let st = StationRef::get(station_of(w.window_number()));
        let cargo = self.build_cargo_list(st);

        // update scrollbar
        w.scrollbar(WID_SV_SCROLLBAR)
            .set_count(cargo.num_children() as usize);

        // disable some buttons
        let has = |facility| st.facilities().test(facility);
        let is_own = st.owner() == local_company(shared());
        let has_airport = has(StationFacility::Airport);
        w.set_widget_disabled_state(WID_SV_RENAME, !is_own);
        w.set_widget_disabled_state(WID_SV_TRAINS, !has(StationFacility::Train));
        w.set_widget_disabled_state(
            WID_SV_ROADVEHS,
            !has(StationFacility::TruckStop) && !has(StationFacility::BusStop),
        );
        w.set_widget_disabled_state(WID_SV_SHIPS, !has(StationFacility::Dock));
        w.set_widget_disabled_state(WID_SV_PLANES, !has_airport);
        // Also consider SE, where _local_company == OWNER_NONE
        w.set_widget_disabled_state(
            WID_SV_CLOSE_AIRPORT,
            !has_airport || !is_own || st.owner() == Owner::OWNER_NONE,
        );
        w.set_widget_lowered_state(WID_SV_CLOSE_AIRPORT, has_airport && st.is_airport_closed());

        w.set_widget_disabled_state(
            WID_SV_CATCHMENT,
            st.facilities() == StationFacilities::EMPTY,
        );
        w.set_widget_lowered_state(WID_SV_CATCHMENT, is_viewport_catchment_station(st));

        w.draw_widgets();

        if w.is_shaded() {
            return;
        }

        // Draw 'accepted cargo' or 'cargo ratings'.
        let r = w.core_widget(WID_SV_ACCEPT_RATING_LIST).get_current_rect();
        let (lines, shown_lines) = if Self::shows_accepted_cargo(w) {
            (Self::draw_accepted_cargo(st, r), &self.accepts_lines)
        } else {
            (Self::draw_cargo_ratings(st, r), &self.rating_lines)
        };
        if lines > shown_lines.get() {
            // Resize the widget, and perform re-initialization of the window.
            shown_lines.set(lines);
            w.re_init(0, 0, false);
            return;
        }

        // Draw arrow pointing up/down for ascending/descending sorting
        let state = if self.sort_order.get() == SortOrder::SO_ASCENDING {
            SortButtonState::SBS_UP
        } else {
            SortButtonState::SBS_DOWN
        };
        w.draw_sort_button_state(WID_SV_SORT_ORDER, state);

        let vscroll = w.scrollbar(WID_SV_SCROLLBAR);
        self.displayed_rows.with_mut(Vec::clear);

        // Draw waiting cargo.
        let waiting_rect = w.core_widget(WID_SV_WAITING).get_current_rect();
        let area = RowArea {
            w,
            r: waiting_rect.shrink(widget_dimensions().framerect),
            maxrows: vscroll.cap(),
        };
        self.draw_entries(area, &cargo, RowPath::ROOT, vscroll.pos(), 0);
        self.scroll_to_row.set(i32::MAX);
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_SV_CAPTION {
            let st = StationRef::get(station_of(w.window_number()));
            return get_string(
                STR_STATION_VIEW_CAPTION,
                [
                    Integer(st.index().base().into()),
                    Integer(st.facilities().base().into()),
                ],
            );
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        let query = find_window_by_class(WindowClass::WC_QUERY_STRING);
        let here = station_of(w.window_number());

        match widget {
            WID_SV_WAITING => {
                let vscroll = w.scrollbar(WID_SV_SCROLLBAR);
                let row = vscroll.get_scrolled_row_from_widget(
                    pt.y,
                    w,
                    WID_SV_WAITING,
                    widget_dimensions().framerect.top.into(),
                    -1,
                );
                self.handle_cargo_waiting_click(w, row - vscroll.pos());
            }

            WID_SV_CATCHMENT => {
                set_viewport_catchment_station(
                    Some(StationRef::get(here)),
                    !w.is_widget_lowered(WID_SV_CATCHMENT),
                );

                // Only `on_paint` changes the button, so it still stands as before the click.
                if let Some(query) = query
                    && w.is_widget_lowered(WID_SV_CATCHMENT)
                {
                    show_moved_rect_again(query);
                }
            }

            WID_SV_LOCATION => {
                let tile = StationRef::get(here).xy();
                if ctrl_pressed() {
                    show_extra_viewport_window(tile);
                } else {
                    scroll_main_window_to_tile(tile, false);
                }
            }

            WID_SV_ACCEPTS_RATINGS => self.swap_accepts_ratings(w),

            WID_SV_RENAME => show_query_string(
                &get_string(STR_STATION_NAME, [Integer(here.base().into())]),
                STR_STATION_VIEW_EDIT_STATION_SIGN,
                MAX_NAME_CHARS,
                w,
                CharSetFilter::CS_ALPHANUMERAL,
                QueryStringFlags::EMPTY
                    .set(QueryStringFlag::EnableDefault)
                    .set(QueryStringFlag::LengthIsInChars)
                    .set(QueryStringFlag::EnableMove),
            ),

            WID_SV_CLOSE_AIRPORT => {
                CmdOpenCloseAirport { station_id: here }.post(STR_NULL, CommandCallback::NONE);
            }

            // Show list of scheduled trains, road-vehicles, ships or aircraft to this station
            WID_SV_TRAINS | WID_SV_ROADVEHS | WID_SV_SHIPS | WID_SV_PLANES => {
                let owner = StationRef::get(here).owner();
                show_vehicle_list_window_of_station(owner, vehicle_type_of(widget), here);
            }

            WID_SV_SORT_BY => {
                // The initial selection is composed of current mode and sorting criteria for
                // columns 1, 2, and 3. Column 0 is always sorted by cargo type. The others can
                // theoretically be sorted by different things but there is no UI for that.
                let current = (self.current_mode.get(), self.sorting.get());
                let selected = (0..)
                    .zip(SORTINGS)
                    .find(|(_, (_, mode, sorting))| (*mode, *sorting) == current)
                    .map_or(0, |(index, _)| index);
                let names = SORTINGS.map(|(name, ..)| name);
                show_drop_down_menu(w, &names, selected, WID_SV_SORT_BY, 0, 0, 0);
            }

            WID_SV_GROUP_BY => {
                let selected = self.grouping_index.get().into();
                let names = GROUPINGS.map(|(name, _)| name);
                show_drop_down_menu(w, &names, selected, WID_SV_GROUP_BY, 0, 0, 0);
            }

            // flip sorting method asc/desc
            WID_SV_SORT_ORDER => {
                let order = if self.sort_order.get() == SortOrder::SO_ASCENDING {
                    SortOrder::SO_DESCENDING
                } else {
                    SortOrder::SO_ASCENDING
                };
                self.select_sort_order(w, order);
                w.set_timeout();
                w.lower_widget(WID_SV_SORT_ORDER);
            }

            _ => {}
        }
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if widget == WID_SV_SORT_BY {
            self.select_sort_by(w, chosen(index));
        } else {
            self.select_group_by(w, chosen(index));
        }
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(text) = str else {
            return;
        };

        CmdRenameStation {
            station_id: station_of(w.window_number()),
            text,
        }
        .post(STR_ERROR_CAN_T_RENAME_STATION, CommandCallback::NONE);
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_SV_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_SV_WAITING,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }

    /// Invalidate the cache for the given cargo if necessary: if `data` is a valid cargo type,
    /// invalidate the cargo data.
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        if (0..i32::from(CargoType::NUM_CARGO.base())).contains(&data) {
            let cargo = CargoType::from_base(chosen(data));
            self.cached_destinations
                .with_mut(|cache| cache.remove(cargo.into()));
        } else {
            w.re_init(0, 0, false);
        }
    }
}

/// The widgets of the station view.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_STATION_VIEW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_SV_RENAME), set_aspect(WidgetDimensions::ASPECT_RENAME, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_RENAME, STR_STATION_VIEW_EDIT_TOOLTIP),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_SV_CAPTION),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_SV_LOCATION), set_aspect(WidgetDimensions::ASPECT_LOCATION, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_GOTO_LOCATION, STR_STATION_VIEW_CENTER_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SV_GROUP), set_minimal_size(81, 12), set_fill(1, 1), set_string_tip(STR_STATION_VIEW_GROUP, STR_NULL),
        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_SV_GROUP_BY), set_minimal_size(168, 12), set_resize(1, 0), set_fill(0, 1), set_tool_tip(STR_TOOLTIP_GROUP_ORDER),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SV_SORT_ORDER), set_minimal_size(81, 12), set_fill(1, 1), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER),
        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_SV_SORT_BY), set_minimal_size(168, 12), set_resize(1, 0), set_fill(0, 1), set_tool_tip(STR_TOOLTIP_SORT_CRITERIA),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SV_WAITING), set_minimal_size(237, 44), set_resize(1, 10), set_scrollbar(WID_SV_SCROLLBAR), end_container(),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_SV_SCROLLBAR),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SV_ACCEPT_RATING_LIST), set_minimal_size(249, 23), set_resize(1, 0), end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SV_ACCEPTS_RATINGS), set_minimal_size(46, 12), set_resize(1, 0), set_fill(1, 1),
                set_string_tip(STR_STATION_VIEW_RATINGS_BUTTON, STR_STATION_VIEW_RATINGS_TOOLTIP),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_SV_CLOSE_AIRPORT_SEL),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SV_CLOSE_AIRPORT), set_minimal_size(45, 12), set_resize(1, 0), set_fill(1, 1),
                    set_string_tip(STR_STATION_VIEW_CLOSE_AIRPORT, STR_STATION_VIEW_CLOSE_AIRPORT_TOOLTIP),
        end_container(),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SV_CATCHMENT), set_minimal_size(45, 12), set_resize(1, 0), set_fill(1, 1), set_string_tip(STR_BUTTON_CATCHMENT, STR_TOOLTIP_CATCHMENT),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SV_TRAINS), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1), set_string_tip(STR_TRAIN, STR_STATION_VIEW_SCHEDULED_TRAINS_TOOLTIP),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SV_ROADVEHS), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1), set_string_tip(STR_LORRY, STR_STATION_VIEW_SCHEDULED_ROAD_VEHICLES_TOOLTIP),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SV_SHIPS), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1), set_string_tip(STR_SHIP, STR_STATION_VIEW_SCHEDULED_SHIPS_TOOLTIP),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SV_PLANES), set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)), set_fill(0, 1), set_string_tip(STR_PLANE, STR_STATION_VIEW_SCHEDULED_AIRCRAFT_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_station_view_desc`: the description of the station view.
pub(crate) static STATION_VIEW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_station",
    (249, 117),
    WindowClass::WC_STATION_VIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_STATION_VIEW_WIDGETS,
);

/// `ShowStationViewWindow`: opens the station view window for the given station.
pub(crate) fn show_station_view_window(station: StationID) {
    allocate_window_desc_front(&STATION_VIEW_DESC, station.into(), StationViewWindow::open);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original finds the entry of a next hop by the lowest byte of its ID, so 1 adds to 257,
    /// which stands before 3.
    #[test]
    fn next_hops_with_the_same_lowest_byte_are_one() {
        let shares =
            [(10, 257), (30, 3), (35, 1)].map(|(share, id)| (share, StationID::from_base(id)));
        let (amounts, sum) = amounts_per_next_hop(shares.iter().map(|(share, via)| (share, via)));
        let expected = [(257, 15), (3, 20)].map(|(id, amount)| (StationID::from_base(id), amount));
        assert_eq!(amounts, expected);
        assert_eq!(sum, 35);
    }
}
