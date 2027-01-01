/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI that shows a small map of the world with metadata like owner or height (`smallmap_gui.cpp`,
//! `smallmap_gui.h`).

use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::CargoTypes;
use openttd_kernels::company_type::{CompanyID, CompanyMask};
use openttd_kernels::gfx_type::{
    Colours, DrawPixelInfo, Fill, FontSize, StringAlignment, TextColour,
};
use openttd_kernels::gui_api::{
    CustomWidgetClass, GivenPlace, IntervalTimer, LINKSTAT_COLOURS_IN_LEGENDA, LegendGeometry, Map,
    NUM_NO_COMPANY_ENTRIES, NWidContainerFlag, NWidContainerFlags, NWidgetClass, NWidgetPart,
    PC_BLACK, PC_VERY_LIGHT_YELLOW, PC_WHITE, Point, Rect, RustWindowDesc, SPR_EMPTY,
    SPR_IMG_CARGOFLOW, SPR_IMG_COMPANY_GENERAL, SPR_IMG_INDUSTRY, SPR_IMG_PLANTTREES,
    SPR_IMG_SHOW_COUNTOURS, SPR_IMG_SHOW_ROUTES, SPR_IMG_SHOW_VEHICLES, SPR_IMG_SMALLMAP,
    SPR_IMG_TOWN, SPR_IMG_ZOOMIN, SPR_IMG_ZOOMOUT, SZSP_NONE, ScrollWheelScrollingSetting,
    SharedLinkGraphOverlay, SizingType, SmallMapType, SmallMapView, TILE_HEIGHT_STEP,
    TIMER_BLINK_INTERVAL, TextStyle, TownRef, ViewportScrollMode, WidgetID, WidgetRef, WidgetType,
    WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef, World,
    ZOOM_BASE, allocate_window_desc_front, build_owner_legend, ceil_div, clamp,
    clear_industry_name_string_widths, compute_scroll, ctrl_pressed, current_text_dir, cursor,
    draw_small_map_tiles, draw_small_map_vehicles, draw_string, draw_string_in,
    fill_draw_pixel_info, find_window_by_id, get_height, get_industry_type_count, get_main_window,
    get_position_on_legend, get_string, get_string_bounding_box, get_string_id_bounding_box,
    gfx_fill_rect, invalidate_window_classes_data, inverse_remap_coords,
    inverse_remap_coords2_unclamped, is_valid_company, iterate_industries, local_company,
    make_custom_widget, make_nwidgets, new_window, overlay_cargo_mask_from_legend, pixel_to_tile,
    rebuild_colour_index_if_necessary, remap_tile, scale_gui_trad, scroll_window_to,
    scrolling_viewport, select_legend_item, set_all_legend_items, set_scrolling_viewport,
    set_smallmap_industry_highlight, set_smallmap_industry_highlight_state,
    set_smallmap_industry_name_width, set_smallmap_map_type, set_smallmap_show_heightmap,
    set_smallmap_show_ind_names, set_smallmap_show_towns, settings_client, smallmap_cargo_count,
    smallmap_company_count, smallmap_industry_count, smallmap_industry_highlight,
    smallmap_industry_highlight_state, smallmap_industry_legend_for_type,
    smallmap_industry_name_width, smallmap_legend_entry, smallmap_map_type,
    smallmap_show_heightmap, smallmap_show_ind_names, smallmap_show_towns, snd_click_beep,
    sync_displayed_industries, toggle_smallmap_industry_highlight_state, widget_dimensions,
    with_cur_dpi,
};
use openttd_kernels::industry_type::{IndustryID, IndustryType};
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_NULL, STR_SMALLMAP_CAPTION, STR_SMALLMAP_CENTER_TOOLTIP, STR_SMALLMAP_COMPANY,
    STR_SMALLMAP_DISABLE_ALL, STR_SMALLMAP_ENABLE_ALL, STR_SMALLMAP_INDUSTRY,
    STR_SMALLMAP_LINKSTATS, STR_SMALLMAP_SHOW_HEIGHT, STR_SMALLMAP_SHOW_INDUSTRY_NAMES,
    STR_SMALLMAP_TOOLTIP_CARGO_SELECTION, STR_SMALLMAP_TOOLTIP_COMPANY_SELECTION,
    STR_SMALLMAP_TOOLTIP_DISABLE_ALL_CARGOS, STR_SMALLMAP_TOOLTIP_DISABLE_ALL_COMPANIES,
    STR_SMALLMAP_TOOLTIP_DISABLE_ALL_INDUSTRIES, STR_SMALLMAP_TOOLTIP_ENABLE_ALL_CARGOS,
    STR_SMALLMAP_TOOLTIP_ENABLE_ALL_COMPANIES, STR_SMALLMAP_TOOLTIP_ENABLE_ALL_INDUSTRIES,
    STR_SMALLMAP_TOOLTIP_INDUSTRY_SELECTION, STR_SMALLMAP_TOOLTIP_SHOW_HEIGHT,
    STR_SMALLMAP_TOOLTIP_SHOW_INDUSTRIES_ON_MAP, STR_SMALLMAP_TOOLTIP_SHOW_INDUSTRY_NAMES,
    STR_SMALLMAP_TOOLTIP_SHOW_LAND_CONTOURS_ON_MAP, STR_SMALLMAP_TOOLTIP_SHOW_LAND_OWNERS_ON_MAP,
    STR_SMALLMAP_TOOLTIP_SHOW_LINK_STATS_ON_MAP, STR_SMALLMAP_TOOLTIP_SHOW_TRANSPORT_ROUTES_ON,
    STR_SMALLMAP_TOOLTIP_SHOW_VEGETATION_ON_MAP, STR_SMALLMAP_TOOLTIP_SHOW_VEHICLES_ON_MAP,
    STR_SMALLMAP_TOOLTIP_TOGGLE_TOWN_NAMES_ON_OFF, STR_SMALLMAP_TOWN, STR_SMALLMAP_TYPE_CONTOURS,
    STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_IN, STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_OUT,
};
use openttd_kernels::tile_type::TILE_SIZE;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_function, nwidget_id, set_fill,
    set_minimal_size, set_padding, set_resize, set_sprite_tip, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_SM_BLANK, WID_SM_CAPTION, WID_SM_CENTERMAP, WID_SM_CONTOUR, WID_SM_DISABLE_ALL,
    WID_SM_ENABLE_ALL, WID_SM_INDUSTRIES, WID_SM_LEGEND, WID_SM_LINKSTATS, WID_SM_MAP,
    WID_SM_MAP_BORDER, WID_SM_OWNERS, WID_SM_ROUTES, WID_SM_SELECT_BUTTONS, WID_SM_SHOW_HEIGHT,
    WID_SM_SHOW_IND_NAMES, WID_SM_SHOW_IND_NAMES_SEL, WID_SM_TOGGLETOWNNAME, WID_SM_VEGETATION,
    WID_SM_VEHICLES, WID_SM_ZOOM_IN, WID_SM_ZOOM_OUT,
};
use std::cell::Cell;

/// `TILE_SIZE` as `i32`.
const TILE_SIZE_I32: i32 = TILE_SIZE.cast_signed();

/// Minimal number of columns in the `WID_SM_LEGEND` widget for the `SMT_INDUSTRY` legend.
const INDUSTRY_MIN_NUMBER_OF_COLUMNS: u32 = 2;

/// Available kinds of zoomlevel changes (`SmallMapWindow::ZoomLevelChange`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ZoomLevelChange(u8);
impl ZoomLevelChange {
    /// Initialize zoom level.
    const ZLC_INITIALIZE: Self = Self(0);
    /// Zoom out.
    const ZLC_ZOOM_OUT: Self = Self(1);
    /// Zoom in.
    const ZLC_ZOOM_IN: Self = Self(2);
}

