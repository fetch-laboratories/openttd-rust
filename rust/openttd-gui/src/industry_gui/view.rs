/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The window of one industry (`view_industry`).

use crate::graph_gui::show_industry_production_graph;
use crate::industry_gui::show_industry_cargoes_window;
use crate::misc_gui::show_query_string;
use crate::viewport_gui::show_extra_viewport_window;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::{CargoType, is_valid_cargo_type};
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::gui_api::{
    AcceptedSlot, ArrowButtons, AspectFlag, AspectFlags, CargoSuffix, CargoSuffixDisplay,
    CargoSuffixInOut, CargoSuffixType, Dimension, IndustryRef, IndustrySpecRef, IndustryTexts,
    NWidgetPart, PAL_NONE, PRODLEVEL_CLOSURE, PRODLEVEL_DEFAULT, PRODLEVEL_MAXIMUM,
    PRODLEVEL_MINIMUM, Point, QueryStringFlags, Rect, RustWindowDesc, SPR_GOTO_LOCATION,
    ScrollWheelScrollingSetting, TextStyle, ViewportFocus, WidgetDimensions, WidgetID, WidgetSize,
    WidgetType, WindowClass, WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, ZoomStateChange, allocate_window_desc_front, cargo_spec_get,
    centre_bounds, clamp_to_u8, clamp_u, close_window_by_id, ctrl_pressed, do_zoom_in_out_window,
    draw_arrow_buttons, draw_sprite, draw_string_in, draw_string_multi_line, game_mode, get_height,
    get_largest_cargo_icon_size, get_sprite_size, get_string, gui_zoom, is_inside_bs,
    is_newgrf_inspectable, networking, new_window, parse_integer_clamped, round_div_su,
    scroll_main_window_to_tile, scroll_window_to_tile, setting_button_size, settings_client,
    setup_prod, to_percent8, update_industry_production, using_wallclock_units, widget_dimensions,
};
use openttd_kernels::industry_type::IndustryID;
use openttd_kernels::language::current_text_dir;
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::newgrf_callbacks::{CallbackID, IndustryCallbackMask, IndustryCallbackMasks};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::table::strings::{
    STR_CONFIG_GAME_PRODUCTION, STR_CONFIG_GAME_PRODUCTION_LEVEL, STR_INDUSTRY_DISPLAY_CHAIN,
    STR_INDUSTRY_DISPLAY_CHAIN_TOOLTIP, STR_INDUSTRY_VIEW_ACCEPT_CARGO_AMOUNT_NOSUFFIX,
    STR_INDUSTRY_VIEW_ACCEPT_CARGO_AMOUNT_SUFFIX, STR_INDUSTRY_VIEW_ACCEPT_CARGO_NOSUFFIX,
    STR_INDUSTRY_VIEW_ACCEPT_CARGO_SUFFIX, STR_INDUSTRY_VIEW_CAPTION,
    STR_INDUSTRY_VIEW_CARGO_GRAPH, STR_INDUSTRY_VIEW_CARGO_GRAPH_TOOLTIP,
    STR_INDUSTRY_VIEW_INDUSTRY_ANNOUNCED_CLOSURE, STR_INDUSTRY_VIEW_LOCATION_TOOLTIP,
    STR_INDUSTRY_VIEW_PRODUCTION_LAST_MINUTE_TITLE, STR_INDUSTRY_VIEW_PRODUCTION_LAST_MONTH_TITLE,
    STR_INDUSTRY_VIEW_PRODUCTION_LEVEL, STR_INDUSTRY_VIEW_REQUIRES, STR_INDUSTRY_VIEW_TRANSPORTED,
    STR_JUST_INT,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_aspect, set_fill, set_minimal_size,
    set_minimal_text_lines, set_padding, set_resize, set_sprite_tip, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_IV_CAPTION, WID_IV_DISPLAY, WID_IV_GOTO, WID_IV_GRAPH, WID_IV_INFO, WID_IV_VIEWPORT,
};
use openttd_kernels::zoom_func::scale_zoom_gui;
use openttd_kernels::zoom_type::ZoomLevel;
use std::cell::Cell;

/// `Editability`: modes for changing production.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Editability(u8);
impl Editability {
    /// Not alterable
    const EA_NONE: Self = Self(0);
    /// Allow changing the production multiplier
    const EA_MULTIPLIER: Self = Self(1);
    /// Allow changing the production rates
    const EA_RATE: Self = Self(2);
}

