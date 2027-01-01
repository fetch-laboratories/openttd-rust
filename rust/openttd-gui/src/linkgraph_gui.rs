/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Link graph legend window (`src/linkgraph/linkgraph_gui.cpp`, `LinkGraphLegendWindow` and
//! `ShowLinkGraphLegend`).

use openttd_kernels::cargo_type::CargoTypes;
use openttd_kernels::company_type::{CompanyID, CompanyMask, MAX_COMPANIES};
use openttd_kernels::gfx_type::{Colours, Fill, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::get_main_window;
use openttd_kernels::gui_api::{
    CompanyButtonRows, CompanyRef, LINK_COLOURS, NWidContainerFlag, NWidContainerFlags,
    NWidgetPart, Point, Rect, RectPadding, RustWindowDesc, SPR_COMPANY_ICON,
    SharedLinkGraphOverlay, TextStyle, TooltipCloseCondition, WidgetDimensions, WidgetID,
    WidgetRef, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, allocate_window_desc_front, ceil, centre_bounds,
    draw_company_icon, draw_string, get_contrast_colour, get_encoded_string, get_height,
    get_sprite_size, get_string, get_string_id_bounding_box, gfx_fill_rect, gui_show_tooltips,
    gui_zoom, is_inside_mm, make_background, make_company_button_rows, make_horizontal,
    make_spacer, make_vertical, maxdim, new_window, settings_client, sorted_cargo_spec,
    sorted_cargo_specs_len, viewport_overlay, widget_dimensions,
};
use openttd_kernels::strings_type::StringParameterData;
use openttd_kernels::table::strings::{
    STR_LINKGRAPH_LEGEND_ALL, STR_LINKGRAPH_LEGEND_CAPTION, STR_LINKGRAPH_LEGEND_COMPANY_TOOLTIP,
    STR_LINKGRAPH_LEGEND_NONE, STR_LINKGRAPH_LEGEND_OVERLOADED, STR_LINKGRAPH_LEGEND_SATURATED,
    STR_LINKGRAPH_LEGEND_SELECT_COMPANIES, STR_LINKGRAPH_LEGEND_UNUSED, STR_NULL,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_function, nwidget_id,
    set_padding_rect, set_pip, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_LGL_CAPTION, WID_LGL_CARGO_FIRST, WID_LGL_CARGO_LAST, WID_LGL_CARGOES, WID_LGL_CARGOES_ALL,
    WID_LGL_CARGOES_NONE, WID_LGL_COMPANIES, WID_LGL_COMPANIES_ALL, WID_LGL_COMPANIES_NONE,
    WID_LGL_COMPANY_FIRST, WID_LGL_COMPANY_LAST, WID_LGL_SATURATION, WID_LGL_SATURATION_FIRST,
    WID_LGL_SATURATION_LAST,
};

const _: () = assert!(
    (WID_LGL_SATURATION_LAST - WID_LGL_SATURATION_FIRST) as usize == LINK_COLOURS[0].len() - 1
);

/// `MakeCompanyButtonRowsLinkGraphGUI`: make a number of rows with buttons for each company for
/// the linkgraph legend window.
fn make_company_button_rows_link_graph_gui() -> Option<WidgetRef> {
    make_company_button_rows(CompanyButtonRows {
        widget_first: WID_LGL_COMPANY_FIRST,
        widget_last: WID_LGL_COMPANY_LAST,
        button_colour: Colours::COLOUR_GREY,
        max_length: 3,
        button_tooltip: STR_NULL,
        resizable: true,
    })
}

/// `MakeSaturationLegendLinkGraphGUI`.
fn make_saturation_legend_link_graph_gui() -> WidgetRef {
    let panel = make_vertical(NWidContainerFlags::from_element(
        NWidContainerFlag::EqualSize,
    ));
    for widnum in WID_LGL_SATURATION_FIRST..=WID_LGL_SATURATION_LAST {
        let wid = make_background(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, widnum);
        wid.set_minimal_size(50, 0);
        wid.set_minimal_text_lines(1, 0, FontSize::FS_SMALL);
        wid.set_fill(1, 1);
        wid.set_resize_x(0);
        wid.set_resize_y(0);
        panel.add(wid);
    }
    panel
}

/// `MakeCargoesLegendLinkGraphGUI`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "original casts _sorted_cargo_specs.size() (<= NUM_CARGO) to uint"
)]
fn make_cargoes_legend_link_graph_gui() -> WidgetRef {
    const ENTRIES_PER_COL: u32 = 5;
    let num_cargo = sorted_cargo_specs_len() as u32;
    let panel = make_horizontal(NWidContainerFlags::from_element(
        NWidContainerFlag::EqualSize,
    ));
    let mut col: Option<WidgetRef> = None;

    for i in 0..num_cargo {
        if i % ENTRIES_PER_COL == 0 {
            if let Some(prev) = col.take() {
                panel.add(prev);
            }
            col = Some(make_vertical(NWidContainerFlags::from_element(
                NWidContainerFlag::EqualSize,
            )));
        }
        let wid = make_background(
            WidgetType::WWT_PANEL,
            Colours::COLOUR_GREY,
            WID_LGL_CARGO_FIRST + i.cast_signed(),
        );
        wid.set_minimal_size(25, 0);
        wid.set_minimal_text_lines(1, 0, FontSize::FS_SMALL);
        wid.set_fill(1, 1);
        wid.set_resize_x(0);
        wid.set_resize_y(0);
        col.expect("column created at start of each group").add(wid);
    }
    // Fill up last row
    for _ in num_cargo..ceil(num_cargo, ENTRIES_PER_COL) {
        let spc = make_spacer(25, 0);
        spc.set_minimal_text_lines(1, 0, FontSize::FS_SMALL);
        spc.set_fill(1, 1);
        spc.set_resize_x(0);
        spc.set_resize_y(0);
        col.expect("column exists when num_cargo > 0").add(spc);
    }
    // If there are no cargo specs defined, then col won't have been created so don't add it.
    if let Some(last) = col {
        panel.add(last);
    }
    panel
}

