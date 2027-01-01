/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Company related GUIs (`company_gui.cpp`): the company livery window and the company manager face
//! selection window. The finances, infrastructure, company view and buy company windows stay in C++
//! until #1515 PR 4.

use crate::dropdown::show_drop_down_list;
use crate::error_gui::show_error_message;
use crate::group_gui::{GUIGroupListItem, build_gui_group_list};
use crate::misc_gui::show_query_string;
use crate::rail_gui::pip;
use openttd_core::bitmath_func::{
    SetBitIterator, clr_bit, clr_bit64, has_bit, has_bit64, set_bit, toggle_bit,
};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::{CompanyID, CompanyManagerFace};
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::group_type::GroupID;
use openttd_kernels::gui_api::{
    ArrowButtons, AspectFlag, AspectFlags, BoolButton, CmdSetCompanyColour,
    CmdSetCompanyManagerFace, CmdSetGroupLivery, CommandCallback, CompanyRef, Dimension,
    DropDownList, DropDownListIconItem, DropDownOptions, ErrorMessageData, FaceVarType, GUIList,
    GroupRef, LIT_ALL, LIT_COMPANY, Livery, LiveryClass, LiveryFlag, LiveryScheme,
    NWidContainerFlag, NWidContainerFlags, NWidgetPart, Point, PostedCommand, QueryStringFlags,
    Rect, RectPadding, RustWindowDesc, SPR_GRADIENT, SPR_GROUP_LIVERY_AIRCRAFT,
    SPR_GROUP_LIVERY_ROADVEH, SPR_GROUP_LIVERY_SHIP, SPR_GROUP_LIVERY_TRAIN, SPR_IMG_AIRPLANESLIST,
    SPR_IMG_COMPANY_GENERAL, SPR_IMG_SHIPLIST, SPR_IMG_TRAINLIST, SPR_IMG_TRUCKLIST,
    SPR_LARGE_SMALL_WINDOW, SPR_SQUARE, SZSP_HORIZONTAL, SZSP_NONE, TextStyle, VehicleType,
    WarningLevel, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowCell, WindowClass,
    WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowPosition, WindowRecord, WindowRef,
    bring_window_to_front_by_id, company_manager_face, ctrl_pressed, draw_arrow_buttons,
    draw_bool_button, draw_company_manager_face, draw_sprite, draw_string, draw_string_in,
    format_company_manager_face_code, get_active_face_vars, get_colour_palette,
    get_company_manager_face_vars, get_encoded_string, get_height,
    get_num_company_manager_face_styles, get_param_max_value, get_scaled_sprite_size,
    get_sprite_size, get_string, get_string_bounding_box, get_string_id_bounding_box, gui_zoom,
    has_2cc, is_inside_bs, local_company, make_drop_down_list_icon_item, maxdim, new_window,
    parse_company_manager_face_code, randomise_company_manager_face_interactive,
    scale_all_company_manager_face_bits, set_company_manager_face, set_company_manager_face_style,
    setting_button_size, settings_client, std_sort, used_liveries, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::strings_type::{EncodedString, StringID};
use openttd_kernels::table::strings::{
    STR_BUTTON_CANCEL, STR_BUTTON_OK, STR_COLOUR_DARK_BLUE, STR_COLOUR_DEFAULT, STR_FACE_ADVANCED,
    STR_FACE_ADVANCED_TOOLTIP, STR_FACE_CANCEL_TOOLTIP, STR_FACE_CAPTION, STR_FACE_FACECODE,
    STR_FACE_FACECODE_CAPTION, STR_FACE_FACECODE_ERR, STR_FACE_FACECODE_SET,
    STR_FACE_FACECODE_TOOLTIP, STR_FACE_LOAD, STR_FACE_LOAD_DONE, STR_FACE_LOAD_TOOLTIP,
    STR_FACE_NEW_FACE_BUTTON, STR_FACE_NEW_FACE_TOOLTIP, STR_FACE_NO, STR_FACE_OK_TOOLTIP,
    STR_FACE_SAVE, STR_FACE_SAVE_DONE, STR_FACE_SAVE_TOOLTIP, STR_FACE_SETTING_NUMERIC,
    STR_FACE_SETTING_TOGGLE, STR_FACE_SIMPLE, STR_FACE_SIMPLE_TOOLTIP, STR_FACE_STYLE,
    STR_FACE_YES, STR_GROUP_NAME, STR_LIVERY_AIRCRAFT_GROUP_EMPTY,
    STR_LIVERY_AIRCRAFT_GROUP_TOOLTIP, STR_LIVERY_AIRCRAFT_TOOLTIP, STR_LIVERY_CAPTION,
    STR_LIVERY_DEFAULT, STR_LIVERY_GENERAL_TOOLTIP, STR_LIVERY_PANEL_TOOLTIP,
    STR_LIVERY_PRIMARY_TOOLTIP, STR_LIVERY_ROAD_VEHICLE_GROUP_EMPTY,
    STR_LIVERY_ROAD_VEHICLE_GROUP_TOOLTIP, STR_LIVERY_ROAD_VEHICLE_TOOLTIP,
    STR_LIVERY_SECONDARY_TOOLTIP, STR_LIVERY_SHIP_GROUP_EMPTY, STR_LIVERY_SHIP_GROUP_TOOLTIP,
    STR_LIVERY_SHIP_TOOLTIP, STR_LIVERY_TRAIN_GROUP_EMPTY, STR_LIVERY_TRAIN_GROUP_TOOLTIP,
    STR_LIVERY_TRAIN_TOOLTIP, STR_NULL, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_aspect, set_fill,
    set_matrix_data_tip, set_minimal_size, set_padding_all, set_pip, set_resize, set_scrollbar,
    set_sprite_tip, set_string_tip, set_tool_tip, set_toolbar_minimal_size,
};
use openttd_kernels::widgets::{
    WID_SCL_CAPTION, WID_SCL_CLASS_AIRCRAFT, WID_SCL_CLASS_GENERAL, WID_SCL_CLASS_RAIL,
    WID_SCL_CLASS_ROAD, WID_SCL_CLASS_SHIP, WID_SCL_GROUPS_AIRCRAFT, WID_SCL_GROUPS_RAIL,
    WID_SCL_GROUPS_ROAD, WID_SCL_GROUPS_SHIP, WID_SCL_MATRIX, WID_SCL_MATRIX_SCROLLBAR,
    WID_SCL_PRI_COL_DROPDOWN, WID_SCL_SEC_COL_DROP_SEL, WID_SCL_SEC_COL_DROPDOWN,
    WID_SCL_SPACER_DROPDOWN, WID_SCMF_ACCEPT, WID_SCMF_CANCEL, WID_SCMF_CAPTION, WID_SCMF_FACE,
    WID_SCMF_FACECODE, WID_SCMF_LOAD, WID_SCMF_PARTS, WID_SCMF_PARTS_SCROLLBAR,
    WID_SCMF_RANDOM_NEW_FACE, WID_SCMF_SAVE, WID_SCMF_SEL_LOADSAVE, WID_SCMF_SEL_PARTS,
    WID_SCMF_SEL_RESIZE, WID_SCMF_SELECT_FACE, WID_SCMF_STYLE, WID_SCMF_TOGGLE_LARGE_SMALL,
    WID_SCMF_TOGGLE_LARGE_SMALL_BUTTON,
};
use std::cell::Cell;

/// Association of liveries to livery classes (`_livery_class`).
const LIVERY_CLASS: [LiveryClass; LiveryScheme::LS_END.to_underlying() as usize] = [
    LiveryClass::LC_OTHER,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_RAIL,
    LiveryClass::LC_ROAD,
    LiveryClass::LC_ROAD,
    LiveryClass::LC_SHIP,
    LiveryClass::LC_SHIP,
    LiveryClass::LC_AIRCRAFT,
    LiveryClass::LC_AIRCRAFT,
    LiveryClass::LC_AIRCRAFT,
    LiveryClass::LC_ROAD,
    LiveryClass::LC_ROAD,
];

/// Every scheme from `LS_BEGIN` (`LS_DEFAULT`) to `LS_END`.
fn livery_schemes() -> impl Iterator<Item = LiveryScheme> {
    (LiveryScheme::LS_BEGIN.to_underlying()..LiveryScheme::LS_END.to_underlying())
        .map(LiveryScheme::from_underlying)
}

/// The company a window of this file displays: its `window_number` is a `CompanyID`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "window_number holds a CompanyID (0..MAX_COMPANIES)"
)]
fn window_company(w: WindowRef) -> CompanyID {
    CompanyID::from_base(w.window_number().base() as u8)
}

