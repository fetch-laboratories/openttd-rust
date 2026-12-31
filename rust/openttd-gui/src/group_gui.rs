/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for the group window (`group_gui.cpp`): the tree of a company's groups beside the list of the
//! vehicles in one of them. The list itself is in `vehicle_gui_base.rs`, and the callbacks of the
//! commands are in `group_gui.rs` of the core.
//!
//! A command that this window posts can come back into it before the post returns, so no cell is lent
//! over one. The list of groups names what the last paint showed: a click or a drop on a group that
//! was deleted since does nothing.

use crate::autoreplace_gui::show_replace_group_vehicle_window;
use crate::build_vehicle_gui::build_window::show_build_vehicle_window;
use crate::dropdown::show_drop_down_list;
use crate::misc_gui::{show_query, show_query_string};
use crate::vehicle_gui::list_window::show_vehicle_list_window_of_shared_orders;
use crate::vehicle_gui::view_window::show_vehicle_view_window;
use crate::vehicle_gui::{integer, set_mouse_cursor_vehicle, signed};
use crate::vehicle_gui_base::{
    ActionDropdownItem, BaseVehicleListWindow, GroupBy, ShownActions, VEHICLE_GROUP_BY_NAMES,
    for_type, get_cargo_filter_label, get_vehicle_list_height,
};
use openttd_core::bitmath_func::{assign_bit16, has_bit};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::{CompanyID, Owner};
use openttd_kernels::gfx_type::{
    Colours, FontSize, PaletteID, SpriteID, StringAlignment, TextColour,
};
use openttd_kernels::group::Group;
use openttd_kernels::group_type::{GroupID, MAX_LENGTH_GROUP_NAME_CHARS};
use openttd_kernels::gui_api::{
    AlterGroupMode, AspectFlag, AspectFlags, CmdAddSharedVehicleGroup, CmdAddVehicleGroup,
    CmdAlterGroup, CmdCreateGroup, CmdDeleteGroup, CmdRemoveAllVehiclesGroup, CmdSetGroupFlag,
    ColourShade, CommandCallback, Dimension, DropDownOptions, EngineImageType, Fill, GUIList,
    GroupFlag, GroupRef, HighLightStyle, NWidContainerFlag, NWidContainerFlags, NWidgetPart,
    PAL_NONE, PALETTE_CRASH, Point, PostedCommand, QueryCallback, QueryCallbackProc,
    QueryStringFlag, QueryStringFlags, Rect, RectPadding, RustWindowDesc, SPR_CIRCLE_FOLDED,
    SPR_CIRCLE_UNFOLDED, SPR_CURSOR_MOUSE, SPR_FLAG_VEH_RUNNING, SPR_FLAG_VEH_STOPPED,
    SPR_GROUP_CREATE_TRAIN, SPR_GROUP_DELETE_TRAIN, SPR_GROUP_LIVERY_TRAIN, SPR_GROUP_RENAME_TRAIN,
    SPR_GROUP_REPLACE_ACTIVE, SPR_GROUP_REPLACE_OFF_TRAIN, SPR_GROUP_REPLACE_ON_TRAIN,
    SPR_GROUP_REPLACE_PROTECT, SPR_PROFIT_LOT, SPR_PROFIT_NA, SPR_PROFIT_NEGATIVE, SPR_PROFIT_SOME,
    SpecialMouseMode, TextStyle, VehicleID, VehicleRef, VehicleType, WidgetDimensions, WidgetID,
    WidgetSize, WidgetType, WindowCell, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, allocate_window_desc_front, centre_bounds,
    close_window_by_class, ctrl_pressed, current_company, cursor, draw_sprite_ignore_padding,
    draw_string_in, find_window_by_id, get_colour_gradient, get_encoded_string,
    get_group_num_vehicle, get_group_num_vehicle_min_age, get_group_profit_last_year_min_age,
    get_height, get_param_max_digits, get_param_max_value, get_scaled_sprite_size, get_string,
    get_string_bounding_box, get_string_id_bounding_box, get_string_list_width,
    get_window_class_for_vehicle_type, gfx_draw_line, gfx_fill_rect, group_list,
    group_statistics_get, groups, is_all_group_id, is_default_group_id, is_valid_company,
    local_company, maxdim, new_window, reset_object_to_place, set_object_to_place_wnd,
    show_company_livery_window, show_orders_window, special_mouse_mode, std_sort,
    str_natural_compare, using_wallclock_units, vehicle_clicked, vehicles_clicked,
    widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::table::strings::{
    STR_BUTTON_SORT_BY, STR_COMPANY_NAME, STR_ERROR_GROUP_CAN_T_ADD_SHARED_VEHICLE,
    STR_ERROR_GROUP_CAN_T_ADD_VEHICLE, STR_ERROR_GROUP_CAN_T_CREATE, STR_ERROR_GROUP_CAN_T_DELETE,
    STR_ERROR_GROUP_CAN_T_REMOVE_ALL_VEHICLES, STR_ERROR_GROUP_CAN_T_RENAME,
    STR_ERROR_GROUP_CAN_T_SET_PARENT, STR_GROUP_ALL_TRAINS, STR_GROUP_COUNT_WITH_SUBGROUP,
    STR_GROUP_CREATE_TOOLTIP, STR_GROUP_DEFAULT_TRAINS, STR_GROUP_DELETE_QUERY_TEXT,
    STR_GROUP_DELETE_TOOLTIP, STR_GROUP_LIVERY_TOOLTIP, STR_GROUP_NAME, STR_GROUP_OCCUPANCY,
    STR_GROUP_OCCUPANCY_VALUE, STR_GROUP_PROFIT_LAST_PERIOD, STR_GROUP_PROFIT_LAST_YEAR,
    STR_GROUP_PROFIT_THIS_PERIOD, STR_GROUP_PROFIT_THIS_YEAR, STR_GROUP_RENAME_CAPTION,
    STR_GROUP_RENAME_TOOLTIP, STR_GROUP_REPLACE_PROTECTION_TOOLTIP,
    STR_GROUPS_CLICK_ON_GROUP_FOR_TOOLTIP, STR_JUST_COMMA, STR_JUST_CURRENCY_LONG, STR_NULL,
    STR_QUERY_GROUP_DELETE_CAPTION, STR_STATION_VIEW_GROUP, STR_TOOLTIP_FILTER_CRITERIA,
    STR_TOOLTIP_GROUP_ORDER, STR_TOOLTIP_SORT_CRITERIA, STR_TOOLTIP_SORT_ORDER,
    STR_VEHICLE_LIST_AVAILABLE_ENGINES_TOOLTIP, STR_VEHICLE_LIST_AVAILABLE_TRAINS,
    STR_VEHICLE_LIST_MANAGE_LIST, STR_VEHICLE_LIST_MANAGE_LIST_TOOLTIP,
    STR_VEHICLE_LIST_MASS_START_LIST_TOOLTIP, STR_VEHICLE_LIST_MASS_STOP_LIST_TOOLTIP,
    STR_VEHICLE_LIST_TRAIN_CAPTION, STR_VEHICLE_LIST_TRAIN_LIST_TOOLTIP,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::vehicle_func::VEHICLE_PROFIT_THRESHOLD;
use openttd_kernels::vehiclelist::VehicleListIdentifier;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_aspect, set_fill,
    set_matrix_data_tip, set_minimal_size, set_minimal_text_lines, set_resize, set_scrollbar,
    set_sprite_tip, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_GL_ALL_VEHICLES, WID_GL_AVAILABLE_VEHICLES, WID_GL_CAPTION, WID_GL_CREATE_GROUP,
    WID_GL_DEFAULT_VEHICLES, WID_GL_DELETE_GROUP, WID_GL_FILTER_BY_CARGO, WID_GL_GROUP_BY_DROPDOWN,
    WID_GL_GROUP_BY_ORDER, WID_GL_INFO, WID_GL_LIST_GROUP, WID_GL_LIST_GROUP_SCROLLBAR,
    WID_GL_LIST_VEHICLE, WID_GL_LIST_VEHICLE_SCROLLBAR, WID_GL_LIVERY_GROUP,
    WID_GL_MANAGE_VEHICLES_DROPDOWN, WID_GL_RENAME_GROUP, WID_GL_REPLACE_PROTECTION,
    WID_GL_SORT_BY_DROPDOWN, WID_GL_SORT_BY_ORDER, WID_GL_START_ALL, WID_GL_STOP_ALL,
};
use std::cell::Cell;
use std::ffi::c_void;
use std::ops::{Index, IndexMut};

/// The buttons of a column are equally high.
const EQUAL_SIZE: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);
/// The list of groups gets the height that is left.
const BIG_FIRST: NWidContainerFlags = NWidContainerFlags::from_element(NWidContainerFlag::BigFirst);
/// `SetAspect` without flags.
const RESIZE_X: AspectFlags = AspectFlags::from_element(AspectFlag::ResizeX);
/// `WidgetDimensions::unscaled.framerect.Vertical()`.
const FRAMERECT_VERTICAL: u8 =
    WidgetDimensions::UNSCALED.framerect.top + WidgetDimensions::UNSCALED.framerect.bottom;