const FRAMERECT: RectPadding = WidgetDimensions::UNSCALED.framerect;

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_LINKGRAPH_LEGEND_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_LGL_CAPTION), set_string_tip(STR_LINKGRAPH_LEGEND_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
        ncontainer(WidgetType::NWID_HORIZONTAL), set_padding_rect(FRAMERECT), set_pip(0, FRAMERECT.left + FRAMERECT.right, 0),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_LGL_SATURATION),
                nwidget_function(|| Some(make_saturation_legend_link_graph_gui())),
            end_container(),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_LGL_COMPANIES),
                ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                    nwidget_function(make_company_button_rows_link_graph_gui),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_LGL_COMPANIES_ALL), set_string_tip(STR_LINKGRAPH_LEGEND_ALL, STR_NULL),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_LGL_COMPANIES_NONE), set_string_tip(STR_LINKGRAPH_LEGEND_NONE, STR_NULL),
                end_container(),
            end_container(),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_LGL_CARGOES),
                ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                    nwidget_function(|| Some(make_cargoes_legend_link_graph_gui())),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_LGL_CARGOES_ALL), set_string_tip(STR_LINKGRAPH_LEGEND_ALL, STR_NULL),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_LGL_CARGOES_NONE), set_string_tip(STR_LINKGRAPH_LEGEND_NONE, STR_NULL),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
];

/// `_linkgraph_legend_desc`.
pub(crate) static LINKGRAPH_LEGEND_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "toolbar_linkgraph",
    (0, 0),
    WindowClass::WC_LINKGRAPH_LEGEND,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_LINKGRAPH_LEGEND_WIDGETS,
);

