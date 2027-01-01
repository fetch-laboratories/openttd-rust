/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of the Network Content related GUIs (`network/network_content_gui.cpp`): the
//! content list window, the download status window ([`download`]), and the textfile window for a
//! content item's readme, changelog or license.
//!
//! # Safety contract
//!
//! Every window callback runs on the main/game thread under the game-state mutex. Pointers to
//! `ContentInfo` held in `NetworkContentListWindow` (`content`, `selected`) and `ContentTextfile`
//! belong to the content client (`network_content.rs`) and stay live until `content_clear()` frees
//! them right before `show_network_content_list_window` closes the old list window (neither
//! `NetworkContentListWindow::close` nor `ContentTextfileWindow::close` dereferences any pointer).

pub(crate) mod download;

use crate::error_gui::show_error_message;
use crate::misc_gui::show_query;
use crate::rail_gui::pip;
use crate::textfile_gui::{TextfileSource, TextfileWindow, close_textfile_of};
use download::open_download_status_window;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gfx_type::{
    Colours, Fill, FontSize, StringAlignment, TextColour, WindowKeyCodes,
};
use openttd_kernels::gui_api::{
    CONTENT_HAS_ZLIB, ColourShade, ContentID, ContentInfo, ContentInfoState, ContentType,
    ContentTypes, ContentWindowCallbacks, Dimension, ErrorMessageData, EventState, GUIList,
    GameState, Listing, NWidContainerFlag, NWidContainerFlags, NWidgetPart, PAL_NONE,
    PALETTE_TO_GREEN, PALETTE_TO_RED, PC_GREY, Point, QueryCallback, QueryCallbackProc,
    QueryString, Rect, RectPadding, ResizeWidgetValues, RustWindowDesc, SPR_BLOT, SPR_BOX_CHECKED,
    SPR_BOX_EMPTY, SortButtonState, StringFilter, TextStyle, TextfileType, WarningLevel,
    WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowCell, WindowClass,
    WindowDefaultFlags, WindowHandler, WindowNumber, WindowNumberEnum, WindowPosition, WindowRef,
    append_list_separator, array_as_hex, bring_window_to_front_by_id, close_window_by_id,
    content_add_window_callback, content_clear, content_remove_window_callback,
    content_request_list_infos, content_request_list_type, content_reverse_lookup_tree_dependency,
    content_select_all, content_select_upgrade, content_toggle_selected_state,
    content_unselect_all, content_with_infos, draw_sprite_ignore_padding, draw_string,
    draw_string_multi_line, find_window_by_id, get_colour_gradient, get_content_info_sub_dir,
    get_encoded_string, get_height, get_scaled_sprite_size, get_string, get_string_bounding_box,
    gfx_fill_rect, is_inside_bs, maxdim, new_window, open_browser, sort_button_width,
    str_natural_compare, terminate_thrown, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::{native_assert, not_reached};
use openttd_kernels::strings_type::{
    EncodedString, StringID,
    StringParameterData::{Integer, String},
};
use openttd_kernels::table::strings::{
    STR_CONTENT_DETAIL_DEPENDENCIES, STR_CONTENT_DETAIL_DESCRIPTION, STR_CONTENT_DETAIL_FILESIZE,
    STR_CONTENT_DETAIL_NAME, STR_CONTENT_DETAIL_SELECTED_BECAUSE_OF,
    STR_CONTENT_DETAIL_SUBTITLE_UNSELECTED, STR_CONTENT_DETAIL_TAGS, STR_CONTENT_DETAIL_TITLE,
    STR_CONTENT_DETAIL_TYPE, STR_CONTENT_DETAIL_UPDATE, STR_CONTENT_DETAIL_URL,
    STR_CONTENT_DETAIL_VERSION, STR_CONTENT_DOWNLOAD_CAPTION, STR_CONTENT_DOWNLOAD_CAPTION_TOOLTIP,
    STR_CONTENT_ERROR_COULD_NOT_CONNECT, STR_CONTENT_FILTER_TITLE, STR_CONTENT_MATRIX_TOOLTIP,
    STR_CONTENT_NAME_CAPTION, STR_CONTENT_NAME_CAPTION_TOOLTIP, STR_CONTENT_NO_ZLIB,
    STR_CONTENT_NO_ZLIB_SUB, STR_CONTENT_OPEN_URL, STR_CONTENT_OPEN_URL_TOOLTIP,
    STR_CONTENT_SEARCH_EXTERNAL, STR_CONTENT_SEARCH_EXTERNAL_DISCLAIMER,
    STR_CONTENT_SEARCH_EXTERNAL_DISCLAIMER_CAPTION, STR_CONTENT_SEARCH_EXTERNAL_TOOLTIP,
    STR_CONTENT_SELECT_ALL_CAPTION, STR_CONTENT_SELECT_ALL_CAPTION_TOOLTIP,
    STR_CONTENT_SELECT_UPDATES_CAPTION, STR_CONTENT_SELECT_UPDATES_CAPTION_TOOLTIP,
    STR_CONTENT_TITLE, STR_CONTENT_TOTAL_DOWNLOAD_SIZE, STR_CONTENT_TYPE_AI,
    STR_CONTENT_TYPE_AI_LIBRARY, STR_CONTENT_TYPE_BASE_GRAPHICS, STR_CONTENT_TYPE_BASE_MUSIC,
    STR_CONTENT_TYPE_BASE_SOUNDS, STR_CONTENT_TYPE_CAPTION, STR_CONTENT_TYPE_CAPTION_TOOLTIP,
    STR_CONTENT_TYPE_GAME_SCRIPT, STR_CONTENT_TYPE_GS_LIBRARY, STR_CONTENT_TYPE_HEIGHTMAP,
    STR_CONTENT_TYPE_NEWGRF, STR_CONTENT_TYPE_SCENARIO, STR_CONTENT_UNSELECT_ALL_CAPTION,
    STR_CONTENT_UNSELECT_ALL_CAPTION_TOOLTIP, STR_EMPTY, STR_LIST_FILTER_OSKTITLE,
    STR_LIST_FILTER_TOOLTIP, STR_NULL, STR_TEXTFILE_VIEW_CHANGELOG,
    STR_TEXTFILE_VIEW_CHANGELOG_TOOLTIP, STR_TEXTFILE_VIEW_LICENCE,
    STR_TEXTFILE_VIEW_LICENCE_TOOLTIP, STR_TEXTFILE_VIEW_README, STR_TEXTFILE_VIEW_README_TOOLTIP,
    STR_TOOLTIP_RESIZE,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_alignment, set_fill,
    set_matrix_data_tip, set_padding_rect, set_pip, set_resize, set_resize_widget_type_tip,
    set_scrollbar, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_NCL_BACKGROUND, WID_NCL_CHECKBOX, WID_NCL_DETAILS, WID_NCL_DOWNLOAD, WID_NCL_FILTER,
    WID_NCL_FILTER_CAPT, WID_NCL_MATRIX, WID_NCL_NAME, WID_NCL_OPEN_URL, WID_NCL_SCROLLBAR,
    WID_NCL_SEARCH_EXTERNAL, WID_NCL_SEL_ALL_UPDATE, WID_NCL_SELECT_ALL, WID_NCL_SELECT_UPDATE,
    WID_NCL_TEXTFILE, WID_NCL_TYPE, WID_NCL_UNSELECT,
};
use std::cell::Cell;
use std::fmt::Write as _;

/// Whether the user accepted to enter external websites during this session
/// (`_accepted_external_search`).
static ACCEPTED_EXTERNAL_SEARCH: GameState<bool> = GameState::new(false);

/// Number of entries in [`CONTENT_TYPE_STRS`] (`CONTENT_TYPE_END`).
const CONTENT_TYPE_END_LEN: usize = ContentType::CONTENT_TYPE_END.to_underlying() as usize;

/// Cached strings for all content types (`NetworkContentListWindow::content_type_strs`).
static CONTENT_TYPE_STRS: GameState<[Vec<u8>; CONTENT_TYPE_END_LEN]> =
    GameState::new([const { Vec::new() }; CONTENT_TYPE_END_LEN]);

/// `NetworkContentListWindow::last_sorting` (initial value, never written back on close/destroy).
const LAST_SORTING: Listing = Listing {
    order: false,
    criteria: 1,
};

/// `STR_CONTENT_TYPE_BASE_GRAPHICS + type - CONTENT_TYPE_BASE_GRAPHICS`.
fn content_type_string_id(ctype: ContentType) -> StringID {
    let offset = ctype
        .to_underlying()
        .wrapping_sub(ContentType::CONTENT_TYPE_BASE_GRAPHICS.to_underlying());
    StringID::from_base(STR_CONTENT_TYPE_BASE_GRAPHICS.base() + u32::from(offset))
}

/// `BuildContentTypeStringList`: build array of all strings corresponding to the content types.
#[expect(unsafe_code, reason = "updates the serialized cached string array")]
pub(crate) fn build_content_type_string_list() {
    // SAFETY: Serialized on the main thread; no reference into `CONTENT_TYPE_STRS` is held here.
    let strs = unsafe { &mut *CONTENT_TYPE_STRS.get() };
    for i in ContentType::CONTENT_TYPE_BEGIN.to_underlying()
        ..ContentType::CONTENT_TYPE_END.to_underlying()
    {
        strs[usize::from(i)] =
            get_string(content_type_string_id(ContentType::from_underlying(i)), []);
    }
}

/// `ContentTextfileWindow`: window for displaying the textfile of an item in the content list.
#[derive(Debug)]
struct ContentTextfile {
    /// View the textfile of this `ContentInfo`, which the content client keeps.
    ci: *const ContentInfo,
}

impl ContentTextfile {
    #[expect(unsafe_code, reason = "borrows the live content")]
    fn content(&self) -> &ContentInfo {
        // SAFETY: Only the constructor and the drawing of the caption read the content.
        // `show_network_content_list_window` frees the contents of the client just before it
        // closes the list, the parent of this window. It asks for the next list between the two,
        // which draws nothing, and closing this window reads no caption.
        unsafe { &*self.ci }
    }

    /// `GetTypeString`.
    fn get_type_string(ci: &ContentInfo) -> StringID {
        match ci.r#type() {
            ContentType::CONTENT_TYPE_NEWGRF => STR_CONTENT_TYPE_NEWGRF,
            ContentType::CONTENT_TYPE_BASE_GRAPHICS => STR_CONTENT_TYPE_BASE_GRAPHICS,
            ContentType::CONTENT_TYPE_BASE_SOUNDS => STR_CONTENT_TYPE_BASE_SOUNDS,
            ContentType::CONTENT_TYPE_BASE_MUSIC => STR_CONTENT_TYPE_BASE_MUSIC,
            ContentType::CONTENT_TYPE_AI => STR_CONTENT_TYPE_AI,
            ContentType::CONTENT_TYPE_AI_LIBRARY => STR_CONTENT_TYPE_AI_LIBRARY,
            ContentType::CONTENT_TYPE_GAME => STR_CONTENT_TYPE_GAME_SCRIPT,
            ContentType::CONTENT_TYPE_GAME_LIBRARY => STR_CONTENT_TYPE_GS_LIBRARY,
            ContentType::CONTENT_TYPE_SCENARIO => STR_CONTENT_TYPE_SCENARIO,
            ContentType::CONTENT_TYPE_HEIGHTMAP => STR_CONTENT_TYPE_HEIGHTMAP,
            _ => not_reached(),
        }
    }
}