/// `_nested_group_widgets`.
#[rustfmt::skip]
const NESTED_GROUP_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL), // Window header
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_GL_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        // left part
        ncontainer_flags(WidgetType::NWID_VERTICAL, BIG_FIRST),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_GL_ALL_VEHICLES), set_fill(1, 0), end_container(),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_GL_DEFAULT_VEHICLES), set_fill(1, 0), end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_GL_LIST_GROUP), set_matrix_data_tip(1, 0, STR_GROUPS_CLICK_ON_GROUP_FOR_TOOLTIP),
                        set_fill(1, 0), set_resize(0, 1), set_scrollbar(WID_GL_LIST_GROUP_SCROLLBAR),
                nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_GL_LIST_GROUP_SCROLLBAR),
            end_container(),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_GL_INFO), set_fill(1, 1), set_minimal_text_lines(3, FRAMERECT_VERTICAL, FontSize::FS_NORMAL), end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_GL_CREATE_GROUP),
                        set_tool_tip(STR_GROUP_CREATE_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_GL_DELETE_GROUP),
                        set_tool_tip(STR_GROUP_DELETE_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_GL_RENAME_GROUP),
                        set_tool_tip(STR_GROUP_RENAME_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_GL_LIVERY_GROUP),
                        set_tool_tip(STR_GROUP_LIVERY_TOOLTIP),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_fill(1, 0), end_container(),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_GL_REPLACE_PROTECTION),
                        set_tool_tip(STR_GROUP_REPLACE_PROTECTION_TOOLTIP),
            end_container(),
        end_container(),
        // right part
        ncontainer(WidgetType::NWID_VERTICAL),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_GL_GROUP_BY_ORDER), set_fill(1, 1), set_minimal_size(0, 12), set_string_tip(STR_STATION_VIEW_GROUP, STR_TOOLTIP_GROUP_ORDER),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_GL_SORT_BY_ORDER), set_fill(1, 1), set_minimal_size(0, 12), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER),
                end_container(),
                ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE),
                    nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_GL_GROUP_BY_DROPDOWN), set_fill(1, 1), set_minimal_size(0, 12), set_tool_tip(STR_TOOLTIP_GROUP_ORDER),
                    nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_GL_SORT_BY_DROPDOWN), set_fill(1, 1), set_minimal_size(0, 12), set_tool_tip(STR_TOOLTIP_SORT_CRITERIA),
                end_container(),
                ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE),
                    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_minimal_text_lines(1, FRAMERECT_VERTICAL, FontSize::FS_NORMAL), set_fill(0, 1), set_resize(1, 0), end_container(),
                    ncontainer(WidgetType::NWID_HORIZONTAL),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_GL_FILTER_BY_CARGO), set_minimal_size(0, 12), set_fill(0, 1), set_tool_tip(STR_TOOLTIP_FILTER_CRITERIA),
                        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_minimal_size(0, 12), set_fill(0, 1), set_resize(1, 0), end_container(),
                    end_container(),
                end_container(),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_GL_LIST_VEHICLE), set_minimal_size(248, 0), set_matrix_data_tip(1, 0, STR_NULL), set_resize(1, 1), set_fill(1, 0), set_scrollbar(WID_GL_LIST_VEHICLE_SCROLLBAR),
                nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_GL_LIST_VEHICLE_SCROLLBAR),
            end_container(),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_minimal_size(1, 0), set_fill(1, 1), set_resize(1, 0), end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_GL_AVAILABLE_VEHICLES), set_minimal_size(106, 12),
                        set_tool_tip(STR_VEHICLE_LIST_AVAILABLE_ENGINES_TOOLTIP),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_minimal_size(0, 12), set_fill(1, 0), set_resize(1, 0), end_container(),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_GL_MANAGE_VEHICLES_DROPDOWN), set_minimal_size(118, 12),
                        set_string_tip(STR_VEHICLE_LIST_MANAGE_LIST, STR_VEHICLE_LIST_MANAGE_LIST_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_GL_STOP_ALL), set_aspect(WidgetDimensions::ASPECT_VEHICLE_FLAG, RESIZE_X),
                        set_sprite_tip(SPR_FLAG_VEH_STOPPED, STR_VEHICLE_LIST_MASS_STOP_LIST_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_GL_START_ALL), set_aspect(WidgetDimensions::ASPECT_VEHICLE_FLAG, RESIZE_X),
                        set_sprite_tip(SPR_FLAG_VEH_RUNNING, STR_VEHICLE_LIST_MASS_START_LIST_TOOLTIP),
                nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
            end_container(),
        end_container(),
    end_container(),
];

/// `_vehicle_group_desc`.
pub(crate) static VEHICLE_GROUP_DESC: [RustWindowDesc; 4] = [
    group_desc("list_groups_train", 525, WindowClass::WC_TRAINS_LIST),
    group_desc("list_groups_roadveh", 460, WindowClass::WC_ROADVEH_LIST),
    group_desc("list_groups_ship", 460, WindowClass::WC_SHIPS_LIST),
    group_desc("list_groups_aircraft", 460, WindowClass::WC_AIRCRAFT_LIST),
];

/// The description of the group window for one vehicle type.
const fn group_desc(ini_key: &'static str, width: i16, cls: WindowClass) -> RustWindowDesc {
    RustWindowDesc::new(
        WindowPosition::WDP_AUTO,
        ini_key,
        (width, 246),
        cls,
        WindowClass::WC_NONE,
        WindowDefaultFlags::EMPTY,
        NESTED_GROUP_WIDGETS,
    )
}

// The tree of groups

/// `GUIGroupListItem`.
#[derive(Clone, Copy, Debug)]
struct GUIGroupListItem {
    group: GroupID,
    /// Display indentation level.
    indent: u8,
    /// Bitmask of indentation continuation.
    level_mask: u16,
}

impl GUIGroupListItem {
    /// The constructor.
    const fn new(group: GroupID, indent: u8) -> Self {
        Self {
            group,
            indent,
            level_mask: 0,
        }
    }
}

/// `SortGUIGroupList`.
fn sort_gui_group_list(list: &mut [GUIGroupListItem]) {
    // Sort the groups by their name
    let mut last_group: [(Option<GroupID>, Vec<u8>); 2] = Default::default();

    std_sort(list, |a, b| {
        for (last, item) in last_group.iter_mut().zip([a, b]) {
            if last.0 != Some(item.group) {
                let name = get_string(STR_GROUP_NAME, [integer(item.group.base())]);
                *last = (Some(item.group), name);
            }
        }

        let r = str_natural_compare(&last_group[0].1, &last_group[1].1, false); // Sort by name (natural sorting).
        if r == 0 {
            return GroupRef::get(a.group).number() < GroupRef::get(b.group).number();
        }
        r < 0
    });
}

/// The list that `BuildGuiGroupList` fills.
trait GroupTree {
    /// `emplace_back(group, indent)`.
    fn push(&mut self, group: GroupRef, indent: u8);
    /// `size()`.
    fn count(&self) -> usize;
    /// `indent` of the item at a place.
    fn indent(&self, place: usize) -> u8;
    /// `level_mask = mask` of the item at a place.
    fn set_level_mask(&mut self, place: usize, mask: u16);
}

impl GroupTree for GUIList<GUIGroupListItem> {
    fn push(&mut self, group: GroupRef, indent: u8) {
        self.push(GUIGroupListItem::new(group.index(), indent));
    }

    fn count(&self) -> usize {
        self.len()
    }

    fn indent(&self, place: usize) -> u8 {
        self[place].indent
    }

    fn set_level_mask(&mut self, place: usize, mask: u16) {
        let item = GUIGroupListItem {
            level_mask: mask,
            ..self[place]
        };
        self.set_item(place, item);
    }
}

/// The empty `GUIGroupList` of a C++ window, by the functions that fill it.
struct NativeGroupTree {
    list: *mut c_void,
    count: usize,
    push: extern "C" fn(*mut c_void, *const Group, u8),
    indent: extern "C" fn(*const c_void, usize) -> u8,
    set_level_mask: extern "C" fn(*mut c_void, usize, u16),
}

impl GroupTree for NativeGroupTree {
    fn push(&mut self, group: GroupRef, indent: u8) {
        (self.push)(self.list, group.as_ptr(), indent);
        self.count += 1;
    }

    fn count(&self) -> usize {
        self.count
    }

    fn indent(&self, place: usize) -> u8 {
        (self.indent)(self.list, place)
    }

    fn set_level_mask(&mut self, place: usize, mask: u16) {
        (self.set_level_mask)(self.list, place, mask);
    }
}

/// `list.emplace_back(item)` and `GuiGroupListAddChildren`: add a group and its children to GUI group
/// list to build a hierarchical tree. `fold` is whether to handle group folding/hiding.
fn gui_group_list_add(list: &mut impl GroupTree, item: GUIGroupListItem, fold: bool) {
    let group = GroupRef::get(item.group);
    list.push(group, item.indent);

    let no_children = group.children().next().is_none();
    if fold && group.folded() {
        group.set_folded(!no_children);
        return;
    }

    if no_children {
        return;
    }

    let indent = item.indent.wrapping_add(1);
    let children = group.children();
    let mut sublist: Vec<_> = children
        .map(|child| GUIGroupListItem::new(child, indent))
        .collect();
    sort_gui_group_list(&mut sublist);

    for subitem in sublist {
        gui_group_list_add(list, subitem, fold);
    }
}