/// `InfoLine`: specific lines in the info panel.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct InfoLine(u8);
impl InfoLine {
    /// No line
    const IL_NONE: Self = Self(0);
    /// Production multiplier
    const IL_MULTIPLIER: Self = Self(1);
    /// Production rate of cargo 1
    const IL_RATE1: Self = Self(2);

    /// `IL_RATE1 + slot`: the production rate of a slot of `produced`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original casts the sum to its enumeration of uint8_t"
    )]
    const fn of_rate(slot: usize) -> Self {
        Self(Self::IL_RATE1.0.wrapping_add(slot as u8))
    }

    /// `line - IL_RATE1`: the slot whose rate the line shows.
    fn slot(self) -> usize {
        usize::from(self.0 - Self::IL_RATE1.0)
    }
}

/// `UpdateIndustryProduction` and what decides whether a player may change it: `IsProductionAlterable`.
fn is_production_alterable(is: IndustrySpecRef) -> bool {
    let has_prod = is.production_rate().iter().any(|&rate| rate != 0);
    (game_mode() == GameMode::GM_EDITOR || setup_prod())
        && (has_prod || is.is_raw_industry())
        && !networking()
}

/// The production level of an industry in percent.
fn production_percentage(i: IndustryRef) -> u64 {
    let level = round_div_su(i32::from(i.prod_level()) * 100, PRODLEVEL_DEFAULT.into());
    i64::from(level).cast_unsigned()
}

/// `IndustryViewWindow`.
struct IndustryViewWindow {
    /// The industry that the window shows.
    industry: IndustryID,
    /// Largest cargo icon dimension.
    cargo_icon_size: Cell<Dimension>,
    /// Mode for changing production
    editable: Cell<Editability>,
    /// The line clicked to open the edit box
    editbox_line: Cell<InfoLine>,
    /// The line of the button that has been clicked
    clicked_line: Cell<InfoLine>,
    /// The button that has been clicked (to raise)
    clicked_button: Cell<u8>,
    /// The offset of the production texts/buttons
    production_offset_y: Cell<i32>,
    /// Height needed for the `WID_IV_INFO` panel
    info_height: Cell<i32>,
    /// Height of each line for the `WID_IV_INFO` panel
    cheat_line_height: Cell<i32>,
}

impl Drop for IndustryViewWindow {
    /// The destructor.
    fn drop(&mut self) {
        let number = window_number_of(self.industry);
        close_window_by_id(WindowClass::WC_INDUSTRY_PRODUCTION, number, false, 0);
    }
}

/// The number of the windows of an industry.
fn window_number_of(industry: IndustryID) -> WindowNumber {
    WindowNumber::from_base(industry.base().into())
}

/// The width and the height of a pair of arrow buttons: `SETTING_BUTTON_WIDTH` and
/// `SETTING_BUTTON_HEIGHT`.
fn button_size() -> (i32, i32) {
    let size = setting_button_size();
    (size.width.cast_signed(), size.height.cast_signed())
}

/// Draw a text in the colours it has of itself.
fn draw(r: Rect, string: StringID) {
    draw_string_in(r, &get_string(string, []), TextStyle::DEFAULT);
}

