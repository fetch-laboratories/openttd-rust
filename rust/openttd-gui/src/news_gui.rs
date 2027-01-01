/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI functions related to news messages (`news_gui.cpp`): `NewsWindow`, `MessageHistoryWindow`
//! and their six window descriptions. The news queue and its cursors live in
//! `openttd-kernels/src/news_gui.rs`.

use crate::engine_gui::get_engine_info_string;
use crate::group_gui::show_company_group_for_vehicle;
use crate::rail_gui::pip;
use crate::vehicle_gui::view_window::show_vehicle_view_window;
use crate::viewport_gui::show_extra_viewport_window;
use openttd_core::string_type::{StringValidationSetting, StringValidationSettings};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, Fill, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, CalendarTime, EngineImageType, EngineNameContext, EnginePicture,
    IndustryRef, IntervalTimer, NWidgetDisplayFlag, NWidgetPart, NewsId, PALETTE_NEWSPAPER,
    PC_BLACK, PC_GREY, PC_WHITE, Point, Rect, RectPadding, RustWindowDesc, SPR_GRADIENT, SZSP_NONE,
    StationRef, TextStyle, TownRef, VehicleRef, VehicleType, ViewportFocus, WidgetDimensions,
    WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags, WindowFlag, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, World, add_dirty_block, centre_bounds,
    clear_forced_news, close_window_by_id, convert_ymd_to_date, ctrl_pressed, current_text_dir,
    decrement_news_duration, draw_caption, draw_company_manager_face, draw_string,
    draw_string_multi_line, draw_vehicle_engine, find_window_by_class, find_window_by_id,
    for_each_news_in_range, get_engine_category_name, get_engine_palette, get_height,
    get_scaled_sprite_size, get_string, get_string_bounding_box, get_string_height,
    get_string_multi_line_bounding_box, gfx_fill_rect, is_bus, local_company, make_valid, maxdim,
    new_window, news_id_at, news_is_empty, news_len, pack_engine_name_d_param,
    position_news_message, screen_size, scroll_main_window_to, scroll_main_window_to_tile,
    scroll_window_to_tile, set_news_duration, show_news_message, widget_dimensions, with_news_item,
};
use openttd_kernels::news_type::{NewsFlag, NewsItem, NewsReference, NewsStyle};
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_BUS, STR_EMPTY, STR_JUST_DATE_LONG, STR_JUST_DATE_TINY, STR_JUST_RAW_STRING, STR_LORRY,
    STR_MESSAGE_HISTORY, STR_MESSAGE_HISTORY_TOOLTIP, STR_NEWS_MESSAGE_CAPTION,
    STR_NEWS_NEW_VEHICLE_NOW_AVAILABLE, STR_NEWS_NEW_VEHICLE_TYPE,
    STR_NEWS_SHOW_VEHICLE_GROUP_TOOLTIP, STR_NULL, STR_PLANE, STR_SHIP,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS, STR_TRAIN,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_alignment, set_aspect, set_fill,
    set_minimal_size, set_minimal_text_lines, set_padding_all, set_padding_rect, set_padding_sides,
    set_pip, set_pip_ratio, set_resize, set_scrollbar, set_string_tip, set_text_style,
    set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_MH_BACKGROUND, WID_MH_SCROLLBAR, WID_N_CAPTION, WID_N_CLOSEBOX, WID_N_COMPANY_MSG,
    WID_N_DATE, WID_N_HEADLINE, WID_N_INSET, WID_N_MESSAGE, WID_N_MGR_FACE, WID_N_MGR_NAME,
    WID_N_PANEL, WID_N_SHOW_GROUP, WID_N_SHOW_GROUP_SEL, WID_N_TITLE, WID_N_VEH_BKGND,
    WID_N_VEH_INFO, WID_N_VEH_NAME, WID_N_VEH_SPR, WID_N_VEH_TITLE, WID_N_VIEWPORT,
};
use openttd_kernels::zoom_func::scale_zoom_gui;
use openttd_kernels::zoom_type::ZoomLevel;
use std::cell::Cell;

/// A signed number as a parameter of a string.
const fn number(value: i64) -> StringParameterData<'static> {
    StringParameterData::Integer(value.cast_unsigned())
}

/// `GetReferenceTile`: get the position a news-reference is referencing, or `INVALID_TILE` if none.
fn get_reference_tile(reference: NewsReference) -> TileIndex {
    match reference {
        NewsReference::None | NewsReference::Vehicle(_) | NewsReference::Engine(_) => {
            TileIndex::INVALID_TILE
        }
        NewsReference::Tile(t) => t,
        NewsReference::Station(s) => StationRef::get(s).xy(),
        NewsReference::Industry(i) => {
            IndustryRef::get(i).location_tile() + World::new(shared()).dimensions.diff(1, 1)
        }
        NewsReference::Town(t) => TownRef::get(t).xy(),
    }
}

