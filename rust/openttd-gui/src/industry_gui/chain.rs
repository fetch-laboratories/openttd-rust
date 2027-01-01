/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The industry chain window (`industry_cargoes`).
//!
//! # Safety
//! The static of this module is read and written on the thread that holds the game state alone, by
//! one load or store each.

use crate::dropdown::show_drop_down_list;
use crate::misc_gui::gui_show_tooltips;
use crate::smallmap_gui::show_small_map;
use openttd_core::bitmath_func::{has_bit, set_bit16};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::{CargoType, is_valid_cargo_type};
use openttd_kernels::cargotype::{
    CargoSpecRef, TownProductionEffect, iterate as iterate_cargo_specs,
};
use openttd_kernels::gfx_type::{Colours, FontSize, PixelColour, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    Dimension, DropDownList, DropDownOptions, Fill, GameState, IndustrySpecRef, NWidgetPart,
    PAL_NONE, PC_BLACK, PC_YELLOW, Point, Rect, RustWindowDesc, TextStyle, TooltipCloseCondition,
    WidgetID, WidgetSize, WidgetType, WindowCell, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, bring_window_to_front_by_id, cargo_spec_get,
    cargo_type_comparator, draw_rect_outline, draw_string, fill_draw_pixel_info,
    find_window_by_class, get_encoded_string, get_height, get_largest_cargo_icon_size, get_string,
    get_string_id_bounding_box, gfx_draw_line, gfx_fill_rect, invalidate_window_classes_data,
    iterate_sorted_standard_cargo_specs, make_drop_down_list_icon_item,
    make_drop_down_list_string_item, maxdim, new_window, reset_displayed_industries,
    scale_gui_trad, set_displayed_industry, settings_game, snd_click_beep, sorted_industry_types,
    std_sort, widget_dimensions, with_cur_dpi,
};
use openttd_kernels::house::{HouseSpecRef, get_climate_mask_for_landscape};
use openttd_kernels::industry_type::{INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS, IndustryType};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::{native_assert, not_reached};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_INDUSTRY_CARGOES_CARGO_CAPTION, STR_INDUSTRY_CARGOES_CARGO_TOOLTIP,
    STR_INDUSTRY_CARGOES_CUSTOMERS, STR_INDUSTRY_CARGOES_HOUSES,
    STR_INDUSTRY_CARGOES_INDUSTRY_CAPTION, STR_INDUSTRY_CARGOES_INDUSTRY_TOOLTIP,
    STR_INDUSTRY_CARGOES_NOTIFY_SMALLMAP, STR_INDUSTRY_CARGOES_NOTIFY_SMALLMAP_TOOLTIP,
    STR_INDUSTRY_CARGOES_PRODUCERS, STR_INDUSTRY_CARGOES_SELECT_CARGO,
    STR_INDUSTRY_CARGOES_SELECT_CARGO_TOOLTIP, STR_INDUSTRY_CARGOES_SELECT_INDUSTRY,
    STR_INDUSTRY_CARGOES_SELECT_INDUSTRY_TOOLTIP,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_resize, set_scrollbar,
    set_string_tip,
};
use openttd_kernels::widgets::{
    WID_IC_CAPTION, WID_IC_CARGO_DROPDOWN, WID_IC_IND_DROPDOWN, WID_IC_NOTIFY, WID_IC_PANEL,
    WID_IC_SCROLLBAR,
};
use std::cell::Cell;

/// Widgets of the industry cargoes window (`_nested_industry_cargoes_widgets`).
#[rustfmt::skip]
const NESTED_INDUSTRY_CARGOES_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_IC_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_IC_PANEL), set_resize(1, 10), set_scrollbar(WID_IC_SCROLLBAR), end_container(),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_IC_SCROLLBAR),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_IC_NOTIFY),
            set_string_tip(STR_INDUSTRY_CARGOES_NOTIFY_SMALLMAP, STR_INDUSTRY_CARGOES_NOTIFY_SMALLMAP_TOOLTIP),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN), set_fill(1, 0), set_resize(0, 0), end_container(),
        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_BROWN, WID_IC_IND_DROPDOWN), set_fill(0, 0), set_resize(0, 0),
                set_string_tip(STR_INDUSTRY_CARGOES_SELECT_INDUSTRY, STR_INDUSTRY_CARGOES_SELECT_INDUSTRY_TOOLTIP),
        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_BROWN, WID_IC_CARGO_DROPDOWN), set_fill(0, 0), set_resize(0, 0),
                set_string_tip(STR_INDUSTRY_CARGOES_SELECT_CARGO, STR_INDUSTRY_CARGOES_SELECT_CARGO_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
    end_container(),
];

/// Window description for the industry cargoes window (`_industry_cargoes_desc`).
pub(crate) static INDUSTRY_CARGOES_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "industry_cargoes",
    (300, 210),
    WindowClass::WC_INDUSTRY_CARGOES,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_INDUSTRY_CARGOES_WIDGETS,
);

/// `CargoesFieldType`: available types of field.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct CargoesFieldType(u8);
impl CargoesFieldType {
    /// Empty field.
    const CFT_EMPTY: Self = Self(0);
    /// Empty small field (for the header).
    const CFT_SMALL_EMPTY: Self = Self(1);
    /// Display industry.
    const CFT_INDUSTRY: Self = Self(2);
    /// Display cargo connections.
    const CFT_CARGO: Self = Self(3);
    /// Display cargo labels.
    const CFT_CARGO_LABEL: Self = Self(4);
    /// Header text.
    const CFT_HEADER: Self = Self(5);
}

/// `MAX_CARGOES`: maximum number of cargoes carried in a `CFT_CARGO` field in [`CargoesField`].
const MAX_CARGOES: usize = 16;
const MAX_CARGOES_U8: u8 = 16;

/// `Cargoes`: bitmask of horizontal cargo connections in a [`CargoesField`].
type Cargoes = u16;
const _: usize = Cargoes::BITS as usize - MAX_CARGOES;
const _: usize = MAX_CARGOES - INDUSTRY_NUM_OUTPUTS;
const _: usize = MAX_CARGOES - INDUSTRY_NUM_INPUTS;

/// `NUM_INDUSTRYTYPES` as `u32`, matching `IndustryCargoesWindow::ind_cargo`.
const NUM_INDUSTRYTYPES_U32: u32 = IndustryType::NUM_INDUSTRYTYPES.base() as u32;

/// Zero-initialized `Dimension`.
const EMPTY_DIM: Dimension = Dimension {
    width: 0,
    height: 0,
};

/// The twelve static layout metrics of [`CargoesField`].
#[derive(Clone, Copy)]
struct CargoesFieldMetrics {
    /// Amount of space between two industries in a column.
    vert_inter_industry_space: i32,
    /// Distance of the industry legend colour from the edge of the industry box.
    blob_distance: i32,
    /// Dimension of the legend blob.
    legend: Dimension,
    /// Dimensions of border between cargo lines and industry boxes.
    cargo_border: Dimension,
    /// Dimensions of cargo lines.
    cargo_line: Dimension,
    /// Dimensions of space between cargo lines.
    cargo_space: Dimension,
    /// Dimensions of cargo stub (unconnected cargo line).
    cargo_stub: Dimension,
    /// Height of the header row.
    small_height: i32,
    /// Height of the non-header rows.
    normal_height: i32,
    /// Width of a cargo field.
    cargo_field_width: i32,
    /// Width of an industry field.
    industry_width: i32,
    /// Largest number of cargoes actually on any industry.
    max_cargoes: u32,
}

impl CargoesFieldMetrics {
    const ZERO: Self = Self {
        vert_inter_industry_space: 0,
        blob_distance: 0,
        legend: EMPTY_DIM,
        cargo_border: EMPTY_DIM,
        cargo_line: EMPTY_DIM,
        cargo_space: EMPTY_DIM,
        cargo_stub: EMPTY_DIM,
        small_height: 0,
        normal_height: 0,
        cargo_field_width: 0,
        industry_width: 0,
        max_cargoes: 0,
    };
}

/// Process-wide storage for [`CargoesField`]'s twelve static layout metrics.
static CARGOES_FIELD_METRICS: GameState<Cell<CargoesFieldMetrics>> =
    GameState::new(Cell::new(CargoesFieldMetrics::ZERO));

/// Process-wide [`CargoesField`] layout metrics.
#[expect(unsafe_code, reason = "names the static of the module")]
fn cargoes_field_metrics() -> &'static Cell<CargoesFieldMetrics> {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*CARGOES_FIELD_METRICS.get() }
}

/// Industry data (for `CFT_INDUSTRY`).
#[derive(Clone, Copy)]
struct IndustryFieldData {
    /// Industry type (`NUM_INDUSTRYTYPES` means 'houses').
    ind_type: IndustryType,
    /// Cargoes produced but not used in this figure.
    other_produced: [CargoType; MAX_CARGOES],
    /// Cargoes accepted but not used in this figure.
    other_accepted: [CargoType; MAX_CARGOES],
}

/// Cargo data (for `CFT_CARGO`).
#[derive(Clone, Copy)]
struct CargoFieldData {
    /// Cargoes running from top to bottom (cargo type or `INVALID_CARGO`).
    vertical_cargoes: [CargoType; MAX_CARGOES],
    /// Cargoes in `vertical_cargoes` entering from the left.
    supp_cargoes: Cargoes,
    /// Cargoes in `vertical_cargoes` leaving to the right.
    cust_cargoes: Cargoes,
    /// Number of cargoes.
    num_cargoes: u8,
    /// Stop at the top of the vertical cargoes.
    top_end: bool,
    /// Stop at the bottom of the vertical cargoes.
    bottom_end: bool,
}

