/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The window to fund, prospect or, in the scenario editor, build industries.

use crate::industry_gui::show_industry_cargoes_window;
use crate::misc_gui::show_query;
use crate::newgrf_badge_gui::{draw_badge_column, draw_badge_name_list};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::{CargoType, is_valid_cargo_type};
use openttd_kernels::gfx_type::{Colours, FontSize, PixelColour, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    CargoSuffix, CargoSuffixInOut, CargoSuffixType, CmdBuildIndustry, CommandCallback, CompanyRef,
    Dimension, Fill, GUIBadgeClasses, HighLightStyle, IndustryAvailabilityCallType,
    IndustrySpecRef, IndustryTexts, IntervalTimer, NWidgetPart, PAL_NONE, PC_BLACK, PC_WHITE,
    Point, PostedCommand, QueryCallback, QueryCallbackProc, Rect, RustWindowDesc,
    SPR_CURSOR_INDUSTRY, SZSP_HORIZONTAL, TextStyle, WidgetID, WidgetSize, WidgetType, WindowCell,
    WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, append_get_string, append_list_separator,
    bring_window_to_front_by_id, build_industry_in_editor, callback_window, cargo_spec_get,
    create_many_random_industries, draw_string_in, draw_string_multi_line, game_mode,
    get_encoded_string, get_height, get_industry_probability_callback, get_industry_type_count,
    get_param_max_digits, get_string, get_string_bounding_box, get_string_id_bounding_box,
    gfx_fill_rect, handle_place_push_button, interactive_random, interactive_random_range,
    local_company, maxdim, new_window, remove_all_industries, reset_object_to_place,
    settings_client, settings_game, sorted_industry_types, widget_dimensions,
};
use openttd_kernels::industry_type::IndustryType;
use openttd_kernels::language::current_text_dir;
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::newgrf_callbacks::{CallbackID, IndustryCallbackMask};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::{native_assert, shared};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::table::strings::{
    STR_ERROR_CAN_T_CONSTRUCT_THIS_INDUSTRY, STR_FUND_INDUSTRY_BUILD_NEW_INDUSTRY,
    STR_FUND_INDUSTRY_CAPTION, STR_FUND_INDUSTRY_FUND_NEW_INDUSTRY,
    STR_FUND_INDUSTRY_INDUSTRY_BUILD_COST, STR_FUND_INDUSTRY_MANY_RANDOM_INDUSTRIES,
    STR_FUND_INDUSTRY_MANY_RANDOM_INDUSTRIES_CAPTION,
    STR_FUND_INDUSTRY_MANY_RANDOM_INDUSTRIES_QUERY,
    STR_FUND_INDUSTRY_MANY_RANDOM_INDUSTRIES_TOOLTIP, STR_FUND_INDUSTRY_PROSPECT_NEW_INDUSTRY,
    STR_FUND_INDUSTRY_REMOVE_ALL_INDUSTRIES, STR_FUND_INDUSTRY_REMOVE_ALL_INDUSTRIES_CAPTION,
    STR_FUND_INDUSTRY_REMOVE_ALL_INDUSTRIES_QUERY, STR_FUND_INDUSTRY_REMOVE_ALL_INDUSTRIES_TOOLTIP,
    STR_FUND_INDUSTRY_SELECTION_TOOLTIP, STR_INDUSTRY_DISPLAY_CHAIN,
    STR_INDUSTRY_DISPLAY_CHAIN_TOOLTIP, STR_INDUSTRY_VIEW_CARGO_LIST_EXTENSION,
    STR_INDUSTRY_VIEW_PRODUCES_N_CARGO, STR_INDUSTRY_VIEW_REQUIRES_N_CARGO, STR_JUST_COMMA,
    STR_JUST_NOTHING, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_matrix_data_tip,
    set_minimal_size, set_resize, set_scrollbar, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_DPI_CREATE_RANDOM_INDUSTRIES_WIDGET, WID_DPI_DISPLAY_WIDGET, WID_DPI_FUND_WIDGET,
    WID_DPI_INFOPANEL, WID_DPI_MATRIX_WIDGET, WID_DPI_REMOVE_ALL_INDUSTRIES_WIDGET,
    WID_DPI_SCENARIO_EDITOR_PANE, WID_DPI_SCROLLBAR,
};
use std::cell::Cell;

