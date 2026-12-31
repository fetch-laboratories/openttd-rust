/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What the windows that pick a type to build share (`picker_gui.cpp`): a list of classes, a grid of
//! types with pictures, and the filters of both.
//!
//! A window that derives from `PickerWindow` in the original holds a [`PickerWindow`] here, and a
//! [`PickerTimers`] beside it, and implements [`HasPicker`]. Where the original's class overrides a
//! callback of the base, or leaves it to the base, the window's callback calls the method of the same
//! name. What to pick from is a [`PickerCallbacks`]. What of it outlives the window, as the
//! favourites, is a [`Picker`] of the core, which the configuration saves.
//!
//! The name of a type can come from a callback of its `NewGRF`, and an unknown answer opens a window
//! with an error. So no list and no set is lent while a name is asked for.

use crate::dropdown::{replace_drop_down_list, show_drop_down_list};
use crate::newgrf_badge_gui::{
    add_badge_dropdown_filters, build_badge_class_configuration_list, draw_badge_column,
    get_badge_filter_drop_down_list, get_badge_filter_string,
    handle_badge_configuration_drop_down_click, select_badge_filter,
};
use openttd_kernels::gfx_type::{Colours, FontSize, PaletteID, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, BadgeFilters, BadgeSpan, BadgeTextFilter, ColourShade, DropDownOption,
    DropDownOptions, EventState, Fill, GUIBadgeClasses, GUIList, IntervalTimer, NWidContainerFlag,
    NWidContainerFlags, NWidgetClass, NWidgetPart, PAL_NONE, PALETTE_TO_GREEN, PALETTE_TO_YELLOW,
    Picker, PickerFilterMode, PickerFilterModes, PickerInvalidation, PickerInvalidations,
    PickerItem, PickerItems, Point, Priority, QueryString, Rect, SPR_BLOT, SPR_EXTRA_MENU,
    SZSP_HORIZONTAL, SZSP_VERTICAL, StringFilter, TPeriod, TextStyle, Trigger, WidgetDimensions,
    WidgetID, WidgetRef, WidgetSize, WidgetType, WindowCalendarTimer, WindowCell, WindowClass,
    WindowHandler, WindowNumber, WindowRef, close_window_by_id, ctrl_pressed, draw_clipped_to,
    draw_sprite, draw_string, game_mode, get_colour_gradient, get_company_palette, get_height,
    get_sprite_size, get_string, gfx_fill_rect, gui_zoom, local_company, make_nwidgets,
    reset_object_to_place, scale_gui_trad, set_focused_window, snd_click_beep, widget_dimensions,
};
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::{native_assert, shared};
use openttd_kernels::strings_type::{MAX_CHAR_LENGTH, StringID};
use openttd_kernels::table::strings::{
    STR_BADGE_CONFIG_MENU_TOOLTIP, STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP, STR_NULL,
    STR_PICKER_MODE_ALL, STR_PICKER_MODE_ALL_TOOLTIP, STR_PICKER_MODE_SAVED,
    STR_PICKER_MODE_SAVED_TOOLTIP, STR_PICKER_MODE_USED, STR_PICKER_MODE_USED_TOOLTIP,
    STR_PICKER_PREVIEW_EXPAND, STR_PICKER_PREVIEW_EXPAND_TOOLTIP, STR_PICKER_PREVIEW_SHRINK,
    STR_PICKER_PREVIEW_SHRINK_TOOLTIP,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, ncontainer_id, nwidget, nwidget_id, set_aspect,
    set_fill, set_matrix_data_tip, set_minimal_size, set_minimal_text_lines, set_padding_all,
    set_padding_rect, set_pip, set_resize, set_scrollbar, set_sprite_tip, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_PW_BADGE_FILTER, WID_PW_CLASS_FILTER, WID_PW_CLASS_LIST, WID_PW_CLASS_SCROLL,
    WID_PW_CLASS_SEL, WID_PW_CONFIGURE_BADGES, WID_PW_EXPAND, WID_PW_MODE_ALL, WID_PW_MODE_SAVED,
    WID_PW_MODE_USED, WID_PW_SHRINK, WID_PW_TYPE_FILTER, WID_PW_TYPE_ITEM, WID_PW_TYPE_MATRIX,
    WID_PW_TYPE_NAME, WID_PW_TYPE_RESIZE, WID_PW_TYPE_SCROLL, WID_PW_TYPE_SEL,
};
use openttd_kernels::zoom_func::scale_sprite_trad;
use std::cell::Cell;

/// `PickerCallbacks`: what a picker offers, and what is selected. The rest of the original's class is
/// a [`Picker`].
pub(crate) trait PickerCallbacks: Sync {
    /// The state that outlives the window.
    fn picker(&self) -> &'static Picker;

    /// `Close`.
    fn close(&self, _data: i32) {}

    /// `GetFeature`.
    fn get_feature(&self) -> GrfSpecFeature;
    /// `IsActive`: should picker class/type selection be enabled?
    fn is_active(&self) -> bool;
    /// `HasClassChoice`: are there multiple classes to chose from?
    fn has_class_choice(&self) -> bool;

    /* Class callbacks */
    /// `GetClassTooltip`: get the tooltip string for the class list.
    fn get_class_tooltip(&self) -> StringID;
    /// `GetClassCount`: get the number of classes.
    fn get_class_count(&self) -> i32;
    /// `GetSelectedClass`: get the index of the selected class.
    fn get_selected_class(&self) -> i32;
    /// `SetSelectedClass`: set the selected class.
    fn set_selected_class(&self, id: i32);
    /// `GetClassName`: get the name of a class.
    fn get_class_name(&self, id: i32) -> StringID;

    /* Type callbacks */
    /// `GetTypeTooltip`: get the tooltip string for the type grid.
    fn get_type_tooltip(&self) -> StringID;
    /// `GetTypeCount`: get the number of types in a class.
    fn get_type_count(&self, cls_id: i32) -> i32;