/// Label data (for `CFT_CARGO_LABEL`).
#[derive(Clone, Copy)]
struct CargoLabelFieldData {
    /// Cargoes to display (or `INVALID_CARGO`).
    cargoes: [CargoType; MAX_CARGOES],
    /// Align all cargo texts to the left (else align to the right).
    left_align: bool,
}

/// Rust-only payload accompanying [`CargoesField::r#type`].
#[derive(Clone, Copy)]
enum CargoesFieldData {
    Empty,
    Industry(IndustryFieldData),
    Cargo(CargoFieldData),
    CargoLabel(CargoLabelFieldData),
    Header(StringID),
}

/// `CargoesField::cargo_border.height + (GetCharacterHeight(FS_NORMAL) - CargoesField::cargo_line.height) / 2`,
/// preserving C++'s unsigned subtraction and division when `char_height < cargo_line.height`.
const fn cargo_row_vertical_offset(
    char_height: i32,
    cargo_border_height: u32,
    cargo_line_height: u32,
) -> i32 {
    let half = char_height.cast_unsigned().wrapping_sub(cargo_line_height) / 2;
    cargo_border_height.wrapping_add(half).cast_signed()
}

/// `CargoesField`: data about a single field in the [`IndustryCargoesWindow`] panel.
#[derive(Clone, Copy)]
struct CargoesField {
    /// Type of field.
    r#type: CargoesFieldType,
    /// Data for each type.
    data: CargoesFieldData,
}

impl CargoesField {
    /// Line colour of the industry type box.
    const INDUSTRY_LINE_COLOUR: PixelColour = PC_YELLOW;
    /// Line colour around the cargo.
    const CARGO_LINE_COLOUR: PixelColour = PC_YELLOW;

    /// A default empty field (`CFT_EMPTY`).
    const EMPTY: Self = Self {
        r#type: CargoesFieldType::CFT_EMPTY,
        data: CargoesFieldData::Empty,
    };

    /// Cargo payload reference.
    fn cargo(&self) -> &CargoFieldData {
        match &self.data {
            CargoesFieldData::Cargo(cargo) => Some(cargo),
            _ => None,
        }
        .expect("CargoesField tag matches payload")
    }

    /// Mutable cargo payload reference.
    fn cargo_mut(&mut self) -> &mut CargoFieldData {
        match &mut self.data {
            CargoesFieldData::Cargo(cargo) => Some(cargo),
            _ => None,
        }
        .expect("CargoesField tag matches payload")
    }

    /// Industry payload reference.
    fn industry(&self) -> &IndustryFieldData {
        match &self.data {
            CargoesFieldData::Industry(industry) => Some(industry),
            _ => None,
        }
        .expect("CargoesField tag matches payload")
    }

    /// Mutable industry payload reference.
    fn industry_mut(&mut self) -> &mut IndustryFieldData {
        match &mut self.data {
            CargoesFieldData::Industry(industry) => Some(industry),
            _ => None,
        }
        .expect("CargoesField tag matches payload")
    }

    /// Cargo label payload reference.
    fn cargo_label(&self) -> &CargoLabelFieldData {
        match &self.data {
            CargoesFieldData::CargoLabel(label) => Some(label),
            _ => None,
        }
        .expect("CargoesField tag matches payload")
    }

    /// `MakeEmpty`: make one of the empty fields (`CFT_EMPTY` or `CFT_SMALL_EMPTY`).
    fn make_empty(&mut self, field_type: CargoesFieldType) {
        self.r#type = field_type;
        self.data = CargoesFieldData::Empty;
    }

    /// `MakeIndustry`: make an industry type field (`NUM_INDUSTRYTYPES` means 'houses').
    /// `other_accepted` and `other_produced` should be filled later.
    fn make_industry(&mut self, ind_type: IndustryType) {
        self.r#type = CargoesFieldType::CFT_INDUSTRY;
        self.data = CargoesFieldData::Industry(IndustryFieldData {
            ind_type,
            other_produced: [CargoType::INVALID_CARGO; MAX_CARGOES],
            other_accepted: [CargoType::INVALID_CARGO; MAX_CARGOES],
        });
    }