impl TextfileSource for ContentTextfile {
    fn caption(&self, _this: &TextfileWindow<Self>, stringid: StringID) -> Vec<u8> {
        let ci = self.content();
        let content_type = Integer(Self::get_type_string(ci).base().into());
        let name = String(&ci.name);
        get_string(stringid, [content_type, name])
    }
}

/// `ShowContentTextfileWindow`: open the window of the textfile of a content, which stays until
/// `parent` closes.
fn show_content_textfile_window(
    parent: WindowRef,
    file_type: TextfileType,
    ci: *const ContentInfo,
) {
    close_textfile_of(parent, file_type);
    let source = ContentTextfile { ci };
    TextfileWindow::open(Some(parent), file_type, source, |this, w| {
        let ci = this.source().content();
        let Some(textfile) = ci.get_textfile(file_type) else {
            terminate_thrown("std::bad_optional_access", "bad optional access");
        };
        this.load_textfile(w, &textfile, get_content_info_sub_dir(ci.r#type()));
    });
}

/// Build the URL passed to `OpenBrowser` by `NetworkContentListWindow::OpenExternalSearch`.
fn external_search_url(
    auto_select: bool,
    filter_text: &[u8],
    missing_grfs: impl IntoIterator<Item = (u32, [u8; 16])>,
) -> Vec<u8> {
    let mut url = Vec::with_capacity(1024);
    url.extend_from_slice(b"https://grfsearch.openttd.org/?");

    if auto_select {
        url.extend_from_slice(b"do=searchgrfid&q=");

        let mut first = true;
        for (unique_id, md5sum) in missing_grfs {
            if !first {
                url.push(b',');
            }
            first = false;

            let mut id_buf = std::string::String::with_capacity(8);
            let _ = write!(id_buf, "{unique_id:08X}");
            url.extend_from_slice(id_buf.as_bytes());
            url.push(b':');
            url.extend_from_slice(&array_as_hex(&md5sum));
        }
    } else {
        url.extend_from_slice(b"do=searchtext&q=");

        // Escape search term.
        for &byte in filter_text {
            // Remove quotes.
            if byte == b'\'' || byte == b'"' {
                continue;
            }

            // Escape special chars, such as &%,=
            if byte < 0x30 {
                let mut esc = std::string::String::with_capacity(3);
                let _ = write!(esc, "%{byte:02X}");
                url.extend_from_slice(esc.as_bytes());
            } else {
                url.push(byte);
            }
        }
    }

    url
}

/// `NetworkContentListWindow`: window that lists the content that's at the content server.
struct NetworkContentListWindow {
    /// List with content.
    content: WindowCell<GUIList<*const ContentInfo>>,
    /// Automatically select all content when the meta-data becomes available.
    auto_select: bool,
    /// Current filtering enabled flag (`content.GetFiltering().state`).
    filter_state: Cell<bool>,
    /// Text filter of content list.
    string_filter: WindowCell<StringFilter>,
    /// Content types displayed.
    filter_types: ContentTypes,
    /// Filter editbox.
    filter_editbox: QueryString,
    /// Size of checkbox/"blot" sprite.
    checkbox_size: Cell<Dimension>,
    /// The selected content info, or null.
    selected: Cell<*const ContentInfo>,
    /// Our position in the list.
    list_pos: Cell<i32>,
    /// The sum of all selected file sizes.
    filesize_sum: Cell<u32>,
}

/// Maximum size of the editbox in characters (`NetworkContentListWindow::EDITBOX_MAX_SIZE`).
const EDITBOX_MAX_SIZE: usize = 50;

/// Content callbacks for [`NetworkContentListWindow`].
static CONTENT_LIST_CALLBACKS: ContentWindowCallbacks = ContentWindowCallbacks {
    on_connect: NetworkContentListWindow::on_connect,
    on_receive_content_info: NetworkContentListWindow::on_receive_content_info,
    on_download_complete: NetworkContentListWindow::on_download_complete,
    ..ContentWindowCallbacks::EMPTY
};

/// Callback for disclaimer about entering external websites (`ExternalSearchDisclaimerCallback`).
static EXTERNAL_SEARCH_DISCLAIMER_CALLBACK: QueryCallback = QueryCallback(|w, accepted| {
    if accepted {
        set_accepted_external_search(true);
        let url = w
            .with_state(NetworkContentListWindow::build_external_search_url)
            .expect("content list window");
        open_browser(&url);
    }
});

#[expect(unsafe_code, reason = "reads the serialized external-search flag")]
fn accepted_external_search() -> bool {
    // SAFETY: Serialized on the main thread.
    unsafe { *ACCEPTED_EXTERNAL_SEARCH.get() }
}

#[expect(unsafe_code, reason = "writes the serialized external-search flag")]
fn set_accepted_external_search(accepted: bool) {
    // SAFETY: Serialized on the main thread.
    unsafe { *ACCEPTED_EXTERNAL_SEARCH.get() = accepted };
}

impl NetworkContentListWindow {
    /// Borrow a live `ContentInfo` pointer owned by the content client.
    #[expect(unsafe_code, reason = "borrows a live ContentInfo owned by the client")]
    fn info<'a>(ci: *const ContentInfo) -> &'a ContentInfo {
        // SAFETY: The module contract: records stay live until `content_clear` before close.
        unsafe { &*ci }
    }

    /// Build the URL for `OpenExternalSearch` without entering any window or OS call.
    fn build_external_search_url(&self) -> Vec<u8> {
        let missing = self.content.with(|content| {
            content
                .iter()
                .filter_map(|&ci| {
                    let ci = Self::info(ci);
                    (ci.state() == ContentInfoState::DoesNotExist)
                        .then_some((ci.unique_id, ci.md5sum))
                })
                .collect::<Vec<_>>()
        });
        external_search_url(self.auto_select, &self.filter_editbox.text(), missing)
    }

    /// `OpenExternalSearch`: search external websites for content.
    fn open_external_search(&self) {
        let url = self.build_external_search_url();
        open_browser(&url);
    }

    /// `BuildContentList`: (re)build the content list as its amount has changed.
    fn build_content_list(&self, w: WindowRef) {
        if !self.content.with(GUIList::need_rebuild) {
            return;
        }

        let mut all_available = true;
        self.content.with_mut(|content| {
            content.clear();
            content_with_infos(|infos| {
                for &ci in infos {
                    let ci = ci.cast_const();
                    if Self::info(ci).state() == ContentInfoState::DoesNotExist {
                        all_available = false;
                    }
                    content.push(ci);
                }
            });
        });

        w.set_widget_disabled_state(WID_NCL_SEARCH_EXTERNAL, self.auto_select && all_available);

        self.filter_content_list();
        self.content.with_mut(GUIList::rebuild_done);
        self.sort_content_list();

        let count = self.content.with(|c| c.len());
        w.scrollbar(WID_NCL_SCROLLBAR).set_count(count); // Update the scrollbar
        self.scroll_to_selected(w);
    }

    /// `NameSorter`: sort content by name, breaking ties by version.
    fn name_sorter(a: &*const ContentInfo, b: &*const ContentInfo) -> bool {
        let (a, b) = (Self::info(*a), Self::info(*b));
        let mut r = str_natural_compare(a.name.as_slice(), b.name.as_slice(), true);
        if r == 0 {
            r = str_natural_compare(a.version.as_slice(), b.version.as_slice(), true);
        }
        r < 0
    }

    /// `TypeSorter`: sort content by localized type string (case-sensitive), then name.
    #[expect(
        unsafe_code,
        reason = "reads the serialized cached content-type strings"
    )]
    fn type_sorter(a: &*const ContentInfo, b: &*const ContentInfo) -> bool {
        let (ai, bi) = (Self::info(*a), Self::info(*b));
        let mut r = 0;
        if ai.r#type != bi.r#type {
            // SAFETY: Serialized on the main thread; `CONTENT_TYPE_STRS` is not mutated during sort.
            let strs = unsafe { &*CONTENT_TYPE_STRS.get() };
            r = str_natural_compare(
                &strs[usize::from(ai.r#type)],
                &strs[usize::from(bi.r#type)],
                false,
            );
        }
        if r == 0 {
            return Self::name_sorter(a, b);
        }
        r < 0
    }

    /// `StateSorter`: sort content by state, then type, then name.
    fn state_sorter(a: &*const ContentInfo, b: &*const ContentInfo) -> bool {
        let (ai, bi) = (Self::info(*a), Self::info(*b));
        let r = i32::from(ai.state) - i32::from(bi.state);
        if r == 0 {
            return Self::type_sorter(a, b);
        }
        r < 0
    }

    /// `SortContentList`: sort the content list and keep `list_pos` on `selected`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "list_pos is an i32 index into the content list, as in the original"
    )]
    fn sort_content_list(&self) {
        let sorted = self.content.with_mut(|content| {
            let sorter: fn(&*const ContentInfo, &*const ContentInfo) -> bool =
                match content.sort_type() {
                    0 => Self::state_sorter,
                    1 => Self::type_sorter,
                    2 => Self::name_sorter,
                    _ => not_reached(),
                };
            content.sort(sorter)
        });
        if !sorted {
            return;
        }

        let selected = self.selected.get();
        let idx = self
            .content
            .with(|content| content.iter().position(|&ci| ci == selected));
        if let Some(idx) = idx {
            self.list_pos.set(idx as i32);
        }
    }

    /// `TagNameFilter`: filter content by tags/name, keeping selected items unconditionally.
    fn tag_name_filter(ci: &*const ContentInfo, string_filter: &mut StringFilter) -> bool {
        let ci = Self::info(*ci);
        if matches!(
            ci.state(),
            ContentInfoState::Selected | ContentInfoState::Autoselected
        ) {
            return true;
        }

        string_filter.reset_state();
        for tag in ci.tags.as_slice() {
            string_filter.add_line(tag.as_slice());
        }
        string_filter.add_line(ci.name.as_slice());
        string_filter.get_state()
    }

    /// `TypeOrSelectedFilter`: filter content by type, keeping selected items unconditionally.
    fn type_or_selected_filter(ci: &*const ContentInfo, types: ContentTypes) -> bool {
        if types.is_empty() {
            return true;
        }
        let ci = Self::info(*ci);
        if types.test(ci.r#type()) {
            return true;
        }
        matches!(
            ci.state(),
            ContentInfoState::Selected | ContentInfoState::Autoselected
        )
    }

    /// `FilterContentList`: apply text and type filters in two passes.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "list_pos is an i32 index into the content list, as in the original"
    )]
    fn filter_content_list(&self) {
        if !self.filter_state.get() {
            return;
        }

        // Apply filters.
        let mut changed = false;
        let has_text_filter = self.string_filter.with(|sf| !sf.is_empty());
        if has_text_filter {
            changed |= self.content.with_mut(|content| {
                self.string_filter
                    .with_mut(|sf| content.filter(|ci| Self::tag_name_filter(ci, sf)))
            });
        }
        if self.filter_types.is_any() {
            let types = self.filter_types;
            changed |= self
                .content
                .with_mut(|content| content.filter(|ci| Self::type_or_selected_filter(ci, types)));
        }
        if !changed {
            return;
        }

        // Update list position.
        let selected = self.selected.get();
        let idx = self
            .content
            .with(|content| content.iter().position(|&ci| ci == selected));
        if let Some(idx) = idx {
            self.list_pos.set(idx as i32);
            return;
        }

        // Previously selected item not in list anymore.
        self.selected.set(std::ptr::null());
        self.list_pos.set(0);
    }

    /// `UpdateFilterState`: update filter state based on current window state; returns true if
    /// changed.
    fn update_filter_state(&self) -> bool {
        let old_state = self.filter_state.get();
        let new_state = self.string_filter.with(|sf| !sf.is_empty()) || self.filter_types.is_any();
        if new_state != old_state {
            self.filter_state.set(new_state);
        }
        new_state != old_state
    }

    /// `ScrollToSelected`: make sure the currently selected content info is within the visible
    /// part of the matrix.
    fn scroll_to_selected(&self, w: WindowRef) {
        if self.selected.get().is_null() {
            return;
        }
        w.scrollbar(WID_NCL_SCROLLBAR)
            .scroll_towards(self.list_pos.get());
    }

    /// `DrawMatrix`: draw/fill the matrix with the list of content to download.
    fn draw_matrix(&self, w: WindowRef, r: Rect) {
        let scaled = widget_dimensions();
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let checkbox = w
            .widget(WID_NCL_CHECKBOX)
            .expect("checkbox header widget")
            .get_current_rect();
        let name = w
            .widget(WID_NCL_NAME)
            .expect("name header widget")
            .get_current_rect()
            .shrink(scaled.framerect);
        let r#type = w
            .widget(WID_NCL_TYPE)
            .expect("type header widget")
            .get_current_rect()
            .shrink(scaled.framerect);

        // Fill the matrix with the information.
        let step_height = w
            .widget(WID_NCL_MATRIX)
            .expect("content matrix widget")
            .resize_y();
        let text_y_offset = i32::from(scaled.matrix.top)
            + (step_height
                .wrapping_sub(scaled.matrix.vertical())
                .wrapping_sub(get_height(FontSize::FS_NORMAL).cast_unsigned())
                / 2)
            .cast_signed();
        let version_y_offset = i32::from(scaled.matrix.top)
            + (step_height
                .wrapping_sub(scaled.matrix.vertical())
                .wrapping_sub(get_height(FontSize::FS_SMALL).cast_unsigned())
                / 2)
            .cast_signed();

        let selected = self.selected.get();
        let mut mr = r.with_height(step_height.cast_signed(), false);
        self.content.with(|content| {
            let range = w.scrollbar(WID_NCL_SCROLLBAR).visible_range(content.len());
            for &ci_ptr in &content[range] {
                let ci = Self::info(ci_ptr);
                if ci_ptr == selected {
                    gfx_fill_rect(mr.shrink(scaled.bevel), Fill::Opaque(PC_GREY));
                }

                let (sprite, pal) = match ci.state() {
                    ContentInfoState::Unselected => (SPR_BOX_EMPTY, PAL_NONE),
                    ContentInfoState::Selected | ContentInfoState::Autoselected => {
                        (SPR_BOX_CHECKED, PAL_NONE)
                    }
                    ContentInfoState::AlreadyHere => (SPR_BLOT, PALETTE_TO_GREEN),
                    ContentInfoState::DoesNotExist => (SPR_BLOT, PALETTE_TO_RED),
                    _ => not_reached(),
                };
                draw_sprite_ignore_padding(
                    sprite,
                    pal,
                    checkbox.with_y(mr.top, mr.bottom),
                    StringAlignment::SA_CENTER,
                );

                let str_id = content_type_string_id(ci.r#type());
                draw_string(
                    r#type.left,
                    r#type.right,
                    mr.top + text_y_offset,
                    &get_string(str_id, []),
                    TextStyle {
                        colour: TextColour::TC_BLACK,
                        align: StringAlignment::SA_HOR_CENTER,
                        ..TextStyle::DEFAULT
                    },
                );

                let mut x = draw_string(
                    name.left,
                    name.right,
                    mr.top + version_y_offset,
                    ci.version.as_slice(),
                    TextStyle {
                        colour: TextColour::TC_BLACK,
                        align: StringAlignment::SA_RIGHT,
                        fontsize: FontSize::FS_SMALL,
                        ..TextStyle::DEFAULT
                    },
                );
                x += if rtl {
                    scaled.hsep_wide
                } else {
                    -scaled.hsep_wide
                };

                draw_string(
                    if rtl { x } else { name.left },
                    if rtl { name.right } else { x },
                    mr.top + text_y_offset,
                    ci.name.as_slice(),
                    TextStyle {
                        colour: TextColour::TC_BLACK,
                        ..TextStyle::DEFAULT
                    },
                );
                mr = mr.translate(0, step_height.cast_signed());
            }
        });
    }

    /// `DrawDetails`: draw the details part of this window.
    fn draw_details(&self, r: Rect) {
        let scaled = widget_dimensions();
        // Height for the title banner.
        let header_height =
            3 * get_height(FontSize::FS_NORMAL) + scaled.frametext.vertical().cast_signed();

        let hr = r.with_height(header_height, false).shrink(scaled.frametext);
        let mut tr = r.shrink(scaled.frametext);
        tr.top += header_height;

        // Create the nice darker rectangle at the details top.
        let banner = r.with_height(header_height, false).shrink(RectPadding {
            left: scaled.bevel.left,
            top: scaled.bevel.top,
            right: scaled.bevel.right,
            bottom: 0,
        });
        gfx_fill_rect(
            banner,
            Fill::Opaque(get_colour_gradient(
                Colours::COLOUR_LIGHT_BLUE,
                ColourShade::SHADE_NORMAL,
            )),
        );
        draw_string(
            hr.left,
            hr.right,
            hr.top,
            &get_string(STR_CONTENT_DETAIL_TITLE, []),
            TextStyle {
                align: StringAlignment::SA_HOR_CENTER,
                ..TextStyle::DEFAULT
            },
        );

        // Draw the total download size.
        draw_string(
            tr.left,
            tr.right,
            tr.bottom - get_height(FontSize::FS_NORMAL) + 1,
            &get_string(
                STR_CONTENT_TOTAL_DOWNLOAD_SIZE,
                [Integer(u64::from(self.filesize_sum.get()))],
            ),
            TextStyle::DEFAULT,
        );

        let selected_ptr = self.selected.get();
        if selected_ptr.is_null() {
            return;
        }
        let selected = Self::info(selected_ptr);

        // And fill the rest of the details when there's information to place there.
        let subtitle_id = StringID::from_base(
            STR_CONTENT_DETAIL_SUBTITLE_UNSELECTED.base() + u32::from(selected.state),
        );
        draw_string_multi_line(
            Rect {
                left: hr.left,
                top: hr.top + get_height(FontSize::FS_NORMAL),
                right: hr.right,
                bottom: hr.bottom,
            },
            &get_string(subtitle_id, []),
            TextStyle {
                align: StringAlignment::SA_CENTER,
                ..TextStyle::DEFAULT
            },
        );

        // Also show the total download size, so keep some space from the bottom.
        tr.bottom -= get_height(FontSize::FS_NORMAL) + scaled.vsep_wide;

        tr = Self::draw_details_metadata(selected, tr, scaled.vsep_wide);
        Self::draw_details_relations(selected_ptr, selected, tr);
    }

    /// Draw the update, name, version, description, URL, type, and filesize lines of `DrawDetails`.
    fn draw_details_metadata(selected: &ContentInfo, mut tr: Rect, vsep_wide: i32) -> Rect {
        if selected.upgrade {
            let type_str = Integer(content_type_string_id(selected.r#type()).base().into());
            tr.top = draw_string_multi_line(
                tr,
                &get_string(STR_CONTENT_DETAIL_UPDATE, [type_str]),
                TextStyle::DEFAULT,
            );
            tr.top += vsep_wide;
        }

        tr.top = draw_string_multi_line(
            tr,
            &get_string(STR_CONTENT_DETAIL_NAME, [String(selected.name.as_slice())]),
            TextStyle::DEFAULT,
        );

        if !selected.version.is_empty() {
            tr.top = draw_string_multi_line(
                tr,
                &get_string(
                    STR_CONTENT_DETAIL_VERSION,
                    [String(selected.version.as_slice())],
                ),
                TextStyle::DEFAULT,
            );
        }

        if !selected.description.is_empty() {
            tr.top = draw_string_multi_line(
                tr,
                &get_string(
                    STR_CONTENT_DETAIL_DESCRIPTION,
                    [String(selected.description.as_slice())],
                ),
                TextStyle::DEFAULT,
            );
        }

        if !selected.url.is_empty() {
            tr.top = draw_string_multi_line(
                tr,
                &get_string(STR_CONTENT_DETAIL_URL, [String(selected.url.as_slice())]),
                TextStyle::DEFAULT,
            );
        }

        let type_str = Integer(content_type_string_id(selected.r#type()).base().into());
        tr.top = draw_string_multi_line(
            tr,
            &get_string(STR_CONTENT_DETAIL_TYPE, [type_str]),
            TextStyle::DEFAULT,
        );

        tr.top += vsep_wide;
        tr.top = draw_string_multi_line(
            tr,
            &get_string(
                STR_CONTENT_DETAIL_FILESIZE,
                [Integer(u64::from(selected.filesize))],
            ),
            TextStyle::DEFAULT,
        );
        tr
    }

    /// Draw the dependencies, tags, and reverse-dependency lines of `DrawDetails`.
    fn draw_details_relations(
        selected_ptr: *const ContentInfo,
        selected: &ContentInfo,
        mut tr: Rect,
    ) {
        if !selected.dependencies.is_empty() {
            // List dependencies.
            let mut buf = Vec::new();
            content_with_infos(|infos| {
                for &cid in selected.dependencies.as_slice() {
                    let cid = ContentID::from_base(cid);
                    // Try to find the dependency.
                    for &ci_ptr in infos {
                        let ci = Self::info(ci_ptr);
                        if ci.id() != cid {
                            continue;
                        }
                        if !buf.is_empty() {
                            append_list_separator(&mut buf);
                        }
                        buf.extend_from_slice(ci.name.as_slice());
                        break;
                    }
                }
            });
            tr.top = draw_string_multi_line(
                tr,
                &get_string(STR_CONTENT_DETAIL_DEPENDENCIES, [String(&buf)]),
                TextStyle::DEFAULT,
            );
        }

        if !selected.tags.is_empty() {
            // List all tags.
            let mut buf = Vec::new();
            for tag in selected.tags.as_slice() {
                if !buf.is_empty() {
                    append_list_separator(&mut buf);
                }
                buf.extend_from_slice(tag.as_slice());
            }
            tr.top = draw_string_multi_line(
                tr,
                &get_string(STR_CONTENT_DETAIL_TAGS, [String(&buf)]),
                TextStyle::DEFAULT,
            );
        }

        if selected.is_selected() {
            // When selected show all manually selected content that depends on this.
            let tree = content_reverse_lookup_tree_dependency(selected_ptr);
            let mut buf = Vec::new();
            for ci_ptr in tree {
                let ci = Self::info(ci_ptr);
                if ci_ptr == selected_ptr || ci.state() != ContentInfoState::Selected {
                    continue;
                }
                if !buf.is_empty() {
                    append_list_separator(&mut buf);
                }
                buf.extend_from_slice(ci.name.as_slice());
            }
            if !buf.is_empty() {
                let _ = draw_string_multi_line(
                    tr,
                    &get_string(STR_CONTENT_DETAIL_SELECTED_BECAUSE_OF, [String(&buf)]),
                    TextStyle::DEFAULT,
                );
            }
        }
    }

    /// Handle a click inside `WID_NCL_MATRIX`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "list_pos is an i32 index into the content list, as in the original"
    )]
    fn on_click_matrix(&self, w: WindowRef, pt: Point, click_count: i32) {
        let clicked = self.content.with(|content| {
            let place = w.scrollbar(WID_NCL_SCROLLBAR).scrolled_item(
                content.len(),
                pt.y,
                w,
                WID_NCL_MATRIX,
                0,
                -1,
            )?;
            Some((place, content[place]))
        });
        let Some((idx, ci)) = clicked else {
            return; // click out of bounds
        };

        let checkbox = w.widget(WID_NCL_CHECKBOX).expect("checkbox header widget");
        if click_count > 1
            || is_inside_bs(
                pt.x.cast_unsigned() as usize,
                checkbox.pos_x().cast_unsigned() as usize,
                checkbox.current_x() as usize,
            )
        {
            content_toggle_selected_state(ci);
            self.content.with_mut(|c| {
                c.force_resort();
                c.force_rebuild();
            });
        } else {
            self.selected.set(ci);
            self.list_pos.set(idx as i32);
        }

        if self.filter_types.is_any() {
            self.content.with_mut(GUIList::force_rebuild);
        }

        w.invalidate_data(0, true);
    }

    /// `NetworkContentListWindow::OnReceiveContentInfo`.
    fn on_receive_content_info(w: WindowRef, rci: *const ContentInfo) {
        let auto_select = w
            .with_state(|this: &Self| this.auto_select)
            .expect("content list window");
        if auto_select && !Self::info(rci).is_selected() {
            content_toggle_selected_state(rci);
        }
        w.with_state(|this: &Self| {
            this.content.with_mut(GUIList::force_rebuild);
        });
        w.invalidate_data(0, false);
    }

    /// `NetworkContentListWindow::OnDownloadComplete`.
    fn on_download_complete(w: WindowRef, _cid: ContentID) {
        w.with_state(|this: &Self| {
            this.content.with_mut(GUIList::force_resort);
        });
        w.invalidate_data(0, true);
    }

    /// `NetworkContentListWindow::OnConnect`.
    fn on_connect(w: WindowRef, success: bool) {
        if !success {
            show_error_message(
                WarningLevel::WL_ERROR,
                ErrorMessageData {
                    is_critical: false,
                    summary_msg: get_encoded_string(STR_CONTENT_ERROR_COULD_NOT_CONNECT, &[]),
                    detailed_msg: EncodedString::default(),
                    extra_msg: EncodedString::default(),
                    position: Point { x: 0, y: 0 },
                    company: CompanyID::Invalid,
                },
            );
            w.close(0);
            return;
        }

        w.invalidate_data(0, true);
    }
}

impl WindowHandler for NetworkContentListWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        content_remove_window_callback(w);
        w.base_close();
    }

    fn on_init(&self, _w: WindowRef) {
        let box_size = maxdim(
            get_scaled_sprite_size(SPR_BOX_EMPTY),
            get_scaled_sprite_size(SPR_BOX_CHECKED),
        );
        self.checkbox_size
            .set(maxdim(box_size, get_scaled_sprite_size(SPR_BLOT)));
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_NCL_CHECKBOX => {
                size.size.width =
                    self.checkbox_size.get().width.max(sort_button_width()) + size.padding.width;
            }

            WID_NCL_TYPE => {
                // Width must be enough for header label and sort buttons.
                size.size.width += sort_button_width() * 2;
                // And also enough for the width of each type of content.
                let mut d = size.size;
                for i in ContentType::CONTENT_TYPE_BEGIN.to_underlying()
                    ..ContentType::CONTENT_TYPE_END.to_underlying()
                {
                    let str_id = content_type_string_id(ContentType::from_underlying(i));
                    d = maxdim(
                        d,
                        get_string_bounding_box(&get_string(str_id, []), FontSize::FS_NORMAL),
                    );
                }
                size.size.width = size.size.width.max(d.width + size.padding.width);
            }

            WID_NCL_NAME => {
                size.size.width += sort_button_width() * 2;
            }

            WID_NCL_MATRIX => {
                let row_h = self
                    .checkbox_size
                    .get()
                    .height
                    .max(get_height(FontSize::FS_NORMAL).cast_unsigned())
                    .max(get_height(FontSize::FS_SMALL).cast_unsigned())
                    + size.padding.height;
                size.fill.height = row_h;
                size.resize.height = row_h;
                size.size.height = 10 * row_h;
            }

            _ => {}
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_NCL_DETAILS => self.draw_details(r),
            WID_NCL_MATRIX => self.draw_matrix(w, r),
            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        let arrow = if self.content.with(GUIList::is_desc_sort_order) {
            SortButtonState::SBS_DOWN
        } else {
            SortButtonState::SBS_UP
        };

        if self.content.with(GUIList::need_rebuild) {
            self.build_content_list(w);
        }

        w.draw_widgets();

        match self.content.with(GUIList::sort_type) {
            0 => w.draw_sort_button_state(WID_NCL_CHECKBOX, arrow),
            1 => w.draw_sort_button_state(WID_NCL_TYPE, arrow),
            2 => w.draw_sort_button_state(WID_NCL_NAME, arrow),
            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "list_pos matches the original i32 index"
    )]
    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        let tft_end = WID_NCL_TEXTFILE + i32::from(TextfileType::TFT_CONTENT_END.to_underlying());
        if (WID_NCL_TEXTFILE..tft_end).contains(&widget) {
            let selected = self.selected.get();
            if selected.is_null() || Self::info(selected).state() != ContentInfoState::AlreadyHere {
                return;
            }
            let Ok(offset) = u8::try_from(widget - WID_NCL_TEXTFILE) else {
                not_reached();
            };
            let file_type = TextfileType::from_underlying(offset);
            show_content_textfile_window(w, file_type, selected);
            return;
        }

        match widget {
            WID_NCL_MATRIX => self.on_click_matrix(w, pt, click_count),

            WID_NCL_CHECKBOX | WID_NCL_TYPE | WID_NCL_NAME => {
                let Ok(clicked_sort) = u8::try_from(widget - WID_NCL_CHECKBOX) else {
                    not_reached();
                };
                let same_sort = self.content.with(|c| c.sort_type() == clicked_sort);
                if same_sort {
                    let new_pos = self.content.with_mut(|content| {
                        content.toggle_sort_order();
                        (!content.is_empty())
                            .then(|| (content.len() as i32) - self.list_pos.get() - 1)
                    });
                    if let Some(pos) = new_pos {
                        self.list_pos.set(pos);
                    }
                } else {
                    self.content.with_mut(|content| {
                        content.set_sort_type(clicked_sort, 3);
                        content.force_resort();
                    });
                    self.sort_content_list();
                }
                self.scroll_to_selected(w);
                w.invalidate_data(0, true);
            }

            WID_NCL_SELECT_ALL => {
                content_select_all();
                w.invalidate_data(0, true);
            }

            WID_NCL_SELECT_UPDATE => {
                content_select_upgrade();
                w.invalidate_data(0, true);
            }

            WID_NCL_UNSELECT => {
                content_unselect_all();
                w.invalidate_data(0, true);
            }

            WID_NCL_OPEN_URL => {
                let selected = self.selected.get();
                if !selected.is_null() {
                    let url = Self::info(selected).url.as_slice().to_vec();
                    open_browser(&url);
                }
            }

            WID_NCL_DOWNLOAD => {
                if bring_window_to_front_by_id(
                    WindowClass::WC_NETWORK_STATUS_WINDOW,
                    WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_CONTENT_DOWNLOAD),
                )
                .is_none()
                {
                    open_download_status_window();
                }
            }

            WID_NCL_SEARCH_EXTERNAL => {
                if accepted_external_search() {
                    self.open_external_search();
                } else {
                    show_query(
                        get_encoded_string(STR_CONTENT_SEARCH_EXTERNAL_DISCLAIMER_CAPTION, &[]),
                        get_encoded_string(STR_CONTENT_SEARCH_EXTERNAL_DISCLAIMER, &[]),
                        Some(w),
                        Some(QueryCallbackProc::Rust(
                            &EXTERNAL_SEARCH_DISCLAIMER_CALLBACK,
                        )),
                        false,
                    );
                }
            }

            _ => {}
        }
    }

    fn on_key_press(&self, w: WindowRef, _key: u32, keycode: u16) -> EventState {
        let mut list_pos = self.list_pos.get();
        let key_enum = WindowKeyCodes::from_underlying(keycode);
        if w.scrollbar(WID_NCL_SCROLLBAR)
            .update_list_position_on_key_press(&mut list_pos, key_enum)
            == EventState::ES_NOT_HANDLED
        {
            match key_enum {
                WindowKeyCodes::WKC_SPACE | WindowKeyCodes::WKC_RETURN => {
                    if key_enum == WindowKeyCodes::WKC_RETURN
                        || !w.is_widget_focused(WID_NCL_FILTER)
                    {
                        let selected = self.selected.get();
                        if !selected.is_null() {
                            content_toggle_selected_state(selected);
                            self.content.with_mut(GUIList::force_resort);
                            w.invalidate_data(0, true);
                        }
                        if self.filter_types.is_any() {
                            self.content.with_mut(GUIList::force_rebuild);
                            w.invalidate_data(0, true);
                        }
                        return EventState::ES_HANDLED;
                    }
                    // Space is pressed and filter is focused.
                    return EventState::ES_NOT_HANDLED;
                }
                _ => return EventState::ES_NOT_HANDLED,
            }
        }
        self.list_pos.set(list_pos);

        let selected_item = self.content.with(|content| {
            (!content.is_empty()).then(|| content[list_pos.cast_unsigned() as usize])
        });
        let Some(item) = selected_item else {
            if self.update_filter_state() {
                self.content.with_mut(GUIList::force_rebuild);
                w.invalidate_data(0, true);
            }
            return EventState::ES_HANDLED;
        };

        self.selected.set(item);

        if self.update_filter_state() {
            self.content.with_mut(GUIList::force_rebuild);
        } else {
            // Scroll to the new content if it is outside the current range.
            self.scroll_to_selected(w);
        }

        // Redraw window.
        w.invalidate_data(0, true);
        EventState::ES_HANDLED
    }

    fn on_editbox_changed(&self, w: WindowRef, wid: WidgetID) {
        if wid == WID_NCL_FILTER {
            self.string_filter
                .with_mut(|sf| self.filter_editbox.set_filter_term_of(sf));
            self.update_filter_state();
            self.content.with_mut(GUIList::force_rebuild);
            w.invalidate_data(0, true);
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_NCL_SCROLLBAR)
            .set_capacity_from_widget(w, WID_NCL_MATRIX, 0);
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        if self.content.with(GUIList::need_rebuild) {
            self.build_content_list(w);
        }

        // To sum all the bytes we intend to download.
        let mut filesize_sum = 0_u32;
        let mut show_select_all = false;
        let mut show_select_upgrade = false;
        self.content.with(|content| {
            for &ci_ptr in content.iter() {
                let ci = Self::info(ci_ptr);
                match ci.state() {
                    ContentInfoState::Selected | ContentInfoState::Autoselected => {
                        filesize_sum = filesize_sum.wrapping_add(ci.filesize);
                    }
                    ContentInfoState::Unselected => {
                        show_select_all = true;
                        show_select_upgrade |= ci.upgrade;
                    }
                    _ => {}
                }
            }
        });
        self.filesize_sum.set(filesize_sum);

        let download_open = find_window_by_id(
            WindowClass::WC_NETWORK_STATUS_WINDOW,
            WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_CONTENT_DOWNLOAD),
        )
        .is_some();
        let filter_non_empty = self.string_filter.with(|sf| !sf.is_empty());
        let selected_ptr = self.selected.get();
        let selected = (!selected_ptr.is_null()).then(|| Self::info(selected_ptr));

        // If data == 2 then the status window caused this OnInvalidate.
        w.set_widget_disabled_state(
            WID_NCL_DOWNLOAD,
            filesize_sum == 0 || (download_open && data != 2),
        );
        w.set_widget_disabled_state(WID_NCL_UNSELECT, filesize_sum == 0);
        w.set_widget_disabled_state(WID_NCL_SELECT_ALL, !show_select_all);
        w.set_widget_disabled_state(
            WID_NCL_SELECT_UPDATE,
            !show_select_upgrade || filter_non_empty,
        );
        w.set_widget_disabled_state(
            WID_NCL_OPEN_URL,
            selected.is_none_or(|ci| ci.url.is_empty()),
        );
        for tft in TextfileType::TFT_CONTENT_BEGIN.to_underlying()
            ..TextfileType::TFT_CONTENT_END.to_underlying()
        {
            let file_type = TextfileType::from_underlying(tft);
            let disabled = selected.is_none_or(|ci| {
                ci.state() != ContentInfoState::AlreadyHere || ci.get_textfile(file_type).is_none()
            });
            w.set_widget_disabled_state(WID_NCL_TEXTFILE + i32::from(tft), disabled);
        }
    }
}