/// The `LiveryClass` of a scheme.
fn class_of(scheme: LiveryScheme) -> LiveryClass {
    LIVERY_CLASS[usize::from(scheme.to_underlying())]
}

/// `first + offset` for consecutive string IDs.
fn string_offset(first: StringID, offset: u8) -> StringID {
    StringID::from_base(first.base() + u32::from(offset))
}

/// Default text style in `colour`.
const fn text_style(colour: TextColour) -> TextStyle {
    TextStyle {
        colour,
        ..TextStyle::DEFAULT
    }
}

/// `DropDownListColourItem<>`: colour selection list item with a recoloured `SPR_SQUARE` icon and
/// colour name (or `STR_COLOUR_DEFAULT` when `colour >= COLOUR_END`).
fn make_colour_item(colour: u8, masked: bool) -> DropDownListIconItem {
    let end = Colours::COLOUR_END.to_underlying();
    let palette = get_colour_palette(Colours::from_underlying(colour % end));
    let text = if colour < end {
        get_string(string_offset(STR_COLOUR_DARK_BLUE, colour), [])
    } else {
        get_string(STR_COLOUR_DEFAULT, [])
    };
    make_drop_down_list_icon_item(
        None,
        (SPR_SQUARE, palette),
        text,
        i32::from(colour),
        masked,
        false,
    )
}

/// `IsInsideBS` on signed screen coordinates against an unsigned width.
fn inside_bs(x: i32, base: i32, size: u32) -> bool {
    is_inside_bs(
        (x as isize).cast_unsigned(),
        (base as isize).cast_unsigned(),
        size as usize,
    )
}

/// `ShowErrorMessage(GetEncodedString(msg), {}, WL_INFO)`.
fn show_info_message(msg: StringID) {
    show_error_message(
        WarningLevel::WL_INFO,
        ErrorMessageData {
            is_critical: false,
            summary_msg: get_encoded_string(msg, &[]),
            detailed_msg: EncodedString::default(),
            extra_msg: EncodedString::default(),
            position: Point { x: 0, y: 0 },
            company: CompanyID::Invalid,
        },
    );
}

/// `SelectCompanyLiveryWindow`: company livery colour scheme window.
struct SelectCompanyLiveryWindow {
    sel: Cell<u32>,
    livery_class: Cell<LiveryClass>,
    square: Cell<Dimension>,
    rows: Cell<u32>,
    line_height: Cell<u32>,
    groups: WindowCell<GUIList<GUIGroupListItem>>,
}

impl SelectCompanyLiveryWindow {
    /// Open the window for `company`, optionally pre-selecting `group`.
    fn open(company: CompanyID, group: GroupID) {
        new_window(
            &SELECT_COMPANY_LIVERY_DESC,
            |_| Self {
                sel: Cell::new(0),
                livery_class: Cell::new(LiveryClass::default()),
                square: Cell::new(Dimension {
                    width: 0,
                    height: 0,
                }),
                rows: Cell::new(0),
                line_height: Cell::new(0),
                groups: WindowCell::new(GUIList::new()),
            },
            |this, w| {
                w.create_nested_tree();
                w.set_displayed_plane(
                    WID_SCL_SEC_COL_DROP_SEL,
                    if has_2cc() { 0 } else { SZSP_NONE },
                );

                if group == GroupID::Invalid {
                    this.livery_class.set(LiveryClass::LC_OTHER);
                    this.sel.set(1);
                    w.lower_widget(WID_SCL_CLASS_GENERAL);
                    this.build_group_list(company);
                    this.set_rows(w);
                } else {
                    this.set_selected_group(w, company, group);
                }

                w.finish_init_nested(company.into());
                w.set_owner(company);
                w.invalidate_data(1, true);
            },
        );
    }

