/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for subsidies (`subsidy_gui.cpp`).

use crate::viewport_gui::show_extra_viewport_window;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::CargoType;
use openttd_kernels::gfx_type::{Colours, FontSize};
use openttd_kernels::gui_api::{
    Dimension, IndustryRef, NWidgetPart, PAL_NONE, Point, Rect, RustWindowDesc, TextStyle, TownRef,
    WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, allocate_window_desc_front, cargo_spec_get, centre_bounds,
    ctrl_pressed, draw_sprite, draw_string, economy_date, economy_date_to_ymd, get_height,
    get_largest_cargo_icon_size, get_sprite_size, get_string, get_string_id_bounding_box, gui_zoom,
    is_inside_mm, iterate_subsidies, maxdim, new_window, scroll_main_window_to_tile,
    using_wallclock_units, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::source_type::{Source, SourceType};
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_SUBSIDIES_CAPTION, STR_SUBSIDIES_NONE, STR_SUBSIDIES_OFFERED_EXPIRY_DATE,
    STR_SUBSIDIES_OFFERED_EXPIRY_TIME, STR_SUBSIDIES_OFFERED_FROM_TO, STR_SUBSIDIES_OFFERED_TITLE,
    STR_SUBSIDIES_SUBSIDISED_EXPIRY_DATE, STR_SUBSIDIES_SUBSIDISED_EXPIRY_TIME,
    STR_SUBSIDIES_SUBSIDISED_FROM_TO, STR_SUBSIDIES_SUBSIDISED_TITLE,
    STR_SUBSIDIES_TOOLTIP_CLICK_ON_SERVICE_TO_CENTER, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_resize, set_scrollbar, set_string_tip,
    set_tool_tip,
};
use openttd_kernels::widgets::{WID_SUL_PANEL, WID_SUL_SCROLLBAR};
use std::cell::Cell;

/// Widgets of the subsidies list window (`_nested_subsidies_list_widgets`).
#[rustfmt::skip]
const NESTED_SUBSIDIES_LIST_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_SUBSIDIES_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_SUL_PANEL), set_tool_tip(STR_SUBSIDIES_TOOLTIP_CLICK_ON_SERVICE_TO_CENTER), set_resize(1, 1), set_scrollbar(WID_SUL_SCROLLBAR), end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_SUL_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
        end_container(),
    end_container(),
];

/// Window description for the subsidies list window (`_subsidies_list_desc`).
pub(crate) static SUBSIDIES_LIST_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "list_subsidies",
    (500, 127),
    WindowClass::WC_SUBSIDIES_LIST,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SUBSIDIES_LIST_WIDGETS,
);

/// `IsInsideMM(pos, 0, cap)`, for a line of the list.
#[expect(
    clippy::cast_sign_loss,
    reason = "IsInsideMM takes the int pos and cap as size_t (core/math_func.hpp)"
)]
const fn is_visible(pos: i32, cap: i32) -> bool {
    is_inside_mm(pos as usize, 0, cap as usize)
}

/// `SubsidyListWindow`: list of offered and awarded subsidies.
struct SubsidyListWindow {
    cargo_icon_size: Cell<Dimension>,
}

