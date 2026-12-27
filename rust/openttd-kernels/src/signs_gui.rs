/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The GUI for signs (`signs_gui.cpp`): the list of signs, and the window that renames, moves and
//! deletes one. The list is the example of a window with a sorted and filtered list, a scrollbar,
//! an edit box, a timer and a hotkey.
//!
//! The original's lists hold `const Sign *`, and two of its paths read a sign that is deleted: the
//! sort in `OnInit` of a list that was shaded, and a click before the list is painted again. The
//! lists here hold IDs, and neither path reads a dead one.

use crate::command::PostedCommand;
use crate::company::local_company;
use crate::company_gui::draw_company_icon;
use crate::company_type::Owner;
use crate::debug::debug;
use crate::fontcache::get_height;
use crate::game_state::GameState;
use crate::geometry_func::maxdim;
use crate::geometry_type::{Dimension, Point, Rect};
use crate::gfx_func::screen::{ctrl_pressed, gui_zoom};
use crate::gfx_func::sprites::get_sprite_size;
use crate::gfx_func::text::{TextStyle, draw_string, get_string_bounding_box};
use crate::gfx_type::{Colours, FontSize, TextColour};
use crate::hotkeys::{Hotkey, HotkeyList};
use crate::language::current_text_dir;
use crate::network_command::CommandCallback;
use crate::openttd::{DisplayOptions, GameMode};
use crate::querystring_gui::QueryString;
use crate::services_assert::{native_assert, not_reached, shared};
use crate::session::game_mode;
use crate::signs_base::{SIGN_POOL, SignRef, iterate_signs};
use crate::signs_cmd::{CmdMoveSign, CmdRenameSign, company_can_edit_sign};
use crate::signs_type::{MAX_LENGTH_SIGN_NAME_CHARS, SignID};
use crate::sortlist_type::GUIList;
use crate::sprites::{SPR_COMPANY_ICON, SPR_CURSOR_SIGN, SPR_GOTO_LOCATION};
use crate::string_func::str_natural_compare;
use crate::stringfilter_type::StringFilter;
use crate::strings::get_param_max_value;
use crate::strings_func::get_string;
use crate::strings_type::{MAX_CHAR_LENGTH, StringID, StringParameterData::Integer};
use crate::table::strings::{
    STR_BUTTON_CANCEL, STR_BUTTON_MOVE, STR_BUTTON_OK, STR_DEFAULT_SIGN_NAME,
    STR_EDIT_SIGN_CAPTION, STR_EDIT_SIGN_LOCATION_TOOLTIP, STR_EDIT_SIGN_NEXT_SIGN_TOOLTIP,
    STR_EDIT_SIGN_PREVIOUS_SIGN_TOOLTIP, STR_EDIT_SIGN_SIGN_OSKTITLE,
    STR_ERROR_CAN_T_CHANGE_SIGN_NAME, STR_ERROR_CAN_T_DELETE_SIGN, STR_ERROR_CAN_T_PLACE_SIGN_HERE,
    STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP, STR_NULL, STR_SIGN_LIST_CAPTION,
    STR_SIGN_LIST_MATCH_CASE, STR_SIGN_LIST_MATCH_CASE_TOOLTIP, STR_SIGN_NAME,
    STR_STATION_LIST_NONE, STR_TOWN_VIEW_DELETE_BUTTON,
};
use crate::tile_type::TileIndex;
use crate::tilehighlight_type::HighLightStyle;
use crate::timer_window::IntervalTimer;
use crate::transparency::is_displayed;
use crate::viewport::movement::scroll_main_window_to_tile;
use crate::viewport::placing::{handle_place_push_button, tile_virt_xy};
use crate::viewport_gui::show_extra_viewport_window;
use crate::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_arrow_widget_type_tip, set_aspect,
    set_fill, set_minimal_size, set_padding, set_resize, set_scrollbar, set_sprite_tip,
    set_string_tip, set_text_style,
};
use crate::widget_type::{ArrowWidgetValues, AspectFlag, AspectFlags, NWidgetPart, WidgetType};
use crate::widgets::{
    WID_QES_CANCEL, WID_QES_CAPTION, WID_QES_DELETE, WID_QES_LOCATION, WID_QES_MOVE, WID_QES_NEXT,
    WID_QES_OK, WID_QES_PREVIOUS, WID_QES_TEXT, WID_SIL_CAPTION, WID_SIL_FILTER_MATCH_CASE_BTN,
    WID_SIL_FILTER_TEXT, WID_SIL_LIST, WID_SIL_SCROLLBAR,
};
use crate::window::desc::{RustWindowDesc, WindowDefaultFlag, WindowDefaultFlags, WindowPosition};
use crate::window::handler::WindowHandler;
use crate::window::rust_window::{WindowCell, allocate_window_desc_front, new_window};
use crate::window_func::{close_window_by_class, find_window_by_id};
use crate::window_gui::{WidgetDimensions, WidgetSize, WindowRef, widget_dimensions};
use crate::window_type::{
    EventState, INVALID_WIDGET, WN_QUERY_STRING_SIGN, WidgetID, WindowClass, WindowNumber,
};
use openttd_core::strings_type::TextDirection;
use std::cell::Cell;