    /// `GetSelectedType`: get the selected type.
    fn get_selected_type(&self) -> i32;
    /// `SetSelectedType`: set the selected type.
    fn set_selected_type(&self, id: i32);
    /// `GetPickerItem`: get data about an item.
    fn get_picker_item(&self, cls_id: i32, id: i32) -> PickerItem;
    /// `GetTypeName`: get the name of a type.
    fn get_type_name(&self, cls_id: i32, id: i32) -> StringID;
    /// `GetTypeBadges`: get the badges of a type.
    fn get_type_badges(&self, cls_id: i32, id: i32) -> BadgeSpan;
    /// `IsTypeAvailable`: test if an item is currently buildable.
    fn is_type_available(&self, cls_id: i32, id: i32) -> bool;
    /// `DrawType`: draw preview image of an item.
    fn draw_type(&self, x: i32, y: i32, cls_id: i32, id: i32);

    /// `FillUsedItems`: all items that are used by the current player.
    fn used_items(&self) -> PickerItems;
    /// `UpdateSavedItems`: update link between grfid/localidx and `class_index`/index in saved items.
    fn update_saved_items(&self, src: &PickerItems) -> PickerItems;
}

/// `PickerFilterData` without its callbacks.
struct PickerFilterData {
    string: StringFilter,
    btf: Option<BadgeTextFilter>,
}

impl PickerFilterData {
    const fn new() -> Self {
        Self {
            string: StringFilter::new(None, true),
            btf: None,
        }
    }

    /// `ResetState()`, `AddLine(name)` and `GetState()`.
    fn accepts(&mut self, name: &[u8]) -> bool {
        self.string.reset_state();
        self.string.add_line(name);
        self.string.get_state()
    }
}

/// `PickerWindow::PREVIEW_WIDTH`: width of each preview button.
pub(crate) const PREVIEW_WIDTH: i32 = 64;
/// `PREVIEW_HEIGHT`: height of each preview button.
pub(crate) const PREVIEW_HEIGHT: i32 = 48;
/// `PREVIEW_LEFT`: offset from left edge to draw preview.
pub(crate) const PREVIEW_LEFT: i32 = 31;
/// `PREVIEW_BOTTOM`: offset from bottom edge to draw preview.
pub(crate) const PREVIEW_BOTTOM: i32 = 31;

/// `STEP_PREVIEW_HEIGHT`: step for decreasing or increase preview button height.
const STEP_PREVIEW_HEIGHT: i32 = 16;
/// `MAX_PREVIEW_HEIGHT`: maximum height of each preview button.
const MAX_PREVIEW_HEIGHT: i32 = PREVIEW_HEIGHT * 3;

/// `EDITBOX_MAX_SIZE`: the maximum number of characters for the filter edit box.
const EDITBOX_MAX_SIZE: usize = 16;

/// `PCWHK_FOCUS_FILTER_BOX`: the hotkey to focus the edit box for editing the filter string.
pub(crate) const PCWHK_FOCUS_FILTER_BOX: i32 = 0;

/// A window that is a picker.
pub(crate) trait HasPicker: WindowHandler {
    /// The part of `PickerWindow`.
    fn picker(&self) -> &PickerWindow;
}

/// The timers of `PickerWindow`, for the window `W` that holds them.
pub(crate) struct PickerTimers<W: HasPicker> {
    _yearly_interval: WindowCalendarTimer<W>,
    _refresh_interval: IntervalTimer<W>,
}

impl<W: HasPicker> PickerTimers<W> {
    /// Start the timers of the window `w`.
    pub(crate) fn new(w: WindowRef) -> Self {
        let yearly = TPeriod {
            trigger: Trigger::YEAR,
            priority: Priority::NONE,
        };
        Self {
            _yearly_interval: WindowCalendarTimer::new(w, yearly, |_, w| w.set_dirty()),
            _refresh_interval: IntervalTimer::new(w, 3000, |this: &W, w, _| {
                this.picker().refresh_used_type_list(w);
            }),
        }
    }
}

/// `PickerWindow`: the members of the original's class.
pub(crate) struct PickerWindow {
    callbacks: &'static dyn PickerCallbacks,
    /// Set if this window has a class picker 'component'.
    has_class_picker: Cell<bool>,
    /// Set if this window has a type picker 'component'.
    has_type_picker: Cell<bool>,
    /// Height of preview images.
    preview_height: Cell<i32>,

    /// List of classes.
    classes: WindowCell<GUIList<i32>>,
    /// `classes.SetFilterState`: whether the classes are filtered by their name.
    classes_filtered: Cell<bool>,
    class_string_filter: WindowCell<PickerFilterData>,
    /// Filter editbox.
    class_editbox: QueryString,

    /// List of types.
    types: WindowCell<GUIList<PickerItem>>,
    /// `types.SetFilterState`: whether the types are filtered.
    types_filtered: Cell<bool>,
    type_string_filter: WindowCell<PickerFilterData>,
    /// `type_string_filter.bdf.has_value()`: whether the types are filtered by the choices of
    /// `badge_filters`.
    filter_by_choices: Cell<bool>,
    /// Filter editbox.
    type_editbox: QueryString,

    badge_classes: WindowCell<GUIBadgeClasses>,
    badge_filters: WindowCell<BadgeFilters>,
}

/// `PickerWindowBase::Close`: hide the window and all its child windows, and mark them for a later
/// deletion. Always call `ResetObjectToPlace` when closing a `PickerWindow`.
pub(crate) fn picker_window_base_close(w: WindowRef) {
    reset_object_to_place();
    w.base_close();
}

/// `ClassIDSorter`: sort classes by id.
const fn class_id_sorter(a: i32, b: i32) -> bool {
    a < b
}

/// `TypeIDSorter`: sort types by id.
const fn type_id_sorter(a: PickerItem, b: PickerItem) -> bool {
    let mut r = a.class_index.wrapping_sub(b.class_index);
    if r == 0 {
        r = a.index.wrapping_sub(b.index);
    }
    r < 0
}

/// `list.Filter(..)`, which asks for the name of each item, so that the list is not lent meanwhile.
fn filter_list<T: Copy>(list: &WindowCell<GUIList<T>>, accepts: impl Fn(T) -> bool) {
    let mut kept = 0;
    for place in 0..list.with(|list| list.len()) {
        if accepts(list.with(|list| list[place])) {
            list.with_mut(|list| list.move_item(place, kept));
            kept += 1;
        }
    }
    list.with_mut(|list| list.truncate(kept));
}

/// The set of these invalidations.
fn invalidations<const N: usize>(elements: [PickerInvalidation; N]) -> PickerInvalidations {
    let all = elements.into_iter();
    all.fold(PickerInvalidations::EMPTY, PickerInvalidations::set)
}