/// `BuildGuiGroupList`: build GUI group list, a sorted hierarchical list of groups for owner and
/// vehicle type. `fold` is whether to handle group folding/hiding.
fn build_gui_group_list(
    list: &mut impl GroupTree,
    fold: bool,
    owner: Owner,
    veh_type: VehicleType,
) {
    // Make a temporary list of parent groups
    let mut sublist: Vec<_> = GroupRef::iterate()
        .filter(|g| {
            g.parent() == GroupID::Invalid && g.owner() == owner && g.vehicle_type() == veh_type
        })
        .map(|g| GUIGroupListItem::new(g.index(), 0))
        .collect();
    sort_gui_group_list(&mut sublist);

    // Now add each parent group, and its children if necessary, to the list.
    for item in sublist {
        gui_group_list_add(list, item, fold);
    }

    // Hierarchy is complete, traverse in reverse to find where indentation levels continue.
    let mut level_mask = 0;
    for place in (1..list.count()).rev() {
        let (indent, next_indent) = (list.indent(place), list.indent(place - 1));
        assign_bit16(&mut level_mask, indent, indent <= next_indent);
        list.set_level_mask(place - 1, level_mask);
    }
}

/// `BuildGuiGroupList`, for the window of liveries: fill its empty list by the functions that add a
/// group with its indentation level, read that level at a place, and store the bitmask of where the
/// levels continue there.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_build_gui_group_list(
    list: *mut c_void,
    fold: bool,
    owner: u8,
    veh_type: VehicleType,
    push: extern "C" fn(*mut c_void, *const Group, u8),
    indent: extern "C" fn(*const c_void, usize) -> u8,
    set_level_mask: extern "C" fn(*mut c_void, usize, u16),
) {
    let mut list = NativeGroupTree {
        list,
        count: 0,
        push,
        indent,
        set_level_mask,
    };
    build_gui_group_list(&mut list, fold, Owner::from_base(owner), veh_type);
}

// The window

/// `VehicleGroupColumns`: columns in the group list
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct VehicleGroupColumns(u8);

impl VehicleGroupColumns {
    /// Fold / Unfold button.
    const VGC_FOLD: Self = Self(0);
    /// Group name.
    const VGC_NAME: Self = Self(1);
    /// Autoreplace protect icon.
    const VGC_PROTECT: Self = Self(2);
    /// Autoreplace active icon.
    const VGC_AUTOREPLACE: Self = Self(3);
    /// Profit icon.
    const VGC_PROFIT: Self = Self(4);
    /// Number of vehicles in the group.
    const VGC_NUMBER: Self = Self(5);

    const VGC_END: Self = Self(6);

    /// The place of the column in an array.
    const fn index(self) -> usize {
        self.0 as usize
    }
}

/// The number of columns.
const COLUMNS: usize = VehicleGroupColumns::VGC_END.index();

/// A value for each column of the group list.
#[derive(Clone, Copy, Debug, Default)]
struct Columns<T>([T; COLUMNS]);

impl<T> Index<VehicleGroupColumns> for Columns<T> {
    type Output = T;
    fn index(&self, index: VehicleGroupColumns) -> &T {
        &self.0[index.index()]
    }
}

impl<T> IndexMut<VehicleGroupColumns> for Columns<T> {
    fn index_mut(&mut self, index: VehicleGroupColumns) -> &mut T {
        &mut self.0[index.index()]
    }
}

/// What a row of the group list shows.
#[derive(Clone, Copy, Debug)]
struct GroupRow {
    /// Group to list, and its place in the tree.
    item: GUIGroupListItem,
    /// Whether autoreplace protection is set.
    protection: bool,
    /// Whether the group is folded.
    folded: bool,
    /// Whether the group has children and should have a fold / unfold button.
    has_children: bool,
}

impl GroupRow {
    /// The row of what stands in no tree.
    const fn single(g_id: GroupID) -> Self {
        Self {
            item: GUIGroupListItem::new(g_id, 0),
            protection: false,
            folded: false,
            has_children: false,
        }
    }
}

/// `VehicleGroupWindow`.
struct VehicleGroupWindow {
    base: BaseVehicleListWindow,
    /// Selected group (for drag/drop)
    group_sel: Cell<GroupID>,
    /// Group being renamed, `GroupID::Invalid` if none
    group_rename: Cell<GroupID>,
    /// Group over which a vehicle is dragged, `GroupID::Invalid` if none
    group_over: Cell<GroupID>,
    /// Group awaiting delete confirmation
    group_confirm: Cell<GroupID>,
    /// List of groups
    groups: WindowCell<GUIList<GUIGroupListItem>>,
    /// Step height for the group list
    tiny_step_height: Cell<u32>,
    /// Size of the columns in the group list.
    column_size: Cell<Columns<Dimension>>,
    column_rects: Cell<Columns<Rect>>,
}

impl Drop for VehicleGroupWindow {
    /// The destructor.
    fn drop(&mut self) {
        self.base.save_sorting();
    }
}

/// The answer to the question whether to delete a group.
static DELETE_GROUP_CALLBACK: QueryCallback = QueryCallback(|w, confirmed| {
    w.with_state(|this: &VehicleGroupWindow| this.delete_group_callback(confirmed));
});

/// What the menu of actions can include at most.
const ALL_ACTIONS: ShownActions = ShownActions {
    autoreplace: true,
    group: true,
    create: true,
};

impl VehicleGroupWindow {
    /// The constructor.
    fn open(
        desc: &'static RustWindowDesc,
        window_number: WindowNumber,
        vli: VehicleListIdentifier,
    ) -> WindowRef {
        new_window(
            desc,
            |_| Self {
                base: BaseVehicleListWindow::new(vli),
                group_sel: Cell::new(GroupID::Invalid),
                group_rename: Cell::new(GroupID::Invalid),
                group_over: Cell::new(GroupID::Invalid),
                group_confirm: Cell::new(GroupID::Invalid),
                groups: WindowCell::new(GUIList::new()),
                tiny_step_height: Cell::new(0),
                column_size: Cell::default(),
                column_rects: Cell::default(),
            },
            |this, w| {
                w.create_nested_tree();

                this.select(GroupID::ALL_GROUP);

                this.groups.with_mut(|groups| {
                    groups.force_rebuild();
                    groups.need_resort();
                });
                this.build_group_list(vli.company);
                w.scrollbar(WID_GL_LIST_GROUP_SCROLLBAR)
                    .set_count(this.group_count());

                let vtype = vli.vtype;
                w.core_widget(WID_GL_CAPTION)
                    .set_string(for_type(STR_VEHICLE_LIST_TRAIN_CAPTION, vtype));
                w.core_widget(WID_GL_LIST_VEHICLE)
                    .set_tool_tip(for_type(STR_VEHICLE_LIST_TRAIN_LIST_TOOLTIP, vtype));

                for (widget, trains) in [
                    (WID_GL_CREATE_GROUP, SPR_GROUP_CREATE_TRAIN),
                    (WID_GL_RENAME_GROUP, SPR_GROUP_RENAME_TRAIN),
                    (WID_GL_DELETE_GROUP, SPR_GROUP_DELETE_TRAIN),
                    (WID_GL_LIVERY_GROUP, SPR_GROUP_LIVERY_TRAIN),
                    (WID_GL_REPLACE_PROTECTION, SPR_GROUP_REPLACE_OFF_TRAIN),
                ] {
                    w.core_widget(widget).set_sprite(icon_for(trains, vtype));
                }

                w.finish_init_nested(window_number);
                w.set_owner(vli.company);

                this.build_sort_vehicle_list(w);
            },
        )
    }

    /// `BuildVehicleList` and `SortVehicleList`.
    fn build_sort_vehicle_list(&self, w: WindowRef) {
        self.base
            .build_vehicle_list(w, WID_GL_LIST_VEHICLE_SCROLLBAR);
        self.base.sort_vehicle_list();
    }

    /// `vli.ToGroupID()`: the group whose vehicles are listed.
    fn selected(&self) -> GroupID {
        self.base.vli().to_group_id()
    }

    /// `vli.SetIndex(group)`.
    fn select(&self, group: GroupID) {
        self.base.set_index(group.base().into());
    }

    /// `groups.size()`.
    fn group_count(&self) -> usize {
        self.groups.with(|groups| groups.len())
    }

    /// `BuildGroupList`: (re)build the group list. `owner` is the owner of the window.
    fn build_group_list(&self, owner: Owner) {
        let vtype = self.base.vli().vtype;
        self.groups.with_mut(|groups| {
            if !groups.need_rebuild() {
                return;
            }

            groups.clear();

            build_gui_group_list(groups, true, owner, vtype);

            groups.rebuild_done();
        });
    }

    /// `GetGroupNumVehicle` of a group of this window.
    fn num_vehicle(&self, g_id: GroupID) -> u32 {
        let vli = self.base.vli();
        get_group_num_vehicle(groups(), vli.company, g_id, vli.vtype)
    }