/// `SmallMapWindow::GetNumberRowsLegend`: get the number of rows in the legend from the number
/// of columns.
fn get_number_rows_legend(min_number_of_fixed_rows: u32, columns: u32) -> u32 {
    // Reserve one column for link colours
    let num_rows_linkstats = ceil_div(
        smallmap_cargo_count().cast_unsigned(),
        columns.wrapping_sub(1),
    );
    let num_rows_others = ceil_div(
        smallmap_industry_count()
            .max(smallmap_company_count())
            .cast_unsigned(),
        columns,
    );
    min_number_of_fixed_rows
        .max(num_rows_linkstats)
        .max(num_rows_others)
}

/// `SmallMapWindow::GetLegendHeight`: compute height given a number of columns.
fn get_legend_height(min_number_of_fixed_rows: u32, num_columns: u32) -> u32 {
    widget_dimensions().framerect.vertical().wrapping_add(
        get_number_rows_legend(min_number_of_fixed_rows, num_columns)
            .wrapping_mul(get_height(FontSize::FS_SMALL).cast_unsigned()),
    )
}

/// Custom container class for displaying smallmap with a vertically resizing legend panel
/// (`NWidgetSmallmapDisplay`).
struct NWidgetSmallmapDisplay {
    /// Cached `SmallMapWindow::min_number_of_fixed_rows` from `setup_smallest_size`.
    min_number_of_fixed_rows: Cell<u32>,
    /// Cached `SmallMapWindow::column_width` from `setup_smallest_size`.
    column_width: Cell<u32>,
}

impl CustomWidgetClass for NWidgetSmallmapDisplay {
    fn setup_smallest_size(&self, nwid: WidgetRef, w: WindowRef) {
        let mut children = nwid.children();
        let display = children.next();
        let bar = children.next();
        native_assert!(display.is_some() && bar.is_some() && children.next().is_none());
        let display = display.expect("NWidgetSmallmapDisplay has two children");
        let bar = bar.expect("NWidgetSmallmapDisplay has two children");

        display.setup_smallest_size(w);
        bar.setup_smallest_size(w);

        let (min_cols, min_fixed_rows, col_width, min_legend_width) = w
            .with_state(|sm: &SmallMapWindow| {
                (
                    sm.min_number_of_columns.get(),
                    sm.min_number_of_fixed_rows.get(),
                    sm.column_width.get(),
                    sm.get_min_legend_width(),
                )
            })
            .expect("NWidgetSmallmapDisplay belongs to SmallMapWindow");
        self.min_number_of_fixed_rows.set(min_fixed_rows);
        self.column_width.set(col_width);

        nwid.set_smallest_x(
            display
                .smallest_x()
                .max(bar.smallest_x().wrapping_add(min_legend_width)),
        );
        nwid.set_smallest_y(
            display.smallest_y().wrapping_add(
                bar.smallest_y()
                    .max(get_legend_height(min_fixed_rows, min_cols)),
            ),
        );
        nwid.set_fill_x(display.fill_x().max(bar.fill_x()));
        nwid.set_fill_y(if display.fill_y() == 0 && bar.fill_y() == 0 {
            0
        } else {
            display.fill_y().min(bar.fill_y())
        });
        nwid.set_resize_x(display.resize_x().max(bar.resize_x()));
        nwid.set_resize_y(display.resize_y().min(bar.resize_y()));
        nwid.apply_aspect_ratio();
    }

    fn assign_size_position(&self, nwid: WidgetRef, place: GivenPlace) {
        nwid.set_pos_x(place.x);
        nwid.set_pos_y(place.y);
        nwid.set_current_x(place.given_width);
        nwid.set_current_y(place.given_height);

        let mut children = nwid.children();
        let display = children.next();
        let bar = children.next();
        native_assert!(display.is_some() && bar.is_some() && children.next().is_none());
        let display = display.expect("NWidgetSmallmapDisplay has two children");
        let bar = bar.expect("NWidgetSmallmapDisplay has two children");

        if place.sizing == SizingType::ST_SMALLEST {
            nwid.set_smallest_x(place.given_width);
            nwid.set_smallest_y(place.given_height);
            // Make display and bar exactly equal to their minimal size.
            display.assign_size_position(
                SizingType::ST_SMALLEST,
                place.x,
                place.y,
                display.smallest_x(),
                display.smallest_y(),
                place.rtl,
            );
            bar.assign_size_position(
                SizingType::ST_SMALLEST,
                place.x,
                place.y.wrapping_add_unsigned(display.smallest_y()),
                bar.smallest_x(),
                bar.smallest_y(),
                place.rtl,
            );
        }

        let num_columns =
            place.given_width.wrapping_sub(bar.smallest_x()) / self.column_width.get();
        let bar_height = bar.smallest_y().max(get_legend_height(
            self.min_number_of_fixed_rows.get(),
            num_columns,
        ));
        let display_height = place.given_height.wrapping_sub(bar_height);
        display.assign_size_position(
            SizingType::ST_RESIZE,
            place.x,
            place.y,
            place.given_width,
            display_height,
            place.rtl,
        );
        bar.assign_size_position(
            SizingType::ST_RESIZE,
            place.x,
            place.y.wrapping_add_unsigned(display_height),
            place.given_width,
            bar_height,
            place.rtl,
        );
    }
}

/// Widget parts of the smallmap display (`_nested_smallmap_display`).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_SMALLMAP_DISPLAY: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_SM_MAP_BORDER),
        nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_BROWN, WID_SM_MAP), set_minimal_size(346, 140), set_resize(1, 1), set_padding(2, 2, 2, 2), end_container(),
    end_container(),
];

/// Widget parts of the smallmap legend bar + image buttons (`_nested_smallmap_bar`).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_SMALLMAP_BAR: &[NWidgetPart] = &[
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_SM_LEGEND), set_resize(1, 1),
            ncontainer(WidgetType::NWID_VERTICAL),
                // Top button row.
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_BROWN, WID_SM_ZOOM_IN),
                            set_sprite_tip(SPR_IMG_ZOOMIN, STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_IN), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_BROWN, WID_SM_CENTERMAP),
                            set_sprite_tip(SPR_IMG_SMALLMAP, STR_SMALLMAP_CENTER_TOOLTIP), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_BROWN, WID_SM_BLANK),
                            set_sprite_tip(SPR_EMPTY, STR_NULL), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_BROWN, WID_SM_CONTOUR),
                            set_sprite_tip(SPR_IMG_SHOW_COUNTOURS, STR_SMALLMAP_TOOLTIP_SHOW_LAND_CONTOURS_ON_MAP), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_BROWN, WID_SM_VEHICLES),
                            set_sprite_tip(SPR_IMG_SHOW_VEHICLES, STR_SMALLMAP_TOOLTIP_SHOW_VEHICLES_ON_MAP), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_BROWN, WID_SM_INDUSTRIES),
                            set_sprite_tip(SPR_IMG_INDUSTRY, STR_SMALLMAP_TOOLTIP_SHOW_INDUSTRIES_ON_MAP), set_fill(1, 1),
                end_container(),
                // Bottom button row.
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_BROWN, WID_SM_ZOOM_OUT),
                            set_sprite_tip(SPR_IMG_ZOOMOUT, STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_OUT), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_BROWN, WID_SM_TOGGLETOWNNAME),
                            set_sprite_tip(SPR_IMG_TOWN, STR_SMALLMAP_TOOLTIP_TOGGLE_TOWN_NAMES_ON_OFF), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_BROWN, WID_SM_LINKSTATS),
                            set_sprite_tip(SPR_IMG_CARGOFLOW, STR_SMALLMAP_TOOLTIP_SHOW_LINK_STATS_ON_MAP), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_BROWN, WID_SM_ROUTES),
                            set_sprite_tip(SPR_IMG_SHOW_ROUTES, STR_SMALLMAP_TOOLTIP_SHOW_TRANSPORT_ROUTES_ON), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_BROWN, WID_SM_VEGETATION),
                            set_sprite_tip(SPR_IMG_PLANTTREES, STR_SMALLMAP_TOOLTIP_SHOW_VEGETATION_ON_MAP), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_BROWN, WID_SM_OWNERS),
                            set_sprite_tip(SPR_IMG_COMPANY_GENERAL, STR_SMALLMAP_TOOLTIP_SHOW_LAND_OWNERS_ON_MAP), set_fill(1, 1),
                end_container(),
                ncontainer(WidgetType::NWID_SPACER), set_resize(0, 1),
            end_container(),
        end_container(),
    end_container(),
];

