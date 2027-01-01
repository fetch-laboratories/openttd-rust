/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `SpriteAlignerWindow` and `ShowSpriteAlignerWindow` (`newgrf_debug_gui.cpp`).
//!
//! Contract: every window callback runs on the main thread under the game-state mutex.
//! The process-wide `ZOOM`, `CENTRE`, and `CROSSHAIR` statics are accessed via scalar raw
//! loads/stores that keep no reference across calls.

use crate::misc_gui::show_query_string;
use crate::rail_gui::pip;
use openttd_kernels::gfx_type::{
    Colours, FontSize, SpriteID, SpriteType, StringAlignment, TextColour,
};
use openttd_kernels::gui_api::{
    Dimension, GameState, NWidContainerFlag, NWidContainerFlags, NWidgetPart,
    NewGrfDebugSpritePickerMode, PAL_NONE, PC_LIGHT_BLUE, PC_WHITE, Point, QueryStringFlags, Rect,
    RectPadding, ResizeWidgetValues, RustWindowDesc, SPR_ARROW_DOWN, SPR_ARROW_LEFT,
    SPR_ARROW_RIGHT, SPR_ARROW_UP, SPR_OPENTTD_BASE, TextStyle, WidgetDimensions, WidgetID,
    WidgetSize, WidgetType, WindowCell, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, action5_types, allocate_window_desc_front,
    cached_sprite_file_count, clamp, ctrl_pressed, draw_clipped_to, draw_rect_outline, draw_sprite,
    draw_string, get_height, get_max_sprite_id, get_param_max_digits, get_sprite_local_id,
    get_sprite_type, get_string, get_string_bounding_box, gfx_draw_line, gui_zoom, is_inside_bs,
    mark_whole_screen_dirty, maxdim, new_window, nudge_sprite_offsets, parse_integer_clamped,
    scale_gui_trad, set_sprite_picker_mode, settings_client, sprite_offsets, sprite_picker_get,
    sprite_picker_len, sprite_picker_mode, sprite_size_and_offsets, widget_dimensions,
    with_cached_sprite_file_simplified_filename, with_origin_file_simplified_filename,
};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::{Integer, String as Text};
use openttd_kernels::table::strings::{
    STR_CONFIG_SETTING_ZOOM_LVL_IN_2X, STR_CONFIG_SETTING_ZOOM_LVL_MIN,
    STR_CONFIG_SETTING_ZOOM_LVL_NORMAL, STR_CONFIG_SETTING_ZOOM_LVL_OUT_2X,
    STR_CONFIG_SETTING_ZOOM_LVL_OUT_4X, STR_CONFIG_SETTING_ZOOM_LVL_OUT_8X, STR_JUST_COMMA,
    STR_NULL, STR_SPRITE_ALIGNER_CAPTION_ACTION5, STR_SPRITE_ALIGNER_CAPTION_ACTIONA,
    STR_SPRITE_ALIGNER_CAPTION_NO_ACTION, STR_SPRITE_ALIGNER_CENTRE_OFFSET,
    STR_SPRITE_ALIGNER_CROSSHAIR, STR_SPRITE_ALIGNER_GOTO_BUTTON, STR_SPRITE_ALIGNER_GOTO_CAPTION,
    STR_SPRITE_ALIGNER_GOTO_TOOLTIP, STR_SPRITE_ALIGNER_MOVE_TOOLTIP,
    STR_SPRITE_ALIGNER_NEXT_BUTTON, STR_SPRITE_ALIGNER_NEXT_TOOLTIP,
    STR_SPRITE_ALIGNER_OFFSETS_ABS, STR_SPRITE_ALIGNER_OFFSETS_REL,
    STR_SPRITE_ALIGNER_PICKER_BUTTON, STR_SPRITE_ALIGNER_PICKER_TOOLTIP,
    STR_SPRITE_ALIGNER_PREVIOUS_BUTTON, STR_SPRITE_ALIGNER_PREVIOUS_TOOLTIP,
    STR_SPRITE_ALIGNER_RESET_BUTTON, STR_SPRITE_ALIGNER_RESET_TOOLTIP, STR_SPRITE_ALIGNER_SPRITE,
    STR_SPRITE_ALIGNER_SPRITE_TOOLTIP, STR_TOOLTIP_RESIZE,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill,
    set_matrix_data_tip, set_minimal_size, set_padding_rect, set_pip, set_resize,
    set_resize_widget_type_tip, set_scrollbar, set_sprite_tip, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_SA_CAPTION, WID_SA_CENTRE, WID_SA_CROSSHAIR, WID_SA_DOWN, WID_SA_GOTO, WID_SA_LEFT,
    WID_SA_LIST, WID_SA_NEXT, WID_SA_OFFSETS_ABS, WID_SA_OFFSETS_REL, WID_SA_PICKER,
    WID_SA_PREVIOUS, WID_SA_RESET_REL, WID_SA_RIGHT, WID_SA_SCROLLBAR, WID_SA_SPRITE, WID_SA_UP,
    WID_SA_ZOOM,
};
use openttd_kernels::zoom_func::{scale_by_zoom, un_scale_by_zoom};
use openttd_kernels::zoom_type::ZoomLevel;
use std::cell::Cell;
use std::collections::BTreeMap;

