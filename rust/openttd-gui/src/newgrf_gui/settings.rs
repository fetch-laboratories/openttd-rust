/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `NewGRFWindow` (`newgrf_gui.cpp`): window for managing active and available `NewGRF` files.
//!
//! # Pointer lifetimes and departures from freed-memory reads
//!
//! `active_sel`, `avail_sel` and the elements of `avails` hold [`GrfConfigRef`] addresses, as a
//! configuration has no ID (its GRF ID and checksum can stand twice among active configs, and
//! selection follows the item, not its position). An available address is read only while no
//! rebuild of `avails` is due, or after `build_availables` has found it.
//!
//! Where the original reads freed memory, there is no behaviour to keep. Beside the original's own
//! window closings, which stay as they are:
//! - **Replaced active selection (`GOID_NEWGRF_RESCANNED`):** when a rescan finds and replaces an
//!   active config that is currently selected, the port closes `WC_GRF_PARAMETERS` and child
//!   `WC_TEXTFILE` windows and clears `active_sel` before replacing it, as `UpgradeCurrent` does.
//! - **Child textfile windows:** a `NewGRFTextfileWindow` reads its config's name on every caption
//!   request, and `active_sel` alone does not track its lifetime (clicking below the available list
//!   clears `active_sel` while leaving an active readme open; a scan from the console or a content
//!   download runs without the window's callback and frees `_all_grfs`). Before replacing an active
//!   config in `upgrade_current` or `GOID_NEWGRF_RESCANNED`, the port checks every child
//!   `WC_TEXTFILE` window by its source address (without dereferencing) and closes any whose config
//!   is being replaced. Before a scan frees `_all_grfs` or yields the game-state mutex, the
//!   pre-scan hook [`before_newgrf_scan`] calls `retire_available_configs`, closing every child
//!   `WC_TEXTFILE` window whose source address is not among `actives` and clearing `avail_sel` and
//!   `avails` while keeping numeric `avail_pos` until `GOID_NEWGRF_RESCANNED` finishes
//!   `update_scroll_bars` (and then resets `avail_pos` to `-1` for callbackless scans too). A
//!   textfile window whose config still lives stays open with a caption that follows language
//!   changes.

use super::display::newgrf_display;
use super::parameters::open_grf_parameter_window;
use super::preset::show_save_preset_window;
use super::{
    GrfConfigRef, NewGRFTextfile, config_description, config_name, config_url,
    show_missing_content_window, show_newgrf_info, show_newgrf_textfile_window,
};
use crate::dropdown::show_drop_down_list;
use crate::error_gui::show_error_message;
use crate::misc_gui::show_query;
use crate::textfile_gui::TextfileWindow;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gfx_type::{
    Colours, FontSize, PaletteID, StringAlignment, TextColour, WindowKeyCodes,
};
use openttd_kernels::gui_api::{
    ColourShade, DropDownList, DropDownOptions, ErrorMessageData, EventState, Fill,
    FindGRFConfigMode, GRFConfig, GRFConfigFlag, GRFConfigList, GRFPalette, GRFStatus, GUIList,
    GameOptionsInvalidationData, GamelogActionType, HighLightStyle, Listing, NETWORK_MAX_GRF_COUNT,
    NWidgetPart, NativeVec, PAL_NONE, PALETTE_TO_BLUE, PALETTE_TO_GREEN, PALETTE_TO_GREY,
    PALETTE_TO_ORANGE, PALETTE_TO_RED, PC_BLACK, PC_DARK_BLUE, PC_DARK_GREY, PC_GREY, Point,
    QueryCallback, QueryCallbackProc, QueryString, Rect, ResizeWidgetValues, RustWindowDesc,
    SPR_CURSOR_MOUSE, SPR_SQUARE, SPR_WARNING_SIGN, SZSP_HORIZONTAL, SZSP_VERTICAL, StringFilter,
    TextStyle, TextfileType, WarningLevel, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowCell, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowNumberEnum,
    WindowPosition, WindowRef, all_grfs, centre_bounds, clear_grf_config_list,
    close_window_by_class, copy_grf_config_list, delete_grf_preset_from_config, draw_sprite,
    draw_string, erase_grf_configs, exit_game, find_grf_config, find_index, find_window_by_id,
    gamelog_grf_update, gamelog_start_action, gamelog_stop_action, get_colour_gradient,
    get_encoded_string, get_grf_preset_list, get_height, get_scaled_sprite_size, get_sprite_size,
    get_string, get_string_bounding_box, gfx_fill_rect, grfconfig, gui_zoom, insert_grf_config,
    load_grf_preset_from_config, make_drop_down_list_string_item, make_valid, maxdim,
    move_grf_config_list, network_available, new_config, new_window, open_browser,
    re_init_all_windows, reload_newgrf_data_from_gui, replace_grf_config, request_newgrf_scan_with,
    reset_grf_config, reset_object_to_place, save_grf_preset_to_config, set_object_to_place_wnd,
    settings_client, slide, str_natural_compare, walk_grf_config_list, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::{native_assert, not_reached};
use openttd_kernels::string_type::StringValidationSettings;
use openttd_kernels::strings_type::{EncodedString, StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_INTRO_ONLINE_CONTENT, STR_INTRO_TOOLTIP_ONLINE_CONTENT, STR_JUST_RAW_STRING,
    STR_NETWORK_ERROR_NOTAVAILABLE, STR_NEWGRF_CONFIRMATION_TEXT, STR_NEWGRF_DUPLICATE_GRFID,
    STR_NEWGRF_POPUP_CAUTION_CAPTION, STR_NEWGRF_SETTINGS_CAPTION,
    STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_BUTTON,
    STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_TOOLTIP, STR_NEWGRF_SETTINGS_INFO_TITLE,
    STR_NEWGRF_TOO_MANY_NEWGRFS, STR_NONE, STR_NUM_CUSTOM, STR_TOOLTIP_RESIZE,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_function, set_fill, set_padding_rect, set_resize,
    set_resize_widget_type_tip, set_string_tip,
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
use std::collections::BTreeMap;
use std::ops::ControlFlow;

/// `_nested_newgrf_widgets`: widget definition of the manage newgrfs window.
#[rustfmt::skip]
const NESTED_NEWGRF_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_MAUVE),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_MAUVE), set_string_tip(STR_NEWGRF_SETTINGS_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_MAUVE),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_MAUVE),
        nwidget_function(|| Some(newgrf_display())), set_padding_rect(WidgetDimensions::UNSCALED.sparse_resize),
        // Resize button.
        ncontainer(WidgetType::NWID_HORIZONTAL),
            ncontainer(WidgetType::NWID_SPACER), set_fill(1, 0), set_resize(1, 0),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_MAUVE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// `_newgrf_desc`: window definition of the manage newgrfs window.
pub(crate) static NEWGRF_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "settings_newgrf",
    (300, 263),
    WindowClass::WC_GAME_OPTIONS,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_NEWGRF_WIDGETS,
);

/// Owned `GRFConfigList` that frees all of its `GRFConfig` elements on drop, as C++'s
/// `OwnedGRFConfigList` did.
struct OwnedGRFConfigList(GRFConfigList);

impl OwnedGRFConfigList {
    const fn new() -> Self {
        Self(NativeVec::new())
    }
}

impl Drop for OwnedGRFConfigList {
    fn drop(&mut self) {
        clear_grf_config_list(&raw mut self.0);
    }
}

/// `NewGRFWindow::EDITBOX_MAX_SIZE`.
const EDITBOX_MAX_SIZE: usize = 50;

/// `NewGRFWindow::last_sorting`: default sorting of the available list (never modified in the
/// original).
const LAST_SORTING: Listing = Listing {
    order: false,
    criteria: 0,
};

/// Collect all known `NewGRF` preset names.
fn preset_list() -> Vec<Vec<u8>> {
    let mut presets = Vec::new();
    get_grf_preset_list(|name| presets.push(name.to_vec()));
    presets
}

/// `FillGrfidMap`: add all grf configs from `lst` into the map (keeping the first entry for a
/// given GRF ID, as `std::map::emplace` does).
fn fill_grfid_map(lst: &GRFConfigList) -> BTreeMap<u32, GrfConfigRef> {
    let mut map = BTreeMap::new();
    for &ptr in lst {
        if let Some(c) = GrfConfigRef::new(ptr) {
            let grfid = c.with(|cfg| cfg.ident.grfid);
            map.entry(grfid).or_insert(c);
        }
    }
    map
}