impl SubsidyListWindow {
    /// Tile of an industry or town subsidy endpoint.
    fn source_tile(source: Source) -> TileIndex {
        match source.r#type {
            SourceType::Industry => IndustryRef::get(source.to_industry_id()).location_tile(),
            SourceType::Town => TownRef::get(source.to_town_id()).xy(),
            _ => not_reached(),
        }
    }

    /// `HandleClick`: scroll main viewport to `src` (or `dst` if already centred on `src`), or
    /// open extra viewports on both when Ctrl is held.
    fn handle_click(src: Source, dst: Source) {
        /* determine src coordinate for subsidy and try to scroll to it */
        let xy = Self::source_tile(src);

        if ctrl_pressed() || !scroll_main_window_to_tile(xy, false) {
            if ctrl_pressed() {
                show_extra_viewport_window(xy);
            }

            /* otherwise determine dst coordinate for subsidy and scroll to it */
            let xy = Self::source_tile(dst);

            if ctrl_pressed() {
                show_extra_viewport_window(xy);
            } else {
                scroll_main_window_to_tile(xy, false);
            }
        }
    }

    /// `CountLines`: count the number of lines in this window.
    fn count_lines() -> usize {
        /* Count number of (non) awarded subsidies */
        let mut num_awarded = 0usize;
        let mut num_not_awarded = 0usize;
        for s in iterate_subsidies() {
            if s.is_awarded() {
                num_awarded += 1;
            } else {
                num_not_awarded += 1;
            }
        }

        /* Count the 'none' lines */
        if num_awarded == 0 {
            num_awarded = 1;
        }
        if num_not_awarded == 0 {
            num_not_awarded = 1;
        }

        /* Offered, accepted and an empty line before the accepted ones. */
        3 + num_awarded + num_not_awarded
    }

    /// `DrawCargoIcon`: draw the cargo icon for a subsidy row.
    fn draw_cargo_icon(&self, r: Rect, y_offset: i32, cargo_type: CargoType) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let icon = cargo_spec_get(cargo_type).get_cargo_icon();
        let (d, _) = get_sprite_size(icon, gui_zoom());
        let icon_size = self.cargo_icon_size.get();
        let ir = r
            .with_width(icon_size.width.cast_signed(), rtl)
            .with_height(get_height(FontSize::FS_NORMAL), false);
        draw_sprite(
            icon,
            PAL_NONE,
            centre_bounds(ir.left, ir.right, d.width.cast_signed()),
            centre_bounds(ir.top, ir.bottom, icon_size.height.cast_signed()) + y_offset,
            None,
            gui_zoom(),
        );
    }
    /// Draw a single subsidy row (offered or awarded) at row `pos`.
    fn draw_subsidy_row(
        &self,
        s: openttd_kernels::gui_api::SubsidyRef,
        tr: Rect,
        sr: Rect,
        y_offset: i32,
        date_minus_day: i32,
    ) {
        let cs = cargo_spec_get(s.cargo_type());
        let src = s.src();
        let dst = s.dst();
        let wallclock = using_wallclock_units(false);
        let text = if s.is_awarded() {
            /* If using wallclock units, show minutes remaining. Otherwise show the date when the subsidy ends. */
            let (expiry_str, expiry_val) = if wallclock {
                // We get the rest of the current economy month for free, since the expiration is checked on each new month.
                (
                    STR_SUBSIDIES_SUBSIDISED_EXPIRY_TIME,
                    u64::from(s.remaining()) + 1,
                )
            } else {
                let expiry_date = date_minus_day.wrapping_add(i32::from(s.remaining()) * 32);
                (
                    STR_SUBSIDIES_SUBSIDISED_EXPIRY_DATE,
                    i64::from(expiry_date).cast_unsigned(),
                )
            };
            get_string(
                STR_SUBSIDIES_SUBSIDISED_FROM_TO,
                [
                    Integer(u64::from(cs.name().base())),
                    Integer(u64::from(src.get_format().base())),
                    Integer(u64::from(src.id.base())),
                    Integer(u64::from(dst.get_format().base())),
                    Integer(u64::from(dst.id.base())),
                    Integer(u64::from(s.awarded().base())),
                    Integer(u64::from(expiry_str.base())),
                    Integer(expiry_val),
                ],
            )
        } else {
            /* Displays the two offered towns */
            /* If using wallclock units, show minutes remaining. Otherwise show the date when the subsidy ends. */
            let (expiry_str, expiry_val) = if wallclock {
                // We get the rest of the current economy month for free, since the expiration is checked on each new month.
                (
                    STR_SUBSIDIES_OFFERED_EXPIRY_TIME,
                    u64::from(s.remaining()) + 1,
                )
            } else {
                let expiry_date = date_minus_day.wrapping_add(i32::from(s.remaining()) * 32);
                (
                    STR_SUBSIDIES_OFFERED_EXPIRY_DATE,
                    i64::from(expiry_date).cast_unsigned(),
                )
            };
            get_string(
                STR_SUBSIDIES_OFFERED_FROM_TO,
                [
                    Integer(u64::from(cs.name().base())),
                    Integer(u64::from(src.get_format().base())),
                    Integer(u64::from(src.id.base())),
                    Integer(u64::from(dst.get_format().base())),
                    Integer(u64::from(dst.id.base())),
                    Integer(u64::from(expiry_str.base())),
                    Integer(expiry_val),
                ],
            )
        };

        /* Displays the two connected stations */
        self.draw_cargo_icon(tr, y_offset, s.cargo_type());
        draw_string(
            sr.left,
            sr.right,
            sr.top + y_offset,
            &text,
            TextStyle::DEFAULT,
        );
    }
}

