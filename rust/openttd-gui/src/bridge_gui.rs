/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Graphical user interface for bridge construction (`bridge_gui.cpp`): the window that lists the
//! bridges. The callback of the command, and what finds the bridges for the list, stand in
//! `bridge_gui.rs` of the core.
//!
//! # Safety
//! The statics of this module are read and written on the thread that holds the game state alone, by
//! one load or store each.

use crate::dropdown::show_drop_down_menu;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment};
use openttd_kernels::gui_api::{
    BridgeType, BuildBridgeData, CmdBuildBridge, CommandCallback, EventState, GUIList, GameState,
    Listing, NWidgetPart, Point, PostedCommand, Rect, RustWindowDesc, SortButtonState, TextStyle,
    VehicleType, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowCell, WindowClass,
    WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    World, clamp, close_window_by_class, ctrl_pressed, cursor, draw_sprite_ignore_padding,
    draw_string_multi_line_with_clipping, find_window_by_id, game_mode, get_bridge_spec,
    get_main_view_bottom, get_main_view_top, get_scaled_sprite_size, get_string,
    get_string_bounding_box, get_string_id_bounding_box, get_string_list_bounding_box,
    get_tunnel_bridge_length, is_bridge_available, list_buildable_bridges, maxdim, new_window,
    pack_velocity, screen_size, sort_button_width, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::shared;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_BUTTON_SORT_BY, STR_ERROR_CAN_T_BUILD_BRIDGE_HERE, STR_SELECT_BRIDGE_INFO_NAME,
    STR_SELECT_BRIDGE_INFO_NAME_COST, STR_SELECT_BRIDGE_INFO_NAME_MAX_SPEED,
    STR_SELECT_BRIDGE_INFO_NAME_MAX_SPEED_COST, STR_SELECT_BRIDGE_SELECTION_TOOLTIP,
    STR_SELECT_RAIL_BRIDGE_CAPTION, STR_SELECT_ROAD_BRIDGE_CAPTION, STR_SORT_BY_COST,
    STR_SORT_BY_MAX_SPEED, STR_SORT_BY_NUMBER, STR_TOOLTIP_SORT_CRITERIA, STR_TOOLTIP_SORT_ORDER,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::transport_type::TransportType;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_matrix_data_tip, set_resize,
    set_scrollbar, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_BBS_BRIDGE_LIST, WID_BBS_CAPTION, WID_BBS_DROPDOWN_CRITERIA, WID_BBS_DROPDOWN_ORDER,
    WID_BBS_SCROLLBAR,
};
use std::cell::Cell;

/// `_last_railbridge_type`: the type of the last built rail bridge.
static LAST_RAILBRIDGE_TYPE: GameState<Cell<BridgeType>> = GameState::new(Cell::new(0));
/// `_last_roadbridge_type`: the type of the last built road bridge.
static LAST_ROADBRIDGE_TYPE: GameState<Cell<BridgeType>> = GameState::new(Cell::new(0));
/// `BuildBridgeWindow::last_sorting`: last setting of the sort. At first the default sorting for the
/// bridges.
static LAST_SORTING: GameState<Cell<Listing>> = GameState::new(Cell::new(Listing {
    order: true,
    criteria: 2,
}));

/// `BuildBridgeWindow::sorter_names`: constants for sorting the bridges.
const SORTER_NAMES: [StringID; 3] = [STR_SORT_BY_NUMBER, STR_SORT_BY_COST, STR_SORT_BY_MAX_SPEED];

/// One of the statics of this module, which is loaded and stored as a whole.
#[expect(unsafe_code, reason = "names a static of the module")]
fn stored<T>(place: &'static GameState<Cell<T>>) -> &'static Cell<T> {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*place.get() }
}

/// The type of the last bridge for a transport type. Water ways and air routes don't have bridge
/// types.
fn last_bridge_type(transport_type: TransportType) -> Option<&'static Cell<BridgeType>> {
    match transport_type {
        TransportType::TRANSPORT_ROAD => Some(stored(&LAST_ROADBRIDGE_TYPE)),
        TransportType::TRANSPORT_RAIL => Some(stored(&LAST_RAILBRIDGE_TYPE)),
        _ => None,
    }
}

/// `BuildBridgeWindow`: window class for handling the bridge-build GUI.
struct BuildBridgeWindow {
    /// The bridge to build, but for its type.
    bridge: CmdBuildBridge,
    bridges: WindowCell<GUIList<BuildBridgeData>>,
    /// Scaled width of the bridge icon sprite.
    icon_width: Cell<i32>,
}