    /// `ShowColourDropDownMenu`: build and open the primary or secondary colour drop-down list.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "group ID in `sel` is a `GroupID` (`uint16_t`)"
    )]
    fn show_colour_drop_down_menu(&self, w: WindowRef, widget: WidgetID) {
        let mut used_colours = 0u32;
        let primary = widget == WID_SCL_PRI_COL_DROPDOWN;
        let mut default_col = 0u8;
        let livery_class = self.livery_class.get();
        let sel_bits = self.sel.get();

        // Disallow other company colours for the primary colour
        if livery_class < LiveryClass::LC_GROUP_RAIL
            && has_bit(sel_bits, LiveryScheme::LS_DEFAULT.to_underlying())
            && primary
        {
            let local = local_company(shared());
            for c in CompanyRef::iterate_all() {
                if c.index() != local {
                    set_bit(&mut used_colours, c.colour().to_underlying());
                }
            }
        }

        let c = CompanyRef::from_id(window_company(w));

        let (livery, default_livery): (Livery, Option<Livery>) =
            if livery_class < LiveryClass::LC_GROUP_RAIL {
                // Get the first selected livery to use as the default dropdown item
                let scheme = livery_schemes()
                    .find(|&scheme| has_bit(sel_bits, scheme.to_underlying()))
                    .unwrap_or(LiveryScheme::LS_DEFAULT);
                let default_livery = (scheme != LiveryScheme::LS_DEFAULT)
                    .then(|| c.read_livery(LiveryScheme::LS_DEFAULT));
                (c.read_livery(scheme), default_livery)
            } else {
                let g = GroupRef::get(GroupID::from_base(sel_bits as u16));
                let default_livery = if g.parent() == GroupID::Invalid {
                    c.read_livery(LiveryScheme::LS_DEFAULT)
                } else {
                    GroupRef::get(g.parent()).read_livery()
                };
                (g.read_livery(), Some(default_livery))
            };

        let mut list = DropDownList::new();
        if let Some(default_livery) = default_livery {
            // Add COLOUR_END to put the colour out of range, but also allow us to show what the default is
            let colour = if primary {
                default_livery.colour1
            } else {
                default_livery.colour2
            };
            default_col = colour
                .to_underlying()
                .wrapping_add(Colours::COLOUR_END.to_underlying());
            list.push(make_colour_item(default_col, false));
        }
        for colour in Colours::COLOUR_BEGIN.to_underlying()..Colours::COLOUR_END.to_underlying() {
            list.push(make_colour_item(colour, has_bit(used_colours, colour)));
        }

        let flag = if primary {
            LiveryFlag::Primary
        } else {
            LiveryFlag::Secondary
        };
        let sel = if default_livery.is_none() || livery.in_use.test(flag) {
            (if primary {
                livery.colour1
            } else {
                livery.colour2
            })
            .to_underlying()
        } else {
            default_col
        };
        show_drop_down_list(w, list, i32::from(sel), widget, 0, DropDownOptions::EMPTY);
    }

    /// `BuildGroupList`: rebuild the group tree if flagged for rebuild.
    fn build_group_list(&self, owner: CompanyID) {
        let livery_class = self.livery_class.get();
        self.groups.with_mut(|groups| {
            if !groups.need_rebuild() {
                return;
            }

            groups.clear();

            if livery_class >= LiveryClass::LC_GROUP_RAIL {
                let vtype = VehicleType::from_underlying(
                    livery_class.to_underlying() - LiveryClass::LC_GROUP_RAIL.to_underlying(),
                );
                build_gui_group_list(groups, false, owner, vtype);
            }

            groups.rebuild_done();
        });
    }

    /// `SetRows`: recount rows for the active class and update the scrollbar.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`(uint)this->groups.size()`"
    )]
    fn set_rows(&self, w: WindowRef) {
        let livery_class = self.livery_class.get();
        let rows = if livery_class < LiveryClass::LC_GROUP_RAIL {
            let used = used_liveries();
            livery_schemes()
                .filter(|&scheme| {
                    class_of(scheme) == livery_class && has_bit64(used, scheme.to_underlying())
                })
                .count() as u32
        } else {
            self.groups.with(|groups| groups.len() as u32)
        };
        self.rows.set(rows);
        w.scrollbar(WID_SCL_MATRIX_SCROLLBAR)
            .set_count(rows as usize);
    }

    /// `SetSelectedGroup`: switch to the group's vehicle class, select it, and scroll it into view.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "row index fits in `int`, matching `SetPosition(i - GetCapacity() / 2)`"
    )]
    fn set_selected_group(&self, w: WindowRef, company: CompanyID, group: GroupID) {
        w.raise_widget(
            WID_SCL_CLASS_GENERAL + WidgetID::from(self.livery_class.get().to_underlying()),
        );
        let g = GroupRef::get(group);
        let livery_class = match g.vehicle_type() {
            VehicleType::VEH_TRAIN => LiveryClass::LC_GROUP_RAIL,
            VehicleType::VEH_ROAD => LiveryClass::LC_GROUP_ROAD,
            VehicleType::VEH_SHIP => LiveryClass::LC_GROUP_SHIP,
            VehicleType::VEH_AIRCRAFT => LiveryClass::LC_GROUP_AIRCRAFT,
            _ => not_reached(),
        };
        self.livery_class.set(livery_class);
        self.sel.set(u32::from(group.base()));
        w.lower_widget(WID_SCL_CLASS_GENERAL + WidgetID::from(livery_class.to_underlying()));

        self.groups.with_mut(GUIList::force_rebuild);
        self.build_group_list(company);
        self.set_rows(w);

        // Position scrollbar to selected group
        let sel = self.sel.get();
        let rows = self.rows.get() as usize;
        let pos = self
            .groups
            .with(|groups| (0..rows).find(|&i| u32::from(groups[i].group.base()) == sel));
        if let Some(i) = pos {
            let vscroll = w.scrollbar(WID_SCL_MATRIX_SCROLLBAR);
            let _ = vscroll.set_position((i as i32).wrapping_sub(vscroll.cap() / 2));
        }
    }
}

/// Column rectangles and vertical offsets shared across rows of `WID_SCL_MATRIX`.
struct LiveryColumns {
    rtl: bool,
    sch: Rect,
    pri: Rect,
    sec: Rect,
    pri_squ: Rect,
    sec_squ: Rect,
    square_offs: i32,
    text_offs: i32,
}

impl LiveryColumns {
    /// Measure the matrix columns and row offsets from the window's current widget rects.
    fn from_window(w: WindowRef, ir: Rect, square: Dimension) -> Self {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let dims = widget_dimensions();
        // Coordinates of scheme name column.
        let sch = w
            .widget(WID_SCL_SPACER_DROPDOWN)
            .expect("the window has WID_SCL_SPACER_DROPDOWN")
            .get_current_rect()
            .shrink(dims.framerect);
        // Coordinates of first dropdown.
        let pri = w
            .widget(WID_SCL_PRI_COL_DROPDOWN)
            .expect("the window has WID_SCL_PRI_COL_DROPDOWN")
            .get_current_rect()
            .shrink(dims.framerect);
        // Coordinates of second dropdown.
        let sec = w
            .widget(WID_SCL_SEC_COL_DROPDOWN)
            .expect("the window has WID_SCL_SEC_COL_DROPDOWN")
            .get_current_rect()
            .shrink(dims.framerect);

        Self {
            rtl,
            sch,
            pri: pri.indent(square.width.cast_signed() + dims.hsep_normal, rtl),
            sec: sec.indent(square.width.cast_signed() + dims.hsep_normal, rtl),
            pri_squ: pri.with_width(square.width.cast_signed(), rtl),
            sec_squ: sec.with_width(square.width.cast_signed(), rtl),
            square_offs: (ir.height() - square.height.cast_signed()) / 2,
            text_offs: (ir.height() - get_height(FontSize::FS_NORMAL)) / 2,
        }
    }

    /// Draw one scheme or group row at vertical coordinate `y`.
    fn draw_row(
        &self,
        y: i32,
        str: &[u8],
        livery: Livery,
        is_selected: bool,
        is_default_scheme: bool,
        indent: i32,
    ) {
        let zoom = gui_zoom();
        // Livery Label.
        draw_string(
            self.sch.left + if self.rtl { 0 } else { indent },
            self.sch.right - if self.rtl { indent } else { 0 },
            y + self.text_offs,
            str,
            text_style(if is_selected {
                TextColour::TC_WHITE
            } else {
                TextColour::TC_BLACK
            }),
        );

        let colour_text = text_style(if is_selected {
            TextColour::TC_WHITE
        } else {
            TextColour::TC_GOLD
        });

        // Text below the first dropdown.
        draw_sprite(
            SPR_SQUARE,
            get_colour_palette(livery.colour1),
            self.pri_squ.left,
            y + self.square_offs,
            None,
            zoom,
        );
        let pri_str = if is_default_scheme || livery.in_use.test(LiveryFlag::Primary) {
            string_offset(STR_COLOUR_DARK_BLUE, livery.colour1.to_underlying())
        } else {
            STR_COLOUR_DEFAULT
        };
        draw_string(
            self.pri.left,
            self.pri.right,
            y + self.text_offs,
            &get_string(pri_str, []),
            colour_text,
        );

        // Text below the second dropdown.
        if self.sec.right > self.sec.left {
            // Second dropdown has non-zero size.
            draw_sprite(
                SPR_SQUARE,
                get_colour_palette(livery.colour2),
                self.sec_squ.left,
                y + self.square_offs,
                None,
                zoom,
            );
            let sec_str = if is_default_scheme || livery.in_use.test(LiveryFlag::Secondary) {
                string_offset(STR_COLOUR_DARK_BLUE, livery.colour2.to_underlying())
            } else {
                STR_COLOUR_DEFAULT
            };
            draw_string(
                self.sec.left,
                self.sec.right,
                y + self.text_offs,
                &get_string(sec_str, []),
                colour_text,
            );
        }
    }
}

impl WindowHandler for SelectCompanyLiveryWindow {
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_SCL_SPACER_DROPDOWN => {
                // The matrix widget below needs enough room to print all the schemes.
                let mut d = Dimension {
                    width: 0,
                    height: 0,
                };
                for scheme in livery_schemes() {
                    d = maxdim(
                        d,
                        get_string_id_bounding_box(
                            string_offset(STR_LIVERY_DEFAULT, scheme.to_underlying()),
                            FontSize::FS_NORMAL,
                        ),
                    );
                }

                size.size.width = size.size.width.max(5 + d.width + size.padding.width);
            }