impl WindowHandler for SubsidyListWindow {
    fn on_init(&self, _w: WindowRef) {
        self.cargo_icon_size.set(get_largest_cargo_icon_size());
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        if widget != WID_SUL_PANEL {
            return;
        }

        let mut y = w.scrollbar(WID_SUL_SCROLLBAR).get_scrolled_row_from_widget(
            pt.y,
            w,
            WID_SUL_PANEL,
            i32::from(widget_dimensions().framerect.top),
            -1,
        );
        let mut num = 0;
        for s in iterate_subsidies() {
            if !s.is_awarded() {
                y = y.wrapping_sub(1);
                if y == 0 {
                    let (src, dst) = (s.src(), s.dst());
                    Self::handle_click(src, dst);
                    return;
                }
                num += 1;
            }
        }

        if num == 0 {
            y = y.wrapping_sub(1); // "None"
            if y < 0 {
                return;
            }
        }

        y = y.wrapping_sub(2); // "Services already subsidised:"
        if y < 0 {
            return;
        }

        for s in iterate_subsidies() {
            if s.is_awarded() {
                y = y.wrapping_sub(1);
                if y == 0 {
                    let (src, dst) = (s.src(), s.dst());
                    Self::handle_click(src, dst);
                    return;
                }
            }
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_SUL_PANEL {
            return;
        }
        let mut d = maxdim(
            get_string_id_bounding_box(STR_SUBSIDIES_OFFERED_TITLE, FontSize::FS_NORMAL),
            get_string_id_bounding_box(STR_SUBSIDIES_SUBSIDISED_TITLE, FontSize::FS_NORMAL),
        );

        size.resize.height = get_height(FontSize::FS_NORMAL).cast_unsigned();
        size.fill.height = size.resize.height;

        let wd = widget_dimensions();
        d.height *= 5;
        d.width += wd.framerect.horizontal();
        d.height += wd.framerect.vertical();
        size.size = maxdim(size.size, d);
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_SUL_PANEL {
            return;
        }

        let date = economy_date();
        let ymd = economy_date_to_ymd(date);
        let date_minus_day = date.base().wrapping_sub(i32::from(ymd.day));
        let wd = widget_dimensions();
        let char_h = get_height(FontSize::FS_NORMAL);

        let tr = r.shrink(wd.framerect);
        let sr = tr.indent(
            self.cargo_icon_size.get().width.cast_signed() + wd.hsep_normal,
            current_text_dir() == TextDirection::TD_RTL,
        );

        let vscroll = w.scrollbar(WID_SUL_SCROLLBAR);
        let mut pos = -vscroll.pos();
        let cap = vscroll.cap();

        /* Section for drawing the offered subsidies */
        if is_visible(pos, cap) {
            draw_string(
                tr.left,
                tr.right,
                tr.top + pos * char_h,
                &get_string(STR_SUBSIDIES_OFFERED_TITLE, []),
                TextStyle::DEFAULT,
            );
        }
        pos += 1;

        let mut num = 0u32;
        for s in iterate_subsidies() {
            if !s.is_awarded() {
                if is_visible(pos, cap) {
                    self.draw_subsidy_row(s, tr, sr, pos * char_h, date_minus_day);
                }
                pos += 1;
                num += 1;
            }
        }

        if num == 0 {
            if is_visible(pos, cap) {
                draw_string(
                    tr.left,
                    tr.right,
                    tr.top + pos * char_h,
                    &get_string(STR_SUBSIDIES_NONE, []),
                    TextStyle::DEFAULT,
                );
            }
            pos += 1;
        }

        /* Section for drawing the already granted subsidies */
        pos += 1;
        if is_visible(pos, cap) {
            draw_string(
                tr.left,
                tr.right,
                tr.top + pos * char_h,
                &get_string(STR_SUBSIDIES_SUBSIDISED_TITLE, []),
                TextStyle::DEFAULT,
            );
        }
        pos += 1;
        num = 0;

        for s in iterate_subsidies() {
            if s.is_awarded() {
                if is_visible(pos, cap) {
                    self.draw_subsidy_row(s, tr, sr, pos * char_h, date_minus_day);
                }
                pos += 1;
                num += 1;
            }
        }

        if num == 0 && is_visible(pos, cap) {
            draw_string(
                tr.left,
                tr.right,
                tr.top + pos * char_h,
                &get_string(STR_SUBSIDIES_NONE, []),
                TextStyle::DEFAULT,
            );
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_SUL_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_SUL_PANEL,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }

    /// Some data on this window has become invalid.
    ///
    /// `gui_scope`: whether the call is done from GUI scope. You may not do everything when not in
    /// GUI scope. See `InvalidateWindowData()` for details.
    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        w.scrollbar(WID_SUL_SCROLLBAR)
            .set_count(Self::count_lines());
    }
}

/// `ShowSubsidiesList`: open the list of subsidies.
pub(crate) fn show_subsidies_list() {
    allocate_window_desc_front(
        &SUBSIDIES_LIST_DESC,
        WindowNumber::from_base(0),
        |window_number| {
            new_window(
                &SUBSIDIES_LIST_DESC,
                |_| SubsidyListWindow {
                    cargo_icon_size: Cell::new(Dimension {
                        width: 0,
                        height: 0,
                    }),
                },
                |this, w| {
                    w.create_nested_tree();
                    w.finish_init_nested(window_number);
                    this.on_invalidate_data(w, 0, true);
                },
            )
        },
    );
}