    /// `ComputeGroupInfoSize`: compute `tiny_step_height` and `column_size`. Returns the total width
    /// required for the group list.
    fn compute_group_info_size(&self) -> u32 {
        let vtype = self.base.vli().vtype;
        let dimensions = widget_dimensions();
        let mut size = Columns::default();

        size[VehicleGroupColumns::VGC_FOLD] = maxdim(
            get_scaled_sprite_size(SPR_CIRCLE_FOLDED),
            get_scaled_sprite_size(SPR_CIRCLE_UNFOLDED),
        );

        let name = maxdim(
            get_string_id_bounding_box(
                for_type(STR_GROUP_DEFAULT_TRAINS, vtype),
                FontSize::FS_NORMAL,
            ),
            get_string_id_bounding_box(for_type(STR_GROUP_ALL_TRAINS, vtype), FontSize::FS_NORMAL),
        );
        size[VehicleGroupColumns::VGC_NAME] = Dimension {
            width: name.width.max(170) + dimensions.hsep_indent.cast_unsigned(),
            height: name.height,
        };

        size[VehicleGroupColumns::VGC_PROTECT] = get_scaled_sprite_size(SPR_GROUP_REPLACE_PROTECT);

        size[VehicleGroupColumns::VGC_AUTOREPLACE] =
            get_scaled_sprite_size(SPR_GROUP_REPLACE_ACTIVE);

        size[VehicleGroupColumns::VGC_PROFIT] = [
            SPR_PROFIT_NA,
            SPR_PROFIT_NEGATIVE,
            SPR_PROFIT_SOME,
            SPR_PROFIT_LOT,
        ]
        .into_iter()
        .map(get_scaled_sprite_size)
        .fold(Dimension::default(), maxdim);

        let num_vehicle = self.num_vehicle(GroupID::ALL_GROUP);
        let max_value = get_param_max_value(num_vehicle.into(), 3, FontSize::FS_SMALL);
        let params = [integer(max_value), integer(max_value)];
        size[VehicleGroupColumns::VGC_NUMBER] = get_string_bounding_box(
            &get_string(STR_GROUP_COUNT_WITH_SUBGROUP, params),
            FontSize::FS_NORMAL,
        );

        let height = size.0.iter().map(|d| d.height).max().unwrap_or(0);
        self.tiny_step_height
            .set(height + dimensions.framerect.vertical());
        self.column_size.set(size);

        let hsep_normal = dimensions.hsep_normal.cast_unsigned();
        u32::from(dimensions.framerect.left)
            + size[VehicleGroupColumns::VGC_FOLD].width
            + hsep_normal
            + size[VehicleGroupColumns::VGC_NAME].width
            + dimensions.hsep_wide.cast_unsigned()
            + size[VehicleGroupColumns::VGC_PROTECT].width
            + hsep_normal
            + size[VehicleGroupColumns::VGC_AUTOREPLACE].width
            + hsep_normal
            + size[VehicleGroupColumns::VGC_PROFIT].width
            + hsep_normal
            + size[VehicleGroupColumns::VGC_NUMBER].width
            + u32::from(dimensions.framerect.right)
    }

    /// `UpdateColumnRects`: update precalculated column rects for drawing group information.
    fn update_column_rects(&self, w: WindowRef) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let size = self.column_size.get();
        let mut rects = Columns::default();
        let mut r = w.core_widget(WID_GL_LIST_GROUP).get_current_rect();
        r = r.shrink(widget_dimensions().framerect);