/// The widgets for the content list (`_nested_network_content_list_widgets`).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_NETWORK_CONTENT_LIST_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_LIGHT_BLUE),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_LIGHT_BLUE), set_string_tip(STR_CONTENT_TITLE, STR_NULL),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_LIGHT_BLUE),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_LIGHT_BLUE, WID_NCL_BACKGROUND),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.sparse_resize),
            // Top
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_NCL_FILTER_CAPT), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_CONTENT_FILTER_TITLE, STR_NULL), set_alignment(StringAlignment::SA_RIGHT.with(StringAlignment::SA_VERT_CENTER)),
                nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_LIGHT_BLUE, WID_NCL_FILTER), set_fill(1, 0), set_resize(1, 0),
                        set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
            end_container(),
            // Lists and info.
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                // Left side.
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                    ncontainer(WidgetType::NWID_HORIZONTAL),
                        ncontainer(WidgetType::NWID_VERTICAL),
                            ncontainer(WidgetType::NWID_HORIZONTAL),
                                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_CHECKBOX), set_string_tip(STR_EMPTY, STR_NULL),
                                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_TYPE),
                                        set_string_tip(STR_CONTENT_TYPE_CAPTION, STR_CONTENT_TYPE_CAPTION_TOOLTIP),
                                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_NAME), set_resize(1, 0), set_fill(1, 0),
                                        set_string_tip(STR_CONTENT_NAME_CAPTION, STR_CONTENT_NAME_CAPTION_TOOLTIP),
                            end_container(),
                            nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_LIGHT_BLUE, WID_NCL_MATRIX), set_resize(1, 1), set_fill(1, 1), set_scrollbar(WID_NCL_SCROLLBAR), set_matrix_data_tip(1, 0, STR_CONTENT_MATRIX_TOOLTIP),
                        end_container(),
                        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_LIGHT_BLUE, WID_NCL_SCROLLBAR),
                    end_container(),
                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_NCL_SEL_ALL_UPDATE),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_SELECT_UPDATE), set_resize(1, 0), set_fill(1, 0),
                                    set_string_tip(STR_CONTENT_SELECT_UPDATES_CAPTION, STR_CONTENT_SELECT_UPDATES_CAPTION_TOOLTIP),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_SELECT_ALL), set_resize(1, 0), set_fill(1, 0),
                                    set_string_tip(STR_CONTENT_SELECT_ALL_CAPTION, STR_CONTENT_SELECT_ALL_CAPTION_TOOLTIP),
                        end_container(),
                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_UNSELECT), set_resize(1, 0), set_fill(1, 0),
                                    set_string_tip(STR_CONTENT_UNSELECT_ALL_CAPTION, STR_CONTENT_UNSELECT_ALL_CAPTION_TOOLTIP),
                    end_container(),
                end_container(),
                // Right side.
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_LIGHT_BLUE, WID_NCL_DETAILS), set_resize(1, 1), set_fill(1, 1),
                    end_container(),
                    ncontainer(WidgetType::NWID_VERTICAL),
                        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_OPEN_URL), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_CONTENT_OPEN_URL, STR_CONTENT_OPEN_URL_TOOLTIP),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_TEXTFILE + TextfileType::TFT_README.to_underlying() as i32), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_README, STR_TEXTFILE_VIEW_README_TOOLTIP),
                        end_container(),
                        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_TEXTFILE + TextfileType::TFT_CHANGELOG.to_underlying() as i32), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_CHANGELOG, STR_TEXTFILE_VIEW_CHANGELOG_TOOLTIP),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_TEXTFILE + TextfileType::TFT_LICENSE.to_underlying() as i32), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_LICENCE, STR_TEXTFILE_VIEW_LICENCE_TOOLTIP),
                        end_container(),
                    end_container(),
                end_container(),
            end_container(),
            // Bottom.
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_SEARCH_EXTERNAL), set_resize(1, 0), set_fill(1, 0),
                        set_string_tip(STR_CONTENT_SEARCH_EXTERNAL, STR_CONTENT_SEARCH_EXTERNAL_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_WHITE, WID_NCL_DOWNLOAD), set_resize(1, 0), set_fill(1, 0),
                        set_string_tip(STR_CONTENT_DOWNLOAD_CAPTION, STR_CONTENT_DOWNLOAD_CAPTION_TOOLTIP),
            end_container(),
        end_container(),
        // Resize button.
        ncontainer(WidgetType::NWID_HORIZONTAL),
            ncontainer(WidgetType::NWID_SPACER), set_fill(1, 0), set_resize(1, 0),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_LIGHT_BLUE), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
        end_container(),
    end_container(),
];

