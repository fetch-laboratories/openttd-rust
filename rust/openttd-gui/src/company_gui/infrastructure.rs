/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Company infrastructure window (`company_gui.cpp`).

use crate::rail_gui::pip;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    CompanyRef, Fill, IntervalTimer, NWidgetPart, PC_WHITE, Rect, RustWindowDesc, TextStyle,
    WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowCell, WindowClass,
    WindowDefaultFlags, WindowHandler, WindowPosition, WindowRef, airport_maintenance_cost,
    allocate_window_desc_front, canal_maintenance_cost, draw_string, draw_string_in, get_height,
    get_rail_type_info, get_road_type_info, get_string, get_string_bounding_box,
    get_string_id_bounding_box, get_string_list_width, gfx_fill_rect, new_window,
    rail_maintenance_cost, road_maintenance_cost, road_type_is_road, road_type_is_tram,
    settings_game, signal_maintenance_cost, station_maintenance_cost, using_wallclock_units,
    widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_COMPANY_INFRASTRUCTURE_VIEW_AIRPORTS, STR_COMPANY_INFRASTRUCTURE_VIEW_CANALS,
    STR_COMPANY_INFRASTRUCTURE_VIEW_CAPTION, STR_COMPANY_INFRASTRUCTURE_VIEW_RAIL_SECT,
    STR_COMPANY_INFRASTRUCTURE_VIEW_ROAD_SECT, STR_COMPANY_INFRASTRUCTURE_VIEW_SIGNALS,
    STR_COMPANY_INFRASTRUCTURE_VIEW_STATION_SECT, STR_COMPANY_INFRASTRUCTURE_VIEW_STATIONS,
    STR_COMPANY_INFRASTRUCTURE_VIEW_TOTAL_PERIOD, STR_COMPANY_INFRASTRUCTURE_VIEW_TOTAL_YEAR,
    STR_COMPANY_INFRASTRUCTURE_VIEW_TRAM_SECT, STR_COMPANY_INFRASTRUCTURE_VIEW_WATER_SECT,
    STR_JUST_COMMA, STR_NULL,
};
use openttd_kernels::type_registry::{iterate_sorted_railtypes, iterate_sorted_roadtypes};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_text_lines, set_resize,
    set_scrollbar,
};
use openttd_kernels::widgets::{WID_CI_CAPTION, WID_CI_LIST, WID_CI_SCROLLBAR};
use std::cell::Cell;

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_COMPANY_INFRASTRUCTURE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_CI_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_CI_LIST), set_fill(1, 1), set_resize(0, 1),
                set_minimal_text_lines(5, pip(WidgetDimensions::UNSCALED.framerect.vertical().cast_signed()), FontSize::FS_NORMAL), set_scrollbar(WID_CI_SCROLLBAR),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_CI_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
        end_container(),
    end_container(),
];

/// `_company_infrastructure_desc`: description of [`CompanyInfrastructureWindow`].
pub(crate) static COMPANY_INFRASTRUCTURE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "company_infrastructure",
    (0, 0),
    WindowClass::WC_COMPANY_INFRASTRUCTURE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_COMPANY_INFRASTRUCTURE_WIDGETS,
);

/// `CompanyInfrastructureWindow::InfrastructureItemType`: type of entry in the list.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InfrastructureItemType(u8);

impl InfrastructureItemType {
    /// Section header (`InfrastructureItemType::Header`).
    const HEADER: Self = Self(0);
    /// Spacer (`InfrastructureItemType::Spacer`).
    const SPACER: Self = Self(1);
    /// Label with values (`InfrastructureItemType::Value`).
    const VALUE: Self = Self(2);
    /// Total cost (`InfrastructureItemType::Total`).
    const TOTAL: Self = Self(3);
}

#[derive(Clone, Copy, Debug)]
struct InfrastructureItem {
    r#type: InfrastructureItemType,
    label: StringID,
    count: u32,
    cost: i64,
}

