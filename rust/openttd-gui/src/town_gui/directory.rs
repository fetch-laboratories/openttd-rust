/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The town directory window (`list_towns`).
//!
//! # Safety
//! The static of this module is read and written on the thread that holds the game state alone, by
//! one load or store each.

use crate::dropdown::show_drop_down_menu;
use crate::viewport_gui::show_extra_viewport_window;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, FontSize};
use openttd_kernels::gui_api::{
    GUIList, GameState, Hotkey, HotkeyList, IntervalTimer, Listing, NWidgetPart, PAL_NONE, Point,
    QueryString, Rect, RustWindowDesc, SPR_TOWN_RATING_APPALLING, SPR_TOWN_RATING_GOOD,
    SPR_TOWN_RATING_MEDIOCRE, SPR_TOWN_RATING_NA, SortButtonState, StringFilter, TextStyle,
    TownDirectoryInvalidateWindowData, TownRef, WidgetID, WidgetSize, WidgetType, WindowCell,
    WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    bring_window_to_front_by_id, ctrl_pressed, current_text_dir, draw_sprite, draw_string,
    draw_string_in, game_mode, get_height, get_param_max_digits, get_sprite_size, get_string,
    get_string_bounding_box, get_string_id_bounding_box, get_string_list_bounding_box,
    get_world_population, gui_zoom, local_company, maxdim, new_window, scroll_main_window_to_tile,
    sort_button_width, town_pool_num_items, widget_dimensions,
};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::{native_assert, shared};
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::strings_type::{MAX_CHAR_LENGTH, StringID};
use openttd_kernels::table::strings::{
    STR_BUTTON_SORT_BY, STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP, STR_SORT_BY_NAME,
    STR_SORT_BY_POPULATION, STR_SORT_BY_RATING, STR_TOOLTIP_SORT_CRITERIA, STR_TOOLTIP_SORT_ORDER,
    STR_TOWN_DIRECTORY_CAPTION, STR_TOWN_DIRECTORY_CITY, STR_TOWN_DIRECTORY_LIST_TOOLTIP,
    STR_TOWN_DIRECTORY_NONE, STR_TOWN_DIRECTORY_TOWN, STR_TOWN_POPULATION,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::town_type::{
    MAX_LENGTH_TOWN_NAME_CHARS, RATING_GOOD, RATING_VERYPOOR, TownID,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_padding, set_resize,
    set_scrollbar, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_TD_CAPTION, WID_TD_FILTER, WID_TD_LIST, WID_TD_SCROLLBAR, WID_TD_SORT_CRITERIA,
    WID_TD_SORT_ORDER, WID_TD_WORLD_POPULATION,
};
use std::cell::Cell;

/// `TownDirectoryWindow::last_sorting`: runtime saved values.
static LAST_SORTING: GameState<Cell<Listing>> = GameState::new(Cell::new(Listing {
    order: false,
    criteria: 0,
}));

/// `TownDirectoryWindow::last_sorting`.
#[expect(unsafe_code, reason = "names the static of the module")]
fn last_sorting() -> &'static Cell<Listing> {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*LAST_SORTING.get() }
}

/// `TownDirectoryWindow::sorter_names`: constants for sorting towns.
const SORTER_NAMES: [StringID; 3] = [STR_SORT_BY_NAME, STR_SORT_BY_POPULATION, STR_SORT_BY_RATING];

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TOWN_DIRECTORY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_TD_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_TD_SORT_ORDER), set_string_tip(STR_BUTTON_SORT_BY, STR_TOOLTIP_SORT_ORDER),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_BROWN, WID_TD_SORT_CRITERIA), set_tool_tip(STR_TOOLTIP_SORT_CRITERIA),
                nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_BROWN, WID_TD_FILTER), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
            end_container(),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_TD_LIST), set_tool_tip(STR_TOWN_DIRECTORY_LIST_TOOLTIP),
                            set_fill(1, 0), set_resize(1, 1), set_scrollbar(WID_TD_SCROLLBAR), end_container(),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_TD_WORLD_POPULATION), set_padding(2, 0, 2, 2), set_fill(1, 0), set_resize(1, 0),
            end_container(),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_TD_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
        end_container(),
    end_container(),
];

/// `TownDirectoryWindow::hotkeys`.
static TOWN_DIRECTORY_HOTKEYS: HotkeyList = HotkeyList::new(
    "towndirectory",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        WID_TD_FILTER,
    )],
    None,
);

/// `_town_directory_desc`.
pub(crate) static TOWN_DIRECTORY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "list_towns",
    (208, 202),
    WindowClass::WC_TOWN_DIRECTORY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_TOWN_DIRECTORY_WIDGETS,
)
.with_hotkeys(&TOWN_DIRECTORY_HOTKEYS);