        let mut place = |column: VehicleGroupColumns, end: bool| {
            let width = size[column].width.cast_signed();
            rects[column] = r.with_width(width, end);
            r = r.indent(width + widget_dimensions().hsep_normal, end);
        };
        // Place columns before VGC_NAME from start to end.
        place(VehicleGroupColumns::VGC_FOLD, rtl);
        // Place columns after VGC_NAME from end to start.
        for column in [
            VehicleGroupColumns::VGC_NUMBER,
            VehicleGroupColumns::VGC_PROFIT,
            VehicleGroupColumns::VGC_AUTOREPLACE,
            VehicleGroupColumns::VGC_PROTECT,
        ] {
            place(column, !rtl);
        }
        // Name column fills remaining space.
        rects[VehicleGroupColumns::VGC_NAME] = r;
        self.column_rects.set(rects);
    }

    /// `GetGroupNameString`: get the string to draw for the given group.
    fn get_group_name_string(&self, g_id: GroupID) -> Vec<u8> {
        let vtype = self.base.vli().vtype;
        if is_all_group_id(g_id) {
            return get_string(for_type(STR_GROUP_ALL_TRAINS, vtype), []);
        }
        if is_default_group_id(g_id) {
            return get_string(for_type(STR_GROUP_DEFAULT_TRAINS, vtype), []);
        }
        get_string(STR_GROUP_NAME, [integer(g_id.base())])
    }

    /// `GetGroupProfitSpriteID`: get the profit sprite ID to draw for the given group.
    fn get_group_profit_sprite_id(&self, g_id: GroupID) -> SpriteID {
        let VehicleListIdentifier { company, vtype, .. } = self.base.vli();
        let num_vehicle_min_age = get_group_num_vehicle_min_age(groups(), company, g_id, vtype);
        if num_vehicle_min_age == 0 {
            return SPR_PROFIT_NA;
        }

        let profit = get_group_profit_last_year_min_age(groups(), company, g_id, vtype);
        if profit < 0 {
            SPR_PROFIT_NEGATIVE
        } else if profit < VEHICLE_PROFIT_THRESHOLD.saturating_mul(num_vehicle_min_age.into()) {
            SPR_PROFIT_SOME
        } else {
            SPR_PROFIT_LOT
        }
    }

    /// `DrawGroupInfo`: draw a row in the group list. `r` is the rect to draw the row in.
    fn draw_group_info(&self, r: Rect, row: GroupRow) {
        let GUIGroupListItem {
            group: g_id,
            indent,
            ..
        } = row.item;
        let dimensions = widget_dimensions();

        // Highlight the group if a vehicle is dragged over it
        if g_id == self.group_over.get() {
            let lightest = get_colour_gradient(Colours::COLOUR_GREY, ColourShade::SHADE_LIGHTEST);
            gfx_fill_rect(r.shrink(dimensions.bevel), Fill::Opaque(lightest));
        }

        if g_id == GroupID::NEW_GROUP {
            return;
        }

        // draw the selected group in white, else we draw it in black
        let colour = if g_id == self.selected() {
            TextColour::TC_WHITE
        } else {
            TextColour::TC_BLACK
        };
        let VehicleListIdentifier { company, vtype, .. } = self.base.vli();
        let stats = group_statistics_get(groups(), company, g_id, vtype);
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let rects = self.column_rects.get();
        let size = self.column_size.get();
        let level_width = if rtl {
            -dimensions.hsep_indent
        } else {
            dimensions.hsep_indent
        };

        let r = r.shrink_across(dimensions.framerect, RectPadding::ZERO);
        let column = |column| {
            let Rect { left, right, .. } = rects[column];
            r.with_x(left, right)
        };
        if indent > 0 {
            let fold_width = size[VehicleGroupColumns::VGC_FOLD].width.cast_signed();
            draw_tree_lines(r, row.item, fold_width, level_width);
        }

        // draw fold / unfold button
        if row.has_children {
            let button = if row.folded {
                SPR_CIRCLE_FOLDED
            } else {
                SPR_CIRCLE_UNFOLDED
            };
            let place = column(VehicleGroupColumns::VGC_FOLD);
            draw_icon(
                button,
                PAL_NONE,
                place.translate(i32::from(indent) * level_width, 0),
            );
        }

        // draw group name
        let name = column(VehicleGroupColumns::VGC_NAME)
            .indent(i32::from(indent) * dimensions.hsep_indent, rtl)
            .centre_to_height(size[VehicleGroupColumns::VGC_NAME].height.cast_signed());
        let style = TextStyle {
            colour,
            ..TextStyle::DEFAULT
        };
        draw_string_in(name, &self.get_group_name_string(g_id), style);

        // draw autoreplace protection
        if row.protection {
            let place = column(VehicleGroupColumns::VGC_PROTECT);
            draw_icon(SPR_GROUP_REPLACE_PROTECT, PAL_NONE, place);
        }

        // draw autoreplace status
        if stats.autoreplace_defined() {
            let pal = if stats.autoreplace_finished() {
                PALETTE_CRASH
            } else {
                PAL_NONE
            };
            let place = column(VehicleGroupColumns::VGC_AUTOREPLACE);
            draw_icon(SPR_GROUP_REPLACE_ACTIVE, pal, place);
        }

        // draw the profit icon
        let place = column(VehicleGroupColumns::VGC_PROFIT);
        draw_icon(self.get_group_profit_sprite_id(g_id), PAL_NONE, place);

        // draw the number of vehicles of the group
        let num_vehicle_with_subgroups = self.num_vehicle(g_id);
        let num_vehicle = u32::from(stats.num_vehicle());
        let number = column(VehicleGroupColumns::VGC_NUMBER)
            .centre_to_height(size[VehicleGroupColumns::VGC_NUMBER].height.cast_signed());
        let style = TextStyle {
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            ..style
        };
        if is_all_group_id(g_id)
            || is_default_group_id(g_id)
            || num_vehicle_with_subgroups == num_vehicle
        {
            let text = get_string(STR_JUST_COMMA, [integer(num_vehicle)]);
            let fontsize = FontSize::FS_SMALL;
            draw_string_in(number, &text, TextStyle { fontsize, ..style });
        } else {
            let in_subgroups = i64::from(num_vehicle_with_subgroups) - i64::from(num_vehicle);
            let params = [integer(num_vehicle), signed(in_subgroups)];
            let text = get_string(STR_GROUP_COUNT_WITH_SUBGROUP, params);
            draw_string_in(number, &text, style);
        }
    }

    /// `DirtyHighlightedGroupWidget`: mark the widget containing the currently highlighted group as
    /// dirty.
    fn dirty_highlighted_group_widget(&self, w: WindowRef) {
        let group_over = self.group_over.get();
        if group_over == GroupID::Invalid {
            return;
        }

        if is_all_group_id(group_over) {
            w.set_widget_dirty(WID_GL_ALL_VEHICLES);
        } else if is_default_group_id(group_over) {
            w.set_widget_dirty(WID_GL_DEFAULT_VEHICLES);
        } else {
            w.set_widget_dirty(WID_GL_LIST_GROUP);
        }
    }

    /// `WID_GL_INFO`: the profits and the occupancy of the listed vehicles.
    fn draw_info(&self, w: WindowRef, r: Rect) {
        let mut this_year = 0_i64;
        let mut last_year = 0_i64;
        let mut occupancy = 0_u64;

        let vehicle_count = self.base.with_vehicles(|vehicles| {
            for &v in vehicles {
                let v = VehicleRef::get(v);
                native_assert!(v.owner() == w.owner());

                this_year = this_year.saturating_add(v.get_display_profit_this_year());
                last_year = last_year.saturating_add(v.get_display_profit_last_year());
                occupancy = occupancy.wrapping_add_signed(v.trip_occupancy().into());
            }
            vehicles.len() as u64
        });

        let mut tr = r.shrink(widget_dimensions().framerect);
        let black = TextStyle {
            colour: TextColour::TC_BLACK,
            ..TextStyle::DEFAULT
        };
        let right = TextStyle {
            align: StringAlignment::SA_RIGHT,
            ..black
        };
        let wallclock = using_wallclock_units(false);
        let money = |amount: i64| get_string(STR_JUST_CURRENCY_LONG, [signed(amount)]);

        let label = if wallclock {
            STR_GROUP_PROFIT_THIS_PERIOD
        } else {
            STR_GROUP_PROFIT_THIS_YEAR
        };
        draw_string_in(tr, &get_string(label, []), black);
        draw_string_in(tr, &money(this_year), right);

        tr.top += get_height(FontSize::FS_NORMAL);
        let label = if wallclock {
            STR_GROUP_PROFIT_LAST_PERIOD
        } else {
            STR_GROUP_PROFIT_LAST_YEAR
        };
        draw_string_in(tr, &get_string(label, []), black);
        draw_string_in(tr, &money(last_year), right);

        tr.top += get_height(FontSize::FS_NORMAL);
        draw_string_in(tr, &get_string(STR_GROUP_OCCUPANCY, []), black);
        if let Some(average) = occupancy.checked_div(vehicle_count) {
            let text = get_string(STR_GROUP_OCCUPANCY_VALUE, [integer(average)]);
            draw_string_in(tr, &text, right);
        }
    }

    /// `WID_GL_LIST_GROUP`: the visible rows of the tree of groups.
    fn draw_groups(&self, w: WindowRef, r: Rect) {
        let step = self.tiny_step_height.get().cast_signed();
        let mut row = r.with_height(step, false);
        let scrollbar = w.scrollbar(WID_GL_LIST_GROUP_SCROLLBAR);

        self.groups.with(|groups| {
            for place in scrollbar.visible_range(groups.len()) {
                let item = groups[place];
                let g = GroupRef::get(item.group);
                native_assert!(g.owner() == w.owner());

                let folded = g.folded();
                self.draw_group_info(
                    row,
                    GroupRow {
                        item,
                        protection: g.flags().test(GroupFlag::ReplaceProtection),
                        folded,
                        has_children: folded || has_listed_children(groups, place),
                    },
                );
                row = row.translate(0, step);
            }
        });
        let shown = scrollbar.pos().wrapping_add(scrollbar.cap());
        if shown.cast_unsigned() as usize > self.group_count() {
            self.draw_group_info(row, GroupRow::single(GroupID::NEW_GROUP));
        }
    }

    /// `WID_GL_LIST_VEHICLE`: the visible lines of the list of vehicles.
    fn draw_vehicles(&self, w: WindowRef, r: Rect) {
        let step_height = w.resize().step_height.cast_signed();
        let selected = self.selected();
        if selected != GroupID::ALL_GROUP && self.base.grouping() == GroupBy::GB_NONE {
            // Mark vehicles which are in sub-groups (only if we are not using shared order
            // coalescing)
            let mut mr = r.with_height(step_height, false);
            let dark = get_colour_gradient(Colours::COLOUR_GREY, ColourShade::SHADE_DARK);
            let count = self.base.with_groups(|groups| groups.len());
            let scrollbar = w.scrollbar(WID_GL_LIST_VEHICLE_SCROLLBAR);
            for place in scrollbar.visible_range(count) {
                if self.base.single_vehicle(place).group_id() != selected {
                    gfx_fill_rect(mr.shrink(widget_dimensions().bevel), Fill::Checker(dark));
                }
                mr = mr.translate(0, step_height);
            }
        }

        let vehicle_sel = self.base.vehicle_sel();
        self.base.draw_vehicle_list_items(
            w,
            WID_GL_LIST_VEHICLE_SCROLLBAR,
            vehicle_sel,
            step_height,
            r,
        );
    }

    /// `DeleteGroupCallback`.
    fn delete_group_callback(&self, confirmed: bool) {
        if confirmed {
            self.select(GroupID::ALL_GROUP);
            CmdDeleteGroup {
                group_id: self.group_confirm.get(),
            }
            .post(STR_ERROR_GROUP_CAN_T_DELETE, CommandCallback::NONE);
        }
    }

    /// The place in the list of groups at the height `y` of the widget with the tree.
    fn group_at(&self, w: WindowRef, y: i32) -> Option<usize> {
        let scrollbar = w.scrollbar(WID_GL_LIST_GROUP_SCROLLBAR);
        scrollbar.scrolled_item(self.group_count(), y, w, WID_GL_LIST_GROUP, 0, -1)
    }

    /// The place in the list of vehicles at the height `y` of the widget with it.
    fn vehicles_at(&self, w: WindowRef, y: i32) -> Option<usize> {
        let count = self.base.with_groups(|groups| groups.len());
        let scrollbar = w.scrollbar(WID_GL_LIST_VEHICLE_SCROLLBAR);
        scrollbar.scrolled_item(count, y, w, WID_GL_LIST_VEHICLE, 0, -1)
    }

    /// `WID_GL_ALL_VEHICLES` and `WID_GL_DEFAULT_VEHICLES`: a click on what stands above the tree.
    fn click_fixed_group(&self, w: WindowRef, group: GroupID) {
        if self.selected() != group {
            self.select(group);
            self.base.with_groups(GUIList::force_rebuild);
            w.set_dirty();
        }
    }

    /// `WID_GL_LIST_GROUP`: a click on the tree of groups.
    fn click_group(&self, w: WindowRef, pt: Point, click_count: i32) {
        let Some(place) = self.group_at(w, pt.y) else {
            return;
        };
        let (item, listed_children) = self
            .groups
            .with(|groups| (groups[place], has_listed_children(groups, place)));
        // The original reads a group that a command has deleted since the list was painted.
        let Some(group) = GroupRef::get_if_valid(item.group) else {
            return;
        };

        if group.folded() || listed_children {
            // The group has children, check if the user clicked the fold / unfold button.
            let rtl = current_text_dir() == TextDirection::TD_RTL;
            let dimensions = widget_dimensions();
            let fold_width = self.column_size.get()[VehicleGroupColumns::VGC_FOLD].width;
            let r = w
                .core_widget(WID_GL_LIST_GROUP)
                .get_current_rect()
                .shrink_across(dimensions.framerect, RectPadding::ZERO)
                .indent(i32::from(item.indent) * dimensions.hsep_indent, rtl)
                .with_width(fold_width.cast_signed(), rtl);
            if click_count > 1 || r.contains(pt) {
                let mut g = self.selected();
                if !is_all_group_id(g) && !is_default_group_id(g) {
                    loop {
                        g = GroupRef::get(g).parent();
                        if g == item.group {
                            self.select(g);
                            break;
                        }
                        if g == GroupID::Invalid {
                            break;
                        }
                    }
                }

                group.set_folded(!group.folded());
                self.groups.with_mut(GUIList::force_rebuild);

                w.set_dirty();
                return;
            }
        }

        self.select(item.group);
        self.group_sel.set(item.group);

        set_object_to_place_wnd(SPR_CURSOR_MOUSE, PAL_NONE, HighLightStyle::HT_DRAG, w);

        self.base.with_groups(GUIList::force_rebuild);
        w.set_dirty();
    }

    /// `WID_GL_LIST_VEHICLE`: a click on the list of vehicles.
    fn click_vehicle(&self, w: WindowRef, pt: Point) {
        let Some(place) = self.vehicles_at(w, pt.y) else {
            return; // click out of list bound
        };

        // The original reads a vehicle that a command has deleted since the list was painted.
        let grouping = self.base.grouping();
        let v = match grouping {
            GroupBy::GB_NONE => {
                let v2 = self.base.live_single_vehicle(place);
                v2.filter(|&v2| !vehicle_clicked(v2))
            }

            // No VehicleClicked(v) support for now, because don't want
            // to enable any contextual actions except perhaps clicking/ctrl-clicking to clone orders.
            GroupBy::GB_SHARED_ORDERS => self.base.first_live_vehicle(place),

            _ => not_reached(),
        };
        let Some(v) = v else {
            return;
        };

        if ctrl_pressed() && grouping == GroupBy::GB_SHARED_ORDERS {
            show_orders_window(v);
            return;
        }

        self.base.set_vehicle_sel(v.index());

        if ctrl_pressed() && grouping == GroupBy::GB_NONE {
            // It only makes sense to select a group if not using shared orders
            // since two vehicles sharing orders can be from different groups.
            self.select_group(w, v.group_id());
        }

        set_object_to_place_wnd(SPR_CURSOR_MOUSE, PAL_NONE, HighLightStyle::HT_DRAG, w);
        set_mouse_cursor_vehicle(v, EngineImageType::EIT_IN_LIST);
        cursor().vehchain.set(true);

        w.set_dirty();
    }

    /// `OnDragDrop_Group`.
    fn on_drag_drop_group(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        let group_sel = self.group_sel.get();
        // Another client of the company can delete the group during the drag, which the original
        // then reads.
        let Some(g) = GroupRef::get_if_valid(group_sel) else {
            self.group_sel.set(GroupID::Invalid);
            return;
        };

        let new_g = match widget {
            // All vehicles, ungrouped vehicles
            WID_GL_ALL_VEHICLES | WID_GL_DEFAULT_VEHICLES => Some(GroupID::Invalid),

            // Matrix group
            WID_GL_LIST_GROUP => self.dropped_on(w, pt, GroupID::Invalid),

            _ => return,
        };

        if let Some(new_g) = new_g
            && group_sel != new_g
            && g.parent() != new_g
        {
            CmdAlterGroup {
                mode: AlterGroupMode::SetParent,
                group_id: group_sel,
                parent_id: new_g,
                text: &[],
            }
            .post(STR_ERROR_GROUP_CAN_T_SET_PARENT, CommandCallback::NONE);
        }

        self.group_sel.set(GroupID::Invalid);
        self.group_over.set(GroupID::Invalid);
        w.set_dirty();
    }

    /// The group of the tree at a position, or `none` for the empty space. None if the group has been
    /// deleted since the list was painted.
    fn dropped_on(&self, w: WindowRef, pt: Point, none: GroupID) -> Option<GroupID> {
        let Some(place) = self.group_at(w, pt.y) else {
            return Some(none);
        };
        let group = self.groups.with(|groups| groups[place].group);
        GroupRef::is_valid_id(group).then_some(group)
    }

    /// `CmdAddVehicleGroup` of the vehicle that was dropped, with those that share its orders if the
    /// player wants them.
    fn add_vehicle_to(&self, group_id: GroupID, veh_id: VehicleID, callback: CommandCallback) {
        CmdAddVehicleGroup {
            group_id,
            veh_id,
            add_shared: ctrl_pressed() || self.base.grouping() == GroupBy::GB_SHARED_ORDERS,
            vli: VehicleListIdentifier::default(),
        }
        .post(STR_ERROR_GROUP_CAN_T_ADD_VEHICLE, callback);
    }

    /// `OnDragDrop_Vehicle`.
    fn on_drag_drop_vehicle(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        let vindex = self.base.vehicle_sel();
        let forget = || {
            self.base.set_vehicle_sel(VehicleID::Invalid);
            self.group_over.set(GroupID::Invalid);
            w.set_dirty();
        };
        match widget {
            // Ungrouped vehicles
            WID_GL_DEFAULT_VEHICLES => {
                self.add_vehicle_to(GroupID::DEFAULT_GROUP, vindex, CommandCallback::NONE);

                forget();
            }

            // Matrix group
            WID_GL_LIST_GROUP => {
                forget();

                let Some(new_g) = self.dropped_on(w, pt, GroupID::NEW_GROUP) else {
                    return;
                };
                let callback = if new_g == GroupID::NEW_GROUP {
                    CommandCallback::CcAddVehicleNewGroup
                } else {
                    CommandCallback::NONE
                };
                self.add_vehicle_to(new_g, vindex, callback);
            }

            // Matrix vehicle
            WID_GL_LIST_VEHICLE => {
                forget();

                let Some(place) = self.vehicles_at(w, pt.y) else {
                    return; // click out of list bound
                };
                match self.base.grouping() {
                    GroupBy::GB_NONE => {
                        let Some(v) = self.base.live_single_vehicle(place) else {
                            return;
                        };
                        if !vehicle_clicked(v) && vindex == v.index() {
                            show_vehicle_view_window(v);
                        }
                    }

                    GroupBy::GB_SHARED_ORDERS => {
                        let Some((v, vehicles)) = self.base.live_vehicles_of_group(place) else {
                            return;
                        };
                        if !vehicles_clicked(&vehicles) && vindex == v.index() {
                            if vehicles.len() == 1 {
                                show_vehicle_view_window(v);
                            } else {
                                show_vehicle_list_window_of_shared_orders(v);
                            }
                        }
                    }

                    _ => not_reached(),
                }
            }

            _ => {}
        }
    }

    /// `ShowRenameGroupWindow`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's MAX_LENGTH_GROUP_NAME_CHARS is a uint"
    )]
    fn show_rename_group_window(&self, w: WindowRef, group: GroupID, empty: bool) {
        native_assert!(GroupRef::is_valid_id(group));
        self.group_rename.set(group);

        // Show empty query for new groups
        let str = if empty {
            Vec::new()
        } else {
            get_string(STR_GROUP_NAME, [integer(group.base())])
        };

        show_query_string(
            &str,
            STR_GROUP_RENAME_CAPTION,
            MAX_LENGTH_GROUP_NAME_CHARS as u32,
            w,
            CharSetFilter::CS_ALPHANUMERAL,
            QueryStringFlags::EMPTY
                .set(QueryStringFlag::EnableDefault)
                .set(QueryStringFlag::LengthIsInChars),
        );
    }

    /// `UnselectVehicle`: tests whether a given vehicle is selected in the window, and unselects it if
    /// necessary. Called when the vehicle is deleted.
    fn unselect_vehicle(&self, vehicle: VehicleID) {
        if self.base.vehicle_sel() == vehicle {
            reset_object_to_place();
        }
    }

    /// `SelectGroup`: selects the specified group in the list
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "the original gives ScrollTowards a std::distance, as an int"
    )]
    fn select_group(&self, w: WindowRef, g_id: GroupID) {
        if g_id == GroupID::Invalid || g_id == self.selected() {
            return;
        }

        self.select(g_id);
        if g_id != GroupID::ALL_GROUP && g_id != GroupID::DEFAULT_GROUP {
            let g = GroupRef::get(g_id);
            let find = || {
                self.groups
                    .with(|groups| groups.iter().position(|item| item.group == g_id))
            };

            let scrollbar = w.scrollbar(WID_GL_LIST_GROUP_SCROLLBAR);
            let mut found = find();
            if found.is_none() {
                // The group's branch is maybe collapsed, so try to expand it.
                let mut parent = GroupRef::get_if_valid(g.parent());
                while let Some(pg) = parent {
                    pg.set_folded(false);
                    parent = GroupRef::get_if_valid(pg.parent());
                }
                self.groups.with_mut(GUIList::force_rebuild);
                self.build_group_list(w.owner());
                scrollbar.set_count(self.group_count());
                found = find();
            }
            if let Some(found) = found {
                scrollbar.scroll_towards(found as i32);
            }
        }
        self.base.with_groups(GUIList::force_rebuild);
        w.set_dirty();
    }

    /// `WID_GL_MANAGE_VEHICLES_DROPDOWN`: an action has been chosen.
    fn select_action(&self, index: i32) {
        native_assert!(!self.base.is_empty());

        let vtype = self.base.vli().vtype;
        let group = self.selected();
        let item = ActionDropdownItem::from_index(index);
        match item {
            // Replace window
            ActionDropdownItem::ADI_REPLACE => show_replace_group_vehicle_window(group, vtype),

            // Send for servicing, send to Depots
            ActionDropdownItem::ADI_SERVICE | ActionDropdownItem::ADI_DEPOT => {
                self.base.send_to_depots(item);
            }

            // Create group
            ActionDropdownItem::ADI_CREATE_GROUP => self.base.create_group(),

            // Add shared Vehicles
            ActionDropdownItem::ADI_ADD_SHARED => {
                native_assert!(GroupRef::is_valid_id(group));

                CmdAddSharedVehicleGroup {
                    id_g: group,
                    r#type: vtype,
                }
                .post(
                    STR_ERROR_GROUP_CAN_T_ADD_SHARED_VEHICLE,
                    CommandCallback::NONE,
                );
            }

            // Remove all Vehicles from the selected group
            ActionDropdownItem::ADI_REMOVE_ALL => {
                native_assert!(GroupRef::is_valid_id(group));

                CmdRemoveAllVehiclesGroup { group_id: group }.post(
                    STR_ERROR_GROUP_CAN_T_REMOVE_ALL_VEHICLES,
                    CommandCallback::NONE,
                );
            }

            _ => not_reached(),
        }
    }
}