/// `NameSorter`: sort grfs by name, then version (wrapping signed difference), then MD5 sum.
fn name_sorter(a: GrfConfigRef, b: GrfConfigRef) -> bool {
    a.with(|a| {
        b.with(|b| {
            // Make a copy without control codes.
            let name_a = make_valid(config_name(a), StringValidationSettings::EMPTY);
            let name_b = make_valid(config_name(b), StringValidationSettings::EMPTY);
            // Sort by name (natural sorting).
            let i = str_natural_compare(&name_a, &name_b, true);
            if i != 0 {
                return i < 0;
            }

            let i = a.version.wrapping_sub(b.version).cast_signed();
            if i != 0 {
                return i < 0;
            }

            a.ident.md5sum < b.ident.md5sum
        })
    })
}

/// `TagNameFilter`: filter grfs by tags/name/filename/description.
fn tag_name_filter(a: GrfConfigRef, filter: &mut StringFilter) -> bool {
    a.with(|a| {
        filter.reset_state();
        filter.add_line(config_name(a));
        filter.add_line(&a.filename);
        if let Some(desc) = config_description(a) {
            filter.add_line(desc);
        }
        filter.get_state()
    })
}

/// Precomputed horizontal columns and vertical offsets for rows in `WID_NS_FILE_LIST`.
struct ActiveRowLayout {
    rtl: bool,
    step_height: u32,
    warning_w: i32,
    text_left: i32,
    text_right: i32,
    square_left: i32,
    warning_left: i32,
    square_offset_y: i32,
    warning_offset_y: i32,
    offset_y: i32,
}

impl ActiveRowLayout {
    /// Draw the status square, optional warning sign, and name for one active `NewGRF` row.
    fn draw_row(&self, cfg: &GRFConfig, top: i32, selected: bool) {
        draw_sprite(
            SPR_SQUARE,
            grf_palette(cfg),
            self.square_left,
            top.wrapping_add(self.square_offset_y),
            None,
            gui_zoom(),
        );
        if !cfg.errors.is_empty() {
            draw_sprite(
                SPR_WARNING_SIGN,
                PAL_NONE,
                self.warning_left,
                top.wrapping_add(self.warning_offset_y),
                None,
                gui_zoom(),
            );
        }
        let txtoffset = if cfg.errors.is_empty() {
            0
        } else {
            self.warning_w
        };
        let _ = draw_string(
            self.text_left
                .wrapping_add(if self.rtl { 0 } else { txtoffset }),
            self.text_right
                .wrapping_sub(if self.rtl { txtoffset } else { 0 }),
            top.wrapping_add(self.offset_y),
            config_name(cfg),
            TextStyle {
                colour: if selected {
                    TextColour::TC_WHITE
                } else {
                    TextColour::TC_ORANGE
                },
                align: StringAlignment::SA_LEFT,
                underline: false,
                fontsize: FontSize::FS_NORMAL,
            },
        );
    }
}

/// Draw the selection background or drag-over insertion marker for one active list row.
fn draw_active_row_highlight(
    br: Rect,
    tr: Rect,
    step_height: u32,
    selected: bool,
    row: i32,
    active_over: i32,
    active_sel_pos: i32,
) {
    if selected {
        gfx_fill_rect(
            Rect {
                left: br.left,
                top: tr.top,
                right: br.right,
                bottom: tr.top.wrapping_add_unsigned(step_height).wrapping_sub(1),
            },
            Fill::Opaque(PC_DARK_BLUE),
        );
    } else if row == active_over && active_sel_pos != active_over {
        let top = if active_sel_pos < 0 || active_over < active_sel_pos {
            tr.top.wrapping_add(1)
        } else {
            tr.top.wrapping_add_unsigned(step_height).wrapping_sub(2)
        };
        gfx_fill_rect(
            Rect {
                left: tr.left,
                top: top.wrapping_sub(1),
                right: tr.right,
                bottom: top.wrapping_add(1),
            },
            Fill::Opaque(PC_GREY),
        );
    }
}

/// `GetPalette`: pick the palette for the sprite of the grf to display.
fn grf_palette(c: &GRFConfig) -> PaletteID {
    // Pick a colour
    let mut pal = match c.status {
        GRFStatus::GCS_NOT_FOUND | GRFStatus::GCS_DISABLED => PALETTE_TO_RED,
        GRFStatus::GCS_ACTIVATED => PALETTE_TO_GREEN,
        _ => PALETTE_TO_BLUE,
    };

    // Do not show a "not-failure" colour when it actually failed to load
    if pal != PALETTE_TO_RED {
        if c.flags.test(GRFConfigFlag::Static) {
            pal = PALETTE_TO_GREY;
        } else if c.flags.test(GRFConfigFlag::Compatible) {
            pal = PALETTE_TO_ORANGE;
        }
    }

    pal
}

/// Show a simple info/error popup message with one summary string.
fn show_simple_error(wl: WarningLevel, string: StringID) {
    show_error_message(
        wl,
        ErrorMessageData {
            is_critical: wl == WarningLevel::WL_CRITICAL,
            summary_msg: get_encoded_string(string, &[]),
            detailed_msg: EncodedString::default(),
            extra_msg: EncodedString::default(),
            position: Point { x: 0, y: 0 },
            company: CompanyID::Invalid,
        },
    );
}

/// Close any child `NewGRFTextfile` window of `w` whose source config address satisfies
/// `should_close`. Compares addresses only, without dereferencing the config.
fn close_textfiles_matching(w: WindowRef, should_close: impl Fn(*const GRFConfig) -> bool) {
    let mut tft = TextfileType::TFT_CONTENT_BEGIN.to_underlying();
    while tft < TextfileType::TFT_CONTENT_END.to_underlying() {
        if let Some(child) = w.find_child_window_by_id(
            WindowClass::WC_TEXTFILE,
            WindowNumber::from_base(i32::from(tft)),
        ) && child
            .with_state(|tf: &TextfileWindow<NewGRFTextfile>| {
                should_close(tf.source().grf_config())
            })
            .unwrap_or(false)
        {
            child.close(0);
        }
        tft += 1;
    }
}

/// `NewGRFConfirmationCallback`: callback for the 'apply changes' confirmation window.
static NEWGRF_CONFIRMATION_CALLBACK: QueryCallback = QueryCallback(|w, confirmed| {
    if !confirmed {
        return;
    }

    close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
    w.close_child_windows(WindowClass::WC_TEXTFILE);

    gamelog_start_action(GamelogActionType::GLAT_GRF);
    let Some(orig_list) = w.with_state(|nw: &NewGRFWindow| {
        nw.actives.with(|actives| {
            // log GRF changes
            gamelog_grf_update(grfconfig(), &raw const actives.0);
            copy_grf_config_list(nw.orig_list, &raw const actives.0, false);
        });
        nw.orig_list
    }) else {
        not_reached();
    };
    reload_newgrf_data_from_gui();
    gamelog_stop_action();

    // Show new, updated list
    w.with_state(|nw: &NewGRFWindow| {
        let pos = nw.get_current_active_position();
        nw.actives.with_mut(|actives| {
            copy_grf_config_list(&raw mut actives.0, orig_list, false);
            if nw.active_sel.get().is_some() {
                // Set current selection from position
                let next = if pos < 0 || pos.cast_unsigned() as usize >= actives.0.len() {
                    actives.0.last().copied()
                } else {
                    Some(actives.0[pos.cast_unsigned() as usize])
                };
                nw.active_sel.set(next.and_then(GrfConfigRef::new));
            }
        });
        nw.avails.with_mut(GUIList::force_rebuild);
        nw.modified.set(false);
    });

    w.invalidate_data(0, true);

    re_init_all_windows(false);
    close_window_by_class(WindowClass::WC_BUILD_OBJECT, 0);
});

/// `NewGRFWindow`: window for showing `NewGRF` files.
pub(crate) struct NewGRFWindow {
    /// Available (non-active) grfs.
    avails: WindowCell<GUIList<GrfConfigRef>>,
    /// Whether the available list filter is enabled.
    filter_enabled: Cell<bool>,
    /// Currently selected available grf. `None` if none is selected.
    avail_sel: Cell<Option<GrfConfigRef>>,
    /// Index of `avail_sel` if existing, else `-1`.
    avail_pos: Cell<i32>,
    /// Filter for available grf.
    string_filter: WindowCell<StringFilter>,
    /// Filter editbox.
    filter_editbox: QueryString,

    /// List of known `NewGRF` presets.
    grf_presets: WindowCell<Vec<Vec<u8>>>,

    /// Temporary active grf list to which changes are made.
    actives: WindowCell<OwnedGRFConfigList>,
    /// Selected active grf item.
    active_sel: Cell<Option<GrfConfigRef>>,

    /// List of active grfs in the game. Used as initial value, may be updated by the window.
    orig_list: *mut GRFConfigList,
    /// Is the window editable?
    editable: bool,
    /// Are the grf-parameters shown in the info-panel?
    show_params: bool,
    /// On pressing 'apply changes' are grf changes applied immediately, or only list is updated.
    execute: bool,
    /// Selected preset or `-1` if none selected.
    preset: Cell<i32>,
    /// Active GRF item over which another one is dragged, `-1` if none, `-2` over available list.
    active_over: Cell<i32>,
    /// The list of active `NewGRF`s has been modified since the last time they got saved.
    modified: Cell<bool>,
}