/// `SignList::match_case`: should case sensitive matching be used?
static MATCH_CASE: GameState<bool> = GameState::new(false);
/// `SignList::default_name`: default sign name, used if `Sign::name` is empty.
static DEFAULT_NAME: GameState<Vec<u8>> = GameState::new(Vec::new());

/// `SignList::match_case`.
#[expect(unsafe_code, reason = "loads the module's static")]
fn match_case() -> bool {
    // SAFETY: The contract of `GameState`; the load takes no reference.
    unsafe { MATCH_CASE.get().read() }
}

/// The name by which a sign is sorted and filtered. Signs are very very rarely using the default
/// text, but there can also be a lot of them. Therefore a worthwhile performance gain can be made
/// by directly comparing `Sign::name` instead of going through the string system for each
/// comparison.
#[expect(unsafe_code, reason = "borrows a live name and the module's static")]
fn name_of(si: &SignRef) -> &[u8] {
    // SAFETY: Only the sorter and the filter below call this. Between them and the end of the
    // borrow runs no command, which could change a name, and no `on_init`.
    unsafe {
        let name = si.name().bytes();
        if name.is_empty() {
            &*DEFAULT_NAME.get()
        } else {
            name
        }
    }
}

/// `SignList`: a list of signs and the filter for it.
struct SignList {
    signs: GUIList<SignID>,
    /// The match string to be used when the list is (re)-sorted.
    string_filter: StringFilter,
}

impl SignList {
    /// An empty list, which the filter leaves as it is.
    const fn new() -> Self {
        Self {
            signs: GUIList::new(),
            string_filter: StringFilter::new(Some(&MATCH_CASE), true),
        }
    }

    /// `BuildSignsList`.
    fn build_signs_list(&mut self) {
        if !self.signs.need_rebuild() {
            return;
        }

        debug!(misc, 3, "Building sign list");

        self.signs.reserve(SIGN_POOL.num_items());
        self.signs.rebuild(iterate_signs().map(SignRef::index));
        self.filter_sign_list();
    }

    /// `SignNameSorter`: sort signs by their name.
    fn sign_name_sorter(a: SignID, b: SignID) -> bool {
        let (a_sign, b_sign) = (SignRef::get(a), SignRef::get(b));
        // Sort by name (natural sorting).
        let r = str_natural_compare(name_of(&a_sign), name_of(&b_sign), false);

        if r != 0 { r < 0 } else { a < b }
    }

    /// `SortSignsList`.
    fn sort_signs_list(&mut self) {
        self.signs.sort(|&a, &b| Self::sign_name_sorter(a, b));
    }

    /// `FilterSignList`: filter out signs from the sign list that does not match the name filter.
    fn filter_sign_list(&mut self) {
        let filter = &mut self.string_filter;
        // Filter sign list by sign name
        self.signs.filter(|&si| {
            filter.reset_state();
            filter.add_line(name_of(&SignRef::get(si)));
            filter.get_state()
        });
        let owner = |si: SignID| SignRef::get(si).owner();
        if game_mode() != GameMode::GM_EDITOR {
            // You should never be able to edit signs of owner DEITY
            self.signs.filter(|&si| owner(si) != Owner::OWNER_DEITY);
        }
        if !is_displayed(DisplayOptions::DO_SHOW_COMPETITOR_SIGNS) {
            let local_company = local_company(shared());
            self.signs.filter(|&si| {
                native_assert!(!is_displayed(DisplayOptions::DO_SHOW_COMPETITOR_SIGNS));
                // Hide sign if non-own signs are hidden in the viewport
                owner(si) == local_company || owner(si) == Owner::OWNER_DEITY
            });
        }
    }
}

