/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUIs for building trees (`tree_gui.cpp`): the window that plants them. In the scenario editor it
//! plants groups of them too, and trees all over the map.

use openttd_kernels::gfx_type::Colours;
use openttd_kernels::gui_api::{
    CmdPlantTree, CommandCallback, CompanyRef, Dimension, HighLightStyle, NWidContainerFlag,
    NWidContainerFlags, NWidgetPart, PAL_NONE, PALETTE_TO_GREEN, PALETTE_TO_PALE_GREEN,
    PALETTE_TO_RED, PALETTE_TO_YELLOW, PalSpriteID, Point, PostedCommand, Rect, RustWindowDesc,
    SPR_CURSOR_TREE, SZSP_HORIZONTAL, TREE_BASE_BY_LANDSCAPE, TREE_COUNT_BY_LANDSCAPE,
    ViewportDragDropSelectionProcess, ViewportPlaceMethod, WidgetID, WidgetRef, WidgetSize,
    WidgetType, WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, allocate_window_desc_front, ceil_div, centre_bounds, ctrl_pressed,
    draw_sprite, game_mode, get_sprite_size, gui_zoom, interactive_random_range, local_company,
    make_background, make_horizontal, make_vertical, mark_whole_screen_dirty, new_window,
    plant_tree_group_around_tile, plant_trees_randomly, reset_object_to_place, scale_gui_trad,
    set_object_to_place, settings_game, snd_confirm_beep, tile_virt_xy,
    vp_select_tiles_with_method, vp_start_dragging, vp_start_place_sizing,
};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::table::strings::{
    STR_ERROR_CAN_T_PLANT_TREE_HERE, STR_PLANT_TREE_CAPTION, STR_PLANT_TREE_TOOLTIP,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS, STR_TREES_MODE_FOREST_LG_BUTTON,
    STR_TREES_MODE_FOREST_LG_TOOLTIP, STR_TREES_MODE_FOREST_SM_BUTTON,
    STR_TREES_MODE_FOREST_SM_TOOLTIP, STR_TREES_MODE_NORMAL_BUTTON, STR_TREES_MODE_NORMAL_TOOLTIP,
    STR_TREES_RANDOM_TREES_BUTTON, STR_TREES_RANDOM_TREES_TOOLTIP, STR_TREES_RANDOM_TYPE,
    STR_TREES_RANDOM_TYPE_TOOLTIP,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::tree_map::TreeType;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_function, nwidget_id, set_fill,
    set_padding_all, set_pip, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_BT_MANY_RANDOM, WID_BT_MODE_FOREST_LG, WID_BT_MODE_FOREST_SM, WID_BT_MODE_NORMAL,
    WID_BT_SE_PANE, WID_BT_TYPE_BUTTON_FIRST, WID_BT_TYPE_RANDOM,
};
use std::cell::Cell;

/// `tree_sprites`: tree sprites with their palettes.
#[rustfmt::skip] // The rows of the original.
const TREE_SPRITES: [PalSpriteID; 41] = [
    PalSpriteID::new(1621, PAL_NONE), PalSpriteID::new(1635, PAL_NONE), PalSpriteID::new(1656, PAL_NONE), PalSpriteID::new(1579, PAL_NONE),
    PalSpriteID::new(1607, PAL_NONE), PalSpriteID::new(1593, PAL_NONE), PalSpriteID::new(1614, PAL_NONE), PalSpriteID::new(1586, PAL_NONE),
    PalSpriteID::new(1663, PAL_NONE), PalSpriteID::new(1677, PAL_NONE), PalSpriteID::new(1691, PAL_NONE), PalSpriteID::new(1705, PAL_NONE),
    PalSpriteID::new(1711, PAL_NONE), PalSpriteID::new(1746, PAL_NONE), PalSpriteID::new(1753, PAL_NONE), PalSpriteID::new(1732, PAL_NONE),
    PalSpriteID::new(1739, PAL_NONE), PalSpriteID::new(1718, PAL_NONE), PalSpriteID::new(1725, PAL_NONE), PalSpriteID::new(1760, PAL_NONE),
    PalSpriteID::new(1838, PAL_NONE), PalSpriteID::new(1844, PAL_NONE), PalSpriteID::new(1866, PAL_NONE), PalSpriteID::new(1871, PAL_NONE),
    PalSpriteID::new(1899, PAL_NONE), PalSpriteID::new(1935, PAL_NONE), PalSpriteID::new(1928, PAL_NONE), PalSpriteID::new(1915, PAL_NONE),
    PalSpriteID::new(1887, PAL_NONE), PalSpriteID::new(1908, PAL_NONE), PalSpriteID::new(1824, PAL_NONE), PalSpriteID::new(1943, PAL_NONE),
    PalSpriteID::new(1950, PAL_NONE), PalSpriteID::new(1957, PALETTE_TO_GREEN), PalSpriteID::new(1964, PALETTE_TO_RED), PalSpriteID::new(1971, PAL_NONE),
    PalSpriteID::new(1978, PAL_NONE), PalSpriteID::new(1985, PALETTE_TO_RED), PalSpriteID::new(1992, PALETTE_TO_PALE_GREEN), PalSpriteID::new(1999, PALETTE_TO_YELLOW), PalSpriteID::new(2006, PALETTE_TO_RED),
];