    /// `ConnectCargo`: connect a cargo from an industry to the `CFT_CARGO` column.
    /// `producer` is true if the cargo is produced, false if accepted.
    /// Returns the horizontal connection index, or `None` if not accepted at all.
    fn connect_cargo(&mut self, cargo: CargoType, producer: bool) -> Option<usize> {
        native_assert!(self.r#type == CargoesFieldType::CFT_CARGO);
        let field = self.cargo_mut();
        if !is_valid_cargo_type(cargo) {
            return None;
        }

        /* Find the vertical cargo column carrying the cargo. */
        let mut column = None;
        for i in 0..field.num_cargoes {
            if cargo == field.vertical_cargoes[usize::from(i)] {
                column = Some(i);
                break;
            }
        }
        let column = column?;

        if producer {
            native_assert!(!has_bit(field.supp_cargoes, column));
            set_bit16(&mut field.supp_cargoes, column);
        } else {
            native_assert!(!has_bit(field.cust_cargoes, column));
            set_bit16(&mut field.cust_cargoes, column);
        }
        Some(usize::from(column))
    }

    /// `HasConnection`: does this `CFT_CARGO` field have a horizontal connection?
    fn has_connection(&self) -> bool {
        native_assert!(self.r#type == CargoesFieldType::CFT_CARGO);
        let field = self.cargo();
        field.supp_cargoes != 0 || field.cust_cargoes != 0
    }

    /// `MakeCargo`: make a piece of cargo column (`cargoes` may contain `INVALID_CARGO`).
    /// `supp_cargoes` and `cust_cargoes` should be filled in later.
    fn make_cargo(&mut self, cargoes: &[CargoType]) {
        self.r#type = CargoesFieldType::CFT_CARGO;
        native_assert!(cargoes.len() <= MAX_CARGOES);
        let mut vertical_cargoes = [CargoType::INVALID_CARGO; MAX_CARGOES];
        let mut num_cargoes = 0u8;
        for &c in cargoes {
            if is_valid_cargo_type(c) {
                vertical_cargoes[usize::from(num_cargoes)] = c;
                num_cargoes += 1;
            }
        }
        std_sort(
            &mut vertical_cargoes[..usize::from(num_cargoes)],
            |&lhs, &rhs| cargo_type_comparator(lhs, rhs).is_lt(),
        );
        self.data = CargoesFieldData::Cargo(CargoFieldData {
            vertical_cargoes,
            supp_cargoes: 0,
            cust_cargoes: 0,
            num_cargoes,
            top_end: false,
            bottom_end: false,
        });
    }

    /// `MakeCargoLabel`: make a field displaying cargo type names (`cargoes` may contain
    /// `INVALID_CARGO`). `left_align` aligns texts to the left (else to the right).
    fn make_cargo_label(&mut self, cargoes: &[CargoType], left_align: bool) {
        self.r#type = CargoesFieldType::CFT_CARGO_LABEL;
        native_assert!(cargoes.len() <= MAX_CARGOES);
        let mut dst = [CargoType::INVALID_CARGO; MAX_CARGOES];
        dst[..cargoes.len()].copy_from_slice(cargoes);
        self.data = CargoesFieldData::CargoLabel(CargoLabelFieldData {
            cargoes: dst,
            left_align,
        });
    }

    /// `MakeHeader`: make a header above an industry column.
    fn make_header(&mut self, textid: StringID) {
        self.r#type = CargoesFieldType::CFT_HEADER;
        self.data = CargoesFieldData::Header(textid);
    }

    /// `GetCargoBase`: for a `CFT_CARGO`, compute the left position of the left-most vertical
    /// cargo connection.
    fn get_cargo_base(&self, xpos: i32, m: &CargoesFieldMetrics) -> i32 {
        native_assert!(self.r#type == CargoesFieldType::CFT_CARGO);
        let n = u32::from(self.cargo().num_cargoes);
        // Original C++ mixes `uint` (`Dimension::width`) with `int n`: when `n == 0`,
        // `n - 1` wraps to `UINT_MAX` and the sum divides by 2 as `uint`.
        let total = m
            .cargo_line
            .width
            .wrapping_mul(n)
            .wrapping_add(m.cargo_space.width.wrapping_mul(n.wrapping_sub(1)));
        xpos.wrapping_add(m.cargo_field_width / 2)
            .wrapping_sub((total / 2).cast_signed())
    }

    /// `Draw`: draw the field at (`xpos`, `ypos`).
    fn draw(&self, xpos: i32, mut ypos: i32, m: &CargoesFieldMetrics) {
        match self.r#type {
            CargoesFieldType::CFT_EMPTY | CargoesFieldType::CFT_SMALL_EMPTY => {}

            CargoesFieldType::CFT_HEADER => {
                let CargoesFieldData::Header(header) = self.data else {
                    not_reached();
                };
                ypos += (m.small_height - get_height(FontSize::FS_NORMAL)) / 2;
                let text = get_string(header, []);
                draw_string(
                    xpos,
                    xpos + m.industry_width,
                    ypos,
                    &text,
                    TextStyle {
                        colour: TextColour::TC_WHITE,
                        align: StringAlignment::SA_HOR_CENTER,
                        ..TextStyle::DEFAULT
                    },
                );
            }

            CargoesFieldType::CFT_INDUSTRY => self.draw_industry(xpos, ypos, m),

            CargoesFieldType::CFT_CARGO => self.draw_cargo(xpos, ypos, m),

            CargoesFieldType::CFT_CARGO_LABEL => {
                let label = self.cargo_label();
                let wd = widget_dimensions();
                ypos += m.cargo_border.height.cast_signed() + m.vert_inter_industry_space / 2;
                let align = if label.left_align {
                    StringAlignment::SA_LEFT
                } else {
                    StringAlignment::SA_RIGHT
                };
                for &cargo_type in &label.cargoes {
                    if is_valid_cargo_type(cargo_type) {
                        let csp = cargo_spec_get(cargo_type);
                        let text = get_string(csp.name(), []);
                        draw_string(
                            xpos + i32::from(wd.framerect.left),
                            xpos + m.industry_width - 1 - i32::from(wd.framerect.right),
                            ypos,
                            &text,
                            TextStyle {
                                colour: TextColour::TC_WHITE,
                                align,
                                ..TextStyle::DEFAULT
                            },
                        );
                    }
                    ypos += get_height(FontSize::FS_NORMAL) + m.cargo_space.height.cast_signed();
                }
            }

            _ => not_reached(),
        }
    }

    /// `CFT_INDUSTRY` branch of `CargoesField::Draw`.
    fn draw_industry(&self, xpos: i32, mut ypos: i32, m: &CargoesFieldMetrics) {
        let ind = self.industry();
        let ypos1 = ypos + m.vert_inter_industry_space / 2;
        let ypos2 = ypos + m.normal_height - 1 - m.vert_inter_industry_space / 2;
        let xpos2 = xpos + m.industry_width - 1;
        draw_rect_outline(
            Rect {
                left: xpos,
                top: ypos1,
                right: xpos2,
                bottom: ypos2,
            },
            Self::INDUSTRY_LINE_COLOUR,
            1,
            0,
        );
        ypos += (m.normal_height - get_height(FontSize::FS_NORMAL)) / 2;
        if ind.ind_type < IndustryType::NUM_INDUSTRYTYPES {
            let indsp = IndustrySpecRef::get(ind.ind_type);
            let name = get_string(indsp.name(), []);
            draw_string(
                xpos,
                xpos2,
                ypos,
                &name,
                TextStyle {
                    colour: TextColour::TC_WHITE,
                    align: StringAlignment::SA_HOR_CENTER,
                    ..TextStyle::DEFAULT
                },
            );

            /* Draw the industry legend. */
            let (blob_left, blob_right) = if current_text_dir() == TextDirection::TD_RTL {
                let blob_right = xpos2 - m.blob_distance;
                (blob_right - m.legend.width.cast_signed(), blob_right)
            } else {
                let blob_left = xpos + m.blob_distance;
                (blob_left, blob_left + m.legend.width.cast_signed())
            };
            let blob_top = ypos2 - m.blob_distance - m.legend.height.cast_signed();
            let blob_bottom = ypos2 - m.blob_distance;
            gfx_fill_rect(
                Rect {
                    left: blob_left,
                    top: blob_top,
                    right: blob_right,
                    bottom: blob_bottom,
                },
                Fill::Opaque(PC_BLACK),
            ); // Border
            gfx_fill_rect(
                Rect {
                    left: blob_left + 1,
                    top: blob_top + 1,
                    right: blob_right - 1,
                    bottom: blob_bottom - 1,
                },
                Fill::Opaque(PixelColour {
                    p: indsp.map_colour(),
                }),
            );
        } else {
            let text = get_string(STR_INDUSTRY_CARGOES_HOUSES, []);
            draw_string(
                xpos,
                xpos2,
                ypos,
                &text,
                TextStyle {
                    align: StringAlignment::SA_HOR_CENTER,
                    ..TextStyle::DEFAULT
                },
            );
        }

        Self::draw_industry_stubs(ind, xpos, ypos1, m);
    }

    /// Draw the unconnected `other_produced` / `other_accepted` cargo stubs beside an industry box.
    fn draw_industry_stubs(
        ind: &IndustryFieldData,
        xpos: i32,
        mut ypos1: i32,
        m: &CargoesFieldMetrics,
    ) {
        /* Draw the other_produced/other_accepted cargoes. */
        let (other_right, other_left) = if current_text_dir() == TextDirection::TD_RTL {
            (&ind.other_accepted[..], &ind.other_produced[..])
        } else {
            (&ind.other_produced[..], &ind.other_accepted[..])
        };
        let line_h = m.cargo_line.height.cast_signed();
        let stub_w = m.cargo_stub.width.cast_signed();
        let char_h = get_height(FontSize::FS_NORMAL);
        ypos1 = ypos1.wrapping_add(cargo_row_vertical_offset(
            char_h,
            m.cargo_border.height,
            m.cargo_line.height,
        ));
        for i in 0..m.max_cargoes as usize {
            if is_valid_cargo_type(other_right[i]) {
                let csp = cargo_spec_get(other_right[i]);
                let xp = xpos + m.industry_width + stub_w;
                Self::draw_hor_connection(xpos + m.industry_width, xp - 1, ypos1, csp, m);
                gfx_draw_line(
                    xp,
                    ypos1,
                    xp,
                    ypos1.wrapping_add(line_h - 1),
                    Self::CARGO_LINE_COLOUR,
                    1,
                    0,
                );
            }
            if is_valid_cargo_type(other_left[i]) {
                let csp = cargo_spec_get(other_left[i]);
                let xp = xpos - stub_w;
                Self::draw_hor_connection(xp + 1, xpos - 1, ypos1, csp, m);
                gfx_draw_line(
                    xp,
                    ypos1,
                    xp,
                    ypos1.wrapping_add(line_h - 1),
                    Self::CARGO_LINE_COLOUR,
                    1,
                    0,
                );
            }
            ypos1 = ypos1.wrapping_add(char_h.wrapping_add(m.cargo_space.height.cast_signed()));
        }
    }

    /// `CFT_CARGO` branch of `CargoesField::Draw`.
    fn draw_cargo(&self, xpos: i32, ypos: i32, m: &CargoesFieldMetrics) {
        let cargo = self.cargo();
        let cargo_base = self.get_cargo_base(xpos, m);
        let top = ypos
            + if cargo.top_end {
                m.vert_inter_industry_space / 2 + 1
            } else {
                0
            };
        let bot =
            ypos - if cargo.bottom_end {
                m.vert_inter_industry_space / 2 + 1
            } else {
                0
            } + m.normal_height
                - 1;
        let line_w = m.cargo_line.width.cast_signed();
        let space_w = m.cargo_space.width.cast_signed();
        let mut colpos = cargo_base;
        for i in 0..usize::from(cargo.num_cargoes) {
            if cargo.top_end {
                gfx_draw_line(
                    colpos,
                    top - 1,
                    colpos + line_w - 1,
                    top - 1,
                    Self::CARGO_LINE_COLOUR,
                    1,
                    0,
                );
            }
            if cargo.bottom_end {
                gfx_draw_line(
                    colpos,
                    bot + 1,
                    colpos + line_w - 1,
                    bot + 1,
                    Self::CARGO_LINE_COLOUR,
                    1,
                    0,
                );
            }
            gfx_draw_line(colpos, top, colpos, bot, Self::CARGO_LINE_COLOUR, 1, 0);
            colpos += 1;
            let csp = cargo_spec_get(cargo.vertical_cargoes[i]);
            gfx_fill_rect(
                Rect {
                    left: colpos,
                    top,
                    right: colpos + line_w - 2,
                    bottom: bot,
                },
                Fill::Opaque(csp.legend_colour()),
            );
            colpos += line_w - 2;
            gfx_draw_line(colpos, top, colpos, bot, Self::CARGO_LINE_COLOUR, 1, 0);
            colpos += 1 + space_w;
        }

        Self::draw_cargo_horizontal_connections(cargo, xpos, ypos, cargo_base, m);
    }

    /// Draw horizontal cargo connections in a `CFT_CARGO` field.
    fn draw_cargo_horizontal_connections(
        cargo: &CargoFieldData,
        xpos: i32,
        mut ypos: i32,
        cargo_base: i32,
        m: &CargoesFieldMetrics,
    ) {
        let line_w = m.cargo_line.width.cast_signed();
        let space_w = m.cargo_space.width.cast_signed();
        let (hor_left, hor_right) = if current_text_dir() == TextDirection::TD_RTL {
            (cargo.cust_cargoes, cargo.supp_cargoes)
        } else {
            (cargo.supp_cargoes, cargo.cust_cargoes)
        };
        let char_h = get_height(FontSize::FS_NORMAL);
        ypos = ypos
            .wrapping_add(m.vert_inter_industry_space / 2)
            .wrapping_add(cargo_row_vertical_offset(
                char_h,
                m.cargo_border.height,
                m.cargo_line.height,
            ));
        for bit in 0..MAX_CARGOES_U8 {
            let i = usize::from(bit);
            if has_bit(hor_left, bit) {
                let mut col = i32::from(bit);
                let mut dx = 0;
                let csp = cargo_spec_get(cargo.vertical_cargoes[i]);
                while col > 0 {
                    let lf = cargo_base + col * line_w + (col - 1) * space_w;
                    Self::draw_hor_connection(lf, lf + space_w - dx, ypos, csp, m);
                    dx = 1;
                    col -= 1;
                }
                Self::draw_hor_connection(xpos, cargo_base - dx, ypos, csp, m);
            }
            if has_bit(hor_right, bit) {
                let mut col = i32::from(bit);
                let mut dx = 0;
                let csp = cargo_spec_get(cargo.vertical_cargoes[i]);
                while col < i32::from(cargo.num_cargoes) - 1 {
                    let lf = cargo_base + (col + 1) * line_w + col * space_w;
                    Self::draw_hor_connection(lf + dx - 1, lf + space_w - 1, ypos, csp, m);
                    dx = 1;
                    col += 1;
                }
                Self::draw_hor_connection(
                    cargo_base + col * space_w + (col + 1) * line_w - 1 + dx,
                    xpos + m.cargo_field_width - 1,
                    ypos,
                    csp,
                    m,
                );
            }
            ypos = ypos.wrapping_add(char_h.wrapping_add(m.cargo_space.height.cast_signed()));
        }
    }

    /// `CargoClickedAt`: decide which cargo was clicked at in a `CFT_CARGO` field.
    /// `left` and `right` are the left and right industry neighbours if available.
    fn cargo_clicked_at(
        &self,
        left: Option<&Self>,
        right: Option<&Self>,
        pt: Point,
        m: &CargoesFieldMetrics,
    ) -> CargoType {
        native_assert!(self.r#type == CargoesFieldType::CFT_CARGO);
        let cargo = self.cargo();

        /* Vertical matching. */
        let mut cpos = self.get_cargo_base(0, m);
        let line_w = m.cargo_line.width.cast_signed();
        let space_w = m.cargo_space.width.cast_signed();
        let mut col = 0usize;
        while col < usize::from(cargo.num_cargoes) {
            if pt.x < cpos {
                break;
            }
            if pt.x < cpos.wrapping_add(line_w) {
                return cargo.vertical_cargoes[col];
            }
            cpos = cpos.wrapping_add(line_w + space_w);
            col += 1;
        }
        /* col = 0 -> left of first col, 1 -> left of 2nd col, ... cargo.num_cargoes right of last-col. */

        let line_h = m.cargo_line.height.cast_signed();
        let char_h = get_height(FontSize::FS_NORMAL);
        let mut vpos = (m.vert_inter_industry_space / 2).wrapping_add(cargo_row_vertical_offset(
            char_h,
            m.cargo_border.height,
            m.cargo_line.height,
        ));
        let mut row = 0u8;
        while row < MAX_CARGOES_U8 {
            if pt.y < vpos {
                return CargoType::INVALID_CARGO;
            }
            if pt.y < vpos.wrapping_add(line_h) {
                break;
            }
            vpos = vpos.wrapping_add(char_h.wrapping_add(m.cargo_space.height.cast_signed()));
            row += 1;
        }
        if row == MAX_CARGOES_U8 {
            return CargoType::INVALID_CARGO;
        }

        let row_bit = row;
        let row = usize::from(row);
        /* row = 0 -> at first horizontal row, row = 1 -> second horizontal row, 2 = 3rd horizontal row. */
        if col == 0 {
            if has_bit(cargo.supp_cargoes, row_bit) {
                return cargo.vertical_cargoes[row];
            }
            if let Some(left) = left {
                if left.r#type == CargoesFieldType::CFT_INDUSTRY {
                    return left.industry().other_produced[row];
                }
                if left.r#type == CargoesFieldType::CFT_CARGO_LABEL
                    && !left.cargo_label().left_align
                {
                    return left.cargo_label().cargoes[row];
                }
            }
            return CargoType::INVALID_CARGO;
        }
        if col == usize::from(cargo.num_cargoes) {
            if has_bit(cargo.cust_cargoes, row_bit) {
                return cargo.vertical_cargoes[row];
            }
            if let Some(right) = right {
                if right.r#type == CargoesFieldType::CFT_INDUSTRY {
                    return right.industry().other_accepted[row];
                }
                if right.r#type == CargoesFieldType::CFT_CARGO_LABEL
                    && right.cargo_label().left_align
                {
                    return right.cargo_label().cargoes[row];
                }
            }
            return CargoType::INVALID_CARGO;
        }
        if row >= col {
            /* Clicked somewhere in-between vertical cargo connection.
             * Since the horizontal connection is made in the same order as the vertical list, the above condition
             * ensures we are left-below the main diagonal, thus at the supplying side.
             */
            if has_bit(cargo.supp_cargoes, row_bit) {
                return cargo.vertical_cargoes[row];
            }
            return CargoType::INVALID_CARGO;
        }
        /* Clicked at a customer connection. */
        if has_bit(cargo.cust_cargoes, row_bit) {
            return cargo.vertical_cargoes[row];
        }
        CargoType::INVALID_CARGO
    }

    /// `CargoLabelClickedAt`: decide what cargo the user clicked in the cargo label field.
    fn cargo_label_clicked_at(&self, pt: Point, m: &CargoesFieldMetrics) -> CargoType {
        native_assert!(self.r#type == CargoesFieldType::CFT_CARGO_LABEL);
        let label = self.cargo_label();

        let mut vpos = m.vert_inter_industry_space / 2 + m.cargo_border.height.cast_signed();
        let mut row = 0usize;
        while row < MAX_CARGOES {
            if pt.y < vpos {
                return CargoType::INVALID_CARGO;
            }
            if pt.y < vpos + get_height(FontSize::FS_NORMAL) {
                break;
            }
            vpos += get_height(FontSize::FS_NORMAL) + m.cargo_space.height.cast_signed();
            row += 1;
        }
        if row == MAX_CARGOES {
            return CargoType::INVALID_CARGO;
        }
        label.cargoes[row]
    }

    /// `DrawHorConnection`: draw a horizontal cargo connection.
    fn draw_hor_connection(
        left: i32,
        right: i32,
        top: i32,
        csp: CargoSpecRef,
        m: &CargoesFieldMetrics,
    ) {
        let line_h = m.cargo_line.height.cast_signed();
        gfx_draw_line(left, top, right, top, Self::CARGO_LINE_COLOUR, 1, 0);
        gfx_fill_rect(
            Rect {
                left,
                top: top.wrapping_add(1),
                right,
                bottom: top.wrapping_add(line_h - 2),
            },
            Fill::Opaque(csp.legend_colour()),
        );
        gfx_draw_line(
            left,
            top.wrapping_add(line_h - 1),
            right,
            top.wrapping_add(line_h - 1),
            Self::CARGO_LINE_COLOUR,
            1,
            0,
        );
    }
}

/// `CargoesRow`: a single row of [`CargoesField`].
struct CargoesRow {
    /// One row of fields.
    columns: [CargoesField; 5],
}

impl CargoesRow {
    const EMPTY: Self = Self {
        columns: [CargoesField::EMPTY; 5],
    };

    /// `ConnectIndustryProduced`: connect industry production cargoes to the cargo column after it.
    fn connect_industry_produced(&mut self, column: usize, max_cargoes: usize) {
        let (left_cols, right_cols) = self.columns.split_at_mut(column + 1);
        let ind_fld = &mut left_cols[column];
        let cargo_fld = &mut right_cols[0];
        native_assert!(
            ind_fld.r#type == CargoesFieldType::CFT_INDUSTRY
                && cargo_fld.r#type == CargoesFieldType::CFT_CARGO
        );

        let ind = ind_fld.industry_mut();
        ind.other_produced.fill(CargoType::INVALID_CARGO);

        if ind.ind_type < IndustryType::NUM_INDUSTRYTYPES {
            let mut others = [CargoType::INVALID_CARGO; MAX_CARGOES]; // Produced cargoes not carried in the cargo column.
            let mut other_count = 0usize;

            let indsp = IndustrySpecRef::get(ind.ind_type);
            let produced = indsp.produced_cargoes();
            native_assert!(max_cargoes <= produced.len());
            for &cargo in &produced[..max_cargoes] {
                if cargo_fld.connect_cargo(cargo, true).is_none() {
                    others[other_count] = cargo;
                    other_count += 1;
                }
            }

            /* Allocate other cargoes in the empty holes of the horizontal cargo connections. */
            let supp_cargoes = cargo_fld.cargo().supp_cargoes;
            for bit in 0..MAX_CARGOES_U8 {
                let i = usize::from(bit);
                if i >= max_cargoes || other_count == 0 {
                    break;
                }
                if has_bit(supp_cargoes, bit) {
                    other_count -= 1;
                    ind.other_produced[i] = others[other_count];
                }
            }
        } else {
            /* Houses only display cargo that towns produce. */
            let (vertical_cargoes, num_cargoes) = {
                let c = cargo_fld.cargo();
                (c.vertical_cargoes, usize::from(c.num_cargoes))
            };
            for &cargo_type in &vertical_cargoes[..num_cargoes] {
                let tpe = cargo_spec_get(cargo_type).town_production_effect();
                if tpe == TownProductionEffect::TPE_PASSENGERS
                    || tpe == TownProductionEffect::TPE_MAIL
                {
                    cargo_fld.connect_cargo(cargo_type, true);
                }
            }
        }
    }

    /// `MakeCargoLabel`: construct a `CFT_CARGO_LABEL` field (`accepting` displays accepted cargo;
    /// otherwise displays produced cargo).
    fn make_cargo_label(&mut self, column: usize, accepting: bool) {
        let mut cargoes = [CargoType::INVALID_CARGO; MAX_CARGOES];
        let cargo_col = if accepting { column - 1 } else { column + 1 };

        native_assert!(
            self.columns[cargo_col].r#type == CargoesFieldType::CFT_CARGO
                && self.columns[column].r#type == CargoesFieldType::CFT_EMPTY
        );
        let (vertical_cargoes, num_cargoes) = {
            let c = self.columns[cargo_col].cargo();
            (c.vertical_cargoes, usize::from(c.num_cargoes))
        };
        for &cargo_type in &vertical_cargoes[..num_cargoes] {
            if let Some(col) = self.columns[cargo_col].connect_cargo(cargo_type, !accepting) {
                cargoes[col] = cargo_type;
            }
        }
        self.columns[column].make_cargo_label(&cargoes, accepting);
    }

    /// `ConnectIndustryAccepted`: connect industry accepted cargoes to the cargo column before it.
    fn connect_industry_accepted(&mut self, column: usize, max_cargoes: usize) {
        let (left_cols, right_cols) = self.columns.split_at_mut(column);
        let cargo_fld = &mut left_cols[column - 1];
        let ind_fld = &mut right_cols[0];
        native_assert!(
            ind_fld.r#type == CargoesFieldType::CFT_INDUSTRY
                && cargo_fld.r#type == CargoesFieldType::CFT_CARGO
        );

        let ind = ind_fld.industry_mut();
        ind.other_accepted.fill(CargoType::INVALID_CARGO);

        if ind.ind_type < IndustryType::NUM_INDUSTRYTYPES {
            let mut others = [CargoType::INVALID_CARGO; MAX_CARGOES]; // Accepted cargoes not carried in the cargo column.
            let mut other_count = 0usize;

            let indsp = IndustrySpecRef::get(ind.ind_type);
            let accepted = indsp.accepted_cargoes();
            native_assert!(max_cargoes <= accepted.len());
            for &cargo in &accepted[..max_cargoes] {
                if cargo_fld.connect_cargo(cargo, false).is_none() {
                    others[other_count] = cargo;
                    other_count += 1;
                }
            }

            /* Allocate other cargoes in the empty holes of the horizontal cargo connections. */
            let cust_cargoes = cargo_fld.cargo().cust_cargoes;
            for bit in 0..MAX_CARGOES_U8 {
                let i = usize::from(bit);
                if i >= max_cargoes || other_count == 0 {
                    break;
                }
                if !has_bit(cust_cargoes, bit) {
                    other_count -= 1;
                    ind.other_accepted[i] = others[other_count];
                }
            }
        } else {
            /* Houses only display what is demanded. */
            let (vertical_cargoes, num_cargoes) = {
                let c = cargo_fld.cargo();
                (c.vertical_cargoes, usize::from(c.num_cargoes))
            };
            'next_cargo: for &cargo_type in &vertical_cargoes[..num_cargoes] {
                for hs in HouseSpecRef::iterate() {
                    if !hs.enabled() {
                        continue;
                    }
                    let accepts = hs.accepts_cargo();
                    let acceptance = hs.cargo_acceptance();
                    for j in 0..accepts.len() {
                        if acceptance[j] > 0 && cargo_type == accepts[j] {
                            cargo_fld.connect_cargo(cargo_type, false);
                            continue 'next_cargo;
                        }
                    }
                }
            }
        }
    }
}

/// Action decided by inspecting `fields` in `on_click`, executed outside `WindowCell::with`.
enum ChainClick {
    Industry(IndustryType),
    Cargo(CargoType),
}

/// Action decided by inspecting `fields` in `on_tooltip`, executed outside `WindowCell::with`.
enum ChainTooltip {
    /// Suppress fallback tooltips without showing a tooltip (central industry / houses).
    Suppress,
    /// Show the industry tooltip and return true.
    Industry,
    /// Show the cargo tooltip for this cargo type and return true.
    Cargo(CargoType),
    /// No tooltip; return false.
    None,
}

/// `IndustryCargoesWindow`: window displaying the cargo connections around an industry (or cargo).
///
/// The main display is constructed from 'fields', rectangles that contain an industry, piece of
/// the cargo connection, cargo labels, or headers.
/// For a nice display, the following should be kept in mind:
/// - A `CFT_HEADER` is always at the top of a column of `CFT_INDUSTRY` fields.
/// - A `CFT_CARGO_LABEL` field is also always put in a column of `CFT_INDUSTRY` fields.
/// - The top row contains `CFT_HEADER` and `CFT_SMALL_EMPTY` fields.
/// - Cargo connections have a column of their own (`CFT_CARGO` fields).
/// - Cargo accepted or produced by an industry, but not carried in a cargo connection, is drawn in
///   the space of a cargo column attached to the industry. The information however is part of the
///   industry.
///
/// This results in the following invariants:
/// - Width of a `CFT_INDUSTRY` column is large enough to hold all industry type labels, all cargo
///   labels, and all header texts.
/// - Height of a `CFT_INDUSTRY` is large enough to hold a header line, or an industry type line,
///   `N` cargo labels (where `N` is the maximum number of cargoes connected between industries),
///   `N` connections of cargo types, and space between two industry types (1/2 above it, and 1/2
///   underneath it).
/// - Width of a cargo field (`CFT_CARGO`) is large enough to hold `N` vertical columns (one for
///   each type of cargo). Also, space is needed between an industry and the leftmost/rightmost
///   column to draw the non-carried cargoes.
/// - Height of a `CFT_CARGO` field is equally high as the height of the `CFT_INDUSTRY`.
/// - A field at the top (`CFT_HEADER` or `CFT_SMALL_EMPTY`) matches the width of the fields below
///   them (`CFT_INDUSTRY` respectively `CFT_CARGO`), the height should be sufficient to display
///   the header text.
///
/// When displaying the cargoes around an industry type, five columns are needed (supplying
/// industries, accepted cargoes, the industry, produced cargoes, customer industries). Displaying
/// the industries around a cargo needs three columns (supplying industries, the cargo, customer
/// industries). The remaining two columns are set to `CFT_EMPTY` with a width equal to the average
/// of a cargo and an industry column.
struct IndustryCargoesWindow {
    /// Fields to display in `WID_IC_PANEL`.
    fields: WindowCell<Vec<CargoesRow>>,
    /// If less than `NUM_INDUSTRYTYPES`, an industry type, else a cargo type + `NUM_INDUSTRYTYPES`.
    ind_cargo: Cell<u32>,
    /// Size to hold any cargo text, as well as `STR_INDUSTRY_CARGOES_SELECT_CARGO`.
    cargo_textsize: Cell<Dimension>,
    /// Size to hold any industry type text, as well as `STR_INDUSTRY_CARGOES_SELECT_INDUSTRY`.
    ind_textsize: Cell<Dimension>,
}

impl IndustryCargoesWindow {
    /// `HasCommonValidCargo`: do the two sets of cargoes have a valid cargo in common?
    fn has_common_valid_cargo(cargoes1: &[CargoType], cargoes2: &[CargoType]) -> bool {
        for &cargo_type1 in cargoes1 {
            if !is_valid_cargo_type(cargo_type1) {
                continue;
            }
            if cargoes2.contains(&cargo_type1) {
                return true;
            }
        }
        false
    }