/// `PickerWindow::InvalidateData`.
pub(crate) fn invalidate_picker_data(w: WindowRef, data: PickerInvalidations) {
    w.invalidate_data(data.base().into(), true);
}

/// `PickerInvalidations pi(data)`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "PickerInvalidations holds the int in a uint8_t"
)]
pub(crate) const fn picker_invalidations(data: i32) -> PickerInvalidations {
    PickerInvalidations::from_base(data as u8)
}

/// `GetWidget<NWidgetBase>(widget)->GetParentWidget<NWidgetMatrix>()->GetCurrentElement()`: which
/// element of the matrix around `widget` is drawn or clicked.
pub(crate) fn current_matrix_element(w: WindowRef, widget: WidgetID) -> i32 {
    let matrix = w.widget(widget).and_then(WidgetRef::parent_widget);
    let matrix = matrix.expect("the widget stands in a matrix");
    native_assert!(matrix.widget_class() == NWidgetClass::Matrix);
    matrix.current_element()
}

/// The widget that is the matrix with the ID `widget`.
pub(crate) fn matrix_widget(w: WindowRef, widget: WidgetID) -> WidgetRef {
    let matrix = w.widget(widget).expect("the window has the matrix");
    native_assert!(matrix.widget_class() == NWidgetClass::Matrix);
    matrix
}

/// Take a part of the window away: show no plane of the selection `widget`, if the window has it.
fn hide_selection(w: WindowRef, widget: WidgetID) {
    let Some(nwid) = w.widget(widget) else {
        return;
    };
    /* Check the container orientation. MakeNWidgets adds an additional NWID_VERTICAL container so we check the grand-parent. */
    let around = nwid.parent_widget().and_then(WidgetRef::parent_widget);
    let around = around.expect("MakeNWidgets puts the selection in two containers");
    let is_vertical = around.r#type() == WidgetType::NWID_VERTICAL;
    let plane = if is_vertical {
        SZSP_HORIZONTAL
    } else {
        SZSP_VERTICAL
    };
    w.set_displayed_plane(widget, plane);
}

impl PickerWindow {
    /// The constructor. Init of nested tree is deferred: [`Self::construct_window`] must be called by
    /// the window that holds this.
    pub(crate) fn new(callbacks: &'static dyn PickerCallbacks) -> Self {
        let editbox = || QueryString::new(EDITBOX_MAX_SIZE * MAX_CHAR_LENGTH, EDITBOX_MAX_SIZE);
        Self {
            callbacks,
            has_class_picker: Cell::new(false),
            has_type_picker: Cell::new(false),
            preview_height: Cell::new(0),
            classes: WindowCell::new(GUIList::new()),
            classes_filtered: Cell::new(false),
            class_string_filter: WindowCell::new(PickerFilterData::new()),
            class_editbox: editbox(),
            types: WindowCell::new(GUIList::new()),
            types_filtered: Cell::new(false),
            type_string_filter: WindowCell::new(PickerFilterData::new()),
            filter_by_choices: Cell::new(false),
            type_editbox: editbox(),
            badge_classes: WindowCell::new(GUIBadgeClasses::EMPTY),
            badge_filters: WindowCell::new(BadgeFilters::EMPTY),
        }
    }

    /// Whether the window has a class picker 'component'.
    pub(crate) const fn has_class_picker(&self) -> bool {
        self.has_class_picker.get()
    }

    /// `callbacks.mode`.
    fn mode(&self) -> PickerFilterModes {
        self.callbacks.picker().mode()
    }

    /// `ConstructWindow`, for the window `w` with the data `W`.
    pub(crate) fn construct_window<W: HasPicker>(&self, w: WindowRef, window_number: WindowNumber) {
        w.create_nested_tree();

        /* Test if pickers should be active.*/
        let is_active = self.callbacks.is_active();

        let picker = self.callbacks.picker();
        self.preview_height
            .set(picker.preview_height().max(PREVIEW_HEIGHT));

        /* Functionality depends on widgets being present, not window class. */
        self.has_class_picker.set(
            is_active && w.widget(WID_PW_CLASS_LIST).is_some() && self.callbacks.has_class_choice(),
        );
        self.has_type_picker
            .set(is_active && w.widget(WID_PW_TYPE_MATRIX).is_some());

        if self.has_class_picker.get() {
            w.core_widget(WID_PW_CLASS_LIST)
                .set_tool_tip(self.callbacks.get_class_tooltip());

            w.set_query_string(WID_PW_CLASS_FILTER, |this: &W| &this.picker().class_editbox);
        } else {
            hide_selection(w, WID_PW_CLASS_SEL);
        }

        self.class_editbox
            .set_cancel_button(QueryString::ACTION_CLEAR);
        self.class_string_filter.with_mut(|filter| {
            self.class_editbox.set_filter_term_of(&mut filter.string);
        });

        /* Update saved type information. */
        picker.update_saved(|saved| self.callbacks.update_saved_items(saved));

        /* Clear used type information. */
        picker.set_used(PickerItems::new());

        if self.has_type_picker.get() {
            /* Populate used type information. */
            self.fill_used_items();

            w.set_widget_disabled_state(WID_PW_MODE_ALL, !self.callbacks.has_class_choice());

            w.core_widget(WID_PW_TYPE_ITEM)
                .set_tool_tip(self.callbacks.get_type_tooltip());

            matrix_widget(w, WID_PW_TYPE_MATRIX)
                .set_matrix_scrollbar(w.scrollbar(WID_PW_TYPE_SCROLL));

            w.set_query_string(WID_PW_TYPE_FILTER, |this: &W| &this.picker().type_editbox);
        } else {
            hide_selection(w, WID_PW_TYPE_SEL);
        }

        self.type_editbox
            .set_cancel_button(QueryString::ACTION_CLEAR);
        self.type_string_filter.with_mut(|filter| {
            self.type_editbox.set_filter_term_of(&mut filter.string);
        });

        w.finish_init_nested(window_number);

        invalidate_picker_data(w, PickerInvalidations::PICKER_INVALIDATION_ALL);
    }

    /// `callbacks.FillUsedItems(callbacks.used)`, of an empty set.
    fn fill_used_items(&self) {
        let used = self.callbacks.used_items();
        self.callbacks.picker().set_used(used);
    }