/// `TownNameSorter`: sort by town name.
fn town_name_sorter(a: TownRef, b: TownRef) -> bool {
    a.compare_cached_names(b) < 0 // Sort by name (natural sorting).
}

/// `TownPopulationSorter`: sort by population (default descending, as big towns are of the most
/// interest).
fn town_population_sorter(a: TownRef, b: TownRef) -> bool {
    let a_population = a.population();
    let b_population = b.population();
    if a_population == b_population {
        return town_name_sorter(a, b);
    }
    a_population < b_population
}

/// `TownRatingSorter`: sort by town rating.
fn town_rating_sorter(a: TownRef, b: TownRef, order: bool) -> bool {
    let before = !order; // Value to get 'a' before 'b'.
    let local = local_company(shared());

    /* Towns without rating are always after towns with rating. */
    if a.have_ratings().test(local) {
        if b.have_ratings().test(local) {
            let a_rating = a.rating(local);
            let b_rating = b.rating(local);
            if a_rating == b_rating {
                return town_name_sorter(a, b);
            }
            return a_rating < b_rating;
        }
        return before;
    }
    if b.have_ratings().test(local) {
        return !before;
    }

    /* Sort unrated towns always on ascending town name. */
    if before {
        town_name_sorter(a, b)
    } else {
        town_name_sorter(b, a)
    }
}

/// `TownDirectoryWindow`: town directory window class.
struct TownDirectoryWindow {
    /// Filter for towns.
    string_filter: WindowCell<StringFilter>,
    /// Filter editbox.
    townname_editbox: QueryString,
    towns: WindowCell<GUIList<TownID>>,
    /// Redraw the whole window on a regular interval.
    _rebuild_interval: IntervalTimer<Self>,
}

impl TownDirectoryWindow {
    /// `TownDirectoryWindow(desc)`.
    fn open() {
        let max_chars = MAX_LENGTH_TOWN_NAME_CHARS as usize;
        let max_bytes = max_chars * MAX_CHAR_LENGTH;
        new_window(
            &TOWN_DIRECTORY_DESC,
            |w| Self {
                string_filter: WindowCell::new(StringFilter::new(None, true)),
                townname_editbox: QueryString::new(max_bytes, max_chars),
                towns: WindowCell::new(GUIList::new()),
                _rebuild_interval: IntervalTimer::new(w, 3000, |this, w, _| {
                    this.build_sort_town_list(w);
                    w.set_dirty();
                }),
            },
            |this, w| {
                w.create_nested_tree();

                this.towns.with_mut(|towns| {
                    towns.set_listing(last_sorting().get());
                    towns.force_rebuild();
                });
                this.build_sort_town_list(w);

                w.finish_init_nested(WindowNumber::from_base(0));

                w.set_query_string(WID_TD_FILTER, |this: &Self| &this.townname_editbox);
                this.townname_editbox
                    .set_cancel_button(QueryString::ACTION_CLEAR);
            },
        );
    }

    /// `BuildSortTownList`.
    fn build_sort_town_list(&self, w: WindowRef) {
        self.towns.with_mut(|towns| {
            if towns.need_rebuild() {
                towns.clear();
                towns.reserve(town_pool_num_items());

                self.string_filter.with_mut(|filter| {
                    let empty = filter.is_empty();
                    for t in TownRef::iterate_all() {
                        if empty || t.passes_filter(filter) {
                            towns.push(t.index());
                        }
                    }
                });

                towns.rebuild_done();
                w.scrollbar(WID_TD_SCROLLBAR).set_count(towns.len()); // Update scrollbar as well.
            }
            /* Always sort the towns. */
            Self::sort_towns(towns);
        });
        w.set_widget_dirty(WID_TD_LIST); // Force repaint of the displayed towns.
    }

    /// Sort `towns` using its current criteria and order.
    fn sort_towns(towns: &mut GUIList<TownID>) {
        let sort_type = towns.sort_type();
        let order = towns.is_desc_sort_order();
        towns.sort(|&a, &b| {
            let (a, b) = (TownRef::get(a), TownRef::get(b));
            match sort_type {
                0 => town_name_sorter(a, b),
                1 => town_population_sorter(a, b),
                _ => town_rating_sorter(a, b, order),
            }
        });
    }

    /// `GetTownString`: get the string to draw the town name.
    fn get_town_string(t: TownRef, population: u64) -> Vec<u8> {
        let string = if t.larger_town() {
            STR_TOWN_DIRECTORY_CITY
        } else {
            STR_TOWN_DIRECTORY_TOWN
        };
        get_string(
            string,
            [Integer(t.index().base().into()), Integer(population)],
        )
    }
}