/// `SmallMapDisplay`: build the custom container holding the smallmap display and legend bar.
fn small_map_display() -> WidgetRef {
    let map_display = make_custom_widget(
        NWidgetClass::Container,
        WidgetType::NWID_VERTICAL,
        NWidgetSmallmapDisplay {
            min_number_of_fixed_rows: Cell::new(0),
            column_width: Cell::new(0),
        },
    );
    let map_display = make_nwidgets(NESTED_SMALLMAP_DISPLAY, Some(map_display));
    make_nwidgets(NESTED_SMALLMAP_BAR, Some(map_display))
}

/// `_nested_smallmap_widgets`.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_SMALLMAP_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_SM_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_function(|| Some(small_map_display())), // Smallmap display and legend bar + image buttons.
    // Bottom button row and resize box.
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_SM_SELECT_BUTTONS),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_SM_ENABLE_ALL), set_string_tip(STR_SMALLMAP_ENABLE_ALL, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_SM_DISABLE_ALL), set_string_tip(STR_SMALLMAP_DISABLE_ALL, STR_NULL),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_SM_SHOW_HEIGHT), set_string_tip(STR_SMALLMAP_SHOW_HEIGHT, STR_SMALLMAP_TOOLTIP_SHOW_HEIGHT),

                // 'show industry names' button and container. Only shown for the industry map type.
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_SM_SHOW_IND_NAMES_SEL),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_SM_SHOW_IND_NAMES), set_string_tip(STR_SMALLMAP_SHOW_INDUSTRY_NAMES, STR_SMALLMAP_TOOLTIP_SHOW_INDUSTRY_NAMES),
                end_container(),

                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN), set_fill(1, 0), set_resize(1, 0),
                end_container(),
            end_container(),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN), set_fill(1, 0), set_resize(1, 0),
            end_container(),
        end_container(),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
    end_container(),
];

/// `_smallmap_desc`.
pub(crate) static SMALLMAP_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "smallmap",
    (484, 314),
    WindowClass::WC_SMALLMAP,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SMALLMAP_WIDGETS,
);

/// Class managing the smallmap window (`SmallMapWindow`).
struct SmallMapWindow {
    /// Minimal number of columns in legends.
    min_number_of_columns: Cell<u32>,
    /// Minimal number of rows in the legends for the fixed layouts only (all except `SMT_INDUSTRY`).
    min_number_of_fixed_rows: Cell<u32>,
    /// Width of a column in the `WID_SM_LEGEND` widget.
    column_width: Cell<u32>,
    /// Width of legend 'blob'.
    legend_width: Cell<u32>,
    /// Horizontal world coordinate of the base tile left of the top-left corner of the display.
    scroll_x: Cell<i32>,
    /// Vertical world coordinate of the base tile left of the top-left corner of the display.
    scroll_y: Cell<i32>,
    /// Number of pixels (`0..3`) between the right end of the base tile and the top-left pixel.
    subscroll: Cell<i32>,
    /// Zoom level. Bigger number means more zoom-out (further away).
    zoom: Cell<i32>,
    /// Link graph overlay drawn over `WID_SM_MAP` in `SMT_LINKSTATS` mode.
    overlay: SharedLinkGraphOverlay,
    /// Blink the industries (if selected) on a regular interval.
    _blink_interval: IntervalTimer<Self>,
    /// Update the whole map on a regular interval.
    _refresh_interval: IntervalTimer<Self>,
}

impl SmallMapWindow {
    /// Snapshot of current scroll/zoom fields.
    fn view(&self) -> SmallMapView {
        SmallMapView {
            scroll_x: self.scroll_x.get(),
            scroll_y: self.scroll_y.get(),
            subscroll: self.subscroll.get(),
            zoom: self.zoom.get(),
        }
    }

    /// Notify the industry chain window to stop sending newly selected industries
    /// (`BreakIndustryChainLink`).
    fn break_industry_chain_link() {
        invalidate_window_classes_data(
            WindowClass::WC_INDUSTRY_CARGOES,
            i32::from(IndustryType::NUM_INDUSTRYTYPES.base()),
            false,
        );
    }

    /// Draws vertical part of map indicator (`DrawVertMapIndicator`).
    fn draw_vert_map_indicator(x: i32, y: i32, y2: i32) {
        gfx_fill_rect(
            Rect {
                left: x,
                top: y,
                right: x,
                bottom: y.wrapping_add(3),
            },
            Fill::Opaque(PC_VERY_LIGHT_YELLOW),
        );
        gfx_fill_rect(
            Rect {
                left: x,
                top: y2.wrapping_sub(3),
                right: x,
                bottom: y2,
            },
            Fill::Opaque(PC_VERY_LIGHT_YELLOW),
        );
    }

    /// Draws horizontal part of map indicator (`DrawHorizMapIndicator`).
    fn draw_horiz_map_indicator(x: i32, x2: i32, y: i32) {
        gfx_fill_rect(
            Rect {
                left: x,
                top: y,
                right: x.wrapping_add(3),
                bottom: y,
            },
            Fill::Opaque(PC_VERY_LIGHT_YELLOW),
        );
        gfx_fill_rect(
            Rect {
                left: x2.wrapping_sub(3),
                top: y,
                right: x2,
                bottom: y,
            },
            Fill::Opaque(PC_VERY_LIGHT_YELLOW),
        );
    }

    /// Compute minimal required width of the legends (`GetMinLegendWidth`).
    fn get_min_legend_width(&self) -> u32 {
        u32::from(widget_dimensions().framerect.left).wrapping_add(
            self.min_number_of_columns
                .get()
                .wrapping_mul(self.column_width.get()),
        )
    }

    /// Return number of columns that can be displayed in `width` pixels (`GetNumberColumnsLegend`).
    fn get_number_columns_legend(&self, width: u32) -> u32 {
        width / self.column_width.get()
    }

    /// Get a bitmask for company links to be displayed (`GetOverlayCompanyMask`).
    fn get_overlay_company_mask() -> CompanyMask {
        let local = local_company(shared());
        if is_valid_company(local) {
            let mut mask = CompanyMask::EMPTY;
            mask.set(local);
            mask
        } else {
            CompanyMask::from_base(CompanyMask::MASK)
        }
    }

    /// Select and toggle a legend item (`SelectLegendItem`).
    fn select_legend_item(click_pos: usize, end_legend_item: usize, begin_legend_item: usize) {
        let map_type = smallmap_map_type();
        select_legend_item(
            map_type,
            click_pos,
            end_legend_item,
            begin_legend_item,
            ctrl_pressed(),
        );
        if map_type == SmallMapType::SMT_INDUSTRY {
            Self::break_industry_chain_link();
        }
    }

    /// Select a new map type (`SwitchMapType`).
    fn switch_map_type(&self, w: WindowRef, map_type: SmallMapType) {
        w.raise_widget(WID_SM_CONTOUR + i32::from(smallmap_map_type().to_underlying()));
        set_smallmap_map_type(map_type);
        w.lower_widget(WID_SM_CONTOUR + i32::from(map_type.to_underlying()));

        Self::setup_widget_data(w);

        if map_type == SmallMapType::SMT_LINKSTATS {
            self.overlay.set_dirty();
        }
        if map_type != SmallMapType::SMT_INDUSTRY {
            Self::break_industry_chain_link();
        }
        w.re_init(0, 0, false);
    }

