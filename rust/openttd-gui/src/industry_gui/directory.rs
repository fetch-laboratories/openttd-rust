/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The directory of industries (`list_industries`).
//!
//! # Safety
//! The static of this module is read and written on the thread that holds the game state alone, by
//! one load or store each.

use crate::dropdown::{show_drop_down_list, show_drop_down_menu};
use crate::viewport_gui::show_extra_viewport_window;
use openttd_kernels::cargo_type::{CargoFilterCriteria, CargoType, is_valid_cargo_type};
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::gui_api::{
    CargoSuffixInOut, CargoSuffixType, DropDownList, DropDownOptions, GUIList, GameState, Hotkey,
    HotkeyList, IndustryDirectoryInvalidateWindowData, IndustryRef, IndustrySpecRef, IndustryTexts,
    IntervalTimer, Listing, NWidgetPart, PAL_NONE, Point, ProducedSlot, QueryString, Rect,
    RustWindowDesc, SortButtonState, StringFilter, StringParameter, TextStyle, WidgetID,
    WidgetSize, WidgetType, WindowCell, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, allocate_window_desc_front, cargo_spec_get,
    ctrl_pressed, draw_string_in, fill_draw_pixel_info, get_largest_cargo_icon_size, get_string,
    get_string_bounding_box, get_string_id_bounding_box, get_string_list_bounding_box,
    get_string_with_params, industry_count, iterate_industries,
    iterate_sorted_standard_cargo_specs, make_drop_down_list_icon_item,
    make_drop_down_list_string_item, maxdim, new_window, scroll_main_window_to_tile,
    sort_button_width, sorted_industry_types, std_sort, str_natural_compare, to_percent8,
    widget_dimensions, with_cur_dpi,
};
use openttd_kernels::industry_type::{INDUSTRY_NUM_OUTPUTS, IndustryID};
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::strings_type::StringParameterData::{Empty, Integer, String};
use openttd_kernels::strings_type::{MAX_CHAR_LENGTH, StringID};
use openttd_kernels::table::strings::{
    STR_BUTTON_SORT_BY, STR_INDUSTRY_DIRECTORY_ACCEPTED_CARGO_FILTER,
    STR_INDUSTRY_DIRECTORY_CAPTION, STR_INDUSTRY_DIRECTORY_FILTER_ALL_TYPES,
    STR_INDUSTRY_DIRECTORY_FILTER_NONE, STR_INDUSTRY_DIRECTORY_ITEM_INFO,
    STR_INDUSTRY_DIRECTORY_ITEM_NOPROD, STR_INDUSTRY_DIRECTORY_ITEM_PROD1,
    STR_INDUSTRY_DIRECTORY_ITEM_PROD2, STR_INDUSTRY_DIRECTORY_ITEM_PROD3,
    STR_INDUSTRY_DIRECTORY_ITEM_PRODMORE, STR_INDUSTRY_DIRECTORY_LIST_TOOLTIP,
    STR_INDUSTRY_DIRECTORY_NONE, STR_INDUSTRY_DIRECTORY_PRODUCED_CARGO_FILTER,
    STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP, STR_SORT_BY_NAME, STR_SORT_BY_PRODUCTION,
    STR_SORT_BY_TRANSPORTED, STR_SORT_BY_TYPE, STR_TOOLTIP_FILTER_CRITERIA,
    STR_TOOLTIP_SORT_CRITERIA, STR_TOOLTIP_SORT_ORDER,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_size, set_resize,
    set_scrollbar, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_ID_CAPTION, WID_ID_DROPDOWN_CRITERIA, WID_ID_DROPDOWN_ORDER, WID_ID_FILTER,
    WID_ID_FILTER_BY_ACC_CARGO, WID_ID_FILTER_BY_PROD_CARGO, WID_ID_HSCROLLBAR,
    WID_ID_INDUSTRY_LIST, WID_ID_VSCROLLBAR,
};
use std::cell::Cell;

/// `IndustryDirectoryWindow::last_sorting`: runtime saved values.
static LAST_SORTING: GameState<Cell<Listing>> = GameState::new(Cell::new(Listing {
    order: false,
    criteria: 0,
}));