impl NewGRFWindow {
    /// Whether the window is editable (read by [`super::display::NewGRFDisplay`]).
    pub(crate) const fn editable(&self) -> bool {
        self.editable
    }

    fn open(editable: bool, show_params: bool, exec_changes: bool, orig_list: *mut GRFConfigList) {
        let _ = new_window(
            &NEWGRF_DESC,
            |_| Self {
                avails: WindowCell::new(GUIList::new()),
                filter_enabled: Cell::new(false),
                avail_sel: Cell::new(None),
                avail_pos: Cell::new(-1),
                string_filter: WindowCell::new(StringFilter::new(None, true)),
                filter_editbox: QueryString::new(EDITBOX_MAX_SIZE, usize::from(u16::MAX)),
                grf_presets: WindowCell::new(Vec::new()),
                actives: WindowCell::new(OwnedGRFConfigList::new()),
                active_sel: Cell::new(None),
                orig_list,
                editable,
                show_params,
                execute: exec_changes,
                preset: Cell::new(-1),
                active_over: Cell::new(-1),
                modified: Cell::new(false),
            },
            |this, w| {
                this.actives.with_mut(|actives| {
                    copy_grf_config_list(&raw mut actives.0, orig_list, false);
                });
                this.grf_presets
                    .with_mut(|presets| *presets = preset_list());

                w.create_nested_tree();

                let _ = w.set_displayed_plane(WID_NS_SHOW_REMOVE, i32::from(!this.editable));
                let _ = w.set_displayed_plane(
                    WID_NS_SHOW_EDIT,
                    if this.editable {
                        0
                    } else if this.show_params {
                        1
                    } else {
                        SZSP_HORIZONTAL
                    },
                );
                let _ = w.set_displayed_plane(
                    WID_NS_SHOW_APPLY,
                    if this.editable && this.execute {
                        0
                    } else {
                        SZSP_VERTICAL
                    },
                );
                w.finish_init_nested(WindowNumber::from(
                    WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE,
                ));

                w.set_query_string(WID_NS_FILTER, |this: &Self| &this.filter_editbox);
                this.filter_editbox
                    .set_cancel_button(QueryString::ACTION_CLEAR);
                if editable {
                    w.set_focused_widget(WID_NS_FILTER);
                } else {
                    w.disable_widget(WID_NS_FILTER);
                }

                this.avails.with_mut(|avails| {
                    avails.set_listing(LAST_SORTING);
                    avails.force_rebuild();
                });
                this.filter_enabled.set(false);

                this.on_invalidate_data(
                    w,
                    i32::from(
                        GameOptionsInvalidationData::GOID_NEWGRF_CURRENT_LOADED.to_underlying(),
                    ),
                    true,
                );
            },
        );
    }