/// The edit box for the name of a sign, or for a part of it.
fn sign_name_editbox() -> QueryString {
    QueryString::new(
        MAX_LENGTH_SIGN_NAME_CHARS * MAX_CHAR_LENGTH,
        MAX_LENGTH_SIGN_NAME_CHARS,
    )
}

/// `SignListWindow`.
struct SignListWindow {
    sign_list: WindowCell<SignList>,
    /// Filter editbox
    filter_editbox: QueryString,
    /// Offset of the sign text relative to the left edge of the `WID_SIL_LIST` widget.
    text_offset: Cell<i32>,
    /// Resort the sign listing on a regular interval.
    _rebuild_interval: IntervalTimer<Self>,
}

impl SignListWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &SIGN_LIST_DESC,
            |w| Self {
                sign_list: WindowCell::new(SignList::new()),
                filter_editbox: sign_name_editbox(),
                text_offset: Cell::new(0),
                _rebuild_interval: IntervalTimer::new(w, 3000, |this: &Self, w, _| {
                    this.build_sort_sign_list(w);
                    w.set_dirty();
                }),
            },
            |this, w| {
                w.create_nested_tree();
                w.finish_init_nested(window_number);
                w.set_widget_lowered_state(WID_SIL_FILTER_MATCH_CASE_BTN, match_case());

                // Initialize the text edit widget
                w.set_query_string(WID_SIL_FILTER_TEXT, |this: &Self| &this.filter_editbox);
                this.filter_editbox
                    .set_cancel_button(QueryString::ACTION_CLEAR);

                // Initialize the filtering variables
                this.set_filter_string(w);

                // Create initial list.
                this.sign_list.with_mut(|list| {
                    list.signs.force_rebuild();
                    list.signs.force_resort();
                });
                this.build_sort_sign_list(w);
            },
        )
    }

    /// `SetFilterString`: this function sets the filter string of the sign list to the text of the
    /// edit box, which is empty at first. The sign list is updated according to the new filter.
    fn set_filter_string(&self, w: WindowRef) {
        // check if there is a new filter string
        self.sign_list.with_mut(|list| {
            self.filter_editbox
                .with_text(|text| list.string_filter.set_filter_term(text));
        });

        // Rebuild the list of signs
        w.invalidate_data(0, true);
    }

    /// `BuildSortSignList`.
    fn build_sort_sign_list(&self, w: WindowRef) {
        self.sign_list.with_mut(|list| {
            if list.signs.need_rebuild() {
                list.build_signs_list();
                w.scrollbar(WID_SIL_SCROLLBAR).set_count(list.signs.len());
                w.set_widget_dirty(WID_SIL_CAPTION);
            }
            list.sort_signs_list();
        });
    }

    /// `SignListGlobalHotkeys`: handler for global hotkeys of the window. Returns `ES_HANDLED` if
    /// hotkey was accepted.
    extern "C" fn sign_list_global_hotkeys(hotkey: i32) -> EventState {
        if game_mode() == GameMode::GM_MENU {
            return EventState::ES_NOT_HANDLED;
        }
        show_sign_list().map_or(EventState::ES_NOT_HANDLED, |w| w.on_hotkey(hotkey))
    }
}

/// `SignListWindow::hotkeys`.
static SIGN_LIST_HOTKEYS: HotkeyList = HotkeyList::new(
    "signlist",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        WID_SIL_FILTER_TEXT,
    )],
    Some(SignListWindow::sign_list_global_hotkeys),
);

impl WindowHandler for SignListWindow {
    #[expect(unsafe_code, reason = "stores to the module's static")]
    fn on_init(&self, w: WindowRef) {
        // Default sign name, used if Sign::name is nullptr.
        let default_name = get_string(STR_DEFAULT_SIGN_NAME, []);
        // SAFETY: The contract of `GameState`, and no borrow of `name_of` lasts here.
        unsafe { *DEFAULT_NAME.get() = default_name };
        self.sign_list.with_mut(|list| {
            list.signs.force_resort();
            // While a rebuild is due the list may name deleted signs, which the original's sort
            // reads. The rebuild sorts the list in any case.
            if !list.signs.need_rebuild() {
                list.sort_signs_list();
            }
        });
        w.set_dirty();
    }