const UNSCALED: WidgetDimensions = WidgetDimensions::UNSCALED;
const HSEP_INDENT: u8 = pip(UNSCALED.hsep_indent);
const VSEP_NORMAL: u8 = pip(UNSCALED.vsep_normal);
const VSEP_WIDE: u8 = pip(UNSCALED.vsep_wide);
const RIGHT_TOP: StringAlignment = StringAlignment::SA_RIGHT.with(StringAlignment::SA_TOP);

// Normal news items.
#[rustfmt::skip] // Indentation matches the original nested widget tree.
const NESTED_NORMAL_NEWS_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_WHITE, WID_N_PANEL),
        ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(UNSCALED.fullbevel),
            nwidget(WidgetType::NWID_LAYER, Colours::INVALID_COLOUR),
                // Layer 1
                ncontainer(WidgetType::NWID_VERTICAL), set_pip_ratio(0, 0, 1),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(0, 1, 0),
                        nwidget_id(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_WHITE, WID_N_CLOSEBOX),
                        nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_N_DATE),
                            set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL),
                            set_alignment(RIGHT_TOP),
                    end_container(),
                end_container(),
                // Layer 2
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_N_MESSAGE),
                    set_minimal_text_lines(8, 0, FontSize::FS_LARGE),
                    set_minimal_size(400, 0),
                    set_padding_sides(HSEP_INDENT, VSEP_WIDE),
                    set_text_style(TextColour::TC_BLACK, FontSize::FS_LARGE),
            end_container(),
        end_container(),
    end_container(),
];

/// `_normal_news_desc`.
pub(crate) static NORMAL_NEWS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_NEWS_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_NORMAL_NEWS_WIDGETS,
);

// New vehicles news items.
#[rustfmt::skip] // Indentation matches the original nested widget tree.
const NESTED_VEHICLE_NEWS_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_WHITE, WID_N_PANEL),
        ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(UNSCALED.fullbevel),
            nwidget(WidgetType::NWID_LAYER, Colours::INVALID_COLOUR),
                // Layer 1
                ncontainer(WidgetType::NWID_VERTICAL), set_pip_ratio(0, 0, 1),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(0, 1, 0),
                        nwidget_id(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_WHITE, WID_N_CLOSEBOX),
                    end_container(),
                end_container(),
                // Layer 2
                nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_N_VEH_TITLE),
                    set_fill(1, 1),
                    set_minimal_text_lines(2, 0, FontSize::FS_LARGE),
                    set_minimal_size(400, 0),
                    set_padding_sides(HSEP_INDENT, VSEP_WIDE),
                    set_string_tip(STR_EMPTY, STR_NULL),
                    set_text_style(TextColour::TC_BLACK, FontSize::FS_LARGE),
            end_container(),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_WHITE, WID_N_VEH_BKGND), set_padding_rect(UNSCALED.fullbevel),
                ncontainer(WidgetType::NWID_VERTICAL),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_N_VEH_NAME),
                        set_minimal_text_lines(1, 0, FontSize::FS_LARGE),
                        set_minimal_size(350, 0),
                        set_padding_sides(HSEP_INDENT, VSEP_WIDE),
                        set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_N_VEH_SPR),
                        set_minimal_size(350, 32),
                        set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_N_VEH_INFO),
                        set_minimal_text_lines(3, 0, FontSize::FS_NORMAL),
                        set_minimal_size(350, 0),
                        set_padding_sides(HSEP_INDENT, VSEP_WIDE),
                        set_fill(1, 0),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
];

/// `_vehicle_news_desc`.
pub(crate) static VEHICLE_NEWS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_NEWS_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_VEHICLE_NEWS_WIDGETS,
);

// Company news items.
#[rustfmt::skip] // Indentation matches the original nested widget tree.
const NESTED_COMPANY_NEWS_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_WHITE, WID_N_PANEL),
        ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(UNSCALED.fullbevel),
            nwidget(WidgetType::NWID_LAYER, Colours::INVALID_COLOUR),
                // Layer 1
                ncontainer(WidgetType::NWID_VERTICAL), set_pip_ratio(0, 0, 1),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(0, 1, 0),
                        nwidget_id(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_WHITE, WID_N_CLOSEBOX),
                    end_container(),
                end_container(),
                // Layer 2
                nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_N_TITLE),
                    set_fill(1, 1),
                    set_minimal_text_lines(1, 0, FontSize::FS_LARGE),
                    set_minimal_size(400, 0),
                    set_padding_sides(HSEP_INDENT, VSEP_NORMAL),
                    set_text_style(TextColour::TC_BLACK, FontSize::FS_LARGE),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, VSEP_NORMAL, 0), set_padding_all(2),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_N_MGR_FACE),
                        set_fill(0, 0),
                        set_minimal_size(93, 119),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_N_MGR_NAME),
                        set_fill(0, 1),
                        set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
                end_container(),
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_N_COMPANY_MSG),
                    set_fill(1, 1),
                    set_padding_sides(HSEP_INDENT, VSEP_WIDE),
                    set_minimal_size(300, 0),
                    set_text_style(TextColour::TC_BLACK, FontSize::FS_LARGE),
            end_container(),
        end_container(),
    end_container(),
];