/// The first tree type of the landscape and the number of its types.
fn types_of_landscape() -> (u8, u8) {
    let landscape = settings_game().game_creation.landscape.get();
    let landscape = usize::from(landscape.to_underlying());
    (
        TREE_BASE_BY_LANDSCAPE[landscape],
        TREE_COUNT_BY_LANDSCAPE[landscape],
    )
}

/// `GetMaxTreeSpriteSize`: calculate the maximum size of all tree sprites. Returns the dimension of
/// the largest tree sprite.
fn get_max_tree_sprite_size() -> Dimension {
    let (base, count) = types_of_landscape();

    let mut width = scale_gui_trad(32); // default width - WD_FRAMERECT_LEFT
    let mut height = scale_gui_trad(39); // default height - BUTTON_BOTTOM_OFFSET

    /* The original stops at the end of the table. */
    let sprites = TREE_SPRITES.iter().skip(base.into()).take(count.into());
    for tree in sprites {
        let (this_size, offset) = get_sprite_size(tree.sprite, gui_zoom());
        width = width.max(2 * this_size.width.cast_signed().max(-offset.x));
        height = height.max(this_size.height.cast_signed().max(-offset.y));
    }

    Dimension {
        width: width.cast_unsigned(),
        height: height.cast_unsigned(),
    }
}

/// `BuildTreesWindow::BUTTON_BOTTOM_OFFSET`: visual Y offset of tree root from the bottom of the
/// tree type buttons.
const BUTTON_BOTTOM_OFFSET: i32 = 7;

/// `BuildTreesWindow::PlantingMode`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PlantingMode(u8);

impl PlantingMode {
    const PM_NORMAL: Self = Self(0);
    const PM_FOREST_SM: Self = Self(1);
    const PM_FOREST_LG: Self = Self(2);
}

/// No tree is chosen.
const NO_TREE: i32 = -1;
/// `TREE_INVALID`, as the tree to plant: a random one.
const RANDOM_TREE: i32 = TreeType::TREE_INVALID.to_underlying() as i32;

/// `BuildTreesWindow`: the build trees window.
struct BuildTreesWindow {
    /// Tree number to plant, [`RANDOM_TREE`] for a random tree, or [`NO_TREE`].
    tree_to_plant: Cell<i32>,
    /// Current mode for planting.
    mode: Cell<PlantingMode>,
}