    fn on_paint(&self, w: WindowRef) {
        if !w.is_shaded() && self.sign_list.with(|list| list.signs.need_rebuild()) {
            self.build_sort_sign_list(w);
        }
        w.draw_widgets();
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_SIL_LIST {
            return;
        }
        let step_height = w.resize().step_height;
        // Where something of a height begins in its row.
        let centred =
            |height: u32| (step_height.wrapping_sub(height).wrapping_add(1) / 2).cast_signed();

        let mut tr = r.shrink(widget_dimensions().framerect);
        let text_offset_y = centred(get_height(FontSize::FS_NORMAL).cast_unsigned());
        let vscroll = w.scrollbar(WID_SIL_SCROLLBAR);
        // No signs?
        if vscroll.count() == 0 {
            draw_string(
                tr.left,
                tr.right,
                tr.top.wrapping_add(text_offset_y),
                &get_string(STR_STATION_LIST_NONE, []),
                TextStyle::DEFAULT,
            );
            return;
        }

        let (d, _) = get_sprite_size(SPR_COMPANY_ICON, gui_zoom());
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let sprite_offset_y = centred(d.height);
        let text_offset = self.text_offset.get();
        let icon_left = if rtl {
            tr.right.wrapping_sub(text_offset)
        } else {
            tr.left
        };
        tr = tr.indent(text_offset, rtl);

        // At least one sign available.
        self.sign_list.with(|list| {
            for &index in &list.signs[vscroll.visible_range(list.signs.len())] {
                let owner = SignRef::get(index).owner();

                if owner != Owner::OWNER_NONE {
                    draw_company_icon(owner, icon_left, tr.top.wrapping_add(sprite_offset_y));
                }

                draw_string(
                    tr.left,
                    tr.right,
                    tr.top.wrapping_add(text_offset_y),
                    &get_string(STR_SIGN_NAME, [Integer(index.base().into())]),
                    TextStyle {
                        colour: TextColour::TC_YELLOW,
                        ..TextStyle::DEFAULT
                    },
                );
                tr.top = tr.top.wrapping_add_unsigned(step_height);
            }
        });
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_SIL_CAPTION {
            let count = i64::from(w.scrollbar(WID_SIL_SCROLLBAR).count());
            return get_string(STR_SIGN_LIST_CAPTION, [Integer(count.cast_unsigned())]);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    #[expect(unsafe_code, reason = "stores to the module's static")]
    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_SIL_LIST => {
                let clicked = self.sign_list.with(|list| {
                    let place = w.scrollbar(WID_SIL_SCROLLBAR).scrolled_item(
                        list.signs.len(),
                        pt.y,
                        w,
                        WID_SIL_LIST,
                        widget_dimensions().framerect.top.into(),
                        -1,
                    );
                    place.map(|place| list.signs[place])
                });
                // The sign may be deleted since the list was painted. The original reads it still.
                if let Some(si) = clicked.and_then(SignRef::get_if_valid) {
                    scroll_main_window_to_tile(tile_of(si), false);
                }
            }

            WID_SIL_FILTER_MATCH_CASE_BTN => {
                let match_case = !match_case();
                // SAFETY: The contract of `GameState`; one store.
                unsafe { MATCH_CASE.get().write(match_case) }; // Toggle match case
                w.set_widget_lowered_state(WID_SIL_FILTER_MATCH_CASE_BTN, match_case); // Toggle button pushed state
                w.invalidate_data(0, true); // Rebuild the list of signs
            }

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_SIL_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_SIL_LIST,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_SIL_LIST => {
                let (spr_dim, _) = get_sprite_size(SPR_COMPANY_ICON, gui_zoom());
                let frametext = widget_dimensions().frametext;
                // 2 pixels space between icon and the sign text.
                let text_offset = u32::from(frametext.left)
                    .wrapping_add(spr_dim.width)
                    .wrapping_add(2);
                self.text_offset.set(text_offset.cast_signed());
                let height = get_height(FontSize::FS_NORMAL)
                    .cast_unsigned()
                    .max(spr_dim.height.wrapping_add(2));
                size.fill.height = height;
                size.resize.height = height;
                let d = Dimension {
                    width: text_offset.wrapping_add(frametext.right.into()),
                    height: size.padding.height.wrapping_add(height.wrapping_mul(5)),
                };
                size.size = maxdim(size.size, d);
            }

            WID_SIL_CAPTION => {
                let count =
                    get_param_max_value(SIGN_POOL.pool_size() as u64, 3, FontSize::FS_NORMAL);
                let caption = get_string(STR_SIGN_LIST_CAPTION, [Integer(count)]);
                let caption = get_string_bounding_box(&caption, FontSize::FS_NORMAL);
                size.size = Dimension {
                    width: caption.width.wrapping_add(size.padding.width),
                    height: caption.height.wrapping_add(size.padding.height),
                };
            }

            _ => {}
        }
    }