/// `_company_news_desc`.
pub(crate) static COMPANY_NEWS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_NEWS_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_COMPANY_NEWS_WIDGETS,
);

// Thin news items.
#[rustfmt::skip] // Indentation matches the original nested widget tree.
const NESTED_THIN_NEWS_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_WHITE, WID_N_PANEL),
        ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(UNSCALED.fullbevel),
            nwidget(WidgetType::NWID_LAYER, Colours::INVALID_COLOUR),
                // Layer 1
                ncontainer(WidgetType::NWID_VERTICAL), set_pip_ratio(0, 0, 1),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(0, 1, 0),
                        nwidget_id(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_WHITE, WID_N_CLOSEBOX),
                        nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_N_DATE),
                            set_text_style(TextColour::TC_BLACK, FontSize::FS_SMALL),
                            set_alignment(RIGHT_TOP),
                    end_container(),
                end_container(),
                // Layer 2
                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_N_MESSAGE),
                    set_minimal_text_lines(3, 0, FontSize::FS_LARGE),
                    set_minimal_size(400, 0),
                    set_padding_sides(HSEP_INDENT, VSEP_NORMAL),
                    set_text_style(TextColour::TC_BLACK, FontSize::FS_LARGE),
            end_container(),
            nwidget_id(WidgetType::NWID_VIEWPORT, Colours::INVALID_COLOUR, WID_N_VIEWPORT), set_minimal_size(426, 70),
                set_padding_rect(UNSCALED.fullbevel),
        end_container(),
    end_container(),
];

/// `_thin_news_desc`.
pub(crate) static THIN_NEWS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_NEWS_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_THIN_NEWS_WIDGETS,
);

// Small news items.
#[rustfmt::skip] // Indentation matches the original nested widget tree.
const NESTED_SMALL_NEWS_WIDGETS: &[NWidgetPart] = &[
    // Caption + close box. The caption is not WWT_CAPTION as the window shall not be moveable and so on.
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_LIGHT_BLUE, WID_N_CLOSEBOX),
        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_N_CAPTION),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_N_SHOW_GROUP_SEL),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_LIGHT_BLUE, WID_N_SHOW_GROUP),
                set_aspect(WidgetDimensions::ASPECT_VEHICLE_ICON, AspectFlags::from_element(AspectFlag::ResizeX)),
                set_resize(1, 0),
                set_tool_tip(STR_NEWS_SHOW_VEHICLE_GROUP_TOOLTIP),
        end_container(),
    end_container(),

    // Main part
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_LIGHT_BLUE, WID_N_HEADLINE),
        ncontainer(WidgetType::NWID_VERTICAL),
            set_pip(0, VSEP_NORMAL, 0),
            set_padding_all(2),
            nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_LIGHT_BLUE, WID_N_INSET),
                nwidget_id(WidgetType::NWID_VIEWPORT, Colours::INVALID_COLOUR, WID_N_VIEWPORT),
                    set_minimal_size(274, 47),
            end_container(),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_N_MESSAGE),
                set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
                set_minimal_size(275, 0),
                set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
        end_container(),
    end_container(),
];

/// `_small_news_desc`.
pub(crate) static SMALL_NEWS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_NEWS_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SMALL_NEWS_WIDGETS,
);

/// Window layouts for news items (`_news_window_layout`).
static NEWS_WINDOW_LAYOUT: [&RustWindowDesc; 5] = [
    &THIN_NEWS_DESC,    // NewsStyle::Thin
    &SMALL_NEWS_DESC,   // NewsStyle::Small
    &NORMAL_NEWS_DESC,  // NewsStyle::Normal
    &VEHICLE_NEWS_DESC, // NewsStyle::Vehicle
    &COMPANY_NEWS_DESC, // NewsStyle::Company
];

/// `GetNewsWindowLayout`.
fn get_news_window_layout(style: NewsStyle) -> &'static RustWindowDesc {
    let layout = usize::from(style.to_underlying());
    native_assert!(layout < NEWS_WINDOW_LAYOUT.len());
    NEWS_WINDOW_LAYOUT[layout]
}