    /// `GetCurrentActivePosition`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "GetCurrentActivePosition returns the iterator distance as int"
    )]
    fn get_current_active_position(&self) -> i32 {
        let Some(sel) = self.active_sel.get() else {
            return -1;
        };
        self.actives.with(|actives| {
            actives
                .0
                .iter()
                .position(|&c| c == sel.as_ptr())
                .map_or(-1, |idx| idx as i32)
        })
    }

    /// `CanUpgradeCurrent`: test whether the currently active set of `NewGRF`s can be upgraded
    /// with the available `NewGRF`s.
    fn can_upgrade_current(&self) -> bool {
        let grfid_map = self.actives.with(|actives| fill_grfid_map(&actives.0));
        walk_grf_config_list(all_grfs(), |ptr| {
            let Some(a) = GrfConfigRef::new(ptr) else {
                return ControlFlow::Continue(());
            };
            let (grfid, version) = a.with(|a| (a.ident.grfid, a.version));
            if let Some(&active) = grfid_map.get(&grfid)
                && version > active.with(|c| c.version)
            {
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        })
        .is_some()
    }

    /// `UpgradeCurrent`: upgrade the currently active set of `NewGRF`s.
    fn upgrade_current(&self, w: WindowRef) {
        let mut grfid_map = self.actives.with(|actives| fill_grfid_map(&actives.0));

        let _ = walk_grf_config_list(all_grfs(), |ptr| {
            let Some(a) = GrfConfigRef::new(ptr) else {
                return ControlFlow::<()>::Continue(());
            };
            let (grfid, a_version) = a.with(|a| (a.ident.grfid, a.version));
            let Some(&old) = grfid_map.get(&grfid) else {
                return ControlFlow::Continue(());
            };
            let old_version = old.with(|c| c.version);
            if old_version >= a_version {
                return ControlFlow::Continue(());
            }

            let pos = self.actives.with(|actives| {
                let pos = actives.0.iter().position(|&c| c == old.as_ptr());
                native_assert!(pos.is_some());
                pos
            });
            let Some(pos) = pos else {
                return ControlFlow::Continue(());
            };

            if self.active_sel.get() == Some(old) {
                close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
                w.close_child_windows(WindowClass::WC_TEXTFILE);
                self.active_sel.set(None);
            }
            close_textfiles_matching(w, |cfg| cfg == old.as_const());

            let d_ptr = new_config(a.with(Clone::clone));
            let d = GrfConfigRef::new(d_ptr).expect("new_config returns non-null");
            if d.with(|d_cfg| d_cfg.is_compatible(old_version)) {
                old.with(|old_cfg| d.with_mut(|d_cfg| d_cfg.copy_params(old_cfg)));
            } else {
                d.with_mut(GRFConfig::set_parameter_defaults);
            }

            let replaced = self.actives.with_mut(|actives| {
                replace_grf_config(&raw mut actives.0, pos, d_ptr);
                actives.0[pos]
            });
            if let Some(entry) = grfid_map.get_mut(&grfid)
                && let Some(new_ref) = GrfConfigRef::new(replaced)
            {
                *entry = new_ref;
            }
            ControlFlow::Continue(())
        });
    }

    /// `UpdateScrollBars`: updates the scroll bars for the active and inactive `NewGRF` lists.
    fn update_scroll_bars(&self, w: WindowRef) {
        // Update scrollbars; reserve empty space for drag and drop handling.
        let count = self.actives.with(|actives| actives.0.len()) + 1;
        w.scrollbar(WID_NS_SCROLLBAR).set_count(count);

        let avail_pos = self.avail_pos.get();
        if avail_pos >= 0 {
            w.scrollbar(WID_NS_SCROLL2BAR).scroll_towards(avail_pos);
        }
    }

    /// `BuildAvailables`: rebuild, filter and sort the available `NewGRF` list when needed.
    fn build_availables(&self, w: WindowRef) {
        let need_rebuild = self.avails.with(GUIList::need_rebuild);
        if !need_rebuild {
            return;
        }

        let show_old = settings_client().gui.newgrf_show_old_versions.get();
        let count = self.avails.with_mut(|avails| {
            avails.rebuild_with(|items| {
                let _ = walk_grf_config_list(all_grfs(), |ptr| {
                    let Some(c) = GrfConfigRef::new(ptr) else {
                        return ControlFlow::<()>::Continue(());
                    };
                    let (grfid, md5sum, is_invalid) = c.with(|c| {
                        (
                            c.ident.grfid,
                            c.ident.md5sum,
                            c.flags.test(GRFConfigFlag::Invalid),
                        )
                    });
                    let in_actives = self.actives.with(|actives| {
                        actives.0.iter().any(|&gc| {
                            GrfConfigRef::new(gc).is_some_and(|gc| {
                                gc.with(|gc| gc.ident.has_grf_identifier(grfid, Some(&md5sum)))
                            })
                        })
                    });
                    if in_actives {
                        return ControlFlow::Continue(());
                    }

                    if show_old {
                        items.push(c);
                    } else {
                        let mode = if is_invalid {
                            FindGRFConfigMode::FGCM_NEWEST
                        } else {
                            FindGRFConfigMode::FGCM_NEWEST_VALID
                        };
                        let best = find_grf_config(grfid, mode, None, 0);
                        // Never triggers; FindGRFConfig returns either c, or a newer version of c.
                        native_assert!(!best.is_null());
                        if let Some(best) = GrfConfigRef::new(best.cast_mut()) {
                            let keep = best.with(|best| {
                                // If the best version is 0, then all NewGRF with this GRF ID have
                                // version 0, so for backward compatibility reasons we want to show
                                // them all. If we are the best version, then we definitely want to
                                // show that NewGRF!.
                                best.version == 0
                                    || best.ident.has_grf_identifier(grfid, Some(&md5sum))
                            });
                            if keep {
                                items.push(c);
                            }
                        }
                    }
                    ControlFlow::Continue(())
                });
            });
            if self.filter_enabled.get() {
                self.string_filter.with_mut(|filter| {
                    avails.filter(|&c| tag_name_filter(c, filter));
                });
            }
            avails.sort(|&a, &b| name_sorter(a, b));

            if let Some(avail_sel) = self.avail_sel.get() {
                let pos = find_index(avails, &avail_sel);
                self.avail_pos.set(pos);
                if pos == -1 {
                    self.avail_sel.set(None);
                }
            }
            avails.len()
        });

        // Update the scrollbar
        w.scrollbar(WID_NS_SCROLL2BAR).set_count(count);
    }

    /// `WID_NS_REMOVE` handler (also reached by double-click on `WID_NS_FILE_LIST` and drag to
    /// `WID_NS_AVAIL_LIST`).
    fn remove_selected_active(&self, w: WindowRef) {
        if self.active_sel.get().is_none() || !self.editable {
            return;
        }
        close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
        w.close_child_windows(WindowClass::WC_TEXTFILE);

        // Choose the next GRF file to be the selected file.
        let pos = self.get_current_active_position();
        if pos < 0 {
            return;
        }
        let pos = pos.cast_unsigned() as usize;

        let next_sel = self.actives.with_mut(|actives| {
            erase_grf_configs(&raw mut actives.0, pos, pos + 1);
            if actives.0.is_empty() {
                None
            } else if pos == actives.0.len() {
                actives.0.last().copied().and_then(GrfConfigRef::new)
            } else {
                GrfConfigRef::new(actives.0[pos])
            }
        });
        self.active_sel.set(next_sel);
        self.preset.set(-1);
        clear_available_selection(&self.avails, &self.avail_sel, &self.avail_pos);
        w.invalidate_data(
            i32::from(GameOptionsInvalidationData::GOID_NEWGRF_LIST_EDITED.to_underlying()),
            true,
        );
    }

    /// `AddGRFToActive`: insert the selected available GRF into the active list at `ins_pos`
    /// (`-1` appends). Returns true if the GRF was successfully added.
    fn add_grf_to_active(&self, w: WindowRef, ins_pos: i32) -> bool {
        let Some(avail_sel) = self.avail_sel.get() else {
            return false;
        };
        if !self.editable || avail_sel.with(|c| c.flags.test(GRFConfigFlag::Invalid)) {
            return false;
        }

        w.close_child_windows(WindowClass::WC_TEXTFILE);

        // Get number of non-static NewGRFs.
        let non_static_count = self.actives.with(|actives| {
            actives
                .0
                .iter()
                .filter(|&&gc| {
                    GrfConfigRef::new(gc)
                        .is_some_and(|gc| gc.with(|gc| !gc.flags.test(GRFConfigFlag::Static)))
                })
                .count()
        });
        if non_static_count >= NETWORK_MAX_GRF_COUNT as usize {
            show_simple_error(WarningLevel::WL_INFO, STR_NEWGRF_TOO_MANY_NEWGRFS);
            return false;
        }

        // Check for duplicate GRF ID.
        let grfid = avail_sel.with(|c| c.ident.grfid);
        let duplicate = self.actives.with(|actives| {
            actives.0.iter().any(|&gc| {
                GrfConfigRef::new(gc).is_some_and(|gc| gc.with(|gc| gc.ident.grfid == grfid))
            })
        });
        if duplicate {
            show_simple_error(WarningLevel::WL_INFO, STR_NEWGRF_DUPLICATE_GRFID);
            return false;
        }

        // Copy GRF details from scanned list.
        let cloned = new_config(avail_sel.with(Clone::clone));
        let inserted = self.actives.with_mut(|actives| {
            let entry = if ins_pos >= 0 && (ins_pos.cast_unsigned() as usize) < actives.0.len() {
                ins_pos.cast_unsigned() as usize
            } else {
                actives.0.len()
            };
            insert_grf_config(&raw mut actives.0, entry, cloned);
            actives.0[entry]
        });
        if let Some(inserted) = GrfConfigRef::new(inserted) {
            inserted.with_mut(GRFConfig::set_parameter_defaults);
        }

        // Select next (or previous, if last one) item in the list.
        self.avails.with_mut(|avails| {
            let mut new_pos = self.avail_pos.get().wrapping_add(1);
            if new_pos >= i32::try_from(avails.len()).unwrap_or(i32::MAX) {
                new_pos = self.avail_pos.get().wrapping_sub(1);
            }
            self.avail_pos.set(new_pos);
            if new_pos >= 0 {
                self.avail_sel
                    .set(Some(avails[new_pos.cast_unsigned() as usize]));
            }
            avails.force_rebuild();
        });

        w.invalidate_data(
            i32::from(GameOptionsInvalidationData::GOID_NEWGRF_LIST_EDITED.to_underlying()),
            true,
        );
        true
    }

    /// Draw the active `NewGRF` list (`WID_NS_FILE_LIST`).
    fn draw_active_list(&self, w: WindowRef, r: Rect) {
        let dims = widget_dimensions();
        let br = r.shrink(dims.bevel);
        gfx_fill_rect(br, Fill::Opaque(PC_BLACK));

        let mut tr = r.shrink(dims.framerect);
        let step_height = w.core_widget(WID_NS_FILE_LIST).resize_y();
        let (square, _) = get_sprite_size(SPR_SQUARE, gui_zoom());
        let (warning, _) = get_sprite_size(SPR_WARNING_SIGN, gui_zoom());
        let square_offset_y = (step_height.wrapping_sub(square.height) / 2).cast_signed();
        let warning_offset_y = (step_height.wrapping_sub(warning.height) / 2).cast_signed();
        let offset_y = (step_height.wrapping_sub(get_height(FontSize::FS_NORMAL).cast_unsigned())
            / 2)
        .cast_signed();

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let square_w = square.width.cast_signed();
        let warning_w = warning.width.cast_signed();
        let (text_left, text_right, square_left, warning_left) = if rtl {
            (
                tr.left,
                tr.right.wrapping_sub(square_w).wrapping_sub(13),
                tr.right.wrapping_sub(square_w).wrapping_sub(3),
                tr.right
                    .wrapping_sub(square_w)
                    .wrapping_sub(warning_w)
                    .wrapping_sub(8),
            )
        } else {
            (
                tr.left.wrapping_add(square_w).wrapping_add(13),
                tr.right,
                tr.left.wrapping_add(3),
                tr.left.wrapping_add(square_w).wrapping_add(8),
            )
        };

        let layout = ActiveRowLayout {
            rtl,
            step_height,
            warning_w,
            text_left,
            text_right,
            square_left,
            warning_left,
            square_offset_y,
            warning_offset_y,
            offset_y,
        };

        let vscroll = w.scrollbar(WID_NS_SCROLLBAR);
        let active_sel = self.active_sel.get();
        let active_over = self.active_over.get();
        let active_sel_pos = self.get_current_active_position();

        let mut i = 0_i32;
        self.actives.with(|actives| {
            for &ptr in &actives.0 {
                if vscroll.is_visible(i)
                    && let Some(c) = GrfConfigRef::new(ptr)
                {
                    let h = active_sel == Some(c);
                    draw_active_row_highlight(
                        br,
                        tr,
                        layout.step_height,
                        h,
                        i,
                        active_over,
                        active_sel_pos,
                    );
                    c.with(|cfg| layout.draw_row(cfg, tr.top, h));
                    tr.top = tr.top.wrapping_add_unsigned(layout.step_height);
                }
                i = i.wrapping_add(1);
            }
        });
        // Highlight is after the last GRF entry.
        if i == active_over && vscroll.is_visible(i) {
            gfx_fill_rect(
                Rect {
                    left: tr.left,
                    top: tr.top,
                    right: tr.right,
                    bottom: tr.top.wrapping_add(2),
                },
                Fill::Opaque(PC_GREY),
            );
        }
    }

    /// Draw the available `NewGRF` list (`WID_NS_AVAIL_LIST`).
    fn draw_avail_list(&self, w: WindowRef, r: Rect) {
        let dims = widget_dimensions();
        let br = r.shrink(dims.bevel);
        gfx_fill_rect(
            br,
            Fill::Opaque(if self.active_over.get() == -2 {
                PC_DARK_GREY
            } else {
                PC_BLACK
            }),
        );

        let mut tr = r.shrink(dims.framerect);
        let step_height = w.core_widget(WID_NS_AVAIL_LIST).resize_y();
        let offset_y = (step_height.wrapping_sub(get_height(FontSize::FS_NORMAL).cast_unsigned())
            / 2)
        .cast_signed();

        let vscroll2 = w.scrollbar(WID_NS_SCROLL2BAR);
        let avail_sel = self.avail_sel.get();
        self.avails.with(|avails| {
            for &c in &avails[vscroll2.visible_range(avails.len())] {
                let h = avail_sel == Some(c);
                if h {
                    gfx_fill_rect(
                        Rect {
                            left: br.left,
                            top: tr.top,
                            right: br.right,
                            bottom: tr.top.wrapping_add_unsigned(step_height).wrapping_sub(1),
                        },
                        Fill::Opaque(PC_DARK_BLUE),
                    );
                }
                c.with(|cfg| {
                    let _ = draw_string(
                        tr.left,
                        tr.right,
                        tr.top.wrapping_add(offset_y),
                        config_name(cfg),
                        TextStyle {
                            colour: if h {
                                TextColour::TC_WHITE
                            } else {
                                TextColour::TC_SILVER
                            },
                            align: StringAlignment::SA_LEFT,
                            underline: false,
                            fontsize: FontSize::FS_NORMAL,
                        },
                    );
                });
                tr.top = tr.top.wrapping_add_unsigned(step_height);
            }
        });
    }

    /// Open the preset selection dropdown (`WID_NS_PRESET_LIST`).
    fn on_click_preset_list(&self, w: WindowRef) {
        let list = self.grf_presets.with(|presets| {
            let mut list = DropDownList::new();
            // Add 'None' option for clearing list
            list.push(make_drop_down_list_string_item(
                get_string(STR_NONE, []),
                -1,
                false,
                false,
            ));
            for (i, preset) in presets.iter().enumerate() {
                list.push(make_drop_down_list_string_item(
                    preset.clone(),
                    i32::try_from(i).unwrap_or(i32::MAX),
                    false,
                    false,
                ));
            }
            list
        });

        // Remove the parameter query window
        w.close_child_windows(WindowClass::WC_QUERY_STRING);
        show_drop_down_list(
            w,
            list,
            self.preset.get(),
            WID_NS_PRESET_LIST,
            0,
            DropDownOptions::EMPTY,
        );
    }

    /// Move the selected active `NewGRF` up (`up == true`) or down (`up == false`).
    fn on_click_move_active(&self, w: WindowRef, up: bool) {
        if self.active_sel.get().is_none() || !self.editable {
            return;
        }
        let pos = self.get_current_active_position();
        if up {
            if pos <= 0 {
                return;
            }
            let idx = pos.cast_unsigned() as usize;
            self.actives
                .with_mut(|actives| actives.0.swap(idx - 1, idx));
            w.scrollbar(WID_NS_SCROLLBAR).scroll_towards(pos - 1);
        } else {
            if pos == -1 {
                return;
            }
            let idx = pos.cast_unsigned() as usize;
            let moved = self.actives.with_mut(|actives| {
                if idx + 1 >= actives.0.len() {
                    false
                } else {
                    actives.0.swap(idx, idx + 1);
                    true
                }
            });
            if !moved {
                return;
            }
            w.scrollbar(WID_NS_SCROLLBAR).scroll_towards(pos + 1);
        }
        self.preset.set(-1);
        w.invalidate_data(
            i32::from(GameOptionsInvalidationData::GOID_NEWGRF_LIST_EDITED.to_underlying()),
            true,
        );
    }

    /// Handle a click in the active `NewGRF` list (`WID_NS_FILE_LIST`).
    fn on_click_active_list(&self, w: WindowRef, pt: Point, click_count: i32) {
        reset_object_to_place();

        let old_sel = self.active_sel.get();
        let row = w.scrollbar(WID_NS_SCROLLBAR).get_scrolled_row_from_widget(
            pt.y,
            w,
            WID_NS_FILE_LIST,
            i32::from(widget_dimensions().framerect.top),
            -1,
        );
        let new_sel = self.actives.with(|actives| {
            let idx = row.cast_unsigned() as usize;
            if idx < actives.0.len() {
                GrfConfigRef::new(actives.0[idx])
            } else {
                None
            }
        });
        self.active_sel.set(new_sel);
        if new_sel != old_sel {
            close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
            w.close_child_windows(WindowClass::WC_TEXTFILE);
        }
        self.avail_sel.set(None);
        self.avail_pos.set(-1);

        w.invalidate_data(0, true);
        if click_count == 1 {
            if self.editable && self.active_sel.get().is_some() {
                set_object_to_place_wnd(SPR_CURSOR_MOUSE, PAL_NONE, HighLightStyle::HT_DRAG, w);
            }
            return;
        }
        // With double click, continue to remove
        self.remove_selected_active(w);
    }

    /// Handle a click in the available `NewGRF` list (`WID_NS_AVAIL_LIST`).
    fn on_click_avail_list(&self, w: WindowRef, pt: Point, click_count: i32) {
        reset_object_to_place();

        let picked = self.avails.with(|avails| {
            let place = w.scrollbar(WID_NS_SCROLL2BAR).scrolled_item(
                avails.len(),
                pt.y,
                w,
                WID_NS_AVAIL_LIST,
                i32::from(widget_dimensions().framerect.top),
                -1,
            );
            place.map(|place| (place, avails[place]))
        });
        self.active_sel.set(None);
        close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
        if let Some((place, item)) = picked {
            if self.avail_sel.get() != Some(item) {
                w.close_child_windows(WindowClass::WC_TEXTFILE);
            }
            self.avail_sel.set(Some(item));
            self.avail_pos.set(i32::try_from(place).unwrap_or(i32::MAX));
        }
        w.invalidate_data(0, true);
        if click_count == 1 {
            if self.editable
                && let Some(sel) = self.avail_sel.get()
                && !sel.with(|c| c.flags.test(GRFConfigFlag::Invalid))
            {
                set_object_to_place_wnd(SPR_CURSOR_MOUSE, PAL_NONE, HighLightStyle::HT_DRAG, w);
            }
            return;
        }
        // With double click, continue to add
        self.add_grf_to_active(w, -1);
    }

    /// Close any child textfile window backed by `_all_grfs` and drop stale available-list
    /// pointers before `_all_grfs` is freed. Preserves the numeric `avail_pos` so that
    /// `GOID_NEWGRF_RESCANNED` -> `update_scroll_bars` restores the same viewport position as the
    /// original before `on_newgrfs_scanned` resets it.
    fn retire_available_configs(&self, w: WindowRef) {
        close_textfiles_matching(w, |cfg| {
            !self
                .actives
                .with(|actives| actives.0.iter().any(|&c| c.cast_const() == cfg))
        });
        retire_available_pointers(&self.avails, &self.avail_sel);
    }

    /// Retire freed `_all_grfs` references and replace newly found entries after a `NewGRF` scan.
    fn handle_rescanned(&self, w: WindowRef) {
        self.retire_available_configs(w);

        // Search the list for items that are now found and mark them as such.
        let count = self.actives.with(|actives| actives.0.len());
        for i in 0..count {
            let Some(c) = self.actives.with(|actives| GrfConfigRef::new(actives.0[i])) else {
                continue;
            };
            let search = c.with(|cfg| {
                let compatible = cfg.flags.test(GRFConfigFlag::Compatible);
                if cfg.status != GRFStatus::GCS_NOT_FOUND && !compatible {
                    return None;
                }
                let md5 = if compatible {
                    cfg.original_md5sum
                } else {
                    cfg.ident.md5sum
                };
                Some((cfg.ident.grfid, md5))
            });
            let Some((grfid, md5)) = search else {
                continue;
            };

            let f = find_grf_config(grfid, FindGRFConfigMode::FGCM_EXACT, Some(&md5), 0);
            let Some(f) = GrfConfigRef::new(f.cast_mut()) else {
                continue;
            };
            if f.with(|f| f.flags.test(GRFConfigFlag::Invalid)) {
                continue;
            }

            if self.active_sel.get() == Some(c) {
                close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
                w.close_child_windows(WindowClass::WC_TEXTFILE);
                self.active_sel.set(None);
            }
            close_textfiles_matching(w, |cfg| cfg == c.as_const());

            let replacement = new_config(f.with(Clone::clone));
            self.actives.with_mut(|actives| {
                replace_grf_config(&raw mut actives.0, i, replacement);
            });
        }

        self.modified.set(false);
        self.update_scroll_bars(w);
        // Clear the saved numeric position once `update_scroll_bars` has consumed it, so a
        // callbackless scan (console `rescan_newgrf` or content download) cannot leave a stale
        // `avail_pos` behind for `on_key_press` when the list is later filtered empty.
        self.avail_pos.set(-1);
    }

    /// Update disabled states and download button captions after invalidation.
    fn update_widget_states(&self, w: WindowRef) {
        let gui = &settings_client().gui;
        w.set_widget_disabled_state(
            WID_NS_APPLY_CHANGES,
            !((self.editable && self.modified.get()) || gui.newgrf_developer_tools.get()),
        );
        w.set_widget_disabled_state(WID_NS_PRESET_LIST, !self.editable);
        w.set_widget_disabled_state(WID_NS_TOGGLE_PALETTE, !self.editable);

        let add_disabled = !self.editable
            || self
                .avail_sel
                .get()
                .is_none_or(|c| c.with(|cfg| cfg.flags.test(GRFConfigFlag::Invalid)));
        w.set_widget_disabled_state(WID_NS_ADD, add_disabled);

        let actives_empty = self.actives.with(|actives| actives.0.is_empty());
        w.set_widget_disabled_state(
            WID_NS_UPGRADE,
            !self.editable || actives_empty || !self.can_upgrade_current(),
        );

        let active_sel = self.active_sel.get();
        let disable_all = active_sel.is_none() || !self.editable;
        w.set_widget_disabled_state(WID_NS_REMOVE, disable_all);
        w.set_widget_disabled_state(WID_NS_MOVE_UP, disable_all);
        w.set_widget_disabled_state(WID_NS_MOVE_DOWN, disable_all);

        let selected_config = self.avail_sel.get().or(active_sel);
        let mut tft = TextfileType::TFT_CONTENT_BEGIN.to_underlying();
        while tft < TextfileType::TFT_CONTENT_END.to_underlying() {
            let file_type = TextfileType::from_underlying(tft);
            let disabled =
                selected_config.is_none_or(|c| c.with(|cfg| cfg.get_textfile(file_type).is_none()));
            w.set_widget_disabled_state(WID_NS_NEWGRF_TEXTFILE + i32::from(tft), disabled);
            tft += 1;
        }
        let no_url = selected_config.is_none_or(|c| c.with(|cfg| config_url(cfg).is_none()));
        w.set_widget_disabled_state(WID_NS_OPEN_URL, no_url);

        let params_disabled =
            !self.show_params || active_sel.is_none_or(|c| c.with(|cfg| cfg.num_valid_params == 0));
        w.set_widget_disabled_state(WID_NS_SET_PARAMETERS, params_disabled);
        w.set_widget_disabled_state(WID_NS_VIEW_PARAMETERS, params_disabled);

        let dev_tools = gui.newgrf_developer_tools.get() || gui.scenario_developer.get();
        let toggle_palette_disabled = disable_all
            || (!dev_tools
                && selected_config.is_some_and(|c| {
                    c.with(|cfg| {
                        (cfg.palette & GRFPalette::GRFP_GRF_MASK.to_underlying())
                            != GRFPalette::GRFP_GRF_UNSET.to_underlying()
                    })
                }));
        w.set_widget_disabled_state(WID_NS_TOGGLE_PALETTE, toggle_palette_disabled);

        if !disable_all {
            // All widgets are now enabled, so disable widgets we can't use
            let (is_first, is_last) = self.actives.with(|actives| {
                let ptr = active_sel.map(GrfConfigRef::as_ptr);
                (
                    actives.0.first().copied() == ptr,
                    actives.0.last().copied() == ptr,
                )
            });
            if is_first {
                w.disable_widget(WID_NS_MOVE_UP);
            }
            if is_last {
                w.disable_widget(WID_NS_MOVE_DOWN);
            }
        }

        w.set_widget_disabled_state(WID_NS_PRESET_DELETE, self.preset.get() == -1);
    }

    /// Delete the currently selected preset (`WID_NS_PRESET_DELETE`).
    fn on_click_preset_delete(&self, w: WindowRef) {
        let preset = self.preset.get();
        if preset == -1 {
            return;
        }
        let name = self
            .grf_presets
            .with(|presets| presets[preset.cast_unsigned() as usize].clone());
        delete_grf_preset_from_config(&name);
        self.grf_presets
            .with_mut(|presets| *presets = preset_list());
        self.preset.set(-1);
        w.invalidate_data(0, true);
        // Remove the parameter query window
        w.close_child_windows(WindowClass::WC_QUERY_STRING);
    }

    /// Open the save preset dialog (`WID_NS_PRESET_SAVE`).
    fn on_click_preset_save(&self) {
        let initial = self.grf_presets.with(|presets| {
            let preset = self.preset.get();
            if preset == -1 {
                Vec::new()
            } else {
                presets[preset.cast_unsigned() as usize].clone()
            }
        });
        show_save_preset_window(&initial);
    }

    /// Open the selected `NewGRF`'s URL in the browser (`WID_NS_OPEN_URL`).
    fn on_click_open_url(&self) {
        let selected = self.avail_sel.get().or_else(|| self.active_sel.get());
        if let Some(c) = selected {
            let url = c.with(|cfg| config_url(cfg).map(<[u8]>::to_vec));
            if let Some(url) = url {
                open_browser(&url);
            }
        }
    }

    /// `OnNewGRFsScanned`: callback invoked after a requested scan finishes.
    fn on_newgrfs_scanned(&self, w: WindowRef) {
        if self.active_sel.get().is_none() {
            w.close_child_windows(WindowClass::WC_TEXTFILE);
        }
        clear_available_selection(&self.avails, &self.avail_sel, &self.avail_pos);
        // Remove the parameter query window
        w.close_child_windows(WindowClass::WC_QUERY_STRING);
    }
}