impl BuildTreesWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &BUILD_TREES_DESC,
            |_| Self {
                tree_to_plant: Cell::new(NO_TREE),
                mode: Cell::new(PlantingMode::PM_NORMAL),
            },
            |_, w| {
                w.create_nested_tree();
                reset_object_to_place();

                w.lower_widget(WID_BT_MODE_NORMAL);
                /* Show scenario editor tools in editor */
                if game_mode() != GameMode::GM_EDITOR {
                    w.set_displayed_plane(WID_BT_SE_PANE, SZSP_HORIZONTAL);
                }
                w.finish_init_nested(window_number);
            },
        )
    }

    /// `UpdateMode`: update the GUI and enable/disable planting to reflect selected options.
    fn update_mode(&self, w: WindowRef) {
        w.raise_buttons(false);

        let current_tree = self.tree_to_plant.get();

        if current_tree >= 0 {
            /* Activate placement */
            snd_confirm_beep();
            let mode = HighLightStyle::HT_RECT.with(HighLightStyle::HT_DIAGONAL);
            set_object_to_place(
                SPR_CURSOR_TREE,
                PAL_NONE,
                mode,
                w.window_class(),
                w.window_number(),
            );
            /* set_object_to_place may abort this window's own tool, which sets tree_to_plant to -1. */
            self.tree_to_plant.set(current_tree);
        } else {
            /* Deactivate placement */
            reset_object_to_place();
        }

        let tree_to_plant = self.tree_to_plant.get();
        if tree_to_plant == RANDOM_TREE {
            w.lower_widget(WID_BT_TYPE_RANDOM);
        } else if tree_to_plant >= 0 {
            w.lower_widget(WID_BT_TYPE_BUTTON_FIRST + tree_to_plant);
        }

        w.lower_widget(match self.mode.get() {
            PlantingMode::PM_NORMAL => WID_BT_MODE_NORMAL,
            PlantingMode::PM_FOREST_SM => WID_BT_MODE_FOREST_SM,
            PlantingMode::PM_FOREST_LG => WID_BT_MODE_FOREST_LG,
            _ => not_reached(),
        });

        w.set_dirty();
    }

    /// Choose a tree, or none if it was chosen already.
    fn choose_tree(&self, w: WindowRef, tree: i32) {
        let chosen = self.tree_to_plant.get() == tree;
        self.tree_to_plant.set(if chosen { NO_TREE } else { tree });
        self.update_mode(w);
    }

    /// Choose a way of planting.
    fn choose_mode(&self, w: WindowRef, mode: PlantingMode) {
        self.mode.set(mode);
        self.update_mode(w);
    }

    /// Whether a drag marks an area, which is planted at its end, as in the game. In the editor each
    /// tile on its way is planted, or a group around it.
    fn plants_area(&self) -> bool {
        game_mode() != GameMode::GM_EDITOR && self.mode.get() == PlantingMode::PM_NORMAL
    }

    /// `static_cast<uint8_t>(tree_to_plant)`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original passes the int as a uint8_t"
    )]
    fn tree_type(&self) -> u8 {
        self.tree_to_plant.get() as u8
    }

    /// `DoPlantForest`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original casts the sum to a TreeType"
    )]
    fn do_plant_forest(&self, tile: TileIndex) {
        let random = self.tree_to_plant.get() == RANDOM_TREE;
        let treetype = if random {
            let (base, count) = types_of_landscape();
            (interactive_random_range(count.into()) + u32::from(base)) as u8
        } else {
            self.tree_type()
        };
        let large = self.mode.get() == PlantingMode::PM_FOREST_LG;
        let radius = if large { 12 } else { 5 };
        let count = if large { 12 } else { 5 };
        /* Create tropic zones only when the tree type is selected by the user and not picked randomly. */
        let treetype = TreeType::from_underlying(treetype);
        plant_tree_group_around_tile(tile, treetype, radius, count, !random);
    }
}

impl WindowHandler for BuildTreesWindow {
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget >= WID_BT_TYPE_BUTTON_FIRST {
            /* Ensure tree type buttons are sized after the largest tree type */
            let d = get_max_tree_sprite_size();
            size.size.width = d.width.wrapping_add(size.padding.width);
            size.size.height = d
                .height
                .wrapping_add(size.padding.height)
                .wrapping_add_signed(scale_gui_trad(BUTTON_BOTTOM_OFFSET)); // we need some more space
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget >= WID_BT_TYPE_BUTTON_FIRST {
            let index = widget - WID_BT_TYPE_BUTTON_FIRST;
            let tree = TREE_SPRITES[index.cast_unsigned() as usize];
            /* Trees "grow" in the centre on the bottom line of the buttons */
            draw_sprite(
                tree.sprite,
                tree.pal,
                centre_bounds(r.left, r.right, 0),
                r.bottom - scale_gui_trad(BUTTON_BOTTOM_OFFSET),
                None,
                gui_zoom(),
            );
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            // tree of random type.
            WID_BT_TYPE_RANDOM => self.choose_tree(w, RANDOM_TREE),

            // place trees randomly over the landscape
            WID_BT_MANY_RANDOM => {
                snd_confirm_beep();
                plant_trees_randomly();
                mark_whole_screen_dirty();
            }

            WID_BT_MODE_NORMAL => self.choose_mode(w, PlantingMode::PM_NORMAL),

            WID_BT_MODE_FOREST_SM => {
                native_assert!(game_mode() == GameMode::GM_EDITOR);
                self.choose_mode(w, PlantingMode::PM_FOREST_SM);
            }

            WID_BT_MODE_FOREST_LG => {
                native_assert!(game_mode() == GameMode::GM_EDITOR);
                self.choose_mode(w, PlantingMode::PM_FOREST_LG);
            }

            _ => {
                if widget >= WID_BT_TYPE_BUTTON_FIRST {
                    self.choose_tree(w, widget - WID_BT_TYPE_BUTTON_FIRST);
                }
            }
        }
    }

    fn on_place_object(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        let process = ViewportDragDropSelectionProcess::DDSP_PLANT_TREES;
        if self.plants_area() {
            vp_start_place_sizing(tile, ViewportPlaceMethod::VPM_X_AND_Y, process);
        } else {
            vp_start_dragging(process);
        }
    }