/// `BuildIndustryWindow`: build (fund or prospect) a new industry.
struct BuildIndustryWindow {
    /// industry corresponding to the above index
    selected_type: Cell<IndustryType>,
    /// List of industries.
    list: WindowCell<Vec<IndustryType>>,
    /// Availability state of the selected industry.
    enabled: Cell<bool>,
    /// Dimension of the legend 'blob'.
    legend: Cell<Dimension>,
    badge_classes: WindowCell<GUIBadgeClasses>,
    _update_interval: IntervalTimer<Self>,
}

/// The largest allowed minimum-width of the window, given in line heights
const MAX_MINWIDTH_LINEHEIGHTS: u32 = 20;

/// Whether raw industries can only be prospected, and never in the scenario editor.
fn is_prospected(indsp: IndustrySpecRef) -> bool {
    game_mode() != GameMode::GM_EDITOR
        && settings_game().construction.raw_industry_construction.get() == 2
        && indsp.is_raw_industry()
}

/// `MakeCargoListString`: build a string of cargo names with suffixes attached.
///
/// This is distinct from the `CARGO_LIST` string formatting code in two ways:
///  - This cargo list uses the order defined by the industry, rather than alphabetic.
///  - NewGRF-supplied suffix strings can be attached to each cargo.
///
/// `cargolist` are the cargoes to display, `cargo_suffix` the suffixes to attach to each cargo, and
/// `prefixstr` is the string to use for the first item.
fn make_cargo_list_string(
    cargolist: &[CargoType],
    cargo_suffix: &[CargoSuffix],
    prefixstr: StringID,
) -> Vec<u8> {
    native_assert!(cargolist.len() == cargo_suffix.len());

    let mut cargostring = Vec::new();
    for (&cargo, suffix) in cargolist.iter().zip(cargo_suffix) {
        if !is_valid_cargo_type(cargo) {
            continue;
        }

        if !cargostring.is_empty() {
            append_list_separator(&mut cargostring);
        }
        let name = Integer(cargo_spec_get(cargo).name().base().into());
        append_get_string(
            &mut cargostring,
            STR_INDUSTRY_VIEW_CARGO_LIST_EXTENSION,
            [name, String(&suffix.text)],
        );
    }

    if cargostring.is_empty() {
        append_get_string(&mut cargostring, STR_JUST_NOTHING, []);
    }
    get_string(prefixstr, [String(&cargostring)])
}

/// The texts of the accepted and of the produced cargoes of a type.
fn cargo_strings(texts: IndustryTexts) -> [Vec<u8>; 2] {
    [
        (
            CargoSuffixInOut::CARGOSUFFIX_IN,
            texts.indspec.accepted_cargoes(),
            STR_INDUSTRY_VIEW_REQUIRES_N_CARGO,
        ),
        (
            CargoSuffixInOut::CARGOSUFFIX_OUT,
            texts.indspec.produced_cargoes(),
            STR_INDUSTRY_VIEW_PRODUCES_N_CARGO,
        ),
    ]
    .map(|(use_input, cargoes, prefixstr)| {
        let suffixes = texts.get_all_cargo_suffixes(use_input, CargoSuffixType::CST_FUND, &cargoes);
        make_cargo_list_string(&cargoes, &suffixes, prefixstr)
    })
}

/// What the callbacks for the texts of a type are asked about, without an industry.
const fn texts_of(ind_type: IndustryType, indspec: IndustrySpecRef) -> IndustryTexts {
    IndustryTexts {
        ind: None,
        ind_type,
        indspec,
    }
}

/// A style that differs from that of `DrawString` in its colour.
const fn coloured(colour: TextColour) -> TextStyle {
    TextStyle {
        colour,
        ..TextStyle::DEFAULT
    }
}

