/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `NWidgetNewGRFDisplay` (`newgrf_gui.cpp`): custom nested widget container for the `NewGRF`
//! settings window, switching between two-column and three-column modes based on available width.

use super::settings::NewGRFWindow;
use crate::rail_gui::pip;
use openttd_kernels::gfx_type::Colours;
use openttd_kernels::gui_api::{
    CustomWidgetClass, GivenPlace, NWidContainerFlag, NWidContainerFlags, NWidgetClass,
    NWidgetPart, TextfileType, WidgetDimensions, WidgetLookup, WidgetRef, WidgetType, WindowRef,
    compute_max_size, lcm, make_custom_widget, make_nwidgets, scale_gui_trad, widget_dimensions,
};
use openttd_kernels::table::strings::{
    STR_CONTENT_OPEN_URL, STR_CONTENT_OPEN_URL_TOOLTIP, STR_INTRO_ONLINE_CONTENT,
    STR_INTRO_TOOLTIP_ONLINE_CONTENT, STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP,
    STR_NEWGRF_FILTER_TITLE, STR_NEWGRF_SETTINGS_ACTIVE_LIST, STR_NEWGRF_SETTINGS_ADD,
    STR_NEWGRF_SETTINGS_ADD_FILE_TOOLTIP, STR_NEWGRF_SETTINGS_APPLY_CHANGES,
    STR_NEWGRF_SETTINGS_FILE_TOOLTIP, STR_NEWGRF_SETTINGS_INACTIVE_LIST,
    STR_NEWGRF_SETTINGS_MOVEDOWN, STR_NEWGRF_SETTINGS_MOVEDOWN_TOOLTIP, STR_NEWGRF_SETTINGS_MOVEUP,
    STR_NEWGRF_SETTINGS_MOVEUP_TOOLTIP, STR_NEWGRF_SETTINGS_PRESET_DELETE,
    STR_NEWGRF_SETTINGS_PRESET_DELETE_TOOLTIP, STR_NEWGRF_SETTINGS_PRESET_LIST_TOOLTIP,
    STR_NEWGRF_SETTINGS_PRESET_SAVE, STR_NEWGRF_SETTINGS_PRESET_SAVE_TOOLTIP,
    STR_NEWGRF_SETTINGS_REMOVE, STR_NEWGRF_SETTINGS_REMOVE_TOOLTIP,
    STR_NEWGRF_SETTINGS_RESCAN_FILES, STR_NEWGRF_SETTINGS_RESCAN_FILES_TOOLTIP,
    STR_NEWGRF_SETTINGS_SELECT_PRESET, STR_NEWGRF_SETTINGS_SET_PARAMETERS,
    STR_NEWGRF_SETTINGS_SHOW_PARAMETERS, STR_NEWGRF_SETTINGS_TOGGLE_PALETTE,
    STR_NEWGRF_SETTINGS_TOGGLE_PALETTE_TOOLTIP, STR_NEWGRF_SETTINGS_UPGRADE,
    STR_NEWGRF_SETTINGS_UPGRADE_TOOLTIP, STR_NULL, STR_TEXTFILE_VIEW_CHANGELOG,
    STR_TEXTFILE_VIEW_CHANGELOG_TOOLTIP, STR_TEXTFILE_VIEW_LICENCE,
    STR_TEXTFILE_VIEW_LICENCE_TOOLTIP, STR_TEXTFILE_VIEW_README, STR_TEXTFILE_VIEW_README_TOOLTIP,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill, set_minimal_size,
    set_padding, set_padding_all, set_pip, set_resize, set_scrollbar, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_NS_ADD, WID_NS_APPLY_CHANGES, WID_NS_AVAIL_LIST, WID_NS_CONTENT_DOWNLOAD,
    WID_NS_CONTENT_DOWNLOAD2, WID_NS_FILE_LIST, WID_NS_FILTER, WID_NS_MOVE_DOWN, WID_NS_MOVE_UP,
    WID_NS_NEWGRF_INFO, WID_NS_NEWGRF_INFO_TITLE, WID_NS_NEWGRF_TEXTFILE, WID_NS_OPEN_URL,
    WID_NS_PRESET_DELETE, WID_NS_PRESET_LIST, WID_NS_PRESET_SAVE, WID_NS_REMOVE,
    WID_NS_RESCAN_FILES, WID_NS_RESCAN_FILES2, WID_NS_SCROLL2BAR, WID_NS_SCROLLBAR,
    WID_NS_SET_PARAMETERS, WID_NS_SHOW_APPLY, WID_NS_SHOW_EDIT, WID_NS_SHOW_REMOVE,
    WID_NS_TOGGLE_PALETTE, WID_NS_UPGRADE, WID_NS_VIEW_PARAMETERS,
};
use std::cell::Cell;