/// Window description of the content list (`_network_content_list_desc`).
pub(crate) static NETWORK_CONTENT_LIST_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "list_content",
    (630, 460),
    WindowClass::WC_NETWORK_WINDOW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_NETWORK_CONTENT_LIST_WIDGETS,
);

/// `ShowNetworkContentListWindow`: show the content list window with a given set of content
/// (`cv` empty when it has to search by `type1`/`type2` itself).
pub(crate) fn show_network_content_list_window(
    cv: Vec<ContentInfo>,
    type1: ContentType,
    type2: ContentType,
) {
    if CONTENT_HAS_ZLIB {
        let mut filter_types = ContentTypes::EMPTY;
        let auto_select = !cv.is_empty();
        content_clear();
        if auto_select {
            content_request_list_infos(cv, true);
        } else {
            native_assert!(
                type1 != ContentType::CONTENT_TYPE_END || type2 == ContentType::CONTENT_TYPE_END
            );
            native_assert!(type1 == ContentType::CONTENT_TYPE_END || type1 != type2);
            content_request_list_type(type1);
            if type2 != ContentType::CONTENT_TYPE_END {
                content_request_list_type(type2);
            }
            if type1 != ContentType::CONTENT_TYPE_END {
                filter_types = filter_types.set(type1);
            }
            if type2 != ContentType::CONTENT_TYPE_END {
                filter_types = filter_types.set(type2);
            }
        }

        close_window_by_id(
            WindowClass::WC_NETWORK_WINDOW,
            WindowNumber::from(WindowNumberEnum::WN_NETWORK_WINDOW_CONTENT_LIST),
            true,
            0,
        );
        new_window(
            &NETWORK_CONTENT_LIST_DESC,
            |_| NetworkContentListWindow {
                content: WindowCell::new(GUIList::new()),
                auto_select,
                filter_state: Cell::new(false),
                string_filter: WindowCell::new(StringFilter::new(None, true)),
                filter_types,
                filter_editbox: QueryString::new(EDITBOX_MAX_SIZE, EDITBOX_MAX_SIZE),
                checkbox_size: Cell::new(Dimension::default()),
                selected: Cell::new(std::ptr::null()),
                list_pos: Cell::new(0),
                filesize_sum: Cell::new(0),
            },
            |this, w| {
                w.create_nested_tree();
                w.finish_init_nested(WindowNumber::from(
                    WindowNumberEnum::WN_NETWORK_WINDOW_CONTENT_LIST,
                ));

                w.set_displayed_plane(WID_NCL_SEL_ALL_UPDATE, i32::from(auto_select));

                w.set_query_string(WID_NCL_FILTER, |this: &NetworkContentListWindow| {
                    &this.filter_editbox
                });
                this.filter_editbox
                    .set_cancel_button(QueryString::ACTION_CLEAR);
                w.set_focused_widget(WID_NCL_FILTER);
                w.set_widget_disabled_state(WID_NCL_SEARCH_EXTERNAL, this.auto_select);

                content_add_window_callback(w, &CONTENT_LIST_CALLBACKS);
                this.content.with_mut(|c| c.set_listing(LAST_SORTING));
                this.update_filter_state();
                this.content.with_mut(GUIList::force_rebuild);
                this.filter_content_list();
                this.sort_content_list();
                w.invalidate_data(0, true);
            },
        );
    } else {
        show_error_message(
            WarningLevel::WL_ERROR,
            ErrorMessageData {
                is_critical: false,
                summary_msg: get_encoded_string(STR_CONTENT_NO_ZLIB, &[]),
                detailed_msg: get_encoded_string(STR_CONTENT_NO_ZLIB_SUB, &[]),
                extra_msg: EncodedString::default(),
                position: Point { x: 0, y: 0 },
                company: CompanyID::Invalid,
            },
        );
    }
}