/// Window class displaying a news item (`NewsWindow`).
struct NewsWindow {
    /// Height of the chat window.
    chat_height: Cell<u16>,
    /// Height of the status bar window.
    status_height: Cell<u16>,
    /// News item to display.
    ni: NewsId,
    /// Scroll the news message slowly up from the bottom.
    ///
    /// The interval of 210ms is chosen to maintain 15ms at normal zoom:
    /// `210 / GetCharacterHeight(FS_NORMAL) = 15ms`.
    _scroll_interval: IntervalTimer<Self>,
}

impl NewsWindow {
    /// `NewsWindow::DrawNewsBorder`.
    fn draw_news_border(r: Rect) {
        let ir = r.shrink(widget_dimensions().bevel);
        gfx_fill_rect(ir, Fill::Opaque(PC_WHITE));

        let ir = ir.expand(RectPadding {
            left: 1,
            top: 1,
            right: 1,
            bottom: 1,
        });
        gfx_fill_rect(
            Rect {
                left: r.left,
                top: r.top,
                right: ir.left,
                bottom: r.bottom,
            },
            Fill::Opaque(PC_BLACK),
        );
        gfx_fill_rect(
            Rect {
                left: ir.right,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
            Fill::Opaque(PC_BLACK),
        );
        gfx_fill_rect(
            Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: ir.top,
            },
            Fill::Opaque(PC_BLACK),
        );
        gfx_fill_rect(
            Rect {
                left: r.left,
                top: ir.bottom,
                right: r.right,
                bottom: r.bottom,
            },
            Fill::Opaque(PC_BLACK),
        );
    }

    /// Moves the window to a new `top` coordinate. Makes screen dirty where needed
    /// (`NewsWindow::SetWindowTop`).
    fn set_window_top(w: WindowRef, newtop: i32) {
        if w.top() == newtop {
            return;
        }

        let mintop = newtop.min(w.top());
        let maxtop = newtop.max(w.top());
        if let Some(vp) = w.viewport() {
            vp.set_top(vp.top().wrapping_add(newtop.wrapping_sub(w.top())));
        }
        w.set_top(newtop);

        add_dirty_block(
            w.left(),
            mintop,
            w.left().wrapping_add(w.width()),
            maxtop.wrapping_add(w.height()),
        );
    }

    /// Callback of `scroll_interval`: scroll the news message slowly up from the bottom.
    fn scroll_up(&self, w: WindowRef, count: u32) {
        let bottom = screen_size()
            .1
            .wrapping_sub(w.height())
            .wrapping_sub(i32::from(self.status_height.get()))
            .wrapping_sub(i32::from(self.chat_height.get()));
        let newtop = w
            .top()
            .wrapping_sub(2_i32.wrapping_mul(count.cast_signed()))
            .max(bottom);
        Self::set_window_top(w, newtop);
    }

    /// `NewsWindow::GetNewVehicleMessageString`.
    fn get_new_vehicle_message_string(&self, widget: WidgetID) -> Option<Vec<u8>> {
        let ref1 = with_news_item(self.ni, |ni| ni.ref1)?;
        native_assert!(matches!(ref1, NewsReference::Engine(_)));
        let NewsReference::Engine(engine) = ref1 else {
            return None;
        };

        let text = match widget {
            WID_N_VEH_TITLE => get_string(
                STR_NEWS_NEW_VEHICLE_NOW_AVAILABLE,
                [StringParameterData::Integer(
                    get_engine_category_name(engine).base().into(),
                )],
            ),
            WID_N_VEH_NAME => get_string(
                STR_NEWS_NEW_VEHICLE_TYPE,
                [StringParameterData::Integer(pack_engine_name_d_param(
                    engine,
                    EngineNameContext::PreviewNews,
                    0,
                ))],
            ),
            _ => not_reached(),
        };
        Some(text)
    }
    /// Draw `WID_N_VEH_SPR` or `WID_N_VEH_INFO` for a new-vehicle newspaper.
    fn draw_vehicle_widget(&self, r: Rect, widget: WidgetID) {
        let Some(ref1) = with_news_item(self.ni, |ni| ni.ref1) else {
            return;
        };
        native_assert!(matches!(ref1, NewsReference::Engine(_)));
        let NewsReference::Engine(engine) = ref1 else {
            return;
        };
        if widget == WID_N_VEH_SPR {
            draw_vehicle_engine(&EnginePicture {
                left: r.left,
                right: r.right,
                preferred_x: centre_bounds(r.left, r.right, 0),
                y: centre_bounds(r.top, r.bottom, 0),
                engine,
                pal: get_engine_palette(engine, local_company(shared())),
                image_type: EngineImageType::EIT_PREVIEW,
            });
            gfx_fill_rect(r, Fill::Recolour(PALETTE_NEWSPAPER));
        } else {
            let style = TextStyle {
                colour: TextColour::TC_BLACK,
                align: StringAlignment::SA_CENTER,
                ..TextStyle::DEFAULT
            };
            draw_string_multi_line(r, &get_engine_info_string(engine), style);
        }
    }
}