impl IndustryViewWindow {
    /// The constructor.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the number is that of an industry"
    )]
    fn open(window_number: WindowNumber) -> WindowRef {
        let industry = IndustryID::from_base(window_number.base() as u16);
        new_window(
            &INDUSTRY_VIEW_DESC,
            |_| Self {
                industry,
                cargo_icon_size: Cell::new(Dimension::default()),
                editable: Cell::new(Editability::EA_NONE),
                editbox_line: Cell::new(InfoLine::IL_NONE),
                clicked_line: Cell::new(InfoLine::IL_NONE),
                clicked_button: Cell::new(0),
                production_offset_y: Cell::new(0),
                info_height: Cell::new(0),
                cheat_line_height: Cell::new(0),
            },
            |this, w| {
                w.set_flag(WindowFlag::DisableVpScroll);
                let framerect = widget_dimensions().framerect.vertical().cast_signed();
                // Info panel has at least two lines text.
                let lines = 2 * get_height(FontSize::FS_NORMAL);
                this.info_height.set(framerect + lines);

                w.init_nested(window_number);
                let i = this.industry();
                w.viewport_widget(WID_IV_VIEWPORT).initialize_viewport(
                    w,
                    ViewportFocus::Tile(i.location_center_tile()),
                    scale_zoom_gui(ZoomLevel::Industry),
                );

                if !i.is_cargo_produced() && !i.is_cargo_accepted() {
                    w.disable_widget(WID_IV_GRAPH);
                }

                w.invalidate_data(0, true);
            },
        )
    }

    /// `Industry::Get(this->window_number)`.
    fn industry(&self) -> IndustryRef {
        IndustryRef::get(self.industry)
    }

    /// `DrawCargoIcon`.
    fn draw_cargo_icon(&self, r: Rect, cargo_type: CargoType) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let icon = cargo_spec_get(cargo_type).get_cargo_icon();
        let (d, _) = get_sprite_size(icon, gui_zoom());
        let size = self.cargo_icon_size.get();
        let ir = r
            .with_width(size.width.cast_signed(), rtl)
            .with_height(get_height(FontSize::FS_NORMAL), false);
        draw_sprite(
            icon,
            PAL_NONE,
            centre_bounds(ir.left, ir.right, d.width.cast_signed()),
            centre_bounds(ir.top, ir.bottom, size.height.cast_signed()),
            None,
            gui_zoom(),
        );
    }

    /// `GetAcceptedCargoString`.
    fn get_accepted_cargo_string(ac: AcceptedSlot, suffix: &CargoSuffix) -> Vec<u8> {
        let params = [
            Integer(cargo_spec_get(ac.cargo).name().base().into()),
            Integer(ac.cargo.base().into()),
            Integer(ac.waiting.into()),
            String(&suffix.text),
        ];
        let string = match suffix.display {
            CargoSuffixDisplay::CSD_CARGO_AMOUNT_TEXT => {
                STR_INDUSTRY_VIEW_ACCEPT_CARGO_AMOUNT_SUFFIX
            }
            CargoSuffixDisplay::CSD_CARGO_TEXT => STR_INDUSTRY_VIEW_ACCEPT_CARGO_SUFFIX,
            CargoSuffixDisplay::CSD_CARGO_AMOUNT => STR_INDUSTRY_VIEW_ACCEPT_CARGO_AMOUNT_NOSUFFIX,
            CargoSuffixDisplay::CSD_CARGO => STR_INDUSTRY_VIEW_ACCEPT_CARGO_NOSUFFIX,
            _ => not_reached(),
        };
        get_string(string, params)
    }

    /// Draw the accepted cargoes below the top of `ir`, which moves behind them. Returns whether
    /// there are any.
    fn draw_accepted(&self, ir: &mut Rect, i: IndustryRef, texts: IndustryTexts) -> bool {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let character_height = get_height(FontSize::FS_NORMAL);
        let mut has_accept = false;
        let stockpiling = texts.indspec.callback_mask().any(
            IndustryCallbackMasks::from_element(IndustryCallbackMask::ProductionCargoArrival).with(
                IndustryCallbackMasks::from_element(IndustryCallbackMask::Production256Ticks),
            ),
        );

        for (slot, a) in i.accepted_slots().enumerate() {
            if !is_valid_cargo_type(a.cargo) {
                continue;
            }
            if !has_accept {
                draw(*ir, STR_INDUSTRY_VIEW_REQUIRES);
                ir.top += character_height;
                has_accept = true;
            }

            self.draw_cargo_icon(*ir, a.cargo);

            let mut suffix = texts.get_cargo_suffix(
                CargoSuffixInOut::CARGOSUFFIX_IN,
                CargoSuffixType::CST_VIEW,
                a.cargo,
                slot,
            );
            /* if the industry is not stockpiling then don't show amount in the acceptance display. */
            if !stockpiling {
                suffix.display = match suffix.display {
                    CargoSuffixDisplay::CSD_CARGO_AMOUNT_TEXT => CargoSuffixDisplay::CSD_CARGO_TEXT,
                    CargoSuffixDisplay::CSD_CARGO_AMOUNT => CargoSuffixDisplay::CSD_CARGO,
                    display => display,
                };
            }

            draw_string_in(
                ir.indent(self.label_indent(), rtl),
                &Self::get_accepted_cargo_string(a, &suffix),
                TextStyle::DEFAULT,
            );
            ir.top += character_height;
        }
        has_accept
    }

    /// How far the labels of the cargoes stand behind their icons.
    fn label_indent(&self) -> i32 {
        widget_dimensions().hsep_normal + self.cargo_icon_size.get().width.cast_signed()
    }

    /// Draw the arrow buttons of a line that begins at the top of `ir`.
    fn draw_buttons(&self, ir: Rect, y_offset: i32, line: InfoLine, clickable: (bool, bool)) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let (button_width, _) = button_size();
        let place = ir.indent(self.label_indent(), rtl);
        draw_arrow_buttons(ArrowButtons {
            corner: Point {
                x: place.with_width(button_width, rtl).left,
                y: ir.top + y_offset,
            },
            button_colour: Colours::COLOUR_YELLOW,
            state: if self.clicked_line.get() == line {
                self.clicked_button.get()
            } else {
                0
            },
            clickable_left: clickable.0,
            clickable_right: clickable.1,
        });
    }

    /// Draw the produced cargoes below the top of `ir`, which moves behind them.
    fn draw_produced(&self, ir: &mut Rect, i: IndustryRef, texts: IndustryTexts, has_accept: bool) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let dimensions = widget_dimensions();
        let character_height = get_height(FontSize::FS_NORMAL);
        let (button_width, button_height) = button_size();
        let rates = self.editable.get() == Editability::EA_RATE;
        let line_height = if rates {
            self.cheat_line_height.get()
        } else {
            character_height
        };
        let text_y_offset = (line_height - character_height) / 2;
        let button_y_offset = (line_height - button_height) / 2;
        let mut text_indent = self.label_indent();
        if rates {
            text_indent += button_width + dimensions.hsep_normal;
        }

        let mut first = true;
        for (slot, p) in i.produced_slots().enumerate() {
            if !is_valid_cargo_type(p.cargo) {
                continue;
            }
            if first {
                if has_accept {
                    ir.top += dimensions.vsep_wide;
                }
                let title = if using_wallclock_units(false) {
                    STR_INDUSTRY_VIEW_PRODUCTION_LAST_MINUTE_TITLE
                } else {
                    STR_INDUSTRY_VIEW_PRODUCTION_LAST_MONTH_TITLE
                };
                draw(*ir, title);
                ir.top += character_height;
                if rates {
                    self.production_offset_y.set(ir.top);
                }
                first = false;
            }

            self.draw_cargo_icon(*ir, p.cargo);

            let suffix = texts.get_cargo_suffix(
                CargoSuffixInOut::CARGOSUFFIX_OUT,
                CargoSuffixType::CST_VIEW,
                p.cargo,
                slot,
            );

            let transported = to_percent8(p.last_month.pct_transported().into());
            let text = get_string(
                STR_INDUSTRY_VIEW_TRANSPORTED,
                [
                    Integer(p.cargo.base().into()),
                    Integer(p.last_month.production.into()),
                    String(&suffix.text),
                    Integer(transported.into()),
                ],
            );
            let place = ir.indent(text_indent, rtl).translate(0, text_y_offset);
            draw_string_in(place, &text, TextStyle::DEFAULT);
            /* Let's put out those buttons.. */
            if rates {
                let clickable = (p.rate > 0, p.rate < 255);
                self.draw_buttons(*ir, button_y_offset, InfoLine::of_rate(slot), clickable);
            }
            ir.top += line_height;
        }
    }

    /// Display production multiplier if editable
    fn draw_multiplier(&self, ir: &mut Rect, i: IndustryRef) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let dimensions = widget_dimensions();
        let (button_width, button_height) = button_size();
        let line_height = self.cheat_line_height.get();
        let text_y_offset = (line_height - get_height(FontSize::FS_NORMAL)) / 2;
        let button_y_offset = (line_height - button_height) / 2;
        ir.top += dimensions.vsep_wide;
        self.production_offset_y.set(ir.top);
        let indent = self.label_indent() + button_width + dimensions.hsep_normal;
        let percentage = Integer(production_percentage(i));
        draw_string_in(
            ir.indent(indent, rtl).translate(0, text_y_offset),
            &get_string(STR_INDUSTRY_VIEW_PRODUCTION_LEVEL, [percentage]),
            TextStyle::DEFAULT,
        );
        let clickable = (
            i.prod_level() > PRODLEVEL_MINIMUM,
            i.prod_level() < PRODLEVEL_MAXIMUM,
        );
        self.draw_buttons(*ir, button_y_offset, InfoLine::IL_MULTIPLIER, clickable);
        ir.top += line_height;
    }

    /// `DrawInfo`: draw the text in the `WID_IV_INFO` panel, whose rectangle is `r`. Returns the
    /// expected position of the bottom edge of the panel.
    fn draw_info(&self, r: Rect) -> i32 {
        let dimensions = widget_dimensions();
        let i = self.industry();
        let texts = IndustryTexts {
            ind: Some(i),
            ind_type: i.r#type(),
            indspec: IndustrySpecRef::get(i.r#type()),
        };
        let mut ir = r.shrink(dimensions.framerect);

        /* Use all the available space past the rect, so that we can enlarge the window if needed. */
        ir.bottom = i32::MAX;

        if i.prod_level() == PRODLEVEL_CLOSURE {
            draw(ir, STR_INDUSTRY_VIEW_INDUSTRY_ANNOUNCED_CLOSURE);
            ir.top += get_height(FontSize::FS_NORMAL) + dimensions.vsep_wide;
        }

        let has_accept = self.draw_accepted(&mut ir, i, texts);
        self.draw_produced(&mut ir, i, texts, has_accept);
        if self.editable.get() == Editability::EA_MULTIPLIER {
            self.draw_multiplier(&mut ir, i);
        }

        let coloured = |colour| TextStyle {
            colour,
            ..TextStyle::DEFAULT
        };
        /* Get the extra message for the GUI */
        if texts
            .indspec
            .callback_mask()
            .test(IndustryCallbackMask::WindowMoreText)
        {
            let str = texts.get_more_text(CallbackID::CBID_INDUSTRY_WINDOW_MORE_TEXT);
            if !str.is_empty() {
                ir.top += dimensions.vsep_wide;
                ir.top = draw_string_multi_line(ir, &str, coloured(TextColour::TC_YELLOW));
            }
        }

        if let Some(text) = i.decoded_text() {
            ir.top += dimensions.vsep_wide;
            ir.top = draw_string_multi_line(ir, &text, coloured(TextColour::TC_BLACK));
        }

        /* Return required bottom position, the last pixel row plus some padding. */
        ir.top - 1 + i32::from(dimensions.framerect.bottom)
    }

    /// The line of the panel at a height, if a player may change what it shows.
    #[expect(
        clippy::cast_sign_loss,
        reason = "IsInsideBS casts its arguments to size_t"
    )]
    fn line_at(&self, i: IndustryRef, y: i32) -> InfoLine {
        let (offset, height) = (self.production_offset_y.get(), self.cheat_line_height.get());
        match self.editable.get() {
            Editability::EA_MULTIPLIER
                if is_inside_bs(y as usize, offset as usize, height as usize) =>
            {
                InfoLine::IL_MULTIPLIER
            }

            Editability::EA_RATE if y >= offset => {
                let mut row = (y - offset) / height;
                for (slot, p) in i.produced_slots().enumerate() {
                    if !is_valid_cargo_type(p.cargo) {
                        continue;
                    }
                    row -= 1;
                    if row < 0 {
                        return InfoLine::of_rate(slot);
                    }
                }
                InfoLine::IL_NONE
            }

            _ => InfoLine::IL_NONE,
        }
    }

    /// Halve or double the level or the rate of a line. Returns false at the end of its range.
    fn change_production(&self, i: IndustryRef, line: InfoLine, decrease: bool) -> bool {
        match self.editable.get() {
            Editability::EA_MULTIPLIER => {
                let level = i.prod_level();
                if decrease {
                    if level <= PRODLEVEL_MINIMUM {
                        return false;
                    }
                    i.set_prod_level((level / 2).max(PRODLEVEL_MINIMUM));
                } else {
                    if level >= PRODLEVEL_MAXIMUM {
                        return false;
                    }
                    let level = (u32::from(level) * 2).min(PRODLEVEL_MAXIMUM.into());
                    i.set_prod_level(clamp_to_u8(level.into()));
                }
            }

            Editability::EA_RATE => {
                let rate = i.produced_slot(line.slot()).rate;
                let new_prod = if decrease {
                    if rate == 0 {
                        return false;
                    }
                    rate / 2
                } else {
                    if rate == 255 {
                        return false;
                    }
                    /* a zero production industry is unlikely to give anything but zero, so push it a little bit */
                    let new_prod = if rate == 0 { 1 } else { i64::from(rate) * 2 };
                    clamp_to_u8(new_prod)
                };
                i.set_produced_rate(line.slot(), new_prod);
            }

            _ => not_reached(),
        }
        true
    }

    /// Ask for the level or the rate of a line.
    fn ask_for_production(&self, w: WindowRef, i: IndustryRef, line: InfoLine) {
        self.editbox_line.set(line);
        let (value, caption) = match self.editable.get() {
            Editability::EA_MULTIPLIER => {
                (production_percentage(i), STR_CONFIG_GAME_PRODUCTION_LEVEL)
            }
            Editability::EA_RATE => {
                let rate = i.produced_slot(line.slot()).rate;
                (u64::from(rate) * 8, STR_CONFIG_GAME_PRODUCTION)
            }
            _ => not_reached(),
        };
        show_query_string(
            &get_string(STR_JUST_INT, [Integer(value)]),
            caption,
            10,
            w,
            CharSetFilter::CS_ALPHANUMERAL,
            QueryStringFlags::EMPTY,
        );
    }

    /// A click on the panel.
    fn click_info(&self, w: WindowRef, pt: Point) {
        let i = self.industry();
        let line = self.line_at(i, pt.y);
        if line == InfoLine::IL_NONE {
            return;
        }

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let dimensions = widget_dimensions();
        let (button_width, _) = button_size();
        let panel = w.widget(WID_IV_INFO).expect("the window has a panel");
        let r = panel
            .get_current_rect()
            .shrink(dimensions.framerect)
            .indent(self.label_indent(), rtl);

        if r.with_width(button_width, rtl).contains(pt) {
            /* Clicked buttons, decrease or increase production */
            let decrease = r.with_width(button_width / 2, rtl).contains(pt);
            if !self.change_production(i, line, decrease) {
                return;
            }

            update_industry_production(i);
            w.set_dirty();
            w.set_timeout();
            self.clicked_line.set(line);
            self.clicked_button.set(if decrease == rtl { 2 } else { 1 });
        } else if r
            .indent(button_width + dimensions.hsep_normal, rtl)
            .contains(pt)
        {
            /* clicked the text */
            self.ask_for_production(w, i, line);
        }
    }
}