/// `_nested_newgrf_actives_widgets`.
#[rustfmt::skip]
const NESTED_NEWGRF_ACTIVES_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
        // Left side, presets.
        ncontainer(WidgetType::NWID_VERTICAL),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_NEWGRF_SETTINGS_SELECT_PRESET, STR_NULL),
                        set_padding(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0, 0),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_YELLOW, WID_NS_PRESET_LIST), set_fill(1, 0), set_resize(1, 0),
                        set_tool_tip(STR_NEWGRF_SETTINGS_PRESET_LIST_TOOLTIP),
            end_container(),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_PRESET_SAVE), set_fill(1, 0), set_resize(1, 0),
                        set_string_tip(STR_NEWGRF_SETTINGS_PRESET_SAVE, STR_NEWGRF_SETTINGS_PRESET_SAVE_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_PRESET_DELETE), set_fill(1, 0), set_resize(1, 0),
                        set_string_tip(STR_NEWGRF_SETTINGS_PRESET_DELETE, STR_NEWGRF_SETTINGS_PRESET_DELETE_TOOLTIP),
            end_container(),
        end_container(),

        nwidget(WidgetType::WWT_FRAME, Colours::COLOUR_MAUVE), set_string_tip(STR_NEWGRF_SETTINGS_ACTIVE_LIST, STR_NULL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
            // Left side, active grfs.
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_MAUVE),
                    nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_MAUVE, WID_NS_FILE_LIST), set_minimal_size(100, 1), set_padding_all(2),
                            set_fill(1, 1), set_resize(1, 1), set_scrollbar(WID_NS_SCROLLBAR), set_tool_tip(STR_NEWGRF_SETTINGS_FILE_TOOLTIP),
                    end_container(),
                end_container(),
                nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_MAUVE, WID_NS_SCROLLBAR),
            end_container(),

            // Buttons.
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_NS_SHOW_REMOVE),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_REMOVE), set_fill(1, 0), set_resize(1, 0),
                            set_string_tip(STR_NEWGRF_SETTINGS_REMOVE, STR_NEWGRF_SETTINGS_REMOVE_TOOLTIP),
                    ncontainer(WidgetType::NWID_VERTICAL),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_MOVE_UP), set_fill(1, 0), set_resize(1, 0),
                                set_string_tip(STR_NEWGRF_SETTINGS_MOVEUP, STR_NEWGRF_SETTINGS_MOVEUP_TOOLTIP),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_MOVE_DOWN), set_fill(1, 0), set_resize(1, 0),
                                set_string_tip(STR_NEWGRF_SETTINGS_MOVEDOWN, STR_NEWGRF_SETTINGS_MOVEDOWN_TOOLTIP),
                    end_container(),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_UPGRADE), set_fill(1, 0), set_resize(1, 0),
                            set_string_tip(STR_NEWGRF_SETTINGS_UPGRADE, STR_NEWGRF_SETTINGS_UPGRADE_TOOLTIP),
                end_container(),

                ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_RESCAN_FILES2), set_fill(1, 0), set_resize(1, 0),
                            set_string_tip(STR_NEWGRF_SETTINGS_RESCAN_FILES, STR_NEWGRF_SETTINGS_RESCAN_FILES_TOOLTIP),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_CONTENT_DOWNLOAD2), set_fill(1, 0), set_resize(1, 0),
                            set_string_tip(STR_INTRO_ONLINE_CONTENT, STR_INTRO_TOOLTIP_ONLINE_CONTENT),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
];