/// `ShowLinkGraphLegend`: open a link graph legend window.
pub(crate) fn show_link_graph_legend() {
    allocate_window_desc_front(
        &LINKGRAPH_LEGEND_DESC,
        WindowNumber::from_base(0),
        |window_number| {
            let overlay = viewport_overlay(get_main_window())
                .expect("main window viewport has a link graph overlay");
            new_window(
                &LINKGRAPH_LEGEND_DESC,
                |_| LinkGraphLegendWindow {
                    overlay,
                    num_cargo: sorted_cargo_specs_len(),
                },
                |this, w| {
                    w.init_nested(window_number);
                    w.invalidate_data(0, true);
                    this.set_overlay(w);
                },
            )
        },
    );
}

/// `LinkGraphLegendWindow`: menu window to select cargoes and companies to show in a link graph
/// overlay.
struct LinkGraphLegendWindow {
    overlay: SharedLinkGraphOverlay,
    num_cargo: usize,
}

impl LinkGraphLegendWindow {
    /// `LinkGraphLegendWindow::SetOverlay`: import company/cargo settings from the overlay.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "original loop index c < num_cargo (<= NUM_CARGO)"
    )]
    fn set_overlay(&self, w: WindowRef) {
        let companies = self.overlay.company_mask();
        for c in 0..MAX_COMPANIES {
            let wid = WID_LGL_COMPANY_FIRST + i32::from(c);
            if !w.is_widget_disabled(wid) {
                w.set_widget_lowered_state(wid, companies.test(CompanyID::from_base(c)));
            }
        }
        let cargoes = self.overlay.cargo_mask();
        for c in 0..self.num_cargo {
            let cargo_index = sorted_cargo_spec(c).index().base();
            w.set_widget_lowered_state(
                WID_LGL_CARGO_FIRST + c as i32,
                (cargoes.base() & (1_u64 << cargo_index)) != 0,
            );
        }
    }

    /// `LinkGraphLegendWindow::UpdateOverlayCompanies`: update the overlay with the new company
    /// selection.
    fn update_overlay_companies(&self, w: WindowRef) {
        let mut mask = CompanyMask::EMPTY;
        for c in 0..MAX_COMPANIES {
            let wid = WID_LGL_COMPANY_FIRST + i32::from(c);
            if w.is_widget_disabled(wid) {
                continue;
            }
            if !w.is_widget_lowered(wid) {
                continue;
            }
            mask.set(CompanyID::from_base(c));
        }
        self.overlay.set_company_mask(get_main_window(), mask);
    }

    /// `LinkGraphLegendWindow::UpdateOverlayCargoes`: update the overlay with the new cargo
    /// selection.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "original loop index c < num_cargo (<= NUM_CARGO)"
    )]
    fn update_overlay_cargoes(&self, w: WindowRef) {
        let mut mask = 0_u64;
        for c in 0..self.num_cargo {
            if !w.is_widget_lowered(WID_LGL_CARGO_FIRST + c as i32) {
                continue;
            }
            mask |= 1_u64 << sorted_cargo_spec(c).index().base();
        }
        self.overlay
            .set_cargo_mask(get_main_window(), CargoTypes::from_base(mask));
    }
}

/// Saturation label for a saturation legend widget, or `STR_NULL`.
const fn saturation_label(widget: WidgetID) -> openttd_kernels::strings_type::StringID {
    if widget == WID_LGL_SATURATION_FIRST {
        STR_LINKGRAPH_LEGEND_UNUSED
    } else if widget == WID_LGL_SATURATION_LAST {
        STR_LINKGRAPH_LEGEND_OVERLOADED
    } else if widget == i32::midpoint(WID_LGL_SATURATION_LAST, WID_LGL_SATURATION_FIRST) {
        STR_LINKGRAPH_LEGEND_SATURATED
    } else {
        STR_NULL
    }
}