impl WindowHandler for NewGRFWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
        close_window_by_class(WindowClass::WC_SAVE_PRESET, 0);

        if self.editable && self.modified.get() && !self.execute && !exit_game() {
            self.actives.with(|actives| {
                copy_grf_config_list(self.orig_list, &raw const actives.0, true);
            });
            reset_grf_config(false);
            reload_newgrf_data_from_gui();
        }

        w.base_close();
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let char_height = get_height(FontSize::FS_NORMAL).cast_unsigned();
        let padding = size.padding;
        match widget {
            WID_NS_FILE_LIST => {
                let d = maxdim(
                    get_scaled_sprite_size(SPR_SQUARE),
                    get_scaled_sprite_size(SPR_WARNING_SIGN),
                );
                let step = d.height.wrapping_add(2).max(char_height);
                size.fill.height = step;
                size.resize.height = step;
                size.size.height = size
                    .size
                    .height
                    .max(padding.height.wrapping_add(6_u32.wrapping_mul(step)));
            }

            WID_NS_AVAIL_LIST => {
                let d = maxdim(
                    get_scaled_sprite_size(SPR_SQUARE),
                    get_scaled_sprite_size(SPR_WARNING_SIGN),
                );
                let step = d.height.wrapping_add(2).max(char_height);
                size.fill.height = step;
                size.resize.height = step;
                size.size.height = size
                    .size
                    .height
                    .max(padding.height.wrapping_add(8_u32.wrapping_mul(step)));
            }

            WID_NS_NEWGRF_INFO_TITLE => {
                let dims = widget_dimensions();
                let dim = get_string_bounding_box(
                    &get_string(STR_NEWGRF_SETTINGS_INFO_TITLE, []),
                    FontSize::FS_NORMAL,
                );
                size.size.height = size
                    .size
                    .height
                    .max(dim.height.wrapping_add(dims.frametext.vertical()));
                size.size.width = size
                    .size
                    .width
                    .max(dim.width.wrapping_add(dims.frametext.horizontal()));
            }

            WID_NS_NEWGRF_INFO => {
                let dims = widget_dimensions();
                size.size.height = size.size.height.max(
                    dims.framerect
                        .vertical()
                        .wrapping_add(10_u32.wrapping_mul(char_height)),
                );
            }

            WID_NS_PRESET_LIST => {
                let mut d =
                    get_string_bounding_box(&get_string(STR_NUM_CUSTOM, []), FontSize::FS_NORMAL);
                self.grf_presets.with(|presets| {
                    for preset in presets {
                        let text =
                            get_string(STR_JUST_RAW_STRING, [StringParameterData::String(preset)]);
                        d = maxdim(d, get_string_bounding_box(&text, FontSize::FS_NORMAL));
                    }
                });
                d.width = d.width.wrapping_add(padding.width);
                size.size = maxdim(d, size.size);
            }

            WID_NS_CONTENT_DOWNLOAD | WID_NS_CONTENT_DOWNLOAD2 => {
                let d = get_string_bounding_box(
                    &get_string(STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_BUTTON, []),
                    FontSize::FS_NORMAL,
                );
                let mut d = maxdim(
                    d,
                    get_string_bounding_box(
                        &get_string(STR_INTRO_ONLINE_CONTENT, []),
                        FontSize::FS_NORMAL,
                    ),
                );
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = d;
            }

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        let pad = widget_dimensions().framerect.vertical().cast_signed();
        w.scrollbar(WID_NS_SCROLLBAR)
            .set_capacity_from_widget(w, WID_NS_FILE_LIST, pad);
        w.scrollbar(WID_NS_SCROLL2BAR)
            .set_capacity_from_widget(w, WID_NS_AVAIL_LIST, pad);
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_NS_PRESET_LIST => {
                let preset = self.preset.get();
                if preset == -1 {
                    get_string(STR_NUM_CUSTOM, [])
                } else {
                    self.grf_presets
                        .with(|presets| presets[preset.cast_unsigned() as usize].clone())
                }
            }
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        let dims = widget_dimensions();
        match widget {
            WID_NS_FILE_LIST => self.draw_active_list(w, r),
            WID_NS_AVAIL_LIST => self.draw_avail_list(w, r),

            WID_NS_NEWGRF_INFO_TITLE => {
                // Create the nice darker rectangle at the details top.
                gfx_fill_rect(
                    r.shrink(dims.bevel),
                    Fill::Opaque(get_colour_gradient(
                        Colours::COLOUR_MAUVE,
                        ColourShade::SHADE_NORMAL,
                    )),
                );
                let _ = draw_string(
                    r.left,
                    r.right,
                    centre_bounds(r.top, r.bottom, get_height(FontSize::FS_NORMAL)),
                    &get_string(STR_NEWGRF_SETTINGS_INFO_TITLE, []),
                    TextStyle {
                        colour: TextColour::TC_FROMSTRING,
                        align: StringAlignment::SA_HOR_CENTER,
                        underline: false,
                        fontsize: FontSize::FS_NORMAL,
                    },
                );
            }

            WID_NS_NEWGRF_INFO => {
                let selected = self.active_sel.get().or_else(|| self.avail_sel.get());
                if let Some(selected) = selected {
                    selected.with(|cfg| show_newgrf_info(cfg, r, self.show_params));
                }
            }

            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        let tft_end =
            WID_NS_NEWGRF_TEXTFILE + i32::from(TextfileType::TFT_CONTENT_END.to_underlying());
        if (WID_NS_NEWGRF_TEXTFILE..tft_end).contains(&widget) {
            let Some(selected) = self.active_sel.get().or_else(|| self.avail_sel.get()) else {
                return;
            };
            let tft = TextfileType::from_underlying(
                u8::try_from(widget - WID_NS_NEWGRF_TEXTFILE).expect("within TFT_CONTENT_END"),
            );
            show_newgrf_textfile_window(w, tft, selected.as_const());
            return;
        }

        match widget {
            WID_NS_PRESET_LIST => self.on_click_preset_list(w),
            WID_NS_OPEN_URL => self.on_click_open_url(),
            WID_NS_PRESET_SAVE => self.on_click_preset_save(),
            WID_NS_PRESET_DELETE => self.on_click_preset_delete(w),

            // Move GRF up / down
            WID_NS_MOVE_UP => self.on_click_move_active(w, true),
            WID_NS_MOVE_DOWN => self.on_click_move_active(w, false),

            // Select an active GRF.
            WID_NS_FILE_LIST => self.on_click_active_list(w, pt, click_count),

            // Remove GRF
            WID_NS_REMOVE => self.remove_selected_active(w),

            // Upgrade GRF.
            WID_NS_UPGRADE => {
                if !self.editable || self.actives.with(|actives| actives.0.is_empty()) {
                    return;
                }
                self.upgrade_current(w);
                w.invalidate_data(
                    i32::from(GameOptionsInvalidationData::GOID_NEWGRF_LIST_EDITED.to_underlying()),
                    true,
                );
            }

            // Select a non-active GRF.
            WID_NS_AVAIL_LIST => self.on_click_avail_list(w, pt, click_count),

            WID_NS_ADD => {
                self.add_grf_to_active(w, -1);
            }

            // Apply changes made to GRF list
            WID_NS_APPLY_CHANGES => {
                if !self.editable {
                    return;
                }

                show_query(
                    get_encoded_string(STR_NEWGRF_POPUP_CAUTION_CAPTION, &[]),
                    get_encoded_string(STR_NEWGRF_CONFIRMATION_TEXT, &[]),
                    Some(w),
                    Some(QueryCallbackProc::Rust(&NEWGRF_CONFIRMATION_CALLBACK)),
                    false,
                );

                // Remove the parameter query window
                w.close_child_windows(WindowClass::WC_QUERY_STRING);
            }

            // Edit parameters
            WID_NS_VIEW_PARAMETERS | WID_NS_SET_PARAMETERS => {
                let Some(sel) = self.active_sel.get() else {
                    return;
                };
                if !self.show_params || sel.with(|c| c.num_valid_params == 0) {
                    return;
                }

                open_grf_parameter_window(false, sel, self.editable);
                w.invalidate_data(
                    i32::from(
                        GameOptionsInvalidationData::GOID_NEWGRF_CHANGES_MADE.to_underlying(),
                    ),
                    true,
                );
            }

            WID_NS_TOGGLE_PALETTE => {
                if let Some(sel) = self.active_sel.get()
                    && self.editable
                {
                    sel.with_mut(|c| c.palette ^= GRFPalette::GRFP_USE_MASK.to_underlying());
                    w.set_dirty();
                    w.invalidate_data(
                        i32::from(
                            GameOptionsInvalidationData::GOID_NEWGRF_CHANGES_MADE.to_underlying(),
                        ),
                        true,
                    );
                }
            }

            WID_NS_CONTENT_DOWNLOAD | WID_NS_CONTENT_DOWNLOAD2 => {
                if network_available() {
                    // Remove the parameter query window
                    w.close_child_windows(WindowClass::WC_QUERY_STRING);

                    // Copy pointer to avoid holding `self.actives` borrow across opening a window.
                    let actives_ptr = self.actives.with(|actives| &raw const actives.0);
                    show_missing_content_window(actives_ptr);
                } else {
                    show_simple_error(WarningLevel::WL_ERROR, STR_NETWORK_ERROR_NOTAVAILABLE);
                }
            }

            WID_NS_RESCAN_FILES | WID_NS_RESCAN_FILES2 => {
                let _ = request_newgrf_scan_with(|| {
                    if let Some(w) = find_window_by_id(
                        WindowClass::WC_GAME_OPTIONS,
                        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE),
                    ) {
                        w.with_state(|this: &Self| this.on_newgrfs_scanned(w));
                    }
                });
            }

            _ => {}
        }
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if widget != WID_NS_PRESET_LIST || !self.editable {
            return;
        }

        self.actives.with_mut(|actives| {
            clear_grf_config_list(&raw mut actives.0);
        });
        self.preset.set(index);

        if index != -1 {
            let name = self
                .grf_presets
                .with(|presets| presets[index.cast_unsigned() as usize].clone());
            let mut loaded = load_grf_preset_from_config(&name);
            self.actives.with_mut(|actives| {
                move_grf_config_list(&mut actives.0, &mut loaded);
            });
        }
        self.avails.with_mut(GUIList::force_rebuild);

        reset_object_to_place();
        close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
        w.close_child_windows(WindowClass::WC_TEXTFILE);
        self.active_sel.set(None);
        w.invalidate_data(
            i32::from(GameOptionsInvalidationData::GOID_NEWGRF_CHANGES_MADE.to_underlying()),
            true,
        );
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else {
            return;
        };

        self.actives.with(|actives| {
            save_grf_preset_to_config(str, &raw const actives.0);
        });
        self.grf_presets.with_mut(|presets| {
            *presets = preset_list();
            // Switch to this preset
            for (i, preset) in presets.iter().enumerate() {
                if preset.as_slice() == str {
                    self.preset.set(i32::try_from(i).unwrap_or(i32::MAX));
                    break;
                }
            }
        });

        w.invalidate_data(0, true);
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        let goid = u8::try_from(data)
            .ok()
            .map(GameOptionsInvalidationData::from_underlying);
        match goid {
            Some(GameOptionsInvalidationData::GOID_NEWGRF_RESCANNED) => {
                self.handle_rescanned(w);
            }

            Some(GameOptionsInvalidationData::GOID_NEWGRF_CURRENT_LOADED) => {
                self.modified.set(false);
                self.update_scroll_bars(w);
            }

            Some(GameOptionsInvalidationData::GOID_NEWGRF_LIST_EDITED) => {
                self.preset.set(-1);
                self.update_scroll_bars(w);
                // Changes have been made to the list of active NewGRFs
                self.modified.set(true);
            }

            Some(GameOptionsInvalidationData::GOID_NEWGRF_CHANGES_MADE) => {
                self.update_scroll_bars(w);
                // Changes have been made to the list of active NewGRFs
                self.modified.set(true);
            }

            _ => {
                // Nothing important to do
            }
        }

        self.build_availables(w);
        self.update_widget_states(w);

        let (has_missing, has_compatible) = self.actives.with(|actives| {
            let mut missing = false;
            let mut compatible = false;
            for &ptr in &actives.0 {
                if let Some(c) = GrfConfigRef::new(ptr) {
                    c.with(|cfg| {
                        missing |= cfg.status == GRFStatus::GCS_NOT_FOUND;
                        compatible |= cfg.flags.test(GRFConfigFlag::Compatible);
                    });
                }
            }
            (missing, compatible)
        });

        let (text, tool_tip) = if has_missing || has_compatible {
            (
                STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_BUTTON,
                STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_TOOLTIP,
            )
        } else {
            (STR_INTRO_ONLINE_CONTENT, STR_INTRO_TOOLTIP_ONLINE_CONTENT)
        };
        for wid in [WID_NS_CONTENT_DOWNLOAD, WID_NS_CONTENT_DOWNLOAD2] {
            let nwi = w.core_widget(wid);
            nwi.set_string(text);
            nwi.set_tool_tip(tool_tip);
        }

        w.set_widget_disabled_state(WID_NS_PRESET_SAVE, has_missing);
    }

    fn on_key_press(&self, w: WindowRef, _key: u32, keycode: u16) -> EventState {
        if !self.editable {
            return EventState::ES_NOT_HANDLED;
        }

        let mut pos = self.avail_pos.get();
        let vscroll2 = w.scrollbar(WID_NS_SCROLL2BAR);
        if vscroll2
            .update_list_position_on_key_press(&mut pos, WindowKeyCodes::from_underlying(keycode))
            == EventState::ES_NOT_HANDLED
        {
            return EventState::ES_NOT_HANDLED;
        }
        if pos >= 0 {
            let Some(item) = available_at(&self.avails, pos) else {
                // `before_newgrf_scan` cleared `avails` while preserving `vscroll2`'s count and
                // `avail_pos` for `GOID_NEWGRF_RESCANNED`; ignore mid-scan arrow navigation until
                // the scan finishes.
                return EventState::ES_HANDLED;
            };
            self.avail_pos.set(pos);
            self.active_sel.set(None);
            close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
            if self.avail_sel.get() != Some(item) {
                w.close_child_windows(WindowClass::WC_TEXTFILE);
            }
            self.avail_sel.set(Some(item));
            vscroll2.scroll_towards(pos);
            w.invalidate_data(0, true);
        } else {
            self.avail_pos.set(pos);
        }

        EventState::ES_HANDLED
    }

    fn on_editbox_changed(&self, w: WindowRef, widget: WidgetID) {
        if !self.editable {
            return;
        }

        if widget == WID_NS_FILTER {
            let is_empty = self.string_filter.with_mut(|filter| {
                self.filter_editbox.set_filter_term_of(filter);
                filter.is_empty()
            });
            self.filter_enabled.set(!is_empty);
            self.avails.with_mut(GUIList::force_rebuild);
            w.invalidate_data(0, true);
        }
    }

    fn on_drag_drop(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        if !self.editable {
            return;
        }

        let top_pad = i32::from(widget_dimensions().framerect.top);
        if widget == WID_NS_FILE_LIST {
            let vscroll = w.scrollbar(WID_NS_SCROLLBAR);
            if self.active_sel.get().is_some() {
                let from_pos = self.get_current_active_position();

                // Gets the drag-and-drop destination offset. Ignore the last dummy line.
                let mut to_pos = vscroll
                    .get_scrolled_row_from_widget(pt.y, w, WID_NS_FILE_LIST, top_pad, -1)
                    .min(vscroll.count().wrapping_sub(2));
                if to_pos != from_pos {
                    // Don't move NewGRF file over itself.
                    if to_pos > from_pos {
                        to_pos += 1;
                    }

                    let from = from_pos.cast_unsigned() as usize;
                    let to = to_pos.cast_unsigned() as usize;
                    self.actives.with_mut(|actives| {
                        slide(&mut actives.0, from, from + 1, to);
                    });

                    vscroll.scroll_towards(to_pos);
                    self.preset.set(-1);
                    w.invalidate_data(
                        i32::from(
                            GameOptionsInvalidationData::GOID_NEWGRF_LIST_EDITED.to_underlying(),
                        ),
                        true,
                    );
                }
            } else if self.avail_sel.get().is_some() {
                let to_pos = vscroll
                    .get_scrolled_row_from_widget(pt.y, w, WID_NS_FILE_LIST, top_pad, -1)
                    .min(vscroll.count().wrapping_sub(1));
                self.add_grf_to_active(w, to_pos);
                w.invalidate_data(
                    i32::from(GameOptionsInvalidationData::GOID_NEWGRF_LIST_EDITED.to_underlying()),
                    true,
                );
            }
        } else if widget == WID_NS_AVAIL_LIST && self.active_sel.get().is_some() {
            // Remove active NewGRF file by dragging it over available list.
            self.remove_selected_active(w);
            w.invalidate_data(
                i32::from(GameOptionsInvalidationData::GOID_NEWGRF_LIST_EDITED.to_underlying()),
                true,
            );
        }

        reset_object_to_place();

        let active_over = self.active_over.get();
        if active_over != -1 {
            // End of drag-and-drop, hide dragged destination highlight.
            w.set_widget_dirty(if active_over == -2 {
                WID_NS_AVAIL_LIST
            } else {
                WID_NS_FILE_LIST
            });
            self.active_over.set(-1);
        }
    }

    fn on_mouse_drag(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        if !self.editable {
            return;
        }

        if widget == WID_NS_FILE_LIST
            && (self.active_sel.get().is_some() || self.avail_sel.get().is_some())
        {
            // An NewGRF file is dragged over the active list.
            let vscroll = w.scrollbar(WID_NS_SCROLLBAR);
            let mut to_pos = vscroll.get_scrolled_row_from_widget(
                pt.y,
                w,
                WID_NS_FILE_LIST,
                i32::from(widget_dimensions().framerect.top),
                -1,
            );
            // Skip the last dummy line if the source is from the active list.
            let trim = if self.active_sel.get().is_some() {
                2
            } else {
                1
            };
            to_pos = to_pos.min(vscroll.count().wrapping_sub(trim));

            if to_pos != self.active_over.get() {
                self.active_over.set(to_pos);
                w.set_widget_dirty(WID_NS_FILE_LIST);
            }
        } else if widget == WID_NS_AVAIL_LIST && self.active_sel.get().is_some() {
            self.active_over.set(-2);
            w.set_widget_dirty(WID_NS_AVAIL_LIST);
        } else {
            let active_over = self.active_over.get();
            if active_over != -1 {
                w.set_widget_dirty(if active_over == -2 {
                    WID_NS_AVAIL_LIST
                } else {
                    WID_NS_FILE_LIST
                });
                self.active_over.set(-1);
            }
        }
    }
}