impl InfrastructureItem {
    const fn header(label: StringID) -> Self {
        Self {
            r#type: InfrastructureItemType::HEADER,
            label,
            count: 0,
            cost: 0,
        }
    }

    const fn spacer() -> Self {
        Self {
            r#type: InfrastructureItemType::SPACER,
            label: STR_NULL,
            count: 0,
            cost: 0,
        }
    }

    const fn value(label: StringID, count: u32, cost: i64) -> Self {
        Self {
            r#type: InfrastructureItemType::VALUE,
            label,
            count,
            cost,
        }
    }

    const fn total(cost: i64) -> Self {
        Self {
            r#type: InfrastructureItemType::TOTAL,
            label: STR_NULL,
            count: 0,
            cost,
        }
    }
}

/// Window with detailed information about the company's infrastructure
/// (`CompanyInfrastructureWindow`).
struct CompanyInfrastructureWindow {
    count_width: Cell<u32>,
    cost_width: Cell<u32>,
    list: WindowCell<Vec<InfrastructureItem>>,
    _redraw_interval: IntervalTimer<Self>,
}

impl CompanyInfrastructureWindow {
    fn push_rail_section(c: CompanyRef, list: &mut Vec<InfrastructureItem>) -> i64 {
        let mut cost: i64 = 0;
        let rail_total = c.infrastructure_rail_total();
        if rail_total == 0 {
            return 0;
        }
        // Rail types and signals.
        list.push(InfrastructureItem::header(
            STR_COMPANY_INFRASTRUCTURE_VIEW_RAIL_SECT,
        ));

        for rt in iterate_sorted_railtypes() {
            let pieces = c.infrastructure_rail(rt);
            if pieces == 0 {
                continue;
            }
            let monthly_cost = rail_maintenance_cost(rt, pieces, rail_total);
            cost = cost.saturating_add(monthly_cost);
            list.push(InfrastructureItem::value(
                get_rail_type_info(rt).name(),
                pieces,
                monthly_cost,
            ));
        }

        let signals = c.infrastructure_signal();
        if signals > 0 {
            let monthly_cost = signal_maintenance_cost(signals);
            cost = cost.saturating_add(monthly_cost);
            list.push(InfrastructureItem::value(
                STR_COMPANY_INFRASTRUCTURE_VIEW_SIGNALS,
                signals,
                monthly_cost,
            ));
        }
        cost
    }

    fn push_road_section(
        c: CompanyRef,
        list: &mut Vec<InfrastructureItem>,
        total: u32,
        header: StringID,
        matches_type: fn(openttd_kernels::road_type::RoadType) -> bool,
    ) -> i64 {
        if total == 0 {
            return 0;
        }
        if !list.is_empty() {
            list.push(InfrastructureItem::spacer());
        }
        list.push(InfrastructureItem::header(header));

        let mut cost: i64 = 0;
        for rt in iterate_sorted_roadtypes() {
            if !matches_type(rt) {
                continue;
            }
            let pieces = c.infrastructure_road(rt);
            if pieces == 0 {
                continue;
            }
            let monthly_cost = road_maintenance_cost(rt, pieces, total);
            cost = cost.saturating_add(monthly_cost);
            list.push(InfrastructureItem::value(
                get_road_type_info(rt).name(),
                pieces,
                monthly_cost,
            ));
        }
        cost
    }