    fn on_editbox_changed(&self, w: WindowRef, widget: WidgetID) {
        if widget == WID_SIL_FILTER_TEXT {
            self.set_filter_string(w);
        }
    }

    fn on_invalidate_data(&self, _w: WindowRef, data: i32, _gui_scope: bool) {
        self.sign_list.with_mut(|list| {
            // When there is a filter string, we always need to rebuild the list even if
            // the amount of signs in total is unchanged, as the subset of signs that is
            // accepted by the filter might has changed.
            if data == 0 || data == -1 || !list.string_filter.is_empty() {
                // New or deleted sign, changed visibility setting or there is a filter string
                // This needs to be done in command-scope to enforce rebuilding before resorting
                // invalid data
                list.signs.force_rebuild();
            } else {
                // Change of sign contents while there is no filter string
                list.signs.force_resort();
            }
        });
    }
}

/// The minimal width of the list.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's SetMinimalSize takes int16_t"
)]
const SIGN_LIST_WIDTH: i16 = (WidgetDimensions::UNSCALED.frametext.horizontal() + 16 + 255) as i16;

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_SIGN_LIST_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_SIL_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_SIL_LIST), set_minimal_size(SIGN_LIST_WIDTH, 0),
                                set_resize(1, 1), set_fill(1, 0), set_scrollbar(WID_SIL_SCROLLBAR), end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_BROWN, WID_SIL_FILTER_TEXT), set_minimal_size(80, 0), set_resize(1, 0), set_fill(1, 0), set_padding(2, 2, 2, 2),
                            set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
                end_container(),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_SIL_FILTER_MATCH_CASE_BTN), set_string_tip(STR_SIGN_LIST_MATCH_CASE, STR_SIGN_LIST_MATCH_CASE_TOOLTIP),
            end_container(),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_SIL_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
        end_container(),
    end_container(),
];

/// `_sign_list_desc`.
pub(crate) static SIGN_LIST_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "list_signs",
    (358, 138),
    WindowClass::WC_SIGN_LIST,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SIGN_LIST_WIDGETS,
)
.with_hotkeys(&SIGN_LIST_HOTKEYS);

/// `ShowSignList`: open the sign list window. Returns the newly opened window, or none if the
/// window could not be opened.
fn show_sign_list() -> Option<WindowRef> {
    let window_number = WindowNumber::from_base(0);
    allocate_window_desc_front(&SIGN_LIST_DESC, window_number, SignListWindow::open)
}

/// The tile a sign is on: `TileVirtXY(si->x, si->y)`.
fn tile_of(si: SignRef) -> TileIndex {
    tile_virt_xy(Point {
        x: si.x(),
        y: si.y(),
    })
}

/// `RenameSign`: actually rename the sign. `index` is the sign to rename, and `text` the new name.
/// Returns true if the window will already be removed after returning.
fn rename_sign(index: SignID, text: &[u8]) -> bool {
    let remove = text.is_empty();
    CmdRenameSign {
        sign_id: index,
        text,
    }
    .post(
        if remove {
            STR_ERROR_CAN_T_DELETE_SIGN
        } else {
            STR_ERROR_CAN_T_CHANGE_SIGN_NAME
        },
        CommandCallback::NONE,
    );
    remove
}

/// `MoveSign`: actually move the sign `index` to a tile.
fn move_sign(index: SignID, tile: TileIndex) {
    CmdMoveSign {
        sign_id: index,
        tile,
    }
    .post(STR_ERROR_CAN_T_PLACE_SIGN_HERE, CommandCallback::NONE);
}