/// `SpriteAlignerWindow::zoom`.
static ZOOM: GameState<ZoomLevel> = GameState::new(ZoomLevel::End);

/// `SpriteAlignerWindow::centre`.
static CENTRE: GameState<bool> = GameState::new(true);

/// `SpriteAlignerWindow::crosshair`.
static CROSSHAIR: GameState<bool> = GameState::new(true);

/// Read `SpriteAlignerWindow::zoom`.
#[expect(unsafe_code, reason = "a scalar load of the module's static")]
fn get_zoom() -> ZoomLevel {
    // SAFETY: The module's contract.
    unsafe { ZOOM.get().read() }
}

/// Write `SpriteAlignerWindow::zoom`.
#[expect(unsafe_code, reason = "a scalar store to the module's static")]
fn set_zoom(zoom: ZoomLevel) {
    // SAFETY: The module's contract.
    unsafe { ZOOM.get().write(zoom) };
}

/// Read `SpriteAlignerWindow::centre`.
#[expect(unsafe_code, reason = "a scalar load of the module's static")]
fn get_centre() -> bool {
    // SAFETY: The module's contract.
    unsafe { CENTRE.get().read() }
}

/// Write `SpriteAlignerWindow::centre`.
#[expect(unsafe_code, reason = "a scalar store to the module's static")]
fn set_centre(centre: bool) {
    // SAFETY: The module's contract.
    unsafe { CENTRE.get().write(centre) };
}

/// Read `SpriteAlignerWindow::crosshair`.
#[expect(unsafe_code, reason = "a scalar load of the module's static")]
fn get_crosshair() -> bool {
    // SAFETY: The module's contract.
    unsafe { CROSSHAIR.get().read() }
}

/// Write `SpriteAlignerWindow::crosshair`.
#[expect(unsafe_code, reason = "a scalar store to the module's static")]
fn set_crosshair(crosshair: bool) {
    // SAFETY: The module's contract.
    unsafe { CROSSHAIR.get().write(crosshair) };
}

/// `SpriteAlignerWindow`: window used for aligning sprites.
struct SpriteAlignerWindow {
    /// The currently shown sprite.
    current_sprite: Cell<SpriteID>,
    /// Mapping of starting offsets `(x_offs, y_offs)` for sprites aligned in this window.
    offs_start_map: WindowCell<BTreeMap<SpriteID, (i16, i16)>>,
    /// Index into `action5_types()` for the sprite area of the current sprite.
    act5_type: Cell<Option<usize>>,
}