/// Drop stale `_all_grfs` pointers from the available list while keeping the numeric `avail_pos`
/// so `GOID_NEWGRF_RESCANNED` -> `update_scroll_bars` can restore the viewport position before
/// `handle_rescanned` / `on_newgrfs_scanned` clears `avail_pos`.
fn retire_available_pointers(
    avails: &WindowCell<GUIList<GrfConfigRef>>,
    avail_sel: &Cell<Option<GrfConfigRef>>,
) {
    avail_sel.set(None);
    avails.with_mut(|avails| {
        avails.clear();
        avails.force_rebuild();
    });
}

/// Look up the available `NewGRF` at `pos`, returning `None` while a scan has cleared `avails`
/// or when `pos` is out of bounds.
fn available_at(avails: &WindowCell<GUIList<GrfConfigRef>>, pos: i32) -> Option<GrfConfigRef> {
    let index = usize::try_from(pos).ok()?;
    avails.with(|avails| avails.get(index).copied())
}

/// Clear available-list selection and mark the list for rebuild.
fn clear_available_selection(
    avails: &WindowCell<GUIList<GrfConfigRef>>,
    avail_sel: &Cell<Option<GrfConfigRef>>,
    avail_pos: &Cell<i32>,
) {
    avail_sel.set(None);
    avail_pos.set(-1);
    avails.with_mut(GUIList::force_rebuild);
}