/// `SignWindow`.
struct SignWindow {
    sign_list: WindowCell<SignList>,
    name_editbox: QueryString,
    cur_sign: Cell<SignID>,
    /// Last started user action.
    last_user_action: Cell<WidgetID>,
}

impl SignWindow {
    /// The constructor.
    fn open(si: SignRef) {
        new_window(
            &QUERY_SIGN_EDIT_DESC,
            |_| Self {
                sign_list: WindowCell::new(SignList::new()),
                name_editbox: sign_name_editbox(),
                cur_sign: Cell::new(SignID::Begin),
                last_user_action: Cell::new(INVALID_WIDGET),
            },
            |this, w| {
                w.set_query_string(WID_QES_TEXT, |this: &Self| &this.name_editbox);
                this.name_editbox.set_caption(STR_EDIT_SIGN_CAPTION);
                this.name_editbox.set_cancel_button(WID_QES_CANCEL);
                this.name_editbox.set_ok_button(WID_QES_OK);

                w.init_nested(WN_QUERY_STRING_SIGN);

                this.update_sign_edit_window(w, si);
                w.set_focused_widget(WID_QES_TEXT);
            },
        );
    }

    /// `UpdateSignEditWindow`.
    fn update_sign_edit_window(&self, w: WindowRef, si: SignRef) {
        // Display an empty string when the sign hasn't been edited yet
        if si.name().size == 0 {
            self.name_editbox.delete_all();
        } else {
            let index = Integer(si.index().base().into());
            self.name_editbox
                .assign(&get_string(STR_SIGN_NAME, [index]));
        }

        self.cur_sign.set(si.index());

        w.set_widget_dirty(WID_QES_TEXT);
        w.set_focused_widget(WID_QES_TEXT);
    }

    /// The sign list of the window, built and sorted anew.
    fn rebuild_sign_list(list: &mut SignList) {
        list.signs.force_rebuild();
        list.signs.need_resort();
        list.build_signs_list();
        list.sort_signs_list();
    }

    /// `PrevNextSign`: returns the (alphabetically) previous or next sign of the current sign.
    /// `next` is false if the previous sign is wanted, true if the next sign is wanted.
    ///
    /// The list is empty when the current sign is the only one and another company took it over
    /// while competitors' signs are hidden. The original then reads before or behind its empty
    /// list; here there is no sign.
    fn prev_next_sign(&self, next: bool) -> Option<SignID> {
        self.sign_list.with_mut(|list| {
            // Rebuild the sign list
            Self::rebuild_sign_list(list);

            // Search through the list for the current sign, excluding
            // - the first sign if we want the previous sign or
            // - the last sign if we want the next sign
            // If we've found the current sign, return the sign before/after it
            let cur_sign = self.cur_sign.get();
            let mut pairs = list.signs.windows(2);
            if next {
                pairs
                    .find(|pair| pair[0] == cur_sign)
                    .map(|pair| pair[1])
                    // If we haven't found the current sign by now, return the first sign
                    .or_else(|| list.signs.first().copied())
            } else {
                pairs
                    .find(|pair| pair[1] == cur_sign)
                    .map(|pair| pair[0])
                    // Or the last one
                    .or_else(|| list.signs.last().copied())
            }
        })
    }
}