impl WindowHandler for NewsWindow {
    fn on_initial_position(
        &self,
        _w: WindowRef,
        _sm_width: i16,
        _sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        Point {
            x: 0,
            y: screen_size().1,
        }
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let mut fontsize = FontSize::FS_NORMAL;
        let str = match widget {
            WID_N_CAPTION => {
                // Caption is not a real caption (so that the window cannot be moved)
                // thus it doesn't get the default sizing of a caption.
                let mut d2 = get_string_bounding_box(
                    &get_string(STR_NEWS_MESSAGE_CAPTION, []),
                    FontSize::FS_NORMAL,
                );
                d2.height = d2
                    .height
                    .wrapping_add(widget_dimensions().captiontext.vertical());
                size.size = maxdim(size.size, d2);
                return;
            }

            WID_N_MGR_FACE => {
                size.size = maxdim(size.size, get_scaled_sprite_size(SPR_GRADIENT));
                Vec::new()
            }

            WID_N_MESSAGE | WID_N_COMPANY_MSG => {
                let Some(nwid) = w.widget(widget) else {
                    return;
                };
                fontsize = nwid.text_size();
                let Some(headline) = with_news_item(self.ni, |ni| ni.headline.get_decoded_string())
                else {
                    return;
                };
                headline
            }

            WID_N_VEH_NAME | WID_N_VEH_TITLE => {
                let Some(text) = self.get_new_vehicle_message_string(widget) else {
                    return;
                };
                text
            }

            WID_N_VEH_INFO => {
                let Some(ref1) = with_news_item(self.ni, |ni| ni.ref1) else {
                    return;
                };
                native_assert!(matches!(ref1, NewsReference::Engine(_)));
                let NewsReference::Engine(engine) = ref1 else {
                    return;
                };
                get_engine_info_string(engine)
            }

            WID_N_SHOW_GROUP => {
                if let Some(NewsReference::Vehicle(_)) = with_news_item(self.ni, |ni| ni.ref1)
                    && let Some(nwid) = w.widget(WID_N_SHOW_GROUP)
                {
                    let mut d2 = get_string_bounding_box(
                        &get_string(nwid.string(), []),
                        FontSize::FS_NORMAL,
                    );
                    d2.height = d2
                        .height
                        .wrapping_add(widget_dimensions().captiontext.vertical());
                    d2.width = d2
                        .width
                        .wrapping_add(widget_dimensions().captiontext.horizontal());
                    size.size = d2;
                }
                return;
            }

            _ => return, // Do nothing
        };

        // Update minimal size with length of the multi-line string.
        let mut d = size.size;
        d.width = d.width.saturating_sub(size.padding.width);
        d.height = d.height.saturating_sub(size.padding.height);
        d = get_string_multi_line_bounding_box(&str, d, fontsize);
        d.width = d.width.wrapping_add(size.padding.width);
        d.height = d.height.wrapping_add(size.padding.height);
        size.size = maxdim(size.size, d);
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_N_DATE {
            let Some(date) = with_news_item(self.ni, |ni| ni.date) else {
                return Vec::new();
            };
            return get_string(STR_JUST_DATE_LONG, [number(date.base().into())]);
        } else if widget == WID_N_TITLE {
            let Some(title) =
                with_news_item(self.ni, |ni| ni.data.as_deref().map(|cni| cni.title)).flatten()
            else {
                return Vec::new();
            };
            return get_string(title, []);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_N_CAPTION => {
                let style = TextStyle {
                    colour: TextColour::TC_FROMSTRING,
                    align: StringAlignment::SA_CENTER,
                    fontsize: FontSize::FS_NORMAL,
                    ..TextStyle::DEFAULT
                };
                draw_caption(
                    r,
                    Colours::COLOUR_LIGHT_BLUE,
                    w.owner(),
                    &get_string(STR_NEWS_MESSAGE_CAPTION, []),
                    style,
                );
            }

            WID_N_PANEL => Self::draw_news_border(r),

            WID_N_MESSAGE | WID_N_COMPANY_MSG => {
                let Some(nwid) = w.widget(widget) else {
                    return;
                };
                let style = TextStyle {
                    colour: nwid.text_colour(),
                    align: StringAlignment::SA_CENTER,
                    fontsize: nwid.text_size(),
                    ..TextStyle::DEFAULT
                };
                let _ = with_news_item(self.ni, |ni| {
                    draw_string_multi_line(r, &ni.headline.get_decoded_string(), style);
                });
            }

            WID_N_MGR_FACE => {
                let face_and_colour = with_news_item(self.ni, |ni| {
                    ni.data.as_deref().map(|cni| (cni.face, cni.colour))
                })
                .flatten();
                if let Some((face, colour)) = face_and_colour {
                    draw_company_manager_face(&face, colour, r);
                    gfx_fill_rect(r, Fill::Recolour(PALETTE_NEWSPAPER));
                }
            }

            WID_N_MGR_NAME => {
                let _ = with_news_item(self.ni, |ni| {
                    if let Some(cni) = ni.data.as_deref() {
                        let style = TextStyle {
                            colour: TextColour::TC_FROMSTRING,
                            align: StringAlignment::SA_CENTER,
                            ..TextStyle::DEFAULT
                        };
                        draw_string_multi_line(
                            r,
                            &get_string(
                                STR_JUST_RAW_STRING,
                                [StringParameterData::String(&cni.president_name)],
                            ),
                            style,
                        );
                    }
                });
            }

            WID_N_VEH_BKGND => gfx_fill_rect(r, Fill::Opaque(PC_GREY)),

            WID_N_VEH_NAME | WID_N_VEH_TITLE => {
                if let Some(text) = self.get_new_vehicle_message_string(widget) {
                    let style = TextStyle {
                        colour: TextColour::TC_FROMSTRING,
                        align: StringAlignment::SA_CENTER,
                        ..TextStyle::DEFAULT
                    };
                    draw_string_multi_line(r, &text, style);
                }
            }

            WID_N_VEH_SPR | WID_N_VEH_INFO => self.draw_vehicle_widget(r, widget),

            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_N_CLOSEBOX => {
                set_news_duration(0);
                w.close(0);
                clear_forced_news();
            }

            WID_N_CAPTION => {
                if let Some(NewsReference::Vehicle(vid)) = with_news_item(self.ni, |ni| ni.ref1) {
                    show_vehicle_view_window(VehicleRef::get(vid));
                }
            }

            WID_N_VIEWPORT => {} // Ignore clicks

            WID_N_SHOW_GROUP => {
                if let Some(NewsReference::Vehicle(vid)) = with_news_item(self.ni, |ni| ni.ref1) {
                    show_company_group_for_vehicle(VehicleRef::get(vid));
                }
            }

            _ => {
                let Some((ref1, ref2)) = with_news_item(self.ni, |ni| (ni.ref1, ni.ref2)) else {
                    return;
                };
                if let NewsReference::Vehicle(vid) = ref1 {
                    let v = VehicleRef::get(vid);
                    scroll_main_window_to(v.x_pos(), v.y_pos(), v.z_pos(), false);
                } else {
                    let tile1 = get_reference_tile(ref1);
                    let tile2 = get_reference_tile(ref2);
                    if ctrl_pressed() {
                        if tile1 != TileIndex::INVALID_TILE {
                            show_extra_viewport_window(tile1);
                        }
                        if tile2 != TileIndex::INVALID_TILE {
                            show_extra_viewport_window(tile2);
                        }
                    } else if (tile1 == TileIndex::INVALID_TILE
                        || !scroll_main_window_to_tile(tile1, false))
                        && tile2 != TileIndex::INVALID_TILE
                    {
                        scroll_main_window_to_tile(tile2, false);
                    }
                }
            }
        }
    }