    /// `HousesCanSupply`: can houses be used to supply one of the cargoes?
    fn houses_can_supply(cargoes: &[CargoType]) -> bool {
        for &cargo_type in cargoes {
            if !is_valid_cargo_type(cargo_type) {
                continue;
            }
            let tpe = cargo_spec_get(cargo_type).town_production_effect();
            if tpe == TownProductionEffect::TPE_PASSENGERS || tpe == TownProductionEffect::TPE_MAIL
            {
                return true;
            }
        }
        false
    }

    /// `HousesCanAccept`: can houses be used as customers of the produced cargoes?
    fn houses_can_accept(cargoes: &[CargoType]) -> bool {
        let climate_mask =
            get_climate_mask_for_landscape(settings_game().game_creation.landscape.get());

        for &cargo_type in cargoes {
            if !is_valid_cargo_type(cargo_type) {
                continue;
            }
            for hs in HouseSpecRef::iterate() {
                if !hs.enabled() || !hs.building_availability().any(climate_mask) {
                    continue;
                }
                let accepts = hs.accepts_cargo();
                let acceptance = hs.cargo_acceptance();
                for j in 0..accepts.len() {
                    if acceptance[j] > 0 && cargo_type == accepts[j] {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `CountMatchingAcceptingIndustries`: count how many industries have accepted cargoes in
    /// common with one of the supplied set.
    fn count_matching_accepting_industries(cargoes: &[CargoType]) -> usize {
        let mut count = 0;
        for it in 0..IndustryType::NUM_INDUSTRYTYPES.base() {
            let indsp = IndustrySpecRef::get(IndustryType::from_base(it));
            if !indsp.enabled() {
                continue;
            }
            if Self::has_common_valid_cargo(cargoes, &indsp.accepted_cargoes()) {
                count += 1;
            }
        }
        count
    }

    /// `CountMatchingProducingIndustries`: count how many industries have produced cargoes in
    /// common with one of the supplied set.
    fn count_matching_producing_industries(cargoes: &[CargoType]) -> usize {
        let mut count = 0;
        for it in 0..IndustryType::NUM_INDUSTRYTYPES.base() {
            let indsp = IndustrySpecRef::get(IndustryType::from_base(it));
            if !indsp.enabled() {
                continue;
            }
            if Self::has_common_valid_cargo(cargoes, &indsp.produced_cargoes()) {
                count += 1;
            }
        }
        count
    }

    /// `ShortenCargoColumn`: shorten the cargo column to just the part between industries.
    fn shorten_cargo_column(
        fields: &mut [CargoesRow],
        column: usize,
        mut top: usize,
        mut bottom: usize,
    ) {
        while top < bottom && !fields[top].columns[column].has_connection() {
            fields[top].columns[column].make_empty(CargoesFieldType::CFT_EMPTY);
            top += 1;
        }
        fields[top].columns[column].cargo_mut().top_end = true;

        while bottom > top && !fields[bottom].columns[column].has_connection() {
            fields[bottom].columns[column].make_empty(CargoesFieldType::CFT_EMPTY);
            bottom -= 1;
        }
        fields[bottom].columns[column].cargo_mut().bottom_end = true;
    }

    /// `PlaceIndustry`: place an industry in the fields.
    fn place_industry(
        fields: &mut [CargoesRow],
        row: usize,
        col: usize,
        it: IndustryType,
        max_cargoes: usize,
    ) {
        native_assert!(fields[row].columns[col].r#type == CargoesFieldType::CFT_EMPTY);
        fields[row].columns[col].make_industry(it);
        if col == 0 {
            fields[row].connect_industry_produced(col, max_cargoes);
        } else {
            fields[row].connect_industry_accepted(col, max_cargoes);
        }
    }

    /// `NotifySmallmap`: notify smallmap that new displayed industries have been selected (in
    /// `_displayed_industries`).
    fn notify_smallmap(w: WindowRef) {
        if !w.is_widget_lowered(WID_IC_NOTIFY) {
            return;
        }

        /* Only notify the smallmap window if it exists. In particular, do not
         * bring it to the front to prevent messing up any nice layout of the user. */
        invalidate_window_classes_data(WindowClass::WC_SMALLMAP, 0, false);
    }

    /// `ComputeIndustryDisplay`: compute what and where to display for industry type `displayed_it`.
    fn compute_industry_display(&self, w: WindowRef, displayed_it: IndustryType) {
        self.ind_cargo.set(u32::from(displayed_it.base()));
        reset_displayed_industries();
        set_displayed_industry(displayed_it);

        let max_cargoes = cargoes_field_metrics().get().max_cargoes as usize;
        let central_sp = IndustrySpecRef::get(displayed_it);
        let central_accepts = central_sp.accepted_cargoes();
        let central_produced = central_sp.produced_cargoes();
        let houses_supply = Self::houses_can_supply(&central_accepts);
        let houses_accept = Self::houses_can_accept(&central_produced);
        /* Make a field consisting of two cargo columns. */
        let num_supp = Self::count_matching_producing_industries(&central_accepts)
            + usize::from(houses_supply);
        let num_cust = Self::count_matching_accepting_industries(&central_produced)
            + usize::from(houses_accept);
        let num_indrows = 3.max(num_supp.max(num_cust)); // One is needed for the 'it' industry, and 2 for the cargo labels.

        self.fields.with_mut(|fields| {
            fields.clear();
            let mut first_row = CargoesRow::EMPTY;
            first_row.columns[0].make_header(STR_INDUSTRY_CARGOES_PRODUCERS);
            first_row.columns[1].make_empty(CargoesFieldType::CFT_SMALL_EMPTY);
            first_row.columns[2].make_empty(CargoesFieldType::CFT_SMALL_EMPTY);
            first_row.columns[3].make_empty(CargoesFieldType::CFT_SMALL_EMPTY);
            first_row.columns[4].make_header(STR_INDUSTRY_CARGOES_CUSTOMERS);
            fields.push(first_row);

            for _ in 0..num_indrows {
                let mut row = CargoesRow::EMPTY;
                row.columns[0].make_empty(CargoesFieldType::CFT_EMPTY);
                row.columns[1].make_cargo(&central_accepts);
                row.columns[2].make_empty(CargoesFieldType::CFT_EMPTY);
                row.columns[3].make_cargo(&central_produced);
                row.columns[4].make_empty(CargoesFieldType::CFT_EMPTY);
                fields.push(row);
            }

            /* Add central industry. */
            let central_row = 1 + num_indrows / 2;
            fields[central_row].columns[2].make_industry(displayed_it);
            fields[central_row].connect_industry_produced(2, max_cargoes);
            fields[central_row].connect_industry_accepted(2, max_cargoes);

            /* Add cargo labels. */
            fields[central_row - 1].make_cargo_label(2, true);
            fields[central_row + 1].make_cargo_label(2, false);

            /* Add suppliers and customers of the 'it' industry. */
            let mut supp_count = 0usize;
            let mut cust_count = 0usize;
            for it in sorted_industry_types() {
                let indsp = IndustrySpecRef::get(it);
                if !indsp.enabled() {
                    continue;
                }
                if Self::has_common_valid_cargo(&central_accepts, &indsp.produced_cargoes()) {
                    Self::place_industry(
                        fields,
                        1 + supp_count * num_indrows / num_supp,
                        0,
                        it,
                        max_cargoes,
                    );
                    set_displayed_industry(it);
                    supp_count += 1;
                }
                if Self::has_common_valid_cargo(&central_produced, &indsp.accepted_cargoes()) {
                    Self::place_industry(
                        fields,
                        1 + cust_count * num_indrows / num_cust,
                        4,
                        it,
                        max_cargoes,
                    );
                    set_displayed_industry(it);
                    cust_count += 1;
                }
            }
            if houses_supply {
                Self::place_industry(
                    fields,
                    1 + supp_count * num_indrows / num_supp,
                    0,
                    IndustryType::NUM_INDUSTRYTYPES,
                    max_cargoes,
                );
            }
            if houses_accept {
                Self::place_industry(
                    fields,
                    1 + cust_count * num_indrows / num_cust,
                    4,
                    IndustryType::NUM_INDUSTRYTYPES,
                    max_cargoes,
                );
            }

            Self::shorten_cargo_column(fields, 1, 1, num_indrows);
            Self::shorten_cargo_column(fields, 3, 1, num_indrows);
        });

        w.scrollbar(WID_IC_SCROLLBAR).set_count(num_indrows);
        w.set_dirty();
        Self::notify_smallmap(w);
    }

    /// `ComputeCargoDisplay`: compute what and where to display for cargo type `cargo_type`.
    fn compute_cargo_display(&self, w: WindowRef, cargo_type: CargoType) {
        self.ind_cargo
            .set(u32::from(cargo_type.base()) + NUM_INDUSTRYTYPES_U32);
        reset_displayed_industries();

        let max_cargoes = cargoes_field_metrics().get().max_cargoes as usize;
        let cargoes = [cargo_type];
        let houses_supply = Self::houses_can_supply(&cargoes);
        let houses_accept = Self::houses_can_accept(&cargoes);
        let num_supp =
            Self::count_matching_producing_industries(&cargoes) + usize::from(houses_supply) + 1; // Ensure room for the cargo label.
        let num_cust =
            Self::count_matching_accepting_industries(&cargoes) + usize::from(houses_accept);
        let num_indrows = num_supp.max(num_cust);

        self.fields.with_mut(|fields| {
            fields.clear();
            let mut first_row = CargoesRow::EMPTY;
            first_row.columns[0].make_header(STR_INDUSTRY_CARGOES_PRODUCERS);
            first_row.columns[1].make_empty(CargoesFieldType::CFT_SMALL_EMPTY);
            first_row.columns[2].make_header(STR_INDUSTRY_CARGOES_CUSTOMERS);
            first_row.columns[3].make_empty(CargoesFieldType::CFT_SMALL_EMPTY);
            first_row.columns[4].make_empty(CargoesFieldType::CFT_SMALL_EMPTY);
            fields.push(first_row);

            for _ in 0..num_indrows {
                let mut row = CargoesRow::EMPTY;
                row.columns[0].make_empty(CargoesFieldType::CFT_EMPTY);
                row.columns[1].make_cargo(&cargoes);
                row.columns[2].make_empty(CargoesFieldType::CFT_EMPTY);
                row.columns[3].make_empty(CargoesFieldType::CFT_EMPTY);
                row.columns[4].make_empty(CargoesFieldType::CFT_EMPTY);
                fields.push(row);
            }

            fields[num_indrows].make_cargo_label(0, false); // Add cargo labels at the left bottom.

            /* Add suppliers and customers of the cargo. */
            let mut supp_count = 0usize;
            let mut cust_count = 0usize;
            for it in sorted_industry_types() {
                let indsp = IndustrySpecRef::get(it);
                if !indsp.enabled() {
                    continue;
                }
                if Self::has_common_valid_cargo(&cargoes, &indsp.produced_cargoes()) {
                    Self::place_industry(
                        fields,
                        1 + supp_count * num_indrows / num_supp,
                        0,
                        it,
                        max_cargoes,
                    );
                    set_displayed_industry(it);
                    supp_count += 1;
                }
                if Self::has_common_valid_cargo(&cargoes, &indsp.accepted_cargoes()) {
                    Self::place_industry(
                        fields,
                        1 + cust_count * num_indrows / num_cust,
                        2,
                        it,
                        max_cargoes,
                    );
                    set_displayed_industry(it);
                    cust_count += 1;
                }
            }
            if houses_supply {
                Self::place_industry(
                    fields,
                    1 + supp_count * num_indrows / num_supp,
                    0,
                    IndustryType::NUM_INDUSTRYTYPES,
                    max_cargoes,
                );
            }
            if houses_accept {
                Self::place_industry(
                    fields,
                    1 + cust_count * num_indrows / num_cust,
                    2,
                    IndustryType::NUM_INDUSTRYTYPES,
                    max_cargoes,
                );
            }

            Self::shorten_cargo_column(fields, 1, 1, num_indrows);
        });

        w.scrollbar(WID_IC_SCROLLBAR).set_count(num_indrows);
        w.set_dirty();
        Self::notify_smallmap(w);
    }

    /// `CalculatePositionInWidget`: calculate in which field was clicked, and within the field, at
    /// what position. Returns `Some((field_col, field_row, xy))` if clicked at a valid position.
    fn calculate_position_in_widget(
        &self,
        w: WindowRef,
        mut pt: Point,
        num_fields: usize,
        m: &CargoesFieldMetrics,
    ) -> Option<(usize, usize, Point)> {
        let nw = w.widget(WID_IC_PANEL).expect("the window has a panel");
        pt.x -= nw.pos_x();
        pt.y -= nw.pos_y();

        let wd = widget_dimensions();
        let mut vpos = i32::from(wd.frametext.top) + m.small_height
            - w.scrollbar(WID_IC_SCROLLBAR).pos() * nw.resize_y().cast_signed();
        if pt.y < vpos {
            return None;
        }

        let row = (pt.y - vpos) / m.normal_height; // row is relative to row 1.
        let field_row = (row + 1).cast_unsigned() as usize; // rebase row to match index of self.fields.
        if field_row >= num_fields {
            return None;
        }
        vpos = pt.y - vpos - row * m.normal_height; // Position in the row + 1 field

        let ind_cargo = self.ind_cargo.get();
        let mut xpos = 2 * i32::from(wd.frametext.left)
            + if ind_cargo < NUM_INDUSTRYTYPES_U32 {
                0
            } else {
                i32::midpoint(m.industry_width, m.cargo_field_width)
            };
        if pt.x < xpos {
            return None;
        }
        let mut column = 0usize;
        while column <= 5 {
            let width = if (column & 1) != 0 {
                m.cargo_field_width
            } else {
                m.industry_width
            };
            if pt.x < xpos + width {
                break;
            }
            xpos += width;
            column += 1;
        }
        let num_columns = if ind_cargo < NUM_INDUSTRYTYPES_U32 {
            4
        } else {
            2
        };
        if column > num_columns {
            return None;
        }
        xpos = pt.x - xpos;

        /* Return both positions, compensating for RTL languages (which works due to the equal symmetry in both displays). */
        let (field_col, xy_x) = if current_text_dir() == TextDirection::TD_RTL {
            let col_width = if (column & 1) != 0 {
                m.cargo_field_width
            } else {
                m.industry_width
            };
            (num_columns - column, col_width - xpos)
        } else {
            (column, xpos)
        };
        Some((field_col, field_row, Point { x: xy_x, y: vpos }))
    }

    /// Initialize the base static [`CargoesFieldMetrics`] dimensions from header labels and
    /// scaled widget metrics (`OnInit` first half).
    fn init_base_metrics() -> (CargoesFieldMetrics, Dimension) {
        let wd = widget_dimensions();

        /* Initialize static CargoesField size variables. */
        let mut d = get_string_id_bounding_box(STR_INDUSTRY_CARGOES_PRODUCERS, FontSize::FS_NORMAL);
        d = maxdim(
            d,
            get_string_id_bounding_box(STR_INDUSTRY_CARGOES_CUSTOMERS, FontSize::FS_NORMAL),
        );
        d.width = d.width.wrapping_add(wd.frametext.horizontal());
        d.height = d.height.wrapping_add(wd.frametext.vertical());
        let mut m = cargoes_field_metrics().get();
        m.small_height = d.height.cast_signed();

        /* Size of the legend blob -- slightly larger than the smallmap legend blob. */
        m.legend.height = get_height(FontSize::FS_SMALL).cast_unsigned();
        m.legend.width = m.legend.height * 9 / 6;

        /* Size of cargo lines. */
        m.cargo_line.width = scale_gui_trad(6).cast_unsigned();
        m.cargo_line.height = m.cargo_line.width;

        /* Size of border between cargo lines and industry boxes. */
        m.cargo_border.width = m.cargo_line.width * 3 / 2;
        m.cargo_border.height = m.cargo_line.width / 2;

        /* Size of space between cargo lines. */
        m.cargo_space.width = m.cargo_line.width / 2;
        m.cargo_space.height = m.cargo_line.height / 2;

        /* Size of cargo stub (unconnected cargo line.) */
        m.cargo_stub.width = m.cargo_line.width / 2;
        m.cargo_stub.height = m.cargo_line.height; /* Unused */

        m.vert_inter_industry_space = wd.vsep_wide;
        m.blob_distance = wd.hsep_normal;
        (m, d)
    }

    /// Handle a click inside `WID_IC_PANEL`, releasing the `fields` borrow before recomputing.
    fn on_click_panel(&self, w: WindowRef, pt: Point) {
        let m = cargoes_field_metrics().get();
        let action = self.fields.with(|fields| {
            let (field_col, field_row, xy) =
                self.calculate_position_in_widget(w, pt, fields.len(), &m)?;
            let row = &fields[field_row];
            let fld = &row.columns[field_col];
            match fld.r#type {
                CargoesFieldType::CFT_INDUSTRY => {
                    let ind_type = fld.industry().ind_type;
                    (ind_type < IndustryType::NUM_INDUSTRYTYPES)
                        .then_some(ChainClick::Industry(ind_type))
                }
                CargoesFieldType::CFT_CARGO => {
                    let lft = (field_col > 0).then(|| &row.columns[field_col - 1]);
                    let rgt = (field_col < 4).then(|| &row.columns[field_col + 1]);
                    let cargo_type = fld.cargo_clicked_at(lft, rgt, xy, &m);
                    is_valid_cargo_type(cargo_type).then_some(ChainClick::Cargo(cargo_type))
                }
                CargoesFieldType::CFT_CARGO_LABEL => {
                    let cargo_type = fld.cargo_label_clicked_at(xy, &m);
                    is_valid_cargo_type(cargo_type).then_some(ChainClick::Cargo(cargo_type))
                }
                _ => None,
            }
        });
        match action {
            Some(ChainClick::Industry(ind_type)) => self.compute_industry_display(w, ind_type),
            Some(ChainClick::Cargo(cargo_type)) => self.compute_cargo_display(w, cargo_type),
            None => {}
        }
    }
}

impl WindowHandler for IndustryCargoesWindow {
    fn on_init(&self, _w: WindowRef) {
        let wd = widget_dimensions();
        let (mut m, mut d) = Self::init_base_metrics();

        /* Decide about the size of the box holding the text of an industry type. */
        let mut ind_textsize = EMPTY_DIM;
        m.max_cargoes = 0;
        for it in 0..IndustryType::NUM_INDUSTRYTYPES.base() {
            let indsp = IndustrySpecRef::get(IndustryType::from_base(it));
            if !indsp.enabled() {
                continue;
            }
            ind_textsize = maxdim(
                ind_textsize,
                get_string_id_bounding_box(indsp.name(), FontSize::FS_NORMAL),
            );
            let accepted_count = indsp
                .accepted_cargoes()
                .into_iter()
                .fold(0u32, |n, c| n + u32::from(is_valid_cargo_type(c)));
            let produced_count = indsp
                .produced_cargoes()
                .into_iter()
                .fold(0u32, |n, c| n + u32::from(is_valid_cargo_type(c)));
            m.max_cargoes = m.max_cargoes.max(accepted_count).max(produced_count);
        }
        d.width = d.width.max(ind_textsize.width);
        d.height = ind_textsize.height;
        ind_textsize = maxdim(
            ind_textsize,
            get_string_id_bounding_box(STR_INDUSTRY_CARGOES_SELECT_INDUSTRY, FontSize::FS_NORMAL),
        );
        self.ind_textsize.set(ind_textsize);

        /* Compute max size of the cargo texts. */
        let mut cargo_textsize = EMPTY_DIM;
        for csp in iterate_cargo_specs() {
            cargo_textsize = maxdim(
                cargo_textsize,
                get_string_id_bounding_box(csp.name(), FontSize::FS_NORMAL),
            );
        }
        d = maxdim(d, cargo_textsize); // Box must also be wide enough to hold any cargo label.
        cargo_textsize = maxdim(
            cargo_textsize,
            get_string_id_bounding_box(STR_INDUSTRY_CARGOES_SELECT_CARGO, FontSize::FS_NORMAL),
        );
        self.cargo_textsize.set(cargo_textsize);

        d.width = d.width.wrapping_add(wd.frametext.horizontal());
        /* Ensure the height is enough for the industry type text, for the horizontal connections, and for the cargo labels. */
        let char_h = get_height(FontSize::FS_NORMAL).cast_unsigned();
        let min_ind_height = m
            .cargo_border
            .height
            .wrapping_mul(2)
            .wrapping_add(m.max_cargoes.wrapping_mul(char_h))
            .wrapping_add(
                m.max_cargoes
                    .wrapping_sub(1)
                    .wrapping_mul(m.cargo_space.height),
            );
        d.height = d
            .height
            .wrapping_add(wd.frametext.vertical())
            .max(min_ind_height);

        m.industry_width = d.width.cast_signed();
        m.normal_height = d
            .height
            .cast_signed()
            .wrapping_add(m.vert_inter_industry_space);

        /* Width of a CFT_CARGO field. */
        m.cargo_field_width = m
            .cargo_border
            .width
            .wrapping_mul(2)
            .wrapping_add(m.cargo_line.width.wrapping_mul(m.max_cargoes))
            .wrapping_add(
                m.cargo_space
                    .width
                    .wrapping_mul(m.max_cargoes.wrapping_sub(1)),
            )
            .cast_signed();

        cargoes_field_metrics().set(m);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let m = cargoes_field_metrics().get();
        let wd = widget_dimensions();
        match widget {
            WID_IC_PANEL => {
                size.resize.height = m.normal_height.cast_unsigned();
                size.fill.height = size.resize.height;
                size.size.width = (m.industry_width * 3 + m.cargo_field_width * 2)
                    .cast_unsigned()
                    .wrapping_add(wd.frametext.horizontal());
                size.size.height = m
                    .small_height
                    .cast_unsigned()
                    .wrapping_add(2 * size.resize.height)
                    .wrapping_add(wd.frametext.vertical());
            }
            WID_IC_IND_DROPDOWN => {
                size.size.width = size
                    .size
                    .width
                    .max(self.ind_textsize.get().width + size.padding.width);
            }
            WID_IC_CARGO_DROPDOWN => {
                size.size.width = size
                    .size
                    .width
                    .max(self.cargo_textsize.get().width + size.padding.width);
            }
            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "ind_cargo narrows to IndustryType (< 240) or CargoType (u8) as in the original"
    )]
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget != WID_IC_CAPTION {
            return WindowRef::base_get_widget_string(stringid);
        }

        let ind_cargo = self.ind_cargo.get();
        if ind_cargo < NUM_INDUSTRYTYPES_U32 {
            let indsp = IndustrySpecRef::get(IndustryType::from_base(ind_cargo as u8));
            get_string(
                STR_INDUSTRY_CARGOES_INDUSTRY_CAPTION,
                [Integer(u64::from(indsp.name().base()))],
            )
        } else {
            let csp = cargo_spec_get(CargoType::from_base(
                (ind_cargo - NUM_INDUSTRYTYPES_U32) as u8,
            ));
            get_string(
                STR_INDUSTRY_CARGOES_CARGO_CAPTION,
                [Integer(u64::from(csp.name().base()))],
            )
        }
    }

    /// Some data on this window has become invalid:
    /// - `data = 0 .. NUM_INDUSTRYTYPES - 1`: display the chain around the given industry.
    /// - `data = NUM_INDUSTRYTYPES`: stop sending updates to the smallmap window.
    ///
    /// `gui_scope`: whether the call is done from GUI scope. You may not do everything when not in
    /// GUI scope. See `InvalidateWindowData()` for details.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "data is asserted to be in 0..NUM_INDUSTRYTYPES (240) before narrowing to u8"
    )]
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        if data == i32::from(IndustryType::NUM_INDUSTRYTYPES.base()) {
            w.raise_widget_when_lowered(WID_IC_NOTIFY);
            return;
        }

        native_assert!(data >= 0 && data < i32::from(IndustryType::NUM_INDUSTRYTYPES.base()));
        self.compute_industry_display(w, IndustryType::from_base(data as u8));
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_IC_PANEL {
            return;
        }

        let wd = widget_dimensions();
        let ir = r.shrink(wd.bevel);
        let Some(tmp_dpi) = fill_draw_pixel_info(ir) else {
            return;
        };
        let nwp = w.widget(WID_IC_PANEL).expect("the window has a panel");

        let m = cargoes_field_metrics().get();
        let ind_cargo = self.ind_cargo.get();
        let mut left_pos = i32::from(wd.frametext.left) - i32::from(wd.bevel.left);
        if ind_cargo >= NUM_INDUSTRYTYPES_U32 {
            left_pos += i32::midpoint(m.industry_width, m.cargo_field_width);
        }
        let last_column: i32 = if ind_cargo < NUM_INDUSTRYTYPES_U32 {
            4
        } else {
            2
        };
        let mut vpos = i32::from(wd.frametext.top)
            - i32::from(wd.bevel.top)
            - w.scrollbar(WID_IC_SCROLLBAR).pos() * nwp.resize_y().cast_signed();
        let win_height = w.height();

        with_cur_dpi(tmp_dpi, || {
            self.fields.with(|fields| {
                let mut row_height = m.small_height;
                for field in fields {
                    if vpos + row_height >= 0 {
                        let mut xpos = left_pos;
                        let (mut col, dir) = if current_text_dir() == TextDirection::TD_RTL {
                            (last_column, -1)
                        } else {
                            (0, 1)
                        };
                        while col >= 0 && col <= last_column {
                            let col_idx = col.cast_unsigned() as usize;
                            field.columns[col_idx].draw(xpos, vpos, &m);
                            xpos += if (col & 1) != 0 {
                                m.cargo_field_width
                            } else {
                                m.industry_width
                            };
                            col += dir;
                        }
                    }
                    vpos += row_height;
                    if vpos >= win_height {
                        break;
                    }
                    row_height = m.normal_height;
                }
            });
        });
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_IC_PANEL => self.on_click_panel(w, pt),

            WID_IC_NOTIFY => {
                w.toggle_widget_lowered_state(WID_IC_NOTIFY);
                w.set_widget_dirty(WID_IC_NOTIFY);
                snd_click_beep();

                if w.is_widget_lowered(WID_IC_NOTIFY) {
                    if find_window_by_class(WindowClass::WC_SMALLMAP).is_none() {
                        show_small_map();
                    }
                    Self::notify_smallmap(w);
                }
            }

            WID_IC_CARGO_DROPDOWN => {
                let mut lst = DropDownList::new();
                let d = get_largest_cargo_icon_size();
                for cs in iterate_sorted_standard_cargo_specs() {
                    lst.push(make_drop_down_list_icon_item(
                        Some(d),
                        (cs.get_cargo_icon(), PAL_NONE),
                        get_string(cs.name(), []),
                        i32::from(cs.index().base()),
                        false,
                        false,
                    ));
                }
                if !lst.is_empty() {
                    let ind_cargo = self.ind_cargo.get();
                    let selected = if ind_cargo >= NUM_INDUSTRYTYPES_U32 {
                        (ind_cargo - NUM_INDUSTRYTYPES_U32).cast_signed()
                    } else {
                        -1
                    };
                    show_drop_down_list(
                        w,
                        lst,
                        selected,
                        WID_IC_CARGO_DROPDOWN,
                        0,
                        DropDownOptions::EMPTY,
                    );
                }
            }

            WID_IC_IND_DROPDOWN => {
                let mut lst = DropDownList::new();
                for ind in sorted_industry_types() {
                    let indsp = IndustrySpecRef::get(ind);
                    if !indsp.enabled() {
                        continue;
                    }
                    lst.push(make_drop_down_list_string_item(
                        get_string(indsp.name(), []),
                        i32::from(ind.base()),
                        false,
                        false,
                    ));
                }
                if !lst.is_empty() {
                    let ind_cargo = self.ind_cargo.get();
                    let selected = if ind_cargo < NUM_INDUSTRYTYPES_U32 {
                        ind_cargo.cast_signed()
                    } else {
                        -1
                    };
                    show_drop_down_list(
                        w,
                        lst,
                        selected,
                        WID_IC_IND_DROPDOWN,
                        0,
                        DropDownOptions::EMPTY,
                    );
                }
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "dropdown indices are CargoType / IndustryType base u8 values"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if index < 0 {
            return;
        }

        let value = index as u8;
        match widget {
            WID_IC_CARGO_DROPDOWN => self.compute_cargo_display(w, CargoType::from_base(value)),
            WID_IC_IND_DROPDOWN => self.compute_industry_display(w, IndustryType::from_base(value)),
            _ => {}
        }
    }

    fn on_tooltip(
        &self,
        w: WindowRef,
        pt: Point,
        widget: WidgetID,
        close_cond: TooltipCloseCondition,
    ) -> bool {
        if widget != WID_IC_PANEL {
            return false;
        }

        let m = cargoes_field_metrics().get();
        let ind_cargo = self.ind_cargo.get();
        let action = self.fields.with(|fields| {
            let Some((field_col, field_row, xy)) =
                self.calculate_position_in_widget(w, pt, fields.len(), &m)
            else {
                return ChainTooltip::None;
            };
            let row = &fields[field_row];
            let fld = &row.columns[field_col];
            let cargo_type = match fld.r#type {
                CargoesFieldType::CFT_CARGO => {
                    let lft = (field_col > 0).then(|| &row.columns[field_col - 1]);
                    let rgt = (field_col < 4).then(|| &row.columns[field_col + 1]);
                    fld.cargo_clicked_at(lft, rgt, xy, &m)
                }
                CargoesFieldType::CFT_CARGO_LABEL => fld.cargo_label_clicked_at(xy, &m),
                CargoesFieldType::CFT_INDUSTRY => {
                    if fld.industry().ind_type < IndustryType::NUM_INDUSTRYTYPES
                        && (ind_cargo >= NUM_INDUSTRYTYPES_U32 || field_col != 2)
                    {
                        return ChainTooltip::Industry;
                    }
                    return ChainTooltip::Suppress;
                }
                _ => CargoType::INVALID_CARGO,
            };
            if is_valid_cargo_type(cargo_type)
                && (ind_cargo < NUM_INDUSTRYTYPES_U32
                    || u32::from(cargo_type.base()) != ind_cargo - NUM_INDUSTRYTYPES_U32)
            {
                ChainTooltip::Cargo(cargo_type)
            } else {
                ChainTooltip::None
            }
        });

        match action {
            ChainTooltip::Suppress => true,
            ChainTooltip::Industry => {
                gui_show_tooltips(
                    Some(w),
                    &get_encoded_string(STR_INDUSTRY_CARGOES_INDUSTRY_TOOLTIP, &[]),
                    close_cond,
                );
                true
            }
            ChainTooltip::Cargo(cargo_type) => {
                let csp = cargo_spec_get(cargo_type);
                gui_show_tooltips(
                    Some(w),
                    &get_encoded_string(
                        STR_INDUSTRY_CARGOES_CARGO_TOOLTIP,
                        &[Integer(u64::from(csp.name().base()))],
                    ),
                    close_cond,
                );
                true
            }
            ChainTooltip::None => false,
        }
    }

    fn on_resize(&self, w: WindowRef) {
        let m = cargoes_field_metrics().get();
        w.scrollbar(WID_IC_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_IC_PANEL,
            widget_dimensions().framerect.vertical().cast_signed() + m.small_height,
        );
    }
}

/// `ShowIndustryCargoesWindow`: open the industry and cargoes window.
/// `id` is the industry type to display, or `NUM_INDUSTRYTYPES` to select a default industry type.
pub(crate) fn show_industry_cargoes_window(mut id: IndustryType) {
    if id >= IndustryType::NUM_INDUSTRYTYPES {
        for ind in sorted_industry_types() {
            if IndustrySpecRef::get(ind).enabled() {
                id = ind;
                break;
            }
        }
        if id >= IndustryType::NUM_INDUSTRYTYPES {
            return;
        }
    }

    if let Some(w) =
        bring_window_to_front_by_id(WindowClass::WC_INDUSTRY_CARGOES, WindowNumber::from_base(0))
    {
        w.invalidate_data(i32::from(id.base()), true);
        return;
    }

    new_window(
        &INDUSTRY_CARGOES_DESC,
        |_| IndustryCargoesWindow {
            fields: WindowCell::new(Vec::new()),
            ind_cargo: Cell::new(0),
            cargo_textsize: Cell::new(EMPTY_DIM),
            ind_textsize: Cell::new(EMPTY_DIM),
        },
        |this, w| {
            this.on_init(w);
            w.create_nested_tree();
            w.finish_init_nested(WindowNumber::from_base(0));
            this.on_invalidate_data(w, i32::from(id.base()), true);
        },
    );
}

#[cfg(test)]
mod tests;