    fn on_place_drag(
        &self,
        _w: WindowRef,
        select_method: ViewportPlaceMethod,
        _select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
    ) {
        if self.plants_area() {
            vp_select_tiles_with_method(pt.x, pt.y, select_method);
        } else {
            let tile = tile_virt_xy(pt);

            if self.mode.get() == PlantingMode::PM_NORMAL {
                CmdPlantTree {
                    tile,
                    start_tile: tile,
                    tree_to_plant: self.tree_type(),
                    diagonal: false,
                }
                .post(StringID::from_base(0), CommandCallback::NONE);
            } else {
                self.do_plant_forest(tile);
            }
        }
    }

    fn on_place_mouse_up(
        &self,
        _w: WindowRef,
        _select_method: ViewportPlaceMethod,
        select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
        start_tile: TileIndex,
        end_tile: TileIndex,
    ) {
        if self.plants_area()
            && pt.x != -1
            && select_proc == ViewportDragDropSelectionProcess::DDSP_PLANT_TREES
        {
            CmdPlantTree {
                tile: end_tile,
                start_tile,
                tree_to_plant: self.tree_type(),
                diagonal: ctrl_pressed(),
            }
            .post(STR_ERROR_CAN_T_PLANT_TREE_HERE, CommandCallback::NONE);
        }
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        self.tree_to_plant.set(NO_TREE);
        self.update_mode(w);
    }
}

/// Containers whose children are of one size.
const EQUAL_SIZE: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);

/// `MakeTreeTypeButtons`: make widgets for the current available tree types.
///
/// This does not use a `NWID_MATRIX` or `WWT_MATRIX` control as those are more difficult to get
/// producing the correct result than dynamically building the widgets is.
fn make_tree_type_buttons() -> WidgetRef {
    let (type_base, type_count) = types_of_landscape();

    /* Toyland has 9 tree types, which look better in 3x3 than 4x3 */
    let num_columns = if type_count == 9 { 3 } else { 4 };
    let num_rows = ceil_div(type_count.into(), num_columns);
    let mut cur_type = type_base;

    let vstack = make_vertical(EQUAL_SIZE);
    vstack.set_pip(0, 1, 0);

    for _row in 0..num_rows {
        let hstack = make_horizontal(EQUAL_SIZE);
        hstack.set_pip(0, 1, 0);
        for _col in 0..num_columns {
            if cur_type > type_base + type_count {
                break;
            }
            let widget = WID_BT_TYPE_BUTTON_FIRST + WidgetID::from(cur_type);
            let button = make_background(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, widget);
            button.set_tool_tip(STR_PLANT_TREE_TOOLTIP);
            hstack.add(button);
            cur_type += 1;
        }
        vstack.add(hstack);
    }

    vstack
}

/// `_nested_build_trees_widgets`.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_TREES_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_PLANT_TREE_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, 1, 0), set_padding_all(2),
            nwidget_function(|| Some(make_tree_type_buttons())),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BT_TYPE_RANDOM), set_string_tip(STR_TREES_RANDOM_TYPE, STR_TREES_RANDOM_TYPE_TOOLTIP),
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_BT_SE_PANE),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, 1, 0),
                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BT_MODE_NORMAL), set_fill(1, 0), set_string_tip(STR_TREES_MODE_NORMAL_BUTTON, STR_TREES_MODE_NORMAL_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BT_MODE_FOREST_SM), set_fill(1, 0), set_string_tip(STR_TREES_MODE_FOREST_SM_BUTTON, STR_TREES_MODE_FOREST_SM_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BT_MODE_FOREST_LG), set_fill(1, 0), set_string_tip(STR_TREES_MODE_FOREST_LG_BUTTON, STR_TREES_MODE_FOREST_LG_TOOLTIP),
                    end_container(),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_BT_MANY_RANDOM), set_string_tip(STR_TREES_RANDOM_TREES_BUTTON, STR_TREES_RANDOM_TREES_TOOLTIP),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
];

/// `_build_trees_desc`.
pub(crate) static BUILD_TREES_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_tree",
    (0, 0),
    WindowClass::WC_BUILD_TREES,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_TREES_WIDGETS,
);

/// `ShowBuildTreesToolbar`.
pub(crate) fn show_build_trees_toolbar() {
    if game_mode() != GameMode::GM_EDITOR && !CompanyRef::is_valid_id(local_company(shared())) {
        return;
    }
    allocate_window_desc_front(
        &BUILD_TREES_DESC,
        WindowNumber::from_base(0),
        BuildTreesWindow::open,
    );
}