    fn on_resize(&self, w: WindowRef) {
        if w.viewport().is_some() {
            if let Some(nvp) = w.widget(WID_N_VIEWPORT) {
                nvp.update_viewport_coordinates(w);
            }

            if let Some(ref1) = with_news_item(self.ni, |ni| ni.ref1)
                && !matches!(ref1, NewsReference::Vehicle(_))
            {
                let _ = scroll_window_to_tile(get_reference_tile(ref1), w, true); // Re-center viewport.
            }
        }

        if let Some(wid) = w.widget(WID_N_MGR_NAME)
            && let Some(y) = with_news_item(self.ni, |ni| {
                ni.data.as_deref().map(|cni| {
                    get_string_height(
                        &get_string(
                            STR_JUST_RAW_STRING,
                            [StringParameterData::String(&cni.president_name)],
                        ),
                        wid.current_x().cast_signed(),
                        FontSize::FS_NORMAL,
                    )
                })
            })
            .flatten()
            && wid.update_vertical_size(y.cast_unsigned())
        {
            w.re_init(0, 0, false);
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "NewsWindow::OnInvalidateData stores `int data` into `uint16_t chat_height`"
    )]
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        // The chatbar has notified us that is was either created or closed
        let newtop = w
            .top()
            .wrapping_add(i32::from(self.chat_height.get()))
            .wrapping_sub(data);
        self.chat_height.set(data as u16);
        Self::set_window_top(w, newtop);
    }

    fn on_realtime_tick(&self, _w: WindowRef, delta_ms: u32) {
        // Decrement the news timer. We don't need to action an elapsed event here,
        // so no need to use TimerElapsed().
        decrement_news_duration(delta_ms);
    }
}