impl WindowHandler for TownDirectoryWindow {
    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_TD_CAPTION => {
                let shown = i64::from(w.scrollbar(WID_TD_SCROLLBAR).count());
                get_string(
                    STR_TOWN_DIRECTORY_CAPTION,
                    [
                        Integer(shown.cast_unsigned()),
                        Integer(town_pool_num_items() as u64),
                    ],
                )
            }

            WID_TD_WORLD_POPULATION => get_string(
                STR_TOWN_POPULATION,
                [Integer(get_world_population().into())],
            ),

            WID_TD_SORT_CRITERIA => {
                let sort_type = self.towns.with(GUIList::sort_type);
                get_string(SORTER_NAMES[usize::from(sort_type)], [])
            }

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_TD_SORT_ORDER => {
                let state = if self.towns.with(GUIList::is_desc_sort_order) {
                    SortButtonState::SBS_DOWN
                } else {
                    SortButtonState::SBS_UP
                };
                w.draw_sort_button_state(widget, state);
            }

            WID_TD_LIST => {
                let dims = widget_dimensions();
                let mut tr = r.shrink(dims.framerect);
                self.towns.with(|towns| {
                    if towns.is_empty() {
                        // No towns available.
                        let none = get_string(STR_TOWN_DIRECTORY_NONE, []);
                        draw_string_in(tr, &none, TextStyle::DEFAULT);
                        return;
                    }

                    /* At least one town available. */
                    let rtl = current_text_dir() == TextDirection::TD_RTL;
                    let (icon_size, _) = get_sprite_size(SPR_TOWN_RATING_GOOD, gui_zoom());
                    let icon_x = tr.with_width(icon_size.width.cast_signed(), rtl).left;
                    tr = tr.indent(
                        icon_size
                            .width
                            .wrapping_add(dims.hsep_normal.cast_unsigned())
                            .cast_signed(),
                        rtl,
                    );

                    let step_height = w.resize().step_height;
                    let icon_y_offset =
                        (step_height.wrapping_sub(icon_size.height) / 2).cast_signed();
                    let text_y_offset = (step_height
                        .wrapping_sub(get_height(FontSize::FS_NORMAL).cast_unsigned())
                        / 2)
                    .cast_signed();
                    let is_editor = game_mode() == GameMode::GM_EDITOR;
                    let local = local_company(shared());

                    let range = w.scrollbar(WID_TD_SCROLLBAR).visible_range(towns.len());
                    for &town_id in &towns[range] {
                        let t = TownRef::get(town_id);
                        native_assert!(t.xy() != TileIndex::INVALID_TILE);

                        /* Draw rating icon. */
                        let icon = if is_editor || !t.have_ratings().test(local) {
                            SPR_TOWN_RATING_NA
                        } else {
                            let rating = i32::from(t.rating(local));
                            let mut icon = SPR_TOWN_RATING_APPALLING;
                            if rating > RATING_VERYPOOR {
                                icon = SPR_TOWN_RATING_MEDIOCRE;
                            }
                            if rating > RATING_GOOD {
                                icon = SPR_TOWN_RATING_GOOD;
                            }
                            icon
                        };
                        draw_sprite(
                            icon,
                            PAL_NONE,
                            icon_x,
                            tr.top + icon_y_offset,
                            None,
                            gui_zoom(),
                        );

                        let label = Self::get_town_string(t, t.population().into());
                        draw_string(
                            tr.left,
                            tr.right,
                            tr.top + text_y_offset,
                            &label,
                            TextStyle::DEFAULT,
                        );

                        tr.top = tr.top.wrapping_add_unsigned(step_height);
                    }
                });
            }