    /// Set new `scroll_x`, `scroll_y`, and `subscroll` values after limiting them such that the
    /// center of the smallmap always contains a part of the map (`SetNewScroll`).
    fn set_new_scroll(&self, w: WindowRef, mut sx: i32, mut sy: i32, mut sub: i32) {
        let wi = w.widget(WID_SM_MAP).expect("WID_SM_MAP exists");
        let mut hv = inverse_remap_coords(
            wi.current_x()
                .cast_signed()
                .wrapping_mul(ZOOM_BASE)
                .wrapping_mul(TILE_SIZE_I32)
                / 2,
            wi.current_y()
                .cast_signed()
                .wrapping_mul(ZOOM_BASE)
                .wrapping_mul(TILE_SIZE_I32)
                / 2,
        );
        let zoom = self.zoom.get();
        hv.x = hv.x.wrapping_mul(zoom);
        hv.y = hv.y.wrapping_mul(zoom);

        let world = World::new(shared());
        let max_x = world
            .dimensions
            .max_x()
            .wrapping_mul(TILE_SIZE)
            .cast_signed();
        let max_y = Map::max_y(world.size_y())
            .wrapping_mul(TILE_SIZE)
            .cast_signed();

        if sx < -hv.x {
            sx = -hv.x;
            sub = 0;
        }
        if sx > max_x.wrapping_sub(hv.x) {
            sx = max_x.wrapping_sub(hv.x);
            sub = 0;
        }
        if sy < -hv.y {
            sy = -hv.y;
            sub = 0;
        }
        if sy > max_y.wrapping_sub(hv.y) {
            sy = max_y.wrapping_sub(hv.y);
            sub = 0;
        }

        self.scroll_x.set(sx);
        self.scroll_y.set(sy);
        self.subscroll.set(sub);
        if smallmap_map_type() == SmallMapType::SMT_LINKSTATS {
            self.overlay.set_dirty();
        }
    }

    /// Adds map indicators to the smallmap (`DrawMapIndicators`).
    fn draw_map_indicators(&self) {
        // Find main viewport.
        let vp = get_main_window()
            .viewport()
            .expect("main window has a viewport");
        let vl = vp.virtual_left();
        let vt = vp.virtual_top();
        let vw = vp.virtual_width();
        let vh = vp.virtual_height();

        let upper_left_smallmap_coord = inverse_remap_coords2_unclamped(vl, vt);
        let lower_right_smallmap_coord = inverse_remap_coords2_unclamped(
            vl.wrapping_add(vw).wrapping_sub(1),
            vt.wrapping_add(vh).wrapping_sub(1),
        );

        let view = self.view();
        let mut upper_left = remap_tile(
            view,
            upper_left_smallmap_coord.x / TILE_SIZE_I32,
            upper_left_smallmap_coord.y / TILE_SIZE_I32,
        );
        upper_left.x = upper_left.x.wrapping_sub(view.subscroll);

        let mut lower_right = remap_tile(
            view,
            lower_right_smallmap_coord.x / TILE_SIZE_I32,
            lower_right_smallmap_coord.y / TILE_SIZE_I32,
        );
        lower_right.x = lower_right.x.wrapping_sub(view.subscroll);

        Self::draw_vert_map_indicator(upper_left.x, upper_left.y, lower_right.y);
        Self::draw_vert_map_indicator(lower_right.x, upper_left.y, lower_right.y);

        Self::draw_horiz_map_indicator(upper_left.x, lower_right.x, upper_left.y);
        Self::draw_horiz_map_indicator(upper_left.x, lower_right.x, lower_right.y);
    }

    /// Adds town names to the smallmap (`DrawTowns`).
    fn draw_towns(&self, dpi: &DrawPixelInfo, vertical_padding: i32) {
        let map = World::new(shared()).dimensions;
        let view = self.view();
        let char_height = get_height(FontSize::FS_SMALL);

        for t in TownRef::iterate_all() {
            let xy = t.xy();
            let width_small = i32::from(t.sign_width_small());
            // Remap the town coordinate
            let pt = remap_tile(
                view,
                map.tile_x(xy).cast_signed(),
                map.tile_y(xy).cast_signed(),
            );
            let x =
                pt.x.wrapping_sub(view.subscroll)
                    .wrapping_sub(width_small >> 1);
            let y = pt.y.wrapping_add(vertical_padding);

            // Check if the town sign is within bounds
            if x.wrapping_add(width_small) > dpi.left
                && x < dpi.left.wrapping_add(dpi.width)
                && y.wrapping_add(char_height) > dpi.top
                && y < dpi.top.wrapping_add(dpi.height)
            {
                // And draw it.
                let label = get_string(
                    STR_SMALLMAP_TOWN,
                    [StringParameterData::Integer(u64::from(t.index().base()))],
                );
                draw_string(
                    x,
                    x.wrapping_add(width_small),
                    y,
                    &label,
                    TextStyle::DEFAULT,
                );
            }
        }
    }