impl SpriteAlignerWindow {
    /// `SpriteAlignerWindow::SpriteAlignerWindow`.
    fn open(desc: &'static RustWindowDesc, wno: WindowNumber) -> WindowRef {
        new_window(
            desc,
            |_w| Self {
                current_sprite: Cell::new(0),
                offs_start_map: WindowCell::new(BTreeMap::new()),
                act5_type: Cell::new(None),
            },
            |this, w| {
                // On first opening, set initial zoom to current zoom level.
                if get_zoom() == ZoomLevel::End {
                    set_zoom(gui_zoom());
                }
                let gui = &settings_client().gui;
                set_zoom(clamp(get_zoom(), gui.zoom_min.get(), gui.zoom_max.get()));

                // Oh yes, we assume there is at least one normal sprite!
                let mut cur = this.current_sprite.get();
                while get_sprite_type(cur) != SpriteType::Normal {
                    cur = cur.wrapping_add(1);
                }
                this.current_sprite.set(cur);
                this.select_action5_type();

                w.create_nested_tree();
                w.scrollbar(WID_SA_SCROLLBAR).set_count(sprite_picker_len());
                w.finish_init_nested(wno);

                w.set_widget_lowered_state(WID_SA_CENTRE, get_centre());
                w.set_widget_lowered_state(WID_SA_CROSSHAIR, get_crosshair());

                w.invalidate_data(0, true);
            },
        )
    }

    /// `SpriteAlignerWindow::SelectAction5Type`.
    fn select_action5_type(&self) {
        let cur = self.current_sprite.get();
        let found = action5_types().iter().position(|t| {
            t.sprite_base <= cur && cur < t.sprite_base.wrapping_add(u32::from(t.max_sprites))
        });
        self.act5_type.set(found);
    }

    /// Draw `WID_SA_SPRITE`: the sprite preview, outline box, and optional crosshair.
    fn draw_sprite_preview(&self, r: Rect) {
        // Center the sprite ourselves
        let cur = self.current_sprite.get();
        let (width, height, x_offs, y_offs) = sprite_size_and_offsets(cur);
        let zoom = get_zoom();
        let ir = r.shrink(widget_dimensions().bevel);
        let w_unscaled = un_scale_by_zoom(i32::from(width), zoom);
        let h_unscaled = un_scale_by_zoom(i32::from(height), zoom);
        let x_offs_unscaled = un_scale_by_zoom(i32::from(x_offs), zoom);
        let y_offs_unscaled = un_scale_by_zoom(i32::from(y_offs), zoom);
        let (x, y) = if get_centre() {
            (
                -x_offs_unscaled + (ir.width() - w_unscaled) / 2,
                -y_offs_unscaled + (ir.height() - h_unscaled) / 2,
            )
        } else {
            (ir.width() / 2, ir.height() / 2)
        };

        draw_clipped_to(ir, || {
            draw_sprite(cur, PAL_NONE, x, y, None, zoom);

            let outline = Rect {
                left: 0,
                top: 0,
                right: w_unscaled - 1,
                bottom: h_unscaled - 1,
            }
            .translate(x + x_offs_unscaled, y + y_offs_unscaled);
            draw_rect_outline(
                outline.expand(RectPadding {
                    left: 1,
                    top: 1,
                    right: 1,
                    bottom: 1,
                }),
                PC_LIGHT_BLUE,
                1,
                1,
            );

            if get_crosshair() {
                gfx_draw_line(x, 0, x, ir.height() - 1, PC_WHITE, 1, 1);
                gfx_draw_line(0, y, ir.width() - 1, y, PC_WHITE, 1, 1);
            }
        });
    }