impl Drop for BuildBridgeWindow {
    /// The destructor.
    fn drop(&mut self) {
        stored(&LAST_SORTING).set(self.bridges.with(GUIList::get_listing));
    }
}

/// Post the command that builds a bridge.
fn post(bridge: CmdBuildBridge) {
    bridge.post(
        STR_ERROR_CAN_T_BUILD_BRIDGE_HERE,
        CommandCallback::CcBuildBridge,
    );
}

impl BuildBridgeWindow {
    /// The constructor.
    fn open(bridge: CmdBuildBridge, bl: GUIList<BuildBridgeData>) -> WindowRef {
        let transport_type = bridge.transport_type;
        new_window(
            &BUILD_BRIDGE_DESC,
            |_| Self {
                bridge,
                bridges: WindowCell::new(bl),
                icon_width: Cell::new(0),
            },
            |this, w| {
                w.create_nested_tree();
                /* Change the data, or the caption of the gui. Set it to road or rail, accordingly. */
                let caption = if transport_type == TransportType::TRANSPORT_ROAD {
                    STR_SELECT_ROAD_BRIDGE_CAPTION
                } else {
                    STR_SELECT_RAIL_BRIDGE_CAPTION
                };
                w.core_widget(WID_BBS_CAPTION).set_string(caption);
                let number = WindowNumber::from_base(transport_type.to_underlying().into());
                w.finish_init_nested(number); // Initializes 'this.icon_width'.

                w.set_parent(find_window_by_id(WindowClass::WC_BUILD_TOOLBAR, number));
                this.bridges.with_mut(|bridges| {
                    bridges.set_listing(stored(&LAST_SORTING).get());
                    bridges.need_resort();
                });
                this.sort_bridge_list(w);

                let count = this.bridges.with(|bridges| bridges.len());
                w.scrollbar(WID_BBS_SCROLLBAR).set_count(count);
            },
        )
    }

    /// `BuildBridge`.
    fn build_bridge(&self, bridge_type: BridgeType) {
        if let Some(last) = last_bridge_type(self.bridge.transport_type) {
            last.set(bridge_type);
        }
        post(CmdBuildBridge {
            bridge_type,
            ..self.bridge
        });
    }

    /// `SortBridgeList`: sort the buildable bridges.
    fn sort_bridge_list(&self, w: WindowRef) {
        let criterion = self.bridges.with_mut(|bridges| {
            let speed = |bridge: &BuildBridgeData| get_bridge_spec(bridge.index).speed();
            match bridges.sort_type() {
                /* Sort the bridges by their index */
                0 => bridges.sort(|a, b| a.index < b.index),
                /* Sort the bridges by their price */
                1 => bridges.sort(|a, b| a.cost < b.cost),
                /* Sort the bridges by their maximum speed */
                _ => bridges.sort(|a, b| speed(a) < speed(b)),
            };
            bridges.sort_type()
        });

        /* Display the current sort variant */
        w.core_widget(WID_BBS_DROPDOWN_CRITERIA)
            .set_string(SORTER_NAMES[usize::from(criterion)]);

        /* Set the modified widgets dirty */
        w.set_widget_dirty(WID_BBS_DROPDOWN_CRITERIA);
        w.set_widget_dirty(WID_BBS_BRIDGE_LIST);
    }