    /// `OnInit`.
    pub(crate) fn on_init(&self, w: WindowRef) {
        let feature = self.callbacks.get_feature();
        let badge_classes = GUIBadgeClasses::new(feature);
        self.badge_classes
            .with_mut(|classes| *classes = badge_classes);
        let row = add_badge_dropdown_filters(
            w,
            WID_PW_BADGE_FILTER,
            WID_PW_BADGE_FILTER,
            Colours::COLOUR_DARK_GREEN,
            feature,
        );
        self.badge_filters.with_mut(|filters| filters.set_row(row));

        w.refill_widget_lookup();
    }

    /// `Close`.
    pub(crate) fn close(&self, w: WindowRef, data: i32) {
        self.callbacks.close(data);
        picker_window_base_close(w);
    }

    /// `UpdateWidgetSize`.
    pub(crate) fn update_widget_size(&self, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            /* Class picker */
            WID_PW_CLASS_LIST => {
                let height = get_height(FontSize::FS_NORMAL)
                    .cast_unsigned()
                    .wrapping_add(size.padding.height);
                size.resize.height = height;
                size.fill.height = height;
                size.size.height = height.wrapping_mul(5);
            }

            /* Type picker */
            WID_PW_TYPE_MATRIX => {
                /* At least two items wide. */
                size.size.width = size.size.width.wrapping_add(size.resize.width);
                size.fill.width = size.resize.width;
                size.fill.height = 1;

                /* Resizing in X direction only at blob size, but at pixel level in Y. */
                size.resize.height = 1;
            }

            /* Type picker */
            WID_PW_TYPE_ITEM => {
                let fullbevel = widget_dimensions().fullbevel;
                size.size.width = scale_gui_trad(PREVIEW_WIDTH)
                    .cast_unsigned()
                    .wrapping_add(fullbevel.horizontal());
                size.size.height = scale_gui_trad(self.preview_height.get())
                    .cast_unsigned()
                    .wrapping_add(fullbevel.vertical());
            }

            /* Hide the configuration button if no configurable badges are present. */
            WID_PW_CONFIGURE_BADGES if self.has_no_badge_classes() => {
                size.size.width = 0;
                size.size.height = 0;
            }

            _ => {}
        }
    }

    /// `badge_classes.GetClasses().empty()`.
    fn has_no_badge_classes(&self) -> bool {
        self.badge_classes
            .with(|classes| classes.gui_classes.is_empty())
    }

    /// `badge_filters.IsFilter(widget)`.
    fn is_badge_filter(&self, widget: WidgetID) -> bool {
        self.badge_filters
            .with(|filters| filters.class_of(widget).is_some())
    }

    /// `GetWidgetString`.
    pub(crate) fn get_widget_string(&self, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if self.is_badge_filter(widget) {
            return self
                .badge_filters
                .with(|filters| get_badge_filter_string(filters, widget));
        }

        WindowRef::base_get_widget_string(stringid)
    }

    /// The palette of the badges.
    fn badge_palette(&self) -> PaletteID {
        /* Houses have recolours but not related to the company colour and other items depend on gamemode. */
        if game_mode() != GameMode::GM_NORMAL
            || self.callbacks.get_feature() == GrfSpecFeature::GSF_HOUSES
        {
            PAL_NONE
        } else {
            get_company_palette(local_company(shared()))
        }
    }

    /// `DrawWidget`.
    pub(crate) fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            /* Class picker */
            WID_PW_CLASS_LIST => {
                let mut ir = r.shrink(widget_dimensions().matrix);
                let selected = self.callbacks.get_selected_class();
                let y_step = w.core_widget(widget).resize_y();
                let shown = self.classes.with(|classes| {
                    w.scrollbar(WID_PW_CLASS_SCROLL)
                        .visible_range(classes.len())
                });
                for row in shown {
                    let class_index = self.classes.with(|classes| classes[row]);
                    let colour = if class_index == selected {
                        TextColour::TC_WHITE
                    } else {
                        TextColour::TC_BLACK
                    };
                    let name = get_string(self.callbacks.get_class_name(class_index), []);
                    let style = TextStyle {
                        colour,
                        ..TextStyle::DEFAULT
                    };
                    draw_string(ir.left, ir.right, ir.top, &name, style);
                    ir.top = ir.top.wrapping_add_unsigned(y_step);
                }
            }

            /* Type picker */
            WID_PW_TYPE_ITEM => self.draw_type_item(r, self.current_type(w, widget)),

            WID_PW_TYPE_NAME => {
                let class_index = self.callbacks.get_selected_class();
                let index = self.callbacks.get_selected_type();
                let str = self.callbacks.get_type_name(class_index, index);
                if str != StringID::INVALID_STRING_ID {
                    let style = TextStyle {
                        colour: TextColour::TC_GOLD,
                        align: StringAlignment::SA_CENTER,
                        ..TextStyle::DEFAULT
                    };
                    draw_string(r.left, r.right, r.top, &get_string(str, []), style);
                }
            }

            _ => {}
        }
    }

    /// The item of the grid that is drawn or clicked.
    #[expect(
        clippy::cast_sign_loss,
        reason = "the original indexes the list with the int element"
    )]
    fn current_type(&self, w: WindowRef, widget: WidgetID) -> PickerItem {
        let sel = current_matrix_element(w, widget);
        self.types.with(|types| {
            native_assert!((sel as usize) < types.len());
            types[sel as usize]
        })
    }

    /// Draw an item of the grid of types.
    fn draw_type_item(&self, r: Rect, item: PickerItem) {
        let ir = r.shrink(widget_dimensions().bevel);
        draw_clipped_to(ir, || {
            let x = (ir.width() - scale_sprite_trad(PREVIEW_WIDTH)) / 2
                + scale_sprite_trad(PREVIEW_LEFT);
            let y = i32::midpoint(ir.height(), scale_sprite_trad(self.preview_height.get()))
                - scale_sprite_trad(PREVIEW_BOTTOM);

            self.callbacks.draw_type(x, y, item.class_index, item.index);

            let badges = Rect {
                left: 0,
                top: ir.height() - scale_gui_trad(12),
                right: ir.width() - 1,
                bottom: ir.height() - 1,
            };
            let feature = self.callbacks.get_feature();
            let palette = self.badge_palette();
            let of_type = self.callbacks.get_type_badges(item.class_index, item.index);
            self.badge_classes.with(|classes| {
                draw_badge_column(badges, 0, classes, of_type, feature, None, palette);
            });

            let picker = self.callbacks.picker();
            if picker.is_saved(&item) {
                draw_sprite(SPR_BLOT, PALETTE_TO_YELLOW, 0, 0, None, gui_zoom());
            }
            if picker.is_used(&item) {
                let blot = get_sprite_size(SPR_BLOT, gui_zoom()).0;
                let x = ir.width().wrapping_sub_unsigned(blot.width);
                draw_sprite(SPR_BLOT, PALETTE_TO_GREEN, x, 0, None, gui_zoom());
            }
        });

        if !self
            .callbacks
            .is_type_available(item.class_index, item.index)
        {
            let grey = get_colour_gradient(Colours::COLOUR_GREY, ColourShade::SHADE_DARKER);
            gfx_fill_rect(ir, Fill::Checker(grey));
        }
    }

    /// `OnResize`.
    pub(crate) fn on_resize(&self, w: WindowRef) {
        if self.has_class_picker.get() {
            w.scrollbar(WID_PW_CLASS_SCROLL)
                .set_capacity_from_widget(w, WID_PW_CLASS_LIST, 0);
        }
    }

    /// `OnClick`.
    pub(crate) fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        match widget {
            /* Class Picker */
            WID_PW_CLASS_LIST => self.on_click_class(w, pt),

            WID_PW_MODE_ALL | WID_PW_MODE_USED | WID_PW_MODE_SAVED => {
                let mode = match widget {
                    WID_PW_MODE_ALL => PickerFilterMode::PFM_ALL,
                    WID_PW_MODE_USED => PickerFilterMode::PFM_USED,
                    _ => PickerFilterMode::PFM_SAVED,
                };
                let all_disabled = w.is_widget_disabled(WID_PW_MODE_ALL);
                let picker = self.callbacks.picker();
                picker.set_mode(picker.mode().flip(mode));
                if !all_disabled && picker.mode().test(mode) {
                    /* Enabling used or saved filters automatically enables all. */
                    picker.set_mode(picker.mode().set(PickerFilterMode::PFM_ALL));
                }
                invalidate_picker_data(
                    w,
                    invalidations([
                        PickerInvalidation::Class,
                        PickerInvalidation::Type,
                        PickerInvalidation::Position,
                    ]),
                );
                snd_click_beep();
            }

            WID_PW_SHRINK => {
                let smaller = self.preview_height.get() - STEP_PREVIEW_HEIGHT;
                self.set_preview_height(
                    w,
                    if ctrl_pressed() {
                        PREVIEW_HEIGHT
                    } else {
                        smaller.max(PREVIEW_HEIGHT)
                    },
                );
            }

            WID_PW_EXPAND => {
                let larger = self.preview_height.get() + STEP_PREVIEW_HEIGHT;
                self.set_preview_height(
                    w,
                    if ctrl_pressed() {
                        MAX_PREVIEW_HEIGHT
                    } else {
                        larger.min(MAX_PREVIEW_HEIGHT)
                    },
                );
            }

            /* Type Picker */
            WID_PW_TYPE_ITEM => self.on_click_type(w, self.current_type(w, widget)),

            WID_PW_CONFIGURE_BADGES => {
                if self.has_no_badge_classes() {
                    return;
                }
                let list = self.badge_classes.with(|classes| {
                    build_badge_class_configuration_list(
                        classes,
                        1,
                        &[],
                        Colours::COLOUR_DARK_GREEN,
                    )
                });
                let options = DropDownOptions::from_element(DropDownOption::Persist);
                show_drop_down_list(w, list, -1, widget, 0, options);
            }

            _ => {
                if self.is_badge_filter(widget) {
                    let palette = self.badge_palette();
                    let list = self
                        .badge_filters
                        .with(|filters| get_badge_filter_drop_down_list(filters, widget, palette));
                    show_drop_down_list(w, list, -1, widget, 0, DropDownOptions::EMPTY);
                }
            }
        }
    }

    /// A click in the list of classes.
    fn on_click_class(&self, w: WindowRef, pt: Point) {
        let clicked = self.classes.with(|classes| {
            let vscroll = w.scrollbar(WID_PW_CLASS_SCROLL);
            let it = vscroll.scrolled_item(classes.len(), pt.y, w, WID_PW_CLASS_LIST, 0, -1);
            it.map(|it| classes[it])
        });
        let Some(class_index) = clicked else {
            return;
        };

        if self.callbacks.get_selected_class() != class_index
            || self.mode().test(PickerFilterMode::PFM_ALL)
        {
            let mode = self.mode().reset(PickerFilterMode::PFM_ALL); // Disable showing all.
            self.callbacks.picker().set_mode(mode);
            self.callbacks.set_selected_class(class_index);
            invalidate_picker_data(
                w,
                invalidations([
                    PickerInvalidation::Type,
                    PickerInvalidation::Position,
                    PickerInvalidation::Validate,
                ]),
            );
        }
        snd_click_beep();
        close_select_station_window();
    }

    /// A click on an item of the grid of types.
    fn on_click_type(&self, w: WindowRef, item: PickerItem) {
        if ctrl_pressed() {
            self.callbacks.picker().toggle_saved(item);
            invalidate_picker_data(
                w,
                PickerInvalidations::from_element(PickerInvalidation::Type),
            );
            return;
        }

        if self
            .callbacks
            .is_type_available(item.class_index, item.index)
        {
            self.callbacks.set_selected_class(item.class_index);
            self.callbacks.set_selected_type(item.index);
            invalidate_picker_data(
                w,
                PickerInvalidations::from_element(PickerInvalidation::Position),
            );
        }
        snd_click_beep();
        close_select_station_window();
    }

    /// Change the height of the pictures, here and for the next window.
    fn set_preview_height(&self, w: WindowRef, preview_height: i32) {
        self.preview_height.set(preview_height);
        self.callbacks.picker().set_preview_height(preview_height);
        invalidate_picker_data(w, PickerInvalidations::EMPTY);
        w.re_init(0, 0, false);
    }

    /// `OnDropdownSelect`.
    pub(crate) fn on_dropdown_select(
        &self,
        w: WindowRef,
        widget: WidgetID,
        index: i32,
        click_result: i32,
    ) {
        if widget == WID_PW_CONFIGURE_BADGES {
            let feature = self.callbacks.get_feature();
            let reopen = self.badge_filters.with_mut(|filters| {
                handle_badge_configuration_drop_down_click(feature, 1, index, click_result, filters)
            });

            w.re_init(0, 0, false);

            if reopen {
                let list = self.badge_classes.with(|classes| {
                    build_badge_class_configuration_list(
                        classes,
                        1,
                        &[],
                        Colours::COLOUR_DARK_GREEN,
                    )
                });
                replace_drop_down_list(w, list, Some(-1));
            } else {
                w.close_child_windows(WindowClass::WC_DROPDOWN_MENU);
            }
        } else if self.is_badge_filter(widget) {
            self.badge_filters
                .with_mut(|filters| select_badge_filter(filters, widget, index));
        } else {
            return;
        }

        /* We need to refresh if a filter is removed. */
        Self::invalidate_filter(w);
    }

    /// The types, the state of their filter and their position are out of date.
    fn invalidate_filter(w: WindowRef) {
        invalidate_picker_data(
            w,
            invalidations([
                PickerInvalidation::Type,
                PickerInvalidation::Filter,
                PickerInvalidation::Position,
            ]),
        );
    }

    /// `OnInvalidateData`.
    pub(crate) fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        let pi = picker_invalidations(data);

        if pi.test(PickerInvalidation::Filter) {
            let has_choices = self
                .badge_filters
                .with(|filters| !filters.choices.is_empty());
            self.filter_by_choices.set(has_choices);
            let has_term = self
                .type_string_filter
                .with(|filter| !filter.string.is_empty());
            self.types_filtered.set(has_term || has_choices);
        }

        if pi.test(PickerInvalidation::Class) {
            self.classes.with_mut(GUIList::force_rebuild);
        }
        if pi.test(PickerInvalidation::Type) {
            self.types.with_mut(GUIList::force_rebuild);
        }

        self.build_picker_class_list(w);
        if pi.test(PickerInvalidation::Validate) {
            self.ensure_selected_class_is_valid();
        }
        if pi.test(PickerInvalidation::Position) {
            self.ensure_selected_class_is_visible(w);
        }

        self.build_picker_type_list(w);
        if pi.test(PickerInvalidation::Validate) {
            self.ensure_selected_type_is_valid();
        }
        if pi.test(PickerInvalidation::Position) {
            self.ensure_selected_type_is_visible(w);
        }

        if self.has_type_picker.get() {
            let mode = self.mode();
            w.set_widget_lowered_state(WID_PW_MODE_ALL, mode.test(PickerFilterMode::PFM_ALL));
            w.set_widget_lowered_state(WID_PW_MODE_USED, mode.test(PickerFilterMode::PFM_USED));
            w.set_widget_lowered_state(WID_PW_MODE_SAVED, mode.test(PickerFilterMode::PFM_SAVED));
        }

        let preview_height = self.preview_height.get();
        w.set_widget_disabled_state(WID_PW_SHRINK, preview_height == PREVIEW_HEIGHT);
        w.set_widget_disabled_state(WID_PW_EXPAND, preview_height == MAX_PREVIEW_HEIGHT);
    }

    /// `OnHotkey`.
    pub(crate) fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        if hotkey != PCWHK_FOCUS_FILTER_BOX {
            return EventState::ES_NOT_HANDLED;
        }

        /* Cycle between the two edit boxes. */
        let focused = w.nested_focus().map(WidgetRef::index);
        if self.has_type_picker.get() && focused != Some(WID_PW_TYPE_FILTER) {
            w.set_focused_widget(WID_PW_TYPE_FILTER);
        } else if self.has_class_picker.get() && focused != Some(WID_PW_CLASS_FILTER) {
            w.set_focused_widget(WID_PW_CLASS_FILTER);
        }
        set_focused_window(Some(w));
        EventState::ES_HANDLED
    }

    /// `OnEditboxChanged`.
    pub(crate) fn on_editbox_changed(&self, w: WindowRef, wid: WidgetID) {
        match wid {
            WID_PW_CLASS_FILTER => {
                let has_term = self.class_string_filter.with_mut(|filter| {
                    self.class_editbox.set_filter_term_of(&mut filter.string);
                    !filter.string.is_empty()
                });
                self.classes_filtered.set(has_term);
                invalidate_picker_data(
                    w,
                    PickerInvalidations::from_element(PickerInvalidation::Class),
                );
            }

            WID_PW_TYPE_FILTER => {
                let feature = self.callbacks.get_feature();
                self.type_string_filter.with_mut(|filter| {
                    self.type_editbox.set_filter_term_of(&mut filter.string);
                    filter.btf = (!filter.string.is_empty())
                        .then(|| BadgeTextFilter::new(&mut filter.string, feature));
                });
                Self::invalidate_filter(w);
            }

            _ => {}
        }
    }

    /// `ClassTagNameFilter`: filter classes by class name.
    fn class_tag_name_filter(&self, item: i32) -> bool {
        let name = get_string(self.callbacks.get_class_name(item), []);
        self.class_string_filter
            .with_mut(|filter| filter.accepts(&name))
    }

    /// `TypeTagNameFilter`: filter types by class name.
    fn type_tag_name_filter(&self, item: PickerItem) -> bool {
        let badges = self.callbacks.get_type_badges(item.class_index, item.index);
        if self.filter_by_choices.get()
            && !self.badge_filters.with(|filters| filters.filter(badges))
        {
            return false;
        }
        let by_badge = self.type_string_filter.with(|filter| {
            let btf = filter.btf.as_ref();
            btf.is_some_and(|btf| btf.filter(badges))
        });
        if by_badge {
            return true;
        }

        let name = self.callbacks.get_type_name(item.class_index, item.index);
        let name = get_string(name, []);
        self.type_string_filter
            .with_mut(|filter| filter.accepts(&name))
    }

    /// `BuildPickerClassList`: builds the filter list of classes.
    fn build_picker_class_list(&self, w: WindowRef) {
        if !self.classes.with(GUIList::need_rebuild) {
            return;
        }

        let mode = self.mode();
        let filter_used = mode.test(PickerFilterMode::PFM_USED);
        let filter_saved = mode.test(PickerFilterMode::PFM_SAVED);
        let picker = self.callbacks.picker();
        let count = self.callbacks.get_class_count();
        self.classes.with_mut(|classes| {
            classes.clear();
            classes.reserve(usize::try_from(count).unwrap_or_default());
        });
        for i in 0..count {
            if self.callbacks.get_class_name(i) == StringID::INVALID_STRING_ID {
                continue;
            }
            if filter_used && !picker.iterate_used().any(|item| item.class_index == i) {
                continue;
            }
            if filter_saved && !picker.iterate_saved().any(|item| item.class_index == i) {
                continue;
            }
            self.classes.with_mut(|classes| classes.push(i));
        }

        if self.classes_filtered.get() {
            filter_list(&self.classes, |item| self.class_tag_name_filter(item));
        }
        let count = self.classes.with_mut(|classes| {
            classes.rebuild_done();
            classes.sort(|&a, &b| class_id_sorter(a, b));
            classes.len()
        });

        if !self.has_class_picker.get() {
            return;
        }
        w.scrollbar(WID_PW_CLASS_SCROLL).set_count(count);
    }

    /// `EnsureSelectedClassIsValid`.
    fn ensure_selected_class_is_valid(&self) {
        let class_index = self.callbacks.get_selected_class();
        let (is_listed, front) = self.classes.with(|classes| {
            (
                classes.binary_search(&class_index).is_ok(),
                classes.first().copied(),
            )
        });
        if is_listed {
            return;
        }

        let usable = front.or_else(|| {
            /* Classes can be empty if filters are enabled, find the first usable class. */
            let mut classes = 0..self.callbacks.get_class_count();
            classes.find(|&i| self.callbacks.get_class_name(i) != StringID::INVALID_STRING_ID)
        });

        self.callbacks
            .set_selected_class(usable.unwrap_or(class_index));
        self.types.with_mut(GUIList::force_rebuild);
    }

    /// `EnsureSelectedClassIsVisible`.
    fn ensure_selected_class_is_visible(&self, w: WindowRef) {
        if !self.has_class_picker.get() {
            return;
        }

        let selected = self.callbacks.get_selected_class();
        let pos = self.classes.with(|classes| {
            let mut classes = (0..).zip(classes.iter());
            let found = classes.find(|&(_, &class_index)| class_index == selected);
            found.map(|(pos, _)| pos)
        });
        if let Some(pos) = pos {
            w.scrollbar(WID_PW_CLASS_SCROLL).scroll_towards(pos);
        }
    }

    /// `RefreshUsedTypeList`.
    fn refresh_used_type_list(&self, w: WindowRef) {
        if !self.has_type_picker.get() {
            return;
        }

        self.fill_used_items();
        invalidate_picker_data(
            w,
            PickerInvalidations::from_element(PickerInvalidation::Type),
        );
    }

    /// `types.reserve`.
    fn reserve_types(&self, count: usize) {
        self.types.with_mut(|types| types.reserve(count));
    }

    /// Add a type of the used or saved ones to the list, if it is to be shown.
    fn add_listed_type(&self, item: PickerItem, show_all: bool, cls_id: i32) {
        if !show_all && item.class_index != cls_id {
            return;
        }
        let name = self.callbacks.get_type_name(item.class_index, item.index);
        if name == StringID::INVALID_STRING_ID {
            return;
        }
        self.types.with_mut(|types| types.push(item));
    }

    /// Add the types of a class that have a name to the list.
    fn add_types_of_class(&self, class_index: i32, count: i32) {
        for i in 0..count {
            if self.callbacks.get_type_name(class_index, i) == StringID::INVALID_STRING_ID {
                continue;
            }
            let item = self.callbacks.get_picker_item(class_index, i);
            self.types.with_mut(|types| types.push(item));
        }
    }

    /// `BuildPickerTypeList`: builds the filter list of types.
    fn build_picker_type_list(&self, w: WindowRef) {
        if !self.types.with(GUIList::need_rebuild) {
            return;
        }

        self.types.with_mut(GUIList::clear);

        let mode = self.mode();
        let show_all = mode.test(PickerFilterMode::PFM_ALL);
        let filter_used = mode.test(PickerFilterMode::PFM_USED);
        let filter_saved = mode.test(PickerFilterMode::PFM_SAVED);
        let cls_id = self.callbacks.get_selected_class();
        let picker = self.callbacks.picker();
        let as_size = |count: i32| usize::try_from(count).unwrap_or_default();

        if filter_used {
            /* Showing used items. May also be filtered by saved items. */
            self.reserve_types(picker.count_used());
            for item in picker.iterate_used() {
                self.add_listed_type(item, show_all, cls_id);
            }
        } else if filter_saved {
            /* Showing only saved items. */
            self.reserve_types(picker.count_saved());
            for item in picker.iterate_saved() {
                /* The used list may contain items that aren't currently loaded, skip these. */
                if item.class_index == -1 {
                    continue;
                }
                self.add_listed_type(item, show_all, cls_id);
            }
        } else if show_all {
            let count = self.classes.with(|classes| classes.len());
            let class_at = |place: usize| self.classes.with(|classes| classes[place]);
            /* Reserve enough space for everything. */
            let total = (0..count).map(|place| self.callbacks.get_type_count(class_at(place)));
            self.reserve_types(as_size(total.sum()));
            /* Add types in all classes. */
            for class_index in (0..count).map(class_at) {
                let count = self.callbacks.get_type_count(class_index);
                self.add_types_of_class(class_index, count);
            }
        } else {
            /* Add types in only the selected class. */
            if cls_id >= 0 && cls_id < self.callbacks.get_class_count() {
                let count = self.callbacks.get_type_count(cls_id);
                self.reserve_types(as_size(count));
                self.add_types_of_class(cls_id, count);
            }
        }

        if self.types_filtered.get() {
            filter_list(&self.types, |item| self.type_tag_name_filter(item));
        }
        let count = self.types.with_mut(|types| {
            types.rebuild_done();
            types.sort(|&a, &b| type_id_sorter(a, b));
            types.len()
        });

        if !self.has_type_picker.get() {
            return;
        }
        let count = i32::try_from(count).expect("a picker has fewer types than an int counts");
        matrix_widget(w, WID_PW_TYPE_MATRIX).set_count(count);
    }

    /// The place of the selected type in the list.
    fn find_selected_type(&self) -> Option<i32> {
        let class_index = self.callbacks.get_selected_class();
        let index = self.callbacks.get_selected_type();
        self.types.with(|types| {
            let mut types = (0..).zip(types.iter());
            types
                .find(|(_, item)| item.class_index == class_index && item.index == index)
                .map(|(pos, _)| pos)
        })
    }

    /// `EnsureSelectedTypeIsValid`.
    fn ensure_selected_type_is_valid(&self) {
        if self.find_selected_type().is_some() {
            return;
        }

        let mut class_index = self.callbacks.get_selected_class();
        let mut index = self.callbacks.get_selected_type();
        if let Some(front) = self.types.with(|types| types.first().copied()) {
            class_index = front.class_index;
            index = front.index;
        } else {
            /* Types can be empty if filters are enabled, find the first usable type. */
            let mut types = 0..self.callbacks.get_type_count(class_index);
            let usable = types.find(|&i| {
                self.callbacks.get_type_name(class_index, i) != StringID::INVALID_STRING_ID
            });
            index = usable.unwrap_or(index);
        }
        self.callbacks.set_selected_class(class_index);
        self.callbacks.set_selected_type(index);
    }

    /// `EnsureSelectedTypeIsVisible`.
    fn ensure_selected_type_is_visible(&self, w: WindowRef) {
        if !self.has_type_picker.get() {
            return;
        }
        let pos = self.find_selected_type().unwrap_or(-1);
        matrix_widget(w, WID_PW_TYPE_MATRIX).set_clicked(pos);
    }
}