    fn push_water_and_station_sections(c: CompanyRef, list: &mut Vec<InfrastructureItem>) -> i64 {
        let mut cost: i64 = 0;
        let water = c.infrastructure_water();
        if water > 0 {
            // Canals, locks, and ship depots (docks are counted as stations).
            if !list.is_empty() {
                list.push(InfrastructureItem::spacer());
            }
            list.push(InfrastructureItem::header(
                STR_COMPANY_INFRASTRUCTURE_VIEW_WATER_SECT,
            ));

            let monthly_cost = canal_maintenance_cost(water);
            cost = cost.saturating_add(monthly_cost);
            list.push(InfrastructureItem::value(
                STR_COMPANY_INFRASTRUCTURE_VIEW_CANALS,
                water,
                monthly_cost,
            ));
        }

        let airport_cost = airport_maintenance_cost(c.index());
        let station = c.infrastructure_station();
        if airport_cost > 0 || station > 0 {
            // Stations and airports.
            if !list.is_empty() {
                list.push(InfrastructureItem::spacer());
            }
            list.push(InfrastructureItem::header(
                STR_COMPANY_INFRASTRUCTURE_VIEW_STATION_SECT,
            ));

            if station > 0 {
                let monthly_cost = station_maintenance_cost(station);
                cost = cost.saturating_add(monthly_cost);
                list.push(InfrastructureItem::value(
                    STR_COMPANY_INFRASTRUCTURE_VIEW_STATIONS,
                    station,
                    monthly_cost,
                ));
            }

            if airport_cost > 0 {
                cost = cost.saturating_add(airport_cost);
                list.push(InfrastructureItem::value(
                    STR_COMPANY_INFRASTRUCTURE_VIEW_AIRPORTS,
                    c.infrastructure_airport(),
                    airport_cost,
                ));
            }
        }
        cost
    }

    fn update_infrastructure_list(&self, w: WindowRef) {
        let count = self.list.with_mut(|list| {
            list.clear();

            let c = CompanyRef::from_valid_id(w.company_number())?;

            // Collect rail, road, tram, water, and station/airport infrastructure sections.
            let mut total_monthly_cost: i64 = 0;
            total_monthly_cost =
                total_monthly_cost.saturating_add(Self::push_rail_section(c, list));
            // Road types.
            total_monthly_cost = total_monthly_cost.saturating_add(Self::push_road_section(
                c,
                list,
                c.infrastructure_road_total(),
                STR_COMPANY_INFRASTRUCTURE_VIEW_ROAD_SECT,
                road_type_is_road,
            ));
            // Tram types.
            total_monthly_cost = total_monthly_cost.saturating_add(Self::push_road_section(
                c,
                list,
                c.infrastructure_tram_total(),
                STR_COMPANY_INFRASTRUCTURE_VIEW_TRAM_SECT,
                road_type_is_tram,
            ));
            total_monthly_cost =
                total_monthly_cost.saturating_add(Self::push_water_and_station_sections(c, list));

            if settings_game().economy.infrastructure_maintenance.get() {
                // Total monthly maintenance cost.
                list.push(InfrastructureItem::spacer());
                list.push(InfrastructureItem::total(total_monthly_cost));
            }

            Some(list.len())
        });

        if let Some(count) = count {
            // Update scrollbar.
            w.scrollbar(WID_CI_SCROLLBAR).set_count(count);
        }
    }
}

impl WindowHandler for CompanyInfrastructureWindow {
    fn on_init(&self, w: WindowRef) {
        self.update_infrastructure_list(w);
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_CI_CAPTION => get_string(
                STR_COMPANY_INFRASTRUCTURE_VIEW_CAPTION,
                [Integer(u64::from(w.company_number().base()))],
            ),
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn find_window_placement_and_resize(
        &self,
        w: WindowRef,
        def_width: i32,
        mut def_height: i32,
        allow_resize: bool,
    ) {
        if def_height == 0 {
            // Try to open the window with the exact required rows, but clamp to a reasonable limit.
            let line_height = get_height(FontSize::FS_NORMAL);
            let rows = (w
                .core_widget(WID_CI_LIST)
                .current_y()
                .wrapping_sub(widget_dimensions().framerect.vertical())
                / line_height.cast_unsigned())
            .cast_signed();
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_possible_wrap,
                reason = "static_cast<int>(std::size(this->list)) in CompanyInfrastructureWindow::FindWindowPlacementAndResize (company_gui.cpp)"
            )]
            let list_len = self.list.with(Vec::len) as i32;
            let delta = list_len.min(20) - rows;
            def_height = w.height() + delta * line_height;
        }