    /// Adds industry names to the smallmap (`DrawIndustryNames`).
    #[expect(
        clippy::cast_possible_truncation,
        reason = "original stores GetStringBoundingBox().width in uint16_t"
    )]
    fn draw_industry_names(&self, dpi: &DrawPixelInfo, vertical_padding: i32) {
        if smallmap_map_type() != SmallMapType::SMT_INDUSTRY {
            return;
        }

        let map = World::new(shared()).dimensions;
        let view = self.view();
        let char_height = get_height(FontSize::FS_SMALL);
        let highlight = smallmap_industry_highlight();
        let highlight_state = smallmap_industry_highlight_state();

        for i in iterate_industries() {
            let ind_type = i.r#type();
            let tbl = smallmap_industry_legend_for_type(ind_type);
            if !tbl.show_on_map {
                continue;
            }

            // Industry names blink together with their blobs in the smallmap.
            let is_blinking = ind_type == highlight && !highlight_state;
            if is_blinking {
                continue;
            }

            let mut width = smallmap_industry_name_width(ind_type);
            if width == 0 {
                width = get_string_id_bounding_box(tbl.legend, FontSize::FS_SMALL).width as u16;
                set_smallmap_industry_name_width(ind_type, width);
            }
            let legend_text_width = i32::from(width);

            // Remap the industry coordinate
            let tile = i.location_center_tile();
            let pt = remap_tile(
                view,
                map.tile_x(tile).cast_signed(),
                map.tile_y(tile).cast_signed(),
            );
            let x =
                pt.x.wrapping_sub(view.subscroll)
                    .wrapping_sub(legend_text_width / 2);
            let y = pt.y.wrapping_add(vertical_padding);

            // Check if the industry name is within bounds
            if x.wrapping_add(legend_text_width) > dpi.left
                && x < dpi.left.wrapping_add(dpi.width)
                && y.wrapping_add(char_height) > dpi.top
                && y < dpi.top.wrapping_add(dpi.height)
            {
                // And draw it.
                let label = get_string(tbl.legend, []);
                draw_string(
                    x,
                    x.wrapping_add(legend_text_width),
                    y,
                    &label,
                    TextStyle {
                        colour: TextColour::TC_WHITE,
                        align: StringAlignment::SA_LEFT,
                        underline: false,
                        fontsize: FontSize::FS_SMALL,
                    },
                );
            }
        }
    }

    /// Draws the small map (`DrawSmallMap`).
    fn draw_small_map(&self, w: WindowRef, dpi: DrawPixelInfo) {
        with_cur_dpi(dpi, || {
            // Clear it
            gfx_fill_rect(
                Rect {
                    left: dpi.left,
                    top: dpi.top,
                    right: dpi.left.wrapping_add(dpi.width).wrapping_sub(1),
                    bottom: dpi.top.wrapping_add(dpi.height).wrapping_sub(1),
                },
                Fill::Opaque(PC_BLACK),
            );

            // Which tile is displayed at (dpi->left, dpi->top)?
            // Draw tile columns across the smallmap DPI.
            let map_type = smallmap_map_type();
            let view = self.view();
            draw_small_map_tiles(&dpi, map_type, view);

            // Draw vehicles
            if map_type == SmallMapType::SMT_CONTOUR || map_type == SmallMapType::SMT_VEHICLES {
                draw_small_map_vehicles(&dpi, map_type, view);
            }

            // Draw link stat overlay
            if map_type == SmallMapType::SMT_LINKSTATS {
                self.overlay.draw_into(w, &dpi);
            }

            let map_labels_vertical_padding = scale_gui_trad(2);

            // Draw town names
            if smallmap_show_towns() {
                self.draw_towns(&dpi, map_labels_vertical_padding);
            }

            // Draw industry names
            if smallmap_show_ind_names() {
                self.draw_industry_names(&dpi, map_labels_vertical_padding);
            }

            // Draw map indicators
            self.draw_map_indicators();
        });
    }

    /// Initialize or change the zoom level (`SetZoomLevel`).
    fn set_zoom_level(&self, w: WindowRef, change: ZoomLevelChange, zoom_pt: Option<Point>) {
        // Available zoom levels. Bigger number means more zoom-out (further away).
        const ZOOMLEVELS: [i32; 5] = [1, 2, 4, 6, 8];
        const MIN_ZOOM_INDEX: i32 = 0;
        const MAX_ZOOM_INDEX: i32 = 4;
        const _: () = assert!(MAX_ZOOM_INDEX as usize == ZOOMLEVELS.len() - 1);

        let (cur_index, new_index, tile) = match change {
            ZoomLevelChange::ZLC_INITIALIZE => {
                (-1_i32, MIN_ZOOM_INDEX, Point { x: 0, y: 0 }) // Definitely different from new_index.
            }
            ZoomLevelChange::ZLC_ZOOM_IN | ZoomLevelChange::ZLC_ZOOM_OUT => {
                let zoom = self.zoom.get();
                let mut cur_index = MIN_ZOOM_INDEX;
                while cur_index <= MAX_ZOOM_INDEX {
                    if zoom == ZOOMLEVELS[cur_index.cast_unsigned() as usize] {
                        break;
                    }
                    cur_index += 1;
                }
                native_assert!(cur_index <= MAX_ZOOM_INDEX);

                let pt = zoom_pt.expect("zoom_pt required when zooming in or out");
                let (tile, _) = pixel_to_tile(self.view(), pt.x, pt.y, true);
                let delta = if change == ZoomLevelChange::ZLC_ZOOM_IN {
                    -1
                } else {
                    1
                };
                let new_index = clamp(cur_index + delta, MIN_ZOOM_INDEX, MAX_ZOOM_INDEX);
                (cur_index, new_index, tile)
            }
            _ => not_reached(),
        };

        if new_index != cur_index {
            let new_zoom = ZOOMLEVELS[new_index.cast_unsigned() as usize];
            self.zoom.set(new_zoom);
            if cur_index >= 0 {
                let pt = zoom_pt.expect("zoom_pt required when zooming in or out");
                let (new_tile, sub) = pixel_to_tile(self.view(), pt.x, pt.y, true);
                self.set_new_scroll(
                    w,
                    self.scroll_x
                        .get()
                        .wrapping_add(tile.x.wrapping_sub(new_tile.x).wrapping_mul(TILE_SIZE_I32)),
                    self.scroll_y
                        .get()
                        .wrapping_add(tile.y.wrapping_sub(new_tile.y).wrapping_mul(TILE_SIZE_I32)),
                    sub,
                );
            } else if smallmap_map_type() == SmallMapType::SMT_LINKSTATS {
                self.overlay.set_dirty();
            }
            w.set_widget_disabled_state(WID_SM_ZOOM_IN, new_zoom == ZOOMLEVELS[0]);
            w.set_widget_disabled_state(
                WID_SM_ZOOM_OUT,
                new_zoom == ZOOMLEVELS[ZOOMLEVELS.len() - 1],
            );
            w.set_dirty();
        }
    }

    /// Set the link graph overlay cargo mask from the legend (`SetOverlayCargoMask`).
    fn set_overlay_cargo_mask(&self, w: WindowRef) {
        self.overlay
            .set_cargo_mask(w, overlay_cargo_mask_from_legend());
    }

    /// Set up widgets depending on the information being shown on the smallmap (`SetupWidgetData`).
    fn setup_widget_data(w: WindowRef) {
        let (
            legend_tooltip,
            enable_all_tooltip,
            disable_all_tooltip,
            industry_names_select_plane,
            select_buttons_plane,
        ) = match smallmap_map_type() {
            SmallMapType::SMT_INDUSTRY => (
                STR_SMALLMAP_TOOLTIP_INDUSTRY_SELECTION,
                STR_SMALLMAP_TOOLTIP_ENABLE_ALL_INDUSTRIES,
                STR_SMALLMAP_TOOLTIP_DISABLE_ALL_INDUSTRIES,
                0,
                0,
            ),
            SmallMapType::SMT_OWNER => (
                STR_SMALLMAP_TOOLTIP_COMPANY_SELECTION,
                STR_SMALLMAP_TOOLTIP_ENABLE_ALL_COMPANIES,
                STR_SMALLMAP_TOOLTIP_DISABLE_ALL_COMPANIES,
                SZSP_NONE,
                0,
            ),
            SmallMapType::SMT_LINKSTATS => (
                STR_SMALLMAP_TOOLTIP_CARGO_SELECTION,
                STR_SMALLMAP_TOOLTIP_ENABLE_ALL_CARGOS,
                STR_SMALLMAP_TOOLTIP_DISABLE_ALL_CARGOS,
                SZSP_NONE,
                0,
            ),
            _ => (STR_NULL, STR_NULL, STR_NULL, SZSP_NONE, 1),
        };

        w.widget(WID_SM_LEGEND)
            .expect("WID_SM_LEGEND exists")
            .set_tool_tip(legend_tooltip);
        let enable_all = w
            .widget(WID_SM_ENABLE_ALL)
            .expect("WID_SM_ENABLE_ALL exists");
        enable_all.set_string(STR_SMALLMAP_ENABLE_ALL);
        enable_all.set_tool_tip(enable_all_tooltip);
        let disable_all = w
            .widget(WID_SM_DISABLE_ALL)
            .expect("WID_SM_DISABLE_ALL exists");
        disable_all.set_string(STR_SMALLMAP_DISABLE_ALL);
        disable_all.set_tool_tip(disable_all_tooltip);
        let _ = w.set_displayed_plane(WID_SM_SHOW_IND_NAMES_SEL, industry_names_select_plane);
        let _ = w.set_displayed_plane(WID_SM_SELECT_BUTTONS, select_buttons_plane);
    }

    /// Determines the mouse position on the legend (`GetPositionOnLegend`).
    fn get_position_on_legend(&self, w: WindowRef, pt: Point) -> i32 {
        let wi = w.widget(WID_SM_LEGEND).expect("WID_SM_LEGEND exists");
        let columns = self.get_number_columns_legend(wi.current_x());
        let number_of_rows = get_number_rows_legend(self.min_number_of_fixed_rows.get(), columns);
        let framerect = widget_dimensions().framerect;
        let geom = LegendGeometry {
            pos: Point {
                x: wi.pos_x(),
                y: wi.pos_y(),
            },
            current_x: wi.current_x(),
            framerect_left: i32::from(framerect.left),
            framerect_top: i32::from(framerect.top),
            row_height: get_height(FontSize::FS_SMALL),
            column_width: self.column_width.get(),
            number_of_rows,
            rtl: current_text_dir() == TextDirection::TD_RTL,
        };
        get_position_on_legend(pt, &geom)
    }

    /// Update all the links on the map (`UpdateLinks`).
    fn update_links(&self, w: WindowRef) {
        if smallmap_map_type() == SmallMapType::SMT_LINKSTATS {
            let company_mask = Self::get_overlay_company_mask();
            if self.overlay.company_mask() == company_mask {
                self.overlay.set_dirty();
            } else {
                self.overlay.set_company_mask(w, company_mask);
            }
        }
    }

    /// Blink the industries (if hover over an industry) (`Blink`).
    fn blink(&self, w: WindowRef) {
        if smallmap_industry_highlight() == IndustryType::IT_INVALID {
            return;
        }

        toggle_smallmap_industry_highlight_state();

        self.update_links(w);
        w.set_dirty();
    }

    /// Force a full refresh of the map (`ForceRefresh`).
    fn force_refresh(&self, w: WindowRef) {
        if smallmap_industry_highlight() != IndustryType::IT_INVALID {
            return;
        }

        self.update_links(w);
        w.set_dirty();
    }

    /// Center the small map on the current center of the viewport (`SmallMapCenterOnCurrentPos`).
    fn small_map_center_on_current_pos(&self, w: WindowRef) {
        let vp = get_main_window()
            .viewport()
            .expect("main window has a viewport");
        let viewport_center = inverse_remap_coords2_unclamped(
            vp.virtual_left().wrapping_add(vp.virtual_width() / 2),
            vp.virtual_top().wrapping_add(vp.virtual_height() / 2),
        );

        let wid = w.widget(WID_SM_MAP).expect("WID_SM_MAP exists");
        let (sxy, sub) = compute_scroll(
            self.zoom.get(),
            viewport_center.x / TILE_SIZE_I32,
            viewport_center.y / TILE_SIZE_I32,
            0_i32.max(wid.current_x().cast_signed() / 2 - 2),
            wid.current_y().cast_signed() / 2,
        );
        self.set_new_scroll(w, sxy.x, sxy.y, sub);
        w.set_dirty();
    }

    /// Draw one entry of `WID_SM_LEGEND`.
    fn draw_legend_entry(
        map_type: SmallMapType,
        tbl: &openttd_kernels::gui_api::LegendAndColour,
        highlight: IndustryType,
        highlight_state: bool,
        text: Rect,
        icon: Rect,
    ) {
        let mut legend_colour = tbl.colour;
        let toggleable_label = match map_type {
            SmallMapType::SMT_INDUSTRY => {
                // Industry name must be formatted, since it's not in tiny font in the specs.
                // So, draw with a parameter and use the STR_SMALLMAP_INDUSTRY string, which is tiny font.
                if tbl.show_on_map && tbl.r#type == highlight {
                    legend_colour = if highlight_state { PC_WHITE } else { PC_BLACK };
                }
                Some(get_string(
                    STR_SMALLMAP_INDUSTRY,
                    [
                        StringParameterData::Integer(u64::from(tbl.legend.base())),
                        StringParameterData::Integer(u64::from(get_industry_type_count(
                            tbl.r#type,
                        ))),
                    ],
                ))
            }
            SmallMapType::SMT_LINKSTATS => Some(get_string(
                STR_SMALLMAP_LINKSTATS,
                [StringParameterData::Integer(u64::from(tbl.legend.base()))],
            )),
            SmallMapType::SMT_OWNER if tbl.company != CompanyID::Invalid => Some(get_string(
                STR_SMALLMAP_COMPANY,
                [StringParameterData::Integer(u64::from(tbl.company.base()))],
            )),
            _ => None,
        };

        if let Some(label) = toggleable_label {
            if tbl.show_on_map {
                draw_string_in(
                    text,
                    &label,
                    TextStyle {
                        colour: TextColour::TC_BLACK,
                        ..TextStyle::DEFAULT
                    },
                );
                gfx_fill_rect(icon, Fill::Opaque(PC_BLACK)); // Outer border of the legend colour
            } else {
                // Simply draw the string, not the black border of the legend colour.
                // This will enforce the idea of the disabled item.
                draw_string_in(
                    text,
                    &label,
                    TextStyle {
                        colour: TextColour::TC_GREY,
                        ..TextStyle::DEFAULT
                    },
                );
            }
        } else {
            // Anything that is not an industry or a company is using normal process
            gfx_fill_rect(icon, Fill::Opaque(PC_BLACK));
            let label = if map_type == SmallMapType::SMT_CONTOUR {
                get_string(
                    tbl.legend,
                    [StringParameterData::Integer(
                        i64::from(i32::from(tbl.height) * TILE_HEIGHT_STEP).cast_unsigned(),
                    )],
                )
            } else {
                get_string(tbl.legend, [])
            };
            draw_string_in(text, &label, TextStyle::DEFAULT);
        }
        gfx_fill_rect(
            icon.shrink(widget_dimensions().bevel),
            Fill::Opaque(legend_colour),
        ); // Legend colour
    }

    /// Draw `WID_SM_LEGEND` (`DrawWidget` legend branch).
    fn draw_legend(&self, r: Rect) {
        let map_type = smallmap_map_type();
        let columns = self.get_number_columns_legend(r.width().cast_unsigned());
        let number_of_rows = get_number_rows_legend(self.min_number_of_fixed_rows.get(), columns);
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let mut row = 0_u32; // Row counter for industry legend.
        let row_height = get_height(FontSize::FS_SMALL).cast_unsigned();
        let padding = scale_gui_trad(1);
        let dims = widget_dimensions();
        let column_width = self.column_width.get();
        let legend_width = self.legend_width.get();

        let origin = r
            .with_width(column_width.cast_signed(), rtl)
            .shrink(dims.framerect)
            .with_height(row_height.cast_signed(), false);
        let mut text = origin.indent(
            legend_width.cast_signed().wrapping_add(dims.hsep_normal),
            rtl,
        );
        let icon_base = origin.with_width(legend_width.cast_signed(), rtl);
        let mut icon = Rect {
            top: icon_base.top.wrapping_add(padding),
            ..icon_base
        };

        let highlight = smallmap_industry_highlight();
        let highlight_state = smallmap_industry_highlight_state();

        let mut idx = 0_usize;
        loop {
            let tbl = smallmap_legend_entry(map_type, idx);
            if tbl.end {
                break;
            }
            idx += 1;

            let need_break = if tbl.col_break {
                true
            } else if matches!(
                map_type,
                SmallMapType::SMT_INDUSTRY | SmallMapType::SMT_OWNER | SmallMapType::SMT_LINKSTATS
            ) {
                let old_row = row;
                row = row.wrapping_add(1);
                old_row >= number_of_rows
            } else {
                false
            };
            if need_break {
                // Column break needed, continue at top, COLUMN_WIDTH pixels
                // (one "row") to the right.
                let dx = if rtl {
                    -column_width.cast_signed()
                } else {
                    column_width.cast_signed()
                };
                let dy = origin.top.wrapping_sub(text.top);
                text = text.translate(dx, dy);
                icon = icon.translate(dx, dy);
                row = 1;
            }

            Self::draw_legend_entry(map_type, &tbl, highlight, highlight_state, text, icon);

            text = text.translate(0, row_height.cast_signed());
            icon = icon.translate(0, row_height.cast_signed());
        }
    }

    /// Handle a click on `WID_SM_LEGEND`.
    fn on_click_legend(&self, w: WindowRef, pt: Point) {
        let map_type = smallmap_map_type();
        if !matches!(
            map_type,
            SmallMapType::SMT_INDUSTRY | SmallMapType::SMT_LINKSTATS | SmallMapType::SMT_OWNER
        ) {
            return;
        }
        let click_pos = self.get_position_on_legend(w, pt);
        if click_pos < 0 {
            return;
        }
        let click_idx = click_pos.cast_unsigned() as usize;

        // If industry type small map
        if map_type == SmallMapType::SMT_INDUSTRY {
            // If click on industries label, find right industry type and enable/disable it.
            let count = smallmap_industry_count();
            if click_pos < count {
                Self::select_legend_item(click_idx, count.cast_unsigned() as usize, 0);
            }
        } else if map_type == SmallMapType::SMT_LINKSTATS {
            let count = smallmap_cargo_count();
            if click_pos < count {
                Self::select_legend_item(click_idx, count.cast_unsigned() as usize, 0);
                self.set_overlay_cargo_mask(w);
            }
        } else if map_type == SmallMapType::SMT_OWNER {
            let count = smallmap_company_count();
            if click_pos < count {
                Self::select_legend_item(
                    click_idx,
                    count.cast_unsigned() as usize,
                    NUM_NO_COMPANY_ENTRIES,
                );
            }
        }
        w.set_dirty();
    }

    /// Remap a Rust-computed station tile centre to screen coordinates in the smallmap window
    /// (`GetStationMiddle`).
    fn get_station_middle(&self, x: i32, y: i32) -> Point {
        let mut ret = remap_tile(self.view(), x, y);

        // Same magic 3 as in DrawVehicles; that's where I got it from.
        // No idea what it is, but without it the result looks bad.
        ret.x = ret.x.wrapping_sub(3_i32.wrapping_add(self.subscroll.get()));
        ret
    }
}