/// Retire `_all_grfs`-backed textfile windows and available-list pointers on an open
/// `NewGRFWindow` before a scan frees `_all_grfs` or yields the game-state mutex.
pub(crate) fn before_newgrf_scan() {
    if let Some(w) = find_window_by_id(
        WindowClass::WC_GAME_OPTIONS,
        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE),
    ) {
        w.with_state(|this: &NewGRFWindow| this.retire_available_configs(w));
    }
}

#[cfg(test)]
mod tests;

/// `ShowNewGRFSettings`: setup the `NewGRF` gui.
pub(crate) fn show_newgrf_settings(
    editable: bool,
    show_params: bool,
    exec_changes: bool,
    config: *mut GRFConfigList,
) {
    close_window_by_class(WindowClass::WC_GAME_OPTIONS, 0);
    NewGRFWindow::open(editable, show_params, exec_changes, config);
}

/// [`show_newgrf_settings`] for C++ callers (`fios_gui.cpp`, #1517;
/// `widget-layout-console.cpp`, #736).
///
/// # Safety
/// `config` names a live `GRFConfigList`.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live list")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_newgrf_settings(
    editable: bool,
    show_params: bool,
    exec_changes: bool,
    config: *mut GRFConfigList,
) {
    show_newgrf_settings(editable, show_params, exec_changes, config);
}