/// Whether groups within the group at a place of the list stand behind it.
fn has_listed_children(groups: &GUIList<GUIGroupListItem>, place: usize) -> bool {
    let next = groups.get(place + 1);
    next.is_some_and(|next| next.indent > groups[place].indent)
}

/// One of the four sprites for the vehicle types, of which `trains` is the first.
fn icon_for(trains: SpriteID, vtype: VehicleType) -> SpriteID {
    trains + SpriteID::from(vtype.to_underlying())
}

/// Draw a sprite in the middle of a rectangle.
fn draw_icon(sprite: SpriteID, pal: PaletteID, r: Rect) {
    draw_sprite_ignore_padding(sprite, pal, r, StringAlignment::SA_CENTER);
}

/// The lines of the tree before a group, which is not at its root. `fold_width` is the width of the
/// column of the buttons, and `level_width` how far a level is indented, to the left if negative.
fn draw_tree_lines(r: Rect, item: GUIGroupListItem, fold_width: i32, level_width: i32) {
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let offset = if rtl { -fold_width } else { fold_width } / 2;
    let linecolour = get_colour_gradient(Colours::COLOUR_ORANGE, ColourShade::SHADE_NORMAL);
    let width = i32::from(widget_dimensions().fullbevel.top);
    let line = |x, y, x2, y2| gfx_draw_line(x, y, x2, y2, linecolour, width, 0);

    // Draw tree continuation lines.
    let mut tx = if rtl { r.right } else { r.left } + offset;
    for lvl in 1..=item.indent {
        if has_bit(item.level_mask, lvl) {
            line(tx, r.top, tx, r.bottom);
        }
        if lvl < item.indent {
            tx += level_width;
        }
    }
    // Draw our node in the tree.
    let ycentre = centre_bounds(r.top, r.bottom, width);
    if !has_bit(item.level_mask, item.indent) {
        line(tx, r.top, tx, ycentre);
    }
    let end = tx + offset - if rtl { -1 } else { 1 };
    line(tx, ycentre, end, ycentre);
}