/// `_nested_newgrf_availables_widgets`.
#[rustfmt::skip]
const NESTED_NEWGRF_AVAILABLES_WIDGETS: &[NWidgetPart] = &[
    nwidget(WidgetType::WWT_FRAME, Colours::COLOUR_MAUVE), set_string_tip(STR_NEWGRF_SETTINGS_INACTIVE_LIST, STR_NULL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
        // Left side, available grfs, filter edit box.
        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_fill(0, 1), set_string_tip(STR_NEWGRF_FILTER_TITLE, STR_NULL),
            nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_MAUVE, WID_NS_FILTER), set_fill(1, 0), set_resize(1, 0),
                    set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
        end_container(),

        // Left side, available grfs.
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_MAUVE),
                nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_MAUVE, WID_NS_AVAIL_LIST), set_minimal_size(100, 1), set_padding_all(2),
                        set_fill(1, 1), set_resize(1, 1), set_scrollbar(WID_NS_SCROLL2BAR),
                end_container(),
            end_container(),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_MAUVE, WID_NS_SCROLL2BAR),
        end_container(),

        // Left side, available grfs, buttons.
        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_ADD), set_fill(1, 0), set_resize(1, 0),
                    set_string_tip(STR_NEWGRF_SETTINGS_ADD, STR_NEWGRF_SETTINGS_ADD_FILE_TOOLTIP),
            ncontainer(WidgetType::NWID_VERTICAL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_RESCAN_FILES), set_fill(1, 0), set_resize(1, 0),
                        set_string_tip(STR_NEWGRF_SETTINGS_RESCAN_FILES, STR_NEWGRF_SETTINGS_RESCAN_FILES_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_CONTENT_DOWNLOAD), set_fill(1, 0), set_resize(1, 0),
                        set_string_tip(STR_INTRO_ONLINE_CONTENT, STR_INTRO_TOOLTIP_ONLINE_CONTENT),
            end_container(),
        end_container(),
    end_container(),
];

/// `_nested_newgrf_infopanel_widgets`.
#[rustfmt::skip]
const NESTED_NEWGRF_INFOPANEL_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
        // Right side, info panel.
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_MAUVE),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_NS_NEWGRF_INFO_TITLE), set_fill(1, 0), set_resize(1, 0),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_NS_NEWGRF_INFO), set_fill(1, 1), set_resize(1, 1), set_minimal_size(150, 100),
        end_container(),

        // Right side, info buttons.
        ncontainer(WidgetType::NWID_VERTICAL),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_OPEN_URL), set_fill(1, 0), set_resize(1, 0),
                        set_string_tip(STR_CONTENT_OPEN_URL, STR_CONTENT_OPEN_URL_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_NEWGRF_TEXTFILE + TextfileType::TFT_README.to_underlying() as i32), set_fill(1, 0), set_resize(1, 0),
                        set_string_tip(STR_TEXTFILE_VIEW_README, STR_TEXTFILE_VIEW_README_TOOLTIP),
            end_container(),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_NEWGRF_TEXTFILE + TextfileType::TFT_CHANGELOG.to_underlying() as i32), set_fill(1, 0), set_resize(1, 0),
                        set_string_tip(STR_TEXTFILE_VIEW_CHANGELOG, STR_TEXTFILE_VIEW_CHANGELOG_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_NEWGRF_TEXTFILE + TextfileType::TFT_LICENSE.to_underlying() as i32), set_fill(1, 0), set_resize(1, 0),
                        set_string_tip(STR_TEXTFILE_VIEW_LICENCE, STR_TEXTFILE_VIEW_LICENCE_TOOLTIP),
            end_container(),
        end_container(),

        // Right side, config buttons.
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_NS_SHOW_EDIT),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                ncontainer(WidgetType::NWID_VERTICAL),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_SET_PARAMETERS), set_fill(1, 0), set_resize(1, 0),
                            set_string_tip(STR_NEWGRF_SETTINGS_SET_PARAMETERS, STR_NULL),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_TOGGLE_PALETTE), set_fill(1, 0), set_resize(1, 0),
                            set_string_tip(STR_NEWGRF_SETTINGS_TOGGLE_PALETTE, STR_NEWGRF_SETTINGS_TOGGLE_PALETTE_TOOLTIP),
                end_container(),
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_NS_SHOW_APPLY),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_APPLY_CHANGES), set_fill(1, 0), set_resize(1, 0),
                            set_string_tip(STR_NEWGRF_SETTINGS_APPLY_CHANGES, STR_NULL),
                end_container(),
            end_container(),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_YELLOW, WID_NS_VIEW_PARAMETERS), set_fill(1, 0), set_resize(1, 0),
                    set_string_tip(STR_NEWGRF_SETTINGS_SHOW_PARAMETERS, STR_NULL),
        end_container(),
    end_container(),
];