impl WindowHandler for IndustryViewWindow {
    fn on_init(&self, _w: WindowRef) {
        /* This only used when the cheat to alter industry production is enabled */
        let (_, button_height) = button_size();
        self.cheat_line_height.set(
            (button_height + widget_dimensions().vsep_normal).max(get_height(FontSize::FS_NORMAL)),
        );
        self.cargo_icon_size.set(get_largest_cargo_icon_size());
    }

    fn on_paint(&self, w: WindowRef) {
        w.draw_widgets();

        if w.is_shaded() {
            return; // Don't draw anything when the window is shaded.
        }

        let panel = w.widget(WID_IV_INFO).expect("the window has a panel");
        let r = panel.get_current_rect();
        let expected = self.draw_info(r);
        if expected != r.bottom {
            self.info_height.set(expected - r.top + 1);
            w.re_init(0, 0, false);
        }
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_IV_CAPTION {
            let industry = Integer(self.industry.base().into());
            return get_string(STR_INDUSTRY_VIEW_CAPTION, [industry]);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_IV_INFO {
            size.size.height = self.info_height.get().cast_unsigned();
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_IV_INFO => self.click_info(w, pt),

            WID_IV_GOTO => {
                let tile = self.industry().location_center_tile();
                if ctrl_pressed() {
                    show_extra_viewport_window(tile);
                } else {
                    scroll_main_window_to_tile(tile, false);
                }
            }

            WID_IV_DISPLAY => show_industry_cargoes_window(self.industry().r#type()),

            WID_IV_GRAPH => show_industry_production_graph(w.window_number()),

            _ => {}
        }
    }

    fn on_timeout(&self, w: WindowRef) {
        self.clicked_line.set(InfoLine::IL_NONE);
        self.clicked_button.set(0);
        w.set_dirty();
    }

    fn on_resize(&self, w: WindowRef) {
        if w.viewport().is_some() {
            w.viewport_widget(WID_IV_VIEWPORT)
                .update_viewport_coordinates(w);

            let tile = self.industry().location_center_tile();
            let _ = scroll_window_to_tile(tile, w, true); // Re-center viewport.
        }
    }

    fn on_mouse_wheel(&self, w: WindowRef, wheel: i32, widget: WidgetID) {
        if widget != WID_IV_VIEWPORT {
            return;
        }
        if settings_client().gui.scrollwheel_scrolling.get()
            != ScrollWheelScrollingSetting::SWS_OFF.to_underlying()
        {
            let how = if wheel < 0 {
                ZoomStateChange::ZOOM_IN
            } else {
                ZoomStateChange::ZOOM_OUT
            };
            do_zoom_in_out_window(how, w);
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "both values are clamped to a uint8_t"
    )]
    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str.filter(|str| !str.is_empty()) else {
            return;
        };

        let i = self.industry();
        let Some(value) = parse_integer_clamped(str, 10) else {
            return;
        };
        // `RoundDivSU` takes the unsigned value as an int.
        let divided = |a: u32, b| round_div_su(a.cast_signed(), b).cast_unsigned();
        match self.editbox_line.get() {
            InfoLine::IL_NONE => not_reached(),

            InfoLine::IL_MULTIPLIER => {
                let level = divided(value.wrapping_mul(PRODLEVEL_DEFAULT.into()), 100);
                let level = clamp_u(level, PRODLEVEL_MINIMUM.into(), PRODLEVEL_MAXIMUM.into());
                i.set_prod_level(level as u8);
            }

            line => {
                let rate = clamp_u(divided(value, 8), 0, 255);
                i.set_produced_rate(line.slot(), rate as u8);
            }
        }
        update_industry_production(i);
        w.set_dirty();
    }

    fn on_invalidate_data(&self, _w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        let ind = IndustrySpecRef::get(self.industry().r#type());
        self.editable.set(if !is_production_alterable(ind) {
            Editability::EA_NONE
        } else if ind.uses_original_economy() {
            Editability::EA_MULTIPLIER
        } else {
            Editability::EA_RATE
        });
    }

    fn is_newgrf_inspectable(&self, _w: WindowRef) -> bool {
        is_newgrf_inspectable(GrfSpecFeature::GSF_INDUSTRIES, self.industry.base().into())
    }

    fn show_newgrf_inspect_window(&self, _w: WindowRef) {
        crate::newgrf_debug_gui::show_newgrf_inspect_window(
            GrfSpecFeature::GSF_INDUSTRIES,
            self.industry.base().into(),
            0,
        );
    }
}

/// The spacing of the lines in the panel.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's SetMinimalTextLines takes a uint8_t"
)]
const INFO_SPACING: u8 = WidgetDimensions::UNSCALED.framerect.vertical() as u8;