    /// Draw `WID_SA_LIST`: the visible range of picked sprites.
    fn draw_sprite_list(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        // Don't redraw sprite list while it is still being filled by picker.
        if sprite_picker_mode() == NewGrfDebugSpritePickerMode::SPM_REDRAW {
            return;
        }

        let step_size = w
            .widget(widget)
            .expect("WID_SA_LIST is in the widget tree")
            .resize_y()
            .cast_signed();
        let cur = self.current_sprite.get();
        let len = sprite_picker_len();
        let mut ir = r.shrink(widget_dimensions().matrix);
        for idx in w.scrollbar(WID_SA_SCROLLBAR).visible_range(len) {
            let Some(sprite) = sprite_picker_get(idx) else {
                break;
            };
            let formatted = with_origin_file_simplified_filename(sprite, |name| {
                name.map(|name| {
                    get_string(
                        STR_SPRITE_ALIGNER_SPRITE,
                        [Text(name), Integer(u64::from(get_sprite_local_id(sprite)))],
                    )
                })
            });
            if let Some(text) = formatted {
                let colour = if sprite == cur {
                    TextColour::TC_WHITE
                } else {
                    TextColour::TC_BLACK
                };
                draw_string(
                    ir.left,
                    ir.right,
                    ir.top,
                    &text,
                    TextStyle {
                        colour,
                        ..TextStyle::DEFAULT
                    },
                );
            } else {
                let text = get_string(STR_JUST_COMMA, [Integer(u64::from(sprite))]);
                let colour = if sprite == cur {
                    TextColour::TC_WHITE
                } else {
                    TextColour::TC_GREY.with_flag(TextColour::TC_NO_SHADE)
                };
                draw_string(
                    ir.left,
                    ir.right,
                    ir.top,
                    &text,
                    TextStyle {
                        colour,
                        align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
                        ..TextStyle::DEFAULT
                    },
                );
            }
            ir.top = ir.top.wrapping_add(step_size);
        }
    }

    /// Step `current_sprite` to the previous or next `SpriteType::Normal` sprite.
    fn step_sprite(&self, w: WindowRef, forward: bool) {
        let mut cur = self.current_sprite.get();
        let max = get_max_sprite_id();
        loop {
            cur = if forward {
                cur.wrapping_add(1) % max
            } else {
                (if cur == 0 { max } else { cur }) - 1
            };
            if get_sprite_type(cur) == SpriteType::Normal {
                break;
            }
        }
        self.current_sprite.set(cur);
        self.select_action5_type();
        w.set_dirty();
    }

    /// Nudge the current sprite's offsets in the direction of `widget`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original adds ScaleByZoom(1 or 8, zoom) to int16_t offsets"
    )]
    fn nudge_current_sprite(&self, widget: WidgetID) {
        // Move eight units at a time if ctrl is pressed.
        let amt = scale_by_zoom(if ctrl_pressed() { 8 } else { 1 }, get_zoom()) as i16;
        let (dx, dy) = match widget {
            WID_SA_UP => (0, amt.wrapping_neg()),
            WID_SA_DOWN => (0, amt),
            WID_SA_LEFT => (amt.wrapping_neg(), 0),
            _ => (amt, 0),
        };
        let cur = self.current_sprite.get();
        let old_offs = nudge_sprite_offsets(cur, dx, dy);

        // Remember the original offsets of the current sprite, if not already in mapping.
        self.offs_start_map.with_mut(|map| {
            map.entry(cur).or_insert(old_offs);
        });

        // Of course, we need to redraw the sprite, but where is it used?
        // Everywhere is a safe bet.
        mark_whole_screen_dirty();
    }
}