impl WindowHandler for SmallMapWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        Self::break_industry_chain_link();
        w.base_close();
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_SM_CAPTION => {
                let subtitle = StringID::from_base(
                    STR_SMALLMAP_TYPE_CONTOURS
                        .base()
                        .wrapping_add(u32::from(smallmap_map_type().to_underlying())),
                );
                get_string(
                    STR_SMALLMAP_CAPTION,
                    [StringParameterData::Integer(u64::from(subtitle.base()))],
                )
            }
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "SmallMapType::COUNT (7) and LINKSTAT_COLOURS_IN_LEGENDA.len() (7) fit in u8/u32"
    )]
    fn on_init(&self, _w: WindowRef) {
        'restart: loop {
            let mut min_width = 0_u32;
            self.min_number_of_columns
                .set(INDUSTRY_MIN_NUMBER_OF_COLUMNS);
            self.min_number_of_fixed_rows
                .set(LINKSTAT_COLOURS_IN_LEGENDA.len() as u32);

            for i in 0..SmallMapType::COUNT {
                let map_type = SmallMapType::from_underlying(i as u8);
                let mut height = 0_u32;
                let mut num_columns = 1_u32;
                let mut idx = 0_usize;
                loop {
                    let tbl = smallmap_legend_entry(map_type, idx);
                    if tbl.end {
                        break;
                    }
                    idx += 1;

                    let str_bytes = if map_type == SmallMapType::SMT_INDUSTRY {
                        get_string(
                            STR_SMALLMAP_INDUSTRY,
                            [
                                StringParameterData::Integer(u64::from(tbl.legend.base())),
                                StringParameterData::Integer(u64::from(IndustryID::End.base())),
                            ],
                        )
                    } else if map_type == SmallMapType::SMT_LINKSTATS {
                        get_string(
                            STR_SMALLMAP_LINKSTATS,
                            [StringParameterData::Integer(u64::from(tbl.legend.base()))],
                        )
                    } else if map_type == SmallMapType::SMT_OWNER {
                        if tbl.company == CompanyID::Invalid {
                            get_string(tbl.legend, [])
                        } else {
                            if !is_valid_company(tbl.company) {
                                // Rebuild the owner legend.
                                build_owner_legend();
                                continue 'restart;
                            }
                            // Non-fixed legend entries for the owner view.
                            get_string(
                                STR_SMALLMAP_COMPANY,
                                [StringParameterData::Integer(u64::from(tbl.company.base()))],
                            )
                        }
                    } else {
                        if tbl.col_break {
                            self.min_number_of_fixed_rows
                                .set(self.min_number_of_fixed_rows.get().max(height));
                            height = 0;
                            num_columns += 1;
                        }
                        height += 1;
                        if map_type == SmallMapType::SMT_CONTOUR {
                            get_string(
                                tbl.legend,
                                [StringParameterData::Integer(
                                    i64::from(i32::from(tbl.height) * TILE_HEIGHT_STEP)
                                        .cast_unsigned(),
                                )],
                            )
                        } else {
                            get_string(tbl.legend, [])
                        }
                    };
                    min_width = get_string_bounding_box(&str_bytes, FontSize::FS_NORMAL)
                        .width
                        .max(min_width);
                }
                self.min_number_of_fixed_rows
                    .set(self.min_number_of_fixed_rows.get().max(height));
                self.min_number_of_columns
                    .set(self.min_number_of_columns.get().max(num_columns));
            }

            // Width of the legend blob.
            let legend_width = (get_height(FontSize::FS_SMALL) * 9 / 6).cast_unsigned();
            self.legend_width.set(legend_width);

            // The width of a column is the minimum width of all texts + the size of the blob + some spacing
            let dims = widget_dimensions();
            self.column_width.set(
                min_width
                    .wrapping_add(dims.hsep_normal.cast_unsigned())
                    .wrapping_add(legend_width)
                    .wrapping_add(dims.framerect.horizontal()),
            );

            // Cached string widths of industry names in the smallmap. Calculation is deferred to DrawIndustryNames().
            clear_industry_name_string_widths();
            break;
        }
    }

    fn on_paint(&self, w: WindowRef) {
        if smallmap_map_type() == SmallMapType::SMT_OWNER {
            let mut idx = 0_usize;
            loop {
                let tbl = smallmap_legend_entry(SmallMapType::SMT_OWNER, idx);
                if tbl.end {
                    break;
                }
                idx += 1;
                if tbl.company != CompanyID::Invalid && !is_valid_company(tbl.company) {
                    // Rebuild the owner legend.
                    build_owner_legend();
                    w.invalidate_data(1, true);
                    break;
                }
            }
        }

        w.draw_widgets();
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_SM_MAP => {
                let ir = r.shrink(widget_dimensions().bevel);
                let Some(new_dpi) = fill_draw_pixel_info(ir) else {
                    return;
                };
                self.draw_small_map(w, new_dpi);
            }
            WID_SM_LEGEND => self.draw_legend(r),
            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        match widget {
            WID_SM_MAP => {
                // Map window
                if click_count > 0 {
                    w.set_mouse_capture_widget(widget);
                }

                let wid = w.widget(WID_SM_MAP).expect("WID_SM_MAP exists");
                let main = get_main_window();
                let (tile_pt, _) = pixel_to_tile(
                    self.view(),
                    pt.x.wrapping_sub(wid.pos_x()),
                    pt.y.wrapping_sub(wid.pos_y()),
                    true,
                );
                let _ = scroll_window_to(
                    self.scroll_x
                        .get()
                        .wrapping_add(tile_pt.x.wrapping_mul(TILE_SIZE_I32)),
                    self.scroll_y
                        .get()
                        .wrapping_add(tile_pt.y.wrapping_mul(TILE_SIZE_I32)),
                    -1,
                    main,
                    false,
                );

                w.set_dirty();
            }

            WID_SM_ZOOM_IN | WID_SM_ZOOM_OUT => {
                let wid = w.widget(WID_SM_MAP).expect("WID_SM_MAP exists");
                let zoom_pt = Point {
                    x: wid.current_x().cast_signed() / 2,
                    y: wid.current_y().cast_signed() / 2,
                };
                self.set_zoom_level(
                    w,
                    if widget == WID_SM_ZOOM_IN {
                        ZoomLevelChange::ZLC_ZOOM_IN
                    } else {
                        ZoomLevelChange::ZLC_ZOOM_OUT
                    },
                    Some(zoom_pt),
                );
                snd_click_beep();
            }

            WID_SM_CONTOUR // Show land contours
            | WID_SM_VEHICLES // Show vehicles
            | WID_SM_INDUSTRIES // Show industries
            | WID_SM_LINKSTATS // Show route map
            | WID_SM_ROUTES // Show transport routes
            | WID_SM_VEGETATION // Show vegetation
            | WID_SM_OWNERS // Show land owners
            => {
                let new_type = SmallMapType::from_underlying(
                    u8::try_from(widget - WID_SM_CONTOUR).expect("smallmap mode button"),
                );
                self.switch_map_type(w, new_type);
                snd_click_beep();
            }

            WID_SM_CENTERMAP => {
                // Center the smallmap again
                self.small_map_center_on_current_pos(w);
                w.handle_button_click(WID_SM_CENTERMAP);
            }

            WID_SM_TOGGLETOWNNAME => {
                // Toggle town names
                let show = !smallmap_show_towns();
                set_smallmap_show_towns(show);
                w.set_widget_lowered_state(WID_SM_TOGGLETOWNNAME, show);

                w.set_dirty();
                snd_click_beep();
            }

            WID_SM_SHOW_IND_NAMES => {
                // Toggle industry names
                let show = !smallmap_show_ind_names();
                set_smallmap_show_ind_names(show);
                w.set_widget_lowered_state(WID_SM_SHOW_IND_NAMES, show);

                w.set_dirty();
                snd_click_beep();
            }

            WID_SM_LEGEND => {
                // Legend
                self.on_click_legend(w, pt);
            }

            WID_SM_ENABLE_ALL | WID_SM_DISABLE_ALL => {
                let map_type = smallmap_map_type();
                if map_type == SmallMapType::SMT_INDUSTRY {
                    Self::break_industry_chain_link();
                }
                set_all_legend_items(map_type, widget == WID_SM_ENABLE_ALL);
                if map_type == SmallMapType::SMT_LINKSTATS {
                    self.set_overlay_cargo_mask(w);
                }
                w.set_dirty();
            }

            WID_SM_SHOW_HEIGHT => {
                // Enable/disable showing of heightmap.
                let show = !smallmap_show_heightmap();
                set_smallmap_show_heightmap(show);
                w.set_widget_lowered_state(WID_SM_SHOW_HEIGHT, show);
                w.set_dirty();
            }

            _ => {}
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        match data {
            1 => {
                // The owner legend has already been rebuilt.
                w.re_init(0, 0, false);
            }
            0 => {
                if smallmap_map_type() != SmallMapType::SMT_INDUSTRY {
                    self.switch_map_type(w, SmallMapType::SMT_INDUSTRY);
                }
                sync_displayed_industries();
            }
            2 => {
                rebuild_colour_index_if_necessary();
            }
            _ => not_reached(),
        }
        w.set_dirty();
    }

    fn on_right_click(&self, _w: WindowRef, _pt: Point, widget: WidgetID) -> bool {
        if widget != WID_SM_MAP || scrolling_viewport() {
            return false;
        }

        set_scrolling_viewport(true);
        true
    }

    fn on_mouse_wheel(&self, w: WindowRef, wheel: i32, widget: WidgetID) {
        if widget != WID_SM_MAP {
            return;
        }
        if ScrollWheelScrollingSetting::from_underlying(
            settings_client().gui.scrollwheel_scrolling.get(),
        ) != ScrollWheelScrollingSetting::SWS_OFF
        {
            let wid = w.widget(WID_SM_MAP).expect("WID_SM_MAP exists");
            let cursor_pos = cursor().pos.get();
            let pt = Point {
                x: cursor_pos
                    .x
                    .wrapping_sub(w.left())
                    .wrapping_sub(wid.pos_x()),
                y: cursor_pos.y.wrapping_sub(w.top()).wrapping_sub(wid.pos_y()),
            };
            self.set_zoom_level(
                w,
                if wheel < 0 {
                    ZoomLevelChange::ZLC_ZOOM_IN
                } else {
                    ZoomLevelChange::ZLC_ZOOM_OUT
                },
                Some(pt),
            );
        }
    }

    fn on_scroll(&self, w: WindowRef, delta: Point) {
        let scroll_mode =
            ViewportScrollMode::from_underlying(settings_client().gui.scroll_mode.get());
        if scroll_mode == ViewportScrollMode::VSM_VIEWPORT_RMB_FIXED
            || scroll_mode == ViewportScrollMode::VSM_MAP_RMB_FIXED
        {
            cursor().fix_at.set(true);
        }

        // While tile is at (delta.x, delta.y)?
        let (pt, sub) = pixel_to_tile(self.view(), delta.x, delta.y, true);
        self.set_new_scroll(
            w,
            self.scroll_x
                .get()
                .wrapping_add(pt.x.wrapping_mul(TILE_SIZE_I32)),
            self.scroll_y
                .get()
                .wrapping_add(pt.y.wrapping_mul(TILE_SIZE_I32)),
            sub,
        );

        w.set_dirty();
    }

    fn on_mouse_over(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        let mut new_highlight = IndustryType::IT_INVALID;
        if widget == WID_SM_LEGEND && smallmap_map_type() == SmallMapType::SMT_INDUSTRY {
            let industry_pos = self.get_position_on_legend(w, pt);
            if industry_pos >= 0 && industry_pos < smallmap_industry_count() {
                new_highlight = smallmap_legend_entry(
                    SmallMapType::SMT_INDUSTRY,
                    industry_pos.cast_unsigned() as usize,
                )
                .r#type;
            }
        }
        if new_highlight != smallmap_industry_highlight() {
            set_smallmap_industry_highlight(new_highlight);
            set_smallmap_industry_highlight_state(true);
            w.set_dirty();
        }
    }
}