            _ => {}
        }
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        match widget {
            WID_TD_SORT_ORDER => {
                let text = w.core_widget(widget).string();
                let mut d = get_string_id_bounding_box(text, FontSize::FS_NORMAL);
                // Doubled since the string is centred and it also looks better.
                let button = sort_button_width().wrapping_mul(2);
                d.width = d.width.wrapping_add(padding.width).wrapping_add(button);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_TD_SORT_CRITERIA => {
                let mut d = get_string_list_bounding_box(&SORTER_NAMES, FontSize::FS_NORMAL);
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_TD_LIST => {
                let mut d =
                    get_string_id_bounding_box(STR_TOWN_DIRECTORY_NONE, FontSize::FS_NORMAL);
                let max_value = get_param_max_digits(8, FontSize::FS_NORMAL);
                self.towns.with(|towns| {
                    for &town_id in towns.iter() {
                        let t = TownRef::get_if_valid(town_id.base().into());
                        native_assert!(t.is_some());
                        let t = t.expect("town directory row points to a live town");
                        let label = Self::get_town_string(t, max_value);
                        d = maxdim(d, get_string_bounding_box(&label, FontSize::FS_NORMAL));
                    }
                });
                let (icon_size, _) = get_sprite_size(SPR_TOWN_RATING_GOOD, gui_zoom());
                d.width = d.width.wrapping_add(icon_size.width).wrapping_add(2);
                d.height = d.height.max(icon_size.height);
                size.fill.height = d.height;
                size.resize.height = d.height;
                d.height = d.height.wrapping_mul(5);
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_TD_WORLD_POPULATION => {
                let max_pop = get_string(
                    STR_TOWN_POPULATION,
                    [Integer(get_param_max_digits(10, FontSize::FS_NORMAL))],
                );
                let mut d = get_string_bounding_box(&max_pop, FontSize::FS_NORMAL);
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_TD_SORT_ORDER => {
                // Click on sort order button
                self.towns.with_mut(|towns| {
                    if towns.sort_type() == 2 {
                        /* Some parts are always sorted ascending on name. */
                        let mut listing = last_sorting().get();
                        listing.order = !listing.order;
                        last_sorting().set(listing);
                        towns.set_listing(listing);
                        towns.force_resort();
                        Self::sort_towns(towns);
                    } else {
                        // A different sort than by rating.
                        towns.toggle_sort_order();
                        last_sorting().set(towns.get_listing()); // Store new sorting order.
                    }
                });
                w.set_dirty();
            }

            WID_TD_SORT_CRITERIA => {
                // Click on sort criteria dropdown
                let selected = self.towns.with(GUIList::sort_type).into();
                show_drop_down_menu(w, &SORTER_NAMES, selected, WID_TD_SORT_CRITERIA, 0, 0, 0);
            }

            WID_TD_LIST => {
                // Click on Town Matrix
                let Some(town_id) = self.towns.with(|towns| {
                    let top = widget_dimensions().framerect.top.into();
                    let vscroll = w.scrollbar(WID_TD_SCROLLBAR);
                    let place = vscroll.scrolled_item(towns.len(), pt.y, w, WID_TD_LIST, top, -1);
                    place.map(|place| towns[place])
                }) else {
                    return; // click out of town bounds
                };
                let t = TownRef::get_if_valid(town_id.base().into());
                native_assert!(t.is_some());
                let t = t.expect("town directory row points to a live town");
                let xy = t.xy();
                if ctrl_pressed() {
                    show_extra_viewport_window(xy);
                } else {
                    scroll_main_window_to_tile(xy, false);
                }
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the dropdown index is a sort criteria byte"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if widget != WID_TD_SORT_CRITERIA {
            return;
        }

        let changed = self.towns.with_mut(|towns| {
            if i32::from(towns.sort_type()) == index {
                false
            } else {
                towns.set_sort_type(index as u8, SORTER_NAMES.len());
                last_sorting().set(towns.get_listing()); // Store new sorting order.
                true
            }
        });
        if changed {
            self.build_sort_town_list(w);
        }
    }

    fn on_paint(&self, w: WindowRef) {
        if self.towns.with(GUIList::need_rebuild) {
            self.build_sort_town_list(w);
        }
        w.draw_widgets();
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_TD_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_TD_LIST,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }

    fn on_editbox_changed(&self, w: WindowRef, wid: WidgetID) {
        if wid == WID_TD_FILTER {
            self.string_filter
                .with_mut(|filter| self.townname_editbox.set_filter_term_of(filter));
            w.invalidate_data(
                TownDirectoryInvalidateWindowData::TDIWD_FORCE_REBUILD.to_underlying(),
                true,
            );
        }
    }

    fn on_invalidate_data(&self, _w: WindowRef, data: i32, _gui_scope: bool) {
        self.towns.with_mut(|towns| {
            match TownDirectoryInvalidateWindowData::from_underlying(data) {
                TownDirectoryInvalidateWindowData::TDIWD_FORCE_REBUILD => {
                    /* This needs to be done in command-scope to enforce rebuilding before resorting invalid data */
                    towns.force_rebuild();
                }

                TownDirectoryInvalidateWindowData::TDIWD_POPULATION_CHANGE => {
                    if towns.sort_type() == 1 {
                        towns.force_resort();
                    }
                }

                _ => {
                    towns.force_resort();
                }
            }
        });
    }
}

/// `ShowTownDirectory`.
pub(crate) fn show_town_directory() {
    if bring_window_to_front_by_id(WindowClass::WC_TOWN_DIRECTORY, WindowNumber::from_base(0))
        .is_some()
    {
        return;
    }
    TownDirectoryWindow::open();
}