/// `IndustryDirectoryWindow::last_sorting`.
#[expect(unsafe_code, reason = "names the static of the module")]
fn last_sorting() -> &'static Cell<Listing> {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*LAST_SORTING.get() }
}

/// `IndustryDirectoryWindow::sorter_names`: constants for sorting industries.
const SORTER_NAMES: [StringID; 4] = [
    STR_SORT_BY_NAME,
    STR_SORT_BY_TYPE,
    STR_SORT_BY_PRODUCTION,
    STR_SORT_BY_TRANSPORTED,
];

/// `SorterType`: the sorter types, as places in [`SORTER_NAMES`].
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct SorterType(u8);
impl SorterType {
    /// Sorter type to sort by name
    const ByName: Self = Self(0);
    /// Sorter type to sort by type
    const ByType: Self = Self(1);
    /// Sorter type to sort by production amount
    const ByProduction: Self = Self(2);
    /// Sorter type to sort by transported percentage
    const ByTransported: Self = Self(3);

    /// `static_cast<SorterType>(industries.SortType())`.
    fn of(industries: &GUIList<IndustryID>) -> Self {
        Self(industries.sort_type())
    }
}

/// `MAX_FILTER_LENGTH`: the max length of the filter, in chars.
const MAX_FILTER_LENGTH: usize = 16;

/// `CargoFilter`: check whether an industry accepts and produces a certain cargo pair.
fn cargo_filter(
    industry: IndustryRef,
    accepted_cargo: CargoType,
    produced_cargo: CargoType,
) -> bool {
    let accepted_cargo_matches = match accepted_cargo {
        CargoFilterCriteria::CF_ANY => true,
        CargoFilterCriteria::CF_NONE => !industry.is_cargo_accepted(),
        _ => industry.accepts_cargo(accepted_cargo),
    };

    let produced_cargo_matches = match produced_cargo {
        CargoFilterCriteria::CF_ANY => true,
        CargoFilterCriteria::CF_NONE => !industry.is_cargo_produced(),
        _ => industry.produces_cargo(produced_cargo),
    };

    accepted_cargo_matches && produced_cargo_matches
}

/// `ToPercent8(PctTransported(p.history[LAST_MONTH]))`.
fn percents_transported(p: ProducedSlot) -> u32 {
    to_percent8(p.last_month.pct_transported().into())
}

/// `GetCargoTransportedPercentsIfValid`: returns percents of cargo transported if industry produces
/// this cargo, else -1.
fn get_cargo_transported_percents_if_valid(p: ProducedSlot) -> i32 {
    if !is_valid_cargo_type(p.cargo) {
        return -1;
    }
    percents_transported(p).cast_signed()
}

/// `GetCargoTransportedSortValue`: returns value representing industry's transported cargo percentage
/// for industry sorting.
fn get_cargo_transported_sort_value(i: IndustryRef, filter: CargoType) -> i32 {
    if filter == CargoFilterCriteria::CF_NONE {
        return 0;
    }

    if filter != CargoFilterCriteria::CF_ANY {
        let slot = i.get_cargo_produced(filter);
        return slot.map_or(0, get_cargo_transported_percents_if_valid);
    }

    let mut percentage = 0;
    let mut produced_cargo_count = 0;
    let mut has_slots = false;
    for p in i.produced_slots() {
        has_slots = true;
        let transported = get_cargo_transported_percents_if_valid(p);
        if transported != -1 {
            produced_cargo_count += 1;
            percentage += transported;
        }
    }

    if produced_cargo_count == 0 {
        // The original returns what its last slot gives, which here is invalid as all others are.
        return if has_slots { -1 } else { 0 };
    }
    percentage / produced_cargo_count
}

/// `IndustryNameSorter`: sort industries by name.
fn industry_name_sorter(a: IndustryRef, b: IndustryRef) -> bool {
    let r = a.compare_cached_names(b); // Sort by name (natural sorting).
    if r == 0 {
        return a.index() < b.index();
    }
    r < 0
}