impl BuildIndustryWindow {
    /// The constructor.
    fn open() -> WindowRef {
        new_window(
            &BUILD_INDUSTRY_DESC,
            |w| Self {
                selected_type: Cell::new(IndustryType::IT_INVALID),
                list: WindowCell::new(Vec::new()),
                enabled: Cell::new(false),
                legend: Cell::new(Dimension::default()),
                badge_classes: WindowCell::new(GUIBadgeClasses::EMPTY),
                _update_interval: IntervalTimer::new(w, 3000, |this: &Self, w, _| {
                    if game_mode() == GameMode::GM_EDITOR {
                        return;
                    }
                    if this.selected_type.get() == IndustryType::IT_INVALID {
                        return;
                    }

                    let enabled = this.enabled.get();
                    this.update_availability();
                    if enabled != this.enabled.get() {
                        this.set_buttons(w);
                        w.set_dirty();
                    }
                }),
            },
            |this, w| {
                w.create_nested_tree();
                /* Show scenario editor tools in editor. */
                if game_mode() != GameMode::GM_EDITOR {
                    w.set_displayed_plane(WID_DPI_SCENARIO_EDITOR_PANE, SZSP_HORIZONTAL);
                }
                w.finish_init_nested(WindowNumber::from_base(0));

                this.set_buttons(w);
            },
        )
    }

    /// `UpdateAvailability`.
    fn update_availability(&self) {
        let selected_type = self.selected_type.get();
        self.enabled.set(
            selected_type != IndustryType::IT_INVALID
                && (game_mode() == GameMode::GM_EDITOR
                    || get_industry_probability_callback(
                        selected_type,
                        IndustryAvailabilityCallType::IACT_USERCREATION,
                        1,
                    ) > 0),
        );
    }

    /// `SetupArrays`.
    fn setup_arrays(&self, w: WindowRef) {
        self.list.with_mut(|list| {
            list.clear();

            /* Fill the arrays with industries.
             * The tests performed after the enabled allow to load the industries
             * In the same way they are inserted by grf (if any)
             */
            for ind in sorted_industry_types() {
                let indsp = IndustrySpecRef::get(ind);
                if indsp.enabled() {
                    /* Rule is that editor mode loads all industries.
                     * In game mode, all non raw industries are loaded too
                     * and raw ones are loaded only when setting allows it */
                    let construction = &settings_game().construction;
                    if game_mode() != GameMode::GM_EDITOR
                        && indsp.is_raw_industry()
                        && construction.raw_industry_construction.get() == 0
                    {
                        /* Unselect if the industry is no longer in the list */
                        if self.selected_type.get() == ind {
                            self.selected_type.set(IndustryType::IT_INVALID);
                        }
                        continue;
                    }

                    list.push(ind);
                }
            }

            /* First industry type is selected if the current selection is invalid. */
            if self.selected_type.get() == IndustryType::IT_INVALID
                && let Some(&first) = list.first()
            {
                self.selected_type.set(first);
            }
        });

        self.update_availability();

        let count = self.list.with(Vec::len);
        w.scrollbar(WID_DPI_SCROLLBAR).set_count(count);
    }

    /// `SetButtons`: update status of the fund and display-chain widgets.
    fn set_buttons(&self, w: WindowRef) {
        let is_selected = self.selected_type.get() != IndustryType::IT_INVALID;
        let enabled = self.enabled.get();
        w.set_widget_disabled_state(WID_DPI_FUND_WIDGET, is_selected && !enabled);
        w.set_widget_disabled_state(WID_DPI_DISPLAY_WIDGET, !is_selected && enabled);
    }

    /// The size of the panel with the cargoes of the selected type.
    fn update_info_panel_size(&self, size: &mut WidgetSize) {
        let character_height = get_height(FontSize::FS_NORMAL).cast_unsigned();
        /* Extra line for cost outside of editor. */
        let height = 2 + u32::from(game_mode() != GameMode::GM_EDITOR);
        // Of the accepted and of the produced cargoes.
        let mut extra_lines = [0_u32; 2];
        let mut extra_lines_newgrf = 0;
        let max_minwidth = character_height.wrapping_mul(MAX_MINWIDTH_LINEHEIGHTS);
        let mut d = Dimension::default();
        // The callbacks can show an error, so the list is not borrowed meanwhile.
        for place in 0..self.list.with(Vec::len) {
            let Some(indtype) = self.list.with(|list| list.get(place).copied()) else {
                break;
            };
            let indsp = IndustrySpecRef::get(indtype);

            /* Measure the accepted and the produced cargoes, if any. */
            let strings = cargo_strings(texts_of(indtype, indsp));
            for (extra_lines, cargostring) in extra_lines.iter_mut().zip(&strings) {
                let mut strdim = get_string_bounding_box(cargostring, FontSize::FS_NORMAL);
                if strdim.width > max_minwidth {
                    *extra_lines = (*extra_lines).max(strdim.width / max_minwidth + 1);
                    strdim.width = max_minwidth;
                }
                d = maxdim(d, strdim);
            }

            if indsp.has_grf_file() {
                /* Reserve a few extra lines for text from an industry NewGRF. */
                extra_lines_newgrf = 4;
            }
        }

        /* Set it to something more sane :) */
        let height = height + extra_lines[1] + extra_lines[0] + extra_lines_newgrf;
        size.size.height = height
            .wrapping_mul(character_height)
            .wrapping_add(size.padding.height);
        size.size.width = d.width.wrapping_add(size.padding.width);
    }