impl WindowHandler for SignWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_QES_CAPTION => get_string(self.name_editbox.caption(), []),
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_QES_LOCATION => {
                let tile = tile_of(SignRef::get(self.cur_sign.get()));
                if ctrl_pressed() {
                    show_extra_viewport_window(tile);
                } else {
                    scroll_main_window_to_tile(tile, false);
                }
            }

            WID_QES_PREVIOUS | WID_QES_NEXT => {
                let Some(si) = self.prev_next_sign(widget == WID_QES_NEXT) else {
                    return;
                };
                let si = SignRef::get(si);

                // Rebuild the sign list
                self.sign_list.with_mut(Self::rebuild_sign_list);

                // Scroll to sign and reopen window
                scroll_main_window_to_tile(tile_of(si), false);
                self.update_sign_edit_window(w, si);
            }

            WID_QES_OK => {
                if !rename_sign(self.cur_sign.get(), &self.name_editbox.text()) {
                    w.close(0);
                }
            }

            WID_QES_CANCEL => w.close(0),

            WID_QES_DELETE => {
                // Only need to set the buffer to null, the rest is handled as the OK button
                rename_sign(self.cur_sign.get(), b"");
                // don't close this, we are closed in SignRef::delete -> delete_rename_sign_window
            }

            WID_QES_MOVE => {
                handle_place_push_button(w, WID_QES_MOVE, SPR_CURSOR_SIGN, HighLightStyle::HT_RECT);
                self.last_user_action.set(widget);
            }

            _ => {}
        }
    }

    fn on_place_object(&self, w: WindowRef, _pt: Point, tile: TileIndex) {
        match self.last_user_action.get() {
            // Place sign button
            WID_QES_MOVE => {
                rename_sign(self.cur_sign.get(), &self.name_editbox.text());
                move_sign(self.cur_sign.get(), tile);
                w.close(0);
            }

            _ => not_reached(),
        }
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        w.raise_buttons(false);
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_QUERY_SIGN_EDIT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_QES_CAPTION), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_QES_LOCATION), set_aspect(WidgetDimensions::ASPECT_LOCATION, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_GOTO_LOCATION, STR_EDIT_SIGN_LOCATION_TOOLTIP),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_QES_TEXT), set_minimal_size(256, 0), set_string_tip(STR_EDIT_SIGN_SIGN_OSKTITLE, STR_NULL), set_padding(2, 2, 2, 2),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_QES_OK), set_minimal_size(61, 12), set_string_tip(STR_BUTTON_OK, STR_NULL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_QES_CANCEL), set_minimal_size(60, 12), set_string_tip(STR_BUTTON_CANCEL, STR_NULL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_QES_DELETE), set_minimal_size(60, 12), set_string_tip(STR_TOWN_VIEW_DELETE_BUTTON, STR_NULL),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_QES_MOVE), set_minimal_size(60, 12), set_string_tip(STR_BUTTON_MOVE, STR_NULL),
        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_QES_PREVIOUS), set_minimal_size(11, 12), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_DECREASE, STR_EDIT_SIGN_PREVIOUS_SIGN_TOOLTIP),
        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_QES_NEXT), set_minimal_size(11, 12), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_INCREASE, STR_EDIT_SIGN_NEXT_SIGN_TOOLTIP),
    end_container(),
];

/// `_query_sign_edit_desc`.
pub(crate) static QUERY_SIGN_EDIT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_QUERY_STRING,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_QUERY_SIGN_EDIT_WIDGETS,
);

/// `HandleClickOnSign`: handle clicking on a sign.
pub(crate) fn handle_click_on_sign(si: SignRef) {
    // If we can't edit the sign, don't even open the rename GUI.
    if !company_can_edit_sign(si) {
        return;
    }

    if ctrl_pressed()
        && (si.owner() == local_company(shared())
            || (si.owner() == Owner::OWNER_DEITY && game_mode() == GameMode::GM_EDITOR))
    {
        rename_sign(si.index(), b"");
        return;
    }

    show_rename_sign_window(si);
}

/// `ShowRenameSignWindow`: show the window to change the text of a sign.
fn show_rename_sign_window(si: SignRef) {
    // Delete all other edit windows
    close_window_by_class(WindowClass::WC_QUERY_STRING, 0);

    SignWindow::open(si);
}

/// `DeleteRenameSignWindow`: close the sign window associated with the given sign.
pub(crate) fn delete_rename_sign_window(sign: SignID) {
    if let Some(w) = find_window_by_id(WindowClass::WC_QUERY_STRING, WN_QUERY_STRING_SIGN)
        && w.with_state(|this: &SignWindow| this.cur_sign.get()) == Some(sign)
    {
        w.close(0);
    }
}

/// `ShowRenameSignWindow(Sign::Get(si))`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_rename_sign_window(si: SignID) {
    show_rename_sign_window(SignRef::get(si));
}

/// `ShowSignList`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_sign_list() {
    show_sign_list();
}