/// `IndustryTypeSorter`: sort industries by type and name.
fn industry_type_sorter(a: IndustryRef, b: IndustryRef) -> bool {
    let types = sorted_industry_types();
    let place = |i: IndustryRef| {
        let r#type = i.r#type();
        types
            .iter()
            .position(|&it| it == r#type)
            .unwrap_or(types.len())
    };
    let (it_a, it_b) = (place(a), place(b));
    if it_a == it_b {
        industry_name_sorter(a, b)
    } else {
        it_a < it_b
    }
}

/// `IndustryProductionSorter`: sort industries by production and name.
fn industry_production_sorter(a: IndustryRef, b: IndustryRef, filter: CargoType) -> bool {
    if filter == CargoFilterCriteria::CF_NONE {
        return industry_type_sorter(a, b);
    }

    let production = |i: IndustryRef| -> u32 {
        if filter == CargoFilterCriteria::CF_ANY {
            i.produced_slots()
                .filter(|p| is_valid_cargo_type(p.cargo))
                .map(|p| u32::from(p.last_month.production))
                .sum()
        } else {
            let slot = i.get_cargo_produced(filter);
            slot.map_or(0, |p| p.last_month.production.into())
        }
    };
    let r = production(a).wrapping_sub(production(b)).cast_signed();

    if r == 0 {
        industry_type_sorter(a, b)
    } else {
        r < 0
    }
}

/// `IndustryTransportedCargoSorter`: sort industries by transported cargo and name.
fn industry_transported_cargo_sorter(a: IndustryRef, b: IndustryRef, filter: CargoType) -> bool {
    let value = |i| get_cargo_transported_sort_value(i, filter);
    let r = value(a) - value(b);
    if r == 0 {
        industry_name_sorter(a, b)
    } else {
        r < 0
    }
}

/// `CargoInfo`: what a line says of a cargo.
struct CargoInfo {
    /// Cargo type.
    cargo_type: CargoType,
    /// Production last month.
    production: u16,
    /// Percent transported last month.
    transported: u32,
    /// Cargo suffix.
    suffix: Vec<u8>,
}

/// `IndustryDirectoryWindow`: the list of industries.
struct IndustryDirectoryWindow {
    industries: WindowCell<GUIList<IndustryID>>,
    /// Whether the list is filtered by a cargo.
    filtering: Cell<bool>,
    /// Selected produced cargo filter index
    produced_cargo_filter_criteria: Cell<CargoType>,
    /// Selected accepted cargo filter index
    accepted_cargo_filter_criteria: Cell<CargoType>,
    /// Filter for industries
    string_filter: WindowCell<StringFilter>,
    /// Filter editbox
    industry_editbox: QueryString,
    /// Rebuild the industry list on a regular interval.
    _rebuild_interval: IntervalTimer<Self>,
}

impl Drop for IndustryDirectoryWindow {
    /// The destructor.
    fn drop(&mut self) {
        last_sorting().set(self.industries.with(GUIList::get_listing));
    }
}

impl IndustryDirectoryWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &INDUSTRY_DIRECTORY_DESC,
            |w| Self {
                industries: WindowCell::new(GUIList::new()),
                filtering: Cell::new(false),
                produced_cargo_filter_criteria: Cell::new(CargoFilterCriteria::CF_ANY),
                accepted_cargo_filter_criteria: Cell::new(CargoFilterCriteria::CF_ANY),
                string_filter: WindowCell::new(StringFilter::new(None, true)),
                industry_editbox: QueryString::new(
                    MAX_FILTER_LENGTH * MAX_CHAR_LENGTH,
                    MAX_FILTER_LENGTH,
                ),
                _rebuild_interval: IntervalTimer::new(w, 3000, |this: &Self, w, _| {
                    this.industries.with_mut(GUIList::force_resort);
                    this.build_sort_industries_list(w);
                }),
            },
            |this, w| {
                w.create_nested_tree();

                this.industries.with_mut(|industries| {
                    industries.set_listing(last_sorting().get());
                    industries.force_rebuild();
                });

                w.finish_init_nested(window_number);

                this.build_sort_industries_list(w);

                w.set_query_string(WID_ID_FILTER, |this: &Self| &this.industry_editbox);
                this.industry_editbox
                    .set_cancel_button(QueryString::ACTION_CLEAR);
            },
        )
    }

    /// `SetProducedCargoFilter` and `SetAcceptedCargoFilter`: set one of the two cargo filters for
    /// the industry list.
    fn set_cargo_filter(&self, criteria: &Cell<CargoType>, cargo_type: CargoType) {
        if criteria.get() == cargo_type {
            return;
        }
        criteria.set(cargo_type);
        /* deactivate filter if criteria is 'Show All', activate it otherwise */
        self.filtering.set(
            self.produced_cargo_filter_criteria.get() != CargoFilterCriteria::CF_ANY
                || self.accepted_cargo_filter_criteria.get() != CargoFilterCriteria::CF_ANY,
        );
        self.industries.with_mut(GUIList::force_rebuild);
    }

    /// `GetCargoFilterLabel`.
    fn get_cargo_filter_label(cargo_type: CargoType) -> StringID {
        match cargo_type {
            CargoFilterCriteria::CF_ANY => STR_INDUSTRY_DIRECTORY_FILTER_ALL_TYPES,
            CargoFilterCriteria::CF_NONE => STR_INDUSTRY_DIRECTORY_FILTER_NONE,
            _ => cargo_spec_get(cargo_type).name(),
        }
    }

    /// The industry in a row of the list. A text of a callback can show an error, so nothing
    /// borrows the list while a line is made.
    fn industry_at(&self, row: usize) -> Option<IndustryRef> {
        let industry = self.industries.with(|list| list.get(row).copied());
        industry.map(IndustryRef::get)
    }

    /// `GetIndustryListWidth`: get the width needed to draw the longest industry line. Returns width
    /// of the longest industry line, including padding.
    fn get_industry_list_width(&self, w: WindowRef) -> usize {
        let mut width = w.scrollbar(WID_ID_HSCROLLBAR).count().cast_unsigned();
        let count = self.industries.with(|industries| industries.len());
        for row in w.scrollbar(WID_ID_VSCROLLBAR).visible_range(count) {
            if let Some(i) = self.industry_at(row) {
                let text = self.get_industry_string(i);
                width = width.max(get_string_bounding_box(&text, FontSize::FS_NORMAL).width);
            }
        }
        width as usize
    }

    /// `BuildSortIndustriesList`: (re)build industries list.
    fn build_sort_industries_list(&self, w: WindowRef) {
        let produced = self.produced_cargo_filter_criteria.get();
        self.industries.with_mut(|industries| {
            if industries.need_rebuild() {
                industries.reserve(industry_count());
                self.string_filter.with_mut(|string_filter| {
                    let passes = |i: &IndustryRef| {
                        string_filter.is_empty() || i.passes_filter(string_filter)
                    };
                    let passing = iterate_industries().filter(passes);
                    industries.rebuild(passing.map(IndustryRef::index));
                });

                if self.filtering.get() {
                    let accepted = self.accepted_cargo_filter_criteria.get();
                    industries.filter(|&i| cargo_filter(IndustryRef::get(i), accepted, produced));
                }

                // Update scrollbar as well.
                w.scrollbar(WID_ID_VSCROLLBAR).set_count(industries.len());
            }

            let sort_type = SorterType::of(industries);
            industries.sort(|&a, &b| {
                let (a, b) = (IndustryRef::get(a), IndustryRef::get(b));
                match sort_type {
                    SorterType::ByName => industry_name_sorter(a, b),
                    SorterType::ByType => industry_type_sorter(a, b),
                    SorterType::ByProduction => industry_production_sorter(a, b, produced),
                    SorterType::ByTransported => industry_transported_cargo_sorter(a, b, produced),
                    _ => not_reached(),
                }
            });
        });

        w.set_dirty();
    }

    /// `GetStringForNumCargo`.
    const fn get_string_for_num_cargo(count: usize) -> StringID {
        match count {
            0 => STR_INDUSTRY_DIRECTORY_ITEM_NOPROD,
            1 => STR_INDUSTRY_DIRECTORY_ITEM_PROD1,
            2 => STR_INDUSTRY_DIRECTORY_ITEM_PROD2,
            3 => STR_INDUSTRY_DIRECTORY_ITEM_PROD3,
            _ => STR_INDUSTRY_DIRECTORY_ITEM_PRODMORE,
        }
    }

    /// `GetIndustryString`: get the text of an industry's line.
    fn get_industry_string(&self, i: IndustryRef) -> Vec<u8> {
        const MAX_DISPLAYED_CARGOES: usize = 3;

        let ind_type = i.r#type();
        let texts = IndustryTexts {
            ind: Some(i),
            ind_type,
            indspec: IndustrySpecRef::get(ind_type),
        };

        /* Get industry productions (CargoType, production, suffix, transported) */
        let mut cargos = Vec::new();
        for (slot, p) in i.produced_slots().enumerate() {
            if !is_valid_cargo_type(p.cargo) {
                continue;
            }
            let suffix = texts.get_cargo_suffix(
                CargoSuffixInOut::CARGOSUFFIX_OUT,
                CargoSuffixType::CST_DIR,
                p.cargo,
                slot,
            );
            cargos.push(CargoInfo {
                cargo_type: p.cargo,
                production: p.last_month.production,
                transported: percents_transported(p),
                suffix: suffix.text,
            });
        }

        let production = |a: &CargoInfo, b: &CargoInfo| b.production.cmp(&a.production);
        let transported = |a: &CargoInfo, b: &CargoInfo| b.transported.cmp(&a.transported);
        // The places in `cargos` in the order of the line, as `std::sort` takes only what is copied.
        let mut order: [usize; INDUSTRY_NUM_OUTPUTS] = std::array::from_fn(|place| place);
        let order = &mut order[..cargos.len()];
        if self.industries.with(SorterType::of) == SorterType::ByTransported {
            /* Sort by descending transported, then descending production */
            std_sort(order, |&a, &b| {
                let (a, b) = (&cargos[a], &cargos[b]);
                transported(a, b).then(production(a, b)).is_lt()
            });
        } else {
            /* Sort by descending production, then descending transported */
            std_sort(order, |&a, &b| {
                let (a, b) = (&cargos[a], &cargos[b]);
                production(a, b).then(transported(a, b)).is_lt()
            });
        }

        /* If the produced cargo filter is active then move the filtered cargo to the beginning of the list,
         * because this is the one the player interested in, and that way it is not hidden in the 'n' more cargos */
        let cargo_type = self.produced_cargo_filter_criteria.get();
        if cargo_type != CargoFilterCriteria::CF_ANY
            && cargo_type != CargoFilterCriteria::CF_NONE
            && let Some(filtered_ci) = order
                .iter()
                .position(|&ci| cargos[ci].cargo_type == cargo_type)
        {
            order[..=filtered_ci].rotate_right(1);
        }

        let mut params: [StringParameter; 2 + 5 * MAX_DISPLAYED_CARGOES] =
            std::array::from_fn(|_| Empty.into());
        let mut count = 0;
        let mut push = |param| {
            params[count] = StringParameter::from(param);
            count += 1;
        };

        /* Industry name */
        push(Integer(i.index().base().into()));

        /* Display first MAX_DISPLAYED_CARGOES cargoes */
        for &ci in order.iter().take(MAX_DISPLAYED_CARGOES) {
            let ci = &cargos[ci];
            push(Integer(STR_INDUSTRY_DIRECTORY_ITEM_INFO.base().into()));
            push(Integer(ci.cargo_type.base().into()));
            push(Integer(ci.production.into()));
            push(String(&ci.suffix));
            push(Integer(ci.transported.into()));
        }

        /* Undisplayed cargos if any */
        if cargos.len() > MAX_DISPLAYED_CARGOES {
            push(Integer((cargos.len() - MAX_DISPLAYED_CARGOES) as u64));
        }

        let string = Self::get_string_for_num_cargo(cargos.len());
        get_string_with_params(string, &mut params[..count])
    }

    /// Draw the visible lines of the list, below each other from the top of `ir` on.
    fn draw_list(&self, w: WindowRef, mut ir: Rect) {
        ir = w.scrollbar(WID_ID_HSCROLLBAR).scroll_rect(ir, 1);

        let count = self.industries.with(|industries| industries.len());
        if count == 0 {
            let none = get_string(STR_INDUSTRY_DIRECTORY_NONE, []);
            draw_string_in(ir, &none, TextStyle::DEFAULT);
            return;
        }
        let acf_cargo_type = self.accepted_cargo_filter_criteria.get();
        let step_height = w.resize().step_height;
        for row in w.scrollbar(WID_ID_VSCROLLBAR).visible_range(count) {
            let Some(i) = self.industry_at(row) else {
                break;
            };
            let mut style = TextStyle::DEFAULT;
            if acf_cargo_type != CargoFilterCriteria::CF_ANY
                && acf_cargo_type != CargoFilterCriteria::CF_NONE
                && i.temporarily_refuses_cargo(acf_cargo_type)
            {
                style.colour = TextColour::TC_GREY.with_flag(TextColour::TC_FORCED);
            }
            draw_string_in(ir, &self.get_industry_string(i), style);

            ir.top = ir.top.wrapping_add_unsigned(step_height);
        }
    }

    /// `BuildCargoDropDownList`.
    fn build_cargo_drop_down_list() -> DropDownList {
        let mut list = DropDownList::new();

        for criteria in [
            /* Add item for disabling filtering. */
            CargoFilterCriteria::CF_ANY,
            /* Add item for industries not producing anything, e.g. power plants */
            CargoFilterCriteria::CF_NONE,
        ] {
            let label = get_string(Self::get_cargo_filter_label(criteria), []);
            let value = criteria.base().into();
            list.push(make_drop_down_list_string_item(label, value, false, false));
        }

        /* Add cargos */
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
}