/// [`show_network_content_list_window`] for remaining C++ callers (`ai_gui.cpp`, `fios_gui.cpp`,
/// `game_gui.cpp`), all of which search by content type with `cv == nullptr`.
#[expect(unsafe_code, reason = "a C ABI export for remaining C++ windows")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_network_content_list_window(
    type1: ContentType,
    type2: ContentType,
) {
    show_network_content_list_window(Vec::new(), type1, type2);
}

#[cfg(test)]
mod tests {
    use super::external_search_url;

    #[test]
    fn external_search_url_escapes_text_and_strips_quotes() {
        assert_eq!(
            external_search_url(false, br#"a'b"c &%,=0/"#, []),
            b"https://grfsearch.openttd.org/?do=searchtext&q=abc%20%26%25%2C=0%2F"
        );
    }

    #[test]
    fn external_search_url_formats_missing_grfids_in_uppercase_hex() {
        let md5_a = [
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54,
            0x32, 0x10,
        ];
        let md5_b = [0x00; 16];
        assert_eq!(
            external_search_url(true, b"ignored", [(0x00ab_cdef, md5_a), (0x1234_5678, md5_b)]),
            b"https://grfsearch.openttd.org/?do=searchgrfid&q=00ABCDEF:0123456789ABCDEFFEDCBA9876543210,12345678:00000000000000000000000000000000"
        );
    }
}