        w.base_find_window_placement_and_resize(def_width, def_height, allow_resize);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        // List of headers that might be used.
        const HEADER_STRINGS: &[StringID] = &[
            STR_COMPANY_INFRASTRUCTURE_VIEW_RAIL_SECT,
            STR_COMPANY_INFRASTRUCTURE_VIEW_ROAD_SECT,
            STR_COMPANY_INFRASTRUCTURE_VIEW_TRAM_SECT,
            STR_COMPANY_INFRASTRUCTURE_VIEW_WATER_SECT,
            STR_COMPANY_INFRASTRUCTURE_VIEW_STATION_SECT,
        ];
        // List of labels that might be used.
        const LABEL_STRINGS: &[StringID] = &[
            STR_COMPANY_INFRASTRUCTURE_VIEW_SIGNALS,
            STR_COMPANY_INFRASTRUCTURE_VIEW_CANALS,
            STR_COMPANY_INFRASTRUCTURE_VIEW_STATIONS,
            STR_COMPANY_INFRASTRUCTURE_VIEW_AIRPORTS,
        ];

        if widget != WID_CI_LIST {
            return;
        }

        let dims = widget_dimensions();
        let mut max_count: u32 = 1000; // Some random number to reserve minimum space.
        let mut max_cost: i64 = 1_000_000; // Some random number to reserve minimum space.

        let max_header_width = get_string_list_width(HEADER_STRINGS, FontSize::FS_NORMAL);
        let mut max_label_width = get_string_list_width(LABEL_STRINGS, FontSize::FS_NORMAL);

        // Include width of all possible rail and road types.
        for rt in iterate_sorted_railtypes() {
            max_label_width = max_label_width.max(
                get_string_id_bounding_box(get_rail_type_info(rt).name(), FontSize::FS_NORMAL)
                    .width,
            );
        }
        for rt in iterate_sorted_roadtypes() {
            max_label_width = max_label_width.max(
                get_string_id_bounding_box(get_road_type_info(rt).name(), FontSize::FS_NORMAL)
                    .width,
            );
        }

        self.list.with(|list| {
            for entry in list {
                max_count = max_count.max(entry.count);
                max_cost = max_cost.max(entry.cost.saturating_mul(12));
            }
        });

        max_label_width += dims.hsep_indent.cast_unsigned();
        let count_width = get_string_bounding_box(
            &get_string(STR_JUST_COMMA, [Integer(u64::from(max_count))]),
            FontSize::FS_NORMAL,
        )
        .width;
        self.count_width.set(count_width);

        let cost_width = if settings_game().economy.infrastructure_maintenance.get() {
            let total_str = if using_wallclock_units(false) {
                STR_COMPANY_INFRASTRUCTURE_VIEW_TOTAL_PERIOD
            } else {
                STR_COMPANY_INFRASTRUCTURE_VIEW_TOTAL_YEAR
            };
            get_string_bounding_box(
                &get_string(total_str, [Integer(max_cost.cast_unsigned())]),
                FontSize::FS_NORMAL,
            )
            .width
        } else {
            0
        };
        self.cost_width.set(cost_width);

        let width = max_label_width
            + dims.hsep_wide.cast_unsigned()
            + count_width
            + dims.hsep_wide.cast_unsigned()
            + cost_width;
        size.size.width = width.max(max_header_width) + dims.framerect.horizontal();

        let line_height = get_height(FontSize::FS_NORMAL).cast_unsigned();
        size.fill.height = line_height;
        size.resize.height = line_height;
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_CI_LIST {
            return;
        }

        let dims = widget_dimensions();
        // We allocate space from end-to-start so the label fills.
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let line_height = get_height(FontSize::FS_NORMAL);
        let count_width = self.count_width.get().cast_signed();
        let cost_width = self.cost_width.get().cast_signed();
        let total_str = if using_wallclock_units(false) {
            STR_COMPANY_INFRASTRUCTURE_VIEW_TOTAL_PERIOD
        } else {
            STR_COMPANY_INFRASTRUCTURE_VIEW_TOTAL_YEAR
        };
        let maintenance = settings_game().economy.infrastructure_maintenance.get();