/// `_nested_industry_view_widgets`: widget definition of the view industry gui.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_INDUSTRY_VIEW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_CREAM),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_CREAM, WID_IV_CAPTION),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_CREAM, WID_IV_GOTO), set_aspect(WidgetDimensions::ASPECT_LOCATION, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_GOTO_LOCATION, STR_INDUSTRY_VIEW_LOCATION_TOOLTIP),
        nwidget(WidgetType::WWT_DEBUGBOX, Colours::COLOUR_CREAM),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_CREAM),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_CREAM),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_CREAM),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_CREAM),
        nwidget(WidgetType::WWT_INSET, Colours::COLOUR_CREAM), set_padding(2, 2, 2, 2),
            nwidget_id(WidgetType::NWID_VIEWPORT, Colours::INVALID_COLOUR, WID_IV_VIEWPORT), set_minimal_size(254, 86), set_fill(1, 0), set_resize(1, 1),
        end_container(),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_CREAM, WID_IV_INFO), set_minimal_size(260, 0), set_minimal_text_lines(2, INFO_SPACING, FontSize::FS_NORMAL), set_resize(1, 0),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_CREAM, WID_IV_DISPLAY), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_INDUSTRY_DISPLAY_CHAIN, STR_INDUSTRY_DISPLAY_CHAIN_TOOLTIP),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_CREAM, WID_IV_GRAPH), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_INDUSTRY_VIEW_CARGO_GRAPH, STR_INDUSTRY_VIEW_CARGO_GRAPH_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_CREAM),
    end_container(),
];

/// `_industry_view_desc`: window definition of the view industry gui.
pub(crate) static INDUSTRY_VIEW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_industry",
    (260, 120),
    WindowClass::WC_INDUSTRY_VIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_INDUSTRY_VIEW_WIDGETS,
);

/// `ShowIndustryViewWindow`: open the window of an industry.
pub(crate) fn show_industry_view_window(industry: IndustryID) {
    let number = window_number_of(industry);
    let _ = allocate_window_desc_front(&INDUSTRY_VIEW_DESC, number, IndustryViewWindow::open);
}