    /// `GetBridgeSelectString`: get the string to draw in the selection list.
    fn get_bridge_select_string(&self, bridge_data: &BuildBridgeData) -> Vec<u8> {
        let spec = get_bridge_spec(bridge_data.index);
        let material = Integer(spec.material_string().base().into());
        let cost = Integer(bridge_data.cost.cast_unsigned());
        let is_editor = game_mode() == GameMode::GM_EDITOR;
        /* If the bridge has no meaningful speed limit, don't display it. */
        if spec.speed() == u16::MAX {
            return if is_editor {
                get_string(STR_SELECT_BRIDGE_INFO_NAME, [material])
            } else {
                get_string(STR_SELECT_BRIDGE_INFO_NAME_COST, [material, cost])
            };
        }

        let r#type = VehicleType::from_underlying(self.bridge.transport_type.to_underlying());
        let packed_velocity = Integer(pack_velocity(spec.speed().into(), r#type));
        if is_editor {
            let params = [material, packed_velocity];
            get_string(STR_SELECT_BRIDGE_INFO_NAME_MAX_SPEED, params)
        } else {
            let params = [material, packed_velocity, cost];
            get_string(STR_SELECT_BRIDGE_INFO_NAME_MAX_SPEED_COST, params)
        }
    }

    /// Build the bridge of a type and close the window.
    fn choose(&self, w: WindowRef, bridge_type: BridgeType) {
        self.build_bridge(bridge_type);
        w.close(0);
    }
}

impl WindowHandler for BuildBridgeWindow {
    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        match widget {
            WID_BBS_DROPDOWN_ORDER => {
                let text = w.core_widget(widget).string();
                let mut d = get_string_id_bounding_box(text, FontSize::FS_NORMAL);
                /* Doubled since the string is centred and it also looks better. */
                let button = sort_button_width().wrapping_mul(2);
                d.width = d.width.wrapping_add(padding.width).wrapping_add(button);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_BBS_DROPDOWN_CRITERIA => {
                let mut d = get_string_list_bounding_box(&SORTER_NAMES, FontSize::FS_NORMAL);
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_BBS_BRIDGE_LIST => {
                /* Biggest bridge sprite dimension, and biggest text dimension */
                let none = Default::default();
                let (sprite_dim, text_dim) = self.bridges.with(|bridges| {
                    bridges.iter().fold((none, none), |(sprite, text), data| {
                        let icon = get_scaled_sprite_size(get_bridge_spec(data.index).sprite());
                        let string = self.get_bridge_select_string(data);
                        let string = get_string_bounding_box(&string, FontSize::FS_NORMAL);
                        (maxdim(sprite, icon), maxdim(text, string))
                    })
                });
                /* Max of both sizes + account for matrix edges. */
                let height = sprite_dim.height.max(text_dim.height);
                let height = height.wrapping_add(padding.height);
                size.fill.height = height;
                size.resize.height = height;

                self.icon_width.set(sprite_dim.width.cast_signed()); // Width of bridge icon.
                size.size.width = sprite_dim
                    .width
                    .wrapping_add_signed(widget_dimensions().hsep_normal)
                    .wrapping_add(text_dim.width)
                    .wrapping_add(padding.width);
                /* Smallest bridge gui is 4 entries high in the matrix. */
                size.size.height = height.wrapping_mul(4);
            }

            _ => {}
        }
    }

    fn on_initial_position(
        &self,
        w: WindowRef,
        sm_width: i16,
        sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        /* Position the window so hopefully the first bridge from the list is under the mouse pointer. */
        let list = w.widget(WID_BBS_BRIDGE_LIST);
        let list = list.expect("the window has a list of bridges");
        let pos = cursor().pos.get();
        /* point of the top left corner of the window. */
        Point {
            x: clamp(
                pos.x - list.pos_x() - 5,
                0,
                screen_size().0 - i32::from(sm_width),
            ),
            y: clamp(
                pos.y - list.pos_y() - 5,
                get_main_view_top(),
                get_main_view_bottom() - i32::from(sm_height),
            ),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_BBS_DROPDOWN_ORDER => {
                let state = if self.bridges.with(GUIList::is_desc_sort_order) {
                    SortButtonState::SBS_DOWN
                } else {
                    SortButtonState::SBS_UP
                };
                w.draw_sort_button_state(widget, state);
            }

            WID_BBS_BRIDGE_LIST => {
                let step_height = w.resize().step_height.cast_signed();
                let dimensions: WidgetDimensions = widget_dimensions();
                let mut tr = r.with_height(step_height, false).shrink(dimensions.matrix);
                let rtl = current_text_dir() == TextDirection::TD_RTL;
                let icon_width = self.icon_width.get();
                self.bridges.with(|bridges| {
                    let vscroll = w.scrollbar(WID_BBS_SCROLLBAR);
                    for data in &bridges[vscroll.visible_range(bridges.len())] {
                        let b = get_bridge_spec(data.index);
                        draw_sprite_ignore_padding(
                            b.sprite(),
                            b.pal(),
                            tr.with_width(icon_width, rtl),
                            StringAlignment::SA_HOR_CENTER.with(StringAlignment::SA_BOTTOM),
                        );
                        let _ = draw_string_multi_line_with_clipping(
                            tr.indent(icon_width + dimensions.hsep_normal, rtl),
                            &self.get_bridge_select_string(data),
                            TextStyle::DEFAULT,
                        );
                        tr = tr.translate(0, step_height);
                    }
                });
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original cuts the distance from '1' to a uint8_t"
    )]
    fn on_key_press(&self, w: WindowRef, _key: u32, keycode: u16) -> EventState {
        let i = keycode.wrapping_sub(u16::from(b'1')) as u8;
        let bridge = self.bridges.with(|bridges| {
            let data = bridges.get(usize::from(i)).filter(|_| i < 9);
            data.map(|data| data.index)
        });
        let Some(bridge_type) = bridge else {
            return EventState::ES_NOT_HANDLED;
        };
        /* Build the requested bridge */
        self.choose(w, bridge_type);
        EventState::ES_HANDLED
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_BBS_BRIDGE_LIST => {
                let clicked = self.bridges.with(|bridges| {
                    let vscroll = w.scrollbar(WID_BBS_SCROLLBAR);
                    let place = vscroll.scrolled_item(bridges.len(), pt.y, w, widget, 0, -1);
                    place.map(|place| bridges[place].index)
                });
                if let Some(bridge_type) = clicked {
                    self.choose(w, bridge_type);
                }
            }

            WID_BBS_DROPDOWN_ORDER => {
                self.bridges.with_mut(GUIList::toggle_sort_order);
                w.set_dirty();
            }

            WID_BBS_DROPDOWN_CRITERIA => {
                let selected = self.bridges.with(GUIList::sort_type).into();
                show_drop_down_menu(w, &SORTER_NAMES, selected, widget, 0, 0, 0);
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`SetSortType` takes the index of the item as a byte"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if widget == WID_BBS_DROPDOWN_CRITERIA
            && i32::from(self.bridges.with(GUIList::sort_type)) != index
        {
            self.bridges
                .with_mut(|bridges| bridges.set_sort_type(index as u8, SORTER_NAMES.len()));

            self.sort_bridge_list(w);
        }
    }

    fn on_resize(&self, w: WindowRef) {
        let vscroll = w.scrollbar(WID_BBS_SCROLLBAR);
        vscroll.set_capacity_from_widget(w, WID_BBS_BRIDGE_LIST, 0);
    }
}

/// `_nested_build_bridge_widgets`: widgets of the bridge gui.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_BRIDGE_WIDGETS: &[NWidgetPart] = &[
    /* Header */
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_BBS_CAPTION), set_string_tip(STR_SELECT_RAIL_BRIDGE_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),

    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            /* Sort order + criteria buttons */
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_DARK_GREEN, WID_BBS_DROPDOWN_ORDER), set_fill(1, 0), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_DARK_GREEN, WID_BBS_DROPDOWN_CRITERIA), set_fill(1, 0), set_tool_tip(STR_TOOLTIP_SORT_CRITERIA),
            end_container(),
            /* Matrix. */
            nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_DARK_GREEN, WID_BBS_BRIDGE_LIST), set_fill(1, 0), set_resize(0, 22), set_matrix_data_tip(1, 0, STR_SELECT_BRIDGE_SELECTION_TOOLTIP), set_scrollbar(WID_BBS_SCROLLBAR),
        end_container(),