        let ir = r.shrink(dims.framerect);
        let mut countr = ir.with_width(count_width, !rtl);
        let mut costr = ir
            .indent(count_width + dims.hsep_wide, !rtl)
            .with_width(cost_width, !rtl);
        let mut labelr = ir.indent(
            count_width + dims.hsep_wide + cost_width + dims.hsep_wide,
            !rtl,
        );

        let right_forced = TextStyle {
            colour: TextColour::TC_BLACK,
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            ..TextStyle::DEFAULT
        };
        let white_right_forced = TextStyle {
            colour: TextColour::TC_WHITE,
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            ..TextStyle::DEFAULT
        };

        self.list.with(|list| {
            let range = w.scrollbar(WID_CI_SCROLLBAR).visible_range(list.len());
            for entry in &list[range] {
                match entry.r#type {
                    InfrastructureItemType::HEADER => {
                        // Header is allowed to fill the window's width.
                        draw_string(
                            ir.left,
                            ir.right,
                            labelr.top,
                            &get_string(entry.label, []),
                            TextStyle {
                                colour: TextColour::TC_ORANGE,
                                ..TextStyle::DEFAULT
                            },
                        );
                    }
                    InfrastructureItemType::SPACER => {}
                    InfrastructureItemType::TOTAL => {
                        // Draw line in the spacer above the total.
                        let bar = costr
                            .translate(0, -dims.vsep_normal)
                            .with_height(i32::from(dims.fullbevel.top), false);
                        gfx_fill_rect(bar, Fill::Opaque(PC_WHITE));
                        draw_string_in(
                            costr,
                            &get_string(
                                total_str,
                                [Integer(entry.cost.saturating_mul(12).cast_unsigned())],
                            ),
                            right_forced,
                        );
                    }
                    InfrastructureItemType::VALUE => {
                        draw_string_in(
                            labelr.indent(dims.hsep_indent, rtl),
                            &get_string(entry.label, []),
                            TextStyle {
                                colour: TextColour::TC_WHITE,
                                ..TextStyle::DEFAULT
                            },
                        );
                        draw_string_in(
                            countr,
                            &get_string(STR_JUST_COMMA, [Integer(u64::from(entry.count))]),
                            white_right_forced,
                        );
                        if maintenance {
                            draw_string_in(
                                costr,
                                &get_string(
                                    total_str,
                                    [Integer(entry.cost.saturating_mul(12).cast_unsigned())],
                                ),
                                right_forced,
                            );
                        }
                    }
                    _ => not_reached(),
                }

                labelr.top += line_height;
                countr.top += line_height;
                costr.top += line_height;
            }
        });
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_CI_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_CI_LIST,
            i32::from(widget_dimensions().framerect.top),
        );
    }

    /// Some data on this window has become invalid.
    ///
    /// `gui_scope` is whether the call is done from GUI scope. You may not do everything when not
    /// in GUI scope. See `InvalidateWindowData()` for details.
    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        w.re_init(0, 0, false);
    }
}

/// `ShowCompanyInfrastructure`: open the infrastructure window of a company.
pub(crate) fn show_company_infrastructure(company: CompanyID) {
    if !CompanyRef::is_valid_id(company) {
        return;
    }
    allocate_window_desc_front(&COMPANY_INFRASTRUCTURE_DESC, company.into(), |wno| {
        new_window(
            &COMPANY_INFRASTRUCTURE_DESC,
            |w| CompanyInfrastructureWindow {
                count_width: Cell::new(0),
                cost_width: Cell::new(0),
                list: WindowCell::new(Vec::new()),
                _redraw_interval: IntervalTimer::new(
                    w,
                    1000,
                    |this: &CompanyInfrastructureWindow, w, _| {
                        this.update_infrastructure_list(w);
                        w.set_widget_dirty(WID_CI_LIST);
                    },
                ),
            },
            |_this, w| {
                w.init_nested(wno);
                w.set_owner(w.company_number());
            },
        )
    });
}