/// Open a `NewsWindow` for the item `id` with `style` (the window part of `ShowNewspaper`).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "NewsWindow constructor stores window heights (int) into uint16_t fields"
)]
pub(crate) fn open_news_window(id: NewsId, style: NewsStyle) {
    let desc = get_news_window_layout(style);
    let period = 210 / i64::from(get_height(FontSize::FS_NORMAL));
    new_window(
        desc,
        |w| NewsWindow {
            chat_height: Cell::new(0),
            status_height: Cell::new(0),
            ni: id,
            _scroll_interval: IntervalTimer::new(w, period, NewsWindow::scroll_up),
        },
        |this, w| {
            set_news_duration(16650);
            let chat = find_window_by_class(WindowClass::WC_SEND_NETWORK_MSG);
            this.chat_height
                .set(chat.map_or(0, |cw| cw.height() as u16));
            let status = find_window_by_id(WindowClass::WC_STATUS_BAR, WindowNumber::from_base(0))
                .expect("status bar is open when showing a newspaper");
            this.status_height.set(status.height() as u16);

            w.set_flag(WindowFlag::DisableVpScroll);

            w.create_nested_tree();

            let ref1 = with_news_item(id, |ni| ni.ref1);
            let has_vehicle_id = matches!(ref1, Some(NewsReference::Vehicle(_)));
            if w.widget(WID_N_SHOW_GROUP_SEL).is_some() {
                w.set_displayed_plane(
                    WID_N_SHOW_GROUP_SEL,
                    if has_vehicle_id { 0 } else { SZSP_NONE },
                );
            }

            if let Some(NewsReference::Vehicle(vid)) = ref1
                && let Some(nwid) = w.widget(WID_N_SHOW_GROUP)
            {
                let v = VehicleRef::get(vid);
                match v.r#type() {
                    VehicleType::VEH_TRAIN => nwid.set_string(STR_TRAIN),
                    VehicleType::VEH_ROAD => {
                        nwid.set_string(if is_bus(v) { STR_BUS } else { STR_LORRY });
                    }
                    VehicleType::VEH_SHIP => nwid.set_string(STR_SHIP),
                    VehicleType::VEH_AIRCRAFT => nwid.set_string(STR_PLANE),
                    _ => {} // Do nothing
                }
            }

            w.finish_init_nested(WindowNumber::from_base(0));

            // Initialize viewport if it exists.
            if let Some(nvp) = w.widget(WID_N_VIEWPORT)
                && let Some((ref1, flags)) = with_news_item(id, |ni| (ni.ref1, ni.flags))
            {
                let zoom = scale_zoom_gui(ZoomLevel::News);
                if let NewsReference::Vehicle(vid) = ref1 {
                    nvp.initialize_viewport(w, ViewportFocus::Vehicle(vid), zoom);
                } else {
                    nvp.initialize_viewport(w, ViewportFocus::Tile(get_reference_tile(ref1)), zoom);
                }
                if flags.test(NewsFlag::NoTransparency) {
                    nvp.set_disp_flag(NWidgetDisplayFlag::NoTransparency);
                }
                if !flags.test(NewsFlag::InColour) {
                    nvp.set_disp_flag(NWidgetDisplayFlag::ShadeGrey);
                } else if flags.test(NewsFlag::Shaded) {
                    nvp.set_disp_flag(NWidgetDisplayFlag::ShadeDimmed);
                }
            }

            let _ = position_news_message(Some(w));
        },
    );
}

/// `HideActiveNewsMessage`: close active news message window. Returns `true` if a window was
/// closed.
pub(crate) fn hide_active_news_message() -> bool {
    let Some(w) = find_window_by_id(WindowClass::WC_NEWS_WINDOW, WindowNumber::from_base(0)) else {
        return false;
    };
    if w.with_state(|_: &NewsWindow| ()).is_none() {
        return false;
    }
    w.close(0);
    true
}

/// `DrawNewsString`: draw an unformatted news message truncated to a maximum length. If length
/// exceeds maximum length it will be postfixed by '...'.
fn draw_news_string(left: i32, right: i32, y: i32, colour: TextColour, ni: &NewsItem) {
    // Get the string, replaces newlines with spaces and remove control codes from the string.
    let message = make_valid(
        &ni.get_status_text(),
        StringValidationSettings::from_element(StringValidationSetting::ReplaceTabCrNlWithSpace),
    );

    // Truncate and show string; postfixed by '...' if necessary
    let style = TextStyle {
        colour,
        ..TextStyle::DEFAULT
    };
    draw_string(left, right, y, &message, style);
}