impl WindowHandler for LinkGraphLegendWindow {
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if is_inside_mm(
            widget.cast_unsigned() as usize,
            WID_LGL_SATURATION_FIRST.cast_unsigned() as usize,
            (WID_LGL_SATURATION_LAST + 1).cast_unsigned() as usize,
        ) {
            let str_id = saturation_label(widget);
            if str_id != STR_NULL {
                let mut dim = get_string_id_bounding_box(str_id, FontSize::FS_SMALL);
                dim.width = dim.width.wrapping_add(size.padding.width);
                dim.height = dim.height.wrapping_add(size.padding.height);
                size.size = maxdim(size.size, dim);
            }
        }
        if is_inside_mm(
            widget.cast_unsigned() as usize,
            WID_LGL_CARGO_FIRST.cast_unsigned() as usize,
            (WID_LGL_CARGO_LAST + 1).cast_unsigned() as usize,
        ) {
            let cargo = sorted_cargo_spec((widget - WID_LGL_CARGO_FIRST).cast_unsigned() as usize);
            let mut dim = get_string_id_bounding_box(cargo.abbrev(), FontSize::FS_SMALL);
            dim.width = dim.width.wrapping_add(size.padding.width);
            dim.height = dim.height.wrapping_add(size.padding.height);
            size.size = maxdim(size.size, dim);
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "original casts widget - WID_LGL_COMPANY_FIRST to CompanyID (u8)"
    )]
    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        let br = r.shrink(widget_dimensions().bevel);
        if is_inside_mm(
            widget.cast_unsigned() as usize,
            WID_LGL_COMPANY_FIRST.cast_unsigned() as usize,
            (WID_LGL_COMPANY_LAST + 1).cast_unsigned() as usize,
        ) {
            if w.is_widget_disabled(widget) {
                return;
            }
            let cid = CompanyID::from_base((widget - WID_LGL_COMPANY_FIRST) as u8);
            let (sprite_size, _) = get_sprite_size(SPR_COMPANY_ICON, gui_zoom());
            draw_company_icon(
                cid,
                centre_bounds(br.left, br.right, sprite_size.width.cast_signed()),
                centre_bounds(br.top, br.bottom, sprite_size.height.cast_signed()),
            );
        }
        if is_inside_mm(
            widget.cast_unsigned() as usize,
            WID_LGL_SATURATION_FIRST.cast_unsigned() as usize,
            (WID_LGL_SATURATION_LAST + 1).cast_unsigned() as usize,
        ) {
            let scheme = usize::from(settings_client().gui.linkgraph_colours.get());
            let colour =
                LINK_COLOURS[scheme][(widget - WID_LGL_SATURATION_FIRST).cast_unsigned() as usize];
            gfx_fill_rect(br, Fill::Opaque(colour));
            let str_id = saturation_label(widget);
            if str_id != STR_NULL {
                draw_string(
                    br.left,
                    br.right,
                    centre_bounds(br.top, br.bottom, get_height(FontSize::FS_SMALL)),
                    &get_string(str_id, []),
                    TextStyle {
                        colour: get_contrast_colour(colour, 128).with_flag(TextColour::TC_FORCED),
                        align: StringAlignment::SA_HOR_CENTER,
                        underline: false,
                        fontsize: FontSize::FS_SMALL,
                    },
                );
            }
        }
        if is_inside_mm(
            widget.cast_unsigned() as usize,
            WID_LGL_CARGO_FIRST.cast_unsigned() as usize,
            (WID_LGL_CARGO_LAST + 1).cast_unsigned() as usize,
        ) {
            let cargo = sorted_cargo_spec((widget - WID_LGL_CARGO_FIRST).cast_unsigned() as usize);
            let colour = cargo.legend_colour();
            gfx_fill_rect(br, Fill::Opaque(colour));
            draw_string(
                br.left,
                br.right,
                centre_bounds(br.top, br.bottom, get_height(FontSize::FS_SMALL)),
                &get_string(cargo.abbrev(), []),
                TextStyle {
                    colour: get_contrast_colour(colour, 73),
                    align: StringAlignment::SA_HOR_CENTER,
                    underline: false,
                    fontsize: FontSize::FS_SMALL,
                },
            );
        }
    }

    fn on_tooltip(
        &self,
        w: WindowRef,
        _pt: Point,
        widget: WidgetID,
        close_cond: TooltipCloseCondition,
    ) -> bool {
        if is_inside_mm(
            widget.cast_unsigned() as usize,
            WID_LGL_COMPANY_FIRST.cast_unsigned() as usize,
            (WID_LGL_COMPANY_LAST + 1).cast_unsigned() as usize,
        ) {
            if w.is_widget_disabled(widget) {
                gui_show_tooltips(
                    Some(w),
                    &get_encoded_string(STR_LINKGRAPH_LEGEND_SELECT_COMPANIES, &[]),
                    close_cond,
                );
            } else {
                gui_show_tooltips(
                    Some(w),
                    &get_encoded_string(
                        STR_LINKGRAPH_LEGEND_COMPANY_TOOLTIP,
                        &[
                            StringParameterData::Integer(u64::from(
                                STR_LINKGRAPH_LEGEND_SELECT_COMPANIES.base(),
                            )),
                            StringParameterData::Integer(u64::from(
                                (widget - WID_LGL_COMPANY_FIRST).cast_unsigned(),
                            )),
                        ],
                    ),
                    close_cond,
                );
            }
            return true;
        }
        if is_inside_mm(
            widget.cast_unsigned() as usize,
            WID_LGL_CARGO_FIRST.cast_unsigned() as usize,
            (WID_LGL_CARGO_LAST + 1).cast_unsigned() as usize,
        ) {
            let cargo = sorted_cargo_spec((widget - WID_LGL_CARGO_FIRST).cast_unsigned() as usize);
            gui_show_tooltips(Some(w), &get_encoded_string(cargo.name(), &[]), close_cond);
            return true;
        }
        false
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "original loop index c < num_cargo (<= NUM_CARGO)"
    )]
    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        // Check which button is clicked
        if is_inside_mm(
            widget.cast_unsigned() as usize,
            WID_LGL_COMPANY_FIRST.cast_unsigned() as usize,
            (WID_LGL_COMPANY_LAST + 1).cast_unsigned() as usize,
        ) {
            if !w.is_widget_disabled(widget) {
                w.toggle_widget_lowered_state(widget);
                self.update_overlay_companies(w);
            }
        } else if widget == WID_LGL_COMPANIES_ALL || widget == WID_LGL_COMPANIES_NONE {
            for c in 0..MAX_COMPANIES {
                let wid = WID_LGL_COMPANY_FIRST + i32::from(c);
                if w.is_widget_disabled(wid) {
                    continue;
                }
                w.set_widget_lowered_state(wid, widget == WID_LGL_COMPANIES_ALL);
            }
            self.update_overlay_companies(w);
            w.set_dirty();
        } else if is_inside_mm(
            widget.cast_unsigned() as usize,
            WID_LGL_CARGO_FIRST.cast_unsigned() as usize,
            (WID_LGL_CARGO_LAST + 1).cast_unsigned() as usize,
        ) {
            w.toggle_widget_lowered_state(widget);
            self.update_overlay_cargoes(w);
        } else if widget == WID_LGL_CARGOES_ALL || widget == WID_LGL_CARGOES_NONE {
            for c in 0..self.num_cargo {
                w.set_widget_lowered_state(
                    WID_LGL_CARGO_FIRST + c as i32,
                    widget == WID_LGL_CARGOES_ALL,
                );
            }
            self.update_overlay_cargoes(w);
        }
        w.set_dirty();
    }

    /// Invalidate the data of this window if the cargoes or companies have changed.
    /// `data` and `gui_scope` are ignored, matching the original.
    fn on_invalidate_data(&self, w: WindowRef, _data: i32, _gui_scope: bool) {
        if self.num_cargo != sorted_cargo_specs_len() {
            w.close(0);
            return;
        }

        // Disable the companies who are not active
        for i in 0..MAX_COMPANIES {
            w.set_widget_disabled_state(
                WID_LGL_COMPANY_FIRST + i32::from(i),
                !CompanyRef::is_valid_id(CompanyID::from_base(i)),
            );
        }
    }
}