            WID_SCL_MATRIX => {
                // 11 items in the default rail class
                let (square, _) = get_sprite_size(SPR_SQUARE, gui_zoom());
                self.square.set(square);
                let line_height = square
                    .height
                    .max(get_height(FontSize::FS_NORMAL).cast_unsigned())
                    + size.padding.height;
                self.line_height.set(line_height);

                size.size.height = 5 * line_height;
                size.resize.width = 1;
                size.fill.height = line_height;
                size.resize.height = line_height;
            }

            WID_SCL_SEC_COL_DROPDOWN | WID_SCL_PRI_COL_DROPDOWN => {
                if widget == WID_SCL_SEC_COL_DROPDOWN && !has_2cc() {
                    return;
                }
                let (square, _) = get_sprite_size(SPR_SQUARE, gui_zoom());
                self.square.set(square);
                let string_padding = square
                    .width
                    .wrapping_add_signed(widget_dimensions().hsep_normal)
                    .wrapping_add(size.padding.width);
                for colour in
                    Colours::COLOUR_BEGIN.to_underlying()..Colours::COLOUR_END.to_underlying()
                {
                    size.size.width = size.size.width.max(
                        get_string_id_bounding_box(
                            string_offset(STR_COLOUR_DARK_BLUE, colour),
                            FontSize::FS_NORMAL,
                        )
                        .width
                            + string_padding,
                    );
                }
                size.size.width = size.size.width.max(
                    get_string_id_bounding_box(STR_COLOUR_DEFAULT, FontSize::FS_NORMAL).width
                        + string_padding,
                );
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        let company = window_company(w);
        let local = company == local_company(shared());

        // Disable dropdown controls if no scheme is selected
        let disabled = if self.livery_class.get() < LiveryClass::LC_GROUP_RAIL {
            self.sel.get() == 0
        } else {
            self.sel.get() == u32::from(GroupID::Invalid.base())
        };
        w.set_widget_disabled_state(WID_SCL_PRI_COL_DROPDOWN, !local || disabled);
        w.set_widget_disabled_state(WID_SCL_SEC_COL_DROPDOWN, !local || disabled);

        self.build_group_list(company);

        w.draw_widgets();
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "group ID in `sel` is a `GroupID` (`uint16_t`)"
    )]
    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_SCL_CAPTION => get_string(
                STR_LIVERY_CAPTION,
                [Integer(u64::from(w.window_number().base().cast_unsigned()))],
            ),

            WID_SCL_PRI_COL_DROPDOWN | WID_SCL_SEC_COL_DROPDOWN => {
                let c = CompanyRef::from_id(window_company(w));
                let primary = widget == WID_SCL_PRI_COL_DROPDOWN;
                let flag = if primary {
                    LiveryFlag::Primary
                } else {
                    LiveryFlag::Secondary
                };
                let mut colour = STR_COLOUR_DEFAULT;
                let sel = self.sel.get();

                if self.livery_class.get() < LiveryClass::LC_GROUP_RAIL {
                    if sel != 0 {
                        let scheme = livery_schemes()
                            .find(|&scheme| has_bit(sel, scheme.to_underlying()))
                            .unwrap_or(LiveryScheme::LS_DEFAULT);
                        let livery = c.read_livery(scheme);
                        if scheme == LiveryScheme::LS_DEFAULT || livery.in_use.test(flag) {
                            let col = if primary {
                                livery.colour1
                            } else {
                                livery.colour2
                            };
                            colour = string_offset(STR_COLOUR_DARK_BLUE, col.to_underlying());
                        }
                    }
                } else if sel != u32::from(GroupID::Invalid.base()) {
                    let g = GroupRef::get(GroupID::from_base(sel as u16));
                    let livery = g.read_livery();
                    if livery.in_use.test(flag) {
                        let col = if primary {
                            livery.colour1
                        } else {
                            livery.colour2
                        };
                        colour = string_offset(STR_COLOUR_DARK_BLUE, col.to_underlying());
                    }
                }
                get_string(colour, [])
            }

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_SCL_MATRIX {
            return;
        }

        let dims = widget_dimensions();
        let ir = r
            .with_height(w.resize().step_height.cast_signed(), false)
            .shrink(dims.matrix);
        let cols = LiveryColumns::from_window(w, ir, self.square.get());

        let mut y = ir.top;
        let line_height = self.line_height.get().cast_signed();
        let company = CompanyRef::from_id(window_company(w));
        let livery_class = self.livery_class.get();
        let vscroll = w.scrollbar(WID_SCL_MATRIX_SCROLLBAR);
        let sel = self.sel.get();

        if livery_class < LiveryClass::LC_GROUP_RAIL {
            let mut pos = vscroll.pos();
            let used = used_liveries();
            for scheme in livery_schemes() {
                if class_of(scheme) == livery_class && has_bit64(used, scheme.to_underlying()) {
                    let skip = pos > 0;
                    pos -= 1;
                    if skip {
                        continue;
                    }
                    let label = get_string(
                        string_offset(STR_LIVERY_DEFAULT, scheme.to_underlying()),
                        [],
                    );
                    cols.draw_row(
                        y,
                        &label,
                        company.read_livery(scheme),
                        has_bit(sel, scheme.to_underlying()),
                        scheme == LiveryScheme::LS_DEFAULT,
                        0,
                    );
                    y += line_height;
                }
            }
        } else {
            self.groups.with(|groups| {
                for item in &groups[vscroll.visible_range(groups.len())] {
                    let group = GroupRef::get(item.group);
                    let label =
                        get_string(STR_GROUP_NAME, [Integer(u64::from(group.index().base()))]);
                    cols.draw_row(
                        y,
                        &label,
                        group.read_livery(),
                        sel == u32::from(group.index().base()),
                        false,
                        i32::from(item.indent) * dims.hsep_indent,
                    );
                    y += line_height;
                }
            });

            if vscroll.count() == 0 {
                const EMPTY_LABELS: [StringID; 4] = [
                    STR_LIVERY_TRAIN_GROUP_EMPTY,
                    STR_LIVERY_ROAD_VEHICLE_GROUP_EMPTY,
                    STR_LIVERY_SHIP_GROUP_EMPTY,
                    STR_LIVERY_AIRCRAFT_GROUP_EMPTY,
                ];
                let vtype = usize::from(
                    livery_class.to_underlying() - LiveryClass::LC_GROUP_RAIL.to_underlying(),
                );
                draw_string(
                    ir.left,
                    ir.right,
                    y + cols.text_offs,
                    &get_string(EMPTY_LABELS[vtype], []),
                    text_style(TextColour::TC_BLACK),
                );
            }
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "widget offset is a LiveryClass (0..8) and scrolled row fits in LiveryScheme"
    )]
    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            // Livery Class buttons
            WID_SCL_CLASS_GENERAL
            | WID_SCL_CLASS_RAIL
            | WID_SCL_CLASS_ROAD
            | WID_SCL_CLASS_SHIP
            | WID_SCL_CLASS_AIRCRAFT
            | WID_SCL_GROUPS_RAIL
            | WID_SCL_GROUPS_ROAD
            | WID_SCL_GROUPS_SHIP
            | WID_SCL_GROUPS_AIRCRAFT => {
                w.raise_widget(
                    WID_SCL_CLASS_GENERAL + WidgetID::from(self.livery_class.get().to_underlying()),
                );
                let livery_class =
                    LiveryClass::from_underlying((widget - WID_SCL_CLASS_GENERAL) as u8);
                self.livery_class.set(livery_class);
                w.lower_widget(
                    WID_SCL_CLASS_GENERAL + WidgetID::from(livery_class.to_underlying()),
                );

                // Select the first item in the list
                if livery_class < LiveryClass::LC_GROUP_RAIL {
                    let used = used_liveries();
                    let first = livery_schemes()
                        .find(|&scheme| {
                            class_of(scheme) == livery_class
                                && has_bit64(used, scheme.to_underlying())
                        })
                        .map_or(0, |scheme| {
                            let mut bits = 0;
                            set_bit(&mut bits, scheme.to_underlying());
                            bits
                        });
                    self.sel.set(first);
                } else {
                    self.sel.set(u32::from(GroupID::Invalid.base()));
                    self.groups.with_mut(GUIList::force_rebuild);
                    self.build_group_list(window_company(w));

                    let first = self
                        .groups
                        .with(|groups| groups.first().map(|item| u32::from(item.group.base())));
                    if let Some(first) = first {
                        self.sel.set(first);
                    }
                }

                self.set_rows(w);
                w.set_dirty();
            }

            // First or second colour dropdown
            WID_SCL_PRI_COL_DROPDOWN | WID_SCL_SEC_COL_DROPDOWN => {
                self.show_colour_drop_down_menu(w, widget);
            }

            WID_SCL_MATRIX => {
                let vscroll = w.scrollbar(WID_SCL_MATRIX_SCROLLBAR);
                if self.livery_class.get() < LiveryClass::LC_GROUP_RAIL {
                    let row = vscroll.get_scrolled_row_from_widget(pt.y, w, widget, 0, -1);
                    if row < 0 || row.cast_unsigned() >= self.rows.get() {
                        return;
                    }

                    let mut j = row as u8;
                    let livery_class = self.livery_class.get();
                    let used = used_liveries();

                    for scheme in livery_schemes() {
                        if scheme.to_underlying() > j {
                            break;
                        }
                        if class_of(scheme) != livery_class
                            || !has_bit64(used, scheme.to_underlying())
                        {
                            j = j.wrapping_add(1);
                        }
                    }
                    native_assert!(j < LiveryScheme::LS_END.to_underlying());

                    if ctrl_pressed() {
                        let mut sel = self.sel.get();
                        toggle_bit(&mut sel, j);
                        self.sel.set(sel);
                    } else {
                        let mut sel = 0;
                        set_bit(&mut sel, j);
                        self.sel.set(sel);
                    }
                } else {
                    let clicked = self.groups.with(|groups| {
                        vscroll
                            .scrolled_item(groups.len(), pt.y, w, widget, 0, -1)
                            .map(|place| u32::from(groups[place].group.base()))
                    });
                    let Some(group) = clicked else { return };
                    self.sel.set(group);
                }
                w.set_dirty();
            }

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_SCL_MATRIX_SCROLLBAR)
            .set_capacity_from_widget(w, WID_SCL_MATRIX, 0);
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "dropdown index narrows to `Colours` (`uint8_t`) and `sel` holds a `GroupID`"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if window_company(w) != local_company(shared()) {
            return;
        }

        let mut colour = Colours::from_underlying(index as u8);
        if colour >= Colours::COLOUR_END {
            colour = Colours::INVALID_COLOUR;
        }

        let primary = widget == WID_SCL_PRI_COL_DROPDOWN;
        if self.livery_class.get() < LiveryClass::LC_GROUP_RAIL {
            // Set company colour livery
            for scheme in livery_schemes() {
                // Changed colour for the selected scheme, or all visible schemes if CTRL is pressed.
                if has_bit(self.sel.get(), scheme.to_underlying())
                    || (ctrl_pressed()
                        && class_of(scheme) == self.livery_class.get()
                        && has_bit64(used_liveries(), scheme.to_underlying()))
                {
                    CmdSetCompanyColour {
                        scheme,
                        primary,
                        colour,
                    }
                    .post(STR_NULL, CommandCallback::NONE);
                }
            }
        } else {
            // Setting group livery
            CmdSetGroupLivery {
                group_id: GroupID::from_base(self.sel.get() as u16),
                primary,
                colour,
            }
            .post(STR_NULL, CommandCallback::NONE);
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        let company = window_company(w);
        if data != -1 {
            // data contains a VehicleType, rebuild list if it displayed
            if i32::from(self.livery_class.get().to_underlying())
                == data.wrapping_add(i32::from(LiveryClass::LC_GROUP_RAIL.to_underlying()))
            {
                self.groups.with_mut(GUIList::force_rebuild);
                self.build_group_list(company);
                self.set_rows(w);

                let valid = u16::try_from(self.sel.get())
                    .is_ok_and(|id| GroupRef::is_valid_id(GroupID::from_base(id)));
                if !valid {
                    let next = self
                        .groups
                        .with(|groups| groups.first().map(|item| u32::from(item.group.base())))
                        .unwrap_or_else(|| u32::from(GroupID::Invalid.base()));
                    self.sel.set(next);
                }

                w.set_dirty();
            }
            return;
        }

        w.set_widgets_disabled_state(
            true,
            &[
                WID_SCL_CLASS_RAIL,
                WID_SCL_CLASS_ROAD,
                WID_SCL_CLASS_SHIP,
                WID_SCL_CLASS_AIRCRAFT,
            ],
        );

        let livery_class = self.livery_class.get();
        let mut current_class_valid =
            livery_class == LiveryClass::LC_OTHER || livery_class >= LiveryClass::LC_GROUP_RAIL;
        let liveries = settings_client().gui.liveries.get();
        if liveries == LIT_ALL || (liveries == LIT_COMPANY && company == local_company(shared())) {
            let used = used_liveries();
            for scheme in livery_schemes() {
                if has_bit64(used, scheme.to_underlying()) {
                    if class_of(scheme) == livery_class {
                        current_class_valid = true;
                    }
                    w.enable_widget(
                        WID_SCL_CLASS_GENERAL + WidgetID::from(class_of(scheme).to_underlying()),
                    );
                } else if livery_class < LiveryClass::LC_GROUP_RAIL {
                    let mut sel = self.sel.get();
                    clr_bit(&mut sel, scheme.to_underlying());
                    self.sel.set(sel);
                }
            }
        }

        if !current_class_valid {
            self.on_click(w, Point { x: 0, y: 0 }, WID_SCL_CLASS_GENERAL, 1);
        }
    }
}