impl WindowHandler for VehicleGroupWindow {
    fn on_init(&self, _w: WindowRef) {
        self.base.on_init();
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_GL_LIST_GROUP => {
                size.size.width = self.compute_group_info_size();
                size.resize.height = self.tiny_step_height.get();
                size.fill.height = size.resize.height;
            }

            WID_GL_ALL_VEHICLES | WID_GL_DEFAULT_VEHICLES => {
                size.size.width = self.compute_group_info_size();
                size.size.height = self.tiny_step_height.get();
            }

            WID_GL_INFO => {
                let width = |text: &[u8]| get_string_bounding_box(text, FontSize::FS_NORMAL).width;
                let labels = [
                    STR_GROUP_PROFIT_THIS_PERIOD,
                    STR_GROUP_PROFIT_THIS_YEAR,
                    STR_GROUP_PROFIT_LAST_PERIOD,
                    STR_GROUP_PROFIT_LAST_YEAR,
                    STR_GROUP_OCCUPANCY,
                ];
                let left_side = get_string_list_width(&labels, FontSize::FS_NORMAL);

                // Guestimate that 12 digits is reasonable
                let digits = |count| integer(get_param_max_digits(count, FontSize::FS_NORMAL));
                let right_side = width(&get_string(STR_GROUP_OCCUPANCY_VALUE, [digits(3)]))
                    .max(width(&get_string(STR_JUST_CURRENCY_LONG, [digits(12)])));

                size.size.width = left_side
                    + widget_dimensions().hsep_wide.cast_unsigned()
                    + right_side
                    + size.padding.width;
            }

            WID_GL_SORT_BY_ORDER => BaseVehicleListWindow::sort_button_size(w, widget, size),

            WID_GL_LIST_VEHICLE => {
                self.compute_group_info_size();
                let divisor = self.tiny_step_height.get();
                size.resize.height = get_vehicle_list_height(self.base.vli().vtype, divisor);
                size.fill.height = size.resize.height;
                size.size.height = 4 * size.resize.height;
            }

            WID_GL_GROUP_BY_DROPDOWN => BaseVehicleListWindow::grouping_menu_size(size),
            WID_GL_SORT_BY_DROPDOWN => BaseVehicleListWindow::sorting_menu_size(size),
            WID_GL_FILTER_BY_CARGO => self.base.cargo_menu_size(size),
            WID_GL_MANAGE_VEHICLES_DROPDOWN => self.base.action_menu_size(ALL_ACTIONS, size),

            _ => {}
        }
    }

    /// Some data on this window has become invalid.
    fn on_invalidate_data(&self, w: WindowRef, data: i32, _gui_scope: bool) {
        if data == 0 {
            // This needs to be done in command-scope to enforce rebuilding before resorting invalid
            // data
            self.base.with_groups(GUIList::force_rebuild);
            self.groups.with_mut(GUIList::force_rebuild);
        } else {
            self.base.with_groups(GUIList::force_resort);
            self.groups.with_mut(GUIList::force_resort);
        }

        // Process ID-invalidation in command-scope as well
        let group_rename = self.group_rename.get();
        if group_rename != GroupID::Invalid && !GroupRef::is_valid_id(group_rename) {
            close_window_by_class(WindowClass::WC_QUERY_STRING, 0);
            self.group_rename.set(GroupID::Invalid);
        }

        let group = self.selected();
        if !(is_all_group_id(group) || is_default_group_id(group) || GroupRef::is_valid_id(group)) {
            self.select(GroupID::ALL_GROUP);
            w.close_child_windows(WindowClass::WC_DROPDOWN_MENU);
        }
        w.set_dirty();
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_GL_FILTER_BY_CARGO => get_string(
                get_cargo_filter_label(self.base.cargo_filter_criteria()),
                [],
            ),

            WID_GL_AVAILABLE_VEHICLES => {
                let vtype = self.base.vli().vtype;
                get_string(for_type(STR_VEHICLE_LIST_AVAILABLE_TRAINS, vtype), [])
            }

            WID_GL_CAPTION => {
                // If selected_group == DEFAULT_GROUP || ALL_GROUP, draw the standard caption
                // We list all vehicles or ungrouped vehicles
                let group = self.selected();
                let (name, id, size) = if is_default_group_id(group) || is_all_group_id(group) {
                    let company = u64::from(self.base.vli().company.base());
                    (STR_COMPANY_NAME, company, self.base.len() as u64)
                } else {
                    let num_vehicle = self.num_vehicle(group);
                    (STR_GROUP_NAME, group.base().into(), num_vehicle.into())
                };
                let params = [name.base().into(), id, size, size].map(|n: u64| integer(n));
                get_string(stringid, params)
            }

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn on_paint(&self, w: WindowRef) {
        // If we select the all vehicles, this->list will contain all vehicles of the owner
        // else this->list will contain all vehicles which belong to the selected group
        self.build_sort_vehicle_list(w);

        self.build_group_list(w.owner());

        w.scrollbar(WID_GL_LIST_GROUP_SCROLLBAR)
            .set_count(self.group_count());
        w.scrollbar(WID_GL_LIST_VEHICLE_SCROLLBAR)
            .set_count(self.base.with_groups(|groups| groups.len()));

        // The drop down menu is out, *but* it may not be used, retract it.
        if self.base.is_empty() && w.is_widget_lowered(WID_GL_MANAGE_VEHICLES_DROPDOWN) {
            w.raise_widget(WID_GL_MANAGE_VEHICLES_DROPDOWN);
            w.close_child_windows(WindowClass::WC_DROPDOWN_MENU);
        }

        // Disable all lists management button when the list is empty
        let vli = self.base.vli();
        let foreign = local_company(shared()) != vli.company;
        w.set_widgets_disabled_state(
            self.base.is_empty() || foreign,
            &[
                WID_GL_STOP_ALL,
                WID_GL_START_ALL,
                WID_GL_MANAGE_VEHICLES_DROPDOWN,
            ],
        );

        // Disable the group specific function when we select the default group or all vehicles
        let group = self.selected();
        let no_group = is_default_group_id(group) || is_all_group_id(group);
        w.set_widgets_disabled_state(
            no_group || foreign,
            &[
                WID_GL_DELETE_GROUP,
                WID_GL_RENAME_GROUP,
                WID_GL_LIVERY_GROUP,
                WID_GL_REPLACE_PROTECTION,
            ],
        );

        // Disable remaining buttons for non-local companies
        // Needed while changing _local_company, eg. by cheats
        // All procedures (eg. move vehicle to another group)
        //  verify, whether you are the owner of the vehicle,
        //  so it doesn't have to be disabled
        w.set_widgets_disabled_state(foreign, &[WID_GL_CREATE_GROUP, WID_GL_AVAILABLE_VEHICLES]);

        // If not a default group and the group has replace protection, show an enabled replace
        // sprite.
        let protected = !no_group
            && GroupRef::get(group)
                .flags()
                .test(GroupFlag::ReplaceProtection);
        let protect_sprite = if protected {
            SPR_GROUP_REPLACE_ON_TRAIN
        } else {
            SPR_GROUP_REPLACE_OFF_TRAIN
        };
        w.core_widget(WID_GL_REPLACE_PROTECTION)
            .set_sprite(icon_for(protect_sprite, vli.vtype));

        // Set text of "group by" dropdown widget.
        w.core_widget(WID_GL_GROUP_BY_DROPDOWN)
            .set_string(VEHICLE_GROUP_BY_NAMES[self.base.grouping().index()]);

        // Set text of "sort by" dropdown widget.
        w.core_widget(WID_GL_SORT_BY_DROPDOWN)
            .set_string(self.base.sorter_name());

        w.draw_widgets();
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_GL_ALL_VEHICLES => self.draw_group_info(r, GroupRow::single(GroupID::ALL_GROUP)),
            WID_GL_DEFAULT_VEHICLES => {
                self.draw_group_info(r, GroupRow::single(GroupID::DEFAULT_GROUP));
            }
            WID_GL_INFO => self.draw_info(w, r),
            WID_GL_LIST_GROUP => self.draw_groups(w, r),
            WID_GL_SORT_BY_ORDER => self.base.draw_sort_order(w, widget),
            WID_GL_LIST_VEHICLE => self.draw_vehicles(w, r),
            _ => {}
        }
    }

    fn on_mouse_loop(&self, w: WindowRef) {
        self.base.on_mouse_loop(w);
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        let vli = self.base.vli();
        let group = vli.to_group_id();
        match widget {
            WID_GL_SORT_BY_ORDER => self.base.flip_sort_order(w),
            WID_GL_GROUP_BY_DROPDOWN => self.base.show_grouping_menu(w, widget),
            WID_GL_SORT_BY_DROPDOWN => self.base.show_sorting_menu(w, widget),
            WID_GL_FILTER_BY_CARGO => self.base.show_cargo_menu(w, widget),

            // All vehicles button
            WID_GL_ALL_VEHICLES => self.click_fixed_group(w, GroupID::ALL_GROUP),

            // Ungrouped vehicles button
            WID_GL_DEFAULT_VEHICLES => self.click_fixed_group(w, GroupID::DEFAULT_GROUP),

            // Matrix Group
            WID_GL_LIST_GROUP => self.click_group(w, pt, click_count),

            // Matrix Vehicle
            WID_GL_LIST_VEHICLE => self.click_vehicle(w, pt),

            // Create a new group
            WID_GL_CREATE_GROUP => {
                CmdCreateGroup {
                    vt: vli.vtype,
                    parent_group: group,
                }
                .post(STR_ERROR_GROUP_CAN_T_CREATE, CommandCallback::CcCreateGroup);
            }

            // Delete the selected group
            WID_GL_DELETE_GROUP => {
                self.group_confirm.set(group);
                show_query(
                    get_encoded_string(STR_QUERY_GROUP_DELETE_CAPTION, &[]),
                    get_encoded_string(STR_GROUP_DELETE_QUERY_TEXT, &[]),
                    Some(w),
                    Some(QueryCallbackProc::Rust(&DELETE_GROUP_CALLBACK)),
                    false,
                );
            }

            // Rename the selected roup
            WID_GL_RENAME_GROUP => self.show_rename_group_window(w, group, false),

            // Set group livery
            WID_GL_LIVERY_GROUP => show_company_livery_window(w.owner(), group),

            WID_GL_AVAILABLE_VEHICLES => {
                show_build_vehicle_window(TileIndex::INVALID_TILE, vli.vtype);
            }

            WID_GL_MANAGE_VEHICLES_DROPDOWN => {
                let list = self.base.build_action_dropdown_list(ShownActions {
                    autoreplace: true,
                    group: GroupRef::is_valid_id(group),
                    create: is_default_group_id(group),
                });
                show_drop_down_list(w, list, -1, widget, 0, DropDownOptions::EMPTY);
            }

            // Start/stop all vehicles of the list
            WID_GL_START_ALL | WID_GL_STOP_ALL => {
                self.base.start_stop_all(widget == WID_GL_START_ALL);
            }

            WID_GL_REPLACE_PROTECTION => {
                if let Some(g) = GroupRef::get_if_valid(group) {
                    let flag = GroupFlag::ReplaceProtection;
                    CmdSetGroupFlag {
                        group_id: group,
                        flag,
                        value: !g.flags().test(flag),
                        recursive: ctrl_pressed(),
                    }
                    .post(StringID::from_base(0), CommandCallback::NONE);
                }
            }

            _ => {}
        }
    }

    fn on_drag_drop(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        if self.base.vehicle_sel() != VehicleID::Invalid {
            self.on_drag_drop_vehicle(w, pt, widget);
        }
        if self.group_sel.get() != GroupID::Invalid {
            self.on_drag_drop_group(w, pt, widget);
        }

        cursor().vehchain.set(false);
    }

    fn on_query_text_finished(&self, _w: WindowRef, str: Option<&[u8]>) {
        if let Some(text) = str {
            CmdAlterGroup {
                mode: AlterGroupMode::Rename,
                group_id: self.group_rename.get(),
                parent_id: GroupID::Invalid,
                text,
            }
            .post(STR_ERROR_GROUP_CAN_T_RENAME, CommandCallback::NONE);
        }
        self.group_rename.set(GroupID::Invalid);
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_GL_LIST_GROUP_SCROLLBAR)
            .set_capacity_from_widget(w, WID_GL_LIST_GROUP, 0);
        w.scrollbar(WID_GL_LIST_VEHICLE_SCROLLBAR)
            .set_capacity_from_widget(w, WID_GL_LIST_VEHICLE, 0);
        self.update_column_rects(w);
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        match widget {
            WID_GL_GROUP_BY_DROPDOWN => self.base.select_grouping(index),
            WID_GL_SORT_BY_DROPDOWN => self.base.select_sorting(index),
            WID_GL_FILTER_BY_CARGO => self.base.select_cargo(index),
            WID_GL_MANAGE_VEHICLES_DROPDOWN => self.select_action(index),
            _ => not_reached(),
        }

        w.set_dirty();
    }

    fn on_game_tick(&self, w: WindowRef) {
        if self.groups.with_mut(GUIList::need_resort) || self.base.with_groups(GUIList::need_resort)
        {
            w.set_dirty();
        }
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        // abort drag & drop
        self.base.set_vehicle_sel(VehicleID::Invalid);
        self.dirty_highlighted_group_widget(w);
        self.group_sel.set(GroupID::Invalid);
        self.group_over.set(GroupID::Invalid);
        w.set_widget_dirty(WID_GL_LIST_VEHICLE);
    }

    fn on_mouse_drag(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        let vehicle_sel = self.base.vehicle_sel();
        let group_sel = self.group_sel.get();
        if vehicle_sel == VehicleID::Invalid && group_sel == GroupID::Invalid {
            return;
        }

        // A vehicle is dragged over...
        let mut new_group_over = match widget {
            // ... the 'default' group.
            WID_GL_DEFAULT_VEHICLES => GroupID::DEFAULT_GROUP,

            // ... the list of custom groups.
            WID_GL_LIST_GROUP => self.group_at(w, pt.y).map_or(GroupID::NEW_GROUP, |place| {
                self.groups.with(|groups| groups[place].group)
            }),

            _ => GroupID::Invalid,
        };

        // Do not highlight when dragging over the current group
        if vehicle_sel != VehicleID::Invalid {
            if VehicleRef::get(vehicle_sel).group_id() == new_group_over {
                new_group_over = GroupID::Invalid;
            }
        } else if let Some(g) = GroupRef::get_if_valid(group_sel) {
            if group_sel == new_group_over || g.parent() == new_group_over {
                new_group_over = GroupID::Invalid;
            }
        } else {
            // As in `on_drag_drop_group`.
            self.group_sel.set(GroupID::Invalid);
            new_group_over = GroupID::Invalid;
        }

        // Mark widgets as dirty if the group changed.
        if new_group_over != self.group_over.get() {
            self.dirty_highlighted_group_widget(w);
            self.group_over.set(new_group_over);
            self.dirty_highlighted_group_widget(w);
        }
    }
}