/// `NWidgetNewGRFDisplay`: custom nested widget container for the `NewGRF` gui.
/// Depending on the space in the gui, it uses either
/// - two column mode, put the `acs` and the `avs` underneath each other and the `inf` next to it,
///   or
/// - three column mode, put the `avs`, `acs`, and `inf` each in its own column.
struct NewGRFDisplay {
    /// Available `NewGRF`s subtree (`avs`).
    avail: WidgetRef,
    /// Active `NewGRF`s subtree (`acs`).
    active: WidgetRef,
    /// Info panel subtree (`inf`).
    info: WidgetRef,
    /// Editable status of the parent `NewGRF` window (if `false`, drop all widgets that make the
    /// window editable).
    editable: Cell<bool>,
}

impl Drop for NewGRFDisplay {
    fn drop(&mut self) {
        self.info.delete();
        self.active.delete();
        self.avail.delete();
    }
}

impl NewGRFDisplay {
    /// Maximal additional width given to the panel.
    const MAX_EXTRA_INFO_WIDTH: i32 = 150;
    /// Minimal additional width needed before switching to 3 columns.
    const MIN_EXTRA_FOR_3_COLUMNS: i32 = 50;
}

/// `NewGRFDisplay()`: construct nested container widget for managing the lists and the info panel
/// of the `NewGRF` GUI.
pub(crate) fn newgrf_display() -> WidgetRef {
    let avail = make_nwidgets(NESTED_NEWGRF_AVAILABLES_WIDGETS, None);
    let active = make_nwidgets(NESTED_NEWGRF_ACTIVES_WIDGETS, None);
    let info = make_nwidgets(NESTED_NEWGRF_INFOPANEL_WIDGETS, None);

    make_custom_widget(
        NWidgetClass::Base,
        WidgetType::NWID_CUSTOM,
        NewGRFDisplay {
            avail,
            active,
            info,
            editable: Cell::new(true),
        },
    )
}

/// Shared computed inputs for placing the 2- or 3-column layout of [`NewGRFDisplay`].
struct DisplayLayout {
    place: GivenPlace,
    avail: WidgetRef,
    active: WidgetRef,
    info: WidgetRef,
    hsep_wide: u32,
    vsep_wide: u32,
    min_active_width: u32,
    avail_extra_width: u32,
    active_extra_width: u32,
    extra_width: u32,
    info_width: u32,
    info_height: u32,
    editable: bool,
}

impl DisplayLayout {
    /// Lay out the available list, active list, and info panel in three side-by-side columns.
    fn assign_three_columns(&self) {
        let GivenPlace {
            sizing,
            mut x,
            y,
            given_width,
            given_height,
            rtl,
        } = self.place;
        let (avail, active, info) = (self.avail, self.active, self.info);

        // Three column display, first make both lists equally wide, then divide whatever is left
        // between both lists. Only keep track of what avail gets, all other space goes to active.
        let mut extra_width = self.extra_width;
        let mut avail_width = self.avail_extra_width.min(extra_width);
        extra_width = extra_width.wrapping_sub(avail_width);
        extra_width = extra_width.wrapping_sub(self.active_extra_width.min(extra_width));
        avail_width = avail_width.wrapping_add(extra_width / 2);

        avail_width = compute_max_size(
            avail.smallest_x(),
            avail.smallest_x().wrapping_add(avail_width),
            avail.get_horizontal_step_size(sizing),
        );

        // Remaining space, including horizontal padding.
        let active_space = given_width
            .wrapping_sub(self.info_width)
            .wrapping_sub(info.padding().horizontal())
            .wrapping_sub(avail_width)
            .wrapping_sub(avail.padding().horizontal())
            .wrapping_sub(2_u32.wrapping_mul(self.hsep_wide));
        let active_width = compute_max_size(
            self.min_active_width,
            active_space,
            active.get_horizontal_step_size(sizing),
        )
        .wrapping_sub(active.padding().horizontal());

        // Never use fill_y on these; the minimal size is chosen, so that the 3 column view looks
        // nice
        let avail_height = compute_max_size(avail.smallest_y(), given_height, avail.resize_y());
        let active_height = compute_max_size(active.smallest_y(), given_height, active.resize_y());

        // Assign size and position to the children.
        if rtl {
            x = x.wrapping_add(i32::from(info.padding().left));
            info.assign_size_position(
                sizing,
                x,
                y.wrapping_add(i32::from(info.padding().top)),
                self.info_width,
                self.info_height,
                rtl,
            );
            x = x.wrapping_add_unsigned(
                self.info_width
                    .wrapping_add(u32::from(info.padding().right))
                    .wrapping_add(self.hsep_wide),
            );
        } else {
            x = x.wrapping_add(i32::from(avail.padding().left));
            avail.assign_size_position(
                sizing,
                x,
                y.wrapping_add(i32::from(avail.padding().top)),
                avail_width,
                avail_height,
                rtl,
            );
            x = x.wrapping_add_unsigned(
                avail_width
                    .wrapping_add(u32::from(avail.padding().right))
                    .wrapping_add(self.hsep_wide),
            );
        }

        x = x.wrapping_add(i32::from(active.padding().left));
        active.assign_size_position(
            sizing,
            x,
            y.wrapping_add(i32::from(active.padding().top)),
            active_width,
            active_height,
            rtl,
        );
        x = x.wrapping_add_unsigned(
            active_width
                .wrapping_add(u32::from(active.padding().right))
                .wrapping_add(self.hsep_wide),
        );

        if rtl {
            x = x.wrapping_add(i32::from(avail.padding().left));
            avail.assign_size_position(
                sizing,
                x,
                y.wrapping_add(i32::from(avail.padding().top)),
                avail_width,
                avail_height,
                rtl,
            );
        } else {
            x = x.wrapping_add(i32::from(info.padding().left));
            info.assign_size_position(
                sizing,
                x,
                y.wrapping_add(i32::from(info.padding().top)),
                self.info_width,
                self.info_height,
                rtl,
            );
        }
    }