        /* scrollbar + resize button */
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_DARK_GREEN, WID_BBS_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_DARK_GREEN),
        end_container(),
    end_container(),
];

/// `_build_bridge_desc`: window definition for the rail bridge selection window.
pub(crate) static BUILD_BRIDGE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_bridge",
    (200, 114),
    WindowClass::WC_BUILD_BRIDGE,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_BRIDGE_WIDGETS,
);

/// `ShowBuildBridgeWindow`: prepare the data for the build a bridge window. If we can't build a
/// bridge under the given conditions show an error message.
///
/// `start` is the start tile of the bridge and `end` its end tile, `transport_type` the transport
/// type, and `road_rail_type` the road/rail type.
pub(crate) fn show_build_bridge_window(
    start: TileIndex,
    end: TileIndex,
    transport_type: TransportType,
    road_rail_type: u8,
) {
    close_window_by_class(WindowClass::WC_BUILD_BRIDGE, 0);

    /* The bridge length without ramps. */
    let bridge_len = get_tunnel_bridge_length(World::new(shared()).dimensions, start, end);

    let bridge = CmdBuildBridge {
        tile_end: end,
        tile_start: start,
        transport_type,
        bridge_type: 0,
        road_rail_type,
    };

    /* If Ctrl is being pressed, check whether the last bridge built is available
     * If so, return this bridge type. Otherwise continue normally.
     * We store bridge types for each transport type, so we have to check for
     * the transport type beforehand.
     */
    let bridge_type = last_bridge_type(transport_type).map_or(0, Cell::get);
    if ctrl_pressed() && is_bridge_available(bridge_type, bridge_len) {
        post(CmdBuildBridge {
            bridge_type,
            ..bridge
        });
        return;
    }

    if let Some(bl) = list_buildable_bridges(bridge, bridge_len) {
        BuildBridgeWindow::open(bridge, bl);
    }
}