/// `CloseWindowById(WC_SELECT_STATION, 0)`.
pub(crate) fn close_select_station_window() {
    let number = WindowNumber::from_base(0);
    close_window_by_id(WindowClass::WC_SELECT_STATION, number, true, 0);
}

/// `WidgetDimensions::ASPECT_UP_DOWN_BUTTON`, along both axes.
const fn up_down_button_aspect() -> NWidgetPart {
    let flags = AspectFlags::from_element(AspectFlag::ResizeX);
    set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, flags)
}

/// `MakePickerClassWidgets`: create nested widgets for the class picker widgets.
#[must_use]
pub(crate) fn make_picker_class_widgets() -> WidgetRef {
    #[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
    const PICKER_CLASS_WIDGETS: &[NWidgetPart] = &[
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_PW_CLASS_SEL),
            ncontainer(WidgetType::NWID_VERTICAL),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
                    nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_DARK_GREEN, WID_PW_CLASS_FILTER), set_minimal_size(144, 0), set_padding_all(2), set_fill(1, 0), set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
                end_container(),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
                        nwidget_id(WidgetType::WWT_MATRIX, Colours::COLOUR_GREY, WID_PW_CLASS_LIST), set_fill(1, 1), set_resize(1, 1), set_padding_rect(WidgetDimensions::UNSCALED.picker),
                                set_matrix_data_tip(1, 0, STR_NULL), set_scrollbar(WID_PW_CLASS_SCROLL),
                    end_container(),
                    nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_DARK_GREEN, WID_PW_CLASS_SCROLL),
                end_container(),
            end_container(),
        end_container(),
    ];

    make_nwidgets(PICKER_CLASS_WIDGETS, None)
}