impl WindowHandler for IndustryDirectoryWindow {
    fn on_init(&self, w: WindowRef) {
        // `SetCargoFilterArray`: populate the filter list and set the cargo filter criteria. The
        // list stays as it is until the next time it is rebuilt.
        self.produced_cargo_filter_criteria
            .set(CargoFilterCriteria::CF_ANY);
        self.accepted_cargo_filter_criteria
            .set(CargoFilterCriteria::CF_ANY);
        self.filtering.set(false);

        w.scrollbar(WID_ID_HSCROLLBAR).set_count(0);
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let label = |criteria: &Cell<CargoType>| {
            let label = Self::get_cargo_filter_label(criteria.get());
            Integer(label.base().into())
        };
        match widget {
            WID_ID_CAPTION => {
                let shown = i64::from(w.scrollbar(WID_ID_VSCROLLBAR).count());
                let params = [
                    Integer(shown.cast_unsigned()),
                    Integer(industry_count() as u64),
                ];
                get_string(STR_INDUSTRY_DIRECTORY_CAPTION, params)
            }

            WID_ID_DROPDOWN_CRITERIA => {
                let sort_type = self.industries.with(GUIList::sort_type);
                get_string(SORTER_NAMES[usize::from(sort_type)], [])
            }

            WID_ID_FILTER_BY_ACC_CARGO => get_string(
                STR_INDUSTRY_DIRECTORY_ACCEPTED_CARGO_FILTER,
                [label(&self.accepted_cargo_filter_criteria)],
            ),

            WID_ID_FILTER_BY_PROD_CARGO => get_string(
                STR_INDUSTRY_DIRECTORY_PRODUCED_CARGO_FILTER,
                [label(&self.produced_cargo_filter_criteria)],
            ),

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_ID_DROPDOWN_ORDER => {
                let state = if self.industries.with(GUIList::is_desc_sort_order) {
                    SortButtonState::SBS_DOWN
                } else {
                    SortButtonState::SBS_UP
                };
                w.draw_sort_button_state(widget, state);
            }

            WID_ID_INDUSTRY_LIST => {
                let ir = r.shrink(widget_dimensions().framerect);

                /* Setup a clipping rectangle... */
                let Some(mut tmp_dpi) = fill_draw_pixel_info(ir) else {
                    return;
                };
                /* ...but keep coordinates relative to the window. */
                tmp_dpi.left += ir.left;
                tmp_dpi.top += ir.top;

                with_cur_dpi(tmp_dpi, || self.draw_list(w, ir));
            }

            _ => {}
        }
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        match widget {
            WID_ID_DROPDOWN_ORDER => {
                let text = w.core_widget(widget).string();
                let mut d = get_string_id_bounding_box(text, FontSize::FS_NORMAL);
                // Doubled since the string is centred and it also looks better.
                let button = sort_button_width().wrapping_mul(2);
                d.width = d.width.wrapping_add(padding.width).wrapping_add(button);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_ID_DROPDOWN_CRITERIA => {
                let mut d = get_string_list_bounding_box(&SORTER_NAMES, FontSize::FS_NORMAL);
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_ID_INDUSTRY_LIST => {
                let none = STR_INDUSTRY_DIRECTORY_NONE;
                let mut d = get_string_id_bounding_box(none, FontSize::FS_NORMAL);
                size.fill.height = d.height;
                size.resize.height = d.height;
                d.height = d.height.wrapping_mul(5);
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        // Cargo filter dropdown
        let show_cargoes = |criteria: &Cell<CargoType>| {
            let list = Self::build_cargo_drop_down_list();
            let selected = criteria.get().base().into();
            show_drop_down_list(w, list, selected, widget, 0, DropDownOptions::EMPTY);
        };
        match widget {
            WID_ID_DROPDOWN_ORDER => {
                self.industries.with_mut(GUIList::toggle_sort_order);
                w.set_dirty();
            }

            WID_ID_DROPDOWN_CRITERIA => {
                let selected = self.industries.with(GUIList::sort_type).into();
                show_drop_down_menu(w, &SORTER_NAMES, selected, widget, 0, 0, 0);
            }

            WID_ID_FILTER_BY_ACC_CARGO => show_cargoes(&self.accepted_cargo_filter_criteria),

            WID_ID_FILTER_BY_PROD_CARGO => show_cargoes(&self.produced_cargo_filter_criteria),

            WID_ID_INDUSTRY_LIST => {
                let clicked = self.industries.with(|industries| {
                    let top = widget_dimensions().framerect.top.into();
                    let vscroll = w.scrollbar(WID_ID_VSCROLLBAR);
                    let place = vscroll.scrolled_item(industries.len(), pt.y, w, widget, top, -1);
                    place.map(|place| industries[place])
                });
                // The industry may be gone since the list was painted. The original reads it still.
                let industry = clicked.and_then(|i| IndustryRef::get_if_valid(i.base().into()));
                if let Some(industry) = industry {
                    let tile = industry.location_tile();
                    if ctrl_pressed() {
                        show_extra_viewport_window(tile);
                    } else {
                        scroll_main_window_to_tile(tile, false);
                    }
                }
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original passes the index of the item on as a byte"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        match widget {
            WID_ID_DROPDOWN_CRITERIA => {
                if i32::from(self.industries.with(GUIList::sort_type)) != index {
                    self.industries.with_mut(|industries| {
                        industries.set_sort_type(index as u8, SORTER_NAMES.len());
                    });
                    self.build_sort_industries_list(w);
                }
            }

            WID_ID_FILTER_BY_ACC_CARGO => {
                let cargo_type = CargoType::from_base(index as u8);
                self.set_cargo_filter(&self.accepted_cargo_filter_criteria, cargo_type);
                self.build_sort_industries_list(w);
            }

            WID_ID_FILTER_BY_PROD_CARGO => {
                let cargo_type = CargoType::from_base(index as u8);
                self.set_cargo_filter(&self.produced_cargo_filter_criteria, cargo_type);
                self.build_sort_industries_list(w);
            }

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        let framerect = widget_dimensions().framerect;
        w.scrollbar(WID_ID_VSCROLLBAR).set_capacity_from_widget(
            w,
            WID_ID_INDUSTRY_LIST,
            framerect.vertical().cast_signed(),
        );
        w.scrollbar(WID_ID_HSCROLLBAR).set_capacity_from_widget(
            w,
            WID_ID_INDUSTRY_LIST,
            framerect.horizontal().cast_signed(),
        );
    }

    fn on_editbox_changed(&self, w: WindowRef, widget: WidgetID) {
        if widget == WID_ID_FILTER {
            self.string_filter
                .with_mut(|filter| self.industry_editbox.set_filter_term_of(filter));
            let data = IndustryDirectoryInvalidateWindowData::IDIWD_FORCE_REBUILD;
            w.invalidate_data(data.to_underlying().into(), true);
        }
    }

    fn on_paint(&self, w: WindowRef) {
        if self.industries.with(GUIList::need_rebuild) {
            self.build_sort_industries_list(w);
        }
        let width = self.get_industry_list_width(w);
        w.scrollbar(WID_ID_HSCROLLBAR).set_count(width);
        w.draw_widgets();
    }

    fn on_invalidate_data(&self, _w: WindowRef, data: i32, _gui_scope: bool) {
        let is = |reason: IndustryDirectoryInvalidateWindowData| {
            data == i32::from(reason.to_underlying())
        };
        self.industries.with_mut(|industries| {
            if is(IndustryDirectoryInvalidateWindowData::IDIWD_FORCE_REBUILD) {
                /* This needs to be done in command-scope to enforce rebuilding before resorting invalid data */
                industries.force_rebuild();
            } else if !is(IndustryDirectoryInvalidateWindowData::IDIWD_PRODUCTION_CHANGE)
                || SorterType::of(industries) == SorterType::ByProduction
            {
                industries.force_resort();
            }
        });
    }
}

/// `IndustryDirectoryWindow::hotkeys`.
static INDUSTRY_DIRECTORY_HOTKEYS: HotkeyList = HotkeyList::new(
    "industrydirectory",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        WID_ID_FILTER,
    )],
    None,
);

/// `_nested_industry_directory_widgets`: widget definition of the industry directory gui.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_INDUSTRY_DIRECTORY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_ID_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_ID_DROPDOWN_ORDER), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_BROWN, WID_ID_DROPDOWN_CRITERIA), set_tool_tip(STR_TOOLTIP_SORT_CRITERIA),
                nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_BROWN, WID_ID_FILTER), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_BROWN, WID_ID_FILTER_BY_ACC_CARGO), set_minimal_size(225, 12), set_fill(0, 1), set_tool_tip(STR_TOOLTIP_FILTER_CRITERIA),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_BROWN, WID_ID_FILTER_BY_PROD_CARGO), set_minimal_size(225, 12), set_fill(0, 1), set_tool_tip(STR_TOOLTIP_FILTER_CRITERIA),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN), set_resize(1, 0), end_container(),
            end_container(),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_ID_INDUSTRY_LIST), set_tool_tip(STR_INDUSTRY_DIRECTORY_LIST_TOOLTIP), set_resize(1, 1), set_scrollbar(WID_ID_VSCROLLBAR),
            end_container(),
        end_container(),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_ID_VSCROLLBAR),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::NWID_HSCROLLBAR, Colours::COLOUR_BROWN, WID_ID_HSCROLLBAR),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
    end_container(),
];

/// `_industry_directory_desc`: window definition of the industry directory gui.
pub(crate) static INDUSTRY_DIRECTORY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "list_industries",
    (428, 190),
    WindowClass::WC_INDUSTRY_DIRECTORY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_INDUSTRY_DIRECTORY_WIDGETS,
)
.with_hotkeys(&INDUSTRY_DIRECTORY_HOTKEYS);

/// `ShowIndustryDirectory`: open the industry directory.
pub(crate) fn show_industry_directory() {
    let window_number = WindowNumber::from_base(0);
    let open = IndustryDirectoryWindow::open;
    let _ = allocate_window_desc_front(&INDUSTRY_DIRECTORY_DESC, window_number, open);
}