    /// Place the stacked active and available lists at horizontal offset `left_x`.
    fn place_two_column_lists(
        &self,
        left_x: i32,
        avail_size: (u32, u32),
        active_size: (u32, u32),
        avail_y: i32,
    ) {
        let GivenPlace { sizing, y, rtl, .. } = self.place;
        let (avail, active) = (self.avail, self.active);
        active.assign_size_position(
            sizing,
            left_x.wrapping_add(i32::from(active.padding().left)),
            y.wrapping_add(i32::from(active.padding().top)),
            active_size.0,
            active_size.1,
            rtl,
        );
        if self.editable {
            avail.assign_size_position(
                sizing,
                left_x.wrapping_add(i32::from(avail.padding().left)),
                avail_y,
                avail_size.0,
                avail_size.1,
                rtl,
            );
        } else {
            avail.assign_size_position(sizing, 0, 0, avail.smallest_x(), avail.smallest_y(), rtl);
        }
    }

    /// Lay out the stacked lists beside the info panel in two columns.
    fn assign_two_columns(&self) {
        let GivenPlace {
            sizing,
            mut x,
            y,
            given_height,
            rtl,
            ..
        } = self.place;
        let (avail, active, info) = (self.avail, self.active, self.info);

        // Two columns, all space in extra_width goes to both lists. Since the lists are underneath
        // each other, the column is min_list_width wide at least.
        let avail_width = compute_max_size(
            avail.smallest_x(),
            avail
                .smallest_x()
                .wrapping_add(self.avail_extra_width)
                .wrapping_add(self.extra_width),
            avail.get_horizontal_step_size(sizing),
        );
        let active_width = compute_max_size(
            active.smallest_x(),
            active
                .smallest_x()
                .wrapping_add(self.active_extra_width)
                .wrapping_add(self.extra_width),
            active.get_horizontal_step_size(sizing),
        );

        let min_avail_height = if self.editable {
            avail
                .smallest_y()
                .wrapping_add(avail.padding().vertical())
                .wrapping_add(self.vsep_wide)
        } else {
            0
        };
        let min_active_height = active
            .smallest_y()
            .wrapping_add(active.padding().vertical());
        let mut extra_height = given_height
            .wrapping_sub(min_active_height)
            .wrapping_sub(min_avail_height);

        // Never use fill_y on these; instead use WidgetDimensions::scaled.vsep_wide as filler
        let avail_height = compute_max_size(
            avail.smallest_y(),
            avail.smallest_y().wrapping_add(extra_height / 2),
            avail.resize_y(),
        );
        if self.editable {
            extra_height = extra_height.wrapping_sub(avail_height.wrapping_sub(avail.smallest_y()));
        }
        let active_height = compute_max_size(
            active.smallest_y(),
            active.smallest_y().wrapping_add(extra_height),
            active.resize_y(),
        );

        let avail_y = y
            .cast_unsigned()
            .wrapping_add(given_height)
            .wrapping_sub(avail_height)
            .wrapping_sub(u32::from(avail.padding().bottom))
            .cast_signed();
        let avail_size = (avail_width, avail_height);
        let active_size = (active_width, active_height);

        // Assign size and position to the children.
        if rtl {
            x = x.wrapping_add(i32::from(info.padding().left));
            info.assign_size_position(
                sizing,
                x,
                y.wrapping_add(i32::from(info.padding().top)),
                self.info_width,
                self.info_height,
                rtl,
            );
            x = x.wrapping_add_unsigned(
                self.info_width
                    .wrapping_add(u32::from(info.padding().right))
                    .wrapping_add(self.hsep_wide),
            );
            self.place_two_column_lists(x, avail_size, active_size, avail_y);
        } else {
            self.place_two_column_lists(x, avail_size, active_size, avail_y);
            let mut dx = active
                .current_x()
                .wrapping_add(active.padding().horizontal());
            if self.editable {
                dx = dx.max(avail.current_x().wrapping_add(avail.padding().horizontal()));
            }
            x = x.wrapping_add_unsigned(
                dx.wrapping_add(self.hsep_wide)
                    .wrapping_add(u32::from(info.padding().left)),
            );
            info.assign_size_position(
                sizing,
                x,
                y.wrapping_add(i32::from(info.padding().top)),
                self.info_width,
                self.info_height,
                rtl,
            );
        }
    }
}