/// `MakePickerTypeWidgets`: create nested widgets for the type picker widgets.
#[must_use]
pub(crate) fn make_picker_type_widgets() -> WidgetRef {
    #[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
    const PICKER_TYPE_WIDGETS: &[NWidgetPart] = &[
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_PW_TYPE_SEL),
            ncontainer(WidgetType::NWID_VERTICAL),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
                        nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_DARK_GREEN, WID_PW_TYPE_FILTER), set_padding_all(2), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
                    end_container(),
                    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_PW_CONFIGURE_BADGES), up_down_button_aspect(), set_resize(0, 0), set_fill(0, 1), set_sprite_tip(SPR_EXTRA_MENU, STR_BADGE_CONFIG_MENU_TOOLTIP),
                end_container(),
                // `NWidContainerFlag{}`, which is the first flag.
                ncontainer_id(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize), WID_PW_BADGE_FILTER),
            end_container(),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_DARK_GREEN, WID_PW_MODE_ALL), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_PICKER_MODE_ALL, STR_PICKER_MODE_ALL_TOOLTIP),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_DARK_GREEN, WID_PW_MODE_USED), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_PICKER_MODE_USED, STR_PICKER_MODE_USED_TOOLTIP),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_DARK_GREEN, WID_PW_MODE_SAVED), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_PICKER_MODE_SAVED, STR_PICKER_MODE_SAVED_TOOLTIP),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_DARK_GREEN, WID_PW_SHRINK), up_down_button_aspect(), set_string_tip(STR_PICKER_PREVIEW_SHRINK, STR_PICKER_PREVIEW_SHRINK_TOOLTIP),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_DARK_GREEN, WID_PW_EXPAND), up_down_button_aspect(), set_string_tip(STR_PICKER_PREVIEW_EXPAND, STR_PICKER_PREVIEW_EXPAND_TOOLTIP),
                end_container(),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_scrollbar(WID_PW_TYPE_SCROLL),
                        nwidget_id(WidgetType::NWID_MATRIX, Colours::COLOUR_DARK_GREEN, WID_PW_TYPE_MATRIX), set_pip(0, 2, 0), set_padding_rect(WidgetDimensions::UNSCALED.picker),
                            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_PW_TYPE_ITEM), set_scrollbar(WID_PW_TYPE_SCROLL),
                            end_container(),
                        end_container(),
                    end_container(),
                    nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_DARK_GREEN, WID_PW_TYPE_SCROLL),
                end_container(),
                ncontainer(WidgetType::NWID_HORIZONTAL),
                    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
                        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_PW_TYPE_NAME), set_padding_rect(WidgetDimensions::UNSCALED.framerect), set_resize(1, 0), set_fill(1, 0), set_minimal_text_lines(1, 0, FontSize::FS_NORMAL),
                    end_container(),
                    nwidget_id(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_DARK_GREEN, WID_PW_TYPE_RESIZE),
                end_container(),
            end_container(),
        end_container(),
    ];

    make_nwidgets(PICKER_TYPE_WIDGETS, None)
}