/// `_nested_select_company_livery_widgets`.
#[rustfmt::skip]
const NESTED_SELECT_COMPANY_LIVERY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_SCL_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_SCL_CLASS_GENERAL), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_COMPANY_GENERAL, STR_LIVERY_GENERAL_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_SCL_CLASS_RAIL), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_TRAINLIST, STR_LIVERY_TRAIN_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_SCL_CLASS_ROAD), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_TRUCKLIST, STR_LIVERY_ROAD_VEHICLE_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_SCL_CLASS_SHIP), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_SHIPLIST, STR_LIVERY_SHIP_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_SCL_CLASS_AIRCRAFT), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_AIRPLANESLIST, STR_LIVERY_AIRCRAFT_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_SCL_GROUPS_RAIL), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_GROUP_LIVERY_TRAIN, STR_LIVERY_TRAIN_GROUP_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_SCL_GROUPS_ROAD), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_GROUP_LIVERY_ROADVEH, STR_LIVERY_ROAD_VEHICLE_GROUP_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_SCL_GROUPS_SHIP), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_GROUP_LIVERY_SHIP, STR_LIVERY_SHIP_GROUP_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_SCL_GROUPS_AIRCRAFT), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_GROUP_LIVERY_AIRCRAFT, STR_LIVERY_AIRCRAFT_GROUP_TOOLTIP),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_fill(1, 1), set_resize(1, 0), end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_SCL_MATRIX), set_minimal_size(275, 0), set_resize(1, 0), set_fill(1, 1), set_matrix_data_tip(1, 0, STR_LIVERY_PANEL_TOOLTIP), set_scrollbar(WID_SCL_MATRIX_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_SCL_MATRIX_SCROLLBAR),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SCL_SPACER_DROPDOWN), set_fill(1, 1), set_resize(1, 0), end_container(),
        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_SCL_PRI_COL_DROPDOWN), set_fill(0, 1), set_tool_tip(STR_LIVERY_PRIMARY_TOOLTIP),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_SCL_SEC_COL_DROP_SEL),
            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_SCL_SEC_COL_DROPDOWN), set_fill(0, 1), set_tool_tip(STR_LIVERY_SECONDARY_TOOLTIP),
        end_container(),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_select_company_livery_desc`.
pub(crate) static SELECT_COMPANY_LIVERY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "company_colour_scheme",
    (0, 0),
    WindowClass::WC_COMPANY_COLOUR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SELECT_COMPANY_LIVERY_WIDGETS,
);

/// `ShowCompanyLiveryWindow`: open the livery colour scheme window for `company`, optionally
/// selecting `group`.
pub(crate) fn show_company_livery_window(company: CompanyID, group: GroupID) {
    if let Some(w) = bring_window_to_front_by_id(WindowClass::WC_COMPANY_COLOUR, company.into()) {
        if group != GroupID::Invalid {
            w.with_state(|this: &SelectCompanyLiveryWindow| {
                this.set_selected_group(w, company, group);
            });
        }
    } else {
        SelectCompanyLiveryWindow::open(company, group);
    }
}

/// `ShowCompanyLiveryWindow`, for `company_gui.cpp` until #1515 PR 4.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_company_livery_window(company: u8, group: u16) {
    show_company_livery_window(CompanyID::from_base(company), GroupID::from_base(group));
}

/// `_nested_select_company_manager_face_widgets`: nested widget description for the company
/// manager face selection dialog.
#[rustfmt::skip]
const NESTED_SELECT_COMPANY_MANAGER_FACE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_SCMF_CAPTION), set_string_tip(STR_FACE_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_SCMF_TOGGLE_LARGE_SMALL), set_sprite_tip(SPR_LARGE_SMALL_WINDOW, STR_FACE_ADVANCED_TOOLTIP), set_aspect(WidgetDimensions::ASPECT_TOGGLE_SIZE, AspectFlags::from_element(AspectFlag::ResizeX)),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SCMF_SELECT_FACE),
            // Left side
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0), set_padding_all(4),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_SCMF_FACE), set_minimal_size(92, 119), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SCMF_RANDOM_NEW_FACE), set_fill(1, 0), set_string_tip(STR_FACE_NEW_FACE_BUTTON, STR_FACE_NEW_FACE_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SCMF_TOGGLE_LARGE_SMALL_BUTTON), set_fill(1, 0), set_string_tip(STR_FACE_ADVANCED, STR_FACE_ADVANCED_TOOLTIP),
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_SCMF_SEL_LOADSAVE), // Load/number/save buttons under the portrait in the advanced view.
                    ncontainer(WidgetType::NWID_VERTICAL),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(0, 1),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SCMF_LOAD), set_fill(1, 0), set_string_tip(STR_FACE_LOAD, STR_FACE_LOAD_TOOLTIP),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SCMF_FACECODE), set_fill(1, 0), set_string_tip(STR_FACE_FACECODE, STR_FACE_FACECODE_TOOLTIP),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SCMF_SAVE), set_fill(1, 0), set_string_tip(STR_FACE_SAVE, STR_FACE_SAVE_TOOLTIP),
                    end_container(),
                end_container(),
            end_container(),
        end_container(),
        // Right side
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_SCMF_SEL_PARTS), // Advanced face parts setting.
            ncontainer(WidgetType::NWID_VERTICAL),
                nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_SCMF_STYLE), set_resize(1, 0), set_fill(1, 0), set_matrix_data_tip(1, 1, STR_NULL),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_SCMF_PARTS), set_resize(1, 1), set_fill(1, 1), set_matrix_data_tip(1, 0, STR_NULL), set_scrollbar(WID_SCMF_PARTS_SCROLLBAR),
                    nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_SCMF_PARTS_SCROLLBAR),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SCMF_CANCEL), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_BUTTON_CANCEL, STR_FACE_CANCEL_TOOLTIP),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SCMF_ACCEPT), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_BUTTON_OK, STR_FACE_OK_TOOLTIP),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_SCMF_SEL_RESIZE),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
        end_container(),
    end_container(),
];

/// `SelectCompanyManagerFaceWindow`: management class for customizing the face of the company
/// manager.
struct SelectCompanyManagerFaceWindow {
    /// Company manager face bits.
    face: Cell<CompanyManagerFace>,
    /// Advanced company manager face selection window.
    advanced: Cell<bool>,
    /// Currently selected face variable. `u32::MAX` for none, `u32::MAX - 1` means style is
    /// clicked instead.
    selected_var: Cell<u32>,
    /// Click state on selected face variable.
    click_state: Cell<u8>,
    /// Height of each face variable row.
    line_height: Cell<i32>,
    /// Indices into the style's visible face variables.
    face_vars: WindowCell<Vec<u8>>,
}

impl SelectCompanyManagerFaceWindow {
    /// Open the dialog for `parent`.
    fn open(parent: WindowRef) {
        new_window(
            &SELECT_COMPANY_MANAGER_FACE_DESC,
            |_| Self {
                face: Cell::new(CompanyManagerFace::default()),
                advanced: Cell::new(false),
                selected_var: Cell::new(u32::MAX),
                click_state: Cell::new(0),
                line_height: Cell::new(0),
                face_vars: WindowCell::new(Vec::new()),
            },
            |this, w| {
                w.create_nested_tree();
                Self::select_display_planes(w, this.advanced.get());
                w.finish_init_nested(parent.window_number());
                w.set_parent(Some(parent));
                let company = window_company(w);
                w.set_owner(company);
                this.face.set(CompanyRef::from_id(company).face());

                this.update_data(w);
            },
        );
    }

    /// `UpdateData`: make face bits valid and update visible face variables.
    fn update_data(&self, w: WindowRef) {
        let mut face = self.face.get();
        let vars = get_company_manager_face_vars(face.style);
        scale_all_company_manager_face_bits(&mut face, vars);
        self.face.set(face);

        let mut active_vars = get_active_face_vars(&face, vars);
        // Exclude active parts which have no string.
        for var in SetBitIterator::new(active_vars) {
            if vars[usize::from(var)].name == STR_NULL {
                clr_bit64(&mut active_vars, var);
            }
        }

        // Rebuild the sorted list of face variable indices.
        self.face_vars.with_mut(|face_vars| {
            face_vars.clear();
            for var in SetBitIterator::new(active_vars) {
                face_vars.push(var);
            }
            std_sort(face_vars, |&a, &b| {
                vars[usize::from(a)].position < vars[usize::from(b)].position
            });

            w.scrollbar(WID_SCMF_PARTS_SCROLLBAR)
                .set_count(face_vars.len());
        });
    }

    /// `SelectDisplayPlanes`: select planes to display to the user with the `NWID_SELECTION`
    /// widgets `WID_SCMF_SEL_LOADSAVE`, `WID_SCMF_SEL_PARTS`, and `WID_SCMF_SEL_RESIZE`.
    fn select_display_planes(w: WindowRef, advanced: bool) {
        w.set_displayed_plane(
            WID_SCMF_SEL_LOADSAVE,
            if advanced { 0 } else { SZSP_HORIZONTAL },
        );
        w.set_displayed_plane(WID_SCMF_SEL_PARTS, if advanced { 0 } else { SZSP_NONE });
        w.set_displayed_plane(WID_SCMF_SEL_RESIZE, if advanced { 0 } else { SZSP_NONE });

        let wi = w.core_widget(WID_SCMF_TOGGLE_LARGE_SMALL_BUTTON);
        if advanced {
            wi.set_string(STR_FACE_SIMPLE);
            wi.set_tool_tip(STR_FACE_SIMPLE_TOOLTIP);
        } else {
            wi.set_string(STR_FACE_ADVANCED);
            wi.set_tool_tip(STR_FACE_ADVANCED_TOOLTIP);
        }
    }

    /// `GetLongestString`: return whichever of `a` and `b` has the wider bounding box.
    fn get_longest_string(a: StringID, b: StringID) -> StringID {
        if get_string_id_bounding_box(a, FontSize::FS_NORMAL).width
            > get_string_id_bounding_box(b, FontSize::FS_NORMAL).width
        {
            a
        } else {
            b
        }
    }

    /// `GetMaximumFacePartsWidth`: maximum width across all face styles' parts.
    fn get_maximum_face_parts_width() -> u32 {
        let yes_no = Self::get_longest_string(STR_FACE_YES, STR_FACE_NO);

        let mut width = 0u32;
        for style_index in 0..get_num_company_manager_face_styles() {
            for info in get_company_manager_face_vars(style_index) {
                if info.name == STR_NULL {
                    continue;
                }
                let text = if info.r#type == FaceVarType::Toggle {
                    get_string(
                        STR_FACE_SETTING_TOGGLE,
                        [
                            Integer(info.name.base().into()),
                            Integer(yes_no.base().into()),
                        ],
                    )
                } else {
                    let max_digits =
                        get_param_max_value(u64::from(info.valid_values), 0, FontSize::FS_NORMAL);
                    get_string(
                        STR_FACE_SETTING_NUMERIC,
                        [
                            Integer(info.name.base().into()),
                            Integer(max_digits),
                            Integer(max_digits),
                        ],
                    )
                };
                width = width.max(get_string_bounding_box(&text, FontSize::FS_NORMAL).width);
            }
        }

        // Include width of button and spacing.
        let dims = widget_dimensions();
        width
            .wrapping_add(setting_button_size().width)
            .wrapping_add_signed(dims.hsep_wide)
            .wrapping_add(dims.frametext.horizontal())
    }

    /// Draw the style selector row (`WID_SCMF_STYLE`).
    fn draw_style_widget(&self, r: Rect) {
        let dims = widget_dimensions();
        let btn = setting_button_size();
        let ir = r
            .shrink_across(dims.frametext, RectPadding::ZERO)
            .with_height(self.line_height.get(), false);
        let rtl = current_text_dir() == TextDirection::TD_RTL;

        let br = ir
            .centre_to_height(btn.height.cast_signed())
            .with_width(btn.width.cast_signed(), rtl);
        let tr = ir
            .shrink_across(RectPadding::ZERO, dims.matrix)
            .centre_to_height(get_height(FontSize::FS_NORMAL))
            .indent(btn.width.cast_signed() + dims.hsep_wide, rtl);

        draw_arrow_buttons(ArrowButtons {
            corner: Point {
                x: br.left,
                y: br.top,
            },
            button_colour: Colours::COLOUR_YELLOW,
            state: if self.selected_var.get() == u32::MAX - 1 {
                self.click_state.get()
            } else {
                0
            },
            clickable_left: true,
            clickable_right: true,
        });
        let text = get_string(
            STR_FACE_SETTING_NUMERIC,
            [
                Integer(STR_FACE_STYLE.base().into()),
                Integer(u64::from(self.face.get().style) + 1),
                Integer(u64::from(get_num_company_manager_face_styles())),
            ],
        );
        draw_string_in(tr, &text, text_style(TextColour::TC_WHITE));
    }

    /// Draw the visible face part rows (`WID_SCMF_PARTS`).
    fn draw_parts_widget(&self, w: WindowRef, r: Rect) {
        let dims = widget_dimensions();
        let btn = setting_button_size();
        let line_height = self.line_height.get();
        let mut ir = r
            .shrink_across(dims.frametext, RectPadding::ZERO)
            .with_height(line_height, false);
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let face = self.face.get();
        let vars = get_company_manager_face_vars(face.style);
        let selected_var = self.selected_var.get();
        let click_state = self.click_state.get();
        let vscroll = w.scrollbar(WID_SCMF_PARTS_SCROLLBAR);

        self.face_vars.with(|face_vars| {
            for &var in &face_vars[vscroll.visible_range(face_vars.len())] {
                let facevar = &vars[usize::from(var)];

                let br = ir
                    .centre_to_height(btn.height.cast_signed())
                    .with_width(btn.width.cast_signed(), rtl);
                let tr = ir
                    .shrink_across(RectPadding::ZERO, dims.matrix)
                    .centre_to_height(get_height(FontSize::FS_NORMAL))
                    .indent(btn.width.cast_signed() + dims.hsep_wide, rtl);

                let val = facevar.get_bits(&face);
                if facevar.r#type == FaceVarType::Toggle {
                    draw_bool_button(BoolButton {
                        corner: Point {
                            x: br.left,
                            y: br.top,
                        },
                        button_colour: Colours::COLOUR_YELLOW,
                        background: Colours::COLOUR_GREY,
                        state: val == 1,
                        clickable: true,
                    });
                    let text = get_string(
                        STR_FACE_SETTING_TOGGLE,
                        [
                            Integer(facevar.name.base().into()),
                            Integer(
                                (if val == 1 { STR_FACE_YES } else { STR_FACE_NO })
                                    .base()
                                    .into(),
                            ),
                        ],
                    );
                    draw_string_in(tr, &text, text_style(TextColour::TC_WHITE));
                } else {
                    draw_arrow_buttons(ArrowButtons {
                        corner: Point {
                            x: br.left,
                            y: br.top,
                        },
                        button_colour: Colours::COLOUR_YELLOW,
                        state: if selected_var == u32::from(var) {
                            click_state
                        } else {
                            0
                        },
                        clickable_left: true,
                        clickable_right: true,
                    });
                    let text = get_string(
                        STR_FACE_SETTING_NUMERIC,
                        [
                            Integer(facevar.name.base().into()),
                            Integer(u64::from(val) + 1),
                            Integer(u64::from(facevar.valid_values)),
                        ],
                    );
                    draw_string_in(tr, &text, text_style(TextColour::TC_WHITE));
                }

                ir = ir.translate(0, line_height);
            }
        });
    }

    /// Handle a click on the style row (`WID_SCMF_STYLE`).
    fn click_style(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let btn_w = setting_button_size().width;
        let ir = w
            .core_widget(widget)
            .get_current_rect()
            .shrink_across(widget_dimensions().frametext, RectPadding::ZERO);
        let br = ir.with_width(btn_w.cast_signed(), rtl);

        let num_styles = get_num_company_manager_face_styles();
        self.selected_var.set(u32::MAX - 1);
        let half = btn_w / 2;
        let mut face = self.face.get();
        let style = face.style;
        if inside_bs(pt.x, br.left, half) {
            set_company_manager_face_style(
                &mut face,
                style.wrapping_add(num_styles).wrapping_sub(1) % num_styles,
            );
            self.face.set(face);
            self.click_state.set(1);
        } else if inside_bs(pt.x, br.left + half.cast_signed(), half) {
            set_company_manager_face_style(&mut face, style.wrapping_add(1) % num_styles);
            self.face.set(face);
            self.click_state.set(2);
        }

        self.update_data(w);
        w.set_timeout();
        w.set_dirty();
    }

    /// Handle a click on the face parts list (`WID_SCMF_PARTS`).
    fn click_parts(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let btn_w = setting_button_size().width;
        let ir = w
            .core_widget(widget)
            .get_current_rect()
            .shrink_across(widget_dimensions().frametext, RectPadding::ZERO);
        let br = ir.with_width(btn_w.cast_signed(), rtl);

        self.selected_var.set(u32::MAX);

        let var = self.face_vars.with(|face_vars| {
            w.scrollbar(WID_SCMF_PARTS_SCROLLBAR)
                .scrolled_item(face_vars.len(), pt.y, w, widget, 0, self.line_height.get())
                .map(|place| face_vars[place])
        });
        let Some(var) = var else { return };

        self.selected_var.set(u32::from(var));
        let mut face = self.face.get();
        let facevar = &get_company_manager_face_vars(face.style)[usize::from(var)];

        if facevar.r#type == FaceVarType::Toggle {
            if !inside_bs(pt.x, br.left, btn_w) {
                return;
            }
            facevar.change_bits(&mut face, 1);
            self.face.set(face);
            self.update_data(w);
        } else {
            let half = btn_w / 2;
            if inside_bs(pt.x, br.left, half) {
                facevar.change_bits(&mut face, -1);
                self.face.set(face);
                self.click_state.set(1);
            } else if inside_bs(pt.x, br.left + half.cast_signed(), half) {
                facevar.change_bits(&mut face, 1);
                self.face.set(face);
                self.click_state.set(2);
            } else {
                return;
            }
        }

        w.set_timeout();
        w.set_dirty();
    }
}

impl WindowHandler for SelectCompanyManagerFaceWindow {
    fn on_init(&self, _w: WindowRef) {
        let button_height = setting_button_size().height.cast_signed();
        self.line_height.set(
            button_height.max(get_height(FontSize::FS_NORMAL))
                + widget_dimensions().matrix.vertical().cast_signed(),
        );
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_SCMF_FACE => {
                size.size = maxdim(size.size, get_scaled_sprite_size(SPR_GRADIENT));
            }

            WID_SCMF_STYLE => {
                size.size.height = self.line_height.get().cast_unsigned();
            }

            WID_SCMF_PARTS => {
                let lh = self.line_height.get().cast_unsigned();
                size.fill.height = lh;
                size.resize.height = lh;
                size.size.width = Self::get_maximum_face_parts_width();
                size.size.height = lh * 5;
            }

            _ => {}
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_SCMF_FACE => {
                draw_company_manager_face(
                    &self.face.get(),
                    CompanyRef::from_id(window_company(w)).colour(),
                    r,
                );
            }

            WID_SCMF_STYLE => self.draw_style_widget(r),

            WID_SCMF_PARTS => self.draw_parts_widget(w, r),

            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            // Toggle size, advanced/simple face selection
            WID_SCMF_TOGGLE_LARGE_SMALL | WID_SCMF_TOGGLE_LARGE_SMALL_BUTTON => {
                let advanced = !self.advanced.get();
                self.advanced.set(advanced);
                Self::select_display_planes(w, advanced);
                w.re_init(0, 0, false);
            }

            // OK button
            WID_SCMF_ACCEPT => {
                let face = self.face.get();
                CmdSetCompanyManagerFace {
                    style: face.style,
                    bits: face.bits,
                }
                .post(STR_NULL, CommandCallback::NONE);
                w.close(0);
            }

            // Cancel button
            WID_SCMF_CANCEL => {
                w.close(0);
            }

            // Load button
            WID_SCMF_LOAD => {
                if let Some(cmf) = parse_company_manager_face_code(&company_manager_face()) {
                    self.face.set(cmf);
                }
                show_info_message(STR_FACE_LOAD_DONE);
                self.update_data(w);
                w.set_dirty();
            }

            // 'Company manager face number' button, view and/or set company manager face number
            WID_SCMF_FACECODE => {
                let code = format_company_manager_face_code(&self.face.get());
                show_query_string(
                    &code,
                    STR_FACE_FACECODE_CAPTION,
                    128,
                    w,
                    CharSetFilter::CS_ALPHANUMERAL,
                    QueryStringFlags::EMPTY,
                );
            }

            // Save button
            WID_SCMF_SAVE => {
                set_company_manager_face(&format_company_manager_face_code(&self.face.get()));
                show_info_message(STR_FACE_SAVE_DONE);
            }

            // Randomize face button
            WID_SCMF_RANDOM_NEW_FACE => {
                let mut face = self.face.get();
                randomise_company_manager_face_interactive(&mut face);
                self.face.set(face);
                self.update_data(w);
                w.set_dirty();
            }

            WID_SCMF_STYLE => self.click_style(w, pt, widget),

            WID_SCMF_PARTS => self.click_parts(w, pt, widget),

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        if let Some(wid) = w.widget(WID_SCMF_PARTS) {
            // Workaround for automatic widget sizing ignoring resize steps. Manually ensure parts
            // matrix is a multiple of its resize step. This trick only works here as the window
            // itself is not resizable.
            let resize_y = wid.resize_y();
            let min_y = (wid.current_y().wrapping_add(resize_y).wrapping_sub(1) / resize_y)
                .wrapping_mul(resize_y);
            if wid.update_vertical_size(min_y) {
                w.re_init(0, 0, false);
                return;
            }
        }

        w.scrollbar(WID_SCMF_PARTS_SCROLLBAR)
            .set_capacity_from_widget(w, WID_SCMF_PARTS, 0);
    }

    fn on_timeout(&self, w: WindowRef) {
        self.click_state.set(0);
        self.selected_var.set(u32::MAX);
        w.set_dirty();
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else { return };
        // Parse new company manager face number
        if let Some(cmf) = parse_company_manager_face_code(str) {
            self.face.set(cmf);
            show_info_message(STR_FACE_FACECODE_SET);
            self.update_data(w);
            w.set_dirty();
        } else {
            show_info_message(STR_FACE_FACECODE_ERR);
        }
    }
}

/// `_select_company_manager_face_desc`: company manager face selection window description.
pub(crate) static SELECT_COMPANY_MANAGER_FACE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_COMPANY_MANAGER_FACE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_SELECT_COMPANY_MANAGER_FACE_WIDGETS,
);

/// `DoSelectCompanyManagerFace`: open the simple/advanced company manager face selection window
/// for `parent` (the parent company window).
pub(crate) fn do_select_company_manager_face(parent: WindowRef) {
    let valid = u8::try_from(parent.window_number().base())
        .is_ok_and(|id| CompanyRef::is_valid_id(CompanyID::from_base(id)));
    if !valid {
        return;
    }

    if bring_window_to_front_by_id(WindowClass::WC_COMPANY_MANAGER_FACE, parent.window_number())
        .is_some()
    {
        return;
    }
    SelectCompanyManagerFaceWindow::open(parent);
}

/// `DoSelectCompanyManagerFace`, for `company_gui.cpp` until #1515 PR 4.
///
/// # Safety
/// `parent` is a live `Window`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_do_select_company_manager_face(parent: *mut WindowRecord) {
    do_select_company_manager_face(WindowRef::new(parent));
}