impl CustomWidgetClass for NewGRFDisplay {
    fn setup_smallest_size(&self, nwid: WidgetRef, w: WindowRef) {
        // Copy state flag from the window.
        let editable = w
            .with_state(NewGRFWindow::editable)
            .expect("NewGRFDisplay belongs to NewGRFWindow");
        self.editable.set(editable);

        let (avail, active, info) = (self.avail, self.active, self.info);
        avail.setup_smallest_size(w);
        active.setup_smallest_size(w);
        info.setup_smallest_size(w);

        let min_avail_width = avail
            .smallest_x()
            .wrapping_add(avail.padding().horizontal());
        let min_active_width = active
            .smallest_x()
            .wrapping_add(active.padding().horizontal());
        let min_info_width = info.smallest_x().wrapping_add(info.padding().horizontal());

        let min_avail_height = avail.smallest_y().wrapping_add(avail.padding().vertical());
        let min_active_height = active
            .smallest_y()
            .wrapping_add(active.padding().vertical());
        let min_info_height = info.smallest_y().wrapping_add(info.padding().vertical());

        let dims = widget_dimensions();
        let hsep_wide = dims.hsep_wide.cast_unsigned();
        let vsep_wide = dims.vsep_wide.cast_unsigned();

        // Smallest window is in two column mode.
        nwid.set_smallest_x(
            min_avail_width
                .max(min_active_width)
                .wrapping_add(hsep_wide)
                .wrapping_add(min_info_width),
        );
        let smallest_y = min_info_height.max(
            min_active_height
                .wrapping_add(vsep_wide)
                .wrapping_add(min_avail_height),
        );

        // Filling.
        let mut fill_x = lcm(avail.fill_x(), active.fill_x());
        if info.fill_x() > 0 && (fill_x == 0 || fill_x > info.fill_x()) {
            fill_x = info.fill_x();
        }
        nwid.set_fill_x(fill_x);

        let mut fill_y = avail.fill_y();
        if active.fill_y() > 0 && (fill_y == 0 || fill_y > active.fill_y()) {
            fill_y = active.fill_y();
        }
        fill_y = lcm(fill_y, info.fill_y());
        nwid.set_fill_y(fill_y);

        // Resizing.
        let mut resize_x = lcm(avail.resize_x(), active.resize_x());
        if info.resize_x() > 0 && (resize_x == 0 || resize_x > info.resize_x()) {
            resize_x = info.resize_x();
        }
        nwid.set_resize_x(resize_x);

        let mut resize_y = avail.resize_y();
        if active.resize_y() > 0 && (resize_y == 0 || resize_y > active.resize_y()) {
            resize_y = active.resize_y();
        }
        resize_y = lcm(resize_y, info.resize_y());
        nwid.set_resize_y(resize_y);

        // Make sure the height suits the 3 column (resp. not-editable) format; the 2 column format
        // can easily fill space between the lists
        nwid.set_smallest_y(compute_max_size(
            min_active_height,
            smallest_y.wrapping_add(resize_y).wrapping_sub(1),
            resize_y,
        ));
    }