impl WindowHandler for SpriteAlignerWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let cur = self.current_sprite.get();
        let (x_offs, y_offs) = sprite_offsets(cur);
        let zoom = get_zoom();
        match widget {
            WID_SA_CAPTION => {
                let local_id = u64::from(get_sprite_local_id(cur));
                if let Some(act5_idx) = self.act5_type.get() {
                    let act5 = &action5_types()[act5_idx];
                    with_origin_file_simplified_filename(cur, |name| {
                        get_string(
                            STR_SPRITE_ALIGNER_CAPTION_ACTION5,
                            [
                                Integer(act5_idx as u64),
                                Integer(u64::from(cur.wrapping_sub(act5.sprite_base))),
                                Text(name.expect("displayed sprite has an origin file")),
                                Integer(local_id),
                            ],
                        )
                    })
                } else if cur < SPR_OPENTTD_BASE {
                    with_origin_file_simplified_filename(cur, |name| {
                        get_string(
                            STR_SPRITE_ALIGNER_CAPTION_ACTIONA,
                            [
                                Integer(u64::from(cur)),
                                Text(name.expect("displayed sprite has an origin file")),
                                Integer(local_id),
                            ],
                        )
                    })
                } else {
                    with_origin_file_simplified_filename(cur, |name| {
                        get_string(
                            STR_SPRITE_ALIGNER_CAPTION_NO_ACTION,
                            [
                                Text(name.expect("displayed sprite has an origin file")),
                                Integer(local_id),
                            ],
                        )
                    })
                }
            }

            WID_SA_OFFSETS_ABS => get_string(
                STR_SPRITE_ALIGNER_OFFSETS_ABS,
                [
                    Integer(i64::from(un_scale_by_zoom(i32::from(x_offs), zoom)).cast_unsigned()),
                    Integer(i64::from(un_scale_by_zoom(i32::from(y_offs), zoom)).cast_unsigned()),
                ],
            ),

            WID_SA_OFFSETS_REL => {
                // Relative offset is new absolute offset - starting absolute offset.
                // Show 0, 0 as the relative offsets if entry is not in the map (meaning they have
                // not been changed yet).
                let orig = self.offs_start_map.with(|map| map.get(&cur).copied());
                if let Some((orig_x, orig_y)) = orig {
                    let dx = un_scale_by_zoom(i32::from(x_offs) - i32::from(orig_x), zoom);
                    let dy = un_scale_by_zoom(i32::from(y_offs) - i32::from(orig_y), zoom);
                    get_string(
                        STR_SPRITE_ALIGNER_OFFSETS_REL,
                        [
                            Integer(i64::from(dx).cast_unsigned()),
                            Integer(i64::from(dy).cast_unsigned()),
                        ],
                    )
                } else {
                    get_string(STR_SPRITE_ALIGNER_OFFSETS_REL, [Integer(0), Integer(0)])
                }
            }

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_SA_SPRITE => {
                size.size.height = scale_gui_trad(200).cast_unsigned();
            }

            WID_SA_LIST => {
                let mut d = Dimension {
                    width: 0,
                    height: 0,
                };
                let max_digits = get_param_max_digits(6, FontSize::FS_NORMAL);
                for idx in 0..cached_sprite_file_count() {
                    let text = with_cached_sprite_file_simplified_filename(idx, |name| {
                        get_string(STR_SPRITE_ALIGNER_SPRITE, [Text(name), Integer(max_digits)])
                    });
                    d = maxdim(d, get_string_bounding_box(&text, FontSize::FS_NORMAL));
                }
                size.size.width = d.width.wrapping_add(size.padding.width);
                let row_h = get_height(FontSize::FS_NORMAL)
                    .cast_unsigned()
                    .wrapping_add(size.padding.height);
                size.fill.height = row_h;
                size.resize.height = row_h;
                size.resize.width = 1;
            }

            _ => {}
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_SA_SPRITE => self.draw_sprite_preview(r),
            WID_SA_LIST => self.draw_sprite_list(w, r, widget),
            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original casts widget - WID_SA_ZOOM to ZoomLevel"
    )]
    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_SA_PREVIOUS => self.step_sprite(w, false),

            WID_SA_GOTO => {
                show_query_string(
                    b"",
                    STR_SPRITE_ALIGNER_GOTO_CAPTION,
                    7,
                    w,
                    CharSetFilter::CS_NUMERAL,
                    QueryStringFlags::EMPTY,
                );
            }

            WID_SA_NEXT => self.step_sprite(w, true),

            WID_SA_PICKER => {
                w.lower_widget(WID_SA_PICKER);
                set_sprite_picker_mode(NewGrfDebugSpritePickerMode::SPM_WAIT_CLICK);
                w.set_dirty();
            }

            WID_SA_LIST => {
                let len = sprite_picker_len();
                if let Some(pos) = w
                    .scrollbar(WID_SA_SCROLLBAR)
                    .scrolled_item(len, pt.y, w, widget, 0, -1)
                    && let Some(spr) = sprite_picker_get(pos)
                    && get_sprite_type(spr) == SpriteType::Normal
                {
                    self.current_sprite.set(spr);
                }
                self.select_action5_type();
                w.set_dirty();
            }

            WID_SA_UP | WID_SA_DOWN | WID_SA_LEFT | WID_SA_RIGHT => {
                self.nudge_current_sprite(widget);
            }

            WID_SA_RESET_REL => {
                // Reset the starting offsets for the current sprite.
                self.offs_start_map.with_mut(|map| {
                    map.remove(&self.current_sprite.get());
                });
                w.set_dirty();
            }

            WID_SA_CENTRE => {
                let centre = !get_centre();
                set_centre(centre);
                w.set_widget_lowered_state(widget, centre);
                w.set_dirty();
            }

            WID_SA_CROSSHAIR => {
                let crosshair = !get_crosshair();
                set_crosshair(crosshair);
                w.set_widget_lowered_state(widget, crosshair);
                w.set_dirty();
            }

            _ => {
                if is_inside_bs(
                    widget.cast_unsigned() as usize,
                    WID_SA_ZOOM.cast_unsigned() as usize,
                    usize::from(ZoomLevel::End.to_underlying().cast_unsigned()),
                ) {
                    set_zoom(ZoomLevel::from_underlying((widget - WID_SA_ZOOM) as i8));
                    w.invalidate_data(0, true);
                }
            }
        }
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else {
            return;
        };

        let Some(mut value) = parse_integer_clamped(str, 10) else {
            return;
        };
        let max = get_max_sprite_id();
        if value >= max {
            value = 0;
        }
        while get_sprite_type(value) != SpriteType::Normal {
            value = value.wrapping_add(1) % max;
        }
        self.current_sprite.set(value);
        self.select_action5_type();
        w.set_dirty();
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        if data == 1 {
            // Sprite picker finished
            w.raise_widget(WID_SA_PICKER);
            w.scrollbar(WID_SA_SCROLLBAR).set_count(sprite_picker_len());
        }

        let gui = &settings_client().gui;
        let zoom_min = gui.zoom_min.get();
        let zoom_max = gui.zoom_max.get();
        let zoom = clamp(get_zoom(), zoom_min, zoom_max);
        set_zoom(zoom);
        for raw in ZoomLevel::Begin.to_underlying()..ZoomLevel::End.to_underlying() {
            let z = ZoomLevel::from_underlying(raw);
            let wid = WID_SA_ZOOM + WidgetID::from(raw);
            w.set_widget_disabled_state(wid, z < zoom_min || z > zoom_max);
            w.set_widget_lowered_state(wid, zoom == z);
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_SA_SCROLLBAR)
            .set_capacity_from_widget(w, WID_SA_LIST, 0);
    }
}