    /// Draw the list of types.
    fn draw_matrix(&self, w: WindowRef, r: Rect) {
        let dimensions = widget_dimensions();
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let step_height = w.resize().step_height.cast_signed();
        let legend = self.legend.get();
        let (legend_width, legend_height) =
            (legend.width.cast_signed(), legend.height.cast_signed());
        let mut text = r.with_height(step_height, false).shrink(dimensions.matrix);
        let mut icon = text.with_width(legend_width, rtl);
        text = text.indent(legend_width + dimensions.hsep_wide, rtl);

        /* Vertical offset for legend icon. */
        icon.top = r.top + (step_height - legend_height + 1) / 2;
        icon.bottom = icon.top + legend_height - 1;

        self.badge_classes.with(|badge_classes| {
            let column_width = |column: usize| {
                let width = badge_classes.column_widths.get(column).copied();
                width.unwrap_or(0).cast_signed()
            };
            self.list.with(|list| {
                let vscroll = w.scrollbar(WID_DPI_SCROLLBAR);
                for &r#type in &list[vscroll.visible_range(list.len())] {
                    let selected = self.selected_type.get() == r#type;
                    let indsp = IndustrySpecRef::get(r#type);

                    let mut tr = text;
                    for (column, end) in [(0, rtl), (1, !rtl)] {
                        let width = column_width(column);
                        if width > 0 {
                            draw_badge_column(
                                tr.with_width(width, end),
                                0,
                                badge_classes,
                                indsp.badges(),
                                GrfSpecFeature::GSF_INDUSTRIES,
                                None,
                                PAL_NONE,
                            );
                            tr = tr.indent(width, end);
                        }
                    }

                    /* Draw the name of the industry in white is selected, otherwise, in orange */
                    let (colour, frame) = if selected {
                        (TextColour::TC_WHITE, PC_WHITE)
                    } else {
                        (TextColour::TC_ORANGE, PC_BLACK)
                    };
                    draw_string_in(tr, &get_string(indsp.name(), []), coloured(colour));
                    gfx_fill_rect(icon, Fill::Opaque(frame));
                    gfx_fill_rect(
                        icon.shrink(dimensions.bevel),
                        Fill::Opaque(PixelColour {
                            p: indsp.map_colour(),
                        }),
                    );
                    let count = Integer(get_industry_type_count(r#type).into());
                    draw_string_in(
                        tr,
                        &get_string(STR_JUST_COMMA, [count]),
                        TextStyle {
                            colour: TextColour::TC_BLACK,
                            align: StringAlignment::SA_RIGHT,
                            fontsize: FontSize::FS_SMALL,
                            ..TextStyle::DEFAULT
                        },
                    );

                    text = text.translate(0, step_height);
                    icon = icon.translate(0, step_height);
                }
            });
        });
    }

    /// Draw the cost, the cargoes, the badges and the additional text of the selected type.
    fn draw_info_panel(&self, r: Rect) {
        let mut ir = r.shrink(widget_dimensions().framerect);

        let selected_type = self.selected_type.get();
        if selected_type == IndustryType::IT_INVALID {
            let text = get_string(STR_FUND_INDUSTRY_MANY_RANDOM_INDUSTRIES_TOOLTIP, []);
            let _ = draw_string_multi_line(ir, &text, TextStyle::DEFAULT);
            return;
        }

        let indsp = IndustrySpecRef::get(selected_type);

        if game_mode() != GameMode::GM_EDITOR {
            let cost = Integer(indsp.get_construction_cost().cast_unsigned());
            let text = get_string(STR_FUND_INDUSTRY_INDUSTRY_BUILD_COST, [cost]);
            draw_string_in(ir, &text, TextStyle::DEFAULT);
            ir.top += get_height(FontSize::FS_NORMAL);
        }

        /* Draw the accepted and the produced cargoes, if any. Otherwise, will print "Nothing". */
        let texts = texts_of(selected_type, indsp);
        for cargostring in cargo_strings(texts) {
            ir.top = draw_string_multi_line(ir, &cargostring, TextStyle::DEFAULT);
        }

        ir.top = draw_badge_name_list(ir, indsp.badges());

        /* Get the additional purchase info text, if it has not already been queried. */
        if indsp
            .callback_mask()
            .test(IndustryCallbackMask::FundMoreText)
        {
            let str = texts.get_more_text(CallbackID::CBID_INDUSTRY_FUND_MORE_TEXT);
            if !str.is_empty() {
                let _ = draw_string_multi_line(ir, &str, coloured(TextColour::TC_YELLOW));
            }
        }
    }
}

/// `AskManyRandomIndustriesCallback`.
static ASK_MANY_RANDOM_INDUSTRIES_CALLBACK: QueryCallback = QueryCallback(|_, confirmed| {
    if confirmed {
        create_many_random_industries();
    }
});

/// `AskRemoveAllIndustriesCallback`.
static ASK_REMOVE_ALL_INDUSTRIES_CALLBACK: QueryCallback = QueryCallback(|_, confirmed| {
    if confirmed {
        remove_all_industries();
    }
});

impl WindowHandler for BuildIndustryWindow {
    fn on_init(&self, w: WindowRef) {
        self.badge_classes
            .with_mut(|classes| *classes = GUIBadgeClasses::new(GrfSpecFeature::GSF_INDUSTRIES));

        /* Width of the legend blob -- slightly larger than the smallmap legend blob. */
        let height = get_height(FontSize::FS_SMALL).cast_unsigned();
        self.legend.set(Dimension {
            width: height * 9 / 6,
            height,
        });

        self.setup_arrays(w);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        match widget {
            WID_DPI_MATRIX_WIDGET => {
                let max_digits = Integer(get_param_max_digits(4, FontSize::FS_NORMAL));
                let count = get_string(STR_JUST_COMMA, [max_digits]);
                let count = get_string_bounding_box(&count, FontSize::FS_SMALL);
                let mut d = self.list.with(|list| {
                    list.iter().fold(Dimension::default(), |d, &indtype| {
                        let name = IndustrySpecRef::get(indtype).name();
                        maxdim(d, get_string_id_bounding_box(name, FontSize::FS_NORMAL))
                    })
                });
                let legend = self.legend.get();
                let height = legend.height.max(d.height).max(count.height);
                let height = height.wrapping_add(padding.height);
                size.fill.height = height;
                size.resize.height = height;
                let dimensions = widget_dimensions();
                d.width = d
                    .width
                    .wrapping_add(
                        self.badge_classes
                            .with(GUIBadgeClasses::get_total_columns_width),
                    )
                    .wrapping_add(legend.width)
                    .wrapping_add_signed(dimensions.hsep_wide)
                    .wrapping_add_signed(dimensions.hsep_normal)
                    .wrapping_add(count.width)
                    .wrapping_add(padding.width);
                d.height = height.wrapping_mul(5);
                size.size = maxdim(size.size, d);
            }

            WID_DPI_INFOPANEL => self.update_info_panel_size(size),

            WID_DPI_FUND_WIDGET => {
                let mut d = [
                    STR_FUND_INDUSTRY_BUILD_NEW_INDUSTRY,
                    STR_FUND_INDUSTRY_PROSPECT_NEW_INDUSTRY,
                    STR_FUND_INDUSTRY_FUND_NEW_INDUSTRY,
                ]
                .into_iter()
                .map(|text| get_string_id_bounding_box(text, FontSize::FS_NORMAL))
                .fold(Dimension::default(), maxdim);
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            _ => {}
        }
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget != WID_DPI_FUND_WIDGET {
            return WindowRef::base_get_widget_string(stringid);
        }

        /* Raw industries might be prospected. Show this fact by changing the string
         * In Editor, you just build, while ingame, or you fund or you prospect */
        let selected_type = self.selected_type.get();
        let text = if game_mode() == GameMode::GM_EDITOR {
            /* We've chosen many random industries but no industries have been specified */
            STR_FUND_INDUSTRY_BUILD_NEW_INDUSTRY
        } else if selected_type != IndustryType::IT_INVALID
            && is_prospected(IndustrySpecRef::get(selected_type))
        {
            STR_FUND_INDUSTRY_PROSPECT_NEW_INDUSTRY
        } else {
            STR_FUND_INDUSTRY_FUND_NEW_INDUSTRY
        };
        get_string(text, [])
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_DPI_MATRIX_WIDGET => self.draw_matrix(w, r),
            WID_DPI_INFOPANEL => self.draw_info_panel(r),
            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        let ask = |caption, message, callback| {
            native_assert!(game_mode() == GameMode::GM_EDITOR);
            w.handle_button_click(widget);
            show_query(
                get_encoded_string(caption, &[]),
                get_encoded_string(message, &[]),
                None,
                Some(QueryCallbackProc::Rust(callback)),
                false,
            );
        };
        let selected_type = self.selected_type.get();
        match widget {
            WID_DPI_CREATE_RANDOM_INDUSTRIES_WIDGET => ask(
                STR_FUND_INDUSTRY_MANY_RANDOM_INDUSTRIES_CAPTION,
                STR_FUND_INDUSTRY_MANY_RANDOM_INDUSTRIES_QUERY,
                &ASK_MANY_RANDOM_INDUSTRIES_CALLBACK,
            ),

            WID_DPI_REMOVE_ALL_INDUSTRIES_WIDGET => ask(
                STR_FUND_INDUSTRY_REMOVE_ALL_INDUSTRIES_CAPTION,
                STR_FUND_INDUSTRY_REMOVE_ALL_INDUSTRIES_QUERY,
                &ASK_REMOVE_ALL_INDUSTRIES_CALLBACK,
            ),

            WID_DPI_MATRIX_WIDGET => {
                let clicked = self.list.with(|list| {
                    let vscroll = w.scrollbar(WID_DPI_SCROLLBAR);
                    let place = vscroll.scrolled_item(list.len(), pt.y, w, widget, 0, -1);
                    place.map(|place| list[place])
                });
                // Is it within the boundaries of available data?
                let Some(clicked) = clicked else {
                    return;
                };
                self.selected_type.set(clicked);
                self.update_availability();

                w.set_dirty();

                if callback_window() == Some(w)
                    && (is_prospected(IndustrySpecRef::get(clicked)) || !self.enabled.get())
                {
                    /* Reset the button state if going to prospecting or "build many industries" */
                    w.raise_buttons(false);
                    reset_object_to_place();
                }

                self.set_buttons(w);
                if self.enabled.get() && click_count > 1 {
                    self.on_click(w, pt, WID_DPI_FUND_WIDGET, 1);
                }
            }

            WID_DPI_DISPLAY_WIDGET if selected_type != IndustryType::IT_INVALID => {
                show_industry_cargoes_window(selected_type);
            }

            WID_DPI_FUND_WIDGET if selected_type != IndustryType::IT_INVALID => {
                if is_prospected(IndustrySpecRef::get(selected_type)) {
                    CmdBuildIndustry {
                        tile: TileIndex::from_base(0),
                        it: selected_type,
                        first_layout: 0,
                        fund: false,
                        seed: interactive_random(),
                    }
                    .post(
                        STR_ERROR_CAN_T_CONSTRUCT_THIS_INDUSTRY,
                        CommandCallback::NONE,
                    );
                    w.handle_button_click(WID_DPI_FUND_WIDGET);
                } else {
                    handle_place_push_button(
                        w,
                        WID_DPI_FUND_WIDGET,
                        SPR_CURSOR_INDUSTRY,
                        HighLightStyle::HT_RECT,
                    );
                }
            }

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        /* Adjust the number of items in the matrix depending of the resize */
        let vscroll = w.scrollbar(WID_DPI_SCROLLBAR);
        vscroll.set_capacity_from_widget(w, WID_DPI_MATRIX_WIDGET, 0);
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original casts the number of layouts to uint32_t"
    )]
    fn on_place_object(&self, _w: WindowRef, pt: Point, tile: TileIndex) {
        /* We do not need to protect ourselves against "Random Many Industries" in this mode */
        let it = self.selected_type.get();
        let indsp = IndustrySpecRef::get(it);
        let layouts = indsp.layout_count() as u32;
        // The seed is drawn before the layout.
        let seed = interactive_random();
        let build = CmdBuildIndustry {
            tile,
            it,
            first_layout: interactive_random_range(layouts),
            fund: false,
            seed,
        };

        let success = if game_mode() == GameMode::GM_EDITOR {
            // Without a town the tool stays.
            build_industry_in_editor(build, indsp, pt)
        } else {
            build.post(
                STR_ERROR_CAN_T_CONSTRUCT_THIS_INDUSTRY,
                CommandCallback::NONE,
            )
        };

        /* If an industry has been built, just reset the cursor and the system */
        if success && !settings_client().gui.persistent_buildingtools.get() {
            reset_object_to_place();
        }
    }

    fn on_timeout(&self, w: WindowRef) {
        w.raise_buttons(false);
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        w.raise_buttons(false);
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        self.setup_arrays(w);
        self.set_buttons(w);
        w.set_dirty();
    }
}

/// `_nested_build_industry_widgets`.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_INDUSTRY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_FUND_INDUSTRY_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    nwidget_id(WidgetType::NWID_SELECTION, Colours::COLOUR_DARK_GREEN, WID_DPI_SCENARIO_EDITOR_PANE),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_DARK_GREEN, WID_DPI_CREATE_RANDOM_INDUSTRIES_WIDGET), set_minimal_size(0, 12), set_fill(1, 0), set_resize(1, 0),
                    set_string_tip(STR_FUND_INDUSTRY_MANY_RANDOM_INDUSTRIES, STR_FUND_INDUSTRY_MANY_RANDOM_INDUSTRIES_TOOLTIP),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_DARK_GREEN, WID_DPI_REMOVE_ALL_INDUSTRIES_WIDGET), set_minimal_size(0, 12), set_fill(1, 0), set_resize(1, 0),
                    set_string_tip(STR_FUND_INDUSTRY_REMOVE_ALL_INDUSTRIES, STR_FUND_INDUSTRY_REMOVE_ALL_INDUSTRIES_TOOLTIP),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_DARK_GREEN, WID_DPI_MATRIX_WIDGET), set_matrix_data_tip(1, 0, STR_FUND_INDUSTRY_SELECTION_TOOLTIP), set_fill(1, 0), set_resize(1, 1), set_scrollbar(WID_DPI_SCROLLBAR),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_DARK_GREEN, WID_DPI_SCROLLBAR),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_DPI_INFOPANEL), set_resize(1, 0),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_DARK_GREEN, WID_DPI_DISPLAY_WIDGET), set_fill(1, 0), set_resize(1, 0),
                set_string_tip(STR_INDUSTRY_DISPLAY_CHAIN, STR_INDUSTRY_DISPLAY_CHAIN_TOOLTIP),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_DARK_GREEN, WID_DPI_FUND_WIDGET), set_fill(1, 0), set_resize(1, 0),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
];

/// `_build_industry_desc`: window definition of the dynamic place industries gui.
pub(crate) static BUILD_INDUSTRY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_industry",
    (170, 212),
    WindowClass::WC_BUILD_INDUSTRY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_INDUSTRY_WIDGETS,
);

/// `ShowBuildIndustryWindow`: open the window to fund an industry.
pub(crate) fn show_build_industry_window() {
    if game_mode() != GameMode::GM_EDITOR && !CompanyRef::is_valid_id(local_company(shared())) {
        return;
    }
    let number = WindowNumber::from_base(0);
    if bring_window_to_front_by_id(WindowClass::WC_BUILD_INDUSTRY, number).is_some() {
        return;
    }
    BuildIndustryWindow::open();
}