/// `MessageHistoryWindow`: list of past news messages.
struct MessageHistoryWindow {
    /// Height of a single line in the news history window including spacing.
    line_height: Cell<i32>,
    /// Width needed for the date part.
    date_width: Cell<i32>,
}

impl WindowHandler for MessageHistoryWindow {
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_MH_BACKGROUND {
            let line_height =
                get_height(FontSize::FS_NORMAL).wrapping_add(widget_dimensions().vsep_normal);
            self.line_height.set(line_height);
            size.fill.height = line_height.cast_unsigned();
            size.resize.height = line_height.cast_unsigned();

            // Months are off-by-one, so it's actually 8. Not using
            // month 12 because the 1 is usually less wide.
            let date = convert_ymd_to_date(CalendarTime::ORIGINAL_MAX_YEAR, 7, 30);
            let date_width = get_string_bounding_box(
                &get_string(STR_JUST_DATE_TINY, [number(date.base().into())]),
                FontSize::FS_NORMAL,
            )
            .width
            .cast_signed()
            .wrapping_add(widget_dimensions().hsep_wide);
            self.date_width.set(date_width);

            // At least 4 lines are visible.
            size.size.height = 4_u32
                .wrapping_mul(size.resize.height)
                .wrapping_add(widget_dimensions().framerect.vertical());
            // At least 200 pixels wide.
            size.size.width = size.size.width.max(200);
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_MH_BACKGROUND || news_is_empty() {
            return;
        }

        // Fill the widget with news items.
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let news = r.shrink(widget_dimensions().framerect).indent(
            self.date_width
                .get()
                .wrapping_add(widget_dimensions().hsep_wide),
            rtl,
        );
        let date = r
            .shrink(widget_dimensions().framerect)
            .with_width(self.date_width.get(), rtl);
        let mut y = news.top;

        let range = w.scrollbar(WID_MH_SCROLLBAR).visible_range(news_len());
        for_each_news_in_range(range, |ni| {
            let date_style = TextStyle {
                colour: TextColour::TC_WHITE,
                ..TextStyle::DEFAULT
            };
            draw_string(
                date.left,
                date.right,
                y,
                &get_string(STR_JUST_DATE_TINY, [number(ni.date.base().into())]),
                date_style,
            );
            draw_news_string(news.left, news.right, y, TextColour::TC_WHITE, ni);
            y = y.wrapping_add(self.line_height.get());
        });
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        w.scrollbar(WID_MH_SCROLLBAR).set_count(news_len());
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        if widget == WID_MH_BACKGROUND {
            // Scheduled window invalidations currently occur after the input loop, which means the
            // scrollbar count could be invalid, so ensure it's correct now. Potentially this means
            // that item clicked on might be different as well.
            let count = news_len();
            let vscroll = w.scrollbar(WID_MH_SCROLLBAR);
            vscroll.set_count(count);
            let place = vscroll.scrolled_item(
                count,
                pt.y,
                w,
                widget,
                i32::from(widget_dimensions().framerect.top),
                -1,
            );
            if let Some(id) = place.and_then(news_id_at) {
                show_news_message(Some(id));
            }
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_MH_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_MH_BACKGROUND,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }
}

#[rustfmt::skip] // Indentation matches the original nested widget tree.
const NESTED_MESSAGE_HISTORY: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_MESSAGE_HISTORY, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),

    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_MH_BACKGROUND), set_minimal_size(200, 125), set_tool_tip(STR_MESSAGE_HISTORY_TOOLTIP), set_resize(1, 12), set_scrollbar(WID_MH_SCROLLBAR),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_MH_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
        end_container(),
    end_container(),
];

/// `_message_history_desc`.
pub(crate) static MESSAGE_HISTORY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "list_news",
    (400, 140),
    WindowClass::WC_MESSAGE_HISTORY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_MESSAGE_HISTORY,
);

/// `ShowMessageHistory`: display window with news messages history.
pub(crate) fn show_message_history() {
    close_window_by_id(
        WindowClass::WC_MESSAGE_HISTORY,
        WindowNumber::from_base(0),
        true,
        0,
    );
    new_window(
        &MESSAGE_HISTORY_DESC,
        |_| MessageHistoryWindow {
            line_height: Cell::new(0),
            date_width: Cell::new(0),
        },
        |this, w| {
            w.create_nested_tree();
            // Initializes `line_height` and `date_width`.
            w.finish_init_nested(WindowNumber::from_base(0));
            this.on_invalidate_data(w, 0, true);
        },
    );
}