/// `ShowCompanyGroupInternal`: show the group window for the given company and vehicle type, with
/// `group` selected. If the window was open already, only `need_existing_window` selects it there.
fn show_company_group_internal(
    need_existing_window: bool,
    company: CompanyID,
    vehicle_type: VehicleType,
    group: GroupID,
) {
    if !is_valid_company(company) {
        return;
    }

    let desc = usize::from(vehicle_type.to_underlying());
    native_assert!(desc < VEHICLE_GROUP_DESC.len());
    let desc = &VEHICLE_GROUP_DESC[desc];
    let vli = group_list(vehicle_type, company);
    let mut w = allocate_window_desc_front(desc, vli.to_window_number(), |number| {
        VehicleGroupWindow::open(desc, number, vli)
    });
    if w.is_none() && need_existing_window {
        w = find_vehicle_group_window(vehicle_type, company);
    }
    if let Some(w) = w {
        w.with_state(|this: &VehicleGroupWindow| this.select_group(w, group));
    }
}

/// `ShowCompanyGroup`: show the group window for the given company and vehicle type. No caller names
/// a group to be selected.
pub(crate) fn show_company_group(company: CompanyID, vehicle_type: VehicleType) {
    show_company_group_internal(false, company, vehicle_type, GroupID::Invalid);
}

/// `ShowCompanyGroupForVehicle`: show the group window for the given vehicle.
pub(crate) fn show_company_group_for_vehicle(v: VehicleRef) {
    show_company_group_internal(true, v.owner(), v.r#type(), v.group_id());
}

/// `ShowCompanyGroupForVehicle`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_company_group_for_vehicle(v: VehicleRef) {
    show_company_group_for_vehicle(v);
}

/// `FindVehicleGroupWindow`: finds a group list window determined by vehicle type and owner of
/// groups. [`WindowRef::with_state`] is the original's cast.
fn find_vehicle_group_window(vt: VehicleType, owner: Owner) -> Option<WindowRef> {
    let number = group_list(vt, owner).to_window_number();
    find_window_by_id(get_window_class_for_vehicle_type(vt), number)
}

/// `CcCreateGroup`: opens a 'Rename group' window for newly created group.
pub(crate) fn cc_create_group(gid: GroupID, veh_type: VehicleType) {
    if let Some(w) = find_vehicle_group_window(veh_type, current_company()) {
        w.with_state(|this: &VehicleGroupWindow| this.show_rename_group_window(w, gid, true));
    }
}

/// `DeleteGroupHighlightOfVehicle`: removes the highlight of a vehicle in a group window.
pub(crate) fn delete_group_highlight_of_vehicle(v: VehicleRef) {
    // If we haven't got any vehicles on the mouse pointer, we haven't got any highlighted in any
    // group windows either. If that is the case, we can skip looping though the windows and save
    // time
    if special_mouse_mode() != SpecialMouseMode::WSM_DRAGDROP {
        return;
    }

    if let Some(w) = find_vehicle_group_window(v.r#type(), v.owner()) {
        w.with_state(|this: &VehicleGroupWindow| this.unselect_vehicle(v.index()));
    }
}