/// `_nested_sprite_aligner_widgets`.
#[rustfmt::skip]
const NESTED_SPRITE_ALIGNER_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_SA_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.sparse_resize),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SA_PREVIOUS), set_string_tip(STR_SPRITE_ALIGNER_PREVIOUS_BUTTON, STR_SPRITE_ALIGNER_PREVIOUS_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SA_GOTO), set_string_tip(STR_SPRITE_ALIGNER_GOTO_BUTTON, STR_SPRITE_ALIGNER_GOTO_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SA_NEXT), set_string_tip(STR_SPRITE_ALIGNER_NEXT_BUTTON, STR_SPRITE_ALIGNER_NEXT_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                end_container(),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_SA_UP), set_sprite_tip(SPR_ARROW_UP, STR_SPRITE_ALIGNER_MOVE_TOOLTIP), set_resize(0, 0), set_minimal_size(11, 11),
                    ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(1, 0),
                end_container(),
                ncontainer(WidgetType::NWID_HORIZONTAL_LTR), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    ncontainer(WidgetType::NWID_VERTICAL),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(0, 1),
                        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_SA_LEFT), set_sprite_tip(SPR_ARROW_LEFT, STR_SPRITE_ALIGNER_MOVE_TOOLTIP), set_resize(0, 0), set_minimal_size(11, 11),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(0, 1),
                    end_container(),
                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_BLUE, WID_SA_SPRITE), set_tool_tip(STR_SPRITE_ALIGNER_SPRITE_TOOLTIP), set_resize(1, 1), set_fill(1, 1),
                    end_container(),
                    ncontainer(WidgetType::NWID_VERTICAL),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(0, 1),
                        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_SA_RIGHT), set_sprite_tip(SPR_ARROW_RIGHT, STR_SPRITE_ALIGNER_MOVE_TOOLTIP), set_resize(0, 0), set_minimal_size(11, 11),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(0, 1),
                    end_container(),
                end_container(),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_SA_DOWN), set_sprite_tip(SPR_ARROW_DOWN, STR_SPRITE_ALIGNER_MOVE_TOOLTIP), set_resize(0, 0), set_minimal_size(11, 11),
                    ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(1, 0),
                end_container(),
                nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_SA_OFFSETS_ABS), set_fill(1, 0), set_resize(1, 0),
                nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_SA_OFFSETS_REL), set_fill(1, 0), set_resize(1, 0),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN_2, Colours::COLOUR_GREY, WID_SA_CENTRE), set_string_tip(STR_SPRITE_ALIGNER_CENTRE_OFFSET, STR_NULL), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SA_RESET_REL), set_string_tip(STR_SPRITE_ALIGNER_RESET_BUTTON, STR_SPRITE_ALIGNER_RESET_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SA_CROSSHAIR), set_string_tip(STR_SPRITE_ALIGNER_CROSSHAIR, STR_NULL), set_fill(1, 0), set_resize(1, 0),
                end_container(),
            end_container(),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SA_PICKER), set_string_tip(STR_SPRITE_ALIGNER_PICKER_BUTTON, STR_SPRITE_ALIGNER_PICKER_TOOLTIP), set_fill(1, 0),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_SA_LIST), set_resize(1, 1), set_matrix_data_tip(1, 0, STR_NULL), set_fill(1, 1), set_scrollbar(WID_SA_SCROLLBAR),
                    nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_SA_SCROLLBAR),
                end_container(),
                ncontainer(WidgetType::NWID_VERTICAL),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SA_ZOOM + ZoomLevel::In4x.to_underlying() as WidgetID), set_string_tip(STR_CONFIG_SETTING_ZOOM_LVL_MIN, STR_NULL), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SA_ZOOM + ZoomLevel::In2x.to_underlying() as WidgetID), set_string_tip(STR_CONFIG_SETTING_ZOOM_LVL_IN_2X, STR_NULL), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SA_ZOOM + ZoomLevel::Normal.to_underlying() as WidgetID), set_string_tip(STR_CONFIG_SETTING_ZOOM_LVL_NORMAL, STR_NULL), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SA_ZOOM + ZoomLevel::Out2x.to_underlying() as WidgetID), set_string_tip(STR_CONFIG_SETTING_ZOOM_LVL_OUT_2X, STR_NULL), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SA_ZOOM + ZoomLevel::Out4x.to_underlying() as WidgetID), set_string_tip(STR_CONFIG_SETTING_ZOOM_LVL_OUT_4X, STR_NULL), set_fill(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_SA_ZOOM + ZoomLevel::Out8x.to_underlying() as WidgetID), set_string_tip(STR_CONFIG_SETTING_ZOOM_LVL_OUT_8X, STR_NULL), set_fill(1, 0),
                end_container(),
            end_container(),
        end_container(),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            ncontainer(WidgetType::NWID_SPACER), set_fill(1, 0), set_resize(1, 0),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_sprite_aligner_desc`.
pub(crate) static SPRITE_ALIGNER_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "sprite_aligner",
    (400, 300),
    WindowClass::WC_SPRITE_ALIGNER,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SPRITE_ALIGNER_WIDGETS,
);

/// `ShowSpriteAlignerWindow`: show the window for aligning sprites.
pub(crate) fn show_sprite_aligner_window() {
    allocate_window_desc_front(&SPRITE_ALIGNER_DESC, WindowNumber::from_base(0), |wno| {
        SpriteAlignerWindow::open(&SPRITE_ALIGNER_DESC, wno)
    });
}