/// `ShowSmallMap`: show the smallmap window.
pub(crate) fn show_small_map() {
    allocate_window_desc_front(
        &SMALLMAP_DESC,
        WindowNumber::from_base(0),
        |window_number| {
            new_window(
                &SMALLMAP_DESC,
                |w| {
                    set_smallmap_industry_highlight(IndustryType::IT_INVALID);
                    let overlay = SharedLinkGraphOverlay::new(
                        WID_SM_MAP,
                        CargoTypes::from_base(0),
                        SmallMapWindow::get_overlay_company_mask(),
                        1,
                    );
                    SmallMapWindow {
                        min_number_of_columns: Cell::new(0),
                        min_number_of_fixed_rows: Cell::new(0),
                        column_width: Cell::new(0),
                        legend_width: Cell::new(0),
                        scroll_x: Cell::new(0),
                        scroll_y: Cell::new(0),
                        subscroll: Cell::new(0),
                        zoom: Cell::new(0),
                        overlay,
                        _blink_interval: IntervalTimer::new(
                            w,
                            TIMER_BLINK_INTERVAL,
                            |this: &SmallMapWindow, w, _| this.blink(w),
                        ),
                        _refresh_interval: IntervalTimer::new(
                            w,
                            930,
                            |this: &SmallMapWindow, w, _| {
                                this.force_refresh(w);
                            },
                        ),
                    }
                },
                |this, w| {
                    w.create_nested_tree();
                    w.lower_widget(WID_SM_CONTOUR + i32::from(smallmap_map_type().to_underlying()));

                    rebuild_colour_index_if_necessary();

                    w.set_widget_lowered_state(WID_SM_SHOW_HEIGHT, smallmap_show_heightmap());

                    w.set_widget_lowered_state(WID_SM_TOGGLETOWNNAME, smallmap_show_towns());
                    w.set_widget_lowered_state(WID_SM_SHOW_IND_NAMES, smallmap_show_ind_names());

                    SmallMapWindow::setup_widget_data(w);
                    w.finish_init_nested(window_number);

                    this.set_zoom_level(w, ZoomLevelChange::ZLC_INITIALIZE, None);
                    this.small_map_center_on_current_pos(w);
                    this.set_overlay_cargo_mask(w);
                },
            )
        },
    );
}

/// `ShowSmallMap`, for C++ (`src/industry_gui.cpp` until `#1514` PR 2 and
/// `tools/simulation/widget-layout-console.cpp` until `#736` / `#1578`).
#[expect(unsafe_code, reason = "C ABI export for src/smallmap_gui.h")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_small_map() {
    show_small_map();
}

/// `CenterSmallMapOnCurrentPos`: center the small map on the current center of the viewport,
/// if it is open.
pub(crate) fn center_small_map_on_current_pos() {
    if let Some(w) = find_window_by_id(WindowClass::WC_SMALLMAP, WindowNumber::from_base(0)) {
        w.with_state(|sm: &SmallMapWindow| sm.small_map_center_on_current_pos(w));
    }
}

/// `GetSmallMapStationMiddle`: determine the middle of a station in the smallmap window from its
/// tile centre.
pub(crate) fn get_small_map_station_middle(w: WindowRef, x: i32, y: i32) -> Point {
    w.with_state(|sm: &SmallMapWindow| sm.get_station_middle(x, y))
        .expect("GetSmallMapStationMiddle called on SmallMapWindow")
}