/// Sign windows for tests.
#[cfg(test)]
pub(crate) mod testing {
    use super::{QUERY_SIGN_EDIT_DESC, SignList, SignWindow, sign_name_editbox};
    use crate::geometry_type::Rect;
    use crate::signs_type::SignID;
    use crate::window::desc::WindowDesc;
    use crate::window::rust_window::{
        Services, WindowCell, new_window, openttd_rust_rust_window_bind,
    };
    use crate::window_func::testing::open_window;
    use crate::window_gui::{NativeWindow, WindowHandlerTable, WindowRecord};
    use crate::window_type::{INVALID_WIDGET, WN_QUERY_STRING_SIGN, WindowClass};
    use std::cell::Cell;

    const NOWHERE: Rect = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    /// The window that `RustWindow` makes, without its C++ part.
    #[expect(unsafe_code, reason = "borrows the table that `new_window` passes")]
    extern "C" fn new_rust_window(
        _: *mut WindowDesc,
        handler: *const WindowHandlerTable,
    ) -> *mut WindowRecord {
        // SAFETY: It is a static table.
        let handler = unsafe { &*handler };
        let (cls, number) = (WindowClass::WC_QUERY_STRING, WN_QUERY_STRING_SIGN);
        open_window(cls, number, NOWHERE, None, handler).as_ptr()
    }
    static SERVICES: Services = Services {
        new_rust_window,
        ..Services::TEST_TABLE
    };

    /// Open the window of a sign, without its widgets, and a child window with the callbacks
    /// `child`, which the window closes when it is closed itself.
    #[expect(unsafe_code, reason = "binds a static table and links two windows")]
    pub(crate) fn open_sign_window(sign: SignID, child: &'static WindowHandlerTable) {
        crate::window_func::testing::bind();
        // SAFETY: It is a static.
        unsafe { openttd_rust_rust_window_bind(&raw const SERVICES) };
        let state = |_| SignWindow {
            sign_list: WindowCell::new(SignList::new()),
            name_editbox: sign_name_editbox(),
            cur_sign: Cell::new(sign),
            last_user_action: Cell::new(INVALID_WIDGET),
        };
        let w = new_window(&QUERY_SIGN_EDIT_DESC, state, |_, _| {});
        let child = open_window(
            WindowClass::WC_OSK,
            WN_QUERY_STRING_SIGN,
            NOWHERE,
            None,
            child,
        );
        // SAFETY: The test alone uses its window.
        unsafe { (*child.as_ptr()).parent = NativeWindow::from_window(Some(w)) };
    }
}

#[cfg(test)]
mod tests {
    use super::SignList;
    use crate::company_type::{CompanyID, Owner};
    use crate::openttd::{DisplayOptions, GameMode};
    use crate::services::Services;
    use crate::services_assert::bind_test_services;
    use crate::signs_base::fixture::TestSigns;
    use crate::transparency::set_display_opt;

    extern "C" fn local_company() -> u8 {
        3
    }

    /// Which signs the list has, by the game mode and by whether competitors' signs are shown:
    /// `FilterSignList`. No sign of a competitor is in the save that `gui-sign-list` loads.
    #[test]
    fn the_list_hides_signs_by_their_owner() {
        let table = Services {
            local_company,
            ..crate::test_tables::SHARED
        };
        bind_test_services(&table, true);
        let signs = TestSigns::new();
        let own = CompanyID::from_base(3);
        let competitor = CompanyID::from_base(5);
        let owners = [competitor, own, Owner::OWNER_DEITY, Owner::OWNER_NONE];
        for (index, owner) in (0..).zip(owners) {
            signs.add_at(index, |si| si.owner = owner);
        }

        let shown = 1 << DisplayOptions::DO_SHOW_COMPETITOR_SIGNS.to_underlying();
        let cases: [(GameMode, u8, &[u16]); 4] = [
            (GameMode::GM_NORMAL, shown, &[0, 1, 3]),
            (GameMode::GM_NORMAL, 0, &[1]),
            (GameMode::GM_EDITOR, shown, &[0, 1, 2, 3]),
            (GameMode::GM_EDITOR, 0, &[1, 2]),
        ];
        for (mode, display_opt, expected) in cases {
            crate::session::set_game_mode(mode);
            set_display_opt(display_opt);
            let mut list = SignList::new();
            list.signs.force_rebuild();
            list.build_signs_list();
            let listed: Vec<_> = list.signs.iter().map(|index| index.base()).collect();
            assert_eq!(listed, expected, "{mode:?}, shown {display_opt}");
        }
        crate::session::set_game_mode(GameMode::GM_NORMAL);
    }
}