    fn assign_size_position(&self, nwid: WidgetRef, place: GivenPlace) {
        let GivenPlace {
            sizing,
            x,
            y,
            given_width,
            given_height,
            ..
        } = place;
        nwid.store_size_position(sizing, x, y, given_width, given_height);

        let (avail, active, info) = (self.avail, self.active, self.info);
        let dims = widget_dimensions();
        let hsep_wide = dims.hsep_wide.cast_unsigned();
        let vsep_wide = dims.vsep_wide.cast_unsigned();

        let min_avail_width = avail
            .smallest_x()
            .wrapping_add(avail.padding().horizontal());
        let min_active_width = active
            .smallest_x()
            .wrapping_add(active.padding().horizontal());
        let min_info_width = info.smallest_x().wrapping_add(info.padding().horizontal());

        // Smallest width of the lists such that they have equal width (incl padding).
        let min_list_width = min_avail_width.max(min_active_width);
        // Additional width needed for avail to reach min_list_width.
        let avail_extra_width = min_list_width.wrapping_sub(min_avail_width);
        // Additional width needed for active to reach min_list_width.
        let active_extra_width = min_list_width.wrapping_sub(min_active_width);

        // Use 2 or 3 columns?
        let min_three_columns = min_avail_width
            .wrapping_add(min_active_width)
            .wrapping_add(min_info_width)
            .wrapping_add(2_u32.wrapping_mul(hsep_wide));
        let min_two_columns = min_list_width
            .wrapping_add(min_info_width)
            .wrapping_add(hsep_wide);
        let editable = self.editable.get();
        let use_three_columns = editable
            && min_three_columns
                .wrapping_add(scale_gui_trad(Self::MIN_EXTRA_FOR_3_COLUMNS).cast_unsigned())
                <= given_width;

        // Info panel is a separate column in both modes. Compute its width first.
        let mut extra_width = if use_three_columns {
            given_width.wrapping_sub(min_three_columns)
        } else {
            given_width.wrapping_sub(min_two_columns)
        };
        let mut info_width = scale_gui_trad(Self::MAX_EXTRA_INFO_WIDTH)
            .cast_unsigned()
            .min(extra_width / 2);
        info_width = compute_max_size(
            info.smallest_x(),
            info.smallest_x().wrapping_add(info_width),
            info.get_horizontal_step_size(sizing),
        );
        extra_width = extra_width.wrapping_sub(info_width.wrapping_sub(info.smallest_x()));

        let info_height = compute_max_size(
            info.smallest_y(),
            given_height,
            info.get_vertical_step_size(sizing),
        );

        let layout = DisplayLayout {
            place,
            avail,
            active,
            info,
            hsep_wide,
            vsep_wide,
            min_active_width,
            avail_extra_width,
            active_extra_width,
            extra_width,
            info_width,
            info_height,
            editable,
        };
        if use_three_columns {
            layout.assign_three_columns();
        } else {
            layout.assign_two_columns();
        }
    }

    fn fill_widget_lookup(&self, _nwid: WidgetRef, widget_lookup: *mut WidgetLookup) {
        self.avail.fill_widget_lookup(widget_lookup);
        self.active.fill_widget_lookup(widget_lookup);
        self.info.fill_widget_lookup(widget_lookup);
    }

    fn get_widget_from_pos(&self, nwid: WidgetRef, x: i32, y: i32) -> Option<WidgetRef> {
        if !nwid.contains(x, y) {
            return None;
        }

        let nw = if self.editable.get() {
            self.avail.get_widget_from_pos(x, y)
        } else {
            None
        };
        nw.or_else(|| self.active.get_widget_from_pos(x, y))
            .or_else(|| self.info.get_widget_from_pos(x, y))
    }

    fn draw(&self, _nwid: WidgetRef, w: WindowRef) {
        if self.editable.get() {
            self.avail.draw(w);
        }
        self.active.draw(w);
        self.info.draw(w);
    }
}
